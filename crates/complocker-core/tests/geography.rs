use complocker_core::geography::{
    AreaReference, Boundary, BoundingBox, GeographicFilter, LongitudeSpan,
    MAXIMUM_BOUNDARY_POSITIONS, Near, Viewport,
};
use complocker_core::id::Id;
use complocker_core::problem::ProblemCode;
use serde_json::json;

fn square(west: f64, south: f64, east: f64, north: f64) -> serde_json::Value {
    json!([[
        [west, south],
        [east, south],
        [east, north],
        [west, north],
        [west, south]
    ]])
}

#[test]
fn polygon_feature_and_collection_reduce_to_one_multipolygon() {
    let polygon = json!({"type":"Polygon","coordinates":square(0.0,0.0,1.0,1.0)});
    let feature = json!({"type":"Feature","properties":{"name":"x"},"geometry":polygon});
    let collection = json!({"type":"FeatureCollection","features":[
        feature.clone(),
        {"type":"Feature","properties":null,"geometry":{"type":"Polygon","coordinates":square(1.0,0.0,2.0,1.0)}}
    ]});
    let one = Boundary::parse(&feature, "boundary").unwrap();
    assert_eq!(one, Boundary::parse(&polygon, "boundary").unwrap());
    assert_eq!(one.to_value()["type"], "MultiPolygon");
    let two = Boundary::parse(&collection, "boundary").unwrap();
    assert_eq!(two.polygon_count(), 2);
    assert_eq!(two.position_count(), 10);
}

#[test]
fn canonical_text_is_stable_and_unrounded() {
    let value = json!({"type":"Polygon","coordinates":[[[-84.296875,33.7734375],[-84.28125,33.7734375],[-84.28125,33.78125],[-84.296875,33.7734375]]]});
    let boundary = Boundary::parse(&value, "boundary").unwrap();
    let text = boundary.canonical_json();
    assert!(text.starts_with(r#"{"type":"MultiPolygon","coordinates":[[[[-84.296875,33.7734375]"#));
    let again = Boundary::parse(&serde_json::from_str(&text).unwrap(), "boundary").unwrap();
    assert_eq!(again.canonical_json(), text);
    // A decimal that is not exact in binary survives text and back unchanged.
    let decimal = json!({"type":"Polygon","coordinates":[[[-84.3832,33.7866],[-84.3831,33.7866],[-84.3831,33.7867],[-84.3832,33.7866]]]});
    let first = Boundary::parse(&decimal, "boundary").unwrap();
    let second = Boundary::parse(
        &serde_json::from_str(&first.canonical_json()).unwrap(),
        "boundary",
    )
    .unwrap();
    assert_eq!(first, second);
}

#[test]
fn altitude_is_dropped_and_integers_and_negative_zero_are_normalized() {
    let value = json!({"type":"Polygon","coordinates":[[[-0.0,0,12.5],[1,0,12.5],[1,1,12.5],[-0.0,0,12.5]]]});
    let boundary = Boundary::parse(&value, "boundary").unwrap();
    assert_eq!(boundary.position_count(), 4);
    assert_eq!(
        boundary.to_value()["coordinates"][0][0][1],
        json!([1.0, 0.0])
    );
    assert!(!boundary.canonical_json().contains("-0.0"));
    let summary = boundary.bounding_box();
    assert!(summary.west.is_sign_positive() && summary.south.is_sign_positive());
}

#[test]
fn covers_includes_edges_vertices_and_hole_edges_but_not_hole_interiors() {
    let value = json!({"type":"Polygon","coordinates":[
        [[0.0,0.0],[4.0,0.0],[4.0,4.0],[0.0,4.0],[0.0,0.0]],
        [[1.0,1.0],[1.0,3.0],[3.0,3.0],[3.0,1.0],[1.0,1.0]]]});
    let boundary = Boundary::parse(&value, "boundary").unwrap();
    assert!(boundary.covers(0.5, 0.5)); // interior; arguments are (latitude, longitude)
    assert!(boundary.covers(0.0, 2.0)); // outer edge
    assert!(boundary.covers(4.0, 4.0)); // vertex
    assert!(boundary.covers(1.0, 2.0)); // hole edge
    assert!(!boundary.covers(2.0, 2.0)); // hole interior
    assert!(!boundary.covers(5.0, 5.0));
}

#[test]
fn touching_and_overlapping_parts_are_accepted() {
    // Together the two squares span longitude 0 to 2 and latitude 0 to 1.
    let touching = json!({"type":"MultiPolygon","coordinates":[square(0.0,0.0,1.0,1.0), square(1.0,0.0,2.0,1.0)]});
    let overlapping = json!({"type":"MultiPolygon","coordinates":[square(0.0,0.0,2.0,2.0), square(1.0,1.0,3.0,3.0)]});
    let touching = Boundary::parse(&touching, "boundary").unwrap();
    assert!(touching.covers(0.5, 1.0)); // on the shared edge
    assert!(touching.covers(0.5, 1.5)); // latitude 0.5, longitude 1.5
    assert!(!touching.covers(1.5, 0.5)); // swapped arguments must fail
    assert!(Boundary::parse(&overlapping, "boundary").is_ok());
}

#[test]
fn rejections_name_the_problem_and_path() {
    let cases = [
        (
            json!({"type":"Polygon","coordinates":[[[0.0,0.0],[1.0,0.0],[1.0,1.0],[0.0,1.0]]]}),
            "boundary.coordinates[0]",
        ), // unclosed
        (
            json!({"type":"Polygon","coordinates":[[[0.0,0.0],[2.0,2.0],[2.0,0.0],[0.0,2.0],[0.0,0.0]]]}),
            "boundary.coordinates[0]",
        ), // bow tie
        (
            json!({"type":"Polygon","coordinates":[square(0.0,0.0,1.0,1.0)[0].clone(), square(5.0,5.0,6.0,6.0)[0].clone()]}),
            "boundary.coordinates[1]",
        ), // hole outside shell
        (
            json!({"type":"Polygon","coordinates":[[[170.0,0.0],[-170.0,0.0],[-170.0,1.0],[170.0,1.0],[170.0,0.0]]]}),
            "boundary.coordinates[0]",
        ), // wider than 180 degrees
        (
            json!({"type":"Point","coordinates":[0.0,0.0]}),
            "boundary.type",
        ),
        (
            json!({"type":"Polygon","coordinates":[]}),
            "boundary.coordinates",
        ),
        (
            json!({"type":"MultiPolygon","coordinates":[]}),
            "boundary.coordinates",
        ),
        (
            json!({"type":"FeatureCollection","features":[]}),
            "boundary.features",
        ),
        (
            json!({"type":"Feature","properties":{},"geometry":null}),
            "boundary.geometry",
        ),
        (
            json!({"type":"Polygon","coordinates":[[[0.0,0.0],[1.0],[1.0,1.0],[0.0,0.0]]]}),
            "boundary.coordinates[0][1]",
        ), // one-number position
    ];
    for (value, path) in cases {
        let problems = Boundary::parse(&value, "boundary").unwrap_err();
        assert_eq!(problems[0].code, ProblemCode::InvalidValue, "{value}");
        assert_eq!(problems[0].path, path, "{value}");
    }
}

#[test]
fn projected_coordinates_are_rejected_with_a_conversion_hint() {
    let value =
        json!({"type":"Polygon","coordinates":square(2230000.0,1370000.0,2231000.0,1371000.0)});
    let problems = Boundary::parse(&value, "boundary").unwrap_err();
    assert_eq!(problems[0].path, "boundary.coordinates[0][0]");
    assert!(problems[0].hint.as_deref().unwrap().contains("EPSG:4326"));
    let projected = json!({"type":"name","properties":{"name":"EPSG:2240"}});
    let named = json!({"type":"Polygon","crs":projected,"coordinates":square(0.0,0.0,1.0,1.0)});
    assert_eq!(
        Boundary::parse(&named, "boundary").unwrap_err()[0].path,
        "boundary.crs"
    );
    let nested = json!({"type":"Feature","properties":{},"geometry":{"type":"Polygon","crs":projected,"coordinates":square(0.0,0.0,1.0,1.0)}});
    assert_eq!(
        Boundary::parse(&nested, "boundary").unwrap_err()[0].path,
        "boundary.geometry.crs"
    );
    for accepted in [
        json!(null),
        json!({"type":"name","properties":{"name":"urn:ogc:def:crs:OGC:1.3:CRS84"}}),
    ] {
        let value = json!({"type":"Polygon","crs":accepted,"coordinates":square(0.0,0.0,1.0,1.0)});
        assert!(Boundary::parse(&value, "boundary").is_ok());
    }
}

#[test]
fn boundaries_over_the_position_limit_are_rejected() {
    let count = MAXIMUM_BOUNDARY_POSITIONS + 1;
    let mut ring: Vec<[f64; 2]> = (0..count - 1)
        .map(|index| {
            let angle = index as f64 / (count - 1) as f64 * std::f64::consts::TAU;
            [angle.cos(), angle.sin()]
        })
        .collect();
    ring.push(ring[0]);
    let problems =
        Boundary::parse(&json!({"type":"Polygon","coordinates":[ring]}), "boundary").unwrap_err();
    assert_eq!(problems[0].path, "boundary");
    assert!(problems[0].hint.as_deref().unwrap().contains("simplify"));
}

#[test]
fn oversized_input_is_rejected_before_its_positions_are_read() {
    // Every position is malformed, yet the count is reported, so nothing was parsed.
    let ring = vec![json!(null); MAXIMUM_BOUNDARY_POSITIONS + 1];
    let collection = json!({"type":"FeatureCollection","features":[
        {"type":"Feature","properties":null,"geometry":{"type":"Polygon","coordinates":square(0.0,0.0,1.0,1.0)}},
        {"type":"Feature","properties":null,"geometry":{"type":"Polygon","coordinates":[ring]}}
    ]});
    let problems = Boundary::parse(&collection, "shape").unwrap_err();
    assert_eq!(problems[0].path, "shape");
}

#[test]
fn nested_rejections_name_the_full_path() {
    let good = json!({"type":"Feature","properties":null,"geometry":{"type":"Polygon","coordinates":square(0.0,0.0,1.0,1.0)}});
    let cases = [
        (
            json!({"type":"MultiPolygon","coordinates":[square(0.0,0.0,1.0,1.0), [[[0.0,0.0],[1.0,0.0],[1.0,1.0],[0.0,1.0]]]]}),
            "boundary.coordinates[1][0]",
        ),
        (
            json!({"type":"MultiPolygon","coordinates":[[square(0.0,0.0,1.0,1.0)[0].clone(), square(5.0,5.0,6.0,6.0)[0].clone()]]}),
            "boundary.coordinates[0][1]",
        ),
        (
            json!({"type":"MultiPolygon","coordinates":[square(0.0,0.0,1.0,1.0), []]}),
            "boundary.coordinates[1]",
        ),
        (
            json!({"type":"Polygon","coordinates":[7]}),
            "boundary.coordinates[0]",
        ),
        (
            json!({"type":"FeatureCollection","features":[good.clone(),
                {"type":"Feature","properties":null,"geometry":{"type":"Polygon","coordinates":[[[0.0,0.0],[1.0,0.0],[1.0,"x"],[0.0,0.0]]]}}]}),
            "boundary.features[1].geometry.coordinates[0][2]",
        ),
        (
            json!({"type":"FeatureCollection","features":[good.clone(),
                {"type":"Feature","properties":null,"geometry":{"type":"Point","coordinates":[0.0,0.0]}}]}),
            "boundary.features[1].geometry.type",
        ),
        (
            json!({"type":"FeatureCollection","features":[{"type":"Polygon","coordinates":square(0.0,0.0,1.0,1.0)}]}),
            "boundary.features[0].type",
        ),
        (
            json!({"type":"FeatureCollection","features":[good.clone(),
                {"type":"Feature","properties":null,"geometry":null}]}),
            "boundary.features[1].geometry",
        ),
        (
            json!({"type":"FeatureCollection","features":[good,
                {"type":"Feature","properties":null,"crs":{"type":"name","properties":{"name":"EPSG:2240"}},
                 "geometry":{"type":"Polygon","coordinates":square(0.0,0.0,1.0,1.0)}}]}),
            "boundary.features[1].crs",
        ),
    ];
    for (value, path) in cases {
        let problems = Boundary::parse(&value, "boundary").unwrap_err();
        assert_eq!(problems[0].code, ProblemCode::InvalidValue, "{value}");
        assert_eq!(problems[0].path, path, "{value}");
    }
}

#[test]
fn large_malformed_values_are_not_echoed() {
    let mut position = vec![json!(500.0); 1000];
    position[1] = json!(0.0);
    let value = json!({"type":"Polygon","coordinates":[[position]]});
    let problems = Boundary::parse(&value, "boundary").unwrap_err();
    assert_eq!(problems[0].path, "boundary.coordinates[0][0]");
    assert_eq!(problems[0].received, None);
    let long_type = json!({"type":"x".repeat(10_000),"coordinates":[]});
    assert_eq!(
        Boundary::parse(&long_type, "boundary").unwrap_err()[0].received,
        None
    );
    // Small values are still echoed.
    let small =
        json!({"type":"Polygon","coordinates":[[[500.0,0.0],[1.0,0.0],[1.0,1.0],[500.0,0.0]]]});
    assert_eq!(
        Boundary::parse(&small, "boundary").unwrap_err()[0].received,
        Some(json!([500.0, 0.0]))
    );
}

#[test]
fn every_accepted_coordinate_system_name_is_accepted_at_every_level() {
    for name in [
        "urn:ogc:def:crs:OGC:1.3:CRS84",
        "EPSG:4326",
        "urn:ogc:def:crs:EPSG::4326",
    ] {
        let system = json!({"type":"name","properties":{"name":name}});
        let geometry = json!({"type":"Polygon","crs":system,"coordinates":square(0.0,0.0,1.0,1.0)});
        let feature = json!({"type":"Feature","crs":system,"properties":null,"geometry":geometry});
        let collection = json!({"type":"FeatureCollection","crs":system,"features":[feature]});
        assert!(Boundary::parse(&collection, "boundary").is_ok(), "{name}");
    }
}

#[test]
fn bounding_box_spans_every_polygon() {
    let value = json!({"type":"MultiPolygon","coordinates":[
        square(-84.5, 33.5, -84.25, 33.75),
        square(-84.0, 33.25, -83.75, 33.5)]});
    let boundary = Boundary::parse(&value, "boundary").unwrap();
    assert_eq!(
        boundary.bounding_box(),
        BoundingBox {
            west: -84.5,
            south: 33.25,
            east: -83.75,
            north: 33.75
        }
    );
}

#[test]
fn unwrapped_viewports_are_normalized() {
    let region = |west, east| {
        Viewport {
            west,
            south: -10.0,
            east,
            north: 10.0,
        }
        .normalize("viewport")
        .unwrap()
    };
    let crossing_span = |west, east| LongitudeSpan::Crossing { west, east };
    assert_eq!(
        region(170.0, 190.0).longitudes,
        crossing_span(170.0, -170.0)
    );
    assert_eq!(
        region(170.0, -170.0).longitudes,
        crossing_span(170.0, -170.0)
    );
    assert_eq!(region(-540.0, 540.0).longitudes, LongitudeSpan::All);
    assert_eq!(
        region(-200.0, -160.0).longitudes,
        crossing_span(160.0, -160.0)
    );
    assert_eq!(
        region(-10.0, 180.0).longitudes,
        LongitudeSpan::Between {
            west: -10.0,
            east: 180.0
        }
    );
    assert_eq!(region(360.0, 540.0).longitudes, crossing_span(0.0, -180.0));
    let crossing = region(170.0, 190.0);
    assert!(
        crossing.contains(0.0, 179.5)
            && crossing.contains(0.0, -179.5)
            && !crossing.contains(0.0, 0.0)
    );
    assert_eq!(crossing.boxes().len(), 2);
    assert_eq!(region(-540.0, 540.0).boxes().len(), 1);
}

#[test]
fn narrow_and_decimal_viewports_keep_their_exact_bounds() {
    let region = |west, east| {
        Viewport {
            west,
            south: -10.0,
            east,
            north: 10.0,
        }
        .normalize("viewport")
        .unwrap()
    };
    // Zero width is one meridian, not the whole world.
    let meridian = region(180.0, 180.0);
    assert_eq!(
        meridian.longitudes,
        LongitudeSpan::Between {
            west: 180.0,
            east: 180.0
        }
    );
    assert!(
        meridian.contains(0.0, 180.0)
            && !meridian.contains(0.0, 179.0)
            && !meridian.contains(0.0, -180.0)
    );
    // In-range values are not passed through the wrap, so 0.1 stays 0.1.
    let decimal = region(0.1, 0.3);
    assert_eq!(
        decimal.longitudes,
        LongitudeSpan::Between {
            west: 0.1,
            east: 0.3
        }
    );
    assert!(decimal.contains(0.0, 0.1) && decimal.contains(0.0, 0.3));
}

#[test]
fn viewport_latitudes_clamp_and_inverted_viewports_fail() {
    let viewport = |west, south, north| Viewport {
        west,
        south,
        east: 1.0,
        north,
    };
    let region = viewport(0.0, -95.0, 95.0).normalize("viewport").unwrap();
    assert_eq!((region.south, region.north), (-90.0, 90.0));
    let problem = viewport(0.0, 2.0, 1.0).normalize("viewport").unwrap_err();
    assert_eq!(problem.path, "viewport.south");
    let problem = viewport(f64::NAN, 0.0, 1.0)
        .normalize("viewport")
        .unwrap_err();
    assert_eq!(problem.path, "viewport.west");
}

#[test]
fn near_matches_the_existing_haversine_rule() {
    let near = Near {
        latitude: 33.7866,
        longitude: -84.3832,
        radius_meters: 100.0,
    };
    assert!(near.contains(33.7866, -84.3832));
    assert!(!near.contains(33.7880, -84.3832));
    assert!((near.distance_meters(33.7870, -84.3832) - 44.5).abs() < 1.0);
}

#[test]
fn radius_boxes_wrap_the_antimeridian_and_span_the_poles() {
    let near = |latitude, longitude| Near {
        latitude,
        longitude,
        radius_meters: 1000.0,
    };
    assert_eq!(near(0.0, 0.0).boxes().len(), 1);
    for longitude in [179.999, -179.999] {
        let boxes = near(0.0, longitude).boxes();
        assert_eq!(boxes.len(), 2);
        assert_eq!((boxes[0].east, boxes[1].west), (180.0, -180.0));
        assert!(boxes[0].west > 179.0 && boxes[1].east < -179.0);
    }
    let pole = near(89.999, 10.0).boxes();
    assert_eq!(pole.len(), 1);
    assert_eq!((pole[0].west, pole[0].east), (-180.0, 180.0));
}

#[test]
fn invalid_radius_filters_name_every_bad_field() {
    let near = Near {
        latitude: 91.0,
        longitude: f64::NAN,
        radius_meters: -1.0,
    };
    let paths: Vec<String> = near
        .validate("near")
        .into_iter()
        .map(|problem| problem.path)
        .collect();
    assert_eq!(
        paths,
        ["near.latitude", "near.longitude", "near.radius_meters"]
    );
}

#[test]
fn an_area_reference_names_exactly_one_of_id_or_name() {
    let id = Some(Id::new_v7());
    let name = Some("Downtown".to_string());
    let check = |id, name| AreaReference { id, name }.validate("name", "id");
    assert!(check(id, None).is_ok() && check(None, name.clone()).is_ok());
    let problem = check(None, None).unwrap_err();
    assert_eq!(
        (problem.code, problem.path.as_str()),
        (ProblemCode::MissingRequired, "id")
    );
    let problem = check(id, name).unwrap_err();
    assert_eq!(
        (problem.code, problem.path.as_str()),
        (ProblemCode::InvalidValue, "name")
    );
}

#[test]
fn a_geographic_filter_requires_every_present_part() {
    let empty = GeographicFilter::default();
    assert!(empty.is_empty() && empty.matches(0.0, 0.0) && empty.box_sets().is_empty());
    let shape = |west, east| {
        let value = json!({"type":"Polygon","coordinates":square(west, 0.0, east, 1.0)});
        Some(Boundary::parse(&value, "shape").unwrap())
    };
    let viewport = Viewport {
        west: 0.0,
        south: 0.0,
        east: 4.0,
        north: 1.0,
    };
    let filter = GeographicFilter {
        near: Some(Near {
            latitude: 0.5,
            longitude: 1.5,
            radius_meters: 100_000.0,
        }),
        area: shape(0.0, 2.0),
        viewport: Some(viewport.normalize("viewport").unwrap()),
        shape: shape(1.0, 3.0),
    };
    assert!(!filter.is_empty() && filter.matches(0.5, 1.5));
    assert!(!filter.matches(0.5, 0.5)); // outside the shape only
    assert!(!filter.matches(0.5, 2.5)); // outside the area only
    assert_eq!(filter.box_sets().len(), 4);
}
