use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Boundary, BoundingBox};
use crate::id::Id;
use crate::input::{field_path, problem};
use crate::matching::{EARTH_RADIUS_METERS, haversine_meters};
use crate::problem::{Problem, ProblemCode};

// No doc comment: it would add a description to the published schema.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Near {
    #[schemars(range(min=-90,max=90))]
    pub latitude: f64,
    #[schemars(range(min=-180,max=180))]
    pub longitude: f64,
    #[schemars(range(min = 0))]
    pub radius_meters: f64,
}

/// A saved area, named by its id or by its name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AreaReference {
    /// The area's id. Give this or `name`, not both.
    pub id: Option<Id>,
    /// The area's name, ignoring case, spaces and punctuation.
    pub name: Option<String>,
}

/// A map's bounds in degrees, possibly unwrapped across the antimeridian.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Viewport {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}

/// The longitudes a normalized viewport matches, bounds included.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LongitudeSpan {
    All,
    Between {
        west: f64,
        east: f64,
    },
    /// Across the antimeridian: `west` or more, or `east` or less.
    Crossing {
        west: f64,
        east: f64,
    },
}

/// A normalized viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportRegion {
    pub south: f64,
    pub north: f64,
    pub longitudes: LongitudeSpan,
}

/// The geographic part of a search. A point must satisfy every part present.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GeographicFilter {
    pub near: Option<Near>,
    pub area: Option<Boundary>,
    pub viewport: Option<ViewportRegion>,
    pub shape: Option<Boundary>,
}

/// One box, or two when `west` is greater than `east` across the antimeridian.
fn boxes_between(south: f64, north: f64, west: f64, east: f64) -> Vec<BoundingBox> {
    let span = |west, east| BoundingBox {
        west,
        south,
        east,
        north,
    };
    if west <= east {
        vec![span(west, east)]
    } else {
        vec![span(west, 180.0), span(-180.0, east)]
    }
}

impl Near {
    /// One problem for each invalid field. `path` names the input field.
    pub fn validate(&self, path: &str) -> Vec<Problem> {
        [
            (
                "latitude",
                self.latitude,
                (-90.0..=90.0).contains(&self.latitude),
            ),
            (
                "longitude",
                self.longitude,
                (-180.0..=180.0).contains(&self.longitude),
            ),
            (
                "radius_meters",
                self.radius_meters,
                self.radius_meters >= 0.0 && self.radius_meters.is_finite(),
            ),
        ]
        .into_iter()
        .filter(|(_, _, valid)| !valid)
        .map(|(name, value, _)| {
            let mut issue = problem(
                ProblemCode::InvalidValue,
                &field_path(path, name),
                "Invalid search coordinate or radius.",
            );
            issue.received = Some(json!(value));
            issue
        })
        .collect()
    }

    /// Rectangles that together contain every point within the radius.
    pub fn boxes(&self) -> Vec<BoundingBox> {
        let angle = self.radius_meters / EARTH_RADIUS_METERS;
        let margin = angle.to_degrees() + 1e-10;
        let (south, north) = (self.latitude - margin, self.latitude + margin);
        // A cap containing either pole spans every longitude.
        if self.latitude.abs() + margin >= 90.0 {
            return boxes_between(south, north, -180.0, 180.0);
        }
        let width = (angle.sin() / self.latitude.to_radians().cos())
            .clamp(0.0, 1.0)
            .asin()
            .to_degrees()
            + 1e-10;
        let mut west = self.longitude - width;
        let mut east = self.longitude + width;
        if west < -180.0 {
            west += 360.0;
        }
        if east > 180.0 {
            east -= 360.0;
        }
        boxes_between(south, north, west, east)
    }

    pub fn distance_meters(&self, latitude: f64, longitude: f64) -> f64 {
        haversine_meters(self.latitude, self.longitude, latitude, longitude)
    }

    pub fn contains(&self, latitude: f64, longitude: f64) -> bool {
        self.reaches(self.distance_meters(latitude, longitude))
    }

    fn reaches(&self, distance_meters: f64) -> bool {
        distance_meters <= self.radius_meters
    }
}

impl AreaReference {
    /// Exactly one of `id` and `name` must be set. The paths differ between callers.
    pub fn validate(&self, both_path: &str, neither_path: &str) -> Result<(), Problem> {
        match (&self.id, &self.name) {
            (Some(_), Some(_)) => Err(problem(
                ProblemCode::InvalidValue,
                both_path,
                "Give an area id or a name, not both.",
            )),
            (None, None) => Err(problem(
                ProblemCode::MissingRequired,
                neither_path,
                "An area needs an id or a name.",
            )),
            _ => Ok(()),
        }
    }
}

impl Viewport {
    /// Clamps latitudes and wraps longitudes. `path` names the input field.
    pub fn normalize(&self, path: &str) -> Result<ViewportRegion, Problem> {
        let invalid = |field: &str, message: &str| {
            problem(ProblemCode::InvalidValue, &field_path(path, field), message)
        };
        for (field, value) in [
            ("west", self.west),
            ("south", self.south),
            ("east", self.east),
            ("north", self.north),
        ] {
            if !value.is_finite() {
                return Err(invalid(field, "Expected a finite number of degrees."));
            }
        }
        if self.south > self.north {
            return Err(invalid("south", "South must not be greater than north."));
        }
        // A value already in range is left alone, so it keeps its exact value.
        let wrap = |longitude: f64| {
            if (-180.0..=180.0).contains(&longitude) {
                longitude
            } else {
                longitude - 360.0 * ((longitude + 180.0) / 360.0).floor()
            }
        };
        let longitudes = if self.east - self.west >= 360.0 {
            LongitudeSpan::All
        } else {
            let (west, east) = (wrap(self.west), wrap(self.east));
            if west <= east {
                LongitudeSpan::Between { west, east }
            } else {
                LongitudeSpan::Crossing { west, east }
            }
        };
        Ok(ViewportRegion {
            south: self.south.clamp(-90.0, 90.0),
            north: self.north.clamp(-90.0, 90.0),
            longitudes,
        })
    }
}

impl ViewportRegion {
    pub fn contains(&self, latitude: f64, longitude: f64) -> bool {
        (self.south..=self.north).contains(&latitude)
            && match self.longitudes {
                LongitudeSpan::All => true,
                LongitudeSpan::Between { west, east } => (west..=east).contains(&longitude),
                LongitudeSpan::Crossing { west, east } => longitude >= west || longitude <= east,
            }
    }

    pub fn boxes(&self) -> Vec<BoundingBox> {
        let (west, east) = match self.longitudes {
            LongitudeSpan::All => (-180.0, 180.0),
            LongitudeSpan::Between { west, east } | LongitudeSpan::Crossing { west, east } => {
                (west, east)
            }
        };
        boxes_between(self.south, self.north, west, east)
    }
}

impl GeographicFilter {
    pub fn is_empty(&self) -> bool {
        self.near.is_none()
            && self.area.is_none()
            && self.viewport.is_none()
            && self.shape.is_none()
    }

    pub fn matches(&self, latitude: f64, longitude: f64) -> bool {
        self.matching_distance(latitude, longitude).is_some()
    }

    /// `None` when the point fails a part. Otherwise its distance from `near` in
    /// meters when `near` is given, computed once for both the check and the reply.
    pub fn matching_distance(&self, latitude: f64, longitude: f64) -> Option<Option<f64>> {
        let distance = self
            .near
            .map(|near| (near, near.distance_meters(latitude, longitude)));
        let inside = distance.is_none_or(|(near, meters)| near.reaches(meters))
            && self
                .viewport
                .is_none_or(|viewport| viewport.contains(latitude, longitude))
            && [&self.area, &self.shape]
                .into_iter()
                .flatten()
                .all(|boundary| boundary.covers(latitude, longitude));
        inside.then_some(distance.map(|(_, meters)| meters))
    }

    /// One set of rectangles for each part present. A matching point falls in
    /// some rectangle of every set.
    pub fn box_sets(&self) -> Vec<Vec<BoundingBox>> {
        let boundaries = [&self.area, &self.shape]
            .into_iter()
            .flatten()
            .map(|boundary| vec![boundary.bounding_box()]);
        self.near
            .map(|near| near.boxes())
            .into_iter()
            .chain(self.viewport.map(|viewport| viewport.boxes()))
            .chain(boundaries)
            .collect()
    }
}
