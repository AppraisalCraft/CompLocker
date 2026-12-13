#![cfg(feature = "test-support")]
#![cfg(not(target_arch = "wasm32"))]
#[path = "support/projections.rs"]
#[allow(dead_code)]
mod projections;
#[allow(unused_imports, unused_macros)]
mod support;
use complocker_core::{id::Id, input::*};
use diesel::prelude::*;
use serde_json::{Value, from_value, json};
use support::{Fixture, fixture};

fn move_property(example: &mut Fixture, id: &Id, revision: i32, latitude: f64, longitude: f64) {
    let input = PropertyInput {
        latitude: Some(latitude),
        longitude: Some(longitude),
        ..PropertyInput::default()
    };
    example
        .store
        .write(&example.actor, |transaction| {
            transaction.update_property(id, revision, &input)
        })
        .unwrap();
}

fn encloses(entry: [f64; 4], latitude: f64, longitude: f64) -> bool {
    let [
        minimum_longitude,
        maximum_longitude,
        minimum_latitude,
        maximum_latitude,
    ] = entry;
    minimum_longitude <= longitude
        && longitude <= maximum_longitude
        && minimum_latitude <= latitude
        && latitude <= maximum_latitude
        && maximum_longitude - minimum_longitude < 0.0001
        && maximum_latitude - minimum_latitude < 0.0001
}

fn entries_for(example: &mut Fixture, id: &Id) -> Vec<[f64; 4]> {
    example
        .store
        .location_entries()
        .into_iter()
        .filter(|(property, _)| *property == id.to_string())
        .map(|(_, entry)| entry)
        .collect()
}

fn assert_tables_agree(example: &mut Fixture) {
    let counts = example
        .read("(SELECT count(*) FROM property_location_key), (SELECT count(*) FROM property_location_tree) FROM local_metadata LIMIT 1");
    assert_eq!(counts[0], counts[1], "{counts}");
}

#[test]
fn properties_with_coordinates_get_one_entry() {
    let mut example = fixture();
    let before = example.store.location_entries().len();
    let located = example.property_at(Some(33.7866), Some(-84.3832));
    let unlocated = example.property_at(None, None);
    let entries = entries_for(&mut example, &located);
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert!(encloses(entries[0], 33.7866, -84.3832), "{entries:?}");
    assert!(entries_for(&mut example, &unlocated).is_empty());
    assert_eq!(example.store.location_entries().len(), before + 1);
    assert_tables_agree(&mut example);
}

#[test]
fn moving_or_clearing_a_point_updates_the_index() {
    let mut example = fixture();
    let first = example.property_at(Some(33.7866), Some(-84.3832));
    move_property(&mut example, &first, 1, 33.7490, -84.3880);
    let entries = entries_for(&mut example, &first);
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert!(encloses(entries[0], 33.7490, -84.3880), "{entries:?}");
    assert!(!encloses(entries[0], 33.7866, -84.3832), "{entries:?}");
    assert_tables_agree(&mut example);

    example
        .store
        .update_property_for_test(&first, "latitude = NULL");
    assert!(entries_for(&mut example, &first).is_empty());
    assert_tables_agree(&mut example);

    let second = example.property_at(Some(33.7700), Some(-84.3900));
    assert_eq!(entries_for(&mut example, &second).len(), 1);
    example
        .store
        .update_property_for_test(&second, &format!("merged_into_id = '{first}'"));
    assert!(entries_for(&mut example, &second).is_empty());
    assert_tables_agree(&mut example);

    let third = example.property_at(Some(33.7600), Some(-84.3950));
    assert_eq!(entries_for(&mut example, &third).len(), 1);
    example
        .store
        .update_property_for_test(&third, "deleted_at = 1");
    assert!(entries_for(&mut example, &third).is_empty());
    assert_tables_agree(&mut example);
}

#[test]
fn merged_properties_leave_the_comparable_index() {
    let mut example = fixture();
    let sale = example.sale();
    let other = example.property_at(None, None);
    assert_eq!(example.search(json!({})).len(), 1);
    let property = example.property;
    example
        .store
        .update_property_for_test(&property, &format!("merged_into_id = '{other}'"));
    let returns_sale = |results: Vec<Value>| {
        results
            .iter()
            .any(|result| result.to_string().contains(&sale.to_string()))
    };
    assert!(!returns_sale(example.search(json!({}))));
    example.store.rebuild_projections().unwrap();
    assert!(!returns_sale(example.search(json!({}))));
}

#[test]
fn merged_properties_never_appear() {
    let mut example = fixture();
    let surviving = example.property_at(Some(33.7866), Some(-84.3832));
    let merged = example.property_at(Some(33.7866), Some(-84.3832));
    let unlocated = example.property_at(None, None);
    let sale: NewSale =
        example.record(json!({"property_id": unlocated, "close_date": "2025-01-01"}));
    example
        .store
        .write(&example.actor, |transaction| {
            transaction.write_sale(&sale, OnDuplicate::Skip)
        })
        .unwrap();
    let viewport =
        json!({"viewport": {"west": -84.39, "south": 33.78, "east": -84.38, "north": 33.79}});
    let place_ids = |results: &complocker_store::PropertySearchResults| {
        results
            .properties
            .iter()
            .map(|place| place.property_id)
            .collect::<Vec<_>>()
    };
    let before = example.search_places(viewport.clone());
    assert!(place_ids(&before).contains(&merged));
    let records_before = example.search_results(viewport.clone());

    for property in [merged, unlocated] {
        example
            .store
            .update_property_for_test(&property, &format!("merged_into_id = '{surviving}'"));
    }
    for query in [json!({}), viewport.clone()] {
        let places = place_ids(&example.search_places(query));
        assert!(places.contains(&surviving), "{places:?}");
        assert!(!places.contains(&merged) && !places.contains(&unlocated));
    }
    let after = example.search_places(viewport.clone());
    assert_eq!(
        after.excluded_without_location,
        before.excluded_without_location.map(|count| count - 1)
    );
    let records_after = example.search_results(viewport);
    assert_eq!(
        records_after.excluded_without_location,
        records_before
            .excluded_without_location
            .map(|count| count - 1)
    );
}

#[test]
fn rebuild_restores_the_index() {
    let mut example = fixture();
    let located = example.property_at(Some(33.7866), Some(-84.3832));
    example.sale();
    let indexed = example.store.location_entries();
    diesel::sql_query("DELETE FROM property_location_tree")
        .execute(&mut example.connection)
        .unwrap();
    diesel::sql_query("DELETE FROM property_location_key")
        .execute(&mut example.connection)
        .unwrap();
    assert!(example.store.location_entries().is_empty());
    assert_eq!(example.store.rebuild_projections().unwrap(), 1);
    assert_eq!(example.store.location_entries(), indexed);
    let entries = entries_for(&mut example, &located);
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert!(encloses(entries[0], 33.7866, -84.3832), "{entries:?}");
    assert_tables_agree(&mut example);
}
