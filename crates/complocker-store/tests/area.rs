#![cfg(not(target_arch = "wasm32"))]
#[allow(unused_imports, unused_macros)]
mod support;
use complocker_core::{
    geography::{AreaDeletion, AreaInput, AreaReference, AreaSummary, AreaView},
    id::Id,
    problem::ProblemCode,
};
use complocker_store::{StoreError, WriteStatus, Written};
use serde_json::{Value, json};
use support::{Fixture, fixture};

fn square(west: f64) -> Value {
    json!({
        "type": "Polygon",
        "coordinates": [[[west, 33.0], [west + 1.0, 33.0], [west + 1.0, 34.0], [west, 34.0], [west, 33.0]]]
    })
}

fn input(name: &str, boundary: Value) -> AreaInput {
    AreaInput {
        id: None,
        revision: None,
        name: name.into(),
        category: None,
        description: None,
        boundary,
        source_record_id: None,
    }
}

fn save(example: &mut Fixture, area: &AreaInput) -> Result<(Written, AreaSummary), StoreError> {
    example
        .store
        .write(&example.actor, |transaction| transaction.save_area(area))
}

fn delete(example: &mut Fixture, id: Id, revision: i32) -> Result<(), StoreError> {
    example.store.write(&example.actor, |transaction| {
        transaction.delete_area(&AreaDeletion { id, revision })
    })
}

fn by_name(example: &mut Fixture, name: &str) -> Result<AreaView, StoreError> {
    example.store.get_area(&AreaReference {
        id: None,
        name: Some(name.into()),
    })
}

fn problem<T: std::fmt::Debug>(
    result: Result<T, StoreError>,
    code: ProblemCode,
    path: &str,
) -> complocker_core::problem::Problem {
    let Err(StoreError::Problems(issues)) = result else {
        panic!("{result:?}")
    };
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].code, code, "{issues:?}");
    assert_eq!(issues[0].path, path, "{issues:?}");
    issues[0].clone()
}

fn change_count(example: &mut Fixture) -> i64 {
    example.read("count(*) FROM change_log")[0]
        .as_i64()
        .unwrap()
}

#[test]
fn saving_an_area_writes_canonical_text_and_a_change_log_row() {
    let mut example = fixture();
    let feature = json!({"type": "Feature", "properties": {}, "geometry": square(-84.3)});
    let (written, summary) = save(&mut example, &input("Decatur City Schools", feature)).unwrap();
    assert_eq!(written.status, WriteStatus::Created);
    assert_eq!(written.revision, 1);
    assert_eq!(summary.polygon_count, 1);
    let view = by_name(&mut example, "decatur city schools!").unwrap();
    assert_eq!(view.listing.id, written.id);
    assert_eq!(view.summary.polygon_count, 1);
    assert_eq!(view.summary.position_count, 5);
    assert_eq!(view.boundary["type"], "MultiPolygon");
    assert_eq!(
        view.boundary["coordinates"],
        json!([square(-84.3)["coordinates"]])
    );
    let stored = example.read(&format!(
        "boundary_geojson FROM area WHERE id = '{}'",
        written.id
    ));
    assert!(
        stored[0]
            .as_str()
            .unwrap()
            .starts_with(r#"{"type":"MultiPolygon","coordinates":"#)
    );
    assert_eq!(
        example.read(&format!(
            "count(*) FROM change_log WHERE table_name = 'area' AND operation = 'insert' AND row_id = '{}'",
            written.id
        )),
        json!([1])
    );
}

#[test]
fn area_names_keep_letters_and_digits_and_allow_short_names() {
    let mut example = fixture();
    let short = save(&mut example, &input("CBD", square(-84.0))).unwrap().0;
    let german = save(&mut example, &input("Straße 5½", square(-83.0)))
        .unwrap()
        .0;
    for (id, normalized) in [(short.id, "CBD"), (german.id, "STRASSE5½")] {
        assert_eq!(
            example.read(&format!("name_normalized FROM area WHERE id = '{id}'")),
            json!([normalized])
        );
    }
    assert_eq!(by_name(&mut example, "cbd").unwrap().listing.id, short.id);
    assert_eq!(
        by_name(&mut example, "strasse 5½").unwrap().listing.id,
        german.id
    );
    problem(
        save(&mut example, &input(" - ", square(-82.0))),
        ProblemCode::InvalidValue,
        "name",
    );
    problem(by_name(&mut example, " - "), ProblemCode::NotFound, "name");
}

#[test]
fn saving_a_taken_name_reports_the_existing_area() {
    let mut example = fixture();
    let first = save(&mut example, &input("Decatur City Schools", square(-84.3)))
        .unwrap()
        .0;
    let issue = problem(
        save(&mut example, &input("Decatur City Schools", square(-84.2))),
        ProblemCode::PossibleDuplicate,
        "name",
    );
    let hint = issue.hint.unwrap();
    assert!(hint.contains(&first.id.to_string()), "{hint}");
    assert!(hint.contains("revision 1"), "{hint}");
}

#[test]
fn replacing_by_id_needs_the_current_revision() {
    let mut example = fixture();
    let mut area = input("Market", square(-84.3));
    area.description = Some("Old".into());
    let first = save(&mut example, &area).unwrap().0;
    let mut replacement = input("Market", square(-84.2));
    replacement.id = Some(first.id);
    replacement.revision = Some(1);
    let (updated, _) = save(&mut example, &replacement).unwrap();
    assert_eq!(updated.status, WriteStatus::Updated);
    assert_eq!(updated.revision, 2);
    assert_eq!(
        example.read(&format!("description FROM area WHERE id = '{}'", first.id)),
        json!([null])
    );
    let patch = example.read(&format!(
        "patch FROM change_log WHERE row_id = '{}' AND operation = 'update'",
        first.id
    ));
    let patch: Value = serde_json::from_str(patch[0].as_str().unwrap()).unwrap();
    assert!(patch.get("boundary_geojson").is_some(), "{patch}");
    assert!(patch.get("description").is_some(), "{patch}");

    let before = change_count(&mut example);
    problem(
        save(&mut example, &replacement),
        ProblemCode::StaleRevision,
        "revision",
    );
    assert_eq!(change_count(&mut example), before);

    let mut no_revision = replacement.clone();
    no_revision.revision = None;
    problem(
        save(&mut example, &no_revision),
        ProblemCode::MissingRequired,
        "revision",
    );
    let mut no_id = replacement.clone();
    no_id.id = None;
    problem(
        save(&mut example, &no_id),
        ProblemCode::MissingRequired,
        "id",
    );
    let mut unknown = replacement.clone();
    unknown.id = Some(Id::new_v7());
    problem(save(&mut example, &unknown), ProblemCode::NotFound, "id");

    let other = save(&mut example, &input("Other", square(-83.0)))
        .unwrap()
        .0;
    let mut rename = input("market!", square(-83.0));
    rename.id = Some(other.id);
    rename.revision = Some(1);
    problem(
        save(&mut example, &rename),
        ProblemCode::PossibleDuplicate,
        "name",
    );
}

#[test]
fn an_unchanged_boundary_adds_no_boundary_to_the_patch() {
    let mut example = fixture();
    let first = save(&mut example, &input("Market", square(-84.3)))
        .unwrap()
        .0;
    let mut replacement = input("Market", square(-84.3));
    replacement.id = Some(first.id);
    replacement.revision = Some(1);
    replacement.description = Some("New".into());
    save(&mut example, &replacement).unwrap();
    let patch = example.read(&format!(
        "patch FROM change_log WHERE row_id = '{}' AND operation = 'update'",
        first.id
    ));
    let patch: Value = serde_json::from_str(patch[0].as_str().unwrap()).unwrap();
    assert!(patch.get("description").is_some(), "{patch}");
    assert!(patch.get("boundary_geojson").is_none(), "{patch}");
}

#[test]
fn deleted_areas_free_their_name_and_disappear() {
    let mut example = fixture();
    let first = save(&mut example, &input("Market", square(-84.3)))
        .unwrap()
        .0;
    let before = change_count(&mut example);
    problem(
        delete(&mut example, first.id, 2),
        ProblemCode::StaleRevision,
        "revision",
    );
    assert_eq!(change_count(&mut example), before);

    delete(&mut example, first.id, 1).unwrap();
    let row = example.read(&format!(
        "deleted_at IS NOT NULL, revision FROM area WHERE id = '{}'",
        first.id
    ));
    assert_eq!(row, json!([1, 2]));
    assert_eq!(change_count(&mut example), before + 1);
    assert_eq!(
        example.read(&format!(
            "count(*), max(operation) FROM change_log WHERE row_id = '{}' AND base_revision = 1",
            first.id
        )),
        json!([1, "delete"])
    );
    assert!(example.store.list_areas().unwrap().is_empty());
    problem(
        by_name(&mut example, "Market"),
        ProblemCode::NotFound,
        "name",
    );
    problem(
        delete(&mut example, first.id, 2),
        ProblemCode::NotFound,
        "id",
    );
    let again = save(&mut example, &input("Market", square(-84.3)))
        .unwrap()
        .0;
    assert_eq!(again.status, WriteStatus::Created);
    assert_ne!(again.id, first.id);
}

#[test]
fn unknown_source_documents_are_rejected() {
    let mut example = fixture();
    let mut area = input("Market", square(-84.3));
    area.source_record_id = Some(Id::new_v7());
    problem(
        save(&mut example, &area),
        ProblemCode::NotFound,
        "source_record_id",
    );
    area.source_record_id = Some(example.source);
    save(&mut example, &area).unwrap();
}

#[test]
fn invalid_boundaries_surface_core_problems() {
    let mut example = fixture();
    let before = change_count(&mut example);
    let unclosed = json!({
        "type": "Polygon",
        "coordinates": [[[-84.0, 33.0], [-83.0, 33.0], [-83.0, 34.0], [-84.0, 34.0]]]
    });
    problem(
        save(&mut example, &input("Market", unclosed)),
        ProblemCode::InvalidValue,
        "boundary.coordinates[0]",
    );
    assert_eq!(change_count(&mut example), before);
    assert_eq!(example.read("count(*) FROM area"), json!([0]));
}

#[test]
fn get_area_requires_exactly_one_of_id_or_name() {
    let mut example = fixture();
    problem(
        example.store.get_area(&AreaReference::default()),
        ProblemCode::MissingRequired,
        "id",
    );
    problem(
        example.store.get_area(&AreaReference {
            id: Some(Id::new_v7()),
            name: Some("Market".into()),
        }),
        ProblemCode::InvalidValue,
        "name",
    );
}

#[test]
fn listing_is_ordered_by_normalized_name() {
    let mut example = fixture();
    save(&mut example, &input("beta", square(-84.0))).unwrap();
    save(&mut example, &input("Alpha", square(-83.0))).unwrap();
    let names: Vec<String> = example
        .store
        .list_areas()
        .unwrap()
        .into_iter()
        .map(|area| area.name)
        .collect();
    assert_eq!(names, ["Alpha", "beta"]);
}
