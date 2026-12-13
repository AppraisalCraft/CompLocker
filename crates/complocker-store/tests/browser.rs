#![cfg(target_arch = "wasm32")]
use complocker_core::{input::PropertyInput, vocabulary::ActorKind};
use complocker_store::{PropertySearchQuery, Store};
use serde_json::{from_value, json};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

fn located(latitude: f64, longitude: f64) -> PropertyInput {
    PropertyInput {
        latitude: Some(latitude),
        longitude: Some(longitude),
        ..PropertyInput::default()
    }
}

#[wasm_bindgen_test]
fn location_index_works_in_the_browser() {
    // The migrations create the R*Tree virtual table in the browser build of SQLite.
    let mut store = Store::open_in_memory().unwrap();
    let actor = store.actor(ActorKind::Mcp, "Intake").unwrap();
    let first = store
        .write(&actor, |transaction| {
            transaction.create_property(&located(33.7866, -84.3832))
        })
        .unwrap()
        .written;
    store
        .write(&actor, |transaction| {
            transaction.create_property(&PropertyInput::default())
        })
        .unwrap();
    let query: PropertySearchQuery = from_value(json!({
        "viewport": {"west": -84.3832, "south": 33.78, "east": -84.30, "north": 33.79}
    }))
    .unwrap();

    let results = store.search_properties(&query).unwrap();
    let found = results
        .properties
        .iter()
        .map(|place| place.property_id)
        .collect::<Vec<_>>();
    assert_eq!(found, [first.id]);
    assert_eq!(results.excluded_without_location, Some(1));

    store
        .write(&actor, |transaction| {
            transaction.update_property(&first.id, first.revision, &located(40.0, -75.0))
        })
        .unwrap();
    assert!(
        store
            .search_properties(&query)
            .unwrap()
            .properties
            .is_empty()
    );

    store
        .dry_run(&actor, |transaction| {
            transaction.create_property(&located(33.7866, -84.3500))
        })
        .unwrap();
    assert!(
        store
            .search_properties(&query)
            .unwrap()
            .properties
            .is_empty()
    );
}
