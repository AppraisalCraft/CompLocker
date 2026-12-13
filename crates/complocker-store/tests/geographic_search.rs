#![cfg(not(target_arch = "wasm32"))]
#[path = "support/projections.rs"]
#[allow(dead_code)]
mod projections;
#[allow(dead_code, unused_imports, unused_macros)]
mod support;
use complocker_core::{
    id::Id,
    input::*,
    matching::haversine_meters,
    problem::{Problem, ProblemCode},
};
use complocker_store::{PropertySearchResults, StoreError};
use serde_json::{Value, from_value, json, to_value};
use support::{Fixture, fixture, write};

fn sale_at(example: &mut Fixture, property: Id, date: &str) -> Id {
    let input: NewSale = example.record(json!({"property_id": property, "close_date": date}));
    write!(example, write_sale, input).unwrap().id
}

fn ids(records: &[Value]) -> Vec<String> {
    let mut ids = records
        .iter()
        .map(|record| record["id"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    ids.sort();
    ids
}

fn sorted(ids: &[Id]) -> Vec<String> {
    let mut ids = ids.iter().map(Id::to_string).collect::<Vec<_>>();
    ids.sort();
    ids
}

fn errors(example: &mut Fixture, values: Value) -> Vec<Problem> {
    let Err(StoreError::Problems(problems)) =
        example.store.search_records(&from_value(values).unwrap())
    else {
        panic!("expected problems")
    };
    problems
}

fn place_ids(results: &PropertySearchResults) -> Vec<String> {
    results
        .properties
        .iter()
        .map(|place| place.property_id.to_string())
        .collect()
}

fn rectangle(west: f64, south: f64, east: f64, north: f64) -> Value {
    json!({
        "type": "Polygon",
        "coordinates": [[[west, south], [east, south], [east, north], [west, north], [west, south]]]
    })
}

#[test]
fn area_viewport_and_shape_filter_records() {
    let mut example = fixture();
    let first = example.property_at(Some(33.7700), Some(-84.3000));
    let second = example.property_at(Some(33.7750), Some(-84.2950));
    let third = example.property_at(Some(33.9000), Some(-84.1000));
    let sales = [
        sale_at(&mut example, first, "2025-01-01"),
        sale_at(&mut example, second, "2025-02-01"),
        sale_at(&mut example, third, "2025-03-01"),
    ];
    let area = from_value(json!({
        "name": "Decatur City Schools",
        "boundary": rectangle(-84.31, 33.76, -84.28, 33.78)
    }))
    .unwrap();
    example
        .store
        .write(&example.actor, |transaction| transaction.save_area(&area))
        .unwrap();

    let records = example.search(json!({"area": {"name": "decatur-city schools!"}}));
    assert_eq!(ids(&records), sorted(&sales[..2]));
    let records = example.search(json!({
        "viewport": {"west": -84.301, "south": 33.769, "east": -84.299, "north": 33.771}
    }));
    assert_eq!(ids(&records), sorted(&sales[..1]));
    let records = example.search(json!({"shape": rectangle(-84.4, 33.7, -84.0, 33.95)}));
    assert_eq!(ids(&records), sorted(&sales));

    let near = json!({"latitude": 33.7700, "longitude": -84.3000, "radius_meters": 30000});
    assert_eq!(ids(&example.search(json!({"near": near}))), sorted(&sales));
    let records = example.search(json!({"near": near, "area": {"name": "Decatur City Schools"}}));
    assert_eq!(ids(&records), sorted(&sales[..2]));
}

#[test]
fn every_evidence_kind_is_filtered_by_place() {
    let mut example = fixture();
    let inside = example.property_at(Some(10.0), Some(20.0));
    let outside = example.property_at(Some(11.0), Some(21.0));
    let mut expected = vec![];
    for property in [inside, outside] {
        let mut written = vec![
            write!(
                example,
                write_sale,
                example
                    .record::<NewSale>(json!({"property_id": property, "close_date": "2025-01"}))
            ),
            write!(
                example,
                write_lease,
                example.record::<NewLease>(json!({
                    "property_id": property,
                    "commencement_date": "2025-02",
                    "rent": {"amount": "38.50", "basis": "per_square_foot", "period": "year"}
                }))
            ),
            write!(
                example,
                write_listing,
                example.record::<NewListing>(json!({
                    "property_id": property,
                    "offering_type": "for_sale",
                    "standard_status": "active"
                }))
            ),
            write!(
                example,
                write_rent_observation,
                example.record::<NewRentObservation>(json!({
                    "property_id": property,
                    "observed_date": "2025-03-01",
                    "unit_type": "suite",
                    "rate_type": "asking",
                    "rate": {"amount": "2000", "basis": "total", "period": "month"}
                }))
            ),
            write!(
                example,
                write_operating_statement,
                example.record::<NewOperatingStatement>(json!({
                    "property_id": property,
                    "period_end_date": "2025-12-31",
                    "basis": "actual"
                }))
            ),
            write!(
                example,
                write_transfer,
                example.record::<NewTransfer>(json!({
                    "property_id": property,
                    "recorded_date": "2025-04-01",
                    "instrument_type": "warranty_deed"
                }))
            ),
            write!(
                example,
                write_assessment,
                example.record::<NewAssessment>(json!({"property_id": property, "tax_year": 2025}))
            ),
        ]
        .into_iter()
        .map(|result| result.unwrap().id)
        .collect::<Vec<_>>();
        if property == inside {
            expected.append(&mut written);
        }
    }
    let records = example.search(json!({
        "viewport": {"west": 19.5, "south": 9.5, "east": 20.5, "north": 10.5},
        "limit": 100
    }));
    assert_eq!(records.len(), 7, "{records:?}");
    assert_eq!(ids(&records), sorted(&expected));
    let mut kinds = records
        .iter()
        .map(|record| record["kind"].as_str().unwrap())
        .collect::<Vec<_>>();
    kinds.sort();
    kinds.dedup();
    assert_eq!(kinds.len(), 7, "{kinds:?}");
}

#[test]
fn decimal_coordinates_on_a_viewport_edge_are_found() {
    // The fixture property is at latitude 33.7866, longitude -84.3832.
    let mut example = fixture();
    let sale = example.sale();
    for viewport in [
        json!({"west": -84.3832, "south": 33.78, "east": -84.30, "north": 33.79}),
        json!({"west": -84.45, "south": 33.78, "east": -84.3832, "north": 33.79}),
    ] {
        let records = example.search(json!({"viewport": viewport}));
        assert_eq!(ids(&records), sorted(&[sale]), "{viewport}");
    }
}

#[test]
fn near_results_carry_distance() {
    let mut example = fixture();
    example.sale();
    let records = example.search(json!({
        "near": {"latitude": 33.7900, "longitude": -84.3832, "radius_meters": 1000}
    }));
    assert_eq!(records.len(), 1);
    let distance = &records[0]["distance_meters"];
    assert!(distance.is_u64(), "{distance}");
    assert_eq!(
        distance.as_u64().unwrap(),
        haversine_meters(33.7900, -84.3832, 33.7866, -84.3832).round() as u64
    );
    let records = example.search(json!({}));
    assert!(records[0].get("distance_meters").is_none());
}

#[test]
fn near_across_the_antimeridian_finds_both_sides() {
    let mut example = fixture();
    let east = example.property_at(Some(0.0), Some(179.9995));
    let west = example.property_at(Some(0.0), Some(-179.9995));
    let far = example.property_at(Some(0.0), Some(179.9));
    let sales = [
        sale_at(&mut example, east, "2025-01-01"),
        sale_at(&mut example, west, "2025-02-01"),
    ];
    sale_at(&mut example, far, "2025-03-01");
    let records = example.search(json!({
        "near": {"latitude": 0.0, "longitude": 179.9999, "radius_meters": 200}
    }));
    assert_eq!(ids(&records), sorted(&sales));
    assert!(
        records
            .iter()
            .all(|record| record["distance_meters"].is_u64())
    );
}

#[test]
fn excluded_count_ignores_the_limit() {
    let mut example = fixture();
    let mut unlocated = vec![];
    for day in 1..=5 {
        let property = example.property_at(None, None);
        sale_at(&mut example, property, &format!("2025-01-0{day}"));
        unlocated.push(property);
    }
    for (day, longitude) in [(6, -75.000), (7, -75.001)] {
        let property = example.property_at(Some(40.0), Some(longitude));
        sale_at(&mut example, property, &format!("2025-01-0{day}"));
    }
    let covering = json!({"west": -75.01, "south": 39.99, "east": -74.99, "north": 40.01});
    let results = example.search_results(json!({"viewport": covering, "limit": 1}));
    assert_eq!(results.records.len(), 1);
    assert_eq!(results.excluded_without_location, Some(5));
    let results = example.search_results(json!({
        "viewport": {"west": 0.0, "south": 0.0, "east": 1.0, "north": 1.0}
    }));
    assert!(results.records.is_empty());
    assert_eq!(results.excluded_without_location, Some(5));
    // The count applies every other filter: only the first two unlocated sales are on or before the 2nd.
    let results = example.search_results(json!({"viewport": covering, "date_to": "2025-01-02"}));
    assert!(results.records.is_empty());
    assert_eq!(results.excluded_without_location, Some(2));
    let results = example.search_results(json!({"viewport": covering, "kind": "lease"}));
    assert!(results.records.is_empty());
    assert_eq!(results.excluded_without_location, Some(0));

    for property in &unlocated {
        let input = PropertyInput {
            latitude: Some(40.0),
            longitude: Some(-75.0),
            ..PropertyInput::default()
        };
        example
            .store
            .write(&example.actor, |transaction| {
                transaction.update_property(property, 1, &input)
            })
            .unwrap();
    }
    let results = example.search_results(json!({"viewport": covering, "limit": 100}));
    assert_eq!(results.records.len(), 7);
    assert_eq!(results.excluded_without_location, Some(0));
    assert_eq!(
        example.search_results(json!({})).excluded_without_location,
        None
    );
}

#[test]
fn undated_records_sort_last_and_ties_break_by_kind_then_id() {
    let mut example = fixture();
    let property = example.property;
    // The transfer's id is older, so only the kind puts the sale first.
    let transfer = write!(
        example,
        write_transfer,
        example.record::<NewTransfer>(json!({
            "property_id": property,
            "recorded_date": "2025-03-14",
            "instrument_type": "warranty_deed"
        }))
    )
    .unwrap()
    .id;
    let sale = example.sale();
    let listing = example.listing("active");
    // A second sale on the same date, on another property, ties on date and kind.
    let other = example.property_at(None, None);
    let other_sale = sale_at(&mut example, other, "2025-03-14");
    let order = |records: Vec<Value>| {
        records
            .iter()
            .map(|record| (record["kind"].clone(), record["id"].clone()))
            .collect::<Vec<_>>()
    };
    let sales = sorted(&[sale, other_sale]);
    assert_eq!(
        order(example.search(json!({"limit": 3}))),
        [
            (json!("sale"), json!(sales[0])),
            (json!("sale"), json!(sales[1])),
            (json!("transfer"), json!(transfer))
        ]
    );
    let records = example.search(json!({}));
    assert_eq!(records.len(), 4);
    assert_eq!(order(records)[3], (json!("listing"), json!(listing)));
}

#[test]
fn unknown_area_is_not_found() {
    let mut example = fixture();
    let problems = errors(&mut example, json!({"area": {"name": "Nowhere"}}));
    assert_eq!(
        (problems[0].code, problems[0].path.as_str()),
        (ProblemCode::NotFound, "area")
    );
    let problems = errors(&mut example, json!({"area": {}}));
    assert_eq!(
        (problems[0].code, problems[0].path.as_str()),
        (ProblemCode::MissingRequired, "area")
    );
}

#[test]
fn shape_problems_use_the_shape_path() {
    let mut example = fixture();
    let problems = errors(
        &mut example,
        json!({"shape": {"type": "Polygon", "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 1]]]}}),
    );
    assert_eq!(
        (problems[0].code, problems[0].path.as_str()),
        (ProblemCode::InvalidValue, "shape.coordinates[0]")
    );
}

#[test]
fn extreme_viewports_never_panic() {
    // The fixture property is at latitude 33.7866, longitude -84.3832.
    let mut example = fixture();
    let sale = example.sale();
    let east = example.property_at(Some(0.5), Some(175.0));
    let west = example.property_at(Some(0.5), Some(-175.0));
    let middle = example.property_at(Some(0.5), Some(0.0));
    let crossing = [
        sale_at(&mut example, east, "2025-01-01"),
        sale_at(&mut example, west, "2025-02-01"),
    ];
    let prime_meridian = sale_at(&mut example, middle, "2025-03-01");
    for (viewport, expected) in [
        // 1.7e308 is a whole multiple of 360 in floating point, so it wraps to 0: a
        // zero-width sliver on the prime meridian at every latitude, never the world.
        (
            json!({"west": 1.7e308, "south": -1e308, "east": 1.7e308, "north": 1e308}),
            sorted(&[prime_meridian]),
        ),
        // Wider than the world: every longitude within the latitudes.
        (
            json!({"west": -1.7e308, "south": 33.0, "east": 1.7e308, "north": 34.0}),
            sorted(&[sale]),
        ),
        (
            json!({"west": 1.7e308, "south": 33.0, "east": -1.7e308, "north": 34.0}),
            vec![],
        ),
        // Panned across the antimeridian: both sides, never the middle of the map.
        (
            json!({"west": 170.0, "south": 0.0, "east": 190.0, "north": 1.0}),
            sorted(&crossing),
        ),
    ] {
        let records = example.search(json!({"viewport": viewport}));
        assert_eq!(ids(&records), expected, "{viewport}");
        let places = example.search_places(json!({"viewport": viewport}));
        assert_eq!(places.properties.len(), expected.len(), "{viewport}");
    }
    let problems = errors(
        &mut example,
        json!({"viewport": {"west": 1.0, "south": 2.0, "east": 3.0, "north": 1.0}}),
    );
    assert_eq!(problems[0].path, "viewport.south");
}

#[test]
fn properties_without_records_are_found_by_place() {
    let mut example = fixture();
    let property = example.property_with(json!({
        "name": "Prairie Lot",
        "latitude": 40.5,
        "longitude": -100.5,
        "address": {"unparsed_address": "1 Prairie Road, Hays, KS 67601"}
    }));
    let results = example.search_places(json!({
        "viewport": {"west": -100.6, "south": 40.4, "east": -100.4, "north": 40.6}
    }));
    assert_eq!(place_ids(&results), [property.to_string()]);
    let place = &results.properties[0];
    assert_eq!(place.name.as_deref(), Some("Prairie Lot"));
    assert_eq!(
        place.address.as_deref(),
        Some("1 Prairie Road, Hays, KS 67601")
    );
    assert_eq!(
        (place.latitude, place.longitude),
        (Some(40.5), Some(-100.5))
    );
    assert_eq!(place.distance_meters, None);
    // The fixture's parent property has no coordinates.
    assert_eq!(results.excluded_without_location, Some(1));
}

#[test]
fn property_search_orders_by_id_and_limits() {
    let mut example = fixture();
    let mut created = (0..3)
        .map(|offset| example.property_at(Some(45.0 + offset as f64 * 0.001), Some(10.0)))
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    created.sort();
    let covering = json!({"west": 9.9, "south": 44.9, "east": 10.1, "north": 45.1});
    let results = example.search_places(json!({"viewport": covering, "limit": 2}));
    assert_eq!(place_ids(&results), created[..2]);

    let Err(StoreError::Problems(problems)) = example
        .store
        .search_properties(&from_value(json!({"limit": 501})).unwrap())
    else {
        panic!("expected problems")
    };
    assert_eq!(
        (problems[0].code, problems[0].path.as_str()),
        (ProblemCode::InvalidValue, "limit")
    );

    for _ in 0..98 {
        example.property_at(Some(45.0), Some(10.05));
    }
    let results = example.search_places(json!({"viewport": covering}));
    assert_eq!(results.properties.len(), 100);
    let mut ordered = place_ids(&results);
    ordered.sort();
    assert_eq!(place_ids(&results), ordered);
    let results = example.search_places(json!({"viewport": covering, "limit": 500}));
    assert_eq!(results.properties.len(), 101);
}

#[test]
fn use_class_and_use_type_filter() {
    let mut example = fixture();
    let mut property = |use_type: &str, latitude: Option<f64>| {
        example.property_with(json!({
            "use_class": "commercial_sale",
            "use_type": use_type,
            "latitude": latitude,
            "longitude": latitude.map(|_| 20.0)
        }))
    };
    let office = property("office", Some(10.0));
    let retail = property("retail", Some(10.001));
    property("office", None);
    property("retail", None);
    property("retail", None);
    let covering = json!({"west": 19.9, "south": 9.9, "east": 20.1, "north": 10.1});

    let results = example.search_places(json!({"viewport": covering, "use_type": "office"}));
    assert_eq!(place_ids(&results), [office.to_string()]);
    assert_eq!(results.properties[0].use_type.as_deref(), Some("office"));
    assert_eq!(
        results.properties[0].use_class.as_deref(),
        Some("commercial_sale")
    );
    assert_eq!(results.excluded_without_location, Some(1));

    let results = example.search_places(json!({
        "viewport": covering, "use_class": "commercial_sale", "use_type": "retail"
    }));
    assert_eq!(place_ids(&results), [retail.to_string()]);
    assert_eq!(results.excluded_without_location, Some(2));

    let results = example.search_places(json!({"use_type": "office"}));
    assert!(place_ids(&results).contains(&office.to_string()));
    assert!(!place_ids(&results).contains(&retail.to_string()));
    assert_eq!(results.excluded_without_location, None);
}

#[test]
fn property_distances_are_whole_meters() {
    // The fixture property is at latitude 33.7866, longitude -84.3832.
    let mut example = fixture();
    let nearby = example.property_at(Some(33.7880), Some(-84.3832));
    let results = example.search_places(json!({
        "near": {"latitude": 33.7900, "longitude": -84.3832, "radius_meters": 1000}
    }));
    let mut expected = vec![example.property.to_string(), nearby.to_string()];
    expected.sort();
    assert_eq!(place_ids(&results), expected);
    for place in &results.properties {
        let (latitude, longitude) = (place.latitude.unwrap(), place.longitude.unwrap());
        let meters = haversine_meters(33.7900, -84.3832, latitude, longitude).round() as u64;
        assert_eq!(place.distance_meters, Some(meters));
        assert!(to_value(place).unwrap()["distance_meters"].is_u64());
    }
    let results = example.search_places(json!({}));
    assert!(
        results
            .properties
            .iter()
            .all(|place| to_value(place).unwrap().get("distance_meters").is_none())
    );
}
