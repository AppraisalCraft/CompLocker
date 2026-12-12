#![cfg(not(target_arch = "wasm32"))]
#[allow(unused_imports, unused_macros)]
mod support;
use complocker_core::{id::Id, input::Kind, problem::ProblemCode};
use complocker_store::{BatchOptions, ItemStatus::*, StoreError};
use diesel::{prelude::*, sql_types::Text};
use serde_json::{Value, json};
use support::{Fixture, fixture};

fn sales(example: &Fixture) -> [Value; 3] {
    ["2025", "bad", "2024"].map(|date| {
        json!({
            "property_id":example.property,
            "source":{"source_record_id":example.source},
            "currency":"USD","close_date":date,"client_reference":date
        })
    })
}

#[test]
fn default_batch_keeps_good_records() {
    let mut example = fixture();
    let mut records = sales(&example);
    records[0]["special_listing_conditions"] = json!(["Short Sale", "Estate Sale - As Is"]);
    let results = example
        .store
        .intake_json(
            &example.actor,
            Kind::Sale,
            &records,
            &BatchOptions::default(),
        )
        .unwrap();
    assert_eq!(
        results.iter().map(|item| item.status).collect::<Vec<_>>(),
        [Created, Rejected, Created]
    );
    assert_eq!(results[0].problems.len(), 1);
    let note = &results[0].problems[0];
    assert_eq!(note.code, ProblemCode::NonStandardValue);
    assert_eq!(note.path, "records[0].special_listing_conditions[1]");
    assert_eq!(note.received, Some(json!("Estate Sale - As Is")));
    assert_eq!(results[1].client_reference.as_deref(), Some("bad"));
    assert_eq!(results[1].problems[0].path, "records[1].close_date");
    assert_eq!(example.read("count(*) FROM sale"), json!([2]));
}

#[test]
fn atomic_batch_rolls_back_on_one_rejection() {
    let mut example = fixture();
    let records = sales(&example);
    let options = BatchOptions {
        atomic: true,
        ..Default::default()
    };
    let results = example
        .store
        .intake_json(&example.actor, Kind::Sale, &records, &options)
        .unwrap();
    for (index, item) in results.iter().enumerate() {
        assert_eq!(item.status, Rejected);
        assert_eq!(item.problems.is_empty(), index != 1);
        assert!(item.id.is_none());
    }
    assert_eq!(example.read("count(*) FROM sale"), json!([0]));
    let results = example
        .store
        .intake_json(
            &example.actor,
            Kind::Sale,
            &[records[0].clone(), records[2].clone()],
            &options,
        )
        .unwrap();
    assert!(results.iter().all(|item| item.status == Created));
    assert_eq!(
        example.read("count(distinct transaction_id) FROM change_log WHERE table_name='sale'"),
        json!([1])
    );
}

#[test]
fn dry_run_validates_references_and_writes_nothing() {
    let mut example = fixture();
    let changes = example.read("count(*) FROM change_log");
    let [first, _, mut second] = sales(&example);
    second["property_id"] = json!(Id::new_v7());
    let results = example
        .store
        .intake_json(
            &example.actor,
            Kind::Sale,
            &[first, second],
            &BatchOptions {
                dry_run: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(results[0].status, Valid);
    assert_eq!(results[1].status, Rejected);
    assert_eq!(results[1].problems[0].path, "records[1].property_id");
    assert_eq!(results[1].problems[0].code, ProblemCode::NotFound);
    assert_eq!(example.read("count(*) FROM sale"), json!([0]));
    assert_eq!(example.read("count(*) FROM change_log"), changes);
}

#[test]
fn batch_over_100_is_rejected() {
    let mut example = fixture();
    let Err(StoreError::Problems(issues)) = example.store.intake_json(
        &example.actor,
        Kind::Sale,
        &vec![Value::Null; 101],
        &BatchOptions::default(),
    ) else {
        panic!()
    };
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].path, "records");
    assert_eq!(issues[0].code, ProblemCode::InvalidValue);
}

#[test]
fn per_record_on_duplicate_overrides_the_batch() {
    let mut example = fixture();
    let mut sale = sales(&example)[0].clone();
    sale["source"]["locator"] = json!("row 2");
    let options = BatchOptions::default();
    let records = [sale.clone()];
    example
        .store
        .intake_json(&example.actor, Kind::Sale, &records, &options)
        .unwrap();
    sale["on_duplicate"] = json!("create");
    let results = example
        .store
        .intake_json(
            &example.actor,
            Kind::Sale,
            &[records[0].clone(), sale],
            &options,
        )
        .unwrap();
    assert_eq!(results[0].status, SkippedDuplicate);
    assert_eq!(results[1].status, Created);
}

#[test]
fn observation_batches_go_through_the_same_path() {
    let mut example = fixture();
    let records = ["one", "two"].map(|locator| {
        json!({
            "property_id":example.property,"as_of_date":"2024","method":"document",
            "source":{"source_record_id":example.source,"locator":locator}
        })
    });
    let results = example
        .store
        .intake_json(
            &example.actor,
            Kind::Observation,
            &records,
            &BatchOptions::default(),
        )
        .unwrap();
    assert_eq!(results.len(), 2);
    assert!(
        results.iter().all(|item| item.status == Created),
        "{results:?}"
    );
}

fn replay_after_retraction(kind: Kind) {
    let mut example = fixture();
    let options = BatchOptions::default();
    let records = ["one", "two", "three"].map(|locator| {
        let mut input = match kind {
            Kind::Sale => json!({"currency":"USD","close_date":"2024"}),
            Kind::Observation => json!({"method":"document","as_of_date":"2024"}),
            _ => unreachable!(),
        };
        input["property_id"] = json!(example.property);
        input["source"] = json!({"source_record_id":example.source,"locator":locator});
        input
    });
    let original = example
        .store
        .intake_json(&example.actor, kind, &records[1..2], &options)
        .unwrap()[0]
        .id
        .unwrap();
    example
        .store
        .retract_record(&example.actor, kind, &original)
        .unwrap();
    let results = example
        .store
        .intake_json(&example.actor, kind, &records, &options)
        .unwrap();
    assert_eq!(
        results.iter().map(|item| item.status).collect::<Vec<_>>(),
        [Created, Rejected, Created]
    );
    let rejected = &results[1];
    assert!(rejected.id.is_none());
    assert_eq!(rejected.problems.len(), 1);
    assert_eq!(rejected.problems[0].code, ProblemCode::LocatorConflict);
    assert_eq!(rejected.problems[0].path, "records[1].source.locator");
    assert_eq!(
        example.read(&format!("count(*),count(deleted_at) FROM {kind}")),
        json!([3, 1])
    );
    assert!(matches!(
        example.store.get_record(kind, &original),
        Err(StoreError::Problems(issues)) if issues[0].code == ProblemCode::NotFound
    ));

    // An inaccessible live row gives the same diagnostic, with no data from the row.
    diesel::sql_query(
        "INSERT INTO locker(id,kind,name,created_at,updated_at)
                       VALUES('other','personal','Other',1,1)",
    )
    .execute(&mut example.connection)
    .unwrap();
    diesel::sql_query(format!(
        "UPDATE {kind} SET locker_id='other', source_locator='private' WHERE id=?"
    ))
    .bind::<Text, _>(results[0].id.unwrap().to_string())
    .execute(&mut example.connection)
    .unwrap();
    let retry = example
        .store
        .intake_json(&example.actor, kind, &records[..1], &options)
        .unwrap();
    let mut expected = rejected.clone();
    expected.index = 0;
    expected.problems[0].path = "records[0].source.locator".into();
    expected.problems[0].received = Some(json!("one"));
    assert_eq!(retry, [expected]);
}

#[test]
fn retracted_sale_replay_rejects_only_that_item() {
    replay_after_retraction(Kind::Sale);
}

#[test]
fn retracted_observation_replay_rejects_only_that_item() {
    replay_after_retraction(Kind::Observation);
}

#[test]
fn moving_linked_evidence_rejects_only_that_item() {
    let mut example = fixture();
    let mut records = sales(&example);
    let parent =
        example.read("parent_property_id FROM property WHERE parent_property_id IS NOT NULL");
    let original = json!({"property_id":example.property, "source":{"source_record_id":example.source,"locator":"sale one"},"close_date":"2023","currency":"USD","observation":{"method":"document"}});
    let result = example
        .store
        .intake_json(
            &example.actor,
            Kind::Sale,
            std::slice::from_ref(&original),
            &BatchOptions::default(),
        )
        .unwrap();
    assert_eq!(result[0].status, Created);
    records[1] = original;
    records[1].as_object_mut().unwrap().remove("observation");
    records[1]["property_id"] = parent[0].clone();
    records[1]["revision"] = json!(1);
    records[1]["on_duplicate"] = json!("update");
    let result = example
        .store
        .intake_json(
            &example.actor,
            Kind::Sale,
            &records,
            &BatchOptions::default(),
        )
        .unwrap();
    assert_eq!(
        result.iter().map(|item| item.status).collect::<Vec<_>>(),
        [Created, Rejected, Created]
    );
    assert_eq!(result[1].problems[0].path, "records[1].property_id");
}

#[test]
fn atomic_preview_checks_collisions_within_batch() {
    let mut example = fixture();
    let mut records = sales(&example);
    for item in &mut records {
        item["source"]["locator"] = json!("sale");
    }
    let result = example
        .store
        .intake_json(
            &example.actor,
            Kind::Sale,
            &[records[0].clone(), records[2].clone()],
            &BatchOptions {
                atomic: true,
                dry_run: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(result[1].status, Rejected);
    assert_eq!(result[1].problems[0].code, ProblemCode::LocatorConflict);
    assert_eq!(example.read("count(*) FROM sale"), json!([0]));
}
