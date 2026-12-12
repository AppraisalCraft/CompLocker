#![cfg(not(target_arch = "wasm32"))]

use complocker_core::{
    catalog::AttributeDefinition,
    id::Id,
    input::{NewDocument, PropertyInput, SourceReference, StructureInput},
    money::Currency,
    problem::{Problem, ProblemCode},
    vocabulary::{ActorKind, PartyKind},
};
use complocker_store::{Store, StoreError, WriteStatus, schema::*};
use diesel::prelude::*;
use serde_json::{from_value, json};

struct Directory(std::path::PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn fixture() -> (Directory, Store, Id, SqliteConnection) {
    let directory =
        Directory(std::env::temp_dir().join(format!("complocker-test-{}", Id::new_v7())));
    std::fs::create_dir(&directory.0).unwrap();
    let path = directory.0.join("test.sqlite");
    let path = path.to_str().unwrap();
    let mut store = Store::open(path).unwrap();
    let actor = store.actor(ActorKind::Mcp, "Intake").unwrap();
    (
        directory,
        store,
        actor,
        SqliteConnection::establish(path).unwrap(),
    )
}

fn problem(error: StoreError, code: ProblemCode, path: &str) -> Problem {
    let StoreError::Problems(mut problems) = error else {
        panic!("{error}")
    };
    assert_eq!(problems.len(), 1);
    let issue = problems.pop().unwrap();
    assert_eq!(issue.code, code);
    assert_eq!(issue.path, path);
    issue
}

fn document_example() -> NewDocument {
    from_value(json!({
        "source_name": "County",
        "source_kind": "public_record",
        "file_name": "comps.pdf",
        "byte_length": 1000
    }))
    .unwrap()
}

#[test]
fn hashed_document_registration_is_idempotent() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let mut document = document_example();
    let hash = "ab".repeat(32);
    document.sha256 = Some(hash.clone());
    let first = store
        .write(&actor, |transaction| {
            transaction.register_document(&document)
        })
        .unwrap();
    assert_eq!(first.status, WriteStatus::Created);
    assert_eq!(first.id, Id::for_document(store.locker_id(), &hash));
    let count = change_log::table
        .count()
        .get_result::<i64>(&mut connection)
        .unwrap();
    document.source_name = "Other".into();
    let second = store
        .write(&actor, |transaction| {
            transaction.register_document(&document)
        })
        .unwrap();
    assert_eq!(second.status, WriteStatus::AlreadyRegistered);
    assert_eq!(second.id, first.id);
    assert_eq!(
        source_record::table
            .count()
            .get_result::<i64>(&mut connection)
            .unwrap(),
        1
    );
    assert_eq!(
        change_log::table
            .count()
            .get_result::<i64>(&mut connection)
            .unwrap(),
        count
    );
}

#[test]
fn document_metadata_is_stored() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let mut document = document_example();
    document.byte_length = Some(48213);
    document.document_date = Some(from_value(json!("2025-04")).unwrap());
    store
        .write(&actor, |transaction| {
            transaction.register_document(&document)
        })
        .unwrap();
    assert_eq!(
        source_record::table
            .select((
                source_record::byte_length,
                source_record::document_date,
                source_record::document_date_precision,
                source_record::capture_method
            ))
            .first::<(Option<i64>, Option<String>, String, String)>(&mut connection)
            .unwrap(),
        (
            Some(48213),
            Some("2025-04-01".into()),
            "month".into(),
            "language_model_extraction".into()
        )
    );
}

#[test]
fn unhashed_same_name_and_length_needs_a_decision() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let mut document = document_example();
    let mut register = |document: &NewDocument| {
        store.write(&actor, |transaction| {
            transaction.register_document(document)
        })
    };
    let first = register(&document).unwrap();
    assert_eq!(first.status, WriteStatus::Created);
    let issue = problem(
        register(&document).unwrap_err(),
        ProblemCode::PossibleDuplicate,
        "sha256",
    );
    assert_eq!(issue.received, Some(json!(first.id)));
    assert_eq!(
        issue.hint.as_deref(),
        Some(
            "Pass sha256, or reuse: true if this is the same file, or distinct: true if it is a different file."
        )
    );
    document.reuse = true;
    let second = register(&document).unwrap();
    assert_eq!(second.status, WriteStatus::AlreadyRegistered);
    assert_eq!(second.id, first.id);
    document.reuse = false;
    document.distinct = true;
    let third = register(&document).unwrap();
    assert_eq!(third.status, WriteStatus::Created);
    assert_ne!(third.id, first.id);
    assert_eq!(
        source_record::table
            .count()
            .get_result::<i64>(&mut connection)
            .unwrap(),
        2
    );
    assert_eq!(
        source::table
            .count()
            .get_result::<i64>(&mut connection)
            .unwrap(),
        1
    );
}

#[test]
fn create_property_writes_address_parcel_and_links() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let input = from_value(json!({
        "name": "Midtown Tower",
        "address": {
            "street_number": "1200",
            "street_name": "Peachtree",
            "street_suffix": "St",
            "street_dir_suffix": "NE",
            "city": "Atlanta",
            "region": "GA",
            "postal_code": "30309"
        },
        "parcel": {
            "jurisdiction_code": "US-GA/13121",
            "parcel_number": "17-0106-0005-012-3"
        }
    }))
    .unwrap();
    let result = store
        .write(&actor, |transaction| transaction.create_property(&input))
        .unwrap();
    assert_eq!(result.parcel_ids.len(), 1);
    assert_eq!(
        address::table
            .select((
                address::street_key,
                address::postal_key,
                address::locality_key,
                address::street_direction_suffix
            ))
            .first::<(
                Option<String>,
                Option<String>,
                Option<String>,
                Option<String>
            )>(&mut connection)
            .unwrap(),
        (
            Some("1200 PEACHTREE ST NE|".into()),
            Some("30309".into()),
            Some("ATLANTA GA".into()),
            Some("NE".into())
        )
    );
    assert_eq!(
        parcel::table
            .select(parcel::parcel_number_normalized)
            .first::<String>(&mut connection)
            .unwrap(),
        "17010600050123"
    );
    assert_eq!(
        property::table
            .select(property::name_normalized)
            .first::<Option<String>>(&mut connection)
            .unwrap()
            .as_deref(),
        Some("MIDTOWNTOWER")
    );
    let updated = store
        .write(&actor, |transaction| {
            transaction.update_property(&result.written.id, 1, &input)
        })
        .unwrap();
    assert_eq!(result.address_id, updated.address_id);
    assert_eq!(result.parcel_ids, updated.parcel_ids);
    assert_eq!(
        property_address::table
            .select(property_address::is_primary)
            .load::<bool>(&mut connection)
            .unwrap(),
        [true]
    );
    assert_eq!(
        property_parcel::table
            .count()
            .get_result::<i64>(&mut connection)
            .unwrap(),
        1
    );
}

#[test]
fn condominium_unit_links_to_its_project() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let parent = store
        .write(&actor, |transaction| {
            transaction.create_property(&PropertyInput::default())
        })
        .unwrap()
        .written
        .id;
    let mut input = PropertyInput {
        parent_property_id: Some(parent),
        ..Default::default()
    };
    let child = store
        .write(&actor, |transaction| transaction.create_property(&input))
        .unwrap();
    assert_eq!(
        property::table
            .find(child.written.id.to_string())
            .select(property::parent_property_id)
            .first::<Option<String>>(&mut connection)
            .unwrap(),
        Some(parent.to_string())
    );
    let other = Id::new_v7();
    let foreign = Id::new_v7();
    diesel::insert_into(locker::table)
        .values((
            locker::id.eq(other.to_string()),
            locker::name.eq("Other"),
            locker::kind.eq("personal"),
            locker::created_at.eq(1),
            locker::updated_at.eq(1),
        ))
        .execute(&mut connection)
        .unwrap();
    diesel::insert_into(property::table)
        .values((
            property::id.eq(foreign.to_string()),
            property::locker_id.eq(other.to_string()),
            property::created_at.eq(1),
            property::updated_at.eq(1),
        ))
        .execute(&mut connection)
        .unwrap();
    input.parent_property_id = Some(foreign);
    problem(
        store
            .write(&actor, |transaction| transaction.create_property(&input))
            .unwrap_err(),
        ProblemCode::NotFound,
        "parent_property_id",
    );
    diesel::update(property::table.find(parent.to_string()))
        .set(property::deleted_at.eq(1))
        .execute(&mut connection)
        .unwrap();
    input.parent_property_id = Some(parent);
    problem(
        store
            .write(&actor, |transaction| transaction.create_property(&input))
            .unwrap_err(),
        ProblemCode::NotFound,
        "parent_property_id",
    );
}

#[test]
fn several_identifiers_are_stored() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let mut input: PropertyInput = from_value(json!({
        "identifiers": [
            {
                "scheme": "universal_property_id",
                "value": "abc-123"
            }
        ],
        "parcel": {
            "jurisdiction_code": "US-GA/13121",
            "parcel_number": "11",
            "identifiers": [
                {
                    "scheme": "universal_parcel_id",
                    "value": "def-456"
                }
            ]
        }
    }))
    .unwrap();
    let result = store
        .write(&actor, |transaction| transaction.create_property(&input))
        .unwrap();
    store
        .write(&actor, |transaction| {
            transaction.update_property(&result.written.id, 1, &input)
        })
        .unwrap();
    assert_eq!(
        identifier::table
            .order(identifier::subject_kind)
            .select((
                identifier::subject_kind,
                identifier::subject_id,
                identifier::value_normalized
            ))
            .load::<(String, String, String)>(&mut connection)
            .unwrap(),
        [
            (
                "parcel".into(),
                result.parcel_ids[0].to_string(),
                "DEF456".into()
            ),
            (
                "property".into(),
                result.written.id.to_string(),
                "ABC123".into()
            )
        ]
    );
    input.identifiers = input.parcel.take().unwrap().identifiers;
    problem(
        store
            .write(&actor, |transaction| transaction.create_property(&input))
            .unwrap_err(),
        ProblemCode::MissingRequired,
        "parcel",
    );
    input.identifiers[0].scheme = "reso_listing_id".into();
    let issue = problem(
        store
            .write(&actor, |transaction| transaction.create_property(&input))
            .unwrap_err(),
        ProblemCode::InvalidValue,
        "identifiers[0].scheme",
    );
    assert_eq!(
        issue.hint.as_deref(),
        Some("Put listing identifiers on the listing.")
    );
}

#[test]
fn stale_revision_is_reported() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let input = from_value(json!({"name":"Midtown Tower"})).unwrap();
    let id = store
        .write(&actor, |transaction| transaction.create_property(&input))
        .unwrap()
        .written
        .id;
    let patch = PropertyInput {
        latitude: Some(30.0),
        ..Default::default()
    };
    let mut update = || {
        store.write(&actor, |transaction| {
            transaction.update_property(&id, 1, &patch)
        })
    };
    assert_eq!(update().unwrap().written.revision, 2);
    assert_eq!(
        problem(
            update().unwrap_err(),
            ProblemCode::StaleRevision,
            "base_revision"
        )
        .received,
        Some(json!(2))
    );
    assert_eq!(
        property::table
            .select((property::name, property::latitude))
            .first::<(Option<String>, Option<f64>)>(&mut connection)
            .unwrap(),
        (Some("Midtown Tower".into()), Some(30.0))
    );
    let changes = change_log::table
        .filter(change_log::row_id.eq(id.to_string()))
        .filter(change_log::operation.eq("update"))
        .select(change_log::patch)
        .load::<String>(&mut connection)
        .unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&changes[0]).unwrap(),
        json!({"latitude":[null,30.0]})
    );
}

#[test]
fn structure_lifecycle_dates_are_kept() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let mut input: StructureInput =
        from_value(json!({"kind":"dwelling","valid_to_date":"2020-05-01"})).unwrap();
    store
        .write(&actor, |transaction| {
            let id = transaction
                .create_property(&PropertyInput::default())?
                .written
                .id;
            let structure = transaction.ensure_structure(&id, &input)?;
            let unit = transaction.ensure_space(&id, Some(&structure), "A", "unit", None, None)?;
            assert_eq!(
                transaction.ensure_space(
                    &id,
                    Some(&structure),
                    "A",
                    "unit",
                    None,
                    input.valid_to_date.as_ref()
                )?,
                unit
            );
            input.valid_to_date = None;
            assert_eq!(transaction.ensure_structure(&id, &input)?, structure);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        structure::table
            .select(structure::valid_to_date)
            .first::<Option<String>>(&mut connection)
            .unwrap()
            .as_deref(),
        Some("2020-05-01")
    );
    assert_eq!(
        space::table
            .select((space::valid_to_date, space::revision))
            .first::<(Option<String>, i32)>(&mut connection)
            .unwrap(),
        (Some("2020-05-01".into()), 2)
    );
}

#[test]
fn portfolio_is_found_by_its_reference() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let input = from_value(json!({"reference":"Group 1","total_price":"100.25"})).unwrap();
    store
        .write(&actor, |transaction| {
            let source_reference = SourceReference {
                source_record_id: transaction.register_document(&document_example())?.id,
                locator: Some("P1".into()),
            };
            let currency = Currency::parse("USD")?;
            let id = transaction.ensure_portfolio(&source_reference, &currency, &input)?;
            assert_eq!(
                id,
                Id::derived(
                    &source_reference.source_record_id,
                    "sale_portfolio",
                    "Group 1",
                    ""
                )
            );
            assert_eq!(
                transaction.ensure_portfolio(&source_reference, &currency, &input)?,
                id
            );
            assert_eq!(
                transaction.ensure_party(PartyKind::Organization, "New Co.")?,
                transaction.ensure_party(PartyKind::Organization, "NEWCO")?
            );
            Ok(())
        })
        .unwrap();
    assert_eq!(
        sale_portfolio::table
            .select(sale_portfolio::total_price)
            .load::<Option<i64>>(&mut connection)
            .unwrap(),
        [Some(1002500)]
    );
}

#[test]
fn rating_cannot_be_defined_as_an_attribute() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let mut definition = AttributeDefinition {
        applies_to: "sale".into(),
        key: "sale.quality".into(),
        value_type: "text".into(),
        allowed: vec![],
        description: "Example".into(),
        example: json!("A"),
    };
    problem(
        store
            .write(&actor, |transaction| {
                transaction.define_attribute(&definition)
            })
            .unwrap_err(),
        ProblemCode::NotAFact,
        "key",
    );
    definition.applies_to = "address".into();
    definition.key = "address.block_code".into();
    let property =
        from_value(json!({"address":{"attributes":{"address.block_code":"A"}}})).unwrap();
    let rollback = store.write(&actor, |transaction| {
        transaction.define_attribute(&definition)?;
        Err::<(), _>(StoreError::Database("deliberate rollback".into()))
    });
    assert!(
        matches!(rollback,Err(StoreError::Database(message)) if message=="deliberate rollback")
    );
    assert!(
        store
            .catalog()
            .attribute("address", &definition.key)
            .is_none()
    );
    store
        .dry_run(&actor, |transaction| {
            transaction.define_attribute(&definition)
        })
        .unwrap();
    assert!(
        store
            .catalog()
            .attribute("address", &definition.key)
            .is_none()
    );
    assert!(
        store
            .write(&actor, |transaction| transaction.create_property(&property))
            .is_err()
    );
    store
        .write(&actor, |transaction| {
            transaction.define_attribute(&definition)
        })
        .unwrap();
    assert!(
        store
            .catalog()
            .attribute("address", &definition.key)
            .is_some()
    );
    store
        .write(&actor, |transaction| transaction.create_property(&property))
        .unwrap();
    let keys = address::table
        .select((
            address::street_key,
            address::postal_key,
            address::locality_key,
            address::attributes,
        ))
        .first::<(Option<String>, Option<String>, Option<String>, String)>(&mut connection)
        .unwrap();
    assert_eq!(
        keys,
        (
            None,
            None,
            None,
            json!({"address.block_code":"A"}).to_string()
        )
    );
}

#[test]
fn create_rejects_nonfinite_coordinates_without_writing() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let changes = change_log::table
        .count()
        .get_result::<i64>(&mut connection)
        .unwrap();
    let input = PropertyInput {
        latitude: Some(f64::NAN),
        ..Default::default()
    };
    problem(
        store
            .write(&actor, |transaction| transaction.create_property(&input))
            .unwrap_err(),
        ProblemCode::InvalidValue,
        "latitude",
    );
    assert_eq!(
        property::table
            .count()
            .get_result::<i64>(&mut connection)
            .unwrap(),
        0
    );
    assert_eq!(
        change_log::table
            .count()
            .get_result::<i64>(&mut connection)
            .unwrap(),
        changes
    );
}

#[test]
fn update_rejects_nonfinite_address_coordinates_without_changing_revision() {
    let (_directory, mut store, actor, mut connection) = fixture();
    let id = store
        .write(&actor, |transaction| {
            transaction.create_property(&PropertyInput::default())
        })
        .unwrap()
        .written
        .id;
    let changes = change_log::table
        .count()
        .get_result::<i64>(&mut connection)
        .unwrap();
    let input = PropertyInput {
        address: Some(complocker_core::input::AddressInput {
            longitude: Some(f64::INFINITY),
            ..Default::default()
        }),
        ..Default::default()
    };
    problem(
        store
            .write(&actor, |transaction| {
                transaction.update_property(&id, 1, &input)
            })
            .unwrap_err(),
        ProblemCode::InvalidValue,
        "address.longitude",
    );
    assert_eq!(
        property::table
            .find(id.to_string())
            .select(property::revision)
            .first::<i32>(&mut connection)
            .unwrap(),
        1
    );
    assert_eq!(
        change_log::table
            .count()
            .get_result::<i64>(&mut connection)
            .unwrap(),
        changes
    );
}

#[test]
fn empty_normalized_parcel_numbers_cannot_link_properties() {
    let (_directory, mut store, actor, mut connection) = fixture();
    for number in ["---", "???"] {
        let input = from_value(json!({
            "parcel": {"jurisdiction_code":"US-GA/13121","parcel_number":number}
        }))
        .unwrap();
        problem(
            store
                .write(&actor, |transaction| transaction.create_property(&input))
                .unwrap_err(),
            ProblemCode::InvalidValue,
            "parcel.parcel_number",
        );
    }
    assert_eq!(
        property_parcel::table
            .count()
            .get_result::<i64>(&mut connection)
            .unwrap(),
        0
    );
    assert_eq!(
        parcel::table
            .count()
            .get_result::<i64>(&mut connection)
            .unwrap(),
        0
    );
}

#[test]
fn attribute_preserves_its_label_and_writer() {
    let (_directory, mut store, _, mut connection) = fixture();
    let writer = store.actor(ActorKind::Import, "county-loader").unwrap();
    let definition = AttributeDefinition {
        applies_to: "sale".into(),
        key: "sale.registry_reference".into(),
        value_type: "text".into(),
        allowed: vec![],
        description: "Registry reference".into(),
        example: json!("Q-15"),
    };
    let id = store
        .write(&writer, |transaction| {
            transaction.define_attribute_with_label(&definition, "Reference")
        })
        .unwrap();
    let saved = field_definition::table
        .find(id.to_string())
        .select((field_definition::created_by, field_definition::label))
        .first::<(Option<String>, String)>(&mut connection)
        .unwrap();
    assert_eq!(saved, (Some(writer.to_string()), "Reference".into()));
}
