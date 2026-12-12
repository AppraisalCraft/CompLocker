# CompLocker v1 Implementation Plan — Part D: REST, OpenAPI and the finished public library

> Checked checkpoints record the file list and suggested message. All commits are deferred until owner approval.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every tool reachable over REST on the loopback interface with a generated OpenAPI document, one command that serves MCP and REST together, a one-call command for scripts, and a public library whose documented examples run as tests.

**Architecture:** REST is a third thin adapter over the `Dispatcher` from Part C. Its routes and the OpenAPI document are both built by looping over the tool table, so a tool cannot exist without a route or a route without a tool. It mounts in the same `axum` router as `/mcp` and sits behind the same request checks. Nothing in this part adds a rule about records.

**Tech Stack:** Parts A to C. `axum` 0.8.9 (already present for MCP over HTTP). Test-only: `tower` 0.5 (`util`), `http-body-util` 0.1.

**Spec:** `docs/superpowers/specs/2026-12-12-complocker-v1-schema-design.md` §5.10. Parts A to C must be complete; Part A's Global Constraints and Part C's additions apply here unchanged.

## Global Constraints

See Parts A and C. In addition:

- **Pinned versions** (checked on crates.io 2026-12-12): `axum = "=0.8.9"`; dev-dependencies `tower = { version = "0.5", features = ["util"] }`, `http-body-util = "0.1"`.
- **No OpenAPI crate.** `aide` 0.15.1 depends on `schemars` 0.9 and this project uses 1.2; `utoipa` would need a second derive on every type. The document is assembled by one function from the tool table. Do not add either crate.
- **Loopback only.** The listener refuses any address that is not loopback. No TLS, no accounts, no remote access.
- **Routes are generated.** No route is written by hand except `/v1/openapi.json`.
- **Features.** `rest` is off by default and native only (`compile_error!` on `wasm32`). `complocker::server` compiles when either `mcp` or `rest` is on.
- **Names.** The command-line crate is `complocker-cli`. No tool, route, parameter or reply key is abbreviated.

## Review Focus

1. **A tool is added and REST or the document silently lacks it.** Task 22, `every_tool_has_exactly_one_route`; Task 23, `document_lists_every_tool_once`.
2. **REST behaves differently from MCP or the library for the same input.** Task 24, `three_ways_give_the_same_results`.
3. **A web page calls the REST server.** Task 22, `rest_sits_behind_the_same_checks`.
4. **The owner turns writes off and REST still writes.** Task 22, `switches_apply_to_rest`.

## File structure

```
crates/complocker/
  src/rest.rs                         feature `rest`: routes from the tool table, status codes, OpenAPI
  src/contract.rs dispatcher.rs server.rs   (modify)
  src/lib.rs                          (modify: crate documentation with three examples)
  tests/rest.rs tests/openapi.rs tests/three_ways.rs
crates/complocker-cli/
  src/main.rs                         (modify: add `serve`, `call`)
  tests/serve_and_call.rs
CHANGELOG.md
```

---

### Task 22: REST routes over the dispatcher

**Files:**
- Create: `crates/complocker/src/rest.rs`
- Modify: `crates/complocker/src/contract.rs` (a `route` on each tool), `src/dispatcher.rs` (`ToolReply::internal`), `src/server.rs` (mount `/v1`), `Cargo.toml` (feature `rest`)
- Test: `crates/complocker/tests/rest.rs`

**Interfaces:**
- Consumes: `TOOLS`, `Dispatcher`, `SharedDispatcher`, `ServerOptions`, `guard`, `Caller`.
- Produces:

```rust
// contract.rs
pub enum Route { Get, Post }                          // ToolSpec gains `pub route: Route`
// dispatcher.rs
pub struct ToolReply { pub is_error: bool, pub internal: bool, pub body: serde_json::Value }
//   internal is true only for Error::Database and Error::Migration
// rest.rs
pub fn routes(dispatcher: SharedDispatcher, started_at: i64) -> axum::Router;   // nested at /v1 by server::router
pub fn status_for(reply: &ToolReply) -> u16;
```

Behaviour fixed here:
- `Route::Get` for exactly five tools: `describe_schema`, `describe_fields`, `get_settings`, `get_record`, `list_unverified`. Every other tool is `Route::Post`.
- The router is built by looping over `TOOLS`: one route `/v1/<name>` with the tool's method. The other method on that path answers 405 with an `Allow` header.
- `GET`: the query string becomes the arguments object. A value is converted to an integer or boolean when the tool's input schema gives that type for the property, looking through a nullable schema (`["integer", "null"]` or an `anyOf` with `null`); otherwise it stays a string.
- `POST`: the body must be `application/json` (else 415) and at most 8 MiB (else 413). The body is the arguments object.
- The caller is `Caller { kind: Rest, name: "rest:<client>", started_at }`. `<client>` is the `X-Client-Name` header reduced to its first 64 characters of letters, digits, `.`, `_` and `-`, or `unknown`.
- All three kinds of switch are enforced by the dispatcher from the caller's kind (Part C Task 15): `rest.enabled` for this adapter, and the shared `remote.writes` and `remote.tool.<name>`. `GET /v1/openapi.json` is not a tool, so the route checks `rest.enabled` itself.
- The dispatcher call runs on a blocking thread (`tokio::task::spawn_blocking`).
- The response body is `ToolReply::body`, unchanged. `status_for`:

| Reply | Status |
|---|---|
| `is_error` false, including a batch in which some or all records were rejected | 200 |
| `internal` | 500 |
| first problem `tool_disabled` | 403 |
| first problem `not_found` | 404 |
| first problem `stale_revision`, `locator_conflict`, `possible_duplicate`, `property_ambiguous` | 409 |
| any other problem code | 422 |

- A body that is not JSON, or not an object, answers 400 with `{"problems": [{"code": "invalid_value", "path": "", ...}]}`. An unknown `/v1` path answers 404 with code `not_found` at path `tool`. A refused request (token missing or wrong: 401; `Host` or `Origin` refused: 403) answers `{"problems": [{"code": "unauthorized", "path": "", "message": "...", "hint": "Send the bearer token from the same machine."}]}`, and a database failure answers 500 with code `internal`. Every failure, before or after a tool runs, has that one body shape. The MCP adapter uses the same two codes.

- [x] **Step 1: Write the failing tests** (requests go straight to the router with `tower::ServiceExt::oneshot`; no socket)

```rust
#[test] fn every_tool_has_exactly_one_route() {
    // For each of the 20 TOOLS: its method on /v1/<name> is neither 404 nor 405; the other method is 405 with Allow.
    // The GET tools are exactly describe_schema, describe_fields, get_settings, get_record, list_unverified.
    // /v1/verify_record -> 404, code not_found, path "tool".
}
#[test] fn get_reads_query_parameters() {
    // GET /v1/describe_fields?kind=sale -> 200, body.kind "sale", a field with path "close_price"
    // GET /v1/describe_fields?kind=nonsense -> 422, problems[0] code invalid_value, path "kind"
    // GET /v1/list_unverified?limit=5 -> 200 (limit read as the integer 5, not "5")
}
#[test] fn post_writes_a_batch_as_a_rest_actor() {
    // X-Client-Name: script-a. POST register_source_document {file_name "comps.pdf", source_kind "broker", source_name "Example Brokerage"}
    // -> 200; POST upsert_property {address "500 Main St, Springfield, IL 62701"} -> 200;
    // POST record_sales {records:[{property_id, source, currency "USD", close_price "12500000.00", close_date "2025-03-14"}]}
    // -> 200, results[0].status "created". The sale row: review_status 'unverified'; created_by is an actor of kind 'rest'
    // named "rest:script-a". Without the header the actor is "rest:unknown".
}
#[test] fn a_batch_with_a_bad_record_is_still_200() {
    // two sales, the second with close_price "12,500,000" -> 200; results[0].status "created";
    // results[1].status "rejected", problems[0] code invalid_value, path "records[1].close_price"
}
#[test] fn problems_map_to_status_codes() {
    // body "{not json" -> 400, code invalid_value, path ""          Content-Type text/plain -> 415
    // GET get_record?kind=sale&id=<unknown uuid> -> 404 not_found   update_record with revision 1 after an update -> 409 stale_revision
    // POST upsert_property {"condition":"C3", ...} -> 422 not_a_fact at "condition"
    // POST find_property {} -> 422 missing_required at ""           a 9 MiB body -> 413
}
#[test] fn rest_sits_behind_the_same_checks() {
    // GET /v1/describe_schema: no Authorization -> 401; wrong token -> 401; Host "example.com" -> 403;
    // Origin "https://example.com" -> 403; Origin "http://localhost:<port>" -> 200; no Origin -> 200
}
#[test] fn switches_apply_to_rest() {
    // rest.enabled false -> GET /v1/describe_schema 403 tool_disabled, while the dispatcher still answers an MCP-style call
    // mcp.enabled false alone does not stop REST. rest.enabled true, remote.writes false -> POST /v1/record_sales 403; GET /v1/describe_schema 200
    // remote.tool.search_records false -> POST /v1/search_records 403 tool_disabled
}
```

- [x] **Step 2: Run to verify failure** — `cargo test -p complocker --features rest --test rest`
- [x] **Step 3: Implement `rest.rs`; add `Route` to every entry of `TOOLS`; mount `/v1` in `server::router`**
- [x] **Step 4: Run tests** — expected: 7 pass. Regenerate the contract snapshot (it now records each route) and raise nothing: the contract is still 1.0 until first release.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker/`. Message: `feat: add REST routes over the dispatcher`

---

### Task 23: The OpenAPI document

**Files:**
- Modify: `crates/complocker/src/rest.rs`, `src/contract.rs`
- Test: `crates/complocker/tests/openapi.rs`

**Interfaces:**
- Consumes: `TOOLS`, `CONTRACT_VERSION`, the typed argument and reply structs.
- Produces:

```rust
// contract.rs — ToolSpec gains the generator-taking form; input_schema and reply_schema are built on it
pub(crate) describe: fn(&mut schemars::SchemaGenerator) -> (schemars::Schema, schemars::Schema),   // (arguments, reply); not public, so `schemars` types stay out of the public API
// rest.rs
pub fn openapi(tools: &[ToolSpec]) -> serde_json::Value;       // also served at GET /v1/openapi.json
```

Behaviour fixed here:
- Before writing code, read `https://docs.rs/schemars/1.2.3` for the generator settings that choose the JSON Schema 2020-12 dialect and the path shared definitions are written under. Use one shared serialization generator for replies and components, reusing the standalone deserialization schemas for requests because the generator fixes the contract at creation. Place definitions under `#/components/schemas/`. If the setting does not exist, move `$defs` and rewrite the `$ref` strings in `openapi`, and note that in `rest.rs`.
- The document: `openapi: "3.1.0"`; `info.title: "CompLocker"`; `info.version: CONTRACT_VERSION`; `info.description` contains `data_dictionary::NOTICE`; no `servers` entry (the caller knows the port).
- One path per tool, `/v1/<name>`, with the tool's method: `operationId` is the tool name, `summary` is the tool description, and `x-writes` is the tool's `writes` flag.
- A `Post` operation has `requestBody.content["application/json"].schema`. A `Get` operation has one `in: query` parameter per property of the arguments schema, `required` as the schema says.
- Every operation has a `200` response with the reply schema and a `default` response referring to `#/components/schemas/Problems` (`{"problems": [Problem]}`), and `security: [{"bearerAuth": []}]`. `components.securitySchemes.bearerAuth` is `{"type": "http", "scheme": "bearer"}`.
- `GET /v1/openapi.json` sits behind the same checks and `rest.enabled`. It is the only `/v1` path that is not a tool.

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn document_lists_every_tool_once() {
    // openapi == "3.1.0"; info.version == "1.0"; paths has 20 keys; each /v1/<name> has exactly one method key, equal to
    // the tool's route; the set of operationIds equals the set of TOOLS names; x-writes is true for 12 operations
}
#[test] fn request_schemas_are_the_tool_schemas() {
    // record_sales: the request schema with every $ref inlined equals input_schema() with every $ref inlined;
    // its records.items.properties.close_price has a description. The same check for record_leases and find_property.
}
#[test] fn get_operations_declare_query_parameters() {
    // describe_fields: one parameter {name "kind", in "query", required true}; get_record: "kind" and "id", both required;
    // describe_schema: no parameters
}
#[test] fn every_reference_resolves() { /* every "$ref" in the document starts with "#/components/schemas/" and names an existing schema */ }
#[test] fn errors_and_security_are_declared() {
    // every operation: security [{"bearerAuth": []}]; responses.default refers to Problems;
    // components.schemas.Problem has properties code, path, message, expected, received, hint
}
#[test] fn document_is_served_at_a_stable_path() {
    // GET /v1/openapi.json with the token -> 200, Content-Type application/json, body == openapi(TOOLS);
    // without the token -> 401; with rest.enabled false -> 403
}
```

- [x] **Step 2: Run to verify failure** — `cargo test -p complocker --features rest --test openapi`
- [x] **Step 3: Implement `openapi` and the route**
- [x] **Step 4: Run tests** — expected: 6 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker/src/ crates/complocker/tests/openapi.rs`. Message: `feat: generate OpenAPI document from the tool table`

---

### Task 24: `serve`, `call`, the three-way test and the documented examples

**Files:**
- Modify: `crates/complocker-cli/src/main.rs`, `Cargo.toml` (features `mcp` and `rest` of `complocker`)
- Modify: `crates/complocker/src/lib.rs` (crate documentation), `crates/complocker-core/src/input/` (constructors below)
- Create: `CHANGELOG.md`
- Test: `crates/complocker/tests/three_ways.rs`, `crates/complocker-cli/tests/serve_and_call.rs`; doctests in `lib.rs`

**Interfaces:**
- Consumes: everything above.
- Produces:

| Command | Does |
|---|---|
| `complocker serve --address <loopback address:port> [--token <token>]` | One listener with `/mcp` and `/v1`. The token comes from `--token` or the `COMPLOCKER_TOKEN` environment variable; with neither, exit code 2. A non-loopback address exits with code 2. |
| `complocker call <tool> [--arguments <json>]` | One dispatcher call with no server. Arguments come from `--arguments` or standard input. Prints the reply JSON. Exit code 0, or 1 when the reply is an error. Runs as an actor of kind `import` named `cli`. No transport switch applies to it; the shared `remote.writes` and `remote.tool.<name>` switches do. |

Constructors, so that typed callers do not go through JSON (core `input/`, re-exported):

```rust
impl std::str::FromStr for Money;      impl std::str::FromStr for Currency;
impl std::str::FromStr for PartialDate; impl std::str::FromStr for Id;            // Err = Problem
impl SourceReference { pub fn record(source_record_id: Id) -> SourceReference; }
impl NewDocument { pub fn new(file_name: &str, source_kind: &str, source_name: &str) -> NewDocument; }
impl PropertyInput { pub fn at_address(unparsed_address: &str) -> PropertyInput; }
// Each evidence struct has `new` taking exactly its required fields; every other field starts None or empty:
//   NewSale, NewLease, NewListing(+ offering_type, standard_status), NewOperatingStatement(+ period_end_date, period_months, basis):
//       (property_id, source, currency, ...)
//   NewRentObservation::new(property_id, source, currency, observed_date, unit_type, rate: RangeRate, rate_type)
//   NewTransfer::new(property_id, source, instrument_type)                 NewAssessment::new(source, currency, tax_year) plus property_id or parcel_id set after
//   ObservationInput::new(property_id, source, as_of_date, method)
// A test asserts, for each struct, that serializing `new(...)` and validating it reports no `missing_required`.
// `Problem` implements `Display` and `std::error::Error`, so `?` works on the parse calls.
// `UpsertProperty` and its `create` live in the facade crate (`contract.rs`), where the type is defined.
```

Crate documentation in `lib.rs`: what the crate is, the features table, the versioning policy from spec §5.10, and three examples that compile and run as doctests. The first, in full:

```rust
//! ```
//! use complocker::{Locker, NewDocument, NewSale, PropertyInput, UpsertProperty, SourceReference,
//!                  BatchOptions, SearchQuery, Kind, ItemStatus};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut locker = Locker::open_in_memory()?;
//! let document = locker.register_source_document(
//!     &NewDocument::new("comps.pdf", "broker", "Example Brokerage"), false)?;
//! let property = locker.upsert_property(
//!     &UpsertProperty::create(PropertyInput::at_address("500 Main St, Springfield, IL 62701")))?;
//!
//! let mut sale = NewSale::new(property.property_id.ok_or("missing property")?, SourceReference::record(document.source_record_id.ok_or("missing source")?), "USD".parse()?);
//! sale.close_price = Some("12500000.00".parse()?);
//! sale.close_date = Some("2025-03-14".parse()?);
//! let reply = locker.record_sales(&[sale], &BatchOptions::default())?;
//! assert_eq!(reply.results[0].status, ItemStatus::Created);
//!
//! let mut query = SearchQuery::default();
//! query.kind = Some(Kind::Sale);          // limit is None, which means the default of 25
//! assert_eq!(locker.search_records(&query)?.count, 1);
//! # Ok(()) }
//! ```
```

The second example records a sale that breaks a `check()` rule (a `price_basis` of `allocated` with no portfolio) and asserts `reply.results[0].status == ItemStatus::Rejected` and `reply.results[0].problems[0].path == "records[0].portfolio"`. The third lists unverified records (count 1), calls `verify_record`, and lists again (count 0).

`CHANGELOG.md` starts with one entry, `0.1.0`, listing the public surface: the `complocker` crate, contract `1.0`, the 20 tools, the `mcp` and `rest` features.

- [x] **Step 1: Write the failing tests**

```rust
// three_ways.rs (features mcp and rest) — three fresh in-memory lockers: A is called through Locker methods,
// B through Dispatcher::call, C through the REST router with oneshot.
#[test] fn three_ways_give_the_same_results() {
    // The same eight calls on each, in order:
    //   register_source_document {file_name "comps.pdf", source_kind "broker", source_name "Example Brokerage",
    //                             sha256 "ab12" repeated to 64 characters}
    //   upsert_property {address "500 Main St, Springfield, IL 62701"}
    //   record_sales [{currency "USD", close_price "12500000.00", close_date "2025-03-14"}]      -> created
    //   record_sales [{currency "USD", close_price "9000000.00", close_date "2025-03-14", price_basis "allocated"}]
    //                                                              -> rejected: a check() rule every path can express (no portfolio)
    //   find_property {address "500 Main Street, Springfield IL"}                                -> 1 candidate, reason "address"
    //   search_records {kind "sale"}                                                             -> count 1
    //   get_record {kind "sale", id}                                                             -> close_price "12500000.00"
    //   describe_fields {kind "sale"}
    // Serialize A's typed replies to JSON. In all three sets, replace each distinct UUID by "<id 1>", "<id 2>", ... in
    // order of first appearance and drop keys ending in "_at". The three sets are then equal, value for value.
    // The rejected call: results[0].status "rejected" and results[0].problems[0] == {code "missing_required",
    // path "records[0].portfolio"} in all three; is_error false; REST status 200.
    // Malformed money cannot be built as a typed NewSale, so it is checked on B and C only: close_price "12,500,000"
    // -> results[0].problems[0] == {code "invalid_value", path "records[0].close_price"}, identical in both.
}
#[test] fn every_tool_answers_identically_to_empty_arguments() {
    // For each of the 20 tools: Dispatcher::call(name, {}) on B and the tool's route with no arguments on C give the
    // same body, and status_for(B's reply) equals C's status. POST routes are sent `{}` with Content-Type application/json. (describe_schema -> 200; record_sales -> 422 missing_required at "records")
}
// serve_and_call.rs — spawn the built binary on a temporary database
#[test] fn call_runs_one_tool() {
    // `complocker call describe_fields --arguments '{"kind":"sale"}'` -> exit 0, stdout JSON with kind "sale"
    // `echo '{"kind":"nonsense"}' | complocker call describe_fields` -> exit 1, problems[0].code "invalid_value"
    // `complocker call verify_record` -> exit 1, code "not_found", path "tool"
}
#[test] fn serve_exposes_both_interfaces_on_one_port() {
    // `complocker serve --address 127.0.0.1:0 --token t` (the bound port is printed on stderr):
    // GET /v1/describe_schema with the token -> 200, contract_version "1.0"; GET /v1/openapi.json -> 200;
    // an MCP initialize POST to /mcp with the token -> 200
}
#[test] fn serve_refuses_unsafe_starts() { /* --address 0.0.0.0:7878 -> exit 2; no --token and no COMPLOCKER_TOKEN -> exit 2 */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Add the constructors; implement `serve` and `call`; write the crate documentation and `CHANGELOG.md`**
- [x] **Step 4: Run tests** — expected: 5 pass, and `cargo test --doc -p complocker`: 3 pass. Then the feature matrix, each of which must succeed: `cargo check -p complocker`; `--features mcp`; `--features rest`; `--all-features`; `cargo check -p complocker --target wasm32-unknown-unknown`. Then `cargo doc -p complocker --no-deps --all-features` with `RUSTDOCFLAGS="-D missing_docs"`, and `cargo test --workspace --all-features`.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker/ crates/complocker-core/src/input/ crates/complocker-cli/ CHANGELOG.md`. Message: `feat: add serve and call commands and documented examples`

---

## Self-review notes

- **Spec §5.10 coverage:** REST routes, status codes, attribution, settings → Task 22. OpenAPI → Task 23. One listener, `call`, three-way contract test, documented examples, feature matrix, changelog → Task 24. The library facade, typed methods, tool contract, contract version and snapshot → Part B Task 14 and Part C Tasks 15–20.
- **Not verified while writing this plan:** that the `rmcp` streamable HTTP service nests in an `axum` 0.8 router (Part C Task 20 confirms it first); the `schemars` 1.2 setting for the definitions path (Task 23 confirms it first, with a stated fallback); `axum`'s behaviour for a wrong method on a path (the test in Task 22 fixes the required answer either way).
- **Left for a later plan:** a client library generated from the OpenAPI document; an adapter for any other JSON-RPC plugin protocol; a sandboxed WebAssembly component build.
