# Geographic Search Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Track each step with a checkbox.

**Goal:** Search records and properties by saved area, radius, map viewport or drawn shape, on native and browser SQLite, with language-neutral fixtures that a separate Postgres implementation can also run.

**Architecture:** A pure `geography` module in `complocker-core` parses, validates and tests GeoJSON shapes with `geo`. `complocker-store` adds a synced `area` table, a local R\*Tree over property points maintained beside `comparable_index`, and geographic filtering in `search_records` and a new `search_properties`. `complocker` exposes five new tools through the existing contract, and `fixtures/geography/` holds tool-call scenarios run by a Rust test.

**Tech Stack:** Rust 1.97 (edition 2024), Diesel 2.4.1 on SQLite (bundled `libsqlite3-sys` 0.38.2 natively, `sqlite-wasm-rs` 0.5.5 in the browser), `geo` 0.34, `geo-types` 0.7, `schemars` 1.2, `serde_json` with `float_roundtrip`.

**Spec:** [`docs/superpowers/specs/2026-12-13-geographic-search-design.md`](../specs/2026-12-13-geographic-search-design.md). Section numbers below (§5.2 and so on) refer to it.

**Verification (2026-12-13).** 54 of 55 steps verified. The workspace suite passed with 388 tests and 4 ignored. Strict Clippy and the WebAssembly build passed. Only Task 7, Step 5 remains open for a browser run.

## Global Constraints

- No version bump: the crates stay `0.1.0` and `CONTRACT_VERSION` stays 1.0. The changelog's `0.1.0` entry is edited in place.
- Spelled-out names everywhere: no abbreviations in tables, columns, fields, tools, parameters or Rust identifiers. `complocker_core::naming::banned_words` must stay empty for migrations, `schema.rs` and every contract property name. New modules are named `geography`, never `geo`; the R\*Tree is `property_location_tree`.
- No new C dependencies. `geo` is used with `default-features = false`; `proj` stays off. Everything in `complocker-core` must build for `wasm32-unknown-unknown`.
- Use what exists. Before writing a helper, look for one. This plan names the ones to reuse: `uppercase_alphanumeric`, `require_in_locker`, `check_update`, `log_delete`, the `row!`, `live!`, `new_row!`, `insert!` and `update!` macros, `written`, `haversine_meters`, `find::primary_address`, `write_or_validate`, `serde_json::Value::pointer`. If one of them can't do the job without new logic, stop and report the smallest extension point instead of writing a parallel version.
- The single `2026-12-12-000000_initial` migration creates both `area` and the local location index (§9). Its `down.sql` drops the local tables first.
- Coordinates are WGS84 degrees, GeoJSON order `[longitude, latitude]`; edges are straight in longitude-latitude space.
- `MAXIMUM_BOUNDARY_POSITIONS = 50_000` (§5.1).
- Distance stays `complocker_core::matching::haversine_meters` with `EARTH_RADIUS_METERS = 6_371_008.8`. `distance_meters` is a whole number (`u64`), rounded with `f64::round`.
- `search_records` limit stays 1 to 100, default 25. `search_properties` limit is 1 to 500, default 100.
- A searchable property has `deleted_at IS NULL AND merged_into_id IS NULL` and both coordinates. Merged properties are in neither local index.
- Problem codes and paths are the table in §5.5. Paths use the existing dotted form with indexes, for example `boundary.coordinates[0][3]` or `boundary.features[2].geometry.coordinates[1]`.
- Committed text in this repository describes a future Postgres deployment only in generic terms.
- Each checkpoint records the reviewed changes and a suggested message. Leave staging and the single final commit to the owner.
- Never install a browser or a browser driver. Task 7's browser check uses what is already installed, or is recorded as not run.

## Review Focus

1. **A boundary straight from a county portal in State Plane feet** (coordinates like `2230000, 1370000`): rejected at the first offending position with a hint naming WGS84 and EPSG:4326, never accepted as a tiny shape near the null island. Test: Task 1, `projected_coordinates_are_rejected_with_a_conversion_hint`.
2. **A map app panned across the antimeridian or zoomed out past the world** (`west: 170, east: 190`; `west: -540, east: 540`): returns the properties a person sees, never an error, an empty list or the whole world for a sliver. Test: Task 2, `unwrapped_viewports_are_normalized`; fixture `viewport-antimeridian.json`.
3. **A property whose coordinates are edited, cleared or merged away**: it moves in, out of or disappears from geographic results in the same transaction, with no stale tree entry. Test: Task 5, `moving_or_clearing_a_point_updates_the_index`.
4. **Re-saving "Decatur City Schools" after a fresh download without passing its id**: a `possible_duplicate` problem whose hint carries the existing id and revision, never a silent overwrite or a second area. Test: Task 4, `saving_a_taken_name_reports_the_existing_area`.
5. **A geographic search where most records have no coordinates**: the reply counts them in `excluded_without_location` over all matches, not just the returned page, so an agent can tell the user. Test: Task 6, `excluded_count_ignores_the_limit`.

---

## File Structure

| Path | Responsibility |
|---|---|
| `crates/complocker-core/src/geography/mod.rs` (create) | Public re-exports; `MAXIMUM_BOUNDARY_POSITIONS`. |
| `crates/complocker-core/src/geography/boundary.rs` (create) | `Boundary` and `BoundingBox`: GeoJSON parsing, reduction, validation, canonical text, bounding box, covers. |
| `crates/complocker-core/src/geography/filter.rs` (create) | `Near` (moved), `AreaReference`, `Viewport`, `ViewportRegion`, `LongitudeSpan`, `GeographicFilter`. |
| `crates/complocker-core/src/geography/area.rs` (create) | `AreaInput`, `AreaDeletion`, `AreaSummary`, `AreaListing`, `AreaView`. |
| `crates/complocker-core/tests/geography.rs` (create) | Core geometry and filter tests. |
| `migrations/sqlite/2026-12-12-000000_initial/{up,down}.sql` (modify) | `area`, `property_location_key`, `property_location_tree`. |
| `diesel.toml`, `crates/complocker-store/src/schema.rs`, `rows.rs` (modify) | Schema for `area` and `property_location_key`; tree excluded from print-schema. |
| `crates/complocker-store/src/area.rs` (create) | Area writes and reads. |
| `crates/complocker-store/src/location.rs` (create) | Location index maintenance and the tree prefilter. |
| `crates/complocker-store/src/search.rs`, `projection.rs`, `identity.rs`, `test_support.rs` (modify) | Geographic filter in `search_records`; `search_properties`; merged properties skipped; `area` added to `require_in_locker`; test helpers. |
| `crates/complocker-store/tests/{area,location,geographic_search,browser}.rs` (create) | Store tests. |
| `crates/complocker/src/tools/area.rs` (create) | `Locker` area and property-search methods. |
| `crates/complocker/src/{contract,dispatcher,locker,lib}.rs`, `tools/property.rs` (modify) | Five tools, reply types, re-exports, the `tools` module list in `lib.rs`. |
| `crates/complocker/contract/v1.json` (regenerate) | Contract snapshot. |
| `crates/complocker/tests/geography_fixtures.rs` (create) | Runs `fixtures/geography/*.json`. |
| `fixtures/geography/*.json` (create) | Shared scenarios (§7). |
| `docs/superpowers/specs/2026-12-12-complocker-v1-schema.sql`, `CHANGELOG.md`, `skills/complocker/SKILL.md`, `skills/complocker/references/connections.md` (modify) | Docs. |

---

### Task 1: Boundary parsing and validation

**Files:**
- Modify: `crates/complocker-core/Cargo.toml`, `crates/complocker-core/src/lib.rs`
- Create: `crates/complocker-core/src/geography/mod.rs`, `crates/complocker-core/src/geography/boundary.rs`
- Test: `crates/complocker-core/tests/geography.rs`

**Interfaces:**
- Produces:
  - `pub const MAXIMUM_BOUNDARY_POSITIONS: usize = 50_000;`
  - `pub struct Boundary` (wraps `geo_types::MultiPolygon<f64>`; `Clone, Debug, PartialEq`)
  - `impl Boundary { pub fn parse(value: &serde_json::Value, path: &str) -> Result<Boundary, Vec<Problem>>; pub fn canonical_json(&self) -> String; pub fn to_value(&self) -> serde_json::Value; pub fn bounding_box(&self) -> BoundingBox; pub fn polygon_count(&self) -> usize; pub fn position_count(&self) -> usize; pub fn covers(&self, latitude: f64, longitude: f64) -> bool }`
  - `pub struct BoundingBox { pub west: f64, pub south: f64, pub east: f64, pub north: f64 }` (`Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema`), in `boundary.rs`.

- [x] **Step 1: Add dependencies.** In `crates/complocker-core/Cargo.toml`: `geo = { version = "0.34", default-features = false }`, `geo-types = "0.7"`, and change `serde_json` to `{ version = "1.0", features = ["float_roundtrip"] }`. Cargo unifies features, so every crate in the workspace then parses numbers exactly. No GeoJSON parsing crate (§9).

- [x] **Step 2: Prove the browser build.** Run `cargo build -p complocker-core --target wasm32-unknown-unknown`. Expected: success. If either crate cannot build for the browser, stop and report the smallest workaround (spec §10); do not hand-write geometry code.

- [x] **Step 3: Write the failing tests** in `crates/complocker-core/tests/geography.rs`:

```rust
use complocker_core::geography::{Boundary, MAXIMUM_BOUNDARY_POSITIONS};
use complocker_core::problem::ProblemCode;
use serde_json::json;

fn square(west: f64, south: f64, east: f64, north: f64) -> serde_json::Value {
    json!([[[west, south], [east, south], [east, north], [west, north], [west, south]]])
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
    let second = Boundary::parse(&serde_json::from_str(&first.canonical_json()).unwrap(), "boundary").unwrap();
    assert_eq!(first, second);
}

#[test]
fn altitude_is_dropped_and_integers_and_negative_zero_are_normalized() {
    let value = json!({"type":"Polygon","coordinates":[[[-0.0,0,12.5],[1,0,12.5],[1,1,12.5],[-0.0,0,12.5]]]});
    let boundary = Boundary::parse(&value, "boundary").unwrap();
    assert_eq!(boundary.position_count(), 4);
    assert_eq!(boundary.to_value()["coordinates"][0][0][1], json!([1.0, 0.0]));
    assert!(!boundary.canonical_json().contains("-0.0"));
}

#[test]
fn covers_includes_edges_vertices_and_hole_edges_but_not_hole_interiors() {
    let value = json!({"type":"Polygon","coordinates":[
        [[0.0,0.0],[4.0,0.0],[4.0,4.0],[0.0,4.0],[0.0,0.0]],
        [[1.0,1.0],[1.0,3.0],[3.0,3.0],[3.0,1.0],[1.0,1.0]]]});
    let boundary = Boundary::parse(&value, "boundary").unwrap();
    assert!(boundary.covers(0.5, 0.5));     // interior; arguments are (latitude, longitude)
    assert!(boundary.covers(0.0, 2.0));     // outer edge
    assert!(boundary.covers(4.0, 4.0));     // vertex
    assert!(boundary.covers(1.0, 2.0));     // hole edge
    assert!(!boundary.covers(2.0, 2.0));    // hole interior
    assert!(!boundary.covers(5.0, 5.0));
}

#[test]
fn touching_and_overlapping_parts_are_accepted() {
    // Together the two squares span longitude 0 to 2 and latitude 0 to 1.
    let touching = json!({"type":"MultiPolygon","coordinates":[square(0.0,0.0,1.0,1.0), square(1.0,0.0,2.0,1.0)]});
    let overlapping = json!({"type":"MultiPolygon","coordinates":[square(0.0,0.0,2.0,2.0), square(1.0,1.0,3.0,3.0)]});
    let touching = Boundary::parse(&touching, "boundary").unwrap();
    assert!(touching.covers(0.5, 1.0));     // on the shared edge
    assert!(touching.covers(0.5, 1.5));     // latitude 0.5, longitude 1.5
    assert!(!touching.covers(1.5, 0.5));    // swapped arguments must fail
    assert!(Boundary::parse(&overlapping, "boundary").is_ok());
}

#[test]
fn rejections_name_the_problem_and_path() {
    let cases = [
        (json!({"type":"Polygon","coordinates":[[[0.0,0.0],[1.0,0.0],[1.0,1.0],[0.0,1.0]]]}), "boundary.coordinates[0]"),          // unclosed
        (json!({"type":"Polygon","coordinates":[[[0.0,0.0],[2.0,2.0],[2.0,0.0],[0.0,2.0],[0.0,0.0]]]}), "boundary.coordinates[0]"), // bow tie
        (json!({"type":"Polygon","coordinates":[square(0.0,0.0,1.0,1.0)[0].clone(), square(5.0,5.0,6.0,6.0)[0].clone()]}), "boundary.coordinates[1]"), // hole outside shell
        (json!({"type":"Polygon","coordinates":[[[170.0,0.0],[-170.0,0.0],[-170.0,1.0],[170.0,1.0],[170.0,0.0]]]}), "boundary.coordinates[0]"), // wider than 180 degrees
        (json!({"type":"Point","coordinates":[0.0,0.0]}), "boundary.type"),
        (json!({"type":"Polygon","coordinates":[]}), "boundary.coordinates"),
        (json!({"type":"MultiPolygon","coordinates":[]}), "boundary.coordinates"),
        (json!({"type":"FeatureCollection","features":[]}), "boundary.features"),
        (json!({"type":"Feature","properties":{},"geometry":null}), "boundary.geometry"),
        (json!({"type":"Polygon","coordinates":[[[0.0,0.0],[1.0],[1.0,1.0],[0.0,0.0]]]}), "boundary.coordinates[0][1]"), // one-number position
    ];
    for (value, path) in cases {
        let problems = Boundary::parse(&value, "boundary").unwrap_err();
        assert_eq!(problems[0].code, ProblemCode::InvalidValue, "{value}");
        assert_eq!(problems[0].path, path, "{value}");
    }
}

#[test]
fn projected_coordinates_are_rejected_with_a_conversion_hint() {
    let value = json!({"type":"Polygon","coordinates":square(2230000.0,1370000.0,2231000.0,1371000.0)});
    let problems = Boundary::parse(&value, "boundary").unwrap_err();
    assert_eq!(problems[0].path, "boundary.coordinates[0][0]");
    assert!(problems[0].hint.as_deref().unwrap().contains("EPSG:4326"));
    let projected = json!({"type":"name","properties":{"name":"EPSG:2240"}});
    let named = json!({"type":"Polygon","crs":projected,"coordinates":square(0.0,0.0,1.0,1.0)});
    assert_eq!(Boundary::parse(&named, "boundary").unwrap_err()[0].path, "boundary.crs");
    let nested = json!({"type":"Feature","properties":{},"geometry":{"type":"Polygon","crs":projected,"coordinates":square(0.0,0.0,1.0,1.0)}});
    assert_eq!(Boundary::parse(&nested, "boundary").unwrap_err()[0].path, "boundary.geometry.crs");
    for accepted in [json!(null), json!({"type":"name","properties":{"name":"urn:ogc:def:crs:OGC:1.3:CRS84"}})] {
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
    let problems = Boundary::parse(&json!({"type":"Polygon","coordinates":[ring]}), "boundary").unwrap_err();
    assert_eq!(problems[0].path, "boundary");
    assert!(problems[0].hint.as_deref().unwrap().contains("simplify"));
}
```

- [x] **Step 4: Run them to see them fail.** Run `cargo test -p complocker-core --test geography`. Expected: compile error, `geography` not found.

- [x] **Step 5: Implement `Boundary` in `geography/boundary.rs`.** One walk over the `serde_json::Value` checks the input and builds the `geo_types` polygons; each polygon keeps the path it came from so later problems can name it. Order of checks:
  1. The GeoJSON `type` and shape: `Polygon`, `MultiPolygon`, a `Feature` with one of those, or a `FeatureCollection` whose features all are. Empty shapes and `null` geometries are rejected (§5.1, paths in §5.5).
  2. A `crs` member on the top-level object, a feature or a geometry: accepted when `null` or naming `urn:ogc:def:crs:OGC:1.3:CRS84`, `EPSG:4326` or `urn:ogc:def:crs:EPSG::4326`.
  3. Positions, in document order: at least two numbers, the first two finite and in range (the first bad position; the range hint names WGS84 and EPSG:4326). Keep the first two numbers only.
  4. The total position count (at `<path>`, hint saying to simplify, for example with `mapshaper -simplify`).
  5. Per ring, on the raw arrays before any conversion: closed and at least four positions; largest longitude minus smallest at most 180 (hint: split at the antimeridian into a `MultiPolygon`, RFC 7946 §3.1.9).
  6. `geo::Validation` on each polygon separately, never on the whole `MultiPolygon`. Map a ring-level error to that ring's path; anything else to the polygon's `coordinates`.

  `covers` is true when any polygon covers the point `(longitude, latitude)`, interior or boundary: `geo::Covers` if the pinned release has it, otherwise `geo::Intersects` with the point, which is the same predicate for a point and a polygon. `canonical_json` serializes a private struct with the fields `type` then `coordinates` (not a `json!` map, whose keys sort), adds `0.0` to each coordinate so negative zero becomes zero, and rounds nothing. Export the module from `lib.rs`.

- [x] **Step 6: Run the tests to see them pass.** Run `cargo test -p complocker-core --test geography`, `cargo test --workspace` (the `float_roundtrip` change touches every crate) and `cargo build -p complocker-core --target wasm32-unknown-unknown`. Expected: all pass; build succeeds.

- [x] **Step 7: Checkpoint.** Reviewed `crates/complocker-core/` and `Cargo.lock`. Suggested message: `feat: Parse and validate GeoJSON boundaries`.

---

### Task 2: Filters and viewports

**Files:**
- Create: `crates/complocker-core/src/geography/filter.rs`
- Modify: `crates/complocker-core/src/geography/mod.rs`, `crates/complocker-store/src/search.rs` and `lib.rs` (use the moved `Near`)
- Test: `crates/complocker-core/tests/geography.rs`

**Interfaces:**
- Consumes: `Boundary`, `BoundingBox` (Task 1).
- Produces:
  - `pub struct Near { pub latitude: f64, pub longitude: f64, pub radius_meters: f64 }`, moved unchanged from `complocker-store/src/search.rs`. `complocker_store::Near` and `complocker::Near` keep working through re-exports.
  - `pub struct AreaReference { pub id: Option<Id>, pub name: Option<String> }` (`#[serde(default, deny_unknown_fields)]`) with `pub fn validate(&self, both_path: &str, neither_path: &str) -> Result<(), Problem>`: exactly one must be set (§5.5).
  - `pub struct Viewport { pub west: f64, pub south: f64, pub east: f64, pub north: f64 }` (`deny_unknown_fields`)
  - `pub enum LongitudeSpan { All, Between { west: f64, east: f64 }, Crossing { west: f64, east: f64 } }`
  - `pub struct ViewportRegion { pub south: f64, pub north: f64, pub longitudes: LongitudeSpan }` with `pub fn contains(&self, latitude: f64, longitude: f64) -> bool` and `pub fn boxes(&self) -> Vec<BoundingBox>` (one box, or two when crossing)
  - `impl Viewport { pub fn normalize(&self, path: &str) -> Result<ViewportRegion, Problem> }`
  - `impl Near { pub fn validate(&self, path: &str) -> Vec<Problem>; pub fn boxes(&self) -> Vec<BoundingBox>; pub fn distance_meters(&self, latitude: f64, longitude: f64) -> f64; pub fn contains(&self, latitude: f64, longitude: f64) -> bool }`
  - `pub struct GeographicFilter { pub near: Option<Near>, pub area: Option<Boundary>, pub viewport: Option<ViewportRegion>, pub shape: Option<Boundary> }` with `pub fn is_empty(&self) -> bool`, `pub fn matches(&self, latitude: f64, longitude: f64) -> bool` (every present part matches) and `pub fn box_sets(&self) -> Vec<Vec<BoundingBox>>` (one set per present part, each of one or two boxes; a record must fall in some box of every set)

- [x] **Step 1: Write the failing tests:**

```rust
use complocker_core::geography::{LongitudeSpan, Near, Viewport};

#[test]
fn unwrapped_viewports_are_normalized() {
    let region = |west, east| Viewport { west, south: -10.0, east, north: 10.0 }.normalize("viewport").unwrap();
    assert_eq!(region(170.0, 190.0).longitudes, LongitudeSpan::Crossing { west: 170.0, east: -170.0 });
    assert_eq!(region(170.0, -170.0).longitudes, LongitudeSpan::Crossing { west: 170.0, east: -170.0 });
    assert_eq!(region(-540.0, 540.0).longitudes, LongitudeSpan::All);
    assert_eq!(region(-200.0, -160.0).longitudes, LongitudeSpan::Crossing { west: 160.0, east: -160.0 });
    assert_eq!(region(-10.0, 180.0).longitudes, LongitudeSpan::Between { west: -10.0, east: 180.0 });
    assert_eq!(region(360.0, 540.0).longitudes, LongitudeSpan::Crossing { west: 0.0, east: -180.0 });
    let crossing = region(170.0, 190.0);
    assert!(crossing.contains(0.0, 179.5) && crossing.contains(0.0, -179.5) && !crossing.contains(0.0, 0.0));
    assert_eq!(crossing.boxes().len(), 2);
    assert_eq!(region(-540.0, 540.0).boxes().len(), 1);
}

#[test]
fn narrow_and_decimal_viewports_keep_their_exact_bounds() {
    let region = |west, east| Viewport { west, south: -10.0, east, north: 10.0 }.normalize("viewport").unwrap();
    // Zero width is one meridian, not the whole world.
    let meridian = region(180.0, 180.0);
    assert_eq!(meridian.longitudes, LongitudeSpan::Between { west: 180.0, east: 180.0 });
    assert!(meridian.contains(0.0, 180.0) && !meridian.contains(0.0, 179.0) && !meridian.contains(0.0, -180.0));
    // In-range values are not passed through the wrap, so 0.1 stays 0.1.
    let decimal = region(0.1, 0.3);
    assert_eq!(decimal.longitudes, LongitudeSpan::Between { west: 0.1, east: 0.3 });
    assert!(decimal.contains(0.0, 0.1) && decimal.contains(0.0, 0.3));
}

#[test]
fn viewport_latitudes_clamp_and_inverted_viewports_fail() {
    let region = Viewport { west: 0.0, south: -95.0, east: 1.0, north: 95.0 }.normalize("viewport").unwrap();
    assert_eq!((region.south, region.north), (-90.0, 90.0));
    let problem = Viewport { west: 0.0, south: 2.0, east: 1.0, north: 1.0 }.normalize("viewport").unwrap_err();
    assert_eq!(problem.path, "viewport.south");
    let problem = Viewport { west: f64::NAN, south: 0.0, east: 1.0, north: 1.0 }.normalize("viewport").unwrap_err();
    assert_eq!(problem.path, "viewport.west");
}

#[test]
fn near_matches_the_existing_haversine_rule() {
    let near = Near { latitude: 33.7866, longitude: -84.3832, radius_meters: 100.0 };
    assert!(near.contains(33.7866, -84.3832));
    assert!(!near.contains(33.7880, -84.3832));
    assert!((near.distance_meters(33.7870, -84.3832) - 44.5).abs() < 1.0);
}
```

- [x] **Step 2: Run them to see them fail.** Run `cargo test -p complocker-core --test geography`. Expected: compile errors for the new names.

- [x] **Step 3: Implement `filter.rs` and move `Near`.** Viewport normalization follows §5.2 steps 1 to 4 exactly: decide `east - west >= 360` first on the values as given; leave a value already in `-180.0..=180.0` untouched; wrap any other value once with `x - 360.0 * ((x + 180.0) / 360.0).floor()`. Longitudes are compared as numbers; there is no special case for ±180. `Near::boxes` reuses today's latitude margin and longitude width formulas from `search.rs` (the pole case returns one full-longitude box, a cap that wraps past ±180 returns two). `Near::validate` carries over today's checks from `SearchQuery::validate`, which then calls it. Moving `Near` keeps its JSON Schema identical; `crates/complocker/tests/contract.rs` must still pass unchanged.

- [x] **Step 4: Run the tests to see them pass.** Run `cargo test -p complocker-core` and `cargo test -p complocker-store`. Expected: pass, including every existing `near` test.

- [x] **Step 5: Checkpoint.** Reviewed `crates/complocker-core/`, `crates/complocker-store/src/`. Suggested message: `feat: Add geographic filters and viewport normalization`.

---

### Task 3: Schema for areas and the location index

**Files:**
- Modify: `migrations/sqlite/2026-12-12-000000_initial/up.sql`, `down.sql`; `diesel.toml`; `crates/complocker-store/src/schema.rs`; `crates/complocker-store/src/rows.rs`; `docs/superpowers/specs/2026-12-12-complocker-v1-schema.sql`
- Test: `crates/complocker-store/tests/migration.rs`

**Interfaces:**
- Produces: Diesel tables `area` and `property_location_key`; `AreaRow`, declared with the existing `row!` macro in `rows.rs` like every other synced row (the macro already sets `treat_none_as_null`, so clearing an optional column on update works). No row struct is needed for `property_location_key`. `property_location_tree` is not in `schema.rs` and is reached through `diesel::sql_query` / `diesel::dsl::sql`, as `search_full_text` is.

- [x] **Step 1: Write the failing test changes.** In `migrations_create_expected_tables`, add `"area"`, `"property_location_key"`, `"property_location_tree"`, `"property_location_tree_node"`, `"property_location_tree_parent"`, `"property_location_tree_rowid"` in sorted position. In `schema_rejects_known_bad_rows`, add cases: an `area` with `boundary_geojson = '[]'` fails `CHECK`; a second live area with the same `(locker_id, name_normalized)` fails `UNIQUE`; the same pair succeeds when the first has `deleted_at` set.

- [x] **Step 2: Run them to see them fail.** Run `cargo test -p complocker-store --test migration`. Expected: FAIL on the table list.

- [x] **Step 3: Write the SQL.** `area` follows §6.1 exactly (eight standard columns first, `source_record_id TEXT REFERENCES source_record(id)`, the `CHECK` copied from `parcel.boundary_geojson` but `NOT NULL`), placed after `property_parcel`, with `CREATE UNIQUE INDEX area_name_live_unique ON area (locker_id, name_normalized) WHERE deleted_at IS NULL;`. The local tables follow §6.2 exactly, after `comparable_index`, including `key INTEGER PRIMARY KEY NOT NULL`: without `NOT NULL` the generated column is nullable, as `change_log.sequence` is. Update the initial `down.sql` and verify that a single migration applies and reverts. Mirror the `area` DDL into the spec's companion `.sql` file, which lists synced tables only.

- [x] **Step 4: Regenerate the schema.** Change `diesel.toml`'s filter to `except_tables = ["^search_full_text($|_)", "^property_location_tree($|_)"]`, run `diesel print-schema` (or edit `schema.rs` by hand to match its existing style if the CLI isn't installed), and add `AreaRow` to `rows.rs`. `diesel.toml` already maps an integer primary key to `BigInt`, so `key` is `BigInt` (`i64`).

- [x] **Step 5: Run the tests to see them pass.** Run `cargo test -p complocker-store --test migration`. Expected: PASS, including `down_migrations_leave_no_tables` and `no_banned_abbreviations_in_migrations_or_schema`.

- [x] **Step 6: Checkpoint.** Reviewed the files above. Suggested message: `feat: Add area table and property location index`.

---

### Task 4: Saving, listing, reading and deleting areas

**Files:**
- Create: `crates/complocker-core/src/geography/area.rs`, `crates/complocker-store/src/area.rs`
- Modify: `crates/complocker-store/src/lib.rs`, `crates/complocker-store/src/identity.rs` (add `area` to the table list in `require_in_locker`)
- Test: `crates/complocker-store/tests/area.rs`

**Interfaces:**
- Consumes: `Boundary`, `AreaReference` (Tasks 1 and 2); `AreaRow` (Task 3); in the store, `uppercase_alphanumeric`, `require_in_locker`, `written`, `log_delete`, and the `new_row!`, `insert!`, `update!` and `live!` macros.
- Produces (types in `complocker_core::geography`, all `Serialize, Deserialize, JsonSchema` with doc comments, since they become tool schemas):
  - `pub struct AreaInput { pub id: Option<Id>, pub revision: Option<i32>, pub name: String, pub category: Option<String>, pub description: Option<String>, pub boundary: serde_json::Value, pub source_record_id: Option<Id> }` (`deny_unknown_fields`, like `NewDocument`)
  - `pub struct AreaDeletion { pub id: Id, pub revision: i32 }` (`deny_unknown_fields`)
  - `pub struct AreaSummary { pub bounding_box: BoundingBox, pub polygon_count: usize, pub position_count: usize }`
  - `pub struct AreaListing { pub id: Id, pub revision: i32, pub name: String, pub category: Option<String>, pub description: Option<String>, pub source_record_id: Option<Id> }`
  - `pub struct AreaView { #[serde(flatten)] pub listing: AreaListing, pub summary: AreaSummary, pub boundary: serde_json::Value }`
- Produces (store):
  - `impl Transaction<'_> { pub fn save_area(&mut self, input: &AreaInput) -> Result<(Written, AreaSummary), StoreError>; pub fn delete_area(&mut self, deletion: &AreaDeletion) -> Result<(), StoreError>; pub(crate) fn area_boundary(&mut self, reference: &AreaReference, path: &str) -> Result<Boundary, StoreError> }`. `save_area` returns the existing `Written` with `WriteStatus::Created` or `Updated`.
  - `impl Store { pub fn list_areas(&mut self) -> Result<Vec<AreaListing>, StoreError>; pub fn get_area(&mut self, reference: &AreaReference) -> Result<AreaView, StoreError> }`. `list_areas` selects only the listed columns and never reads `boundary_geojson`; results are ordered by `name_normalized`, then `id`.

- [x] **Step 1: Write the failing tests** in `crates/complocker-store/tests/area.rs`, using the existing `support::fixture()` so a second connection can inspect change-log rows:
  - `saving_an_area_writes_canonical_text_and_a_change_log_row`: save a `Feature`-wrapped polygon named "Decatur City Schools"; status `Created`, revision 1; `get_area(&AreaReference { name: Some("decatur city schools!".into()), id: None })` returns the canonical `MultiPolygon` and `summary.polygon_count == 1`; `change_log` has one `insert` row for table `area`.
  - `area_names_keep_letters_and_digits_and_allow_short_names`: areas saved as "CBD" and "Straße 5½" have `name_normalized` `CBD` and `STRASSE5½` and are found as "cbd" and "strasse 5½"; saving " - " fails with `invalid_value` at `name`; looking up " - " gives `not_found` at `name`.
  - `saving_a_taken_name_reports_the_existing_area`: a second `save_area` with the same name and no `id` fails with one `possible_duplicate` problem at `name` whose hint contains the first area's id and the text `revision 1`.
  - `replacing_by_id_needs_the_current_revision`: `save_area` with `id`, `revision: Some(1)`, a new boundary and `description: None` (after saving with a description) gives `Updated`, revision 2, a stored `description` of `NULL`, and a `change_log` `update` row whose patch has `boundary_geojson` and `description`; repeating with `revision: Some(1)` fails with `stale_revision` at `revision` and writes nothing; `id` without `revision` fails with `missing_required` at `revision`; `revision` without `id` fails with `missing_required` at `id`; an unknown `id` fails with `not_found` at `id`; renaming onto another live area's name fails with `possible_duplicate` at `name`.
  - `an_unchanged_boundary_adds_no_boundary_to_the_patch`: replace an area with the same boundary and a new description; the `update` patch has `description` and no `boundary_geojson`.
  - `deleted_areas_free_their_name_and_disappear`: `delete_area` with a revision other than the current one fails with `stale_revision` at `revision` and writes nothing; at the current revision it succeeds, the row has `deleted_at` set and its revision raised by one, and `change_log` gains exactly one row for it, with operation `delete`; `list_areas` no longer shows it; `get_area` by its name gives `not_found` at `name`; deleting it again gives `not_found` at `id`; a new area can reuse the name.
  - `unknown_source_documents_are_rejected`: `source_record_id` set to a random id gives `not_found` at `source_record_id`.
  - `invalid_boundaries_surface_core_problems`: an unclosed ring gives `invalid_value` at `boundary.coordinates[0]` and writes nothing.
  - `get_area_requires_exactly_one_of_id_or_name`: neither gives `missing_required` at `id`; both give `invalid_value` at `name`.

- [x] **Step 2: Run them to see them fail.** Run `cargo test -p complocker-store --test area`. Expected: compile errors.

- [x] **Step 3: Implement `store/src/area.rs`.**
  - **Names.** `uppercase_alphanumeric(name)`, used where it lives in `identity.rs`; empty is `invalid_value` at `name` when saving, as `ensure_party` does for parties.
  - **Save.** Validate the name, parse the boundary at path `boundary`, check `source_record_id` with `require_in_locker("source_record", …, "source_record_id")`, and check the name is free among live areas other than this one. Without `id` and `revision`: insert with `new_row!`/`insert!`. With both: load the live row (`not_found` at `id` if absent), then compare the caller's revision with the row's and fail with `stale_revision` at `revision` if they differ, before any write. Use the same codes, paths and hints as `check_update` in `duplicate.rs`; if its revision half can be split out and shared, do that instead of repeating it. Only then call `update!`. `update!` compares the row with itself, so it does not check the caller's revision.
  - **Delete.** Load the live row and compare revisions the same way. Then one guarded `UPDATE` setting `deleted_at`, `updated_at` and `revision + 1`, followed by one `log_delete`: the pattern at the end of `replace_children` in `evidence.rs`. Do not call `update!` here; it would log an `update`.
  - **Dry runs** roll back through `Store::dry_run`; the returned value still says `Created` or `Updated`, and Task 8 turns that into `valid`.

- [x] **Step 4: Run the tests to see them pass.** Run `cargo test -p complocker-store --test area`. Expected: PASS.

- [x] **Step 5: Checkpoint.** Reviewed `crates/complocker-core/src/geography/`, `crates/complocker-store/`. Suggested message: `feat: Save, list, read and delete areas`.

---

### Task 5: Maintaining the location index

**Files:**
- Create: `crates/complocker-store/src/location.rs`
- Modify: `crates/complocker-store/src/projection.rs` (`refresh_properties`, `index_property`, `rebuild_projections`), `crates/complocker-store/src/test_support.rs`
- Test: `crates/complocker-store/tests/location.rs`

**Interfaces:**
- Consumes: `property_location_key`, `property_location_tree` (Task 3); `BoundingBox` (Task 1).
- Produces:
  - `impl Transaction<'_> { pub(crate) fn index_location(&mut self, property: &PropertyRow) -> Result<(), StoreError>; pub(crate) fn clear_location(&mut self, property_id: Option<&str>) -> Result<(), StoreError> }`
  - `pub(crate) fn location_prefilter(column: &str, box_sets: &[Vec<BoundingBox>]) -> Option<String>`: a SQL condition of the form `<column> IN (SELECT property_id FROM property_location_key JOIN property_location_tree USING (key) WHERE (<box> OR <box>)) AND <column> IN (...)`, one `IN` per box set. `column` is a trusted constant chosen by the caller (`comparable_index.property_id` or `property.id`), never caller input; it must be qualified, because `resolved_state` also has a `property_id`. Each `<box>` is the inclusive overlap test from §6.2: `maximum_longitude >= west AND minimum_longitude <= east AND maximum_latitude >= south AND minimum_latitude <= north`. Values are bound, or formatted as finite `f64` literals that round-trip. `None` for an empty slice. SQLite plans the `OR` as a multi-index scan of the tree, so no `UNION` is needed.

- [x] **Step 1: Write the failing tests** in `crates/complocker-store/tests/location.rs`, which starts with `#![cfg(feature = "test-support")]` so plain `cargo test -p complocker-store` still compiles. Add two helpers to `Store` in `test_support.rs`: `pub fn location_entries(&mut self) -> Vec<(String, [f64; 4])>` (property id, then `minimum_longitude`, `maximum_longitude`, `minimum_latitude`, `maximum_latitude` from the tree) and `pub fn update_property_for_test(&mut self, property_id: &Id, assignments: &str)`, which runs `UPDATE property SET <assignments> WHERE id = ?` and then `refresh_properties` for that id in one write transaction. No tool can clear coordinates, merge or delete a property today, so tests use the second helper for those states. The tree stores 32-bit floats rounded outward, so tests assert that an entry *encloses* its point (`minimum <= value <= maximum`, with `maximum - minimum < 0.0001`), never that it equals it.
  - `properties_with_coordinates_get_one_entry`: upsert two properties, one at latitude 33.7866, longitude -84.3832 and one without coordinates; exactly one entry, enclosing that point.
  - `moving_or_clearing_a_point_updates_the_index`: upsert the same property again with new coordinates and check the one entry now encloses the new point and not the old; `update_property_for_test(id, "latitude = NULL")` removes it; on another property `"merged_into_id = '<first id>'"` removes it; on a third `"deleted_at = 1"` removes it. After each, the key table and the tree have the same number of rows.
  - `merged_properties_leave_the_comparable_index`: a property with a sale; after `"merged_into_id = '<other id>'"`, `search_records` with no filter no longer returns the sale, both before and after `rebuild_projections`.
  - `rebuild_restores_the_index`: delete all rows from both local tables with SQL (tree first), call `rebuild_projections`, and check the entries come back; its return value still counts indexed records only, not location entries.

- [x] **Step 2: Run them to see them fail.** Run `cargo test -p complocker-store --features test-support --test location`. Expected: FAIL.

- [x] **Step 3: Implement.**
  - `index_property` returns `Ok(0)` at once for a property with `merged_into_id` set, then calls `index_location`, then indexes events as today. Both of its callers, `refresh_property` and the loop in `rebuild_projections`, get the change without being edited.
  - `index_location` writes nothing when either coordinate is missing; otherwise it inserts the key row (letting SQLite assign `key`, read back with `RETURNING`) and the tree row with both longitude columns set to the longitude and both latitude columns to the latitude.
  - `clear_location` deletes the tree row first, then the key row. In `refresh_properties`, call it beside the other deletes for each touched property.
  - `rebuild_projections` clears the locker's tree rows, then its key rows, beside its other deletes.

- [x] **Step 4: Run the tests to see them pass.** Run `cargo test -p complocker-store --features test-support` and `cargo test -p complocker-store`. Expected: all store tests pass both ways.

- [x] **Step 5: Checkpoint.** Reviewed `crates/complocker-store/`. Suggested message: `feat: Maintain the property location index`.

---

### Task 6: Geographic filtering in `search_records`

**Files:**
- Modify: `crates/complocker-store/src/search.rs`, `crates/complocker-store/src/lib.rs`, `crates/complocker-store/tests/search.rs` (lines 18 and 194), `crates/complocker-store/tests/support/projections.rs` (line 44), `crates/complocker/src/locker.rs`, `crates/complocker/contract/v1.json`
- Test: `crates/complocker-store/tests/geographic_search.rs`

**Interfaces:**
- Consumes: `GeographicFilter`, `Viewport`, `AreaReference`, `Boundary` (Tasks 1 and 2); `area_boundary` (Task 4); `location_prefilter` (Task 5).
- Produces:
  - `SearchQuery` gains `pub area: Option<AreaReference>`, `pub viewport: Option<Viewport>`, `pub shape: Option<serde_json::Value>` beside `near` (no `flatten`: the struct uses `deny_unknown_fields`).
  - `pub struct SearchResults { pub records: Vec<serde_json::Value>, pub excluded_without_location: Option<usize> }`
  - `Store::search_records(&mut self, query: &SearchQuery) -> Result<SearchResults, StoreError>` (return type changes)
  - `impl Transaction<'_> { pub(crate) fn geographic_filter(&mut self, near: Option<Near>, area: Option<&AreaReference>, viewport: Option<Viewport>, shape: Option<&serde_json::Value>) -> Result<GeographicFilter, StoreError> }`, shared with Task 7; problems at `near.*`, `area`, `viewport.*`, `shape...`.
  - Each record JSON gains `"distance_meters"`, a JSON integer (`f64::round` then `u64`), only when `near` is given.

- [x] **Step 1: Write the failing tests:**
  - `area_viewport_and_shape_filter_records`: three properties with one sale each at known points; an area containing two; `area` by name returns those two sales; `viewport` around one returns one; `shape` covering all three returns three; `area` plus `near` returns the intersection.
  - `every_evidence_kind_is_filtered_by_place`: one property inside a viewport and one outside, each with a sale, lease, listing, rent observation, operating statement, transfer and assessment; the search returns exactly the seven records of the inside property.
  - `decimal_coordinates_on_a_viewport_edge_are_found`: a property at latitude 33.7866, longitude -84.3832; a viewport whose `west` is exactly -84.3832 returns its sale, and so does one whose `east` is. This fails if the tree test is containment instead of overlap.
  - `near_results_carry_distance`: each record has `distance_meters` as a JSON integer (`is_u64()`); without `near` the key is absent.
  - `excluded_count_ignores_the_limit`: five sales on properties without coordinates and two with; `viewport` covering the two with `limit: 1` returns one record and `excluded_without_location == Some(5)`; a viewport covering neither still gives `Some(5)`; with all seven located it is `Some(0)`; a search with no geographic field returns `None`.
  - `undated_records_sort_last_and_ties_break_by_kind_then_id`: two records with the same event date and one with none; `limit: 2` returns the two dated ones ordered by kind then id. This pins today's order (§5.3) and should pass without a code change.
  - `unknown_area_is_not_found`: `area: {name: "Nowhere"}` gives `not_found` at `area`; `area: {}` gives `missing_required` at `area`.
  - `shape_problems_use_the_shape_path`: an unclosed `shape` gives `invalid_value` at `shape.coordinates[0]`.
  - Existing `near` tests keep passing once their two call sites read `.records`.

- [x] **Step 2: Run them to see them fail.** Run `cargo test -p complocker-store --test geographic_search`. Expected: compile errors.

- [x] **Step 3: Implement.** `SearchQuery::validate` runs first, as today, and still returns its problems on their own; the viewport is normalized there too. The parts that need the database or a parse (`area`, `shape`) are checked next, inside the read. When the filter is not empty: add `location_prefilter("comparable_index.property_id", &filter.box_sets())` to the boxed query through `diesel::dsl::sql`, replacing today's `BETWEEN` prefilter; keep streaming with `load_iter` and apply the shared `place_match` check using `GeographicFilter::matching_distance` on the row's 64-bit coordinates before counting toward the limit. Count `excluded_without_location` with a second query that applies the same non-geographic filters plus `(latitude IS NULL OR longitude IS NULL)`; factor the non-geographic filter building into one function used by both queries rather than writing it twice. Update the two store test call sites and `Locker::search_records` in `crates/complocker/src/locker.rs` to the new return type so the workspace builds; `Locker::search_records` still returns `RecordList` (Task 8 adds the reply field).

- [x] **Step 4: Regenerate the contract snapshot.** The new `SearchQuery` fields change the `search_records` schema, so `contract_snapshot_is_current` fails until the snapshot is rewritten. Run `cargo test -p complocker --test contract write_contract_snapshot -- --ignored` and read the diff of `contract/v1.json`: only `search_records`' input should change.

- [x] **Step 5: Run the tests to see them pass.** Run `cargo test --workspace`. Expected: PASS.

- [x] **Step 6: Checkpoint.** Reviewed `crates/complocker-store/`, `crates/complocker/src/locker.rs`, `crates/complocker/contract/v1.json`. Suggested message: `feat: Filter records by area, viewport and shape`.

---

### Task 7: `search_properties` in the store

**Files:**
- Modify: `crates/complocker-store/src/search.rs`, `crates/complocker-store/src/lib.rs`, `crates/complocker-store/Cargo.toml` (browser test dependency, wasm target only)
- Test: `crates/complocker-store/tests/geographic_search.rs`, `crates/complocker-store/tests/location.rs`, `crates/complocker-store/tests/browser.rs`

**Interfaces:**
- Consumes: `geographic_filter` (Task 6), `location_prefilter` (Task 5), `find::primary_address`.
- Produces:
  - `pub struct PropertySearchQuery { pub near: Option<Near>, pub area: Option<AreaReference>, pub viewport: Option<Viewport>, pub shape: Option<serde_json::Value>, pub use_class: Option<String>, pub use_type: Option<String>, #[schemars(range(min = 1, max = 500))] pub limit: Option<i64> }` (`default, deny_unknown_fields`)
  - `pub struct PropertyPlace { pub property_id: Id, pub name: Option<String>, pub address: Option<String>, pub latitude: Option<f64>, pub longitude: Option<f64>, pub use_class: Option<String>, pub use_type: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] pub distance_meters: Option<u64> }`
  - `pub struct PropertySearchResults { pub properties: Vec<PropertyPlace>, pub excluded_without_location: Option<usize> }`
  - `impl Store { pub fn search_properties(&mut self, query: &PropertySearchQuery) -> Result<PropertySearchResults, StoreError> }`

- [x] **Step 1: Write the failing tests.** In `geographic_search.rs`:
  - `properties_without_records_are_found_by_place`: a property with coordinates and no records is returned by a `viewport` around it, with its primary address rendered.
  - `property_search_orders_by_id_and_limits`: with 3 properties and `limit: 2`, results are the two smallest ids in order; `limit: 501` gives `invalid_value` at `limit`; the default is 100.
  - `use_class_and_use_type_filter`: only matching properties return, and `excluded_without_location` counts only matching properties without coordinates.
  - `property_distances_are_whole_meters`: with `near`, each property has an integer `distance_meters`.

  In `location.rs` (it needs the test helper):
  - `merged_properties_never_appear`: after `update_property_for_test(id, "merged_into_id = '<other id>'")`, the property is not returned by `search_properties`, with or without a geographic filter, and a merged property without coordinates is not counted as excluded by either search.

- [x] **Step 2: Run them to see them fail.** Run `cargo test -p complocker-store --features test-support`. Expected: compile errors.

- [x] **Step 3: Implement** with the same structure as Task 6: live, unmerged properties of this locker, the tree prefilter as `location_prefilter("property.id", …)`, the exact check in Rust, order by `property.id`, the excluded count over all matches. Collect the matching rows up to the limit and finish the `load_iter` loop before calling `find::primary_address`; the iterator holds the connection until then.

- [x] **Step 4: Run the tests to see them pass.** Run `cargo test -p complocker-store --features test-support`. Expected: PASS.

- [ ] **Step 5: Check the browser build at run time.** A successful WebAssembly build does not prove the R\*Tree virtual table works there. Add `crates/complocker-store/tests/browser.rs`, gated with `#![cfg(target_arch = "wasm32")]`, with one `wasm-bindgen-test` named `location_index_works_in_the_browser`: open an in-memory store (which creates the virtual table through the migrations); upsert a property at latitude 33.7866, longitude -84.3832 and one without coordinates; `search_properties` with a viewport whose `west` is exactly -84.3832 returns the first with `excluded_without_location == Some(1)`; upsert the first again at new coordinates and the same viewport returns nothing; a `dry_run` upsert of a third located property leaves it out of a later search. Add `wasm-bindgen-test` as a dev-dependency for the wasm target only. Run it with `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner cargo test -p complocker-store --target wasm32-unknown-unknown --test browser`, using a browser, driver and runner that are already installed. If any of them is missing, do not install it: record the check as NOT RUN in the checkpoint note, tell the owner, and carry on.

  **NOT RUN.** The test compiled and linked with LLVM. The installed `wasm-bindgen-test-runner` uses schema 0.2.126 and the test module uses 0.2.130. The runner stopped before launching the browser.

- [x] **Step 6: Checkpoint.** Reviewed `crates/complocker-store/` and `Cargo.lock`. Suggested message: `feat: Search properties by place`.

---

### Task 8: Five tools in the contract

**Files:**
- Create: `crates/complocker/src/tools/area.rs`
- Modify: `crates/complocker/src/lib.rs` (the `mod tools { … }` list and re-exports), `crates/complocker/src/contract.rs`, `crates/complocker/src/dispatcher.rs`, `crates/complocker/src/locker.rs`, `crates/complocker/src/tools/property.rs` (`write_or_validate` becomes `pub(crate)`), `crates/complocker/contract/v1.json`
- Test: `crates/complocker/tests/contract.rs`, `discovery.rs`, `three_ways.rs`, `rest.rs`, `openapi.rs`, `crates/complocker-cli/tests/mcp_stdio.rs`, new `crates/complocker/tests/area_tools.rs`

**Interfaces:**
- Consumes: Tasks 4, 6 and 7.
- Produces (reply types in `contract.rs`, beside `DocumentRegistered` and `RecordRetracted`, which they follow):
  - `RecordList` gains `#[serde(skip_serializing_if = "Option::is_none")] pub excluded_without_location: Option<usize>`.
  - `pub enum AreaStatus { Created, Updated, Valid }` (`snake_case`)
  - `pub struct AreaSaved { pub id: Option<Id>, pub revision: Option<i32>, pub status: AreaStatus, pub summary: AreaSummary }` (`id` and `revision` absent for a dry run)
  - `pub enum AreaDeletionStatus { Deleted }` and `pub struct AreaDeleted { pub id: Id, pub status: AreaDeletionStatus }`
  - `pub struct PropertyList { pub properties: Vec<PropertyPlace>, pub count: usize, #[serde(skip_serializing_if = "Option::is_none")] pub excluded_without_location: Option<usize> }`
  - `pub struct AreaList { pub areas: Vec<AreaListing>, pub count: usize }`
  - `impl Locker { pub fn save_area(&mut self, input: &AreaInput, dry_run: bool) -> Result<AreaSaved, Error>; pub fn list_areas(&mut self) -> Result<AreaList, Error>; pub fn get_area(&mut self, reference: &AreaReference) -> Result<AreaView, Error>; pub fn delete_area(&mut self, deletion: &AreaDeletion) -> Result<AreaDeleted, Error>; pub fn search_properties(&mut self, query: &PropertySearchQuery) -> Result<PropertyList, Error> }`
  - Tool entries, appended after `list_unverified` in `TOOLS`, with exactly these descriptions:

| Tool | Arguments, reply | Writes | Route | Description |
|---|---|---|---|---|
| `save_area` | `WriteArguments<AreaInput>`, `AreaSaved` | true | Post | `Save a named boundary, or replace one by id at its current revision.` |
| `list_areas` | `NoArguments`, `AreaList` | false | Get | `List saved areas without their boundaries.` |
| `get_area` | `AreaReference`, `AreaView` | false | Get | `Read one saved area by id or name, with its boundary.` |
| `delete_area` | `AreaDeletion`, `AreaDeleted` | true | Post | `Delete a saved area at its current revision.` |
| `search_properties` | `PropertySearchQuery`, `PropertyList` | false | Post | `Search properties by place, use class or use type.` |

  - `search_records`' description becomes `Search records by kind, date, amount, size, text or place.`

- [x] **Step 1: Write the failing tests.** These existing tests hardcode the tool table and must all change:
  - `contract.rs`: add the five names to `tool_table_is_complete` and change its write count from `12` to `14`; add five arms to `every_tool_has_a_locker_method`.
  - `discovery.rs`: add the five names to `tool_table_matches_the_spec`.
  - `three_ways.rs` line 85 and `rest.rs` line 71: `20` becomes `25`. In `rest.rs`, add `list_areas` and `get_area` to the list of `GET` tools in `every_tool_has_exactly_one_route`.
  - `openapi.rs`: the path count becomes `25` and the write count `14`.
  - `crates/complocker-cli/tests/mcp_stdio.rs` line 95: `20` becomes `25`.

  In `area_tools.rs`, through `Dispatcher` and the `support` helpers: `save_area` then `get_area` by name round-trips the canonical boundary; `save_area` with `dry_run: true` returns `status: "valid"`, a `summary` and no `id` or `revision`, and `list_areas` stays empty; `save_area` with an unknown field gives `invalid_value`; `delete_area` with `dry_run` gives `invalid_value` at `dry_run`; `delete_area` returns `{"id": …, "status": "deleted"}`; `search_properties` by `area: {name}` returns the property inside; `search_records` with a `viewport` returns `excluded_without_location`.

- [x] **Step 2: Run them to see them fail.** Run `cargo test -p complocker --features mcp,rest`. Expected: FAIL on counts and missing tools.

- [x] **Step 3: Implement.**
  - **Dry run.** In `dispatcher.rs`, add `save_area` to the tools that accept `dry_run` (the `matches!` beside `register_source_document` and `upsert_property`). `delete_area` stays out, like `retract_record`.
  - **Decoding.** `decode_record` needs the `Input` trait and the catalog, which areas don't use. For `save_area`, decode `WriteArguments<Value>` as the `record_observation` arm does, then decode the record into `AreaInput` with `decode`; its `deny_unknown_fields` rejects unknown fields. The other four decode their argument type directly.
  - **Writes.** `Locker::save_area` goes through `write_or_validate`, made `pub(crate)` so `tools/area.rs` can call it. Rolling back does not change the returned value, so build the reply as `register_source_document` does: for a dry run, `status: Valid` with `id` and `revision` left out; otherwise `Created` or `Updated` from `WriteStatus`. `delete_area` uses `store.write` with the write context.
  - **Module and re-exports.** Add `mod area;` to the `mod tools { … }` block in `lib.rs` and re-export `AreaInput`, `AreaDeletion`, `AreaReference`, `AreaSummary`, `AreaListing`, `AreaView`, `Viewport`, `BoundingBox`, `PropertySearchQuery`, `PropertyPlace` (the contract types come through `pub use contract::*`).
  - **Snapshot.** Run `cargo test -p complocker --test contract write_contract_snapshot -- --ignored` and read the diff: five new tools, and `excluded_without_location` on the `search_records` reply.

- [x] **Step 4: Run the tests to see them pass.** Run `cargo test --workspace --all-features` and `cargo build -p complocker --target wasm32-unknown-unknown`. Expected: PASS, including `contract_snapshot_is_current` and `contract_names_pass_the_abbreviation_lint`.

- [x] **Step 5: Checkpoint.** Reviewed `crates/complocker/`, `crates/complocker-cli/tests/mcp_stdio.rs`. Suggested message: `feat: Add area and property search tools`.

---

### Task 9: Shared fixtures and their runner

**Files:**
- Create: `fixtures/geography/README.md`, `fixtures/geography/*.json`, `crates/complocker/tests/geography_fixtures.rs`

**Interfaces:**
- Consumes: the tools from Task 8 through `Dispatcher::call`.
- Produces: the fixture format of spec §7, which a Postgres implementation also runs. The spec's example is a complete, runnable scenario; use it as the first file.

**Format,** in short (§7 is the reference):

- A file is `{ "description", "setup": [...], "cases": [...] }`. A setup step is `{ "tool", "arguments", "bind"? }`; a case is `{ "tool", "arguments", "expect" }`.
- `bind` maps a label to a JSON Pointer into that step's reply: `/property_id`, `/id`, `/source_record_id`, `/results/0/id`. `"$ref:<label>"` anywhere later, in arguments or expectations, is replaced with the bound value.
- `expect` holds one of: `property_ids` (against `properties[].property_id`) or `record_ids` (against `records[].id`), compared as sets unless `"ordered": true` is beside them, optionally with `excluded_without_location` and with `distance_meters` (an object from id to whole meters); `boundary` (against `get_area`'s `boundary`, as parsed JSON with numbers compared as `f64`, so `1` equals `1.0`); or `problem` (`{ "code", "path" }` against the first problem).
- Setup steps must succeed; a failing setup step fails the scenario.

- [x] **Step 1: Write the runner** in `geography_fixtures.rs`: one `#[test]` that loads every `*.json` under `fixtures/geography/` (via `env!("CARGO_MANIFEST_DIR")`), runs each in a fresh `Locker::open_in_memory()` dispatcher, and reports every failing case with its file and index before panicking. Resolve `bind` with `serde_json::Value::pointer`. Write `fixtures/geography/README.md` describing the format above in a few lines.

- [x] **Step 2: Write the scenarios,** one file each, covering every bullet of spec §7:
  - `polygon-edges-and-holes.json` (the spec's example, plus edge and vertex points)
  - `multipolygon-parts.json` (separate, sharing an edge, overlapping)
  - `boundary-reduction.json` (a `FeatureCollection`, and a boundary with altitudes and integer coordinates; both checked with `get_area`)
  - `radius-edges.json` (points a meter inside and a meter outside, with `distance_meters`)
  - `viewport-antimeridian.json` (crossing, unwrapped `170..190`, `-540..540`)
  - `viewport-edges.json` (zero width; a `west` of `0.1` with a property at longitude `0.1`)
  - `antimeridian-shape.json`
  - `missing-coordinates.json` (through `search_properties` and `search_records`)
  - `record-order.json` (undated last, ties by kind, `"ordered": true`, a limit that cuts the list). The store test verifies same-kind ties by sorting the generated ids at runtime.
  - `area-names.json` (case and punctuation, `"CBD"`, `"Straße 5½"`, `"École"`, unknown, taken name, stale revision)
  - `boundary-rejections.json` (each rejection in §7's list, one defect per case; the position limit is not here, Task 1 tests it)
  - `combined-filters.json` (`area` with `near` through both tools, `viewport` with `use_class` for properties and with `kind` for records)
  - `request-rejections.json` (non-geometry request errors from §5.5)

  Record scenarios register a source document and record sales first, binding `/source_record_id` and `/results/0/id`. Outside `radius-edges.json` and the decimal case in `viewport-edges.json`, use coordinates exactly representable in binary floating point (multiples of 1/1024 degree), put on-edge points only on horizontal or vertical edges and on vertices (§5.6), and keep every other point at least 1/1024 degree from any edge. `radius-edges.json` is exempt from that grid, because 1/1024 degree is about 109 meters. Along the equator one degree of longitude is 111,195.08 m, so for example a center at `0, 0` with `radius_meters: 1000` has a point at longitude `0.008984` about 998.98 m away (inside, `distance_meters` 999) and one at `0.009003` about 1001.09 m away (outside). Check any values chosen with `haversine_meters`: at least a meter from the radius edge, and at least 0.1 m from a half meter.

- [x] **Step 3: Run the fixtures.** Run `cargo test -p complocker --test geography_fixtures`. Expected: PASS. A failure here means either the implementation or the scenario disagrees with spec §5; fix whichever is wrong per the spec, never by loosening the expectation.

- [x] **Step 4: Checkpoint.** Reviewed `fixtures/geography/`, `crates/complocker/tests/geography_fixtures.rs`. Suggested message: `test: Add shared geographic search fixtures`.

---

### Task 10: Documentation

**Files:**
- Modify: `CHANGELOG.md`, `skills/complocker/SKILL.md`, `skills/complocker/references/connections.md`, `docs/superpowers/specs/2026-12-13-geographic-search-design.md` (status line)

- [x] **Step 1: Changelog.** In the `0.1.0` entry, change `20 tools` to `25 tools` and add one line: `Added geographic search by saved area, radius, map viewport or drawn shape, for records and properties.`

- [x] **Step 2: Skill.** Add a short "Searching by place" section to `SKILL.md` covering the workflow in spec §8: `list_areas` first; if the area is missing, find an official boundary, register it with `register_source_document`, convert to GeoJSON in WGS84 when needed (`ogr2ogr -f GeoJSON -t_srs EPSG:4326 out.geojson in.shp`, or mapshaper), simplify if it exceeds 50,000 positions, then `save_area`; re-saving a name needs the existing `id` and `revision`; tell the user how many results were left out for missing coordinates; observations are reached through `search_properties`, not `search_records`. Add one `save_area` and one `search_properties` example to each of the MCP and REST sections of `references/connections.md`.

- [x] **Step 3: Spec status.** Change the design's status line to `Status: implemented.`

- [x] **Step 4: Check private wording.** Run the owner's private-wording check over both documents for this feature, `CHANGELOG.md`, `skills/` and `fixtures/geography/`. The pattern is deliberately not written in this file: the file is one of those scanned, and the words it looks for must not appear in the repository at all. The owner supplies it. Expected: no matches.

- [x] **Step 5: Final verification.** Run `cargo test --workspace --all-features`, `cargo clippy --workspace --all-features -- -D warnings`, `cargo build -p complocker --target wasm32-unknown-unknown`. Expected: all clean. Report the result of Task 7's browser check, run or not run, alongside.

- [x] **Step 6: Checkpoint.** Reviewed the docs. Suggested message: `docs: Document geographic search`.
