#![cfg(not(target_arch = "wasm32"))]
mod support;
use complocker_core::{id::Id, input::*, problem::ProblemCode};
use complocker_store::WriteStatus::*;
use serde_json::json;
use support::{fixture, problem, write};

#[test]
fn sale_stores_reported_values() {
    let mut example = fixture();
    let mut sale: NewSale = example.record(json!({
        "close_date": "2025-03-14",
        "close_price": "12500000.00",
        "special_listing_conditions": ["real_estate_owned"],
        "net_operating_income": "812500.00",
        "capitalization_rate_percent": 6.5
    }));
    sale.source.locator = Some("p. 1 #1".into());
    assert_eq!(write!(example, write_sale, sale).unwrap().status, Created);
    assert_eq!(
        example.read(
            "close_price,close_date,close_date_precision,special_listing_conditions,
             net_operating_income,capitalization_rate_percent,review_status,created_by,source_locator
             FROM sale"
        ),
        json!([
            125_000_000_000_i64,"2025-03-14","day",r#"["real_estate_owned"]"#,
            8_125_000_000_i64,6.5,"unverified",example.actor,"p. 1 #1"
        ])
    );
    sale.capitalization_rate_percent = Some(f64::NAN);
    problem(
        write!(example, write_sale, sale),
        ProblemCode::InvalidValue,
        "capitalization_rate_percent",
    );
}

#[test]
fn partial_close_dates_set_precision() {
    let mut example = fixture();
    for (date, start, precision) in [
        ("2024-06", "2024-06-01", "month"),
        ("2023-Q2", "2023-04-01", "quarter"),
    ] {
        write!(
            example,
            write_sale,
            example.record(json!({"close_date":date}))
        )
        .unwrap();
        assert_eq!(
            example.read("close_date,close_date_precision FROM sale ORDER BY rowid DESC"),
            json!([start, precision])
        );
    }
}

#[test]
fn sale_with_components_and_parties() {
    let mut example = fixture();
    write!(
        example,
        write_sale,
        example.record(json!({
            "close_date": "2025",
            "components": [
                {"kind": "real_property", "amount": "100"},
                {"kind": "other", "amount": "20"}
            ],
            "parties": [
                {"kind": "person", "name": "Alice", "role": "seller"},
                {"kind": "person", "name": "Bob", "role": "buyer"}
            ]
        }))
    )
    .unwrap();
    assert_eq!(
        example.read("count(*),(SELECT count(*) FROM party_role) FROM sale_component"),
        json!([2, 2])
    );
}

#[test]
fn portfolio_sale_creates_and_shares_the_portfolio() {
    let mut example = fixture();
    for locator in ["row 1", "row 2"] {
        let mut sale: NewSale = example.record(json!({
            "close_date": "2025",
            "price_basis": "allocated",
            "portfolio": {"reference": "Portfolio A", "total_price": "30000000.00", "property_count": 2}
        }));
        sale.source.locator = Some(locator.into());
        write!(example, write_sale, sale).unwrap();
    }
    assert_eq!(
        example.read(
            "count(*),count(distinct portfolio_id),count(distinct sale.source_locator),sale_portfolio.source_locator
             FROM sale JOIN sale_portfolio ON portfolio_id=sale_portfolio.id"
        ),
        json!([
            2,1,2,"Portfolio A"
        ])
    );
}

#[test]
fn lease_stores_each_amount_group() {
    let mut example = fixture();
    write!(
        example,
        write_lease,
        example.record(json!({
            "rent": {"amount": "38.50", "basis": "per_square_foot", "period": "year"},
            "tenant_improvement_allowance": {"amount": "65", "basis": "per_square_foot"},
            "expense_stop": {"amount": "8.25", "basis": "per_square_foot", "period": "year"},
            "leased_area": {"value": 12500, "unit": "square_feet"},
            "space": {"identifier": "1400"},
            "lease_type": "triple_net",
            "free_rent_months": 4,
            "terms": [
                {"kind": "base_rent", "rent": "38.50", "from_month": 1},
                {"kind": "abatement", "from_month": 2}
            ]
        }))
    )
    .unwrap();
    assert_eq!(
        example.read(
            "rent,rent_basis,rent_period,tenant_improvement_allowance,
             tenant_improvement_allowance_basis,expense_stop,leased_area,leased_area_unit,space_id IS NOT NULL,lease_type,free_rent_months
             FROM lease"
        ),
        json!([
            385000,"per_square_foot","year",650000,"per_square_foot",
            82500,12500.0,"square_feet",1,"triple_net",4.0
        ])
    );
    assert_eq!(example.read("count(*) FROM lease_term"), json!([2]));
}

#[test]
fn listing_stores_range_and_events() {
    let mut example = fixture();
    write!(example, write_listing, example.record(json!({
        "offering_type": "for_lease",
        "standard_status": "active",
        "asking_rent": {"amount": "28", "maximum": "32", "basis": "per_square_foot", "period": "year"},
        "events": [
            {"event_date": "2025-02-01"},
            {"event_date": "2025-02-02"}
        ]
    }))).unwrap();
    assert_eq!(
        example.read(
            "asking_rent_maximum,count(*) FROM listing JOIN listing_event ON listing.id=listing_id"
        ),
        json!([320000, 2])
    );
}

#[test]
fn pro_forma_statement_is_separate_from_actual() {
    let mut example = fixture();
    for basis in ["actual", "pro_forma"] {
        assert_eq!(
            write!(
                example,
                write_operating_statement,
                example.record(json!({"period_end_date":"2025-12-31","basis":basis}))
            )
            .unwrap()
            .status,
            Created
        );
    }
}

#[test]
fn assessment_by_parcel_alone() {
    let mut example = fixture();
    let mut input: NewAssessment =
        example.record(json!({"tax_year":2025,"property_id":null,"parcel_id":example.parcel}));
    assert_eq!(
        write!(example, write_assessment, input).unwrap().status,
        Created
    );
    assert_eq!(
        write!(example, write_assessment, input).unwrap().status,
        SkippedDuplicate
    );
    input.parcel_id = None;
    problem(
        write!(example, write_assessment, input),
        ProblemCode::MissingRequired,
        "property_id",
    );
}

#[test]
fn inline_observation_is_linked() {
    let mut example = fixture();
    write!(
        example,
        write_sale,
        example.record(json!({"close_date":"2025-02","observation":{"method":"document"}}))
    )
    .unwrap();
    assert_eq!(
        example.read(
            "as_of_date,as_of_precision,observation.property_id
             FROM observation JOIN sale ON observation_id=observation.id"
        ),
        json!(["2025-02-01", "month", example.property])
    );
}

#[test]
fn undated_listing_is_accepted() {
    let mut example = fixture();
    let mut listing: NewListing = example.record(json!({
        "offering_type": "for_sale",
        "standard_status": "active",
        "identifiers": [{"scheme": "reso_listing_key", "value": "A"}],
        "events": [
            {"event_date": "2025-02-01"}
        ]
    }));
    listing.source.locator = Some("row 2".into());
    assert_eq!(
        write!(example, write_listing, listing).unwrap().status,
        Created
    );
    listing.source.locator = Some("row 5".into());
    assert_eq!(
        write!(example, write_listing, listing).unwrap().status,
        SkippedDuplicate
    );
    listing.events = Some(vec![]);
    assert_eq!(
        write!(example, write_listing, listing).unwrap().status,
        Created
    );
    listing.source.source_record_id = example.second;
    assert_eq!(
        write!(example, write_listing, listing).unwrap().status,
        Created
    );
    listing.source.locator = Some("row 6".into());
    listing.observation = Some(serde_json::from_value(json!({"method":"document"})).unwrap());
    problem(
        write!(example, write_listing, listing),
        ProblemCode::MissingRequired,
        "observation.as_of_date",
    );
}

#[test]
fn listing_keeps_both_dates_and_both_statuses() {
    let mut example = fixture();
    let listing = complocker_core::validate::parse::<NewListing>(
        &json!({
            "property_id": example.property,
            "source": {"source_record_id": example.source},
            "currency": "USD",
            "offering_type": "for_sale",
            "on_market_date": "2025-02-01",
            "listing_contract_date": "2025-01-20",
            "standard_status": "Active Under Contract",
            "mls_status": "Contingent - Show"
        }),
        "",
        example.store.catalog(),
    )
    .unwrap()
    .value;
    write!(example, write_listing, listing).unwrap();
    assert_eq!(
        example
            .read("on_market_date,listing_contract_date,standard_status,mls_status FROM listing"),
        json!([
            "2025-02-01",
            "2025-01-20",
            "active_under_contract",
            "Contingent - Show"
        ])
    );
}

#[test]
fn sale_stores_multi_select_lookups() {
    let mut example = fixture();
    write!(
        example,
        write_sale,
        example.record(json!({
            "close_date": "2025",
            "special_listing_conditions": ["Short Sale", "Third Party Approval"],
            "buyer_financing": ["Cash"]
        }))
    )
    .unwrap();
    assert_eq!(
        example.read("special_listing_conditions,buyer_financing FROM sale"),
        json!([r#"["short_sale","third_party_approval"]"#, r#"["cash"]"#])
    );
}

#[test]
fn references_must_be_in_the_locker() {
    let mut example = fixture();
    for (field, path) in [
        ("property_id", "property_id"),
        ("source", "source.source_record_id"),
        ("transfer_id", "transfer_id"),
        ("listing_id", "listing_id"),
        ("statement_id", "statement_id"),
    ] {
        let value = if field == "source" {
            json!({"source_record_id":Id::new_v7()})
        } else {
            json!(Id::new_v7())
        };
        problem(
            write!(
                example,
                write_sale,
                example.record(json!({"close_date":"2025",field:value}))
            ),
            ProblemCode::NotFound,
            path,
        );
    }
}

fn portfolio_sale(example: &support::Fixture, locator: &str) -> NewSale {
    let mut sale: NewSale = example.record(json!({
        "close_date": "2025", "price_basis": "allocated",
        "portfolio": {"reference": "Group A", "name": "Group", "total_price": "100", "property_count": 2}
    }));
    sale.source.locator = Some(locator.into());
    sale
}

#[test]
fn sparse_portfolio_reference_replays_without_changes() {
    let mut example = fixture();
    write!(example, write_sale, portfolio_sale(&example, "row 1")).unwrap();
    let mut second = portfolio_sale(&example, "row 2");
    second.portfolio = Some(serde_json::from_value(json!({"reference": "group  a"})).unwrap());
    let created = write!(example, write_sale, second).unwrap();
    let before = example.read("count(*) FROM change_log");
    let replay = write!(example, write_sale, second).unwrap();
    assert_eq!((replay.id, replay.status), (created.id, SkippedDuplicate));
    assert!(replay.notes.is_empty());
    assert_eq!(example.read("count(*) FROM change_log"), before);
}

#[test]
fn conflicting_portfolio_facts_are_rejected_before_insert_or_update() {
    let mut example = fixture();
    write!(example, write_sale, portfolio_sale(&example, "row 1")).unwrap();
    let before = example.read("count(*) FROM change_log");
    for (key, value, path) in [
        ("total_price", json!("101"), "portfolio.total_price"),
        ("property_count", json!(3), "portfolio.property_count"),
        ("name", json!("Different"), "portfolio.name"),
        ("currency", json!("CAD"), "currency"),
    ] {
        let mut changed = json!(portfolio_sale(&example, "row 2"));
        if key == "currency" {
            changed[key] = value;
        } else {
            changed["portfolio"][key] = value;
        }
        let mut sale: NewSale = serde_json::from_value(changed).unwrap();
        problem(
            write!(example, write_sale, sale),
            ProblemCode::InvalidValue,
            path,
        );
        sale.source.locator = Some("row 1".into());
        problem(
            write!(example, write_sale, sale),
            ProblemCode::LocatorConflict,
            "source.locator",
        );
        sale.revision = Some(1);
        problem(
            write!(example, write_sale, sale, OnDuplicate::Update),
            ProblemCode::InvalidValue,
            path,
        );
    }
    assert_eq!(example.read("count(*) FROM change_log"), before);
}
