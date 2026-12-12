# CompLocker v1 Implementation Plan — Part C: MCP server and end-to-end test

> Checked checkpoints record the file list and suggested message. All commits are deferred until owner approval.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An MCP server through which an AI agent holding a PDF or CSV can discover the schema, register the document, match properties, write comps in batches, and correct its own mapping errors.

**Architecture:** The public `complocker` crate (started in Part B Task 14) gets one typed `Locker` method per tool. A transport-independent `Dispatcher` in the same crate turns a tool name and JSON arguments into that method call and a JSON reply. Neither the dispatcher nor any adapter holds a rule: caller-dependent rules live in the `Locker` methods, and validation, ids, duplicates and logging in `complocker-store` (Part B). Tool input schemas are generated from the typed inputs in `complocker-core` (Part A), so what discovery advertises is what the store accepts. A thin `rmcp` adapter, behind the crate's `mcp` feature, exposes the dispatcher over stdio and loopback HTTP. Part D adds REST over the same dispatcher.

**Tech Stack:** Parts A and B plus `rmcp` 3.13.0, `axum` 0.8.9, `tokio` 1.54, `anyhow` 1. Test-only: `pdf-extract` 0.12, `csv` 1.

**Spec:** `docs/superpowers/specs/2026-12-12-complocker-v1-schema-design.md` §5.6. Parts A and B must be complete; Part A's Global Constraints apply here unchanged.

## Global Constraints

See Part A. In addition:

- **Pinned versions** (checked on crates.io 2026-12-12): `rmcp = "=3.13.0"` (features `server`, `macros`, `transport-io`, `transport-streamable-http-server`), `axum = "=0.8.9"`, `tokio = "1.54"`, `anyhow = "1"`, all optional and enabled by the `mcp` feature; dev-dependencies `pdf-extract = "0.12"` and `csv = "1"` (confirm both on crates.io before pinning).
- **Do not guess `rmcp` API names.** Before writing code that uses `rmcp`, read `https://docs.rs/rmcp/3.13.0` for the server handler trait, how tools are listed and called, the stdio transport, how the client's name from `initialize` is read, and how the streamable HTTP server is mounted. Use what the documentation shows.
- **Native only.** The `mcp` feature is never built for `wasm32-unknown-unknown`; enabling it there is a `compile_error!`. The typed methods, the tool table and the dispatcher have no feature gate and do build for it.
- **Typed method first.** Every tool is a `Locker` method with the tool's name, typed arguments and a typed reply. The dispatcher arm for a tool only deserializes the arguments, calls the method and serializes the reply. A rule found in a dispatcher arm or an adapter is a defect.
- **Switches apply to remote callers only.** The dispatcher checks settings; a direct `Locker` call does not.
- **Every MCP write** runs under an actor of kind `mcp` named `mcp:<client name>` (or `mcp:unknown`), lands `unverified`, and cites a registered `source_record_id`.
- **No tool marks a record verified.** An agent can change a verified record only with its `revision` and `reset_review: true`, which returns it to unverified.
- **Settings are read on every request** from `local_metadata`. Transport switches: `mcp.enabled` for callers of kind `mcp`, `rest.enabled` for kind `rest` (Part D). Shared switches, applied to every dispatched call whatever the transport: `remote.writes` and `remote.tool.<name>`. A missing key means on. None of them applies to a direct `Locker` call.
- **Trust boundary.** Everything behind the bearer token is one trust level. A client name is attribution, not authentication: any holder of the token can claim any name. The ownership rule for retraction keeps well-behaved clients apart; it is not a defence against a hostile one.
- **Tool names** are exactly those in spec §5.6: `describe_schema`, `describe_fields`, `map_source_fields`, `get_settings`, `register_source_document`, `find_property`, `upsert_property`, `record_observation`, `record_sales`, `record_leases`, `record_listings`, `record_rent_observations`, `record_operating_statements`, `record_transfers`, `record_assessments`, `get_record`, `search_records`, `update_record`, `retract_record`, `list_unverified`.
- **Error shape** is exactly `{code, path, message, expected, received, hint}` with `code` in snake_case.
- **No candidate is accepted automatically.** Creating a property while any candidate exists requires `confirm_new: true`.
- **Document bytes are not stored.** Only name, media type, hash, byte length, date and per-record locators.
- **Dictionary wording.** Tool descriptions and replies mention the RESO Data Dictionary only through `data_dictionary::NOTICE` and the short form "Corresponds to the RESO Data Dictionary field `X`." No tool, argument or reply key contains "reso" except the data labels `"standard": "reso_data_dictionary"` and identifier schemes.

## Review Focus

1. **The server is switched off mid-session.** The next call fails with `tool_disabled`; earlier writes stay (Task 15, `settings_are_rechecked_on_every_call`).
2. **An agent creates a property that already exists.** It gets the candidates back instead of a new row (Task 16, `create_with_candidates_requires_confirm_new`).
3. **A batch where some records are wrong.** The good ones are written and each bad one says which field to fix (Task 17, `mixed_batch_reports_per_record`).
4. **What discovery advertises is not what the store accepts.** Every advertised example must be writable and readable back (Task 19, `every_advertised_example_writes_and_reads_back`).
5. **A web page calls the loopback HTTP server.** Rejected without the token or from a foreign origin (Task 20, `http_checks_token_host_and_origin`).
6. **An agent ingests a messy local export.** Local headings map through the dictionary's synonyms, `ClosePrice` on a lease row lands as rent, opinion values are refused, and every count in the run is accounted for (Task 19A, `map_source_fields_maps_simulated_mls_export_headers`; Task 21, `end_to_end_ingests_simulated_mls_export`).

## File structure

```
crates/complocker/                      (the public library; lib.rs, locker.rs, error.rs exist from Part B Task 14)
  src/contract.rs dispatcher.rs       tool table, typed argument and reply structs; JSON dispatch
  src/tools/{discovery,property,record,maintain}.rs   the typed Locker methods, one per tool
  src/mcp.rs src/server.rs            feature `mcp`: rmcp adapter; loopback listener and request checks
  contract/v1.json                    generated snapshot of the tool table and schemas
  tests/                               one file per task
crates/complocker-cli/
  src/main.rs                          (modify: add `mcp`, `settings`)
  tests/end_to_end_agent.rs tests/support/{client,pdf_fixture}.rs
  tests/fixtures/sale_comparables.pdf sale_comparables.golden.txt lease_comparables.csv
  tests/support/mls_fixture.rs         the simulated export's rows and its regenerate test
fixtures/mls/                           shared by both crates' tests
  residential-export.csv              committed, fully synthetic, 25 rows
  residential-export.expected-mapping.json   golden reply of map_source_fields for its header row (Task 19A)
```

---

### Task 15: Dispatcher, settings and discovery tools

**Files:**
- Create: `crates/complocker/src/contract.rs`, `src/dispatcher.rs`, `src/tools/discovery.rs`
- Modify: `crates/complocker/src/lib.rs`
- Test: `crates/complocker/tests/discovery.rs`

**Interfaces:**
- Consumes: `Locker`, `Caller`, `Error` (Part B Task 14), `Catalog`, `Kind`, `Problem`.
- Produces:

```rust
pub const CONTRACT_VERSION: &str = "1.0";
pub struct ToolSpec { pub name: &'static str, pub description: &'static str, pub writes: bool,
                      pub input_schema: fn() -> serde_json::Value,
                      pub reply_schema: fn() -> serde_json::Value }   // both generated from the typed structs
pub const TOOLS: &[ToolSpec];                                  // the 20 tools, in spec order (map_source_fields is registered in Task 19A)
pub struct ToolReply { pub is_error: bool, pub body: serde_json::Value }
// Caller { kind, name, started_at } is from Part B Task 14. An adapter builds one per session or request:
// MCP -> (Mcp, "mcp:<client name or unknown>"), REST -> (Rest, "rest:<client>"), `complocker call` -> (Import, "cli").
pub struct Dispatcher { /* Locker */ }
impl Dispatcher {
    pub fn new(locker: Locker) -> Dispatcher;
    pub fn call(&mut self, caller: &Caller, tool: &str, arguments: &serde_json::Value) -> ToolReply;   // sets the caller on the Locker, then dispatches
    pub fn locker(&mut self) -> &mut Locker;
}
pub struct BatchArguments<T> { pub records: Vec<T>, pub dry_run: Option<bool>, pub atomic: Option<bool>,
                          pub on_duplicate: Option<OnDuplicate> }   // JsonSchema; the input schema of each record tool
```

The typed methods. Each later task implements its rows together with the tool; argument and reply structs live in `contract.rs`, derive `Serialize`, `Deserialize` and `JsonSchema`, and are `#[non_exhaustive]`.

| Tool and method | Signature on `Locker` | Task |
|---|---|---|
| `describe_schema` | `(&self) -> SchemaDescription` | 15 |
| `describe_fields` | `(&self, kind: Kind) -> FieldCatalog` | 15 |
| `get_settings` | `(&mut self) -> Result<Settings, Error>` | 15 |
| `map_source_fields` | `(&self, request: &SourceFieldsRequest) -> Result<SourceFieldMap, Error>` | 19A |
| `register_source_document` | `(&mut self, document: &NewDocument, dry_run: bool) -> Result<DocumentRegistered, Error>` | 16 |
| `find_property` | `(&mut self, query: &PropertyQuery) -> Result<PropertyCandidates, Error>` | 16 |
| `upsert_property` | `(&mut self, request: &UpsertProperty) -> Result<PropertyUpserted, Error>` | 16 |
| `record_observation` | `(&mut self, observation: &ObservationInput, dry_run: bool) -> Result<ObservationRecorded, Error>` | 16 |
| `record_sales` and the six other `record_*` | `(&mut self, records: &[NewSale], options: &BatchOptions) -> Result<BatchReply, Error>`, with that kind's input struct | 17, 18 |
| `get_record` | `(&mut self, kind: Kind, id: &Id) -> Result<RecordView, Error>` | 19 |
| `search_records`, `list_unverified` | from Part B Task 14 | 19 |
| `update_record` | `(&mut self, request: &UpdateRecord) -> Result<RecordUpdated, Error>` | 19 |
| `retract_record` | `(&mut self, kind: Kind, id: &Id) -> Result<RecordRetracted, Error>` | 19 |

- `BatchReply { results: Vec<ItemResult>, summary: BatchSummary, next: String }`. A rejected record is a result, not an `Err`; `Err(Error::Problems)` is for a call that could not run at all.
- `RecordView { kind, id, revision, review_status, observation_id, derived, #[serde(flatten)] record: serde_json::Value }`, so the JSON is flat (the record's fields beside the read-only keys, as in Part B Task 11), with `pub fn parse<T: Input>(&self) -> Result<T, Error>` for callers who want the typed struct back.
- `Locker::record_json(&mut self, kind: Kind, records: &[serde_json::Value], options: &BatchOptions) -> Result<BatchReply, Error>` is the entry the dispatcher uses, so a record that is not valid JSON for its struct still gets per-field problems. The typed `record_*` methods and `record_json` end in the same store function.

Behaviour fixed here:
- Input schemas are generated for deserialization and reply schemas for serialization (`schemars` has a setting for each; confirm its name on docs.rs).
- Each tool's `input_schema` is generated with `schemars` from its argument type; record tools use `BatchArguments<NewSale>` and so on, so the schema an MCP client sees is the Part A struct.
- `call` reads settings first. The caller's transport switch set to `"false"` (`mcp.enabled` for kind `mcp`, `rest.enabled` for kind `rest`, none for other kinds), a write tool while `remote.writes = "false"`, or `remote.tool.<name> = "false"` returns `is_error: true` with `{"problems": [{"code": "tool_disabled", "path": "", "message": "...", "hint": "The owner can turn this on in settings."}]}`. An unknown tool name returns `not_found` at path `tool`.
- A malformed call (arguments not an object, `records` not an array) returns `invalid_value` at the offending path. Arguments are otherwise validated by the store, not by the dispatcher.
- `describe_schema` returns `{"contract_version": CONTRACT_VERSION, "available_tools": [<names switched on for this caller>], "facts_only": "<one paragraph: this database stores sourced facts; ratings, opinions and adjustments are refused with not_a_fact; attributes must be registered>", "workflow": ["describe_fields", "register_source_document", "find_property", "upsert_property", "record*", "list_unverified"], "kinds": [{"kind", "description", "write_tool", "relates_to"}], "value_formats": {"money", "area", "date", "rate"}, "naming": <data_dictionary::NOTICE>, "locators": "Give every record its own stable locator, such as 'p. 3 #2' or 'row 17'. The same locator sent again is treated as the same record."}`.
- `describe_fields` takes `{"kind"}` and returns `{"kind", "fields": [FieldDocumentation...], "attributes": [...], "features": [...], "example": <Catalog::example>, "schema": <Catalog::schema>}`. An unknown kind returns `invalid_value` at `kind` with the kinds as `expected`. Each field carries `data_dictionary_field` and `fit` where it has a data-dictionary counterpart, and a lookup field lists `values` as `{value, dictionary_value}`.
- `get_settings` returns `Settings { mcp_enabled, rest_enabled, writes, tools }`, on the wire `{"mcp_enabled", "rest_enabled", "writes", "tools": {"<name>": bool}}`. `Locker::set_setting` accepts exactly the keys `mcp.enabled`, `rest.enabled`, `remote.writes` and `remote.tool.<name>` for a name in `TOOLS`; anything else is `invalid_value`.

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn typed_method_and_dispatcher_agree() {
    // Locker::describe_fields(Kind::Sale) serialized == Dispatcher::call(describe_fields, {"kind":"sale"}).body
    // describe_schema: contract_version "1.0"; available_tools lists the tools registered so far, and omits describe_fields after
    // remote.tool.describe_fields is set false, while Locker::describe_fields still works
}
#[test] fn tool_table_matches_the_spec() {
    // the registered names are in spec order and none contains "verify" or "reso". (Task 19A, which registers the last
    // tool, asserts the full table: 20 names, 12 with writes == true.)
    // (register, upsert, record_observation, 7 record*, update, retract)
}
#[test] fn record_tool_schema_is_the_core_struct() {
    // input_schema of record_leases: records.items has properties rent {amount, basis, period} and
    // tenant_improvement_allowance {amount, basis} with no period; close_price in record_sales has a description
}
#[test] fn describe_schema_lists_kinds_and_the_facts_rule() { /* facts_only contains "not_a_fact"; sale -> record_sales; lease -> record_leases */ }
#[test] fn describe_fields_documents_nested_fields() {
    // kind sale: field "close_price" type "money", source_labels contains "Sale Price"
    // kind lease: fields include "terms[].escalation_percent"; kind observation: "structures[].building_area_total"
}
#[test] fn describe_fields_unknown_kind_lists_valid_kinds() { /* invalid_value at "kind", expected contains "rent_observation" */ }
#[test] fn settings_are_rechecked_on_every_call() {
    // describe_schema ok; set mcp.enabled false -> tool_disabled; back on; remote.writes false -> register_source_document
    // tool_disabled while describe_schema works; remote.tool.get_settings false -> get_settings tool_disabled;
    // a caller of kind Rest is stopped by rest.enabled false and not by mcp.enabled false; a caller of kind Import by neither
}
```

- [x] **Step 2: Run to verify failure** — `cargo test -p complocker --test discovery`
- [x] **Step 3: Implement.** Tools not yet built return `not_found` until their task.
- [x] **Step 4: Run tests** — expected: 7 pass. `cargo check -p complocker --target wasm32-unknown-unknown`.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker/ Cargo.toml`. Message: `feat: add tool contract, dispatcher and discovery tools`

---

### Task 16: Source and property tools

**Files:**
- Create: `crates/complocker/src/tools/property.rs`
- Test: `crates/complocker/tests/property.rs`

**Interfaces:**
- Consumes: the store functions `register_document`, `find_property`, `create_property`, `update_property`, `intake_json(Kind::Observation)`, each wrapped by the `Locker` method of this task.
- Produces: tools `register_source_document`, `find_property`, `upsert_property`, `record_observation`.

| Tool | Arguments | Reply |
|---|---|---|
| `register_source_document` | `NewDocument`: `file_name`, `source_kind` (for example `broker`, `public_record`, `mls`, `owner`, `report_file`), `source_name` required; `media_type`, `sha256`, `byte_length`, `document_date`, `reuse`, `distinct`; plus `dry_run` | `{"source_record_id", "status": "created" \| "already_registered" \| "valid"}` |
| `find_property` | any of `address` (`AddressArgument`, an untagged enum `Line(String) | Parts(AddressInput)` that derives `Deserialize` and `JsonSchema`, so the schema shows both forms and nothing rewrites JSON by hand), `parcel`, `identifier`, `latitude`, `longitude`, `name` | `{"candidates": [{"property_id", "reason", "confidence", "distance_meters", "name", "address", "parcel_ids", "summary"}]}`; `reason` is `identifier`, `parcel`, `address`, `address_street_only`, `name` or `nearby` |
| `upsert_property` | `PropertyInput` fields; `property_id` and `revision` to update; `confirm_new`; `dry_run` | `{"property_id", "status": "created" \| "updated" \| "valid", "revision", "address_id", "parcel_ids"}` |
| `record_observation` | `ObservationInput`; `dry_run` | `{"observation_id", "status": "created" \| "skipped_duplicate" \| "valid"}` |

Behaviour fixed here:
- A string `address` becomes `AddressInput { unparsed_address }`.
- `find_property` with no usable hint returns `missing_required` at path `""` with `expected` "address, parcel, identifier, name, or latitude and longitude".
- `upsert_property` without `property_id` runs `find_property` on its own hints. With any candidate, of any reason, and no `confirm_new: true`, it writes nothing and returns `is_error: true` with one `property_ambiguous` problem whose `received` is the candidate list and whose hint is "Pass the property_id of the right candidate to the record tools, or repeat with confirm_new: true if this is a different property. Ask the user when unsure."
- `record_observation` is one record through the Part B batch path with an empty path prefix: its arguments are the observation itself, so a problem path is the field path (`site.lot_size_area.unit`).

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn registering_the_same_document_twice_returns_one_id() { /* sha256 given: created, then already_registered, same id */ }
#[test] fn unhashed_duplicate_document_asks_for_a_decision() { /* same file_name and byte_length, no sha256 -> possible_duplicate at "sha256"; with reuse: true -> already_registered */ }
#[test] fn find_property_needs_a_hint() { /* {} -> missing_required */ }
#[test] fn create_then_find_by_address_parcel_and_name() {
    // upsert {address:"1200 Peachtree St NE, Atlanta, GA 30309", parcel:{jurisdiction_code:"US-GA/13121",
    //   parcel_number:"17-0106-0005-012-3"}, name:"Midtown Tower"} -> created, parcel_ids has 1
    // find {address:"1200 Peachtree Street NE, Atlanta, GA 30309"} -> reason "address", confidence "medium"
    // find {parcel:{..., parcel_number:"17 0106 0005 0123"}} -> "parcel", "high"
    // find {name:"midtown tower"} -> "name", "low"
}
#[test] fn create_with_candidates_requires_confirm_new() {
    // same address again -> property_ambiguous, received[0].property_id == first id; still 1 property
    // with confirm_new: true -> created; 2 properties
}
#[test] fn name_only_and_nearby_only_candidates_also_block_creation() {
    // a different address with the same name -> property_ambiguous, reason "name";
    // a different address 11 m away -> property_ambiguous, reason "nearby", confidence "low"
}
#[test] fn condominium_unit_is_created_under_its_project() { /* parent_property_id + 2 identifiers -> created; the property row has the parent and 2 identifier rows exist (read through `Dispatcher::locker()` in the test; `get_record` arrives in Task 19) */ }
#[test] fn update_with_stale_revision_is_reported() { /* {property_id, revision: 0, name:"X"} -> stale_revision, received 1 */ }
#[test] fn upsert_dry_run_writes_nothing() { /* status "valid"; 0 properties */ }
#[test] fn record_observation_is_idempotent_and_detects_conflicts() {
    // locator "p. 2" twice -> created, skipped_duplicate; same locator with another year_built -> locator_conflict
}
#[test] fn writes_are_attributed_to_the_named_client() { /* Caller (Mcp, "mcp:example-agent") -> created_by actor "mcp:example-agent", kind 'mcp' */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement and register the four tools**
- [x] **Step 4: Run tests** — expected: 11 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker/src/ crates/complocker/tests/property.rs`. Message: `feat: add MCP source and property tools`

---

### Task 17: `record_sales`

**Files:**
- Create: `crates/complocker/src/tools/record.rs`
- Test: `crates/complocker/tests/record_sales.rs`

**Interfaces:**
- Consumes: `Store::intake_json` through `Locker::record_json` and `Locker::record_sales`; `BatchOptions`, `ItemResult`.
- Produces: tool `record_sales` and `pub(crate) fn record_tool(locker: &mut Locker, kind: Kind, arguments: &serde_json::Value) -> ToolReply` (a call to `Locker::record_json`), which every record tool uses.

Reply: `{"results": [{"index", "client_reference", "status", "id", "revision", "cited", "review_reset", "problems"}], "summary": {"created", "updated", "skipped_duplicate", "valid", "rejected"}, "next": "<one sentence>"}`. `status` is `created`, `updated`, `skipped_duplicate`, `valid` or `rejected`. A batch that ran is never an error reply: `is_error` is `false` whatever the number of rejected records, because each record carries its own result. `is_error` is `true` only when the call itself could not run (malformed arguments, more than the maximum batch, a disabled tool); its problems are then at the top level of the body. `next` reads "Fix the rejected records using each problem's path, expected and hint, then send only those again." when any are rejected, otherwise "Tell the user what was added; records stay unverified until they review them."

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn records_a_sale_as_stated_in_the_document() {
    // {"records":[{"client_reference":"comp 1","property_id":PROPERTY_ID,"source":{"source_record_id":SOURCE_RECORD_ID,"locator":"p. 1 #1"},"currency":"USD",
    //   "close_price":"12500000.00","close_date":"2025-03-14","special_listing_conditions":["Real Estate Owned"],"net_operating_income":"812500.00","capitalization_rate_percent":6.5,
    //   "observation":{"method":"document","structures":[{"kind":"building","building_area_total":{"value":48200,"unit":"square_feet"},"year_built":1987}]},
    //   "parties":[{"name":"Example Bank NA","kind":"organization","role":"seller"}]}]}
    // -> results[0]: status "created", client_reference "comp 1"; summary.created 1
    // DB: close_price 125_000_000_000; net_operating_income 8_125_000_000; capitalization_rate_percent 6.5; special_listing_conditions '["real_estate_owned"]'; unverified;
    //     linked observation with building_area_total 48200 and building_area_total_unit 'square_feet'; 1 party_role 'seller'
}
#[test] fn mixed_batch_reports_per_record() {
    // [0] valid; [1] close_price "8,250,000" and no currency; [2] has "condition":"C3"
    // -> created, rejected, rejected; is_error false; 1 sale row
    // results[1].problems: (invalid_value, "records[1].close_price"), (missing_required, "records[1].currency")
    // results[2].problems: (not_a_fact, "records[2].condition")
}
#[test] fn retrying_a_batch_creates_nothing_new() { /* the first batch twice -> skipped_duplicate, same id, no problems; 1 sale, 1 observation */ }
#[test] fn two_records_with_one_locator_conflict() { /* locators both "p. 3", different prices -> created, rejected with locator_conflict at "records[1].source.locator" */ }
#[test] fn same_sale_from_a_second_document_is_cited() { /* skipped_duplicate, cited true, one possible_duplicate problem whose received is the existing id */ }
#[test] fn update_through_on_duplicate_needs_revision_and_respects_review() {
    // on_duplicate "update" without revision -> missing_required at "records[0].revision"; with revision -> updated;
    // after the owner verifies: update with revision -> invalid_value at "records[0].reset_review"; with reset_review true -> updated, review_reset true
}
#[test] fn dry_run_and_atomic() { /* dry_run -> "valid", 0 rows; atomic mixed batch -> 0 rows, summary.rejected 3 */ }
#[test] fn unknown_references_are_not_found() {
    // random property_id -> (not_found, "records[0].property_id");
    // unregistered source -> (not_found, "records[0].source.source_record_id"), hint mentions register_source_document
}
#[test] fn portfolio_sale_is_recorded() { /* price_basis "allocated" with portfolio {reference} -> created; without portfolio -> missing_required at "records[0].portfolio" */ }
#[test] fn every_record_rejected_is_still_a_completed_batch() { /* is_error false; summary.rejected == records.len(); problems are under results[index].problems */ }
#[test] fn malformed_batch_is_an_error_reply() { /* records not an array -> is_error true, top-level problems[0] invalid_value at "records" */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement `record_tool` and register `record_sales`**
- [x] **Step 4: Run tests** — expected: 11 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker/src/ crates/complocker/tests/record_sales.rs`. Message: `feat: add record_sales MCP tool`

---

### Task 18: The other six record tools

**Files:**
- Modify: `crates/complocker/src/tools/record.rs`, `src/dispatcher.rs`
- Test: `crates/complocker/tests/record_kinds.rs`

**Interfaces:**
- Consumes: `record_tool`.
- Produces: tools `record_leases`, `record_listings`, `record_rent_observations`, `record_operating_statements`, `record_transfers`, `record_assessments`: `record_tool` with the kind, a description and the generated schema.

- [x] **Step 1: Write the failing tests** (a happy path and a kind-specific rejection each)

```rust
#[test] fn lease_stores_suite_rate_area_and_terms() {
    // parties [tenant "Acme Law LLP"]; "space":{"identifier":"1400"}; "leased_area":{"value":12500,"unit":"square_feet"};
    // "rent":{"amount":"38.50","basis":"per_square_foot","period":"year"}; "lease_type":"triple_net"; "commencement_date":"2025-01-01";
    // "term_months":84; "free_rent_months":4; "tenant_improvement_allowance":{"amount":"65.00","basis":"per_square_foot"};
    // "terms":[{"kind":"escalation","from_month":13,"escalation_type":"fixed_percent","escalation_percent":3.0,"interval_months":12}]
    // -> rent 385_000 per_square_foot year; leased_area 12500 with leased_area_unit 'square_feet'; tenant_improvement_allowance 650_000; space_id set; 1 lease_term
}
#[test] fn lease_rate_without_basis_names_the_missing_parts() { /* (unit_required, "records[0].rent.basis") with expected containing "per_square_foot", and (unit_required, "records[0].rent.period") */ }
#[test] fn two_suites_in_one_building_are_two_leases() { /* identical dates and rents, suites 210 and 220 -> created, created */ }
#[test] fn listing_stores_ranges_and_events() { /* asking_rent with a maximum, 2 events -> 2 listing_event rows */ }
#[test] fn listing_needs_offering_type() { /* (missing_required, "records[0].offering_type") */ }
#[test] fn rent_observation_refuses_a_market_rate() { /* rate_type "market" -> invalid_value, expected "asking, effective, contract" */ }
#[test] fn rent_observation_has_no_inline_observation() { /* "observation": {...} -> unknown_field whose hint names record_observation */ }
#[test] fn operating_statement_keeps_projection_apart() { /* basis "pro_forma" net operating income "900000.00" and "actual" net operating income "812500.00", same period -> both created */ }
#[test] fn transfer_stores_recording_reference() { /* warranty_deed, document_number "2025-0045123", consideration "12500000.00" with currency -> consideration 125_000_000_000 */ }
#[test] fn transfer_money_needs_currency() { /* consideration without currency -> (missing_required, "records[0].currency") */ }
#[test] fn assessment_by_parcel_id() { /* parcel_id from upsert_property, tax_year 2025, assessed_total "9800000.00", tax "151900.00" -> created; neither id -> missing_required at "records[0].property_id" */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Register the six tools.** A gap these tests expose is fixed in `complocker-core` (input struct) or `complocker-store`, never in the tool.
- [x] **Step 4: Run tests** — expected: 11 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker/src/ crates/complocker/tests/record_kinds.rs` and any touched core or store files. Message: `feat: add remaining MCP record tools`

---

### Task 19: Read and maintenance tools, and the contract test

**Files:**
- Create: `crates/complocker/src/tools/maintain.rs`
- Test: `crates/complocker/tests/maintain.rs`, `tests/contract.rs`

**Interfaces:**
- Consumes: the store functions `get_record`, `search_records`, `update_record`, `retract_record`, `list_unverified`, each through its `Locker` method.
- Produces: tools `get_record`, `search_records`, `update_record`, `retract_record`, `list_unverified`.

| Tool | Arguments | Reply |
|---|---|---|
| `get_record` | `kind`, `id` | The record in the shape the write tools accept, plus `id`, `revision`, `review_status`, `observation_id`, `derived` |
| `search_records` | The `SearchQuery` fields: `kind`, `property_id`, `standard_status`, `date_from`, `date_to`, `include_undated`, `currency`, `amount_minimum`, `amount_maximum`, `amount_basis`, `amount_period`, `building_area_minimum`, `building_area_maximum`, `land_area_minimum`, `land_area_maximum`, `per_area_unit`, `near` `{latitude, longitude, radius_meters}`, `text`, `exact_state_only`, `limit` (default 25, maximum 100) | `{"records": [...], "count"}` |
| `update_record` | `kind`, `id`, `revision`, `patch`, `reset_review` | `{"id", "revision", "review_reset"}` |
| `retract_record` | `kind`, `id` | `{"id", "status": "retracted"}` |
| `list_unverified` | `source_record_id`, `session` (`"current"`), `limit` | `{"records": [...], "count"}` |

`session: "current"` filters to rows created by this caller's actor at or after `Caller::started_at`. `Locker::list_unverified` resolves it (Part B Task 14); the dispatcher only passes the argument through.

- [x] **Step 1: Write the failing tests**

```rust
// maintain.rs
#[test] fn get_record_returns_the_written_shape_with_derived() {
    // the Task 17 sale: close_price "12500000.00", close_date "2025-03-14", revision 1, review_status "unverified",
    // derived.price_per_building_area {"amount":"259.34","per":"square_feet"}; get_record{kind:"observation", id: observation_id} has structures[0].building_area_total {48200, "square_feet"}
}
#[test] fn lease_reads_back_net_effective_rent() { /* the Task 18 lease without its escalation term: derived.net_effective_rent.amount "36.67" */ }
#[test] fn update_patches_and_bumps_revision() { /* patch {"close_price":"12400000.00"} revision 1 -> revision 2 */ }
#[test] fn update_with_old_revision_is_stale() { /* stale_revision, received 2, hint "Read the record again and reapply the change." */ }
#[test] fn update_of_verified_record_needs_reset_review() { /* invalid_value at "reset_review"; with it -> review_reset true */ }
#[test] fn retract_hides_the_record() { /* get_record -> not_found; search count 0 */ }
#[test] fn cannot_retract_a_verified_record() { /* invalid_value at "id" */ }
#[test] fn list_unverified_by_document_and_by_session() {
    // two documents (2 and 1 records) -> by the first: 2. A second caller, started later, writes 1 record:
    // session "current" from it -> 1; from the first session -> 3
}
#[test] fn amount_search_requires_its_dimensions() { /* amount_minimum without currency -> missing_required at "currency"; lease amounts without amount_basis -> missing_required at "amount_basis" */ }
// contract.rs
#[test] fn every_advertised_example_writes_and_reads_back() {
    // For each kind K with a write tool: take describe_fields{kind: K}.example; put real ids into its reference
    // fields (property_id, source.source_record_id, parcel_id) from a property and document created through the
    // tools; send it through K's write tool via Dispatcher::call -> status "created" with no problems;
    // get_record -> equals the example on every field the example set (inline observation compared through
    // get_record{kind:"observation"}).
}
#[test] fn every_schema_property_appears_in_describe_fields() {
    // For each kind: the set of property paths in the tool's input schema equals the set of FieldDocumentation paths
    // (plus the envelope and batch options).
}
#[test] fn typed_and_json_paths_give_the_same_result() {
    // Two fresh in-memory lockers with the same document and property. Locker A: record_sales(&[the Task 17 sale as NewSale]).
    // Locker B: Dispatcher::call("record_sales", the same sale as JSON). Both: status "created", and get_record is equal
    // field for field once id, source_record_id, property_id and timestamps are removed. The same for one lease.
}
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement and register the five tools**
- [x] **Step 4: Run tests** — expected: 12 pass. 19 tools are registered; Task 19A adds the last and writes the contract snapshot.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker/src/ crates/complocker/tests/`. Message: `feat: add MCP read and maintenance tools`

---

### Task 19A: `map_source_fields`

An agent holding an MLS export or a spreadsheet asks where each column heading goes before it writes anything.

**Files:**
- Modify: `crates/complocker/src/tools/discovery.rs`, `src/dispatcher.rs`
- Create: `fixtures/mls/residential-export.expected-mapping.json`
- Test: `crates/complocker/tests/map_source_fields.rs`

**Interfaces:**
- Consumes: `data_dictionary::resolve_label`, `record_context`, `NOTICE` (Part A Task 4A); `Catalog::fields`.
- Produces: read tool `map_source_fields`.

Arguments: `{"headers": ["ClosePrice", "Sold Price", ...], "record_type": "sale" | "lease" (optional), "property_type": "<the feed's PropertyType value>" (optional)}`. At most 500 headers. `property_type` sets the record type when `record_type` is absent.

Reply: `{"mappings": [{"header", "matches": [{"tool", "kind", "field", "transform", "fit", "when", "data_dictionary_field", "note"}], "not_a_fact": bool, "not_stored": bool, "note"}], "unmatched": [...], "standard": "reso_data_dictionary", "notice": <data_dictionary::NOTICE>}`.
- `field` is the path to use in the write tool (`close_price`, `observation.structures[].living_area`); `tool` is that kind's write tool.
- `transform` says what to do with the value: `money` (decimal string plus the feed's currency), `area` (value plus the feed's unit column), `lookup` (send the feed's value as is; it is normalized), `date`, `count`, `copy`.
- With no record type, a heading whose meaning depends on it returns every match, each with its `when`.
- A heading that resolves to nothing is listed in `unmatched`; it is not an error.

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn dictionary_names_and_synonyms_map_to_fields() {
    // headers ["ClosePrice","Sold Price","LivingArea","BedroomsTotal","BathroomsThreeQuarter","StandardStatus","SubdivisionName","LotSizeArea"]
    // with record_type "sale" -> close_price (tool record_sales, transform "money"), close_price,
    //   observation.structures[].living_area ("area"), observation.structures[].bedrooms_total,
    //   observation.structures[].bathrooms_three_quarter, listing standard_status ("lookup"),
    //   observation.subdivision_name, observation.site.lot_size_area
}
#[test] fn close_price_on_a_lease_maps_to_rent_never_close_price() {
    // record_type "lease": "ClosePrice" -> exactly one match, kind "lease", field "rent"; "ListPrice" -> listing "asking_rent"
    // property_type "Residential Lease" and no record_type -> the same
    // no record type -> two matches for "ClosePrice": (sale, close_price, when "sale") and (lease, rent, when "lease")
}
#[test] fn opinion_and_remark_headings_are_flagged() {
    // "View", "YearBuiltEffective", "BedroomsPossible", "WalkScore", "BuildingClass" -> not_a_fact true, matches empty
    // "PublicRemarks" -> not_stored true, note mentions that source remarks are not stored
}
#[test] fn identifiers_map_to_identifier_schemes() {
    // "ListingKey" -> kind "listing", tool "record_listings", field "identifiers[]", note naming scheme "reso_listing_key";
    // "UniversalParcelId" -> scheme "universal_parcel_id" on the parcel; "UniversalPropertyId" -> scheme "universal_property_id"
}
#[test] fn unknown_headings_are_listed_not_refused() { /* "Agent Hair Color" -> in unmatched; is_error false */ }
#[test] fn map_source_fields_maps_simulated_mls_export_headers() {
    // Reads fixtures/mls/residential-export.expected-mapping.json (below). Calls map_source_fields with its "arguments"
    // (26 headers, no record_type, no property_type) and asserts, after removing "notice" from the live reply:
    //   reply == golden["reply"], exactly: 25 entries in "mappings", unmatched == ["Open House Flag"], standard "reso_data_dictionary"
    //   the reply's "notice" == data_dictionary::NOTICE; is_error false
    // Spot assertions, so a golden edit cannot hide a regression:
    //   "Sold Price" -> 1 match (record_sales, close_price, when "sale"); "SqFt" -> observation.structures[].living_area, the same as "LivingArea"
    //   "Baths Full" -> bathrooms_full; "Lot Acres" -> observation.site.lot_size_area; "DOM" -> days_on_market
    //   "ClosePrice", "CloseDate" and "ListPrice" -> 2 matches each, whens ["sale", "lease"], the lease matches with fit "lossy"
    //   "View" -> not_a_fact true, matches empty; "PropertyCondition" -> 1 match, not_a_fact false, note naming Fixer
    // The same call with property_type "Residential Lease": "ClosePrice", "CloseDate" and "ListPrice" -> exactly 1 match each,
    //   fields rent, execution_date, asking_rent
}
#[test] fn reply_carries_the_notice_and_no_claims() { /* notice == data_dictionary::NOTICE; the reply text has no "compliant", "compatible" or "certified" outside the notice */ }
#[test] fn too_many_headers_is_rejected() { /* 501 -> invalid_value at "headers" */ }
// tests/contract.rs — written here because this task registers the last tool
#[test] fn tool_table_is_complete() { /* TOOLS has the 20 names of spec §5.6 in order; 12 have writes == true; describe_schema.available_tools has 20 */ }
#[test] fn contract_snapshot_is_current() {
    // {"contract_version", "tools": [{name, writes, input_schema, reply_schema}]} built from TOOLS equals
    // crates/complocker/contract/v1.json. On a deliberate change, regenerate with
    // `cargo test -p complocker --test contract -- --ignored write_contract_snapshot` and raise CONTRACT_VERSION.
}
#[test] fn every_tool_has_a_locker_method() { /* a match over TOOLS names that calls each Locker method once; a tool without an arm fails to compile or panics */ }
#[test] fn contract_names_pass_the_abbreviation_lint() { /* `banned_words` moves from the store test into `complocker_core::naming` so both tests share it; every tool name and every property name in every input and reply schema, through Part A Task 2's banned_words -> empty */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement and register the tool** (20 tools in all). The tool holds no mapping of its own; a missing mapping is fixed in `routing.toml`.
- [x] **Step 4: Run tests** — expected: 8 pass, and 4 more in `tests/contract.rs`.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker/src/ crates/complocker/contract/ crates/complocker/tests/map_source_fields.rs crates/complocker/tests/contract.rs fixtures/mls/residential-export.expected-mapping.json`. Message: `feat: add map_source_fields MCP tool`

**`fixtures/mls/residential-export.expected-mapping.json`** (hand-written; the reply is what the routing file must produce. When a route changes on purpose, edit this file in the same commit):

```json
{
  "arguments": {"headers": ["ListingId", "StandardStatus", "PropertyType", "PropertySubType", "UnparsedAddress", "City", "PostalCode", "ParcelNumber", "ListPrice", "Sold Price", "ClosePrice", "CloseDate", "SpecialListingConditions", "LivingArea", "SqFt", "BedroomsTotal", "Baths Full", "Lot Acres", "DOM", "Heating", "AssociationFee", "AssociationFeeFrequency", "LeaseRateFrequency", "PropertyCondition", "View", "Open House Flag"]},
  "reply": {
    "mappings": [
      {"header": "ListingId", "matches": [{"tool": "record_listings", "kind": "listing", "field": "identifiers[]", "transform": "copy", "fit": "exact", "when": "always", "data_dictionary_field": "ListingId", "note": "Scheme reso_listing_id. Identifies the listing, never the property."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "StandardStatus", "matches": [{"tool": "record_listings", "kind": "listing", "field": "standard_status", "transform": "lookup", "fit": "lookup_mapped", "when": "always", "data_dictionary_field": "StandardStatus", "note": "Closed lookup. Sold is accepted as closed. Delete and Incomplete are not accepted."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "PropertyType", "matches": [{"tool": "record_observation", "kind": "observation", "field": "use_class", "transform": "lookup", "fit": "renamed", "when": "always", "data_dictionary_field": "PropertyType", "note": "Only the use part is stored. A lease value here makes the record a lease: pass this value as property_type."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "PropertySubType", "matches": [{"tool": "record_observation", "kind": "observation", "field": "use_type", "transform": "lookup", "fit": "renamed", "when": "always", "data_dictionary_field": "PropertySubType", "note": null}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "UnparsedAddress", "matches": [{"tool": "upsert_property", "kind": "property", "field": "address.unparsed_address", "transform": "copy", "fit": "exact", "when": "always", "data_dictionary_field": "UnparsedAddress", "note": null}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "City", "matches": [{"tool": "upsert_property", "kind": "property", "field": "address.city", "transform": "copy", "fit": "exact", "when": "always", "data_dictionary_field": "City", "note": null}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "PostalCode", "matches": [{"tool": "upsert_property", "kind": "property", "field": "address.postal_code", "transform": "copy", "fit": "exact", "when": "always", "data_dictionary_field": "PostalCode", "note": null}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "ParcelNumber", "matches": [{"tool": "upsert_property", "kind": "property", "field": "parcel.parcel_number", "transform": "copy", "fit": "exact", "when": "always", "data_dictionary_field": "ParcelNumber", "note": "Also needs the parcel's jurisdiction_code."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "ListPrice", "matches": [{"tool": "record_listings", "kind": "listing", "field": "list_price", "transform": "money", "fit": "exact", "when": "sale", "data_dictionary_field": "ListPrice", "note": null}, {"tool": "record_listings", "kind": "listing", "field": "asking_rent", "transform": "money", "fit": "lossy", "when": "lease", "data_dictionary_field": "ListPrice", "note": "The dictionary gives no basis or period for this amount. State both."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "Sold Price", "matches": [{"tool": "record_sales", "kind": "sale", "field": "close_price", "transform": "money", "fit": "exact", "when": "sale", "data_dictionary_field": "ClosePrice", "note": null}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "ClosePrice", "matches": [{"tool": "record_sales", "kind": "sale", "field": "close_price", "transform": "money", "fit": "exact", "when": "sale", "data_dictionary_field": "ClosePrice", "note": null}, {"tool": "record_leases", "kind": "lease", "field": "rent", "transform": "money", "fit": "lossy", "when": "lease", "data_dictionary_field": "ClosePrice", "note": "The dictionary gives no basis or period for this amount. State both."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "CloseDate", "matches": [{"tool": "record_sales", "kind": "sale", "field": "close_date", "transform": "date", "fit": "exact", "when": "sale", "data_dictionary_field": "CloseDate", "note": null}, {"tool": "record_leases", "kind": "lease", "field": "execution_date", "transform": "date", "fit": "lossy", "when": "lease", "data_dictionary_field": "CloseDate", "note": "The dictionary does not say whether this is signing or commencement. Set commencement_date from the lease itself."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "SpecialListingConditions", "matches": [{"tool": "record_sales", "kind": "sale", "field": "special_listing_conditions", "transform": "lookups", "fit": "lookup_mapped", "when": "always", "data_dictionary_field": "SpecialListingConditions", "note": null}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "LivingArea", "matches": [{"tool": "record_observation", "kind": "observation", "field": "observation.structures[].living_area", "transform": "area", "fit": "exact", "when": "always", "data_dictionary_field": "LivingArea", "note": "State the unit; LivingAreaUnits supplies it when the feed has that column. Never written to above_grade_finished_area."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "SqFt", "matches": [{"tool": "record_observation", "kind": "observation", "field": "observation.structures[].living_area", "transform": "area", "fit": "exact", "when": "always", "data_dictionary_field": "LivingArea", "note": "State the unit; LivingAreaUnits supplies it when the feed has that column. Never written to above_grade_finished_area."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "BedroomsTotal", "matches": [{"tool": "record_observation", "kind": "observation", "field": "observation.structures[].bedrooms_total", "transform": "count", "fit": "exact", "when": "always", "data_dictionary_field": "BedroomsTotal", "note": null}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "Baths Full", "matches": [{"tool": "record_observation", "kind": "observation", "field": "observation.structures[].bathrooms_full", "transform": "count", "fit": "exact", "when": "always", "data_dictionary_field": "BathroomsFull", "note": null}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "Lot Acres", "matches": [{"tool": "record_observation", "kind": "observation", "field": "observation.site.lot_size_area", "transform": "area", "fit": "renamed", "when": "always", "data_dictionary_field": "LotSizeAcres", "note": "Used only when LotSizeArea is absent. The unit is acres."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "DOM", "matches": [{"tool": "record_listings", "kind": "listing", "field": "days_on_market", "transform": "count", "fit": "exact", "when": "always", "data_dictionary_field": "DaysOnMarket", "note": null}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "Heating", "matches": [{"tool": "record_observation", "kind": "observation", "field": "observation.features[]", "transform": "lookups", "fit": "lookup_mapped", "when": "always", "data_dictionary_field": "Heating", "note": "One feature per value, category heating."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "AssociationFee", "matches": [{"tool": "record_observation", "kind": "observation", "field": "observation.association_fee.amount", "transform": "money", "fit": "exact", "when": "always", "data_dictionary_field": "AssociationFee", "note": "Also needs the frequency and the currency."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "AssociationFeeFrequency", "matches": [{"tool": "record_observation", "kind": "observation", "field": "observation.association_fee.frequency", "transform": "lookup", "fit": "lookup_mapped", "when": "always", "data_dictionary_field": "AssociationFeeFrequency", "note": null}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "LeaseRateFrequency", "matches": [{"tool": "record_leases", "kind": "lease", "field": "rent.period", "transform": "lease_rate", "fit": "lookup_mapped", "when": "lease", "data_dictionary_field": "LeaseRateFrequency", "note": "Annually, Monthly, Weekly and Daily map to year, month, week and day. Any other value is left for the caller to state."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "PropertyCondition", "matches": [{"tool": "record_observation", "kind": "observation", "field": "observation.structures[].construction_status", "transform": "lookups", "fit": "lossy", "when": "always", "data_dictionary_field": "PropertyCondition", "note": "Only new_construction, under_construction and to_be_built are stored. Fixer and Updated/Remodeled are refused as not_a_fact."}], "not_a_fact": false, "not_stored": false, "note": null},
      {"header": "View", "matches": [], "not_a_fact": true, "not_stored": false, "note": "Ratings and opinions are outside v1; leave this out."}
    ],
    "unmatched": ["Open House Flag"],
    "standard": "reso_data_dictionary"
  }
}
```

The golden file holds no `notice`; the test compares it separately. Its `fit` and `field` values are the primary routes of Part A Task 4A's `routing.toml`; `LivingAreaUnits` is not in the export, so the `LivingArea` note tells the agent to state the unit.

---

### Task 20: `rmcp` server, transports and CLI wiring

**Files:**
- Create: `crates/complocker/src/mcp.rs`, `src/server.rs` (both behind feature `mcp`)
- Modify: `crates/complocker/Cargo.toml` (feature `mcp` and its optional dependencies)
- Modify: `crates/complocker-cli/src/main.rs`, `Cargo.toml`
- Test: `crates/complocker/tests/http.rs`, `crates/complocker-cli/tests/mcp_stdio.rs`

**Interfaces:**
- Consumes: `Dispatcher`, `Caller`, `TOOLS`.
- Produces:

```rust
// complocker::mcp
pub async fn serve_stdio(dispatcher: Dispatcher) -> anyhow::Result<()>;
pub fn service(dispatcher: SharedDispatcher) -> impl tower_service::Service<...>;   // the streamable HTTP service, as rmcp provides it
// complocker::server — the one loopback listener; Part D mounts REST into the same router
pub type SharedDispatcher = std::sync::Arc<std::sync::Mutex<Dispatcher>>;
pub struct ServerOptions { pub address: std::net::SocketAddr, pub token: String }
pub fn router(dispatcher: SharedDispatcher, options: &ServerOptions) -> axum::Router;   // mounts /mcp behind guard()
pub fn guard(options: &ServerOptions) -> impl tower layer;         // the Host, token and Origin checks below
pub async fn serve_http(dispatcher: Dispatcher, options: ServerOptions) -> anyhow::Result<()>;   // refuses a non-loopback address
```

| Command | Does |
|---|---|
| `complocker mcp` | `serve_stdio` on the database from `--database` |
| `complocker mcp --http <loopback address:port> --token <token>` | `serve_http`; any non-loopback address exits with code 2 |
| `complocker settings show` | Prints the `get_settings` JSON |
| `complocker settings set <mcp.enabled\|rest.enabled\|writes\|tool.<name>> <on\|off>` | `Locker::set_setting`; `writes` and `tool.<name>` are stored as `remote.writes` and `remote.tool.<name>` |

Behaviour fixed here:
- **Step 1 of this task is reading the `rmcp` 3.13.0 documentation.** Record the handler trait, tool listing and calling mechanism, and transport constructors actually used in a comment at the top of `server.rs`.
- The MCP service is mounted at `/mcp` in an `axum` router. Confirm in the `rmcp` documentation how its streamable HTTP service is mounted in `axum` 0.8; if it cannot be nested, stop and report instead of running a second listener.
- The server information returned from `initialize` carries the crate version, and the contract version appears under `capabilities.experimental.complocker` as `{"contract_version": "1.0"}`.
- Nothing depends on `initialize` alone. Check in the `rmcp` documentation which protocol revisions it negotiates and how a client is identified in each. A caller with no client name is `mcp:unknown`, and the contract version is always available from `describe_schema`.
- The adapter lists every entry of `TOOLS` with its name, description and input schema, and routes each call to `Dispatcher::call`.
- Each MCP session gets its own `Caller` of kind `Mcp`, named from that session's client information and with `started_at` from the clock. The one `Dispatcher` sits behind a mutex; sessions share the store, not their identity. Each call runs on a blocking thread (`tokio::task::spawn_blocking`), because the store is synchronous.
- `serve_http` binds the listener first and builds the router with the address the listener reports, so port `0` works and the `Host` and `Origin` checks use the real port.
- Every tool is listed with an output schema (`ToolSpec::reply_schema`), and every reply carries the JSON as structured content. The same JSON is also sent as one text content item for older clients, with the protocol's error flag from `ToolReply::is_error`. A caller never has to parse prose. If the SDK cannot send structured content, stop and report.
- HTTP checks, in order: `Host` must be `127.0.0.1:<port>`, `localhost:<port>` or `[::1]:<port>` (else 403); `Authorization` must be `Bearer <token>`, compared in constant time (else 401); an `Origin` header, when present, must parse to scheme `http` with one of those three hosts and that port (else 403). A request with no `Origin` is allowed.
- In stdio mode nothing but protocol messages goes to stdout; logs go to stderr.

- [x] **Step 1: Read the `rmcp` docs and note the names in `server.rs`**
- [x] **Step 2: Write the failing tests**

```rust
// mcp_stdio.rs — spawns `complocker --database <temporary_path> mcp`, speaks newline-delimited JSON-RPC
#[test] fn stdio_lists_all_tools_and_answers_a_call() {
    // initialize (clientInfo.name "scripted-client"); notifications/initialized; tools/list -> 20 tools, names equal TOOLS,
    // the initialize result has capabilities.experimental.complocker.contract_version "1.0";
    // each with an outputSchema; the describe_schema result has structuredContent equal to the parsed text item;
    // each with an inputSchema; tools/call describe_schema -> content[0].type "text", parsed JSON has "kinds"
}
#[test] fn stdio_reports_disabled_server() { /* `settings set mcp.enabled off`; tools/call -> error flag set, code tool_disabled */ }
#[test] fn mcp_refuses_non_loopback_http() { /* `mcp --http 0.0.0.0:7777 --token t` -> exit code 2 */ }
// http.rs
#[test] fn http_checks_token_host_and_origin() {
    // no Authorization -> 401; wrong token -> 401; right token + Host "example.com" -> 403;
    // right token + Origin "https://example.com" -> 403; + Origin "http://localhost:<other port>" -> 403;
    // + Origin "http://localhost:<port>" -> 200; no Origin -> 200; Host "[::1]:<port>" when bound to ::1 -> 200
}
#[test] fn two_http_clients_are_attributed_separately() {
    // clients "agent-a" and "agent-b" each create a property -> created_by actors "mcp:agent-a" and "mcp:agent-b";
    // list_unverified{session:"current"} from each returns only its own
}
```

- [x] **Step 3: Run to verify failure**
- [x] **Step 4: Implement `mcp.rs`, `server.rs` and the CLI subcommands**
- [x] **Step 5: Run tests** — expected: 5 pass. Then `cargo test --workspace`. Feature check: `cargo check -p complocker` (no features) and `cargo check -p complocker --features mcp`.
- [x] **Step 6: Checkpoint** — Stage: `crates/complocker/src/ crates/complocker/tests/http.rs crates/complocker-cli/`. Message: `feat: serve MCP over stdio and loopback HTTP`

---

### Task 21: End-to-end test with a scripted client

The test plays the agent: it holds a PDF and a CSV, makes realistic mapping mistakes, and recovers using only what the server returns.

**Files:**
- Create: `crates/complocker-cli/tests/fixtures/sale_comparables.pdf`, `sale_comparables.golden.txt`, `lease_comparables.csv`
- Create: `crates/complocker-cli/tests/support/client.rs`, `support/pdf_fixture.rs`, `support/mls_fixture.rs`, `tests/end_to_end_agent.rs`
- Create: `fixtures/mls/residential-export.csv` (committed output of `regenerate_residential_export_csv`; its header row equals the golden file's `arguments.headers`)
- Modify: `crates/complocker-cli/Cargo.toml` (dev-dependency `csv`)

**Interfaces:**
- Consumes: the `complocker` binary over stdio.
- Produces: `support/client.rs` with `struct Client` (`spawn(database: &Path, client_name: &str) -> Client`, `call(&mut self, tool: &str, arguments: Value) -> (bool, Value)` returning the error flag and the parsed body); `support/pdf_fixture.rs` with `pub fn write_text_pdf(lines: &[&str]) -> Vec<u8>` and `pub fn extract_text(pdf: &[u8]) -> String`; `support/mls_fixture.rs` with `pub const HEADERS: [&str; 26]`, `pub fn rows() -> Vec<[&'static str; 26]>` (the 25 rows of the table below, in order) and `pub fn write_residential_export(path: &Path)`.

`sale_comparables.golden.txt` (the text of the PDF, one line per PDF text line):

```
COMPARABLE SALES - MIDTOWN OFFICE
1) Midtown Tower, 1200 Peachtree St NE, Atlanta, GA 30309
Parcel 17-0106-0005-012-3 (Fulton County)   Sold 2025-03-14   $12,500,000
48,200 SF gross building area   Built 1987   REO sale   Seller: Example Bank NA
NOI at sale $812,500   Cap rate 6.5%   Condition: C3
2) 75 14th Street NW, Atlanta, GA 30309
Sold June 2024   $8,250,000   31,000 SF   Built 1999
3) 990 Spring St NW, Atlanta, GA 30309
Sold Q2 2023   $5,100,000   0.85 acres land
```

`lease_comparables.csv`:

```
tenant,address,suite,square_feet,start,term_months,rent_per_square_foot_per_year,type,free_months,tenant_improvement_allowance_per_square_foot
Acme Law LLP,"1200 Peachtree Street NE, Atlanta, GA",1400,12500,2025-01-01,84,38.50,NNN,4,65.00
Beta Dental,"75 14th Street NW, Atlanta, GA 30309",210,3200,2024-09-01,60,34.00,Modified Gross,2,40.00
Gamma Coffee,"75 14th Street NW, Atlanta, GA 30309",100,1800,2024-11,120,52.25,NNN,0,
```

The PDF fixture:
- `write_text_pdf` writes a minimal one-page PDF (version 1.4, one Helvetica font, one uncompressed content stream with one text line per input line, a correct cross-reference table). It uses no crate.
- `sale_comparables.pdf` is produced once from the golden lines by the ignored test `regenerate_sale_comparables_pdf` and committed. It is a real PDF: it opens in a viewer.
- `extract_text` uses `pdf-extract`. Lines are compared after trimming and collapsing runs of spaces. If the extractor cannot read the fixture, fix `write_text_pdf`, not the golden file.

**Simulated MLS export.** `fixtures/mls/residential-export.csv` is a made-up residential export of 25 rows and 26 columns, written by `write_residential_export` (comma-separated, double-quoted where a cell holds a comma or semicolon, `\n` line endings, no randomness) and committed through the ignored test `regenerate_residential_export_csv`, the same way as the PDF. It is fully synthetic: invented street names, an invented city ("Marlowe Springs, GA"), ZIP codes 39990 to 39999, listing identifiers `TST-10002` and up, parcel numbers `99-0001-001` and up, and no real board, brand or logo. Headers, in order: `ListingId`, `StandardStatus`, `PropertyType`, `PropertySubType`, `UnparsedAddress`, `City`, `PostalCode`, `ParcelNumber`, `ListPrice`, `Sold Price`, `ClosePrice`, `CloseDate`, `SpecialListingConditions`, `LivingArea`, `SqFt`, `BedroomsTotal`, `Baths Full`, `Lot Acres`, `DOM`, `Heating`, `AssociationFee`, `AssociationFeeFrequency`, `LeaseRateFrequency`, `PropertyCondition`, `View`, `Open House Flag`. Dictionary names are exact except the local labels `Sold Price`, `SqFt`, `Baths Full`, `Lot Acres`, `DOM`; `Open House Flag` (Y/N) has no mapping; `View` and `PropertyCondition` are the opinion columns. Cells are messy on purpose: `$425,000`, `1,850`, `MM/DD/YYYY` dates, `Forced Air;Heat Pump`, blanks. Row numbers count the header as row 1, so the first data row is `row 2`, as in `lease_comparables.csv`. `ListPrice` is filled only where the listing is written. Unlisted cells are blank.

| Row | Status cell | Address | Cells that matter | Written as |
|---|---|---|---|---|
| 2 | Sold | 101 Quillfeather Ln | Sold Price `$425,000`; CloseDate `06/15/2025`; ListPrice `$435,000`; LivingArea `1,850`; 3 bedrooms; Baths Full 2; Lot Acres `0.25`; DOM 34; Heating `Forced Air;Heat Pump`; conditions `Standard`; parcel `99-0001-001`; Open House Flag `Y` | sale and listing |
| 3 | Sold | 214 Bramblewick Dr | `$210,500.50`; `03/02/2025`; `Real Estate Owned`; SqFt `1,120`; Heating `Electric` | sale |
| 4 | Sold | 37 Tansy Hollow Rd | `$289,900`; `04/21/2025`; `Short Sale;Estate Sale - As Is`; LivingArea `2,240` | sale, one `non_standard_value` note |
| 5 | Sold | 101 Quillfeather Ln | exact copy of row 2, every cell | sale and listing, both `skipped_duplicate` |
| 6 | Sold | 580 Oddfellow Ct | Sold Price blank; `05/09/2025`; `Standard`; LivingArea `1,310` | sale with no `close_price` |
| 7 | Sold | 21 Harbor Row #4B (Condominium) | `$178,000`; `07/01/2025`; SqFt `980`; AssociationFee `$310.00`, frequency `Monthly` | sale |
| 8 | Sold | 9 Marrow Pike | `$150,000`; `02/14/2025`; PropertyCondition `Fixer`; View `Lake`; LivingArea `1,300` | sale, rejected, corrected |
| 9 | Sold | 66 Gossamer Way | `$512,000`; `08/11/2025`; PropertyCondition `New Construction`; LivingArea `2,600` | sale, `construction_status` |
| 10 | Sold | Lot 17 Fennimore Rd (Land) | `$95,000`; `09/03/2025`; Lot Acres `5.5`; no LivingArea, no SqFt | sale, site only |
| 11 | Sold | 1402 Lanternfly St | `$1,030,000`; `10/20/2025`; `Real Estate Owned`; LivingArea `3,105`; Lot Acres `1.10` | sale |
| 12 | Active | 73 Plumtree Cir | ListPrice `$399,000`; DOM 12 | listing |
| 13 | Pending | 305 Ironbark Ln | `$455,000`; DOM 41 | listing |
| 14 | Withdrawn | 18 Sallow Meadow Rd | `$610,000`; DOM 96 | listing |
| 15 | Showing Only | 842 Thistledown Ave | `$275,000` | listing, rejected |
| 16 | Closed | 12 Larkspur Ct | PropertyType `Residential Lease`; ClosePrice `$2,150`; LeaseRateFrequency `Monthly`; CloseDate `01/10/2025` | lease |
| 17 | Closed | 450 Cobbleback Rd | `Residential Lease`; `$1,950`; `Monthly`; `02/01/2025` | lease |
| 18 | Closed | 77 Wrenfield Pl | `Residential Lease`; `$1,800`; LeaseRateFrequency blank | lease, rejected |
| 19 | Sold | 160 Mossgate Dr | `$199,000`; `11/05/2025`; `Short Sale`; LivingArea `1,150` | sale |
| 20 | Sold | 29 Pennywhistle Ln | `$342,000`; `12/01/2025`; LivingArea `1,640`; conditions, Heating and DOM blank | sale |
| 21 | Sold | 21 Harbor Row #6A (Condominium) | `$184,500`; `11/18/2025`; SqFt `1,010`; AssociationFee `$900.00`, frequency `Quarterly` | sale; property needs `confirm_new` |
| 22 | Sold | 903 Cinderfall Ct | `$267,250`; `10/09/2025`; LivingArea `1,420`; conditions blank | sale |
| 23 | Active | 51 Hazelmere Blvd | ListPrice `$329,900`; DOM 5 | listing |
| 24 | Active | 288 Nettlebed Ln | `$1,250,000`; DOM 63 | listing |
| 25 | Pending | 6 Rookery Hill Rd | `$519,000`; DOM 27 | listing |
| 26 | Closed | 340 Jessamine Ct | `Residential Lease`; `$2,400`; `Monthly`; `03/15/2025` | lease |

Rows not listed for a column leave it blank. Every row has `City` "Marlowe Springs", a `PostalCode` in 39990 to 39999 and an Open House Flag of `Y` or `N`. Rows 2 and 3 carry a parcel number. Sale rows carry PropertyType `Residential` (row 10: `Land`).

Expected counts, derived from the table (sales first, then listings, then leases; records in a batch are processed in order):

| Step | created | skipped_duplicate | rejected | Other |
|---|---|---|---|---|
| `find_property`, 25 rows | 23 rows with 0 candidates | row 5: 1 candidate (row 2's property, reason `address`) | | row 21: 1 candidate (row 7's building) |
| `upsert_property` | 24 properties (23 plus row 21 with `confirm_new`) | | | 1 needs confirmation (`property_ambiguous`, row 21 without `confirm_new`) |
| `record_sales`, 14 rows, first attempt | 12 | 1 (row 5) | 1 (row 8) | row 8: 2 `not_a_fact`; row 4: 1 `non_standard_value` note |
| `record_sales`, row 8 corrected | 1 | | | |
| `record_listings`, 9 rows (2, 5, 12, 13, 14, 15, 23, 24, 25) | 7 | 1 (row 5) | 1 (row 15, `invalid_value`) | |
| `record_leases`, 4 rows (16, 17, 18, 26) | 3 | | 1 (row 18, `unit_required`) | |
| Evidence records created | 13 sales, 7 listings, 3 leases = 23 | 2 | 2 not fixable from the export (rows 15, 18) | 13 inline observations: 36 records in all |

- [x] **Step 1: Write the fixture tests**

```rust
#[test] fn pdf_fixture_is_a_pdf_and_matches_the_golden_text() {
    // bytes start with "%PDF-1.4"; extract_text(sale_comparables.pdf), normalized, equals sale_comparables.golden.txt, normalized
}
#[test] #[ignore] fn regenerate_sale_comparables_pdf() { /* writes write_text_pdf(golden lines) to the fixture path */ }
#[test] fn residential_export_fixture_matches_the_generator() {
    // fixtures/mls/residential-export.csv parsed with the csv crate: header row == golden arguments.headers (26); 25 data rows of 26 cells;
    // rows() written in memory equals the committed bytes; row 5 equals row 2 cell for cell and no other pair of rows is equal;
    // row 2 holds "$425,000" and "Forced Air;Heat Pump" literally; no cell contains "reso", and every street, city and listing id is one of the table's invented names
}
#[test] #[ignore] fn regenerate_residential_export_csv() { /* writes write_residential_export to fixtures/mls/residential-export.csv */ }
```

- [x] **Step 2: Write the scenario**

```rust
#[test] fn agent_extracts_sales_and_leases_and_recovers_from_mistakes() {
    // 1. describe_schema; describe_fields{kind:"sale"}; describe_fields{kind:"lease"} -> all ok
    // 2. Read sale_comparables.pdf: text = extract_text(bytes). register_source_document{file_name:"sale_comparables.pdf",
    //    media_type:"application/pdf", sha256: sha256(bytes), byte_length: bytes.len(), source_kind:"broker",
    //    source_name:"Example Brokerage"} -> S1, status "created"
    // 3. For each of the 3 sale addresses parsed from text: find_property{address} -> 0 candidates;
    //    upsert_property{address, name (comp 1), parcel (comp 1, jurisdiction "US-GA/13121")} -> created (P1, P2, P3)
    // 4. FIRST ATTEMPT record_sales, locators "p. 1 #1".."#3", copying the document literally:
    //      [0] with "condition":"C3", special_listing_conditions ["REO sale"] as printed, and an observation
    //          (building, building_area_total 48,200 square_feet, built 1987)
    //      [1] with close_price "8,250,000", close_date "2024-06", an observation (building, 31,000 square_feet, built 1999)
    //      [2] correct: close_date "2023-Q2", observation.site.lot_size_area {0.85, acres}
    //    -> rejected, rejected, created
    //       results[0].problems[0]: not_a_fact at "records[0].condition"
    //       results[1].problems[0]: invalid_value at "records[1].close_price", expected mentions "decimal"
    //       (after correction, results[0] carries one non_standard_value note for "reo_sale" whose expected lists
    //        "real_estate_owned"; the agent resends that record with on_duplicate "update", its revision, and "Real Estate Owned")
    // 5. CORRECTION from the problems alone: delete the key named by a not_a_fact path; strip grouping commas for the
    //    money invalid_value. Resend only the two rejected records -> created, created
    // 6. Resend all three corrected records (a simulated retry) -> skipped_duplicate x3, no problems
    // 7. register_source_document for lease_comparables.csv (media_type "text/csv", sha256, byte_length) -> S2
    // 8. For each lease row: find_property{address}.
    //    Row 1 (no postal code, "Street" spelled out) -> 1 candidate: P1, reason "address", confidence "medium".
    //    Rows 2 and 3 -> P2.
    // 9. FIRST ATTEMPT record_leases, locators "row 2".."row 4", each with space {identifier: <suite>} and
    //    rent {"amount": <rent_per_square_foot_per_year>} only
    //    -> rejected x3; each has unit_required at "records[index].rent.basis" (expected contains "per_square_foot") and at
    //       "records[index].rent.period"
    // 10. CORRECTION: add basis "per_square_foot" and period "year" (the column is rent_per_square_foot_per_year) -> created x3
    // 11. list_unverified{session:"current"} -> count 9 (3 sales, 3 observations, 3 leases);
    //     list_unverified{source_record_id: S2} -> 3
    // 12. Read back:
    //     search_records{kind:"sale"} -> 3. Comp 1: get_record -> close_price "12500000.00", special_listing_conditions ["real_estate_owned"],
    //       capitalization_rate_percent 6.5, net_operating_income "812500.00", derived.price_per_building_area {"amount":"259.34","per":"square_feet"}
    //     Comp 2 close_date "2024-06"; comp 3 close_date "2023-Q2", derived.price_per_land_area {"amount":"6000000.00","per":"acres"}
    //     Comp 3's observation: site.lot_size_area {"value":0.85,"unit":"acres"}
    //     search_records{kind:"lease", currency:"USD", amount_basis:"per_square_foot", amount_period:"year", amount_minimum:"38.00", amount_maximum:"39.00"} -> 1:
    //       rent {"amount":"38.50","basis":"per_square_foot","period":"year"}, leased_area {12500,"square_feet"}, lease_type "triple_net",
    //       free_rent_months 4, space.identifier "1400", derived.net_effective_rent.amount "36.67"
    //     Row 4 commencement_date "2024-11"; rows 3 and 4 are on P2 with different space_id
    //     exactly 3 properties; every record review_status "unverified"
    // 13. `complocker --database <temporary_path> check` -> "OK"
}
```

```rust
#[test] fn end_to_end_ingests_simulated_mls_export() {
    // Fresh database, client name "mls-agent". Rows are CSV row numbers; indexes are positions inside one batch.
    // 1. register_source_document{file_name:"residential-export.csv", media_type:"text/csv", sha256, byte_length, source_kind:"mls",
    //    source_name:"Simulated MLS export"} -> S, status "created"
    // 2. map_source_fields{headers: the 26 header cells} -> reply equals the golden file's reply (Task 19A); "Open House Flag" is in unmatched
    //    and is never sent; "View" is not_a_fact. A second call with property_type "Residential Lease" gives one match for ClosePrice (lease, rent).
    // 3. For each of the 25 rows, call find_property with the full address. For condominiums also supply
    //    the building label from the street address as name on lookup and creation. Unit is part of the street key,
    //    so row 21 alone has no address match and finds row 7 by name at low confidence.
    //    Rows 5 and 21 return 1 candidate each, every other row 0 (23 rows).
    //    Row 5's candidate has reason "address" and is the property created for row 2: row 5 reuses it, nothing is created.
    //    Rows are handled in order. upsert_property for each of the 23 rows with 0 candidates -> 23 "created".
    //    Rows 2 and 3 pass parcel {jurisdiction_code:"US-GA/99999", parcel_number}.
    //    Row 21 (a different unit in row 7's building) without confirm_new -> is_error true, one problem property_ambiguous whose received lists
    //    row 7's property; the agent sees the unit differs, repeats with confirm_new:true -> created. 24 properties in all.
    // 4. record_sales, 14 records (rows 2..11, 19..22 in that order; index 0 is row 2), locators "row N", currency "USD", conversions taken from the
    //    map: money without "$" and ",", dates as YYYY-MM-DD, LivingArea and SqFt as {value, unit:"square_feet"}, Lot Acres as {value, unit:"acres"},
    //    special_listing_conditions split on ";", an inline observation {method:"document", structures:[{kind:"building", ...}], site, features}.
    //    The agent copies the two opinion cells of row 8 literally (the scripted mistake): View as observation.view and PropertyCondition
    //    "Fixer" as observation.structures[0].construction_status.
    //    -> summary {created:12, updated:0, skipped_duplicate:1, valid:0, rejected:1}; is_error false
    //       results[3] (row 5): skipped_duplicate, id == results[0].id, one possible_duplicate problem whose received is that id
    //       results[6] (row 8): rejected, problems == {(not_a_fact, "records[6].observation.view"),
    //                                                  (not_a_fact, "records[6].observation.structures[0].construction_status")}
    //       results[2] (row 4): created with one non_standard_value note at "records[2].special_listing_conditions[1]", expected lists known values
    //       results[4] (row 6, no Sold Price): created, no close_price sent
    // 5. CORRECTION from the problems alone: delete the two keys named by the not_a_fact paths, resend only row 8 -> summary.created 1, rejected 0.
    //    The refused values are not retried under another name and not written as an attribute.
    // 6. record_listings, 9 records (rows 2, 5, 12, 13, 14, 15, 23, 24, 25), offering_type "for_sale", currency "USD", standard_status as the cell says
    //    ("Sold", "Active", "Pending", "Withdrawn", "Showing Only"), list_price, days_on_market, identifiers [{scheme:"reso_listing_id", value:ListingId}]
    //    -> summary {created:7, updated:0, skipped_duplicate:1, valid:0, rejected:1}
    //       results[1] (row 5): skipped_duplicate, id == results[0].id
    //       results[5] (row 15): rejected, one problem (invalid_value, "records[5].standard_status"); standard_status is a closed lookup and the local value has no dictionary match, so the agent does not retry
    // 7. record_leases for rows 16, 17, 18, 26 (PropertyType "Residential Lease"): the agent maps ClosePrice to rent, states basis "total"
    //    (the export has no unit column) and period from LeaseRateFrequency (Monthly -> "month"); row 18 has none and sends rent {amount:"1800.00", basis:"total"};
    //    CloseDate -> execution_date; commencement_date is not sent
    //    -> summary {created:3, updated:0, skipped_duplicate:0, valid:0, rejected:1}
    //       results[2] (row 18): rejected, one problem (unit_required, "records[2].rent.period"), expected contains "month" and "year"
    //       no problem anywhere is (unknown_field, close_price): the agent never sent close_price on a lease
    // 8. list_unverified{source_record_id: S} -> count 36: 13 sale, 13 observation, 7 listing, 3 lease; every record has review_status "unverified",
    //    created_by actor name "mcp:mls-agent", and a citation to S whose locator matches ^row \d+$ (the observations carry their sale's locator)
    // 9. Read back:
    //    Sold Price "$425,000" (row 2): get_record(sale) -> close_price "425000.00"; DB column 4250000000
    //    row 3: close_price "210500.50", special_listing_conditions ["real_estate_owned"]
    //    row 4: special_listing_conditions ["short_sale","estate_sale_as_is"]; row 20: special_listing_conditions []
    //    row 6: close_price null, status "closed", close_date "2025-05-09"
    //    row 2: observation structures[0].living_area {"value":1850,"unit":"square_feet"}, bedrooms_total 3, bathrooms_full 2;
    //           site.lot_size_area {"value":0.25,"unit":"acres"}; features with category "heating": ["forced_air","heat_pump"]
    //    row 10: no structures; site.lot_size_area {"value":5.5,"unit":"acres"}; derived.price_per_land_area {"amount":"17272.73","per":"acres"};
    //            no living_area anywhere (the export had none, and nothing is inferred)
    //    row 7: observation association_fee {"amount":"310.00","frequency":"monthly"}; row 21: {"amount":"900.00","frequency":"quarterly"}
    //    row 9: structures[0].construction_status "new_construction"; row 8 (after correction): structures[0].construction_status null
    //    listings: row 2 standard_status "closed" (the cell said "Sold"); row 12 "active"; row 13 "pending"; row 14 "withdrawn"; row 12 days_on_market 12;
    //           row 12 identifiers contains {scheme:"reso_listing_id", value:"TST-10012"}; search_records{kind:"listing", standard_status:"closed"} -> 1
    //    leases: search_records{kind:"lease"} -> 3. Row 16: rent {"amount":"2150.00","basis":"total","period":"month"}, execution_date "2025-01-10",
    //            commencement_date null. The property of row 16 has search_records{kind:"sale", property_id} -> 0: the ClosePrice cell landed as rent.
    //            Rows 17 and 26: rent amounts "1950.00" and "2400.00". No lease record has a close_price key.
    //    search_records{kind:"sale", currency:"USD", amount_minimum:"150000.00", amount_maximum:"300000.00"} -> 7: rows 3, 4, 7, 8, 19, 21, 22
    //            (row 6 has no price and is not returned; row 8's $150,000 is on the inclusive bound)
    //    exactly 24 properties; get_record on any written record shows no key named condition, view, quality, or remarks text
    // 10. `complocker --database <temporary_path> check` -> "OK"
}
```

- [x] **Step 3: Run to verify failure** — `cargo test -p complocker-cli --test end_to_end_agent`; expected once green: 4 pass, 2 ignored (`regenerate_sale_comparables_pdf`, `regenerate_residential_export_csv`)
- [x] **Step 4: Write the support code, generate and commit the PDF and the CSV (`cargo test -p complocker-cli --test end_to_end_agent -- --ignored`), make all four tests pass.** If a step fails because a problem does not carry enough for the script to correct itself, the fix belongs in the validator's `expected` or `hint` text (Part A Task 5), not in the script.
- [x] **Step 5: Run the whole workspace** — `cargo test --workspace`; expected: all pass.
- [x] **Step 6: Checkpoint** — Stage: `crates/complocker-cli/tests/ crates/complocker-cli/Cargo.toml fixtures/mls/residential-export.csv`. Message: `test: add scripted agent end-to-end test`

---

## Self-review notes

- **Simulated export (Tasks 19A and 21):** the mapping golden file and the ingest counts are both derived from one 25-row table, so a change to a route or a row changes a number in both places.
- **Spec §5.6 coverage:** discovery → Task 15; source and property → Task 16; evidence tools and batch options → Tasks 17–18; maintenance and review → Task 19; header mapping → Task 19A; settings → Task 15; transports → Task 20; what every write does → Tasks 16–17; error shape → every rejection test; the worked workflow → Task 21.
- **Spec §5.10 coverage in Part C:** typed `Locker` methods → Tasks 15–19A (table in Task 15); tool contract, version and snapshot → Tasks 15 and 19; MCP negotiation → Task 20. REST, OpenAPI, `serve`, `call` and the doc examples → Part D.
- **Left for a later plan:** storing document bytes as artifacts, defining attributes through MCP, MCP prompts or resources.
