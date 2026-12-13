mod support;
use serde_json::{Value, json};
use support::*;

fn square(west: f64) -> Value {
    json!({
        "type": "Polygon",
        "coordinates": [[[west, 33.0], [west + 1.0, 33.0], [west + 1.0, 34.0], [west, 34.0], [west, 33.0]]]
    })
}

fn problem(dispatcher: &mut complocker::Dispatcher, tool: &str, arguments: Value) -> Value {
    let reply = dispatcher.call(&caller(), tool, &arguments);
    assert!(reply.is_error, "{tool}: {}", reply.body);
    reply.body["problems"][0].clone()
}

#[test]
fn saving_then_reading_by_name_round_trips_the_canonical_boundary() {
    let (mut dispatcher, _, _) = fixture();
    let feature = json!({"type": "Feature", "properties": {}, "geometry": square(-84.3)});
    let saved = call(
        &mut dispatcher,
        "save_area",
        json!({"name": "Decatur City Schools", "category": "school_district", "boundary": feature}),
    );
    assert_eq!(saved["status"], "created", "{saved}");
    assert_eq!(saved["revision"], 1);
    assert_eq!(saved["summary"]["polygon_count"], 1);
    assert_eq!(saved["summary"]["position_count"], 5);
    let view = call(
        &mut dispatcher,
        "get_area",
        json!({"name": "decatur city schools"}),
    );
    assert_eq!(view["id"], saved["id"]);
    assert_eq!(view["revision"], 1);
    assert_eq!(view["name"], "Decatur City Schools");
    assert_eq!(view["category"], "school_district");
    assert_eq!(view["summary"], saved["summary"]);
    assert_eq!(
        view["boundary"],
        json!({"type": "MultiPolygon", "coordinates": [square(-84.3)["coordinates"]]})
    );
    let list = call(&mut dispatcher, "list_areas", json!({}));
    assert_eq!(list["count"], 1);
    assert_eq!(list["areas"][0]["id"], saved["id"]);
    assert!(list["areas"][0].get("boundary").is_none(), "{list}");
}

#[test]
fn a_dry_run_validates_without_saving() {
    let (mut dispatcher, _, _) = fixture();
    let reply = call(
        &mut dispatcher,
        "save_area",
        json!({"name": "Decatur", "boundary": square(-84.3), "dry_run": true}),
    );
    assert_eq!(reply["status"], "valid", "{reply}");
    assert_eq!(reply["summary"]["polygon_count"], 1);
    assert!(reply.get("id").is_none(), "{reply}");
    assert!(reply.get("revision").is_none(), "{reply}");
    let list = call(&mut dispatcher, "list_areas", json!({}));
    assert_eq!(list, json!({"areas": [], "count": 0}));
}

#[test]
fn unknown_fields_and_dry_run_deletions_are_rejected() {
    let (mut dispatcher, _, _) = fixture();
    let issue = problem(
        &mut dispatcher,
        "save_area",
        json!({"name": "Decatur", "boundary": square(-84.3), "color": "red"}),
    );
    assert_eq!(issue["code"], "invalid_value", "{issue}");
    let saved = call(
        &mut dispatcher,
        "save_area",
        json!({"name": "Decatur", "boundary": square(-84.3)}),
    );
    let issue = problem(
        &mut dispatcher,
        "delete_area",
        json!({"id": saved["id"], "revision": 1, "dry_run": true}),
    );
    assert_eq!(issue["code"], "invalid_value", "{issue}");
    assert_eq!(issue["path"], "dry_run", "{issue}");
    let issue = problem(
        &mut dispatcher,
        "save_area",
        json!({"name": "Decatur", "boundary": square(-84.3), "dry_run": "yes"}),
    );
    assert_eq!(issue["path"], "dry_run", "{issue}");
    assert_eq!(
        call(&mut dispatcher, "list_areas", json!({}))["count"],
        1,
        "the rejected deletion left the area in place"
    );
}

#[test]
fn replacing_an_area_at_its_revision_reports_an_update() {
    let (mut dispatcher, _, _) = fixture();
    let saved = call(
        &mut dispatcher,
        "save_area",
        json!({"name": "Decatur", "boundary": square(-84.3)}),
    );
    let replaced = call(
        &mut dispatcher,
        "save_area",
        json!({
            "id": saved["id"],
            "revision": saved["revision"],
            "name": "Decatur",
            "boundary": square(-84.0)
        }),
    );
    assert_eq!(replaced["status"], "updated", "{replaced}");
    assert_eq!(replaced["id"], saved["id"]);
    assert_eq!(replaced["revision"], 2);
}

#[test]
fn saving_a_second_area_with_the_same_name_is_a_possible_duplicate() {
    let (mut dispatcher, _, _) = fixture();
    call(
        &mut dispatcher,
        "save_area",
        json!({"name": "Decatur", "boundary": square(-84.3)}),
    );
    let issue = problem(
        &mut dispatcher,
        "save_area",
        json!({"name": "decatur", "boundary": square(-84.0)}),
    );
    assert_eq!(issue["code"], "possible_duplicate", "{issue}");
    assert_eq!(issue["path"], "name", "{issue}");
    assert_eq!(call(&mut dispatcher, "list_areas", json!({}))["count"], 1);
}

#[test]
fn deleting_an_area_returns_a_receipt() {
    let (mut dispatcher, _, _) = fixture();
    let saved = call(
        &mut dispatcher,
        "save_area",
        json!({"name": "Decatur", "boundary": square(-84.3)}),
    );
    let reply = call(
        &mut dispatcher,
        "delete_area",
        json!({"id": saved["id"], "revision": saved["revision"]}),
    );
    assert_eq!(reply, json!({"id": saved["id"], "status": "deleted"}));
    assert_eq!(call(&mut dispatcher, "list_areas", json!({}))["count"], 0);
}

#[test]
fn searching_properties_by_area_name_finds_the_one_inside() {
    let (mut dispatcher, _, _) = fixture();
    let inside = call(
        &mut dispatcher,
        "upsert_property",
        json!({"name": "Inside Plaza", "latitude": 33.5, "longitude": -83.8}),
    );
    call(
        &mut dispatcher,
        "upsert_property",
        json!({"name": "Outside Plaza", "latitude": 33.5, "longitude": -80.0}),
    );
    call(
        &mut dispatcher,
        "save_area",
        json!({"name": "Decatur", "boundary": square(-84.3)}),
    );
    let reply = call(
        &mut dispatcher,
        "search_properties",
        json!({"area": {"name": "Decatur"}}),
    );
    assert_eq!(reply["count"], 1, "{reply}");
    assert_eq!(reply["properties"][0]["property_id"], inside["property_id"]);
    assert_eq!(reply["properties"][0]["name"], "Inside Plaza");
    // The fixture's Midtown Tower has no coordinates.
    assert_eq!(reply["excluded_without_location"], 1, "{reply}");
}

#[test]
fn searching_records_in_a_viewport_counts_records_without_a_location() {
    let (mut dispatcher, sale, _) = fixture();
    write(&mut dispatcher, "record_sales", sale);
    let reply = call(
        &mut dispatcher,
        "search_records",
        json!({"viewport": {"west": -85.0, "south": 33.0, "east": -84.0, "north": 34.0}}),
    );
    assert_eq!(reply["count"], 0, "{reply}");
    assert_eq!(reply["excluded_without_location"], 1, "{reply}");
    let reply = call(&mut dispatcher, "search_records", json!({}));
    assert!(reply.get("excluded_without_location").is_none(), "{reply}");
}
