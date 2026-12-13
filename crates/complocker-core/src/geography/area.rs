use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Boundary, BoundingBox};
use crate::id::Id;

/// A named area to create, or to replace by id at its current revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AreaInput {
    /// The area to replace. Omit to create a new area.
    #[serde(default)]
    pub id: Option<Id>,
    /// The current revision of the area to replace. Required with `id`.
    #[serde(default)]
    pub revision: Option<i32>,
    /// The area's name, unique in the locker ignoring case, spaces and punctuation.
    pub name: String,
    /// An optional label such as school_district or market_area.
    #[serde(default)]
    pub category: Option<String>,
    /// An optional note for people and agents.
    #[serde(default)]
    pub description: Option<String>,
    /// A GeoJSON Polygon, MultiPolygon, Feature or FeatureCollection in WGS84 longitude and latitude.
    pub boundary: Value,
    /// The registered source document the boundary came from.
    #[serde(default)]
    pub source_record_id: Option<Id>,
}

/// An area to delete at its current revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AreaDeletion {
    /// The area to delete.
    pub id: Id,
    /// The area's current revision.
    pub revision: i32,
}

/// The size and extent of an area's boundary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AreaSummary {
    /// The smallest longitude-latitude rectangle holding the boundary.
    pub bounding_box: BoundingBox,
    /// How many polygons the boundary has.
    pub polygon_count: usize,
    /// How many positions the boundary has, over every ring of every polygon.
    pub position_count: usize,
}

impl From<&Boundary> for AreaSummary {
    fn from(boundary: &Boundary) -> Self {
        AreaSummary {
            bounding_box: boundary.bounding_box(),
            polygon_count: boundary.polygon_count(),
            position_count: boundary.position_count(),
        }
    }
}

/// A saved area without its boundary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AreaListing {
    /// The area's id.
    pub id: Id,
    /// The area's current revision.
    pub revision: i32,
    /// The area's name as given.
    pub name: String,
    /// The area's label, if any.
    pub category: Option<String>,
    /// The area's note, if any.
    pub description: Option<String>,
    /// The source document the boundary came from, if any.
    pub source_record_id: Option<Id>,
}

/// A saved area with its boundary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AreaView {
    #[serde(flatten)]
    pub listing: AreaListing,
    /// The size and extent of the boundary.
    pub summary: AreaSummary,
    /// The stored boundary as a GeoJSON MultiPolygon.
    pub boundary: Value,
}
