# Geographic search fixtures

Language-neutral scenarios for geographic search, written as tool calls with expected replies. Any implementation of the tool contract runs every file against a fresh, empty locker and must pass all of them. The Rust runner is `crates/complocker/tests/geography_fixtures.rs`.

A file is one scenario: `{ "description", "setup": [...], "cases": [...] }`.

- A setup step is `{ "tool", "arguments", "bind"? }` and must succeed. `bind` maps a label to a JSON Pointer (RFC 6901) into the step's reply, such as `/property_id`, `/id`, `/source_record_id` or `/results/0/id`. Later, the string `"$ref:<label>"` stands for the bound value anywhere it appears, in arguments, in expectations and as an object key.
- A case is `{ "tool", "arguments", "expect" }`. `expect` holds exactly one of:
  - `property_ids` (against `properties[].property_id`) or `record_ids` (against `records[].id`), compared as sets, or in order when `"ordered": true` is beside them. Either may carry `excluded_without_location` and `distance_meters`, an object mapping an id to its expected whole-meter distance.
  - `boundary`, compared with `get_area`'s `boundary` as parsed JSON, with numbers compared as 64-bit floats (`1` equals `1.0`).
  - `problem`, `{ "code", "path" }`, compared with the first problem of an error reply.

Coordinates are exactly representable in binary floating point (multiples of 1/1024 degree), except in `radius-edges.json` and the decimal edge in `viewport-edges.json`. Points on an edge lie only on horizontal or vertical edges or on vertices; every other point is at least 1/1024 degree from any edge. Radius points are at least a meter from the radius edge, and every expected distance is at least a tenth of a meter from a half.
