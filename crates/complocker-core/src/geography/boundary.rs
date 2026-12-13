use geo::algorithm::validation::{InvalidPolygon, RingRole};
use geo::{BoundingRect, CoordsIter, Covers, Validation};
use geo_types::{Coord, LineString, MultiPolygon, Point, Polygon};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::MAXIMUM_BOUNDARY_POSITIONS;
use crate::input::{field_path, problem};
use crate::problem::{Problem, ProblemCode};

const ACCEPTED_COORDINATE_SYSTEMS: [&str; 3] = [
    "urn:ogc:def:crs:OGC:1.3:CRS84",
    "EPSG:4326",
    "urn:ogc:def:crs:EPSG::4326",
];

const CONVERSION_HINT: &str = "Coordinates must be WGS84 longitude and latitude in decimal degrees. \
Values like these usually come from a projected system such as State Plane; convert the shape to \
WGS84 (EPSG:4326) first, for example with `ogr2ogr -t_srs EPSG:4326`.";

const SIMPLIFY_HINT: &str = "Simplify the boundary to fewer positions first, for example with \
`mapshaper -simplify`.";

const ANTIMERIDIAN_HINT: &str = "A ring may span at most 180 degrees of longitude. Split a shape \
that crosses the antimeridian into a MultiPolygon with one part on each side (RFC 7946 section 3.1.9).";

/// The longest text a problem echoes back from the input.
const MAXIMUM_ECHOED_CHARACTERS: usize = 100;

/// The most members an array may have and still be echoed back in a problem.
const MAXIMUM_ECHOED_ARRAY_MEMBERS: usize = 4;

/// A search shape: every polygon of a GeoJSON Polygon, MultiPolygon, Feature or
/// FeatureCollection, reduced to one two-dimensional multi-polygon in input order.
#[derive(Clone, Debug, PartialEq)]
pub struct Boundary(MultiPolygon<f64>);

/// A longitude-latitude rectangle in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BoundingBox {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}

#[derive(Serialize)]
struct CanonicalMultiPolygon {
    #[serde(rename = "type")]
    kind: &'static str,
    coordinates: Vec<Vec<Vec<[f64; 2]>>>,
}

/// What a GeoJSON object at a given place in the input may be.
#[derive(Clone, Copy, PartialEq)]
enum Expected {
    AnyShape,
    Feature,
    Geometry,
}

struct RawRing {
    path: String,
    positions: Vec<Coord<f64>>,
}

struct RawPolygon {
    path: String,
    rings: Vec<RawRing>,
}

/// One pass over the GeoJSON input: the polygons found so far and how many
/// positions they hold, so an oversized input stops before it is fully read.
struct Walk<'a> {
    root: &'a str,
    polygons: Vec<RawPolygon>,
    position_count: usize,
}

fn invalid(path: &str, message: &str) -> Problem {
    problem(ProblemCode::InvalidValue, path, message)
}

fn with_hint(mut issue: Problem, hint: &str) -> Problem {
    issue.hint = Some(hint.into());
    issue
}

/// A copy of `value` small enough to echo back in a problem, or `None` when it
/// is too large to repeat.
fn echoed(value: &Value) -> Option<Value> {
    let small = match value {
        Value::String(text) => text.chars().count() <= MAXIMUM_ECHOED_CHARACTERS,
        Value::Array(items) => {
            items.len() <= MAXIMUM_ECHOED_ARRAY_MEMBERS
                && items
                    .iter()
                    .all(|item| matches!(item, Value::Null | Value::Bool(_) | Value::Number(_)))
        }
        Value::Object(_) => false,
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
    };
    small.then(|| value.clone())
}

impl Boundary {
    /// Parses and validates a GeoJSON shape. `path` names the input field, such as
    /// `boundary` or `shape`, and prefixes every problem path.
    pub fn parse(value: &Value, path: &str) -> Result<Boundary, Vec<Problem>> {
        Self::parse_one(value, path).map_err(|issue| vec![issue])
    }

    fn parse_one(value: &Value, path: &str) -> Result<Boundary, Problem> {
        let mut walk = Walk {
            root: path,
            polygons: Vec::new(),
            position_count: 0,
        };
        walk.collect_object(value, path, Expected::AnyShape)?;

        for ring in walk.polygons.iter().flat_map(|polygon| &polygon.rings) {
            check_ring(ring)?;
        }

        let mut polygons = Vec::with_capacity(walk.polygons.len());
        for raw in walk.polygons {
            let (ring_paths, rings): (Vec<String>, Vec<LineString<f64>>) = raw
                .rings
                .into_iter()
                .map(|ring| (ring.path, LineString::new(ring.positions)))
                .unzip();
            let mut rings = rings.into_iter();
            let exterior = rings.next().expect("a polygon has at least one ring");
            let polygon = Polygon::new(exterior, rings.collect());
            if let Err(error) = polygon.check_validation() {
                return Err(validation_problem(&raw.path, &ring_paths, &error));
            }
            polygons.push(polygon);
        }
        Ok(Boundary(MultiPolygon::new(polygons)))
    }

    /// The boundary as GeoJSON MultiPolygon text, with `type` before `coordinates`
    /// and every coordinate written unrounded.
    pub fn canonical_json(&self) -> String {
        let canonical = CanonicalMultiPolygon {
            kind: "MultiPolygon",
            coordinates: self
                .0
                .iter()
                .map(|polygon| {
                    std::iter::once(polygon.exterior())
                        .chain(polygon.interiors())
                        .map(|ring| {
                            ring.coords()
                                .map(|coordinate| [coordinate.x, coordinate.y])
                                .collect()
                        })
                        .collect()
                })
                .collect(),
        };
        serde_json::to_string(&canonical).expect("finite coordinates always serialize")
    }

    /// The boundary as a GeoJSON MultiPolygon value.
    pub fn to_value(&self) -> Value {
        serde_json::from_str(&self.canonical_json()).expect("canonical text is valid JSON")
    }

    pub fn bounding_box(&self) -> BoundingBox {
        let rectangle = self
            .0
            .bounding_rect()
            .expect("a boundary has at least one position");
        BoundingBox {
            west: rectangle.min().x,
            south: rectangle.min().y,
            east: rectangle.max().x,
            north: rectangle.max().y,
        }
    }

    pub fn polygon_count(&self) -> usize {
        self.0.0.len()
    }

    pub fn position_count(&self) -> usize {
        self.0.coords_count()
    }

    /// Whether any polygon covers the point: its interior or its boundary,
    /// including the boundary of a hole.
    pub fn covers(&self, latitude: f64, longitude: f64) -> bool {
        let point = Point::new(longitude, latitude);
        self.0.iter().any(|polygon| polygon.covers(&point))
    }
}

impl Walk<'_> {
    fn collect_object(
        &mut self,
        value: &Value,
        path: &str,
        expected: Expected,
    ) -> Result<(), Problem> {
        let Some(object) = value.as_object() else {
            return Err(invalid(path, "Expected a GeoJSON object."));
        };
        let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
        let allowed = match expected {
            Expected::AnyShape => {
                matches!(
                    kind,
                    "Polygon" | "MultiPolygon" | "Feature" | "FeatureCollection"
                )
            }
            Expected::Feature => kind == "Feature",
            Expected::Geometry => matches!(kind, "Polygon" | "MultiPolygon"),
        };
        if !allowed {
            let wanted = match expected {
                Expected::AnyShape => "Polygon, MultiPolygon, Feature or FeatureCollection",
                Expected::Feature => "Feature",
                Expected::Geometry => "Polygon or MultiPolygon",
            };
            let mut issue = invalid(
                &field_path(path, "type"),
                &format!("Expected a GeoJSON {wanted}."),
            );
            issue.expected = Some(wanted.into());
            issue.received = object.get("type").and_then(echoed);
            return Err(issue);
        }

        if let Some(coordinate_system) = object.get("crs") {
            check_coordinate_system(coordinate_system, &field_path(path, "crs"))?;
        }

        match kind {
            "Polygon" => {
                let coordinates_path = field_path(path, "coordinates");
                self.collect_polygon(object.get("coordinates"), &coordinates_path)
            }
            "MultiPolygon" => {
                let coordinates_path = field_path(path, "coordinates");
                let parts = non_empty_array(
                    object.get("coordinates"),
                    &coordinates_path,
                    "A MultiPolygon needs at least one polygon.",
                )?;
                for (index, part) in parts.iter().enumerate() {
                    self.collect_polygon(Some(part), &format!("{coordinates_path}[{index}]"))?;
                }
                Ok(())
            }
            "Feature" => {
                let geometry_path = field_path(path, "geometry");
                match object.get("geometry") {
                    None | Some(Value::Null) => Err(invalid(
                        &geometry_path,
                        "A Feature needs a Polygon or MultiPolygon geometry.",
                    )),
                    Some(geometry) => {
                        self.collect_object(geometry, &geometry_path, Expected::Geometry)
                    }
                }
            }
            _ => {
                let features_path = field_path(path, "features");
                let features = non_empty_array(
                    object.get("features"),
                    &features_path,
                    "A FeatureCollection needs at least one feature.",
                )?;
                for (index, feature) in features.iter().enumerate() {
                    self.collect_object(
                        feature,
                        &format!("{features_path}[{index}]"),
                        Expected::Feature,
                    )?;
                }
                Ok(())
            }
        }
    }

    fn collect_polygon(&mut self, value: Option<&Value>, path: &str) -> Result<(), Problem> {
        let rings = non_empty_array(value, path, "A polygon needs at least one ring.")?;
        // Not sized from the ring count: the position limit does not bound it.
        let mut raw_rings = Vec::new();
        for (ring_index, ring) in rings.iter().enumerate() {
            let ring_path = format!("{path}[{ring_index}]");
            let Some(positions) = ring.as_array() else {
                return Err(invalid(&ring_path, "A ring must be an array of positions."));
            };
            // Count before reading, so an oversized ring is never parsed.
            self.position_count += positions.len();
            if self.position_count > MAXIMUM_BOUNDARY_POSITIONS {
                return Err(with_hint(
                    invalid(
                        self.root,
                        &format!(
                            "The boundary has more than {MAXIMUM_BOUNDARY_POSITIONS} positions."
                        ),
                    ),
                    SIMPLIFY_HINT,
                ));
            }
            let mut coordinates = Vec::with_capacity(positions.len());
            for (position_index, position) in positions.iter().enumerate() {
                let position_path = format!("{ring_path}[{position_index}]");
                coordinates.push(parse_position(position, &position_path)?);
            }
            raw_rings.push(RawRing {
                path: ring_path,
                positions: coordinates,
            });
        }
        self.polygons.push(RawPolygon {
            path: path.into(),
            rings: raw_rings,
        });
        Ok(())
    }
}

fn check_coordinate_system(value: &Value, path: &str) -> Result<(), Problem> {
    if value.is_null() {
        return Ok(());
    }
    let name = value.pointer("/properties/name");
    if name
        .and_then(Value::as_str)
        .is_some_and(|name| ACCEPTED_COORDINATE_SYSTEMS.contains(&name))
    {
        return Ok(());
    }
    let mut issue = with_hint(
        invalid(path, "The shape is not in WGS84 longitude and latitude."),
        CONVERSION_HINT,
    );
    issue.expected = Some(ACCEPTED_COORDINATE_SYSTEMS.join(", "));
    issue.received = name.and_then(echoed);
    Err(issue)
}

fn non_empty_array<'a>(
    value: Option<&'a Value>,
    path: &str,
    message: &str,
) -> Result<&'a Vec<Value>, Problem> {
    match value.and_then(Value::as_array) {
        Some(items) if !items.is_empty() => Ok(items),
        _ => Err(invalid(path, message)),
    }
}

fn parse_position(value: &Value, path: &str) -> Result<Coord<f64>, Problem> {
    let pair = match value.as_array().map(Vec::as_slice) {
        Some([longitude, latitude, rest @ ..]) if rest.iter().all(Value::is_number) => {
            longitude.as_f64().zip(latitude.as_f64())
        }
        _ => None,
    };
    let Some((longitude, latitude)) = pair else {
        let mut issue = invalid(
            path,
            "A position must be an array of at least two numbers: longitude, then latitude.",
        );
        issue.received = echoed(value);
        return Err(issue);
    };
    let in_range = longitude.is_finite()
        && latitude.is_finite()
        && (-180.0..=180.0).contains(&longitude)
        && (-90.0..=90.0).contains(&latitude);
    if !in_range {
        let mut issue = with_hint(
            invalid(
                path,
                "Longitude must be from -180 to 180 and latitude from -90 to 90.",
            ),
            CONVERSION_HINT,
        );
        issue.received = echoed(value);
        return Err(issue);
    }
    // Altitude and later values are dropped. Adding zero turns negative zero into zero.
    Ok(Coord {
        x: longitude + 0.0,
        y: latitude + 0.0,
    })
}

fn check_ring(ring: &RawRing) -> Result<(), Problem> {
    let positions = &ring.positions;
    if positions.len() < 4 || positions.first() != positions.last() {
        return Err(invalid(
            &ring.path,
            "A ring must have at least four positions and end where it starts.",
        ));
    }
    let (smallest, largest) = positions.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(smallest, largest), coordinate| (smallest.min(coordinate.x), largest.max(coordinate.x)),
    );
    if largest - smallest > 180.0 {
        return Err(with_hint(
            invalid(
                &ring.path,
                "The ring spans more than 180 degrees of longitude.",
            ),
            ANTIMERIDIAN_HINT,
        ));
    }
    Ok(())
}

fn validation_problem(
    polygon_path: &str,
    ring_paths: &[String],
    error: &InvalidPolygon,
) -> Problem {
    let ring_path = |role: &RingRole| match role {
        RingRole::Exterior => &ring_paths[0],
        RingRole::Interior(index) => &ring_paths[index + 1],
    };
    let path = match error {
        InvalidPolygon::TooFewPointsInRing(role)
        | InvalidPolygon::SelfIntersection(role)
        | InvalidPolygon::NonFiniteCoord(role, _)
        | InvalidPolygon::InteriorRingNotContainedInExteriorRing(role) => ring_path(role),
        _ => polygon_path,
    };
    invalid(path, &format!("The polygon is not valid: {error}."))
}
