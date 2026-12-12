use complocker::{
    ActorKind, BatchOptions, Caller, Dispatcher, Id, ItemStatus, Kind, Locker, Money, NewSale,
    UnverifiedQuery,
};
use complocker_store::Store;
use serde_json::{Value, json};

fn caller() -> Caller {
    Caller {
        kind: ActorKind::Mcp,
        name: "mcp:example-agent".into(),
        started_at: 0,
    }
}

#[track_caller]
fn call(dispatcher: &mut Dispatcher, tool: &str, arguments: Value) -> Value {
    let reply = dispatcher.call(&caller(), tool, &arguments);
    assert!(!reply.is_error, "{tool}: {}", reply.body);
    reply.body
}

fn document(dispatcher: &mut Dispatcher, name: &str) -> Value {
    call(
        dispatcher,
        "register_source_document",
        json!({"file_name":name,"source_kind":"broker","source_name":"Midtown Brokerage"}),
    )["source_record_id"]
        .clone()
}

fn setup(locker: Locker) -> (Dispatcher, Value) {
    let mut dispatcher = Dispatcher::new(locker);
    let source = document(&mut dispatcher, "report.pdf");
    let property = call(
        &mut dispatcher,
        "upsert_property",
        json!({"name":"Midtown Tower"}),
    );
    let sale = json!({
        "client_reference":"comp 1","property_id":property["property_id"],
        "source":{"source_record_id":source,"locator":"p. 1 #1"},"currency":"USD",
        "close_price":"12500000.00","close_date":"2025-03-14",
        "special_listing_conditions":["Real Estate Owned"],
        "net_operating_income":"812500.00","capitalization_rate_percent":6.5,
        "observation":{"method":"document","structures":[{"kind":"building",
            "building_area_total":{"value":48200,"unit":"square_feet"},"year_built":1987}]},
        "parties":[{"name":"Example Bank NA","kind":"organization","role":"seller"}]
    });
    (dispatcher, sale)
}

fn fixture() -> (Dispatcher, Value) {
    setup(Locker::open_in_memory().unwrap())
}

#[track_caller]
fn record(dispatcher: &mut Dispatcher, arguments: Value) -> Value {
    call(dispatcher, "record_sales", arguments)
}

fn count(dispatcher: &mut Dispatcher, kind: &str) -> usize {
    dispatcher
        .locker()
        .list_unverified(&UnverifiedQuery::default())
        .unwrap()
        .records
        .iter()
        .filter(|row| row["kind"] == kind)
        .count()
}

#[track_caller]
fn problem<'a>(result: &'a Value, code: &str, path: &str) -> &'a Value {
    result["problems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|issue| issue["code"] == code && issue["path"] == path)
        .unwrap_or_else(|| panic!("missing {code} at {path}: {result}"))
}

fn mixed(sale: &Value) -> Value {
    let mut price = sale.clone();
    price["close_price"] = json!("8,250,000");
    price.as_object_mut().unwrap().remove("currency");
    let mut opinion = sale.clone();
    opinion["condition"] = json!("C3");
    json!({"records":[sale,price,opinion]})
}

#[test]
fn records_a_sale_as_stated_in_the_document() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("locker.sqlite");
    let (mut dispatcher, sale) = setup(Locker::open(&path).unwrap());
    let body = record(&mut dispatcher, json!({"records":[sale]}));
    let result = &body["results"][0];
    assert_eq!(result["status"], "created", "{body}");
    assert_eq!(result["client_reference"], "comp 1");
    assert_eq!(
        body["summary"],
        json!({"created":1,"updated":0,"skipped_duplicate":0,"valid":0,"rejected":0})
    );
    assert_eq!(
        body["next"],
        "Tell the user what was added; records stay unverified until they review them."
    );
    let mut store = Store::open(path.to_str().unwrap()).unwrap();
    let stored = store
        .get_record(
            Kind::Sale,
            &serde_json::from_value(result["id"].clone()).unwrap(),
        )
        .unwrap();
    assert_eq!(
        Money::parse(stored["close_price"].as_str().unwrap())
            .unwrap()
            .0,
        125_000_000_000
    );
    assert_eq!(
        Money::parse(stored["net_operating_income"].as_str().unwrap())
            .unwrap()
            .0,
        8_125_000_000
    );
    assert_eq!(stored["capitalization_rate_percent"], 6.5);
    assert_eq!(
        stored["special_listing_conditions"],
        json!(["real_estate_owned"])
    );
    assert_eq!(stored["review_status"], "unverified");
    assert_eq!(stored["parties"].as_array().unwrap().len(), 1);
    assert_eq!(stored["parties"][0]["role"], "seller");
    let observation = store
        .get_record(
            Kind::Observation,
            &serde_json::from_value(stored["observation_id"].clone()).unwrap(),
        )
        .unwrap();
    assert_eq!(
        observation["structures"][0]["building_area_total"],
        json!({"value":48200.0,"unit":"square_feet"})
    );
}

#[test]
fn mixed_batch_reports_per_record() {
    let (mut dispatcher, sale) = fixture();
    let body = record(&mut dispatcher, mixed(&sale));
    let results = &body["results"];
    assert_eq!(results[0]["status"], "created");
    assert_eq!(results[1]["status"], "rejected");
    assert_eq!(results[2]["status"], "rejected");
    problem(&results[1], "invalid_value", "records[1].close_price");
    problem(&results[1], "missing_required", "records[1].currency");
    problem(&results[2], "not_a_fact", "records[2].condition");
    assert_eq!(
        body["next"],
        "Fix the rejected records using each problem's path, expected and hint, then send only those again."
    );
    assert_eq!(count(&mut dispatcher, "sale"), 1);
}

#[test]
fn retrying_a_batch_creates_nothing_new() {
    let (mut dispatcher, sale) = fixture();
    let first = record(&mut dispatcher, json!({"records":[sale]}));
    let second = record(&mut dispatcher, json!({"records":[sale]}));
    let result = &second["results"][0];
    assert_eq!(result["status"], "skipped_duplicate", "{second}");
    assert_eq!(result["id"], first["results"][0]["id"]);
    assert_eq!(result["problems"], json!([]));
    assert_eq!(count(&mut dispatcher, "sale"), 1);
    assert_eq!(count(&mut dispatcher, "observation"), 1);
}

#[test]
fn two_records_with_one_locator_conflict() {
    let (mut dispatcher, mut sale) = fixture();
    sale["source"]["locator"] = json!("p. 3");
    let mut other = sale.clone();
    other["close_price"] = json!("12300000");
    let body = record(&mut dispatcher, json!({"records":[sale,other]}));
    assert_eq!(body["results"][0]["status"], "created");
    assert_eq!(body["results"][1]["status"], "rejected");
    problem(
        &body["results"][1],
        "locator_conflict",
        "records[1].source.locator",
    );
}

#[test]
fn same_sale_from_a_second_document_is_cited() {
    let (mut dispatcher, mut sale) = fixture();
    let first = record(&mut dispatcher, json!({"records":[sale]}));
    sale["source"]["source_record_id"] = document(&mut dispatcher, "second.pdf");
    let second = record(&mut dispatcher, json!({"records":[sale]}));
    let result = &second["results"][0];
    assert_eq!(result["status"], "skipped_duplicate", "{second}");
    assert_eq!(result["cited"], true);
    assert_eq!(result["problems"].as_array().unwrap().len(), 1);
    assert_eq!(result["problems"][0]["code"], "possible_duplicate");
    assert_eq!(result["problems"][0]["received"], first["results"][0]["id"]);
}

#[test]
fn update_through_on_duplicate_needs_revision_and_respects_review() {
    let (mut dispatcher, sale) = fixture();
    let first = record(&mut dispatcher, json!({"records":[sale]}));
    let mut arguments = json!({"records":[sale],"on_duplicate":"update"});
    arguments["records"][0]["close_price"] = json!("12300000");
    let missing = record(&mut dispatcher, arguments.clone());
    problem(
        &missing["results"][0],
        "missing_required",
        "records[0].revision",
    );
    arguments["records"][0]["revision"] = first["results"][0]["revision"].clone();
    let updated = record(&mut dispatcher, arguments.clone());
    assert_eq!(updated["results"][0]["status"], "updated", "{updated}");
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
            &serde_json::from_value(first["results"][0]["id"].clone()).unwrap(),
            None,
            None,
        )
        .unwrap();
    arguments["records"][0]["revision"] =
        json!(updated["results"][0]["revision"].as_i64().unwrap() + 1);
    arguments["records"][0]["close_price"] = json!("12400000");
    let rejected = record(&mut dispatcher, arguments.clone());
    problem(
        &rejected["results"][0],
        "invalid_value",
        "records[0].reset_review",
    );
    arguments["records"][0]["reset_review"] = json!(true);
    let reset = record(&mut dispatcher, arguments);
    assert_eq!(reset["results"][0]["status"], "updated", "{reset}");
    assert_eq!(reset["results"][0]["review_reset"], true);
}

#[test]
fn dry_run_and_atomic() {
    let (mut dispatcher, sale) = fixture();
    let preview = record(&mut dispatcher, json!({"records":[sale],"dry_run":true}));
    assert_eq!(preview["results"][0]["status"], "valid");
    assert_eq!(preview["summary"]["valid"], 1);
    assert_eq!(count(&mut dispatcher, "sale"), 0);
    let mut arguments = mixed(&sale);
    arguments["atomic"] = json!(true);
    let body = record(&mut dispatcher, arguments);
    assert_eq!(body["summary"]["rejected"], 3);
    assert_eq!(count(&mut dispatcher, "sale"), 0);
    assert_eq!(count(&mut dispatcher, "observation"), 0);
    let mut nonstandard = sale.clone();
    nonstandard["special_listing_conditions"] = json!(["Estate Sale - As Is"]);
    let preview = record(
        &mut dispatcher,
        json!({"records":[nonstandard],"dry_run":true}),
    );
    let typed = dispatcher
        .locker()
        .record_sales(
            &[serde_json::from_value(nonstandard).unwrap()],
            &BatchOptions {
                dry_run: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(typed.results[0].problems.len(), 1);
    assert_eq!(serde_json::to_value(typed).unwrap(), preview);
    let valid: NewSale = serde_json::from_value(sale).unwrap();
    let mut invalid = valid.clone();
    invalid.capitalization_rate_percent = Some(f64::NAN);
    let typed = dispatcher
        .locker()
        .record_sales(
            &[valid, invalid],
            &BatchOptions {
                atomic: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(typed.summary.rejected, 2);
    assert_eq!(typed.results[1].status, ItemStatus::Rejected);
    assert_eq!(typed.results[1].client_reference.as_deref(), Some("comp 1"));
    assert_eq!(
        typed.results[1].problems[0].path,
        "records[1].capitalization_rate_percent"
    );
    assert_eq!(count(&mut dispatcher, "sale"), 0);
}

#[test]
fn unknown_references_are_not_found() {
    let (mut dispatcher, mut sale) = fixture();
    let mut other = sale.clone();
    sale["property_id"] = json!(Id::new_v7());
    other["source"]["source_record_id"] = json!(Id::new_v7());
    let body = record(&mut dispatcher, json!({"records":[sale,other]}));
    problem(&body["results"][0], "not_found", "records[0].property_id");
    let issue = problem(
        &body["results"][1],
        "not_found",
        "records[1].source.source_record_id",
    );
    assert!(
        issue["hint"]
            .as_str()
            .unwrap()
            .contains("register_source_document")
    );
}

#[test]
fn portfolio_sale_is_recorded() {
    let (mut dispatcher, mut sale) = fixture();
    sale["price_basis"] = json!("allocated");
    let missing = record(&mut dispatcher, json!({"records":[sale]}));
    problem(
        &missing["results"][0],
        "missing_required",
        "records[0].portfolio",
    );
    sale["portfolio"] = json!({"reference":"portfolio 1"});
    let body = record(&mut dispatcher, json!({"records":[sale]}));
    assert_eq!(body["results"][0]["status"], "created", "{body}");
}

#[test]
fn every_record_rejected_is_still_a_completed_batch() {
    let (mut dispatcher, _) = fixture();
    let body = record(&mut dispatcher, json!({"records":[null,{},7]}));
    assert_eq!(body["summary"]["rejected"], 3);
    assert!(body.get("problems").is_none());
    for index in 0..3 {
        assert_eq!(body["results"][index]["index"], index);
        assert!(
            !body["results"][index]["problems"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn malformed_batch_is_an_error_reply() {
    let (mut dispatcher, _) = fixture();
    for arguments in [
        json!({"records":{}}),
        json!({"records":vec![Value::Null;101]}),
    ] {
        let reply = dispatcher.call(&caller(), "record_sales", &arguments);
        assert!(reply.is_error);
        problem(&reply.body, "invalid_value", "records");
    }
}
