//! Geographic search: GeoJSON boundaries, and the radius, viewport and shape
//! filters that say which points match.

mod area;
mod boundary;
mod filter;

pub use area::{AreaDeletion, AreaInput, AreaListing, AreaSummary, AreaView};
pub use boundary::{Boundary, BoundingBox};
pub use filter::{AreaReference, GeographicFilter, LongitudeSpan, Near, Viewport, ViewportRegion};

/// The most positions a boundary may hold, counted over every ring of every polygon.
pub const MAXIMUM_BOUNDARY_POSITIONS: usize = 50_000;
