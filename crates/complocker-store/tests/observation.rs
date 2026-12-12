#![cfg(not(target_arch = "wasm32"))]

use complocker_core::{
    id::Id,
    input::{ObservationInput, PropertyInput},
    problem::ProblemCode,
    vocabulary::ActorKind,
};
use complocker_store::{Store, StoreError, WriteStatus, Written, schema::*};
use diesel::prelude::*;
use serde_json::{Value, from_value, json};

struct Directory(std::path::PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Fixture {
    store: Store,
    actor: Id,
    connection: SqliteConnection,
    input: ObservationInput,
    _directory: Directory,
}

impl Fixture {
    fn write(&mut self) -> Result<Written, StoreError> {
        self.store.write(&self.actor, |transaction| {
            transaction.write_observation(&self.input, "")
        })
    }

    fn changes(&mut self) -> i64 {
        change_log::table
            .count()
            .get_result(&mut self.connection)
            .unwrap()
    }
}

fn fixture(facts: Value) -> Fixture {
    let directory =
        Directory(std::env::temp_dir().join(format!("complocker-test-{}", Id::new_v7())));
    std::fs::create_dir(&directory.0).unwrap();
    let path = directory.0.join("test.sqlite");
    let path = path.to_str().unwrap();
    let mut store = Store::open(path).unwrap();
    let actor = store.actor(ActorKind::Mcp, "Intake").unwrap();
    let document = from_value(json!({
        "source_name": "County", "source_kind": "public_record",
        "file_name": "report.pdf", "byte_length": 100
    }))
    .unwrap();
    let (property, source) = store
        .write(&actor, |transaction| {
            let property = transaction
                .create_property(&PropertyInput::default())?
                .written
                .id;
            let source = transaction.register_document(&document)?.id;
            Ok((property, source))
        })
        .unwrap();
    let mut input = json!({
        "property_id": property, "source": {"source_record_id": source, "locator": "p. 3"},
        "method": "document", "as_of_date": "2025-03",
        "site": {"lot_size_area": {"value": 0.85, "unit": "acres"}},
        "structures": [{
            "kind": "building", "year_built": 1987,
            "building_area_total": {"value": 48200, "unit": "square_feet"}
        }]
    });
    input
        .as_object_mut()
        .unwrap()
        .extend(facts.as_object().unwrap().clone());
    Fixture {
        store,
        actor,
        connection: SqliteConnection::establish(path).unwrap(),
        input: from_value(input).unwrap(),
        _directory: directory,
    }
}

#[test]
fn observation_writes_measures_as_reported() {
    let mut example = fixture(json!({}));
    let before = example.changes();
    let written = example.write().unwrap();
    let source = example.input.source.source_record_id;
    assert_eq!(written.id, Id::derived(&source, "observation", "p. 3", ""));
    assert_eq!(example.changes(), before + 4);
    let connection = &mut example.connection;
    assert_eq!(
        observation::table
            .select((
                observation::review_status,
                observation::source_record_id,
                observation::as_of_date,
                observation::as_of_precision
            ))
            .first::<(String, String, String, String)>(connection)
            .unwrap(),
        (
            "unverified".into(),
            source.to_string(),
            "2025-03-01".into(),
            "month".into()
        )
    );
    assert_eq!(
        site_state::table
            .select((site_state::lot_size_area, site_state::lot_size_area_unit))
            .first::<(Option<f64>, Option<String>)>(connection)
            .unwrap(),
        (Some(0.85), Some("acres".into()))
    );
    assert_eq!(
        structure_state::table
            .select((
                structure_state::building_area_total,
                structure_state::building_area_total_unit,
                structure_state::year_built
            ))
            .first::<(Option<f64>, Option<String>, Option<i32>)>(connection)
            .unwrap(),
        (Some(48200.0), Some("square_feet".into()), Some(1987))
    );
}

#[test]
fn observation_replay_is_skipped() {
    let mut example = fixture(json!({
        "features":[{"category":"heating","code":"Forced Air"}],
        "structures":[{"kind":"building","valid_from_date":"1987-01-01","stories_total":-0.0}]
    }));
    let first = example.write().unwrap();
    assert_eq!(first.status, WriteStatus::Created);
    let count = example.changes();
    diesel::update(observation::table)
        .set((
            observation::review_status.eq("verified"),
            observation::revision.eq(2),
        ))
        .execute(&mut example.connection)
        .unwrap();
    diesel::update(structure::table)
        .set(structure::valid_from_date.eq("1986-12-01"))
        .execute(&mut example.connection)
        .unwrap();
    let replay = example.write().unwrap();
    assert_eq!(
        structure::table
            .select(structure::valid_from_date)
            .first::<Option<String>>(&mut example.connection)
            .unwrap()
            .as_deref(),
        Some("1986-12-01")
    );
    assert_eq!(replay.status, WriteStatus::SkippedDuplicate);
    assert_eq!(replay.revision, 2);
    assert_eq!(example.changes(), count);
    assert_eq!(
        observation::table
            .count()
            .get_result::<i64>(&mut example.connection)
            .unwrap(),
        1
    );
    example.input.facts.features[0].code = "Central".into();
    let StoreError::Problems(issues) = example.write().unwrap_err() else {
        panic!()
    };
    assert_eq!(issues[0].code, ProblemCode::LocatorConflict);
    assert_eq!(example.changes(), count);
    example.input.source.locator = None;
    assert_ne!(example.write().unwrap().id, example.write().unwrap().id);
}

#[test]
fn observation_locator_conflict_is_reported() {
    let mut example = fixture(json!({}));
    example.write().unwrap();
    let count = example.changes();
    example.input.facts.structures[0].year_built = Some(1988);
    let StoreError::Problems(issues) = example.write().unwrap_err() else {
        panic!()
    };
    assert_eq!(issues[0].code, ProblemCode::LocatorConflict);
    assert_eq!(issues[0].path, "source.locator");
    assert_eq!(
        issues[0].hint.as_deref(),
        Some(
            "This locator already holds a different observation. Give each record its own locator, such as 'p. 3 #2'."
        )
    );
    assert_eq!(example.changes(), count);
}

#[test]
fn standalone_observation_needs_a_date() {
    let mut example = fixture(json!({"as_of_date":null}));
    let StoreError::Problems(issues) = example.write().unwrap_err() else {
        panic!()
    };
    assert_eq!(issues[0].code, ProblemCode::MissingRequired);
    assert_eq!(issues[0].path, "as_of_date");

    example.input.facts.as_of_date =
        Some(complocker_core::date::PartialDate::parse("2025").unwrap());
    diesel::update(source_record::table)
        .set(source_record::deleted_at.eq(1))
        .execute(&mut example.connection)
        .unwrap();
    let StoreError::Problems(issues) = example.write().unwrap_err() else {
        panic!()
    };
    assert_eq!(issues[0].code, ProblemCode::NotFound);
    assert_eq!(issues[0].path, "source.source_record_id");
}

#[test]
fn feature_none_row_is_accepted() {
    let mut example = fixture(
        json!({"structures":[{"kind":"building","features":[{"category":"vehicle_storage","code":"none"}]}]}),
    );
    example.write().unwrap();
    assert_eq!(
        feature::table
            .select((feature::subject_kind, feature::code, feature::code_system))
            .load::<(String, String, Option<String>)>(&mut example.connection)
            .unwrap(),
        vec![("structure".into(), "none".into(), Some("complocker".into()))]
    );
}

#[test]
fn units_in_a_building_are_written_as_spaces() {
    let mut example = fixture(
        json!({"spaces":[{"identifier":"101","structure_ordinal":1},{"identifier":"102","structure_ordinal":1}]}),
    );
    example.write().unwrap();
    let connection = &mut example.connection;
    let building = structure::table
        .select(structure::id)
        .first::<String>(connection)
        .unwrap();
    assert_eq!(
        space::table
            .filter(space::structure_id.eq(building))
            .count()
            .get_result::<i64>(connection)
            .unwrap(),
        2
    );
    assert_eq!(
        space_state::table
            .count()
            .get_result::<i64>(connection)
            .unwrap(),
        2
    );
}

#[test]
fn residential_fields_are_stored_under_dictionary_names() {
    let mut example = fixture(json!({
        "structures": [{
            "kind": "building",
            "living_area": {"value": 1850, "unit": "square_feet"},
            "living_area_source": "Assessor",
            "bedrooms_total": 3, "bathrooms_full": 1, "bathrooms_three_quarter": 1,
            "bathrooms_half": 1, "architectural_style": ["Craftsman", "Bungalow"],
            "year_built_source": "Public Records"
        }],
        "common_interest": "Planned Development", "subdivision_name": "Ansley Park",
        "currency": "USD", "association_fee": {"amount": "250.00", "frequency": "Monthly"}
    }));
    example.write().unwrap();
    let connection = &mut example.connection;
    assert_eq!(
        structure_state::table
            .select((
                structure_state::living_area,
                structure_state::living_area_unit,
                structure_state::living_area_source,
                structure_state::bathrooms_three_quarter,
                structure_state::architectural_style,
                structure_state::year_built_source,
                structure_state::above_grade_finished_area
            ))
            .first::<(
                Option<f64>,
                Option<String>,
                Option<String>,
                Option<i32>,
                Option<String>,
                Option<String>,
                Option<f64>
            )>(connection)
            .unwrap(),
        (
            Some(1850.0),
            Some("square_feet".into()),
            Some("assessor".into()),
            Some(1),
            Some(r#"["craftsman","bungalow"]"#.into()),
            Some("public_records".into()),
            None
        )
    );
    assert_eq!(
        observation::table
            .select((
                observation::common_interest,
                observation::subdivision_name,
                observation::association_fee,
                observation::association_fee_frequency
            ))
            .first::<(Option<String>, Option<String>, Option<i64>, Option<String>)>(connection)
            .unwrap(),
        (
            Some("planned_development".into()),
            Some("Ansley Park".into()),
            Some(2_500_000),
            Some("monthly".into())
        )
    );
}

#[test]
fn feature_rows_record_their_code_system() {
    let mut example = fixture(json!({
        "features": [
            {"category": "heating", "code": "Forced Air"},
            {"category": "heating", "code": "Geo Exchange Loop"}
        ],
        "site": {"features": [{"category": "water_source", "code": "public"}]}
    }));
    example.input.facts.site.as_mut().unwrap().features[0].quantity = Some(f64::NAN);
    let StoreError::Problems(issues) = example.write().unwrap_err() else {
        panic!()
    };
    assert_eq!(issues[0].path, "site.features[0].quantity");
    example.input.facts.site.as_mut().unwrap().features[0].quantity = None;
    let written = example.write().unwrap();
    let rows = feature::table
        .order((feature::subject_kind, feature::sort_order))
        .select((feature::id, feature::code, feature::code_system))
        .load::<(String, String, Option<String>)>(&mut example.connection)
        .unwrap();
    let id = |role| Id::derived(&written.id, "feature", "p. 3", role).to_string();
    assert_eq!(
        rows,
        vec![
            (
                id("property:feature:0"),
                "forced_air".into(),
                Some("reso_data_dictionary".into())
            ),
            (
                id("property:feature:1"),
                "geo_exchange_loop".into(),
                Some("local:County".into())
            ),
            (
                id("site:feature:0"),
                "public".into(),
                Some("reso_data_dictionary".into())
            )
        ]
    );
}

fn linked_space() -> Fixture {
    let mut example = fixture(json!({
        "structures": [{"kind": "building", "ordinal": 1}, {"kind": "building", "ordinal": 2}],
        "spaces": [{"identifier": "101", "structure_ordinal": 1}]
    }));
    example.write().unwrap();
    example.input.facts.spaces[0].structure_ordinal = Some(2);
    example
}

#[test]
fn shared_space_rejects_a_conflicting_building() {
    let mut example = linked_space();
    example.input.source.locator = Some("p. 4".into());
    let count = example.changes();
    let StoreError::Problems(issues) = example.write().unwrap_err() else {
        panic!()
    };
    assert_eq!(issues[0].code, ProblemCode::InvalidValue);
    assert_eq!(issues[0].path, "spaces[0].structure_ordinal");
    assert_eq!(example.changes(), count);
}

#[test]
fn shared_space_replay_checks_the_building() {
    let mut example = linked_space();
    let count = example.changes();
    let StoreError::Problems(issues) = example.write().unwrap_err() else {
        panic!()
    };
    assert_eq!(issues[0].code, ProblemCode::LocatorConflict);
    assert_eq!(issues[0].path, "source.locator");
    assert_eq!(example.changes(), count);
}
