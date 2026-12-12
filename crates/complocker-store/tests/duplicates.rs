#![cfg(not(target_arch = "wasm32"))]
mod support;
use complocker_core::{input::*, problem::ProblemCode, vocabulary::ActorKind};
use complocker_store::{WriteStatus::*, schema::sale};
use diesel::prelude::*;
use serde_json::json;
use support::{Fixture, fixture, problem, write};
fn sale(example: &Fixture) -> NewSale {
    let mut input: NewSale = example.record(json!({
        "close_date": "2024-06",
        "close_price": "123",
        "components": [
            {"kind": "other", "amount": "10"}
        ]
    }));
    input.source.locator = Some("p. 3".into());
    input
}

#[test]
fn replay_with_same_locator_is_skipped_silently() {
    let mut example = fixture();
    let mut input = sale(&example);
    input.observation =
        Some(serde_json::from_value(json!({"method":"document","site":{"zoning":"A"}})).unwrap());
    let first = write!(example, write_sale, input).unwrap();
    let changes = example.read("count(*) FROM change_log");
    let second = write!(example, write_sale, input).unwrap();
    assert_eq!(
        (first.status, second.status, first.id),
        (Created, SkippedDuplicate, second.id)
    );
    assert!(second.notes.is_empty());
    assert_eq!(example.read("count(*) FROM change_log"), changes);
    assert_eq!(
        example.read("count(*),(SELECT count(*) FROM sale_component) FROM sale"),
        json!([1, 1])
    );
    input
        .observation
        .as_mut()
        .unwrap()
        .facts
        .site
        .as_mut()
        .unwrap()
        .zoning = Some("B".into());
    problem(
        write!(example, write_sale, input),
        ProblemCode::LocatorConflict,
        "source.locator",
    );
}

#[test]
fn same_locator_different_content_is_a_conflict() {
    let mut example = fixture();
    let mut input = sale(&example);
    write!(example, write_sale, input).unwrap();
    input.close_price = None;
    problem(
        write!(example, write_sale, input),
        ProblemCode::LocatorConflict,
        "source.locator",
    );
    input = sale(&example);
    input.components = Some(vec![]);
    problem(
        write!(example, write_sale, input),
        ProblemCode::LocatorConflict,
        "source.locator",
    );
    assert_eq!(example.read("count(*) FROM sale"), json!([1]));
}

#[test]
fn similar_record_from_another_document_is_cited() {
    let mut example = fixture();
    let mut input = sale(&example);
    let first = write!(example, write_sale, input).unwrap();
    input.source.source_record_id = example.second;
    for _ in 0..2 {
        let result = write!(example, write_sale, input).unwrap();
        assert_eq!(
            (result.status, result.id, result.notes.len()),
            (SkippedDuplicate, first.id, 1)
        );
        assert_eq!(result.notes[0].code, ProblemCode::PossibleDuplicate);
        assert!(result.cited);
    }
    assert_eq!(
        example.read(
            "count(*),source_record_id,subject_id,note,(SELECT count(*) FROM sale) FROM citation"
        ),
        json!([1, example.second, first.id, "p. 3", 1])
    );
}

#[test]
fn similar_record_without_locator_from_same_document_is_skipped() {
    let mut example = fixture();
    let mut input = sale(&example);
    input.source.locator = None;
    write!(example, write_sale, input).unwrap();
    let result = write!(example, write_sale, input).unwrap();
    assert_eq!(result.status, SkippedDuplicate);
    assert!(!result.cited);
}

#[test]
fn missing_key_parts_never_match() {
    let mut example = fixture();
    for _ in 0..2 {
        assert_eq!(
            write!(
                example,
                write_sale,
                example.record(json!({"close_date":"2025"}))
            )
            .unwrap()
            .status,
            Created
        );
        assert_eq!(
            write!(
                example,
                write_transfer,
                example.record(
                    json!({"recorded_date":"2025-01-01","instrument_type":"warranty_deed"})
                )
            )
            .unwrap()
            .status,
            Created
        );
    }
}

#[test]
fn different_currency_or_precision_is_not_similar() {
    let mut example = fixture();
    for (date, currency) in [
        ("2024-06", "USD"),
        ("2024-06", "CAD"),
        ("2024-06-01", "USD"),
    ] {
        assert_eq!(
            write!(
                example,
                write_sale,
                example.record(json!({"close_date":date,"currency":currency,"close_price":"100"}))
            )
            .unwrap()
            .status,
            Created
        );
    }
}

#[test]
fn two_suites_with_identical_terms_are_distinct() {
    let mut example = fixture();
    for (identifier, status) in [
        ("210", Created),
        ("220", Created),
        ("210", SkippedDuplicate),
    ] {
        assert_eq!(
            write!(
                example,
                write_lease,
                example.record(json!({
                    "space": {"identifier": identifier},
                    "commencement_date": "2025-03",
                    "rent": {"amount": "38.50", "basis": "per_square_foot", "period": "year"}
                }))
            )
            .unwrap()
            .status,
            status
        );
    }
}

#[test]
fn create_keeps_both() {
    let mut example = fixture();
    let mut input = sale(&example);
    let first = write!(example, write_sale, input).unwrap();
    input.on_duplicate = Some(OnDuplicate::Create);
    let second = write!(example, write_sale, input).unwrap();
    assert_ne!(first.id, second.id);
    assert_eq!(second.status, Created);
    assert_eq!(example.read("count(*) FROM sale"), json!([2]));
}

#[test]
fn update_needs_revision() {
    let mut example = fixture();
    let mut input = sale(&example);
    write!(example, write_sale, input).unwrap();
    input.on_duplicate = Some(OnDuplicate::Update);
    problem(
        write!(example, write_sale, input),
        ProblemCode::MissingRequired,
        "revision",
    );
    input.revision = Some(1);
    input.remarks = Some("Corrected".into());
    let result = write!(example, write_sale, input).unwrap();
    assert_eq!((result.status, result.revision), (Updated, 2));
    assert_eq!(
        example.read("json(patch) FROM change_log WHERE table_name='sale' AND operation='update'"),
        json!([{"remarks":[null,"Corrected"]}])
    );
    problem(
        write!(example, write_sale, input),
        ProblemCode::StaleRevision,
        "revision",
    );
}

#[test]
fn update_replaces_children_by_id() {
    let mut example = fixture();
    let mut input: NewLease = example.record(json!({
        "terms": [
            {"kind": "abatement", "from_month": 1},
            {"kind": "abatement", "from_month": 2},
            {"kind": "abatement", "from_month": 3}
        ]
    }));
    input.source.locator = Some("lease".into());
    write!(example, write_lease, input).unwrap();
    let original = input.terms.clone();
    input.terms.as_mut().unwrap().pop();
    for revision in 1..=3 {
        input.revision = Some(revision);
        write!(example, write_lease, input, OnDuplicate::Update).unwrap();
        let live = if revision == 3 { 3 } else { 2 };
        assert_eq!(
            example.read("count(*),sum(deleted_at IS NULL) FROM lease_term"),
            json!([3, live])
        );
        input.terms = if revision == 1 {
            None
        } else {
            original.clone()
        };
    }
}

#[test]
fn agent_cannot_silently_change_a_verified_record() {
    let mut example = fixture();
    let mut input = sale(&example);
    let owner = example.store.actor(ActorKind::User, "Owner").unwrap();
    example
        .store
        .write(&owner, |transaction| {
            transaction.write_sale(&input, OnDuplicate::Skip)
        })
        .unwrap();
    // Seed the state that the verification operation will set.
    diesel::update(sale::table)
        .set(sale::review_status.eq("verified"))
        .execute(&mut example.connection)
        .unwrap();
    input.revision = Some(1);
    input.close_price = None;
    problem(
        write!(example, write_sale, input, OnDuplicate::Update),
        ProblemCode::InvalidValue,
        "reset_review",
    );
    input.reset_review = Some(true);
    let result = write!(example, write_sale, input, OnDuplicate::Update).unwrap();
    assert!(result.review_reset);
    assert_eq!(result.status, Updated);
    assert_eq!(
        example.read("review_status FROM sale"),
        json!(["unverified"])
    );
}

#[test]
fn update_from_another_document_retains_original_citation() {
    let mut example = fixture();
    let mut input = sale(&example);
    let first = write!(example, write_sale, input).unwrap();
    input.source.source_record_id = example.second;
    input.source.locator = Some("row 4".into());
    input.on_duplicate = Some(OnDuplicate::Update);
    input.revision = Some(1);
    let result = write!(example, write_sale, input).unwrap();
    assert_eq!(result.id, first.id);
    assert_eq!(result.status, Updated);
    assert_eq!(
        example.read("count(*),source_record_id,subject_id,note FROM citation"),
        json!([1, example.source, first.id, "p. 3"])
    );
}

#[test]
fn replacement_document_locator_still_detects_conflicting_replays() {
    let mut example = fixture();
    let mut input = sale(&example);
    let first = write!(example, write_sale, input).unwrap();
    input.source.source_record_id = example.second;
    input.source.locator = Some("row 4".into());
    input.on_duplicate = Some(OnDuplicate::Update);
    input.revision = Some(1);
    write!(example, write_sale, input).unwrap();
    input.on_duplicate = None;
    input.revision = None;
    let replay = write!(example, write_sale, input).unwrap();
    assert_eq!(replay.id, first.id);
    assert_eq!(replay.status, SkippedDuplicate);
    input.close_price = Some("222".parse().unwrap());
    input.source.locator = Some(" Row  4 ".into());
    problem(
        write!(example, write_sale, input),
        ProblemCode::LocatorConflict,
        "source.locator",
    );
    assert_eq!(example.read("count(*) FROM sale"), json!([1]));
}
