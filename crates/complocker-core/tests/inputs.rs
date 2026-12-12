use complocker_core::{
    catalog::Catalog,
    input::*,
    problem::ProblemCode::*,
    validate::{parse, validate},
};
use serde_json::{Value, json};

const ID: &str = "018f7462-33cf-7c00-8000-000000000000";
fn record() -> Value {
    json!({"property_id": ID, "source": {"source_record_id": ID}, "currency": "USD"})
}
fn validate_patch(kind: Kind, patch: Value) -> Vec<complocker_core::problem::Problem> {
    validate(kind, &patched(patch), "records[0]", Catalog::builtin())
}
fn patched(patch: Value) -> Value {
    let mut record = record();
    record
        .as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    record
}
#[test]
fn every_field_is_documented() {
    for kind in ALL_KINDS {
        let fields = Catalog::builtin().fields(kind);
        assert!(!fields.is_empty());
        for field in fields {
            assert!(
                field.description.len() >= 20
                    && !field.example.is_null()
                    && !field.source_labels.is_empty(),
                "{kind:?}.{}",
                field.path
            );
        }
    }
    assert!(
        Catalog::builtin()
            .fields(Kind::Sale)
            .iter()
            .any(|f| f.path == "close_price"
                && f.type_name == "money"
                && f.source_labels.contains(&"Sale Price".into()))
    );
    assert!(
        Catalog::builtin()
            .fields(Kind::Lease)
            .iter()
            .any(|f| f.path == "terms[].escalation_percent")
    );
    assert!(
        Catalog::builtin()
            .fields(Kind::Observation)
            .iter()
            .any(|f| f.path == "structures[].valid_to_date")
    );
}
#[test]
fn every_example_validates_and_round_trips() {
    fn check<T: Input>() {
        let catalog = Catalog::builtin();
        let example = catalog.example(T::KIND);
        assert_eq!(validate(T::KIND, &example, "", catalog), vec![]);
        assert_eq!(
            serde_json::to_value(parse::<T>(&example, "", catalog).unwrap().value).unwrap(),
            example
        );
    }
    check::<NewDocument>();
    check::<PropertyInput>();
    check::<ObservationInput>();
    check::<NewSale>();
    check::<NewLease>();
    check::<NewListing>();
    check::<NewRentObservation>();
    check::<NewOperatingStatement>();
    check::<NewTransfer>();
    check::<NewAssessment>();
}
#[test]
fn published_schema_examples_can_be_written() {
    let catalog = Catalog::builtin();
    for kind in ALL_KINDS {
        assert_eq!(catalog.schema(kind)["examples"][0], catalog.example(kind));
    }

    let mut lease = catalog.example(Kind::Lease);
    let terms = &catalog.schema(Kind::Lease)["properties"]["terms"];
    lease["terms"] = terms["examples"][0].clone();
    parse::<NewLease>(&lease, "", catalog).unwrap();

    let array = terms["anyOf"]
        .as_array()
        .and_then(|branches| branches.iter().find(|branch| branch.get("items").is_some()))
        .unwrap_or(terms);
    lease["terms"] = json!([array["items"]["examples"][0]]);
    parse::<NewLease>(&lease, "", catalog).unwrap();
    for field in ["terms[].from_date", "terms[].from_month"] {
        assert!(
            !catalog
                .fields(Kind::Lease)
                .into_iter()
                .find(|entry| entry.path == field)
                .unwrap()
                .example
                .is_null()
        );
    }
}

#[test]
fn problems_carry_paths_for_every_error_at_once() {
    let problems = validate_patch(
        Kind::Sale,
        json!({"close_price":"12,500,000","close_date":"March 2025","condition":"C3","close_prise":"1"}),
    );
    for (code, field) in [
        (InvalidValue, "close_price"),
        (InvalidValue, "close_date"),
        (NotAFact, "condition"),
        (UnknownField, "close_prise"),
    ] {
        assert!(
            problems
                .iter()
                .any(|p| p.code == code && p.path == format!("records[0].{field}")),
            "{problems:?}"
        );
    }
    assert_eq!(problems.len(), 4);
    assert!(
        problems
            .iter()
            .any(|p| p.hint.as_deref().unwrap_or("").contains("close_price"))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.expected.as_deref().unwrap_or("").contains("decimal"))
    );
}
#[test]
fn amount_groups_ask_only_for_their_own_parts() {
    for (kind, value, paths) in [
        (
            Kind::Lease,
            json!({"rent":{"amount":"38.50"}}),
            vec!["rent.basis", "rent.period"],
        ),
        (
            Kind::Lease,
            json!({"tenant_improvement_allowance":{"amount":"65.00","basis":"per_square_foot"}}),
            vec![],
        ),
        (
            Kind::Sale,
            json!({"gross_rent":{"amount":"1250000.00","period":"year"}}),
            vec!["gross_rent.kind"],
        ),
        (
            Kind::Sale,
            json!({"observation":{"method":"document","site":{"lot_size_area":{"value":0.85}}}}),
            vec!["observation.site.lot_size_area.unit"],
        ),
    ] {
        let problems = validate_patch(kind, value);
        assert_eq!(problems.len(), paths.len(), "{problems:?}");
        for path in paths {
            assert!(problems.iter().any(|p| p.code == UnitRequired
                && p.path == format!("records[0].{path}")
                && p.expected.is_some()));
        }
    }
    let mut value = Catalog::builtin().example(Kind::Listing);
    value["available_area"]["unit"] = json!("Square Feet");
    value["observation"]["site"]["lot_size_area"]["unit"] = json!("Acres");
    value["observation"]["site"]["frontage_length"]["unit"] = json!("Yards");
    let catalog = Catalog::builtin();
    let listing = parse::<NewListing>(&value, "", catalog).unwrap().value;
    let normalized = serde_json::to_value(listing).unwrap();
    assert_eq!(normalized["available_area"]["unit"], "square_feet");
    assert_eq!(
        normalized["observation"]["site"]["lot_size_area"]["unit"],
        "acres"
    );
    assert_eq!(
        normalized["observation"]["site"]["frontage_length"]["unit"],
        "yards"
    );

    value["observation"]["site"]["lot_size_area"]
        .as_object_mut()
        .unwrap()
        .remove("unit");
    let problems = validate(Kind::Listing, &value, "", catalog);
    assert_eq!(problems.len(), 1);
    let choices = problems[0].expected.as_deref().unwrap();
    for unit in ["square_feet", "square_meters", "acres", "hectares"] {
        assert!(choices.contains(unit));
    }
}
#[test]
fn currency_is_required_where_the_table_requires_it() {
    let mut value = patched(json!({"close_price":"bad"}));
    value.as_object_mut().unwrap().remove("currency");
    let problems = validate(Kind::Sale, &value, "records[0]", Catalog::builtin());
    assert!(
        problems
            .iter()
            .any(|p| p.code == MissingRequired && p.path == "records[0].currency")
    );
    let mut transfer = NewTransfer::example();
    transfer.currency = None;
    assert!(
        transfer
            .check()
            .iter()
            .any(|p| p.code == MissingRequired && p.path == "currency")
    );
    transfer.consideration = None;
    transfer.transfer_tax = None;
    assert!(transfer.check().is_empty());
}
#[test]
fn unregistered_attribute_is_unknown_field() {
    assert!(
        validate_patch(Kind::Sale, json!({"attributes":{"lender_name":"x"}}))
            .iter()
            .any(|p| p.code == UnknownField && p.path == "records[0].attributes.lender_name")
    );
}
#[test]
fn rating_as_attribute_is_not_a_fact() {
    let problems = validate_patch(
        Kind::Sale,
        json!({"attributes":{"condition":"C3","x.condition":"C3"}}),
    );
    assert_eq!(problems.len(), 2);
    assert!(problems.iter().all(|p| p.code == NotAFact));
}
#[test]
fn user_attribute_definitions_cannot_be_ratings() {
    let definition = complocker_core::catalog::AttributeDefinition {
        applies_to: "sale".into(),
        key: "sale.quality".into(),
        value_type: "text".into(),
        allowed: vec![],
        description: "Quality rating".into(),
        example: json!("Q3"),
    };
    assert_eq!(
        Catalog::builtin()
            .with_attributes(vec![definition])
            .err()
            .unwrap()
            .code,
        NotAFact
    );
}
#[test]
fn inline_observation_exists_only_where_it_can_be_linked() {
    assert!(
        validate_patch(Kind::RentObservation, json!({"observation":{}}))
            .iter()
            .any(|p| p.code == UnknownField
                && p.hint
                    .as_deref()
                    .unwrap_or("")
                    .contains("record_observation"))
    );
}
#[test]
fn cross_field_rules_report_relative_paths() {
    let mut lease = NewLease::example();
    lease.terms.as_mut().unwrap()[0].from_month = Some(1);
    assert!(
        lease
            .check()
            .iter()
            .any(|p| p.code == InvalidValue && p.path == "terms[0].from_month")
    );
    let mut sale = NewSale::example();
    sale.close_date = None;
    assert!(
        sale.check()
            .iter()
            .any(|p| p.code == MissingRequired && p.path == "close_date")
    );
    let mut observation = ObservationInput::example();
    observation.facts.structures[0]
        .living_area
        .as_mut()
        .unwrap()
        .value = f64::NAN;
    assert!(
        observation
            .check()
            .iter()
            .any(|p| p.code == InvalidValue && p.path == "structures[0].living_area.value")
    );
    let mut listing = NewListing::example();
    listing.available_area.as_mut().unwrap().minimum = Some(20000.0);
    assert!(
        listing
            .check()
            .iter()
            .any(|p| p.code == InvalidValue && p.path == "available_area.maximum")
    );

    let mut value = Catalog::builtin().example(Kind::Listing);
    value["listing_contract_date"] = json!("2025-02");
    assert!(
        validate(Kind::Listing, &value, "", Catalog::builtin())
            .iter()
            .any(|p| p.code == InvalidValue
                && p.path == "listing_contract_date"
                && p.expected.as_deref() == Some("YYYY-MM-DD"))
    );
}
#[test]
fn lookup_values_are_normalized_and_unknown_ones_kept() {
    let cat = Catalog::builtin();
    let sale = parse::<NewSale>(&patched(json!({"close_date":"2025","special_listing_conditions":["Real Estate Owned","Estate Sale - As Is"]})),"records[0]",cat).unwrap();
    assert_eq!(
        sale.value
            .special_listing_conditions
            .iter()
            .map(|c| c.0.as_str())
            .collect::<Vec<_>>(),
        vec!["real_estate_owned", "estate_sale_as_is"]
    );
    assert_eq!(sale.notes.len(), 1);
    assert_eq!(
        sale.notes[0].path,
        "records[0].special_listing_conditions[1]"
    );
    for (value, key) in [
        ("Active Under Contract", "active_under_contract"),
        ("Sold", "closed"),
    ] {
        let listing = parse::<NewListing>(
            &patched(json!({"offering_type":"for_sale","standard_status":value})),
            "",
            cat,
        )
        .unwrap();
        assert_eq!(listing.value.standard_status.as_str(), key);
    }
    for value in ["Temp Off Market", "Delete", "Bogus"] {
        let problems = validate_patch(
            Kind::Listing,
            json!({"offering_type":"for_sale","standard_status":value}),
        );
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].code, InvalidValue);
        if value == "Delete" {
            assert_eq!(problems[0].hint.as_deref(), Some("Skip this record."));
        }
        if value == "Temp Off Market" {
            let expected = problems[0].expected.as_deref().unwrap();
            assert!(expected.contains("hold") && expected.contains("withdrawn"));
        }
    }
}
#[test]
fn close_price_on_a_lease_points_to_rent() {
    assert!(
        validate_patch(Kind::Lease, json!({"close_price":"1"}))
            .iter()
            .any(|p| p.code == UnknownField && p.hint.as_deref().unwrap_or("").contains("rent"))
    );
}
#[test]
fn refused_feature_values_are_not_facts() {
    let mut value = Catalog::builtin().example(Kind::Observation);
    value["features"] = json!([{"category":"lot_features","code":"Secluded"}]);
    assert!(
        validate(Kind::Observation, &value, "", Catalog::builtin())
            .iter()
            .any(|p| p.code == NotAFact && p.path == "features[0].code")
    );
    value["features"][0]["code"] = json!("Cul-De-Sac");
    let parsed = parse::<ObservationInput>(&value, "", Catalog::builtin()).unwrap();
    assert_eq!(parsed.value.facts.features[0].code, "cul_de_sac");
}
#[test]
fn dictionary_opinion_fields_are_refused() {
    let mut value = Catalog::builtin().example(Kind::Observation);
    value["structures"][0]["year_built_effective"] = json!(2015);
    value["structures"][0]["bedrooms_possible"] = json!(4);
    assert_eq!(
        validate(Kind::Observation, &value, "", Catalog::builtin())
            .iter()
            .filter(|p| p.code == NotAFact)
            .count(),
        2
    );
    value["structures"][0]["construction_status"] = json!("Fixer");
    assert!(
        validate(Kind::Observation, &value, "", Catalog::builtin())
            .iter()
            .any(|p| p.code == NotAFact && p.path == "structures[0].construction_status")
    );
}
#[test]
fn typed_inputs_refuse_lookup_opinions_once_per_path() {
    use complocker_core::vocabulary::LookupCode;

    fn set_refused_values(facts: &mut ObservationFacts) {
        facts.structures[0].construction_status = Some(LookupCode("Fixer".into()));
        facts.structures[0].features[0].category = "Lot Features".into();
        facts.structures[0].features[0].code = "Secluded".into();
        facts.features[0].category = "ExteriorFeatures".into();
        facts.features[0].code = "Private Yard".into();
    }

    let mut standalone = ObservationInput::example();
    set_refused_values(&mut standalone.facts);
    let mut inline = NewSale::example();
    set_refused_values(&mut inline.observation.as_mut().unwrap().facts);

    for (issues, prefix) in [(standalone.check(), ""), (inline.check(), "observation.")] {
        assert_eq!(issues.len(), 3, "{issues:?}");
        for path in [
            "structures[0].construction_status",
            "structures[0].features[0].code",
            "features[0].code",
        ] {
            assert!(
                issues.iter().any(|issue| issue.code == NotAFact
                    && issue.path == format!("{prefix}{path}")
                    && issue.hint.is_some()),
                "{issues:?}"
            );
        }
    }

    let value = serde_json::to_value(&inline).unwrap();
    let errors = parse::<NewSale>(&value, "records[0]", Catalog::builtin()).unwrap_err();
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(
        errors.iter().all(
            |error| error.code == NotAFact && error.path.starts_with("records[0].observation.")
        )
    );
}

#[test]
fn every_route_targets_a_real_field() {
    let routing: toml::Value = toml::from_str(include_str!(
        "../../../registry/standards/data_dictionary/routing.toml"
    ))
    .unwrap();
    let catalog = Catalog::builtin();
    for route in routing["route"].as_array().unwrap() {
        let target = route["target"].as_str().unwrap();
        let (kind, path) = target.split_once('.').unwrap();
        let kind = Kind::parse(kind).unwrap();
        assert!(
            catalog.fields(kind).iter().any(|f| f.path == path),
            "{target}"
        );
    }
    assert!(catalog.fields(Kind::Sale).iter().any(
        |f| f.path == "close_price" && f.data_dictionary_field.as_deref() == Some("ClosePrice")
    ));
}
