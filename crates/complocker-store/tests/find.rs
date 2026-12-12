#![cfg(not(target_arch = "wasm32"))]
mod support;

use complocker_core::{
    input::*,
    matching::{Confidence::*, MatchReason::*},
};
use complocker_store::{Candidate, PropertyQuery};
use diesel::{RunQueryDsl, sql_query};
use serde_json::{from_value, json};
use support::{Fixture, fixture, write};

const ADDRESS: &str = "1200 Peachtree St NE, Atlanta, GA 30309";
const UNIVERSAL_PARCEL_ID: &str = "urn:reso:upi:2.0:US:13121:17010600050123";

fn building() -> Fixture {
    let mut example = fixture();
    // Keep the original example with a unit as a deleted near match.
    sql_query("UPDATE property SET deleted_at=1")
        .execute(&mut example.connection)
        .unwrap();
    let input = from_value(json!({
        "name":"Midtown Tower","address":{"unparsed_address":ADDRESS},
        "latitude":0.0,"longitude":179.9999,
        "parcel":{"jurisdiction_code":"US-GA/13121","parcel_number":"17-0106-0005-012-3",
        "identifiers":[{"scheme":"universal_parcel_id","value":UNIVERSAL_PARCEL_ID}]},
        "identifiers":[{"scheme":"vendor_id","namespace":"county","value":"MT-40"}]
    }))
    .unwrap();
    let created = example
        .store
        .write(&example.actor, |transaction| {
            transaction.create_property(&input)
        })
        .unwrap();
    example.property = created.written.id;
    example.parcel = created.parcel_ids[0];
    example
}

fn parcel_query() -> PropertyQuery {
    PropertyQuery {
        parcel: Some(
            from_value(
                json!({"jurisdiction_code":"US-GA/13121","parcel_number":"17 0106 0005 0123"}),
            )
            .unwrap(),
        ),
        ..Default::default()
    }
}

fn address_matches(line: &str) -> Vec<Candidate> {
    building()
        .store
        .find_property(&PropertyQuery {
            address: Some(AddressInput {
                unparsed_address: Some(line.into()),
                ..Default::default()
            }),
            ..Default::default()
        })
        .unwrap()
}

#[test]
fn finds_by_parcel_across_formatting() {
    let mut example = building();
    let mut query = parcel_query();
    let matches = example.store.find_property(&query).unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].property_id, example.property);
    assert_eq!((matches[0].reason, matches[0].confidence), (Parcel, High));
    assert_eq!(matches[0].parcel_ids, [example.parcel]);
    query.identifier = Some(
        from_value(json!({"scheme":"vendor_id","namespace":"county","value":"mt40"})).unwrap(),
    );
    let matches = example.store.find_property(&query).unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].reason, Identifier);
    query.identifier.as_mut().unwrap().namespace = None;
    assert_eq!(
        example.store.find_property(&query).unwrap()[0].reason,
        Parcel
    );
}

#[test]
fn finds_by_address_variant() {
    let matches = address_matches("1200 Peachtree Street Northeast, Atlanta, GA 30309");
    assert_eq!(matches.len(), 1);
    assert_eq!(
        (matches[0].reason, matches[0].confidence),
        (Address, Medium)
    );
    assert_eq!(matches[0].address.as_deref(), Some(ADDRESS));
    assert_eq!(matches[0].name.as_deref(), Some("Midtown Tower"));
}

#[test]
fn finds_by_address_when_only_one_side_has_a_postal_code() {
    let matches = address_matches("1200 Peachtree St NE, Atlanta, GA");
    assert_eq!(
        (matches[0].reason, matches[0].confidence),
        (Address, Medium)
    );
}

#[test]
fn street_only_match_is_low_confidence() {
    let matches = address_matches("1200 Peachtree St NE");
    assert_eq!(
        (matches[0].reason, matches[0].confidence),
        (AddressStreetOnly, Low)
    );
}

#[test]
fn conflicting_postal_code_is_not_a_match() {
    assert!(address_matches("1200 Peachtree St NE, Atlanta, GA 30318").is_empty());
}

#[test]
fn unit_mismatch_is_not_an_address_match() {
    assert!(address_matches("1200 Peachtree St NE Suite 1400, Atlanta, GA 30309").is_empty());
}

#[test]
fn insufficient_address_matches_nothing() {
    assert!(address_matches("Peachtree St, Atlanta").is_empty());
}

#[test]
fn finds_by_name_at_low_confidence() {
    let mut example = building();
    let mut query = PropertyQuery {
        name: Some("MIDTOWN TOWER".into()),
        ..Default::default()
    };
    let matches = example.store.find_property(&query).unwrap();
    assert_eq!((matches[0].reason, matches[0].confidence), (Name, Low));
    query.name = Some("Tower".into());
    assert!(example.store.find_property(&query).unwrap().is_empty());
}

#[test]
fn nearby_is_low_confidence_and_bounded() {
    let mut example = building();
    let mut query = PropertyQuery {
        latitude: Some(0.0),
        longitude: Some(-179.99983),
        ..Default::default()
    };
    let matches = example.store.find_property(&query).unwrap();
    assert_eq!((matches[0].reason, matches[0].confidence), (Nearby, Low));
    assert!((matches[0].distance_meters.unwrap() - 30.0).abs() < 0.1);
    query.longitude = Some(179.9999);
    for latitude in [0.0005, 0.00072] {
        query.latitude = Some(latitude);
        assert!(example.store.find_property(&query).unwrap().is_empty());
    }
    sql_query("UPDATE property SET latitude=89.9999,longitude=0 WHERE deleted_at IS NULL")
        .execute(&mut example.connection)
        .unwrap();
    query.latitude = Some(89.9997);
    assert_eq!(example.store.find_property(&query).unwrap().len(), 1);
}

#[test]
fn merged_property_resolves_to_its_survivor() {
    let mut example = building();
    let survivor = example
        .store
        .write(&example.actor, |transaction| {
            transaction.create_property(&PropertyInput {
                name: Some("Other name".into()),
                ..Default::default()
            })
        })
        .unwrap()
        .written
        .id;
    sql_query(format!(
        "UPDATE property SET merged_into_id='{survivor}' WHERE id='{}'",
        example.property
    ))
    .execute(&mut example.connection)
    .unwrap();
    let query = PropertyQuery {
        name: Some("Other name".into()),
        ..parcel_query()
    };
    let matches = example.store.find_property(&query).unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].property_id, survivor);
    assert_eq!(matches[0].reason, Parcel);
    assert_eq!(matches[0].name.as_deref(), Some("Other name"));
    sql_query(format!(
        "UPDATE property SET merged_into_id='{}' WHERE id='{survivor}'",
        example.property
    ))
    .execute(&mut example.connection)
    .unwrap();
    assert!(example.store.find_property(&query).unwrap().is_empty());
}

#[test]
fn summary_counts_evidence() {
    let mut example = building();
    for date in ["2024", "2025"] {
        write!(
            example,
            write_sale,
            example.record(json!({"close_date":date}))
        )
        .unwrap();
    }
    write!(
        example,
        write_lease,
        example.record(json!({"commencement_date":"2025"}))
    )
    .unwrap();
    let observation = from_value(json!({
        "property_id":example.property,
        "source":{"source_record_id":example.source},
        "method":"document",
        "as_of_date":"2025",
        "site":{"lot_size_area":{"value":1,"unit":"acres"}}
    }))
    .unwrap();
    example
        .store
        .write(&example.actor, |transaction| {
            transaction.write_observation(&observation, "")
        })
        .unwrap();
    assert_eq!(
        example.store.find_property(&parcel_query()).unwrap()[0].summary,
        "2 sales, 1 lease, 1 observation"
    );
    sql_query("INSERT INTO locker(id,kind,name,created_at,updated_at) VALUES('other','personal','Other',1,1)")
        .execute(&mut example.connection).unwrap();
    sql_query("UPDATE sale SET locker_id='other'")
        .execute(&mut example.connection)
        .unwrap();
    sql_query("UPDATE lease SET deleted_at=1")
        .execute(&mut example.connection)
        .unwrap();
    assert_eq!(
        example.store.find_property(&parcel_query()).unwrap()[0].summary,
        "1 observation"
    );
    sql_query("UPDATE property_parcel SET locker_id='other'")
        .execute(&mut example.connection)
        .unwrap();
    assert!(
        example
            .store
            .find_property(&parcel_query())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn universal_parcel_id_ranks_like_a_parcel_match() {
    let mut example = building();
    let query = PropertyQuery {
        identifier: Some(
            from_value(json!({"scheme":"universal_parcel_id","value":UNIVERSAL_PARCEL_ID}))
                .unwrap(),
        ),
        ..Default::default()
    };
    let before = example.read("count(*),count(merged_into_id) FROM property");
    let matches = example.store.find_property(&query).unwrap();
    assert_eq!((matches[0].reason, matches[0].confidence), (Parcel, High));
    assert_eq!(matches[0].property_id, example.property);
    assert_eq!(
        example.read("count(*),count(merged_into_id) FROM property"),
        before
    );
    sql_query("UPDATE parcel SET deleted_at=1")
        .execute(&mut example.connection)
        .unwrap();
    assert!(example.store.find_property(&query).unwrap().is_empty());
}
