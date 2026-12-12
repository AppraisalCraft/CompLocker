mod support;
use complocker::{ActorKind, Caller, Dispatcher, Kind};
use serde_json::{Value, json};
use support::*;

fn sale() -> (Dispatcher, Value) {
    let (mut dispatcher, sale, _) = fixture();
    let id = write(&mut dispatcher, "record_sales", sale);
    (dispatcher, id)
}

fn verified() -> (Dispatcher, Value) {
    let (mut dispatcher, id) = sale();
    let locker = dispatcher.locker();
    locker
        .set_caller(Caller {
            kind: ActorKind::User,
            name: "owner".into(),
            started_at: 0,
        })
        .unwrap();
    locker
        .verify_record(
            Kind::Sale,
            &serde_json::from_value(id.clone()).unwrap(),
            None,
            None,
        )
        .unwrap();
    (dispatcher, id)
}

fn patch(id: &Value, revision: i32) -> Value {
    json!({"kind":"sale","id":id,"revision":revision,"patch":{"close_price":"12400000.00"}})
}

#[track_caller]
fn problem(
    dispatcher: &mut Dispatcher,
    tool: &str,
    arguments: Value,
    code: &str,
    path: &str,
) -> Value {
    let reply = dispatcher.call(&caller(), tool, &arguments);
    assert!(reply.is_error, "{}", reply.body);
    reply.body["problems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|issue| issue["code"] == code && issue["path"] == path)
        .unwrap_or_else(|| panic!("{tool} expected {code} at {path}: {}", reply.body))
        .clone()
}

#[test]
fn get_record_returns_the_written_shape_with_derived() {
    let (mut dispatcher, id) = sale();
    let record = call(
        &mut dispatcher,
        "get_record",
        json!({"kind":"sale","id":id}),
    );
    assert_eq!(record["id"], id);
    assert_eq!(record["close_price"], "12500000.00");
    assert_eq!(record["close_date"], "2025-03-14");
    assert_eq!(record["revision"], 1);
    assert_eq!(record["review_status"], "unverified");
    assert_eq!(
        record["derived"]["price_per_building_area"],
        json!({"amount":"259.34","per":"square_feet"})
    );
    let observation = call(
        &mut dispatcher,
        "get_record",
        json!({"kind":"observation","id":record["observation_id"]}),
    );
    assert_eq!(
        observation["structures"][0]["building_area_total"],
        json!({"value":48200.0,"unit":"square_feet"})
    );
}

#[test]
fn lease_reads_back_net_effective_rent() {
    let (mut dispatcher, _, lease) = fixture();
    let id = write(&mut dispatcher, "record_leases", lease);
    let record = call(
        &mut dispatcher,
        "get_record",
        json!({"kind":"lease","id":id}),
    );
    assert_eq!(record["derived"]["net_effective_rent"]["amount"], "36.67");
}

#[test]
fn update_patches_and_bumps_revision() {
    let (mut dispatcher, id) = sale();
    assert_eq!(
        call(&mut dispatcher, "update_record", patch(&id, 1)),
        json!({"id":id,"revision":2,"review_reset":false})
    );
    let record = call(
        &mut dispatcher,
        "get_record",
        json!({"kind":"sale","id":id}),
    );
    assert_eq!(record["close_price"], "12400000.00");
    assert_eq!(record["revision"], 2);
}

#[test]
fn update_with_old_revision_is_stale() {
    let (mut dispatcher, id) = sale();
    call(&mut dispatcher, "update_record", patch(&id, 1));
    let issue = problem(
        &mut dispatcher,
        "update_record",
        patch(&id, 1),
        "stale_revision",
        "revision",
    );
    assert_eq!(issue["received"], 2);
    assert_eq!(
        issue["hint"],
        "Read the record again and reapply the change."
    );
}

#[test]
fn update_of_verified_record_needs_reset_review() {
    let (mut dispatcher, id) = verified();
    let mut request = patch(&id, 2);
    problem(
        &mut dispatcher,
        "update_record",
        request.clone(),
        "invalid_value",
        "reset_review",
    );
    request["reset_review"] = json!(true);
    assert_eq!(
        call(&mut dispatcher, "update_record", request)["review_reset"],
        true
    );
    assert_eq!(
        call(
            &mut dispatcher,
            "get_record",
            json!({"kind":"sale","id":id})
        )["review_status"],
        "unverified"
    );
}

#[test]
fn retract_hides_the_record() {
    let (mut dispatcher, id) = sale();
    let request = json!({"kind":"sale","id":id});
    assert_eq!(
        call(&mut dispatcher, "retract_record", request.clone()),
        json!({"id":id,"status":"retracted"})
    );
    problem(&mut dispatcher, "get_record", request, "not_found", "id");
    assert_eq!(
        call(&mut dispatcher, "search_records", json!({"kind":"sale"})),
        json!({"records":[],"count":0})
    );
}

#[test]
fn cannot_retract_a_verified_record() {
    let (mut dispatcher, id) = verified();
    problem(
        &mut dispatcher,
        "retract_record",
        json!({"kind":"sale","id":id}),
        "invalid_value",
        "id",
    );
}

#[test]
fn list_unverified_by_document_and_by_session() {
    let (mut dispatcher, mut sale, lease) = fixture();
    sale.as_object_mut().unwrap().remove("observation");
    let source = sale["source"]["source_record_id"].clone();
    write(&mut dispatcher, "record_sales", sale.clone());
    write(&mut dispatcher, "record_leases", lease);
    sale["source"]["source_record_id"] = document(&mut dispatcher, "second.pdf");
    sale["close_date"] = json!("2025-04-14");
    write(&mut dispatcher, "record_sales", sale.clone());
    let page = call(
        &mut dispatcher,
        "list_unverified",
        json!({"source_record_id":source}),
    );
    assert_eq!(page["count"], 2);
    assert!(
        page["records"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["source_record_id"] == source)
    );
    let second = Caller {
        name: "mcp:second".into(),
        started_at: complocker_core::clock::now_milliseconds(),
        ..caller()
    };
    sale["source"]["locator"] = json!("row 2");
    sale["close_date"] = json!("2025-05-14");
    let result = dispatcher.call(&second, "record_sales", &json!({"records":[sale]}));
    assert_eq!(
        result.body["results"][0]["status"], "created",
        "{}",
        result.body
    );
    let current = json!({"session":"current"});
    let reader = Caller {
        name: "mcp:never-wrote".into(),
        ..caller()
    };
    assert_eq!(
        dispatcher.call(&reader, "list_unverified", &current).body["count"],
        0
    );
    let page = dispatcher.call(&second, "list_unverified", &current);
    assert_eq!(page.body["count"], 1);
    assert_eq!(
        page.body["records"][0]["id"],
        result.body["results"][0]["id"]
    );
    let created_at = page.body["records"][0]["created_at"].as_i64().unwrap();
    for (started_at, count) in [(created_at, 1), (created_at + 1, 0)] {
        let session = Caller {
            started_at,
            ..second.clone()
        };
        assert_eq!(
            dispatcher.call(&session, "list_unverified", &current).body["count"],
            count
        );
    }
    assert_eq!(
        call(&mut dispatcher, "list_unverified", current)["count"],
        3
    );
}

#[test]
fn amount_search_requires_its_dimensions() {
    let (mut dispatcher, mut sale, _) = fixture();
    for (arguments, path) in [
        (json!({"kind":"sale","amount_minimum":"100"}), "currency"),
        (
            json!({"kind":"lease","currency":"USD","amount_minimum":"1"}),
            "amount_basis",
        ),
    ] {
        problem(
            &mut dispatcher,
            "search_records",
            arguments,
            "missing_required",
            path,
        );
    }
    let land = json!({"value":1000,"unit":"square_meters"});
    sale["observation"]["site"] = json!({"lot_size_area":land});
    let listing = json!({"property_id":sale["property_id"],"source":sale["source"],"currency":"USD","offering_type":"for_sale","standard_status":"active","on_market_date":"2025"});
    let id = write(&mut dispatcher, "record_sales", sale);
    let listing_id = write(&mut dispatcher, "record_listings", listing);
    let records = call(
        &mut dispatcher,
        "search_records",
        json!({"standard_status":"active"}),
    );
    assert_eq!(records["count"], 1);
    assert_eq!(records["records"][0]["id"], listing_id);
    let mut query = json!({"kind":"sale","per_area_unit":"square_meters","land_area_minimum":land,"land_area_maximum":land});
    let page = call(&mut dispatcher, "search_records", query.clone());
    assert_eq!(page["records"][0]["id"], id);
    assert_eq!(
        page["records"][0]["derived"]["price_per_building_area"]["per"],
        "square_meters"
    );
    for (field, value) in [("land_area_minimum", 1001), ("land_area_maximum", 999)] {
        query[field]["value"] = json!(value);
        assert_eq!(
            call(&mut dispatcher, "search_records", query.clone())["count"],
            0
        );
        query[field] = land.clone();
    }
}
