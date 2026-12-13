#![cfg(not(target_arch = "wasm32"))]
#[path = "support/projections.rs"]
mod projections;
mod support;
use complocker_core::{id::Id, input::*, problem::ProblemCode, units::AreaUnit};
use complocker_store::{SearchQuery, StoreError};
use serde_json::{Value, from_value, json};
use support::{Fixture, fixture, write};

fn sale_fixture() -> Fixture {
    let mut example = fixture();
    example.observe("2020-03-14");
    example.sale();
    example
}
fn errors(example: &mut Fixture, values: Value) -> Vec<complocker_core::problem::Problem> {
    let Err(StoreError::Problems(problems)) =
        example.store.search_records(&from_value(values).unwrap())
    else {
        panic!()
    };
    problems
}

#[test]
fn amount_filter_needs_kind_and_currency() {
    let problems = errors(&mut fixture(), json!({"amount_minimum":"2"}));
    assert_eq!(
        problems
            .iter()
            .map(|issue| issue.path.as_str())
            .collect::<Vec<_>>(),
        ["kind", "currency"]
    );
    assert!(
        problems
            .iter()
            .all(|issue| issue.code == ProblemCode::MissingRequired
                && issue.hint.as_deref()
                    == Some("Amounts are compared only within one currency, basis and period."))
    );
}

#[test]
fn rent_filter_needs_basis_and_period() {
    let mut example = fixture();
    for (amount, basis, period) in [
        ("38.50", "per_square_foot", "year"),
        ("5000", "total", "month"),
    ] {
        write!(
            example,
            write_lease,
            example.record(json!({"rent":{"amount":amount,"basis":basis,"period":period}}))
        )
        .unwrap();
    }
    let mut query = json!({
        "kind":"lease",
        "amount_minimum":"30",
        "amount_maximum":"40",
        "currency":"USD",
        "amount_basis":"per_square_foot",
        "amount_period":"year"
    });
    let rows = example.search(query.clone());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["amount"], "38.50");
    assert_eq!(
        example.read("count(*) FROM comparable_index WHERE kind='lease'"),
        json!([2])
    );
    query["amount_basis"] = Value::Null;
    let problems = errors(&mut example, query);
    assert_eq!(problems[0].path, "amount_basis");
    assert_eq!(problems[0].code, ProblemCode::MissingRequired);
}

#[test]
fn currencies_are_not_mixed() {
    let mut example = fixture();
    example.sale();
    write!(
        example,
        write_sale,
        example
            .record(json!({"currency":"CAD","close_date":"2024-01-01","close_price":"12500000"}))
    )
    .unwrap();
    assert_eq!(example.search(json!({})).len(), 2);
    assert_eq!(
        example
            .search(json!({"kind":"sale","currency":"USD","amount_minimum":"12500000"}))
            .len(),
        1
    );
}

#[test]
fn area_bounds_in_any_unit() {
    let mut example = sale_fixture();
    for (value, unit, count) in [
        (48200, "square_feet", 1),
        (48201, "square_feet", 0),
        (4477, "square_meters", 1),
    ] {
        assert_eq!(
            example
                .search(json!({"building_area_minimum":{"value":value,"unit":unit}}))
                .len(),
            count
        );
    }
}

#[test]
fn exact_state_only_drops_carried_rows() {
    assert!(
        sale_fixture()
            .search(json!({"exact_state_only":true}))
            .is_empty()
    );
}

#[test]
fn date_bounds_exclude_undated_unless_asked() {
    let mut example = fixture();
    example.listing("active");
    for (include, count) in [(false, 0), (true, 1)] {
        assert_eq!(
            example
                .search(json!({"date_from":"2024","date_to":"2025","include_undated":include}))
                .len(),
            count
        );
    }
}

#[test]
fn text_and_radius_filters() {
    let mut example = sale_fixture();
    for (latitude, count) in [(33.7866, 1), (33.8316, 0)] {
        assert_eq!(
            example
                .search(json!({
                    "text":"peachtree",
                    "near":{"latitude":latitude,"longitude":-84.3832,"radius_meters":100}
                }))
                .len(),
            count
        );
    }
}

#[test]
fn results_carry_derived_metrics() {
    let mut example = sale_fixture();
    let rows = example.search(json!({}));
    let row = &rows[0];
    assert_eq!(
        row["derived"]["price_per_building_area"],
        json!({"amount":"259.34","per":"square_feet"})
    );
    assert_eq!(row["source_record_id"], json!(example.source));
    assert_eq!(row["source_name"], "Midtown Brokerage");
    assert!(row["address"].as_str().unwrap().contains("Peachtree"));
    let sale = from_value(row["id"].clone()).unwrap();
    assert_eq!(
        example.store.get_record(Kind::Sale, &sale).unwrap()["derived"],
        row["derived"]
    );
}

#[test]
fn limit_is_bounded() {
    let mut example = fixture();
    for limit in [0, 101] {
        let problems = errors(&mut example, json!({"limit":limit}));
        assert_eq!(problems[0].code, ProblemCode::InvalidValue);
        assert_eq!(problems[0].path, "limit");
        assert_eq!(problems[0].expected.as_deref(), Some("1 to 100"));
    }
    for year in 1990..2016 {
        write!(
            example,
            write_sale,
            example.record(json!({"close_date":year.to_string()}))
        )
        .unwrap();
    }
    assert_eq!(
        example
            .store
            .search_records(&SearchQuery::default())
            .unwrap()
            .records
            .len(),
        25
    );
}

#[test]
fn text_search_survives_punctuation() {
    let mut example = fixture();
    write!(
        example,
        write_sale,
        example.record(json!({
            "close_date":"2025",
            "remarks":"C-3 quoted",
            "parties":[{"name":"O'Brien","kind":"person","role":"buyer"}]
        }))
    )
    .unwrap();
    for text in ["C-3", "O'Brien \"quoted\""] {
        assert_eq!(example.search(json!({"text":text})).len(), 1);
    }
}

#[test]
fn land_bounds_and_requested_unit() {
    let mut example = sale_fixture();
    for (value, unit, count) in [
        (0.8, "acres", 1),
        (3500.0, "square_meters", 0),
        (37026.0, "square_feet", 1),
    ] {
        assert_eq!(
            example
                .search(json!({"land_area_minimum":{"value":value,"unit":unit}}))
                .len(),
            count
        );
    }
    let rows = example.search(json!({"per_area_unit":"square_meters"}));
    assert_eq!(
        rows[0]["derived"]["price_per_building_area"],
        json!({"amount":"2791.47","per":"square_meters"})
    );
    assert_eq!(
        example
            .store
            .get_record_with(
                Kind::Sale,
                &from_value(rows[0]["id"].clone()).unwrap(),
                Some(AreaUnit::SquareMeters),
                false
            )
            .unwrap()["derived"],
        rows[0]["derived"]
    );
}

#[test]
fn listing_status_filters_before_limit() {
    let mut example = sale_fixture();
    let listing = example.listing("active");
    write!(
        example,
        write_listing,
        example.record(
            json!({"offering_type":"for_sale","standard_status":"closed","on_market_date":"2026"})
        )
    )
    .unwrap();
    let rows = example.search(json!({"standard_status":"active","limit":1}));
    assert_eq!(rows[0]["id"], json!(listing));
}

#[test]
fn listing_prices_and_rents_remain_separate_at_the_same_amount() {
    let mut example = fixture();
    let price = write!(
        example,
        write_listing,
        example.record(
            json!({"offering_type":"for_sale","standard_status":"active","list_price":"5000.0001"})
        )
    )
    .unwrap();
    let rent = write!(
        example,
        write_listing,
        example.record(json!({
            "offering_type":"for_lease",
            "standard_status":"active",
            "asking_rent":{"amount":"5000.0001","basis":"total","period":"month"}
        }))
    )
    .unwrap();
    let mut query = json!({"kind":"listing","amount_minimum":"5000.0001","amount_maximum":"5000.0001","currency":"USD"});
    let prices = example.search(query.clone());
    assert_eq!(prices.len(), 1);
    assert_eq!(prices[0]["id"], json!(price.id));
    query["amount_basis"] = json!("total");
    assert_eq!(errors(&mut example, query.clone())[0].path, "amount_period");
    query["amount_period"] = json!("month");
    let rents = example.search(query);
    assert_eq!(rents.len(), 1);
    assert_eq!(rents[0]["id"], json!(rent.id));
}

#[test]
fn lease_steps_are_shared_between_search_and_direct_reads() {
    let mut example = fixture();
    let lease = write!(
        example,
        write_lease,
        example.record(json!({
            "execution_date":"2025-06-30",
            "term_months":60,
            "free_rent_months":0,
            "rent":{"amount":"30","basis":"per_square_foot","period":"year"},
            "terms":[{"kind":"base_rent","rent":"33","from_month":37}]
        }))
    )
    .unwrap();
    let rows = example.search(json!({"date_from":"2025-06","date_to":"2025-06"}));
    assert_eq!(rows[0]["derived"]["net_effective_rent"]["amount"], "31.20");
    assert_eq!(
        example.store.get_record(Kind::Lease, &lease.id).unwrap()["derived"],
        rows[0]["derived"]
    );
}

#[test]
fn partial_event_dates_match_intersecting_intervals() {
    let mut example = fixture();
    write!(
        example,
        write_sale,
        example.record(json!({"close_date":"2025-06"}))
    )
    .unwrap();
    write!(
        example,
        write_assessment,
        example.record(json!({"tax_year":2025}))
    )
    .unwrap();
    let results = example.search(json!({"date_from":"2025-06-15","date_to":"2025-06-30"}));
    assert_eq!(results.len(), 2);
    assert_eq!(results[0]["event_date"], "2025-06");
    assert_eq!(results[1]["event_date"], "2025");
    assert_eq!(example.search(json!({"date_from":"2025-07-01"})).len(), 1);
    assert!(example.search(json!({"date_from":"2026"})).is_empty());
}
