#![cfg(not(target_arch = "wasm32"))]
#[path = "support/projections.rs"]
mod projections;
mod support;
use complocker_core::{
    id::Id,
    input::*,
    resolver::{StateStatus, Subject, Value as Fact},
};
use serde_json::{Value, from_value, json};
use support::{Fixture, fixture};

#[test]
fn sale_without_its_own_observation_carries_state_forward() {
    let mut example = fixture();
    example.observe("2020-03-14");
    example.sale();
    assert_eq!(
        example.read("kind, amount, year_built, state_status, locker_id FROM comparable_index"),
        json!([
            "sale",
            125_000_000_000_i64,
            1987,
            "carried",
            example.store.locker_id()
        ])
    );
    assert!(
        (example.read("building_area_square_meters FROM comparable_index")[0]
            .as_f64()
            .unwrap()
            - 4477.926528)
            .abs()
            < 1e-8
    );
}

#[test]
fn backdated_observation_updates_search_in_the_same_transaction() {
    let mut example = fixture();
    example.sale();
    assert_eq!(example.search(json!({}))[0]["state_status"], "none");
    example.observe("2024-01-10");
    let results = example.search(json!({}));
    assert_eq!(results[0]["state_status"], "carried");
    assert_eq!(
        results[0]["building_area"],
        json!({"value":48200.0,"unit":"square_feet"})
    );
    example.reopen();
    assert_eq!(example.search(json!({})), results);
    assert_eq!(example.store.rebuild_projections().unwrap(), 1);
    assert_eq!(example.search(json!({})), results);
}

#[test]
fn property_rename_updates_text_search() {
    let mut example = fixture();
    example.sale();
    for (revision, name) in [(1, "Midtown Tower"), (2, "Peachtree Center")] {
        let mut input = PropertyInput::default();
        input.name = Some(name.into());
        example
            .store
            .write(&example.actor, |transaction| {
                transaction.update_property(&example.property, revision, &input)
            })
            .unwrap();
        assert_eq!(
            example.search(json!({"text":"center"})).len(),
            (revision - 1) as usize
        );
    }
    assert!(example.search(json!({"text":"tower"})).is_empty());
}

#[test]
fn undated_event_is_indexed_as_undated() {
    let mut example = fixture();
    support::write!(
        example,
        write_listing,
        example.record(json!({"offering_type":"for_sale","standard_status":"active"}))
    )
    .unwrap();
    assert_eq!(
        example.read("event_date,state_status FROM comparable_index"),
        json!([null, "undated"])
    );
}

#[test]
fn retract_removes_the_index_row() {
    let mut example = fixture();
    let sale = example.sale();
    example
        .store
        .retract_record(&example.actor, Kind::Sale, &sale)
        .unwrap();
    for table in ["comparable_index", "resolved_state", "search_full_text"] {
        assert_eq!(example.read(&format!("count(*) FROM {table}")), json!([0]));
    }
}

#[test]
fn resolver_version_change_rebuilds_on_open() {
    use diesel::RunQueryDsl;
    let mut example = fixture();
    example.sale();
    example.store.set_metadata("resolver_version", "1").unwrap();
    diesel::sql_query("DELETE FROM comparable_index")
        .execute(&mut example.connection)
        .unwrap();
    example.reopen();
    assert_eq!(example.read("count(*) FROM comparable_index"), json!([1]));
    assert_eq!(
        example.store.get_metadata("resolver_version").unwrap(),
        Some(complocker_core::resolver::RESOLVER_VERSION.to_string())
    );
}

#[test]
fn resolve_for_sums_units() {
    let mut example = fixture();
    let sale = example.sale();
    let spaces: Vec<_> = (1..=3)
        .map(|number| {
            json!({
                "identifier":number.to_string(),
                "structure_ordinal":1,
                "rentable_area":{"value":100,"unit":"square_feet"}
            })
        })
        .collect();
    let input = from_value(json!({
        "property_id":example.property,
        "source":{"source_record_id":example.second},
        "method":"document",
        "as_of_date":"2024-01-10",
        "structures":[{"kind":"building","number_of_units_total":3}],
        "spaces":spaces
    }))
    .unwrap();
    example
        .store
        .write(&example.actor, |transaction| {
            transaction.write_observation(&input, "")
        })
        .unwrap();
    let state = example.store.resolve_for(Kind::Sale, &sale, false).unwrap();
    assert!(
        state
            .fields
            .iter()
            .any(|field| matches!(field.subject, Subject::Structure(_))
                && field.name == "rentable_area"
                && field.summed_units == 3
                && matches!(field.value,Fact::Area(area) if area.value==300.0))
    );
    assert_eq!(
        example.search(json!({}))[0]["building_area"]["value"],
        300.0
    );
}

#[test]
fn later_observations_require_opt_in() {
    let mut example = fixture();
    let sale = example.sale();
    example.observe("2026");
    assert_eq!(example.search(json!({}))[0]["state_status"], "none");
    assert_eq!(
        example.store.get_record(Kind::Sale, &sale).unwrap()["derived"],
        json!({})
    );
    assert_eq!(
        example
            .store
            .resolve_for(Kind::Sale, &sale, true)
            .unwrap()
            .status,
        StateStatus::Later
    );
    assert_eq!(
        example
            .store
            .get_record_with(Kind::Sale, &sale, None, true)
            .unwrap()["derived"]["price_per_building_area"]["amount"],
        "259.34"
    );
}

#[test]
fn failed_refresh_rolls_back_evidence_and_previous_index() {
    use diesel::RunQueryDsl;
    let mut example = fixture();
    example.sale();
    let before = example.search(json!({}));
    diesel::sql_query(
        "CREATE UNIQUE INDEX force_projection_conflict ON comparable_index(property_id)",
    )
    .execute(&mut example.connection)
    .unwrap();
    let input = example.record(json!({"close_date":"2024","close_price":"1"}));
    let result = support::write!(example, write_sale, input);
    assert!(
        matches!(result,Err(complocker_store::StoreError::Database(message)) if message.contains("UNIQUE"))
    );
    assert_eq!(example.read("count(*) FROM sale"), json!([1]));
    assert_eq!(example.search(json!({})), before);
}

#[test]
fn rebuilding_is_scoped_to_the_store_locker() {
    use diesel::connection::SimpleConnection;
    let mut example = fixture();
    example.sale();
    example
        .connection
        .batch_execute(
            "
INSERT INTO comparable_index(id,locker_id,kind,evidence_id,property_id,state_status,review_status)
VALUES('other','other','sale','other','other','none','unverified');
INSERT INTO resolved_state(id,locker_id,property_id,resolver_version,state)
VALUES('other','other','other',1,'{}');
INSERT INTO search_full_text(record_reference,locker_id,property_id,body)
VALUES('other','other','other','Peachtree');",
        )
        .unwrap();
    assert_eq!(example.store.rebuild_projections().unwrap(), 1);
    for table in ["comparable_index", "resolved_state", "search_full_text"] {
        assert_eq!(
            example.read(&format!("count(*) FROM {table} WHERE locker_id='other'")),
            json!([1])
        );
    }
    assert_eq!(example.search(json!({"text":"Peachtree"})).len(), 1);
}

#[test]
fn parcel_only_assessment_remains_readable_without_a_property_projection() {
    let mut example = fixture();
    let input =
        example.record(json!({"tax_year":2025,"property_id":null,"parcel_id":example.parcel}));
    let assessment = support::write!(example, write_assessment, input).unwrap();
    assert_eq!(
        example
            .store
            .get_record(Kind::Assessment, &assessment.id)
            .unwrap()["parcel_id"],
        json!(example.parcel)
    );
    assert_eq!(
        example.store.list_unverified(&Default::default()).unwrap()[0]["id"],
        json!(assessment.id)
    );
    assert!(example.search(json!({})).is_empty());
}

#[test]
fn additional_evidence_uses_its_own_dates_and_amounts() {
    let mut example = fixture();
    support::write!(
        example,
        write_rent_observation,
        example.record(json!({
            "observed_date":"2025-10-01",
            "unit_type":"suite",
            "rate_type":"asking",
            "rate":{"amount":"2000","basis":"total","period":"month"}
        }))
    )
    .unwrap();
    support::write!(
        example,
        write_operating_statement,
        example.record(json!({
            "period_end_date":"2024-12-31",
            "basis":"actual",
            "net_operating_income":"90123.4567"
        }))
    )
    .unwrap();
    support::write!(
        example,
        write_transfer,
        example.record(json!({"instrument_type":"warranty_deed","instrument_date":"2024-12-20","consideration":"12345"}))
    )
    .unwrap();
    support::write!(
        example,
        write_assessment,
        example.record(json!({"tax_year":2023,"assessed_total":"8900"}))
    )
    .unwrap();
    for (kind, date, amount) in [
        ("rent_observation", "2025-10-01", "2000.00"),
        ("operating_statement", "2024-12-31", "90123.4567"),
        ("transfer", "2024-12-20", "12345.00"),
        ("assessment", "2023", "8900.00"),
    ] {
        let rows = example.search(json!({"kind":kind}));
        assert_eq!(rows[0]["event_date"], date);
        assert_eq!(rows[0]["amount"], amount);
    }
}

#[test]
fn parent_update_rebuilds_a_child_projection() {
    use diesel::RunQueryDsl;
    let mut example = fixture();
    example.sale();
    let parent = from_value(
        example.read("parent_property_id FROM property WHERE parent_property_id IS NOT NULL")[0]
            .clone(),
    )
    .unwrap();
    diesel::sql_query("DELETE FROM comparable_index")
        .execute(&mut example.connection)
        .unwrap();
    let update = PropertyInput {
        name: Some("New parent name".into()),
        ..Default::default()
    };
    example
        .store
        .write(&example.actor, |transaction| {
            transaction.update_property(&parent, 1, &update)
        })
        .unwrap();
    assert_eq!(example.search(json!({})).len(), 1);
}

#[test]
fn moving_sale_to_an_earlier_property_clears_both_projections_first() {
    let mut example = fixture();
    let mut later = example
        .store
        .write(&example.actor, |transaction| {
            transaction.create_property(&PropertyInput::default())
        })
        .unwrap()
        .written
        .id;
    if later < example.property {
        std::mem::swap(&mut later, &mut example.property);
    }
    let sale = support::write!(
        example,
        write_sale,
        example.record(json!({"property_id":later,"close_date":"2025-01-01"}))
    )
    .unwrap();
    example
        .store
        .update_record(
            &example.actor,
            Kind::Sale,
            &sale.id,
            1,
            &json!({"property_id":example.property}),
            false,
        )
        .unwrap();
    assert!(example.search(json!({"property_id":later})).is_empty());
    let results = example.search(json!({"property_id":example.property}));
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["id"], json!(sale.id));
    assert_eq!(example.read("count(*) FROM search_full_text"), json!([1]));
}

#[test]
fn invalid_tax_year_rejects_only_its_batch_item() {
    use complocker_store::ItemStatus::{Created, Rejected};
    let mut example = fixture();
    let records=[2025,-1,10000].map(|year|json!({
        "property_id":example.property,
        "source":{"source_record_id":example.source,"locator":year.to_string()},"currency":"USD","tax_year":year
    }));
    let results = example
        .store
        .intake_json(
            &example.actor,
            Kind::Assessment,
            &records,
            &Default::default(),
        )
        .unwrap();
    assert_eq!(results[0].status, Created);
    for index in [1, 2] {
        assert_eq!(results[index].status, Rejected);
        assert_eq!(
            results[index].problems[0].path,
            format!("records[{index}].tax_year")
        );
    }
    assert_eq!(example.search(json!({})).len(), 1);
}

#[test]
fn carried_association_fee_keeps_its_reported_currency() {
    let mut example = fixture();
    let sale = example.sale();
    let fee = support::write!(
        example,
        write_observation,
        example.record(json!({
            "as_of_date":"2023", "method":"document",
            "association_fee":{"amount":"200","frequency":"monthly"}
        })),
        ""
    )
    .unwrap();
    support::write!(
        example,
        write_observation,
        example.record(json!({"as_of_date":"2024","method":"document","currency":"CAD"})),
        ""
    )
    .unwrap();
    let state = example.store.resolve_for(Kind::Sale, &sale, false).unwrap();
    for name in ["association_fee", "association_fee_frequency", "currency"] {
        let field = state
            .fields
            .iter()
            .find(|field| field.name == name)
            .unwrap();
        assert_eq!(field.observation_id, fee.id, "{name}");
        if name == "currency" {
            assert_eq!(field.value, Fact::Text("USD".into()));
        }
    }
}

#[test]
fn lease_metrics_require_a_complete_monthly_schedule() {
    for (terms, expected) in [
        (
            json!([{"kind":"base_rent","from_month":3,"to_month":4,"rent":"50"}]),
            Value::Null,
        ),
        (
            json!([{"kind":"abatement","from_month":1,"to_month":2,"abatement_percent":100}]),
            Value::Null,
        ),
        (
            json!([
                {"kind":"base_rent","from_month":5,"to_month":12,"rent":"100"},
                {"kind":"base_rent","from_month":3,"to_month":4,"rent":"50"}
            ]),
            json!("91.67"),
        ),
    ] {
        let mut example = fixture();
        let lease = support::write!(
            example,
            write_lease,
            example.record(json!({
                "rent":{"amount":"100","basis":"total","period":"month"},
                "term_months":12, "terms":terms
            }))
        )
        .unwrap();
        let record = example.store.get_record(Kind::Lease, &lease.id).unwrap();
        let search = example.search(json!({"kind":"lease"}));
        assert_eq!(record["derived"], search[0]["derived"]);
        assert_eq!(
            record["derived"]["net_effective_rent"]["amount"], expected,
            "{terms}"
        );
    }
}

#[test]
fn custom_attributes_cannot_replace_structure_fields() {
    let mut example = fixture();
    let sale = example.sale();
    for (key, value_type, value) in [
        ("year_built", "integer", json!(1900)),
        ("label", "text", json!("Annex")),
        ("annex_code", "text", json!("A1")),
        ("attributes.label", "text", json!("Other")),
        ("structure.reserve", "money", json!("120")),
    ] {
        example
            .store
            .write(&example.actor, |transaction| {
                transaction.define_attribute(&complocker_core::catalog::AttributeDefinition {
                    applies_to: "structure".into(),
                    key: key.into(),
                    value_type: value_type.into(),
                    allowed: vec![],
                    description: "Custom structure detail".into(),
                    example: value,
                })
            })
            .unwrap();
    }
    let observation = |reserve: Value| {
        example.record::<ObservationInput>(json!({
            "as_of_date":"2024", "method":"document",
            "structures":[{
                "kind":"building","year_built":1987,
                "attributes":{
                    "year_built":1900, "label":"Annex", "attributes.label":"Other",
                    "structure.reserve":reserve, "annex_code":"A1"
                }
            }]
        }))
    };
    let invalid = observation(Value::Null);
    let valid = observation(json!("120"));
    assert!(matches!(
        support::write!(example, write_observation, invalid, ""),
        Err(complocker_store::StoreError::Problems(_))
    ));
    support::write!(example, write_observation, valid, "").unwrap();
    example.store.rebuild_projections().unwrap();
    assert_eq!(
        example.read("year_built FROM comparable_index"),
        json!([1987])
    );
    let state = example.store.resolve_for(Kind::Sale, &sale, false).unwrap();
    let field = |name: &str| &state.fields.iter().find(|f| f.name == name).unwrap().value;
    assert_eq!(field("attributes.year_built"), &Fact::Integer(1900));
    assert_eq!(field("attributes.label"), &Fact::Text("Annex".into()));
    assert_eq!(
        field("attributes.attributes.label"),
        &Fact::Text("Other".into())
    );
    assert_eq!(field("annex_code"), &Fact::Text("A1".into()));
    assert!(matches!(field("structure.reserve"), Fact::Money(_)));
}
