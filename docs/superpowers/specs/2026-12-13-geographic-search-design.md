# CompLocker: geographic search design

Date: 2026-12-13
Status: implemented.
Builds on: [CompLocker v1 schema design](2026-12-12-complocker-v1-schema-design.md).

**[Owner]** marks a decision the project owner made or approved. **[Design call]** marks a choice made in this design that the owner has not ruled on and may overrule.

---

## 1. Intent

People ask place questions about their records: "sales in Decatur City Schools last year", "every property within half a mile of 418 Oak Street", "what's on the map I'm looking at", "leases inside this shape I drew". CompLocker already stores a latitude and longitude for most properties and can filter records by a radius. It can't search by a named area, a map viewport or a drawn shape, and it can't list properties by place at all.

This design adds geographic search to every record kind and to properties themselves, not just comparables **[Owner]**.

The people asking are not GIS users **[Owner]**. They say "search Decatur City Schools" to an agent, or they pan a map in an app built on CompLocker. They never handle a boundary file. Their agent finds a boundary once (for example on a county or school district GIS portal), saves it under a name, and searches by that name from then on. An app passes the map's viewport or a drawn shape for them.

A future Postgres deployment with PostGIS will implement the same search as a separate program; it will not run this Rust code **[Owner]**. So what the two share is not code but three things: how geometry is stored, what each search means, and a set of language-neutral test cases that both must pass.

## 2. Goals, non-goals, anti-goals

### Goals

- **Saved areas [Owner].** Save a boundary once under a name, with an optional source document, and search by that name or by id.
- **Four ways to say where [Owner]:** a saved area, a radius around a point, a map viewport, and a drawn shape.
- **Every record kind and properties [Owner].** `search_records` gains the new filters, and a new `search_properties` lists properties by place whether or not they have records. What "every record kind" covers is spelled out below.
- **Same answers on every implementation.** The semantics in section 5 are written so PostGIS can reproduce them, and the fixtures in section 7 prove it. Section 5.6 says where exact agreement stops.
- **Works everywhere the library works:** native and browser WebAssembly, with no new C dependencies.
- **Honest about gaps.** A geographic search reports how many otherwise-matching results were left out because they have no coordinates.

**What "every record kind" means [Design call].** `search_records` returns the seven kinds of evidence that belong to a property: sales, leases, listings, rent observations, operating statements, transfers and assessments. The new filters apply to all seven, not only to sales and leases. Three things are deliberately outside it, and this design does not widen `search_records` to take them in:

- **Observations** are dated physical facts about a property, not events. `search_records` does not return them today. To find them by place, find the property with `search_properties` and read its observations.
- **Assessments recorded against a parcel with no property** have no point, because the search location is the property's point. `search_records` does not return them today, with or without a geographic filter, and they are not counted in `excluded_without_location`.
- **Source documents** have no location.

### Non-goals

- **Bundled boundary data [Owner].** CompLocker ships no ZIP code, ZCTA, county or school district boundaries. People bring their own.
- **Geocoding.** CompLocker does not turn addresses into coordinates. A record without coordinates is not found by a geographic search; the count above tells the caller how many.
- **Parcel shapes in search.** A property's location for search is its point (`property.latitude`, `property.longitude`). `parcel.boundary_geojson` stays as stored and is not used to match.
- **Formats other than GeoJSON on input.** Shapefile, KML and File Geodatabase are converted by the agent or app before saving. The agent skill explains how (section 8).
- **Coordinate systems other than WGS84 longitude and latitude.** Coordinates in another system, such as State Plane feet, are rejected with a hint to convert them.
- **Reverse lookup** ("which saved areas contain this property"), nearest-first ordering, heat maps, clustering and grid cells. All can be added on top of this design later.
- **A drawing UI.** Apps that embed CompLocker draw; CompLocker receives the result.

### Anti-goals

- The local database and a future Postgres deployment returning different results for the same data and the same search.
- Breaking the browser build or adding C geometry libraries (GEOS, PROJ, SpatiaLite).
- Making a user or an agent hand-write GeoJSON to use a saved area.

## 3. Constraints

- **SQLite, native and browser.** Both bundled SQLite builds this project uses, `libsqlite3-sys` 0.38.2 and `sqlite-wasm-rs` 0.5.5, compile with `SQLITE_ENABLE_RTREE`. SpatiaLite is a loadable C extension that depends on GEOS and PROJ; it cannot reasonably be bundled for Windows or the browser.
- **Pure Rust geometry.** `geo` 0.34 (with `geo-types` 0.7) is pure Rust. It provides the point-in-polygon predicate, `Validation` and `BoundingRect`. `proj` is an optional feature and stays off.
- **The existing search.** `search_records` filters the rebuildable `comparable_index` table and already accepts `near { latitude, longitude, radius_meters }`. It prefilters by a bounding box in SQL, then checks the haversine distance in Rust with `EARTH_RADIUS_METERS = 6_371_008.8` (`complocker-core/src/matching.rs`).
- **Synced and local tables.** Synced tables carry the eight standard columns and write to `change_log`. Rebuildable search tables live in the local section of the initial migration, are refreshed in the same transaction as every write that touches a property (`refresh_properties` in `projection.rs`) and are rebuilt by `rebuild_projections`.
- **Spelled-out names.** No abbreviations in tables, columns, fields, tools or parameters (`complocker-core/src/naming.rs`). Hence `geography`, not `geo`, for new modules, and `property_location_tree`, not `rtree`, for the index.
- **No version bump [Owner].** The crate stays 0.1.0 and the tool contract stays 1.0. Nothing is released yet, so the changelog's 0.1.0 entry is edited in place.

## 4. Approaches

1. **One storage format, a spatial index on each side, shared semantics and fixtures. [Owner] Chosen.** Geometry is stored as GeoJSON text. Locally, an SQLite R\*Tree narrows candidates and `geo` makes the exact check in Rust. A Postgres deployment converts the same GeoJSON into PostGIS columns with a GiST index and uses PostGIS functions. Language-neutral fixtures keep the two in step. This keeps the local library fully capable on every platform while letting a Postgres deployment use PostGIS natively.
2. **Do every geometric check in Rust, in both places.** Ruled out: the Postgres deployment won't run Rust, and it would give up the reason for PostGIS.
3. **SpatiaLite locally, PostGIS on the server.** Ruled out: breaks the browser build and Windows bundling (section 3).
4. **Call the Rust core from the Postgres deployment through native bindings.** Ruled out: the store is SQLite-specific, so little would be shared, and PostGIS would still do the indexing.
5. **Grid cells (H3 or geohash) as indexed text.** Portable, but approximate, and polygon search must compute covering cells. Left as a possible later addition for aggregation, not as the search mechanism.

## 5. The search contract

This section is what every implementation must match. It is written in terms both SQLite plus `geo` and PostGIS can reproduce.

### 5.1 Coordinates and geometry

- Coordinates are WGS84 decimal degrees. In GeoJSON the order is `[longitude, latitude]` (RFC 7946). In the existing `near` filter and in property fields they are named `latitude` and `longitude`.
- An area or drawn shape is a GeoJSON `Polygon` or `MultiPolygon` geometry. A `Feature` whose geometry is one of those, or a `FeatureCollection` whose features all are, is also accepted and reduced to its geometry; feature properties are dropped. Every accepted shape is reduced to one `MultiPolygon` whose parts are all the polygons given, in input order.
- **A shape must contain something [Design call].** The reduced `MultiPolygon` must have at least one polygon, and every polygon at least one ring. An empty `Polygon`, an empty `MultiPolygon`, an empty `FeatureCollection` and a `Feature` whose geometry is `null` are rejected.
- **Positions are two-dimensional [Design call].** A position is an array of at least two numbers. Only the first two are kept; altitude and anything after it are dropped, so the stored shape is always two-dimensional. Conversions from KML and similar formats often add a zero altitude, and rejecting those would push GIS work onto people who aren't GIS users. JSON integers are accepted as numbers.
- Edges are straight lines in longitude-latitude space (RFC 7946 section 3.1.1), which is also how PostGIS treats the `geometry` type.
- **Each part must be a valid polygon; parts may touch or overlap [Design call].** Rings must be closed in the input as given, with at least four positions; this is checked on the raw GeoJSON, because `geo_types::Polygon::new` closes rings by itself. Each polygon must then pass `geo::Validation`: no self-intersections, holes inside their shell. Parts of a `MultiPolygon` are *not* required to be disjoint. Official downloads often split one district into touching zones or tiles, and requiring a dissolve first would push GIS work onto people who aren't GIS users. Because a point is inside the shape when any part covers it (5.2), touching or overlapping parts change nothing about the answer, and no polygon union is needed in either implementation. Invalid input is rejected with a problem naming the path to the offending ring and what is wrong. Nothing is repaired silently.
- Every coordinate must be finite, with longitude from −180 to 180 and latitude from −90 to 90. A shape whose coordinates fall outside that range is rejected with a hint that it is probably in a projected system such as State Plane and must be converted to WGS84 (EPSG:4326).
- A legacy `crs` member is checked wherever it appears: on the top-level object, on a feature and on a geometry. It is accepted when it is `null` or names `urn:ogc:def:crs:OGC:1.3:CRS84`, `EPSG:4326` or `urn:ogc:def:crs:EPSG::4326`. Anything else is rejected with the same conversion hint.
- No single ring may span more than 180 degrees of longitude, measured as the ring's largest longitude minus its smallest. A shape that crosses the antimeridian must be split into a `MultiPolygon` on either side of it, as RFC 7946 section 3.1.9 recommends; the problem's hint says so.
- **[Design call]** A boundary may have at most 50,000 positions in total. Census school district and county boundaries are typically well under that. The limit keeps a browser page responsive and keeps change-log rows reasonable: a boundary update stores the old and new text in one patch, about 2 MB each at this limit. Larger boundaries are rejected with a hint to simplify them first (for example `mapshaper -simplify`).

### 5.2 The geographic filter

`search_records` and `search_properties` both take these optional fields. Together they are the *geographic filter*. A record or property must satisfy every one that is given.

| Field | Shape | Meaning |
|---|---|---|
| `near` | `{ latitude, longitude, radius_meters }` | Unchanged from today: great-circle distance at most `radius_meters`. |
| `area` | `{ id }` or `{ name }` | Inside a saved area. A name is matched after normalization (5.4). |
| `viewport` | `{ west, south, east, north }` | Inside a longitude-latitude rectangle, edges included. |
| `shape` | GeoJSON, as in 5.1 | Inside a drawn shape. |

**Inside a shape** means at least one of its polygons covers the point: the point is in that polygon's interior or on its boundary, including a hole's boundary. A point strictly inside a hole of every polygon that contains it is outside. Locally this is `geo`'s point-in-polygon predicate on each polygon in turn. In PostGIS it is `ST_Covers` on the `geometry` type, evaluated per part (`EXISTS (SELECT 1 FROM ST_Dump(boundary) AS part WHERE ST_Covers(part.geom, location))`), because a `MultiPolygon` with touching or overlapping parts is not OGC-valid and whole-geometry predicates on it are not guaranteed.

**Within a radius [Design call]** means `d ≤ radius_meters`, where `d` is the haversine distance computed in 64-bit floating point with `R = 6,371,008.8` meters:

```
a = sin²((φ2 − φ1) / 2) + cos φ1 · cos φ2 · sin²((λ2 − λ1) / 2)
d = 2 · R · asin(√min(1, a))
```

with latitudes `φ` and longitudes `λ` in radians. This formula and constant are the contract; it is what CompLocker computes today. A Postgres deployment computes the same formula in plain SQL arithmetic for the final check. PostGIS's own sphere uses a slightly different radius, which shifts the edge by up to 9 cm at the far side of the globe, so `ST_DWithin(location::geography, center::geography, radius_meters + 1, false)` is only a prefilter there.

**Inside a viewport** means `south ≤ latitude ≤ north` and the longitude condition below. Map libraries report unwrapped bounds after panning across the antimeridian (`west: 170, east: 190`) or zooming far out (`west: -200, east: 200`), so the viewport is normalized first **[Design call]**:

1. Every value must be finite, and `south` must not be greater than `north`. Latitudes outside −90 to 90 are then clamped.
2. If `east − west ≥ 360`, every longitude matches. This is decided on the values as given, before any wrapping.
3. Otherwise a value of `west` or `east` that is already from −180 to 180 is used unchanged, so a bound such as `0.1` or `180` keeps its exact value. A value outside that range is wrapped once with `x − 360 · floor((x + 180) / 360)`, which lands in −180 up to but not including 180.
4. If `west ≤ east`, the condition is `west ≤ longitude ≤ east`. If `west > east`, the viewport crosses the antimeridian and the condition is `longitude ≥ west` or `longitude ≤ east`, the GeoJSON bounding-box convention (RFC 7946 section 5.2).

A viewport with `west` equal to `east` is a single meridian, not the whole world. Longitudes are compared as numbers in every filter: −180 and 180 are not treated as the same meridian, and a property exactly on the antimeridian is found under the sign it was stored with.

In PostGIS a viewport is plain coordinate comparisons on the point for the exact check, since a zero-width or zero-height envelope is degenerate. `ST_MakeEnvelope` (one, or two when crossing) can serve as the index prefilter.

**Without coordinates.** When any geographic field is given, a record or property without both coordinates is left out. The reply carries `excluded_without_location`: how many records (for `search_records`) or properties (for `search_properties`) matched every non-geographic filter but were left out for that reason, counted over all matches, not just the returned page. It is 0 when none were. Without a geographic field the reply leaves the field out. A child property without coordinates does not borrow its parent's point, matching what `comparable_index` copies today.

### 5.3 Search results

- **Record order [Design call].** `search_records` keeps today's order, now stated exactly: event date descending, undated records last, then kind ascending, then id ascending. Kind and id are compared as lowercase ASCII text in byte order. This is what the local index already does. PostgreSQL sorts nulls first on a descending column by default, so a Postgres deployment must say `NULLS LAST` and use a byte-order collation. The limit stays 1 to 100.
- **[Design call]** When `near` is given, each result also carries `distance_meters`: `d` from 5.2 rounded to the nearest whole meter, halves away from zero, as a JSON integer. It costs nothing, since the distance is already computed, and a caller who asked for a radius nearly always wants it.
- `search_properties` returns, for each property: `property_id`, `name`, `address` (primary address, as `find_property` renders it), `latitude`, `longitude`, `use_class`, `use_type`, and `distance_meters` when `near` is given. It accepts the geographic filter plus optional `use_class` and `use_type`. Order is by property id ascending, as lowercase text in byte order, so results are stable. **[Design call]** Its limit is 1 to 500 with a default of 100: properties are small, and a map wants more pins than a comparison grid wants rows.
- **Merged and deleted properties never appear in either search [Design call].** A property is searchable only when `deleted_at IS NULL` and `merged_into_id IS NULL`. That holds for its records too, with or without a geographic filter, and for `excluded_without_location`. Today `index_property` and the `live!` filter check only `deleted_at`, so both the comparable index and the location index skip merged properties from now on. No tool merges or deletes a property yet, so this rule is tested in Rust store tests, not in the shared fixtures (section 7). When merging is built, it must move the merged property's records to the surviving one.

### 5.4 Area names

An area name is normalized in two steps **[Design call]**:

1. Keep only characters that are alphabetic (Unicode `Alphabetic` property) or numeric (general categories `Nd`, `Nl` and `No`). Everything else, including spaces and punctuation, is dropped.
2. Upper-case what is left with the full, locale-independent Unicode mapping, in which one character can become several (`ß` becomes `SS`).

So "Decatur City Schools" and "decatur-city schools!" both become `DECATURCITYSCHOOLS`, and "Straße 5½" becomes `STRASSE5½`. Locally this is exactly `uppercase_alphanumeric` in `complocker-store/src/identity.rs`, which is reused where it is. It is not `address::name_normalized`, which rejects names shorter than four characters and would refuse names like "CBD". A plain `upper()` and a regular expression in another language will not reproduce this by default; the fixtures include the cases above to catch that. Unicode versions can differ between implementations only for characters added recently.

A name that normalizes to nothing is invalid when saving, and matches no area when searching. Normalized names are unique among a locker's live areas. The normalized name is stored and synced, so a replica never recomputes another replica's stored value; only the name in a lookup is normalized.

**Saving under a name that's taken [Design call].** `save_area` without an `id`, or a rename onto another live area's name, fails with `possible_duplicate` at `name`. The hint names the existing area's id and revision and says to pass them to replace it. Re-saving a boundary after downloading a newer version is the common case, and replacing by name without an id would let a typo silently overwrite the wrong area.

### 5.5 Problems

All problems use the existing `Problem` shape and codes. Fixtures compare `code` and `path`, so both are part of the contract. Paths are dotted with indexes. `<shape>` is `boundary` in `save_area` and `shape` in a search. Inside it, the path follows the input as given: `<shape>.coordinates[1]` for a ring of a `Polygon`, `<shape>.coordinates[0][1]` for a ring of a `MultiPolygon`, `<shape>.geometry...` inside a `Feature` and `<shape>.features[2].geometry...` inside a `FeatureCollection`.

| Situation | Code | Path |
|---|---|---|
| Not a polygon, multi-polygon, feature or feature collection of those | `invalid_value` | the offending `type` member |
| No polygons, a polygon with no rings, or a `null` geometry | `invalid_value` | the empty array or the `geometry` member |
| A `crs` other than those in 5.1 | `invalid_value` | the `crs` member |
| A position that is not two finite numbers in range | `invalid_value` | the first such position, such as `boundary.coordinates[0][3]` |
| More than 50,000 positions | `invalid_value` | `<shape>` |
| A ring that is unclosed, has fewer than four positions, spans more than 180°, or intersects itself; a hole outside its shell | `invalid_value` | the ring |
| An invalid polygon where no single ring is at fault | `invalid_value` | the polygon's `coordinates` |
| `viewport` with `south > north` | `invalid_value` | `viewport.south` |
| A non-finite `viewport` value | `invalid_value` | that field |
| `area` (or `get_area`) with neither `id` nor `name` | `missing_required` | `area` in a search, `id` in `get_area` |
| `area` (or `get_area`) with both | `invalid_value` | `area` in a search, `name` in `get_area` |
| No live area with that id or name | `not_found` | `area` in a search; `id` or `name` in `get_area`; `id` in `save_area` and `delete_area` |
| A name that normalizes to nothing in `save_area` | `invalid_value` | `name` |
| A taken name | `possible_duplicate` | `name` |
| `save_area` with `id` but no `revision` | `missing_required` | `revision` |
| `save_area` with `revision` but no `id` | `missing_required` | `id` |
| A revision that is not the area's current one | `stale_revision` | `revision` |
| An unknown or deleted `source_record_id` | `not_found` | `source_record_id` |
| A `search_properties` limit outside 1 to 500 | `invalid_value` | `limit` |

When an input has several defects, implementations need not agree on which is reported first. Each rejection fixture has exactly one.

### 5.6 Where exact agreement stops

Two implementations in different languages cannot agree to the last bit everywhere. These are the limits **[Design call]**:

- **Points on an edge.** A point counts as on an edge when it lies on it exactly, computed on the stored 64-bit values. `geo` decides this with exact predicates. PostGIS uses ordinary floating-point arithmetic, which is exact for horizontal and vertical edges and for vertices but can differ for a point within rounding distance of a sloped edge, far less than a millimeter on the ground. That difference is accepted. Fixtures put on-edge points only on horizontal or vertical edges and on vertices.
- **Radius edges.** `sin`, `cos` and `asin` are not bit-identical across platforms, including between native and browser builds of this library. Fixtures keep every point at least a meter from a radius edge and every expected `distance_meters` at least a tenth of a meter from a half.
- **A radius of zero** matches only points whose computed distance is exactly zero. Fixtures test it only with identical coordinates.

## 6. Storage

### 6.1 The `area` table (synced)

A new synced table in the initial migration, after `property_parcel`:

| Column | Type | Notes |
|---|---|---|
| eight standard columns | | `id`, `locker_id`, `revision`, `created_at`, `updated_at`, `deleted_at`, `created_by`, `origin_id` |
| `name` | TEXT NOT NULL | As the person gave it. |
| `name_normalized` | TEXT NOT NULL | As in 5.4; unique among live areas of a locker. |
| `category` | TEXT | Optional free label such as `school_district` or `market_area`. A finding aid only. |
| `description` | TEXT | Optional, for people and agents. |
| `boundary_geojson` | TEXT NOT NULL | The canonical `MultiPolygon` geometry object from 5.1. `CHECK (json_valid(...) AND json_type(...) = 'object')`, like `parcel.boundary_geojson`. |
| `source_record_id` | TEXT | Optional reference to `source_record(id)`: the document the boundary came from. |

Index: `CREATE UNIQUE INDEX area_name_live_unique ON area (locker_id, name_normalized) WHERE deleted_at IS NULL`.

The boundary is stored as GeoJSON text **[Owner]** because `parcel.boundary_geojson` already does, because `change_log` patches are JSON and GeoJSON stays readable in them where WKB would be an opaque blob, and because PostGIS reads it directly (`ST_GeomFromGeoJSON`). Bounding boxes are derived, so they are not stored in the synced table.

**Canonical form [Design call].** The stored text is the reduced `MultiPolygon` from 5.1 as a bare geometry object with `type` first, `{"type":"MultiPolygon","coordinates":[...]}`, two numbers per position, coordinates unchanged (no rounding), with negative zero stored as zero. Two saves of the same shape produce the same text, so replacing an area with an unchanged boundary puts no boundary in the change-log patch. Locally this needs two things from `serde_json`: a struct with fixed field order, because its default map sorts keys and would put `coordinates` first; and the `float_roundtrip` feature, because its default number parsing can be off in the last digit.

What both implementations must agree on is the *geometry*, compared as parsed JSON: the same type, nesting and coordinate values, with numbers compared as 64-bit floats (so `1` equals `1.0`). The exact text, such as how a number is printed, is not part of the contract. Text moved between replicas is carried verbatim and never regenerated, which is why a Postgres deployment keeps `boundary_geojson` as its source of truth and derives its geometry column from it (6.3).

**Writes.** An area is replaced by `id` at its current `revision`; the caller's revision is compared with the stored one before anything is written. A delete is a soft delete that sets `deleted_at`, raises the revision and writes one `delete` row to the change log, the same convention the store already uses for child rows it removes.

### 6.2 The location index (local)

In the local section of the initial migration, beside `comparable_index`:

```sql
CREATE TABLE property_location_key (
  key INTEGER PRIMARY KEY NOT NULL,
  property_id TEXT NOT NULL UNIQUE,
  locker_id TEXT NOT NULL);
CREATE VIRTUAL TABLE property_location_tree USING rtree(
  key, minimum_longitude, maximum_longitude, minimum_latitude, maximum_latitude);
```

An R\*Tree needs an integer key, and `property.rowid` is not stable across `VACUUM` because `property` has a text primary key, hence the small key table. **[Design call]** The key table stays even though an R\*Tree can carry auxiliary columns: every write deletes a property's entry by property id, auxiliary columns are not indexed, and the key table's unique index makes that delete a lookup instead of a scan. A tree row is always deleted before its key row, because SQLite reuses integer keys and a virtual table has no cascade.

Each live, unmerged property with both coordinates has one entry whose box is its point. `refresh_properties` deletes and re-adds the entries of the properties it touches, in the same transaction, and `rebuild_projections` rebuilds the whole index.

R\*Tree coordinates are 32-bit floats rounded outward: a longitude of −84.3832 is stored as the range −84.3832016 to −84.3831863. So the tree only narrows candidates, and the candidate test is inclusive *overlap* with the search box, never containment:

```sql
maximum_longitude >= :west AND minimum_longitude <= :east
AND maximum_latitude >= :south AND minimum_latitude <= :north
```

The exact check always runs in Rust on the 64-bit coordinates. Each part of the geographic filter contributes one or two search boxes (two for a viewport or radius that crosses the antimeridian); a shape contributes its one bounding box. **[Design call]** Areas get no spatial index: a locker holds dozens to hundreds of them, each search names at most one, and its bounding box is computed from the parsed boundary.

### 6.3 What a Postgres deployment stores

For the record, so the data format stays translatable (none of this is built here): `area.boundary_geojson` kept as text and treated as the source of truth, plus a derived `geometry(MultiPolygon, 4326)` column built with `ST_GeomFromGeoJSON` and a GiST index; property locations as a derived `geometry(Point, 4326)` with a GiST index. Stored boundaries are always two-dimensional (5.1), so the derived column needs no Z handling. Change-log patches carry `boundary_geojson` text verbatim; `ST_AsGeoJSON` is never used to produce stored text, because it rounds coordinates. The predicates are the ones named in 5.2, with the limits in 5.6.

## 7. Shared fixtures

The fixtures are the contract made executable. They live in `fixtures/geography/` as plain JSON, and they are written as **tool calls with expected replies**, not as SQL, so any implementation of the tool contract can run them.

Each file is one scenario:

```json
{
  "description": "A point on a hole's edge is inside; a point inside the hole is not.",
  "setup": [
    { "tool": "upsert_property",
      "arguments": { "name": "On the hole edge", "latitude": 1.0, "longitude": 2.0, "confirm_new": true },
      "bind": { "edge": "/property_id" } },
    { "tool": "upsert_property",
      "arguments": { "name": "In the hole", "latitude": 2.0, "longitude": 2.0, "confirm_new": true },
      "bind": { "hole": "/property_id" } },
    { "tool": "save_area",
      "arguments": { "name": "Ring", "boundary": { "type": "Polygon", "coordinates": [
        [[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]],
        [[1, 1], [1, 3], [3, 3], [3, 1], [1, 1]]] } } }
  ],
  "cases": [
    { "tool": "search_properties",
      "arguments": { "area": { "name": "Ring" } },
      "expect": { "property_ids": ["$ref:edge"], "excluded_without_location": 0 } }
  ]
}
```

**Referring to generated ids.** Ids are assigned by the implementation, so a setup step may carry `"bind": { "<label>": "<pointer>" }`. The pointer is a JSON Pointer (RFC 6901) into that step's reply: `/property_id` for `upsert_property`, `/id` for `save_area`, `/source_record_id` for `register_source_document`, `/results/0/id` for the first record of a batch. Anywhere later in the file, the string `"$ref:<label>"` stands for the bound value, both in arguments and in expected results. Setup steps that place properties close together pass `confirm_new: true`, since properties within 50 meters otherwise trigger the duplicate check. A setup step must succeed.

**Expectations.** `expect` holds one of:

- `property_ids` or `record_ids`: compared as a set, or in order when `"ordered": true` is beside it. `excluded_without_location` may accompany either, and so may `distance_meters`, an object mapping an id to its expected whole-meter distance.
- `boundary`: compared with `get_area`'s boundary as parsed JSON (6.1).
- `problem`: `{ "code", "path" }`, compared with the first problem.

The scenarios cover at least:

- a point on a polygon edge, on a vertex, inside a hole, on a hole's edge
- a `MultiPolygon` with separate parts, with parts that share an edge (a point on the shared edge is inside), and with overlapping parts
- a `FeatureCollection` of polygon features, reduced to one `MultiPolygon`, and a boundary with altitudes and integer coordinates stored as two-dimensional (both checked with `get_area`)
- a radius edge, a meter inside and a meter outside, with `distance_meters`
- a viewport crossing the antimeridian, an unwrapped viewport (`west: 170, east: 190`), a viewport 360° or wider, a zero-width viewport, a viewport whose edge is a decimal such as `0.1` with a point exactly on it, a shape split at the antimeridian
- records and properties with no coordinates (counted, not returned), through both search tools
- record order: undated records last and ties broken by kind then id, with a limit that cuts the list
- area found by name with different case and punctuation; a three-letter name; names with `ß`, an accented letter and a non-decimal numeral; unknown area; saving under a taken name; replacing at a stale revision
- every rejection in 5.5 that a tool call can produce, except the position limit: unclosed ring, self-intersection, a hole outside its shell, out-of-range coordinates, a non-WGS84 `crs` at the top level and nested, a ring wider than 180°, an empty shape, a `null` geometry
- combined filters (`area` with `near`; `viewport` with `use_class`), through both search tools

The position limit is tested by each implementation's own tests instead: a file with 50,001 positions would add more than a megabyte to the repository.

A Rust integration test runs every scenario through the dispatcher against a fresh in-memory database. Outside the radius scenarios, fixture coordinates are exactly representable in binary floating point, on-edge points follow 5.6, and every other point is at least 1/1024 of a degree from any edge. The radius scenarios are exempt from that grid, since 1/1024 of a degree is about 109 meters; they follow the one-meter rule in 5.6 instead. The decimal-edge viewport scenario is the one deliberate use of a value that is not exactly representable.

## 8. Tools and interfaces

Five new tools, defined in `contract.rs` like the existing ones, so MCP, REST, the command line and OpenAPI pick them up automatically:

| Tool | Write | Arguments | Reply |
|---|---|---|---|
| `save_area` | yes | `name`, `boundary` (GeoJSON as in 5.1), optional `category`, `description`, `source_record_id`; `id` with `revision` to replace an area; optional `dry_run` | `id`, `revision`, `status` (`created`, `updated`, or `valid` for a dry run, which leaves out `id` and `revision`), and `summary`: `bounding_box { west, south, east, north }`, `polygon_count`, `position_count` |
| `list_areas` | no | none | `areas`, each with `id`, `revision`, `name`, `category`, `description`, `source_record_id`; and `count` |
| `get_area` | no | `id` or `name` | the `list_areas` fields plus `summary` and `boundary` |
| `delete_area` | yes | `id`, `revision` | `id`, `status` (`deleted`) |
| `search_properties` | no | the geographic filter, `use_class`, `use_type`, `limit` | `properties` (5.3), `count`, and `excluded_without_location` when a geographic field is given |

**[Design call]** `list_areas` returns no bounding box or counts. Computing them means parsing every stored boundary, and the agent skill calls `list_areas` before each place search. `get_area` and `save_area` parse one boundary and return the summary. `delete_area` takes no dry run and returns a short receipt, like `retract_record`.

`search_records` gains `area`, `viewport` and `shape` beside `near`, and its reply gains `excluded_without_location`. Its description becomes "Search records by kind, date, amount, size, text or place." The contract stays 1.0 and the tool count in the changelog goes from 20 to 25, 14 of them writes **[Owner: no version bump]**.

**Agent skill.** `skills/complocker/` gains a short section: when a user names an area, call `list_areas`; if it isn't there, find an official boundary, register the download with `register_source_document`, convert it to GeoJSON in WGS84 if needed (for example with `ogr2ogr -t_srs EPSG:4326` or mapshaper when installed), and `save_area`. The REST and MCP examples in `references/connections.md` gain one area example each.

## 9. Where the code goes

- **`complocker-core`, new module `geography`:** the filter types with their JSON Schemas, GeoJSON parsing and reduction (one walk over the `serde_json` value that checks it and builds `geo-types` polygons), per-polygon validation, the canonical serialization, bounding boxes, viewport normalization, and the three predicates (covered by any part, within radius, inside viewport). The existing `haversine_meters` stays the one distance function. Pure, and builds for `wasm32`.
- **`complocker-store`:** the `area` table and its writes through the existing change-log path; the location key and tree, maintained by `refresh_properties` and `rebuild_projections`; the geographic filter in `search_records`, replacing today's latitude-longitude `BETWEEN` prefilter for `near` with the tree; `search_properties`; the excluded count. `uppercase_alphanumeric` stays where it is.
- **`complocker`:** the five tools in `contract.rs`, the dispatcher and `Locker` methods, and their reply types.
- **`fixtures/geography/`** and its test runner.
- **Docs:** the v1 schema SQL companion file gains the `area` table; the agent skill and `references/connections.md` as in section 8; the README's MCP description stays as is; the changelog's 0.1.0 entry is edited in place.

**[Design call] No GeoJSON parsing crate.** Ring closure, problem paths, `crs`, altitude and the position count all have to be checked on the raw JSON, which a parsing crate does not expose. With that walk already written, building the polygons from it is a few lines, and a second parser would only be a second opinion to keep in step. The geometry itself (validity, point in polygon, bounding boxes) still comes from `geo`; none of it is written by hand.

**The initial SQLite migration** creates both the synced tables and the local tables. It includes `area` among the synced tables and the location index in the local section. Development databases created before geographic search must be recreated.

## 10. What is left to the builder

- The exact Rust type names, following the spelled-out naming rule.
- How the tree prefilter is expressed in Diesel; the full-text search's `diesel::sql` fragment with a bound value is the model to follow.
- How the excluded count is computed without duplicating the filter-building code.
- The wording of problem messages and hints.
- Confirming that `geo` and `geo-types` build for `wasm32-unknown-unknown` with default features off where possible. If either can't, stop and report the smallest workaround rather than writing geometry code by hand.
- Confirming in a browser that the R\*Tree virtual table works in the WebAssembly build, using a browser and driver that are already installed. The compile flag is present in `sqlite-wasm-rs` 0.5.5's build script, so this is a check, not a known risk. If no installed browser is usable, record it as not run and tell the owner; never install one.
