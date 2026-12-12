use complocker::{ActorKind, Caller, Dispatcher, Kind, Locker, Money};
use complocker_store::Store;
use serde_json::{Value, json};

struct Fixture {
    dispatcher: Dispatcher,
    store: Store,
    property: Value,
    source: Value,
    _directory: tempfile::TempDir,
}

fn call(dispatcher: &mut Dispatcher, tool: &str, arguments: Value) -> Value {
    let caller = Caller {
        kind: ActorKind::Mcp,
        name: "mcp:example-agent".into(),
        started_at: 0,
    };
    let reply = dispatcher.call(&caller, tool, &arguments);
    assert!(!reply.is_error, "{tool}: {}", reply.body);
    reply.body
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("locker.sqlite");
        let mut dispatcher = Dispatcher::new(Locker::open(&path).unwrap());
        let document = call(
            &mut dispatcher,
            "register_source_document",
            json!({
                "file_name":"report.pdf","source_kind":"broker","source_name":"Midtown Brokerage"
            }),
        );
        let property = call(
            &mut dispatcher,
            "upsert_property",
            json!({
                "name":"Midtown Tower","parcel":{"jurisdiction_code":"US-GA/13121","parcel_number":"17-0106-0005-012-3"}
            }),
        );
        Self {
            dispatcher,
            store: Store::open(path.to_str().unwrap()).unwrap(),
            property,
            source: document["source_record_id"].clone(),
            _directory: directory,
        }
    }

    fn record(&self, locator: &str, mut fields: Value) -> Value {
        fields["property_id"] = self.property["property_id"].clone();
        fields["source"] = json!({"source_record_id":self.source,"locator":locator});
        fields["currency"] = json!("USD");
        fields
    }

    fn submit(&mut self, tool: &str, records: Value) -> Value {
        call(&mut self.dispatcher, tool, json!({"records":records}))["results"].take()
    }

    fn read(&mut self, kind: Kind, result: &Value) -> Value {
        assert_eq!(result["status"], "created", "{result}");
        self.store
            .get_record(kind, &serde_json::from_value(result["id"].clone()).unwrap())
            .unwrap()
    }
}

#[track_caller]
fn problem<'a>(result: &'a Value, code: &str, path: &str) -> &'a Value {
    assert_eq!(result["status"], "rejected", "{result}");
    result["problems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|issue| issue["code"] == code && issue["path"] == path)
        .unwrap_or_else(|| panic!("missing {code} at {path}: {result}"))
}

fn money(value: &Value) -> i64 {
    Money::parse(value.as_str().unwrap()).unwrap().0
}

#[test]
fn lease_stores_suite_rate_area_and_terms() {
    let mut fixture = Fixture::new();
    let lease = fixture.record("row 1", json!({
        "parties":[{"name":"Acme Law LLP","kind":"organization","role":"tenant"}],
        "space":{"identifier":"1400"},"leased_area":{"value":12500,"unit":"square_feet"},
        "rent":{"amount":"38.50","basis":"per_square_foot","period":"year"},
        "lease_type":"triple_net","commencement_date":"2025-01-01","term_months":84,"free_rent_months":4,
        "tenant_improvement_allowance":{"amount":"65.00","basis":"per_square_foot"},
        "terms":[{
            "kind":"escalation","from_month":13,"escalation_type":"fixed_percent",
            "escalation_percent":3.0,"interval_months":12
        }]
    }));
    let results = fixture.submit("record_leases", json!([lease]));
    let stored = fixture.read(Kind::Lease, &results[0]);
    assert_eq!(money(&stored["rent"]["amount"]), 385_000);
    assert_eq!(stored["rent"]["basis"], "per_square_foot");
    assert_eq!(stored["rent"]["period"], "year");
    assert_eq!(
        money(&stored["tenant_improvement_allowance"]["amount"]),
        650_000
    );
    assert_eq!(
        stored["leased_area"],
        json!({"value":12500.0,"unit":"square_feet"})
    );
    assert_eq!(stored["space"]["identifier"], "1400");
    assert_eq!(stored["terms"].as_array().unwrap().len(), 1);
    assert_eq!(stored["terms"][0]["escalation_percent"], 3.0);
    assert_eq!(stored["parties"][0]["name"], "Acme Law LLP");
}

#[test]
fn lease_rate_without_basis_names_the_missing_parts() {
    let mut fixture = Fixture::new();
    let lease = fixture.record("row 1", json!({"rent":{"amount":"38.50"}}));
    let results = fixture.submit("record_leases", json!([lease]));
    let issue = problem(&results[0], "unit_required", "records[0].rent.basis");
    assert!(
        issue["expected"]
            .as_str()
            .unwrap()
            .contains("per_square_foot")
    );
    problem(&results[0], "unit_required", "records[0].rent.period");
}

#[test]
fn two_suites_in_one_building_are_two_leases() {
    let mut fixture = Fixture::new();
    let lease = |suite: &str| {
        fixture.record(
            suite,
            json!({"space":{"identifier":suite},"commencement_date":"2025-01-01",
        "rent":{"amount":"38.50","basis":"per_square_foot","period":"year"}}),
        )
    };
    let results = fixture.submit("record_leases", json!([lease("210"), lease("220")]));
    for (index, suite) in ["210", "220"].iter().enumerate() {
        assert_eq!(
            fixture.read(Kind::Lease, &results[index])["space"]["identifier"],
            *suite
        );
    }
}

#[test]
fn listing_stores_ranges_and_events() {
    let mut fixture = Fixture::new();
    let listing = fixture.record(
        "row 1",
        json!({
            "offering_type":"for_lease","standard_status":"active",
            "asking_rent":{"amount":"28","maximum":"32","basis":"per_square_foot","period":"year"},
            "events":[{"event_date":"2025-02-01"},{"event_date":"2025-02-02"}]
        }),
    );
    let results = fixture.submit("record_listings", json!([listing]));
    let stored = fixture.read(Kind::Listing, &results[0]);
    assert_eq!(money(&stored["asking_rent"]["amount"]), 280_000);
    assert_eq!(money(&stored["asking_rent"]["maximum"]), 320_000);
    assert_eq!(stored["events"].as_array().unwrap().len(), 2);
}

#[test]
fn listing_needs_offering_type() {
    let mut fixture = Fixture::new();
    let listing = fixture.record("row 1", json!({"standard_status":"active"}));
    let results = fixture.submit("record_listings", json!([listing]));
    problem(&results[0], "missing_required", "records[0].offering_type");
}

fn rent_observation(fixture: &Fixture) -> Value {
    fixture.record(
        "row 1",
        json!({"observed_date":"2025-01-01","unit_type":"studio",
        "rate_type":"asking","rate":{"amount":"1500","basis":"total","period":"month"}}),
    )
}

#[test]
fn rent_observation_refuses_a_market_rate() {
    let mut fixture = Fixture::new();
    let mut rent = rent_observation(&fixture);
    let asking = rent.clone();
    rent["source"]["locator"] = json!("row 2");
    rent["rate_type"] = json!("market");
    let results = fixture.submit("record_rent_observations", json!([rent, asking]));
    let issue = problem(&results[0], "invalid_value", "records[0].rate_type");
    assert_eq!(issue["expected"], "asking, effective, contract");
    assert_eq!(
        fixture.read(Kind::RentObservation, &results[1])["rate_type"],
        "asking"
    );
}

#[test]
fn rent_observation_has_no_inline_observation() {
    let mut fixture = Fixture::new();
    let mut rent = rent_observation(&fixture);
    rent["observation"] = json!({"method":"document"});
    let results = fixture.submit("record_rent_observations", json!([rent]));
    let issue = problem(&results[0], "unknown_field", "records[0].observation");
    assert!(
        issue["hint"]
            .as_str()
            .unwrap()
            .contains("record_observation")
    );
}

#[test]
fn operating_statement_keeps_projection_apart() {
    let mut fixture = Fixture::new();
    let statement = |basis: &str, income: &str| {
        fixture.record(
            basis,
            json!({
                "period_end_date":"2025-12-31","basis":basis,"net_operating_income":income
            }),
        )
    };
    let results = fixture.submit(
        "record_operating_statements",
        json!([
            statement("pro_forma", "900000.00"),
            statement("actual", "812500.00"),
            statement("unknown_basis", "830000.00")
        ]),
    );
    for (index, (basis, income)) in [("pro_forma", 9_000_000_000), ("actual", 8_125_000_000)]
        .into_iter()
        .enumerate()
    {
        let stored = fixture.read(Kind::OperatingStatement, &results[index]);
        assert_eq!(stored["basis"], basis);
        assert_eq!(money(&stored["net_operating_income"]), income);
    }
    let issue = problem(&results[2], "invalid_value", "records[2].basis");
    assert!(issue["expected"].as_str().unwrap().contains("pro_forma"));
}

#[test]
fn transfer_stores_recording_reference() {
    let mut fixture = Fixture::new();
    let transfer = fixture.record(
        "row 1",
        json!({
            "instrument_type":"warranty_deed","document_number":"2025-0045123",
            "consideration":"12500000.00"
        }),
    );
    let results = fixture.submit("record_transfers", json!([transfer]));
    let stored = fixture.read(Kind::Transfer, &results[0]);
    assert_eq!(stored["document_number"], "2025-0045123");
    assert_eq!(stored["instrument_type"], "warranty_deed");
    assert_eq!(money(&stored["consideration"]), 125_000_000_000);
}

#[test]
fn transfer_money_needs_currency() {
    let mut fixture = Fixture::new();
    let mut transfer = fixture.record(
        "row 1",
        json!({"instrument_type":"warranty_deed","consideration":"12500000.00"}),
    );
    transfer.as_object_mut().unwrap().remove("currency");
    let results = fixture.submit("record_transfers", json!([transfer]));
    problem(&results[0], "missing_required", "records[0].currency");
}

#[test]
fn assessment_by_parcel_id() {
    let mut fixture = Fixture::new();
    let mut assessment = fixture.record(
        "row 1",
        json!({"tax_year":2025,"assessed_total":"9800000.00","tax_amount":"151900.00"}),
    );
    assessment.as_object_mut().unwrap().remove("property_id");
    let mut missing = assessment.clone();
    missing["source"]["locator"] = json!("row 2");
    assessment["parcel_id"] = fixture.property["parcel_ids"][0].clone();
    let results = fixture.submit("record_assessments", json!([missing, assessment]));
    let stored = fixture.read(Kind::Assessment, &results[1]);
    assert_eq!(stored["parcel_id"], assessment["parcel_id"]);
    assert_eq!(money(&stored["assessed_total"]), 98_000_000_000);
    assert_eq!(money(&stored["tax_amount"]), 1_519_000_000);
    problem(&results[0], "missing_required", "records[0].property_id");
}
