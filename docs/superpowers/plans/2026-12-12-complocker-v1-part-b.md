# CompLocker v1 Implementation Plan — Part B: store and command-line tool

> Checked checkpoints record the file list and suggested message. All commits are deferred until owner approval.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tested store that takes typed records, writes them with sources, deterministic ids, duplicate handling and a change log, finds matching properties, keeps search current, and is usable from a CLI.

**Architecture:** `complocker-store` is the only crate that touches SQLite. Every write is one `BEGIN IMMEDIATE` transaction that validates, assigns ids, decides the outcome (created, already there, updated), appends to the change log and refreshes the local projections for the properties it touched, all before commit. The same typed functions serve Rust callers and the JSON batch entry point that Part C's MCP tools call.

**Tech Stack:** Part A's stack. Diesel is used here and nowhere else.

**Spec:** `docs/superpowers/specs/2026-12-12-complocker-v1-schema-design.md` and its `.sql`. Part A (`2026-12-12-complocker-v1-part-a.md`) must be complete; its Global Constraints apply here unchanged. If Part A Task 1 chose the fallback stack, Tasks 7–13 keep their signatures and tests and use hand-written SQL.

## Global Constraints

See Part A. Restated because they shape every task here:

- Every connection: `foreign_keys = ON`, `busy_timeout = 5000`, `journal_mode = WAL`. Every write: `BEGIN IMMEDIATE`.
- Row structs hold plain `String`, `i64`, `i32` (SQLite `Integer`, such as `revision`), `f64`, `bool`, and `Option` of each. Conversion to and from core types happens in this crate.
- **Who is calling decides what is allowed, in one place.** The store knows the acting actor's kind. `user` is the owner. Every other kind (`mcp`, `rest`, `import`, `sync`) is automated: it cannot verify, needs `reset_review` to change a verified row, and can retract only unverified rows that the same actor created. These rules are in Tasks 10 and 11 and nowhere else.
- Every reference passed into a write is checked to be live and in the caller's locker.
- No write leaves the projections stale: they are refreshed inside the transaction.
- Public-repository naming rule, commit rule and browser rule as in Part A.

## Review Focus

1. **A retried batch.** The same records sent twice create nothing new and say so (Task 10, `replay_with_same_locator_is_skipped_silently`).
2. **Two different records given the same locator.** The second is refused, not swallowed (Task 10, `same_locator_different_content_is_a_conflict`).
3. **The same sale reported by a second document.** Not duplicated, and the second source is kept (Task 10, `similar_record_from_another_document_is_cited`).
4. **A backdated observation arriving after the sale it describes was indexed.** Search reflects it at once, and after reopening the file (Task 13, `backdated_observation_updates_search_in_the_same_transaction`).
5. **The CLI and a server writing to one file at the same time.** The second writer waits; neither fails (Task 7, `second_writer_waits_instead_of_failing`).

## File structure

```
crates/complocker-store/src/
  lib.rs schema.rs        (from Part A Task 2)
  rows.rs                 one plain row struct per table
  store.rs transaction.rs changelog.rs
  identity.rs             documents, properties, structures, spaces, parties, portfolios, user attributes
  observation.rs          observation and state rows
  evidence.rs             seven evidence kinds: map, write, children, parties
  duplicate.rs            replay, locator conflict, similarity, citation
  batch.rs                JSON batch entry, ItemResult
  records.rs              get, update, retract, verify, list_unverified
  integrity.rs find.rs projection.rs search.rs
crates/complocker/src/{lib,locker,error}.rs      the public library (spec §5.10); Part C adds the tools
crates/complocker-cli/src/main.rs
```

---

### Task 7: Store foundation — open, transactions, change log

**Files:**
- Create: `crates/complocker-store/src/rows.rs`, `store.rs`, `transaction.rs`, `changelog.rs`
- Test: in-crate `#[cfg(test)]` modules in `store.rs` and `changelog.rs`; `crates/complocker-store/tests/concurrency.rs`

**Interfaces:**
- Consumes: `MIGRATIONS`, `schema`, core types, `clock::now_milliseconds`.
- Produces:

```rust
pub struct Store { /* connection, locker_id, replica_id, catalog */ }
pub enum StoreError { Database(String), Migration(String), Problems(Vec<Problem>) }
impl Store {
    pub fn open(path: &str) -> Result<Store, StoreError>;
    pub fn open_in_memory() -> Result<Store, StoreError>;
    pub fn locker_id(&self) -> &Id;
    pub fn catalog(&self) -> &Catalog;                    // built-in plus live field_definition rows
    pub fn actor(&mut self, kind: ActorKind, display_name: &str) -> Result<Id, StoreError>;   // find or create
    pub fn write<T>(&mut self, actor: &Id, operation: impl FnOnce(&mut Transaction<'_>) -> Result<T, StoreError>) -> Result<T, StoreError>;
    pub fn dry_run<T>(&mut self, actor: &Id, operation: impl FnOnce(&mut Transaction<'_>) -> Result<T, StoreError>) -> Result<T, StoreError>;
    pub fn get_metadata(&mut self, key: &str) -> Result<Option<String>, StoreError>;
    pub fn set_metadata(&mut self, key: &str, value: &str) -> Result<(), StoreError>;
}
pub struct Transaction<'a> { /* connection, locker_id, actor_id, actor_kind, transaction_id, replica_id, now_milliseconds, catalog, touched properties */ }
impl Transaction<'_> {
    pub(crate) fn touch(&mut self, property: &Id);
    pub(crate) fn log_insert(&mut self, table: &str, row_id: &Id, row: &serde_json::Value) -> Result<(), StoreError>;
    pub(crate) fn log_update(&mut self, table: &str, row_id: &Id, base_revision: i32, new_revision: i32, patch: serde_json::Value) -> Result<(), StoreError>;
    pub(crate) fn log_delete(&mut self, table: &str, row_id: &Id, base_revision: i32) -> Result<(), StoreError>;
}
pub enum WriteStatus { Created, AlreadyRegistered, SkippedDuplicate, Updated }
pub struct Written { pub id: Id, pub status: WriteStatus, pub revision: i32, pub review_reset: bool, pub cited: bool,
                     pub notes: Vec<Problem> }            // informational, e.g. which fields matched
```

`rows.rs` has one struct per table, named `<Table>Row` in CamelCase, one field per column with the column's name, deriving `Queryable`, `Selectable`, `Insertable`, and `AsChangeset` with `#[diesel(treat_none_as_null = true)]` so an update can clear a nullable column. An update loads the row, changes fields, and writes the whole row back.

Behaviour fixed here:
- `open` sets the three pragmas, runs pending migrations, and on first open creates one `locker` (`kind = 'personal'`, `name = 'Default'`), a `system` actor, and `local_metadata` keys `replica_id` (a new UUIDv7) and `resolver_version`.
- `write` runs `BEGIN IMMEDIATE`, makes one `transaction_id` (UUIDv7) and one `now_milliseconds`, runs the closure, then calls the projection refresh for every touched property (a no-op hook until Task 13), then commits. Any `Err` rolls back everything. `dry_run` runs the same path and always rolls back.
- `rows.rs` declares `MONEY_COLUMNS: &[(&str, &[&str])]`, the money columns of each table. The `log*` functions use it to write those values as decimal strings; a test asserts that every `BIGINT` column of the generated schema is either in it or in an explicit `NOT_MONEY` list (timestamps, `byte_length`, sequence numbers).
- Each `log*` appends one `change_log` row: `change_id` UUIDv7, `replica_sequence` = this replica's previous maximum plus 1, `patch` as `{"column": [old, new]}` with every money value written as a decimal string, `base_revision` NULL for inserts.

- [x] **Step 1: Write the failing tests**

```rust
// store.rs (in-crate)
#[test] fn first_open_bootstraps_once() { /* reopen the same path: same locker id; 1 locker, 1 system actor, replica_id present */ }
#[test] fn pragmas_are_set() { /* foreign_keys 1, busy_timeout 5000, journal_mode wal (file-backed) */ }
#[test] fn actor_is_found_or_created() { /* two calls with (Mcp, "mcp:test") return the same Id */ }
#[test] fn failed_write_rolls_back_rows_and_log() { /* closure inserts an actor row then returns Err: change_log count unchanged, no row */ }
#[test] fn dry_run_leaves_nothing() { /* closure returns Ok after inserting: no row, change_log count unchanged */ }
// changelog.rs (in-crate)
#[test] fn change_log_rows_share_a_transaction_and_count_up() {
    // one write() inserting 2 actor rows: 2 new change_log rows, same transaction_id, replica_sequence previous_maximum + 1 and previous_maximum + 2
    // (previous_maximum = the maximum before the write), operation 'insert', base_revision NULL, revision 1, actor_id = the actor passed in
}
#[test] fn change_log_writes_money_as_decimal_strings() { /* log_update with patch {"close_price":[243750, 250000]} stores ["24.375","25.00"] */ }
// tests/concurrency.rs
#[test] fn second_writer_waits_instead_of_failing() {
    // two Store handles on one file; thread A holds a write open for 300 milliseconds; thread B's write then succeeds
}
```

- [x] **Step 2: Run to verify failure** — `cargo test -p complocker-store`.
- [x] **Step 3: Implement `rows.rs`, `store.rs`, `transaction.rs`, `changelog.rs`**
- [x] **Step 4: Run tests** — expected: 8 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker-store/src/ crates/complocker-store/tests/concurrency.rs`. Message: `feat: add store open, transactions and change log`

---

### Task 8: Sources and identity writes

**Files:**
- Create: `crates/complocker-store/src/identity.rs`
- Test: `crates/complocker-store/tests/identity.rs`

**Interfaces:**
- Consumes: `NewDocument`, `PropertyInput`, `address_keys`, `name_normalized`, `Transaction`, `Written`.
- Produces (on `Transaction`):

```rust
pub fn register_document(&mut self, document: &NewDocument) -> Result<Written, StoreError>;
pub struct PropertyWritten { pub written: Written, pub address_id: Option<Id>, pub parcel_ids: Vec<Id> }
pub fn create_property(&mut self, input: &PropertyInput) -> Result<PropertyWritten, StoreError>;
pub fn update_property(&mut self, id: &Id, base_revision: i32, input: &PropertyInput) -> Result<PropertyWritten, StoreError>;
pub fn ensure_structure(&mut self, property: &Id, structure: &StructureInput) -> Result<Id, StoreError>;
pub fn ensure_space(&mut self, property: &Id, structure: Option<&Id>, identifier: &str, kind: &str,
                    valid_from: Option<&PartialDate>, valid_to: Option<&PartialDate>) -> Result<Id, StoreError>;
pub fn ensure_party(&mut self, kind: PartyKind, name: &str) -> Result<Id, StoreError>;
pub fn ensure_portfolio(&mut self, source: &SourceReference, currency: &Currency, input: &PortfolioInput) -> Result<Id, StoreError>;
pub fn define_attribute(&mut self, definition: &AttributeDefinition) -> Result<Id, StoreError>;
pub(crate) fn require_in_locker(&mut self, table: &str, id: &Id, path: &str) -> Result<(), Problem>;
pub fn normalize_parcel_number(text: &str) -> String;       // letters and digits only, upper-cased
```

Behaviour fixed here:
- **`register_document`.** Finds or creates a `source` by `(source_kind, source_name)`. Inserts `source_record` with `record_kind = 'document'`, `capture_method` from the actor's kind (`mcp` → `language_model_extraction`, `rest` and `import` → `import`, `user` → `manual`), `file_name`, `media_type`, `byte_length`, `document_date` and its precision, `payload_sha256`, `retrieved_at = now`.
  - With `sha256`: id is `Id::for_document`; a second call returns `AlreadyRegistered` and writes nothing.
  - Without `sha256`: if a live document with the same `file_name` and `byte_length` exists, then `reuse` returns it as `AlreadyRegistered`, `distinct` creates a new one, and neither gives `PossibleDuplicate` at `sha256` with the existing id in `received` and the hint "Pass sha256, or reuse: true if this is the same file, or distinct: true if it is a different file." With no such document, create with a UUIDv7.
- **`create_property`** writes `property` (with `name_normalized`), and when given: `address` (with `street_key`, `postal_key`, `locality_key`, `match_scheme = MATCH_SCHEME`), `property_address` (`role = 'situs'`, `is_primary = true`), `parcel` and `property_parcel` (finding a live parcel with the same `jurisdiction_code` and `parcel_number_normalized` first), and `identifier` rows. An identifier with scheme `universal_parcel_id` (the universal parcel id) is attached to the parcel and needs one (`MissingRequired` at `parcel`); `universal_property_id` and other schemes attach to the property. `reso_listing_key` and `reso_listing_id` identify a listing, not a property: they are given in `NewListing.identifiers` and attached to the listing row (subject kind `listing`); on a property they are refused with `InvalidValue` and the hint "Put listing identifiers on the listing." Identifiers help finding; none of them decides identity. `AddressInput` and `ParcelInput` carry `attributes` for registered keys. `parent_property_id` goes through `require_in_locker`. An address that yields no keys is stored with NULL keys.
- **`update_property`** changes only the fields present in the input; a given address, parcel or identifier is added if not already linked. `StaleRevision` (current `revision` in `received`) when `base_revision` is not the stored `revision`.
- **`ensure_structure`** finds a live row by `(property, kind, ordinal)` or creates it; when `valid_from_date` or `valid_to_date` is given and differs, it updates the row. **`ensure_space`** does the same by `(property, identifier)`. **`ensure_party`** by `(kind, name_normalized)`. **`ensure_portfolio`** by the id `Id::derived(source_record_id, "sale_portfolio", reference, "")`.
- **`define_attribute`** writes a `field_definition` row; a refused name gives `NotAFact`. The transaction marks the catalog dirty, and `Store::write` reloads `catalog` after a successful commit (never after `dry_run` or a rollback), so the new key is accepted by the next call.
- Both create paths and both update paths call `touch(property)`.
- `require_in_locker` returns `NotFound` when the row is missing, soft-deleted, or in another locker.

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn hashed_document_registration_is_idempotent() { /* same sha256 twice -> Created then AlreadyRegistered, same id, 1 row */ }
#[test] fn document_metadata_is_stored() { /* byte_length 48213, document_date "2025-04" -> byte_length 48213, '2025-04-01', precision 'month' */ }
#[test] fn unhashed_same_name_and_length_needs_a_decision() {
    // "comps.pdf", 1000 bytes, no hash: Created. Again: Problems [PossibleDuplicate at "sha256", received = first id].
    // Again with reuse -> AlreadyRegistered, first id. Again with distinct -> Created, new id. 2 rows.
}
#[test] fn create_property_writes_address_parcel_and_links() {
    // address "1200 Peachtree St NE, Atlanta, GA 30309", parcel ("US-GA/13121", "17-0106-0005-012-3"), name "Midtown Tower"
    // -> street_key "1200 PEACHTREE ST NE|", postal_key "30309", locality_key "ATLANTA GA",
    //    parcel_number_normalized "17010600050123", name_normalized "MIDTOWNTOWER", 1 property_address (is_primary), 1 property_parcel,
    //    parcel_ids.len() == 1
}
#[test] fn condominium_unit_links_to_its_project() { /* parent_property_id set; a parent id from another locker -> NotFound at "parent_property_id" */ }
#[test] fn several_identifiers_are_stored() { /* 2 identifiers -> 2 identifier rows with value_normalized */ }
#[test] fn stale_revision_is_reported() { /* update with base_revision 1 twice -> second is StaleRevision, received 2 */ }
#[test] fn structure_lifecycle_dates_are_kept() { /* ensure_structure with valid_to "2020-05-01", again without -> same id, valid_to_date still '2020-05-01' */ }
#[test] fn portfolio_is_found_by_its_reference() { /* same source and reference twice -> same id, 1 row */ }
#[test] fn rating_cannot_be_defined_as_an_attribute() { /* define_attribute key "sale.quality" -> NotAFact */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement**
- [x] **Step 4: Run tests** — expected: 10 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker-store/src/identity.rs crates/complocker-store/src/lib.rs crates/complocker-store/tests/identity.rs`. Message: `feat: add source and identity writes`

---

### Task 9: Observation writes

**Files:**
- Create: `crates/complocker-store/src/observation.rs`
- Test: `crates/complocker-store/tests/observation.rs`

**Interfaces:**
- Consumes: `ObservationInput`, `ensure_structure`, `ensure_space`.
- Produces (on `Transaction`): `pub fn write_observation(&mut self, observation: &ObservationInput, role: &str) -> Result<Written, StoreError>;` and `pub(crate) fn load_observation(&mut self, id: &Id) -> Result<ObservationInput, StoreError>;`

Behaviour fixed here:
- **Id.** With a locator: `Id::derived(source_record_id, "observation", locator, role)`; `role` is `""` for a standalone observation and `"sale"`, `"lease"` or `"listing"` for one written inline. Child ids derive from the observation id with roles `site`, `structure:{ordinal}`, `space:{identifier}`, and for features a role scoped by subject so that two subjects never share an id: `property:feature:{index}`, `site:feature:{index}`, `structure:{ordinal}:feature:{index}`, `space:{identifier}:feature:{index}`. Without a locator: UUIDv7 throughout.
- **Replay and conflict.** If the id exists: compare the rows this input maps to (observation, states, features) with the stored rows, ignoring the eight standard columns and `review_status`. Equal gives `SkippedDuplicate`. Different gives `Problems [LocatorConflict]` at `source.locator` with the hint "This locator already holds a different observation. Give each record its own locator, such as 'p. 3 #2'."
- Areas and lengths are stored exactly as given: the value in the column and the unit in its `<name>_unit` column. Nothing is converted on write, so a read returns what the document said. Multi-select lookups are stored as JSON arrays of snake_case keys. Feature rows get `code_system`: `reso_data_dictionary` for a dictionary value, `complocker` for an extension code or house category, `local:<source name>` for a value the lookup does not know. `as_of_date` is required for a standalone observation (`MissingRequired`).
- Structures go through `ensure_structure` (carrying lifecycle dates), spaces through `ensure_space` with the structure found by `structure_ordinal`.
- Calls `touch(property_id)`.

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn observation_writes_measures_as_reported() {
    // site.lot_size_area {0.85, acres}; one structure kind "building" building_area_total {48200, square_feet} year_built 1987
    // -> site_state.lot_size_area 0.85, lot_size_area_unit 'acres';
    //    structure_state.building_area_total 48200, building_area_total_unit 'square_feet', year_built 1987;
    //    review_status 'unverified', source_record_id set
}
#[test] fn observation_replay_is_skipped() { /* same input and locator twice -> Created, SkippedDuplicate; 1 observation row */ }
#[test] fn observation_locator_conflict_is_reported() { /* same locator, year_built 1988 -> LocatorConflict at "source.locator" */ }
#[test] fn standalone_observation_needs_a_date() { /* no as_of_date -> MissingRequired at "as_of_date" */ }
#[test] fn feature_none_row_is_accepted() { /* structures[0].features [{category:"vehicle_storage", code:"none"}] -> 1 feature row */ }
#[test] fn units_in_a_building_are_written_as_spaces() { /* 2 spaces with structure_ordinal 1 -> 2 space rows with structure_id, 2 space_state rows */ }
#[test] fn load_observation_round_trips() { /* load_observation(id) == the input (with property_id and source filled) */ }
#[test] fn residential_fields_are_stored_under_dictionary_names() {
    // structure: living_area {1850, square_feet}, living_area_source "Assessor", bedrooms_total 3, bathrooms_full 1,
    // bathrooms_three_quarter 1, bathrooms_half 1, architectural_style ["Craftsman","Bungalow"], year_built_source "Public Records";
    // observation: common_interest "Planned Development", subdivision_name "Ansley Park", association_fee {"amount":"250.00","frequency":"Monthly"}
    // -> living_area 1850, living_area_unit 'square_feet', living_area_source 'assessor', bathrooms_three_quarter 1,
    //    architectural_style '["craftsman","bungalow"]', year_built_source 'public_records', common_interest 'planned_development',
    //    association_fee 2_500_000, association_fee_frequency 'monthly'; above_grade_finished_area stays NULL
}
#[test] fn feature_rows_record_their_code_system() { /* heating "Forced Air" -> code 'forced_air', code_system 'reso_data_dictionary'; heating "Geo Exchange Loop" -> 'local:...' */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement**
- [x] **Step 4: Run tests** — expected: 9 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker-store/src/observation.rs crates/complocker-store/src/lib.rs crates/complocker-store/tests/observation.rs`. Message: `feat: add observation writes`

---

### Task 10: Evidence writes and duplicate handling

**Files:**
- Create: `crates/complocker-store/src/evidence.rs`, `duplicate.rs`
- Test: `crates/complocker-store/tests/evidence.rs`, `tests/duplicates.rs`, `tests/inventory.rs`

**Interfaces:**
- Consumes: the seven `New*` inputs, `write_observation`, `ensure_space`, `ensure_party`, `ensure_portfolio`.
- Produces (on `Transaction`):

```rust
pub fn write_sale(&mut self, record: &NewSale, default_duplicate: OnDuplicate) -> Result<Written, StoreError>;
pub fn write_lease(&mut self, record: &NewLease, default_duplicate: OnDuplicate) -> Result<Written, StoreError>;
pub fn write_listing(&mut self, record: &NewListing, default_duplicate: OnDuplicate) -> Result<Written, StoreError>;
pub fn write_rent_observation(&mut self, record: &NewRentObservation, default_duplicate: OnDuplicate) -> Result<Written, StoreError>;
pub fn write_operating_statement(&mut self, record: &NewOperatingStatement, default_duplicate: OnDuplicate) -> Result<Written, StoreError>;
pub fn write_transfer(&mut self, record: &NewTransfer, default_duplicate: OnDuplicate) -> Result<Written, StoreError>;
pub fn write_assessment(&mut self, record: &NewAssessment, default_duplicate: OnDuplicate) -> Result<Written, StoreError>;
pub(crate) fn load_sale(&mut self, id: &Id) -> Result<NewSale, StoreError>;      // and one per kind
```

Each `write*` runs `check()`, then `require_in_locker` on every id it was given (`property_id`, `source.source_record_id`, `parcel_id`, optional links), then decides the outcome. Problem paths are relative to the record (`"property_id"`, `"source.source_record_id"`).

**Ids.** With a locator, the row id is `Id::derived(source_record_id, <table>, locator, "")`; children use roles `component:{index}`, `term:{index}`, `event:{index}`, `line:{index}`, `party:{role}:{index}`. Without a locator, UUIDv7.

**Outcome.** The record's own `on_duplicate` wins over `default_duplicate`.

```rust
// decide(record) -> outcome
// 1. Same id exists (derived from the same document and locator):
//      mapped rows equal the stored rows (parent and children; ignore the eight standard columns and
//      review_status)                          -> SkippedDuplicate, no note            (a replay)
//      different, on_duplicate Skip            -> Problems [LocatorConflict at "source.locator"]
//      different, Update                       -> update the existing row (rules below)
//      different, Create                       -> insert with a UUIDv7
//    For Skip on an undated listing with identifiers, check for an exact copy in the same source record
//    and property before similarity matching. Compare all mapped facts and children apart from the locator,
//    generated IDs and standard metadata. An identifier alone is insufficient. Keep each input locator.
// 2. Otherwise look for a similar live row in the locker by the kind's key (table below). A key matches only
//    when every "must have" part is non-NULL on the incoming record; nullable parts compare with IS.
//      none                                    -> insert, Created
//      found, Skip                             -> SkippedDuplicate with the existing id and one PossibleDuplicate
//                                                 note naming the matched fields. If the existing row cites a
//                                                 different source record, also insert a citation (role
//                                                 'supporting', this source record, note = locator), cited = true.
//      found, Update                           -> update the existing row
//      found, Create                           -> insert, Created
```

No similarity key contains an area or a length, so reported units never affect duplicate detection. Rates compare only within the same basis and period: a rent of 38.50 `per_square_foot` and one of 414.41 `per_square_meter` are different records to this check.

| Kind | Similarity key (must-have parts in bold) |
|---|---|
| sale | `property_id`, **`close_date`**, `close_date_precision`, `currency`, **`close_price`** |
| lease | `property_id`, `space_id`, **`commencement_date`**, precision, `currency`, **`rent`**, `rent_basis`, `rent_period` |
| listing | `property_id`, `space_id`, `offering_type`, **`on_market_date`**, `on_market_date_precision` |
| rent_observation | `property_id`, `space_id`, `unit_type`, **`observed_date`**, `rate_type`, `currency`, **`rate`**, `rate_basis`, `rate_period` |
| operating_statement | `property_id`, **`period_end_date`**, **`period_months`**, `basis`, `currency` |
| transfer | `property_id`, `jurisdiction_code`, **`document_number`**; or, without one, **`recorded_date`**, its precision, `instrument_type`, `currency`, **`consideration`** |
| assessment | `property_id`, `parcel_id`, **`tax_year`**, `taxing_authority`, `roll_type` |

A supporting citation has the id `Id::derived(record id, "citation", source_record_id + locator, "")`, so a retry does not add a second one. An explicit `Update` always checks `revision` first; the replay shortcut applies only to `Skip`.

**Update rules.**
- `revision` is required: absent gives `MissingRequired` at `revision` with the hint "Read the record first and pass its revision."; a wrong one gives `StaleRevision`.
- When the actor is automated (any kind but `user`) and the row is `verified`: without `reset_review: true`, `InvalidValue` at `reset_review` with the hint "This record was verified by the owner. Pass reset_review: true to change it; it will need review again." With it, the row returns to `unverified` and `Written.review_reset` is true.
- Parent columns are overwritten from the input, except `observation_id`: when the input has no inline `observation`, the stored link is kept. Children given as `Some(list)` are upserted by id: an existing child with the same id is updated and undeleted; existing children not in the list are soft-deleted. `None` leaves them alone. `parties` follow the same rule with an empty list meaning "leave alone".
- Only changed columns go in the change-log patch.

**Other behaviour.**
- The portfolio uses its shared reference as its source locator. Each sale retains its individual locator. Transfer recorded dates have day precision.
- `space` on a lease, listing or rent observation goes through `ensure_space` and sets `space_id`.
- `portfolio` on a sale goes through `ensure_portfolio` and sets `portfolio_id`.
- An inline `observation` is written with `write_observation(.., role = <kind>)`, its `as_of_date` defaulting to the event date, and its id stored in `observation_id`. An undated event with an inline observation that has no `as_of_date` gives `MissingRequired` at `observation.as_of_date`.
- `parties` become `ensure_party` plus `party_role` rows.
- `identifiers` on a listing become `identifier` rows with subject kind `listing`, ids derived from the listing id and the scheme, so a replay adds none.
- Every `write*` calls `touch(property_id)` when the record has one.

- [x] **Step 1: Write the failing tests**

```rust
// evidence.rs
#[test] fn sale_stores_reported_values() {
    // currency USD, close_price "12500000.00", close_date "2025-03-14", special_listing_conditions ["real_estate_owned"], net_operating_income "812500.00", capitalization_rate_percent 6.5, locator "p. 1 #1"
    // -> Created; close_price 125_000_000_000, close_date '2025-03-14' precision 'day', special_listing_conditions '["real_estate_owned"]',
    //    net_operating_income 8_125_000_000, capitalization_rate_percent 6.5, review_status 'unverified', created_by == actor, source_locator 'p. 1 #1'
}
#[test] fn partial_close_dates_set_precision() { /* "2024-06" -> ('2024-06-01','month'); "2023-Q2" -> ('2023-04-01','quarter') */ }
#[test] fn sale_with_components_and_parties() { /* 2 components, seller + buyer -> 2 sale_component, 2 party_role rows */ }
#[test] fn portfolio_sale_creates_and_shares_the_portfolio() {
    // two sales, price_basis allocated, portfolio {reference:"Portfolio A", total_price:"30000000.00", property_count:2}
    // -> 1 sale_portfolio row, both sales have its id
}
#[test] fn lease_stores_each_amount_group() {
    // rent {38.50, per_square_foot, year}; tenant_improvement_allowance {65.00, per_square_foot}; expense_stop {8.25, per_square_foot, year}; leased_area {12500, square_feet};
    // space {identifier:"1400"}; lease_type triple_net; free_rent_months 4; two terms
    // -> rent 385_000 'per_square_foot' 'year'; tenant_improvement_allowance 650_000 tenant_improvement_allowance_basis 'per_square_foot'; expense_stop 82_500;
    //    leased_area 12500, leased_area_unit 'square_feet'; space_id set; 2 lease_term rows
}
#[test] fn listing_stores_range_and_events() { /* asking_rent {amount 28.00, maximum 32.00, per_square_foot, year}, 2 events -> asking_rent_maximum 320_000, 2 listing_event rows */ }
#[test] fn pro_forma_statement_is_separate_from_actual() { /* same period, basis actual and pro_forma -> both Created */ }
#[test] fn assessment_by_parcel_alone() { /* parcel_id only -> Created; neither -> MissingRequired at "property_id" */ }
#[test] fn inline_observation_is_linked() { /* sale.observation_id set; observation.as_of_date == close_date; same property */ }
#[test] fn undated_listing_is_accepted() { /* no on_market_date or listing_contract_date -> Created */ }
#[test] fn listing_keeps_both_dates_and_both_statuses() {
    // on_market_date "2025-02-01", listing_contract_date "2025-01-20", standard_status "Active Under Contract", mls_status "Contingent - Show"
    // -> both dates stored; standard_status 'active_under_contract'; mls_status verbatim
}
#[test] fn sale_stores_multi_select_lookups() { /* special_listing_conditions ["Short Sale","Third Party Approval"], buyer_financing ["Cash"] -> JSON arrays of snake keys */ }
#[test] fn references_must_be_in_the_locker() { /* unknown property_id -> NotFound at "property_id"; unknown source -> NotFound at "source.source_record_id" */ }
// duplicates.rs
#[test] fn replay_with_same_locator_is_skipped_silently() { /* twice -> Created, SkippedDuplicate; same id; notes empty; 1 row; children not doubled */ }
#[test] fn same_locator_different_content_is_a_conflict() { /* locator "p. 3", second sale has another price -> LocatorConflict at "source.locator"; 1 row */ }
#[test] fn similar_record_from_another_document_is_cited() {
    // same property, date, price, currency from document B -> SkippedDuplicate with A's id, cited true,
    // one PossibleDuplicate note; 1 sale row; 1 citation row pointing at B
}
#[test] fn similar_record_without_locator_from_same_document_is_skipped() { /* SkippedDuplicate, cited false */ }
#[test] fn missing_key_parts_never_match() { /* two sales with no price on the same date -> both Created; two transfers with no document_number and no consideration -> both Created */ }
#[test] fn different_currency_or_precision_is_not_similar() { /* USD vs CAD -> Created; "2024-06" vs "2024-06-01" -> Created */ }
#[test] fn two_suites_with_identical_terms_are_distinct() { /* same building, date and rent, suites 210 and 220 -> both Created */ }
#[test] fn create_keeps_both() { /* on_duplicate Create -> Created, 2 rows */ }
#[test] fn update_needs_revision() { /* Update without revision -> MissingRequired at "revision"; with revision 1 -> Updated, revision 2; again with revision 1 -> StaleRevision */ }
#[test] fn update_replaces_children_by_id() { /* 3 terms -> update with 2 terms -> 2 live lease_term rows, 1 soft-deleted; update with terms None -> still 2 */ }
#[test] fn agent_cannot_silently_change_a_verified_record() {
    // user actor verifies; mcp actor Update with revision -> InvalidValue at "reset_review"; with reset_review true -> Updated,
    // review_reset true, review_status 'unverified'
}
// inventory.rs
#[test] fn every_ingestible_column_is_written_by_an_example() {
    // Write Input::example() for all ten kinds (plus a property with address, parcel, identifier and a parent), then the
    // variants one example cannot hold: a for_lease listing with asking_rent and a listing identifier, a portfolio sale,
    // a transfer without a document number, the same sale from a second document (which creates the citation), and one update.
    // For each ingestible table, list columns from PRAGMA table_info and drop only those in EXCLUDED.
    // Check required values directly: initial revision 1 (and increment on update), review_status 'unverified',
    // property_address.role 'situs' and citation.role 'supporting'. For every other column, require at least
    // one non-null value different from the column's default (so '[]' and '{}' do not count).
}
```

`inventory.rs` writes out both lists so that a new column cannot slip past:
- Ingestible tables: `source_record`, `property`, `address`, `property_address`, `parcel`, `property_parcel`, `identifier`, `structure`, `space`, `party`, `observation`, `site_state`, `structure_state`, `space_state`, `feature`, `transfer`, `assessment`, `listing`, `listing_event`, `operating_statement`, `statement_line`, `sale_portfolio`, `sale`, `sale_component`, `lease`, `lease_term`, `rent_observation`, `party_role`, `citation`. The other eight (`locker`, `actor`, `source`, `artifact`, `artifact_link`, `verification`, `field_definition`, `change_log`) are store-managed and listed as such.
- `EXCLUDED`, each with a one-line reason in the test: `deleted_at`, `origin_id`, `merged_into_id` (lifecycle, not intake); `source_record.external_id`, `url`, `payload`, `artifact_id`, `confidence`, `supersedes_id`, `source_modified_at` (other capture methods); `property_address.valid_from_date`, `valid_to_date`, `property_parcel.valid_from_date`, `valid_to_date` (set when a link ends, not at intake); `citation.field`.
- A test that fails here is fixed by adding the field to the input struct, never by extending `EXCLUDED` without the owner's agreement.

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement `evidence.rs`** (one `to_rows`/`from_rows` pair per kind) **and `duplicate.rs`**
- [x] **Step 4: Run tests** — expected: 25 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker-store/src/evidence.rs crates/complocker-store/src/duplicate.rs crates/complocker-store/src/lib.rs crates/complocker-store/tests/`. Message: `feat: add evidence writes and duplicate handling`

---

### Task 11: JSON batches, reading, update, retract, verify

**Files:**
- Create: `crates/complocker-store/src/batch.rs`, `records.rs`, `integrity.rs`
- Test: `crates/complocker-store/tests/batch.rs`, `tests/records.rs`, `tests/integrity.rs`

**Interfaces:**
- Consumes: `validate::parse`, the `write*` and `load*` functions.
- Produces:

```rust
pub struct BatchOptions { pub dry_run: bool, pub atomic: bool, pub on_duplicate: OnDuplicate }   // default false, false, Skip
pub enum ItemStatus { Created, Updated, SkippedDuplicate, Valid, Rejected }
pub struct ItemResult { pub index: usize, pub client_reference: Option<String>, pub status: ItemStatus, pub id: Option<Id>,
    pub revision: Option<i32>, pub review_reset: bool, pub cited: bool, pub problems: Vec<Problem> }
pub const MAXIMUM_BATCH: usize = 100;
pub struct UnverifiedFilter { pub source_record_id: Option<Id>, pub created_by: Option<Id>, pub created_since: Option<i64>,
                              pub limit: Option<i64> }   // limit: default 25, 1 to 100 when given
impl Store {
    pub fn intake_json(&mut self, actor: &Id, kind: Kind, records: &[serde_json::Value], options: &BatchOptions) -> Result<Vec<ItemResult>, StoreError>;
    pub fn get_record(&mut self, kind: Kind, id: &Id) -> Result<serde_json::Value, StoreError>;
    pub fn update_record(&mut self, actor: &Id, kind: Kind, id: &Id, base_revision: i32, patch: &serde_json::Value, reset_review: bool) -> Result<Written, StoreError>;
    pub fn retract_record(&mut self, actor: &Id, kind: Kind, id: &Id) -> Result<(), StoreError>;
    pub fn verify_record(&mut self, actor: &Id, kind: Kind, id: &Id, method: Option<&str>, note: Option<&str>) -> Result<(), StoreError>;
    pub fn list_unverified(&mut self, filter: &UnverifiedFilter) -> Result<Vec<serde_json::Value>, StoreError>;
    pub fn integrity_check(&mut self) -> Result<Vec<String>, StoreError>;
}
```

Behaviour fixed here:
- **`intake_json`** accepts the seven evidence kinds and `Observation`. Each record is parsed with base path `records[index]`; store problems get the same prefix. More than `MAXIMUM_BATCH` records returns one `InvalidValue` at `records`. Default: one transaction per record. `atomic`: one transaction; any rejection rolls back all, and the other records are reported `Rejected` with no problems. `dry_run`: every record goes through `Store::dry_run` and reports `Valid` or `Rejected`. Notes from `Written` are returned in `problems` without changing the status.
- **`get_record`** returns the kind's input struct serialized (the same shape a caller writes, money as decimal strings, areas as `{value, unit}` exactly as stored, dates at stored precision), with `source`, children and `parties`, plus the read-only keys `kind`, `id`, `revision`, `review_status`, and `observation_id` in place of an inline observation. The reply is flat: the record's fields sit beside the read-only keys. `Kind::Observation` returns `ObservationInput`. `Kind::Property` returns `PropertyInput` plus `address_id` and `parcel_ids`. A soft-deleted or foreign row is `NotFound`. (Part B Task 13 adds `derived`.)
- **`update_record`** loads the record through `load_<kind>` as the input struct's JSON, without the read-only keys (a patch that names one of them is `UnknownField`), merges `patch` over it (RFC 7386 merge: objects merge, arrays and scalars replace, `null` clears), parses the result, and applies it through the Task 10 update rules.
- **`retract_record`** soft-deletes the row, its children, its `party_role` rows and its citations. An automated actor may retract only rows that are `unverified` and that the same actor created (`InvalidValue` at `id` otherwise, with the hint "Only the owner can retract this record."); a `user` actor may retract anything. A linked observation is left in place.
- **`verify_record`** refuses every automated actor with `ToolDisabled`; otherwise sets `review_status = 'verified'` and appends a `verification` row.
- **`list_unverified`** returns `{kind, id, property_id, source_record_id, source_locator, created_at, summary}` for live unverified rows of the eight kinds with `review_status`, newest first, filtered by any of the three filters.
- **`integrity_check`** returns one line per live polymorphic link (`identifier`, `party_role`, `citation`, `verification`, `artifact_link`) whose subject is missing, soft-deleted or in another locker; per state row whose observation and structure or space belong to different properties; and per reference that crosses lockers.

- [x] **Step 1: Write the failing tests**

```rust
// batch.rs
#[test] fn default_batch_keeps_good_records() { /* [valid, invalid, valid] -> Created, Rejected, Created; 2 rows; problem paths start "records[1]." */ }
#[test] fn atomic_batch_rolls_back_on_one_rejection() { /* same input, atomic -> 0 rows, Rejected x3 */ }
#[test] fn dry_run_validates_references_and_writes_nothing() { /* valid -> Valid; unknown property -> Rejected NotFound at "records[1].property_id"; 0 rows, change_log unchanged */ }
#[test] fn batch_over_100_is_rejected() { /* 101 records -> one problem at "records" */ }
#[test] fn per_record_on_duplicate_overrides_the_batch() { /* batch Skip; record 1 sets "create" -> SkippedDuplicate, Created */ }
#[test] fn observation_batches_go_through_the_same_path() { /* Kind::Observation, 2 records -> Created x2 */ }
// records.rs
#[test] fn get_record_round_trips_the_written_shape() { /* write Input::example() for each kind; get_record minus id/revision/review_status/observation_id == example minus observation */ }
#[test] fn month_precision_date_reads_back_as_month() { /* "2024-06" -> "2024-06" */ }
#[test] fn update_merges_a_patch() { /* {"close_price":"12400000.00","remarks":null} with revision 1 -> revision 2; price changed; remarks cleared; change_log patch has 2 columns */ }
#[test] fn retract_cascades_and_respects_review() {
    // mcp retract of its own unverified sale -> sale, components, party_roles soft-deleted; get_record NotFound;
    // after a user verifies another sale, mcp retract -> InvalidValue at "id"
}
#[test] fn mcp_actor_cannot_verify() { /* ToolDisabled */ }
#[test] fn list_unverified_filters() { /* by source_record; by created_by + changed_since; verified rows are absent */ }
// integrity.rs
#[test] fn fresh_and_retracted_data_is_clean() { /* after writes and a retract: integrity_check is empty */ }
#[test] fn dangling_polymorphic_link_is_found() { /* raw-insert an identifier with subject_id 'missing' -> 1 line naming identifier */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement**
- [x] **Step 4: Run tests** — expected: 14 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker-store/src/ crates/complocker-store/tests/`. Message: `feat: add batch intake, record reads and review`

---

### Task 12: Finding properties

**Files:**
- Create: `crates/complocker-store/src/find.rs`
- Test: `crates/complocker-store/tests/find.rs`

**Interfaces:**
- Consumes: `address_keys`, `area_agreement`, `name_normalized`, `rank`, `haversine_meters`.
- Produces:

```rust
pub struct PropertyQuery { pub address: Option<AddressInput>, pub parcel: Option<ParcelInput>,
    pub identifier: Option<IdentifierInput>, pub latitude: Option<f64>, pub longitude: Option<f64>, pub name: Option<String> }
pub struct Candidate { pub property_id: Id, pub reason: MatchReason, pub confidence: Confidence,
    pub distance_meters: Option<f64>, pub name: Option<String>, pub address: Option<String>,
    pub parcel_ids: Vec<Id>, pub summary: String }
impl Store { pub fn find_property(&mut self, query: &PropertyQuery) -> Result<Vec<Candidate>, StoreError>; }
```

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn finds_by_parcel_across_formatting() { /* stored "17-0106-0005-012-3"; query "17 0106 0005 0123" -> Parcel, High; parcel_ids has 1 */ }
#[test] fn finds_by_address_variant() { /* stored "1200 Peachtree St NE, Atlanta, GA 30309"; query "1200 Peachtree Street Northeast, Atlanta, GA 30309" -> Address, Medium */ }
#[test] fn finds_by_address_when_only_one_side_has_a_postal_code() { /* query "1200 Peachtree St NE, Atlanta, GA" -> Address, Medium */ }
#[test] fn street_only_match_is_low_confidence() { /* query "1200 Peachtree St NE" -> AddressStreetOnly, Low */ }
#[test] fn conflicting_postal_code_is_not_a_match() { /* query "... Atlanta, GA 30318" -> no candidate */ }
#[test] fn unit_mismatch_is_not_an_address_match() { /* query "... Suite 1400" against a property stored without a unit -> no Address candidate */ }
#[test] fn insufficient_address_matches_nothing() { /* query "Peachtree St, Atlanta" -> empty */ }
#[test] fn finds_by_name_at_low_confidence() { /* stored name "Midtown Tower"; query name "MIDTOWN TOWER" -> Name, Low; "Tower" -> none */ }
#[test] fn nearby_is_low_confidence_and_bounded() { /* 30 m away -> Nearby, Low, distance ≈ 30; 80 m -> none */ }
#[test] fn merged_property_resolves_to_its_survivor() { /* P1.merged_into_id = P2; a parcel hit on P1 returns P2 once */ }
#[test] fn summary_counts_evidence() { /* "2 sales, 1 lease, 1 observation" */ }
#[test] fn universal_parcel_id_ranks_like_a_parcel_match() { /* identifier {scheme:"universal_parcel_id", value:"urn:reso:upi:2.0:US:13121:17010600050123"} stored on the parcel -> Parcel, High; it never creates or merges a property by itself */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement.** Every step runs; all hits go to `rank`:

```rust
// 1. identifier: live identifier rows, subject_kind 'property', matching (scheme, namespace, value_normalized) -> Identifier
//    an identifier whose subject is a parcel (the universal parcel id, scheme 'universal_parcel_id') -> property_parcel -> Parcel
// 2. parcel: parcel rows on (jurisdiction_code, parcel_number_normalized) -> property_parcel -> Parcel
// 3. address: rows with match_scheme = MATCH_SCHEME, the query's country and street_key; for each, area_agreement
//    with the query keys: Agree -> Address; Unknown -> AddressStreetOnly; Conflict -> no hit
// 4. name: property.name_normalized == name_normalized(query.name) -> Name
// 5. nearby: with latitude and longitude, properties inside ±0.0006° latitude and ±0.0006°/cos(latitude) longitude, then
//    haversine_meters <= NEARBY_RADIUS_METERS -> Nearby with the distance
// Skip soft-deleted rows; replace each property by its survivor, following merged_into_id for at most 8 hops.
```

- [x] **Step 4: Run tests** — expected: 12 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker-store/src/find.rs crates/complocker-store/src/lib.rs crates/complocker-store/tests/find.rs`. Message: `feat: add property finding`

---

### Task 13: Projections, resolved state and search

**Files:**
- Create: `crates/complocker-store/src/projection.rs`, `search.rs`
- Modify: `crates/complocker-store/src/store.rs` (the refresh hook), `records.rs` (`derived` on `get_record`)
- Test: `crates/complocker-store/tests/projection.rs`, `tests/search.rs`

**Interfaces:**
- Consumes: `resolve`, `sale_metrics`, `lease_metrics`, `Transaction::touch`.
- Produces:

```rust
pub struct SearchQuery { pub kind: Option<Kind>, pub property_id: Option<Id>,
    pub standard_status: Option<StandardStatus>, // optional listing filter for the Task 21 export
    pub date_from: Option<PartialDate>, pub date_to: Option<PartialDate>, pub include_undated: bool,
    pub currency: Option<Currency>, pub amount_minimum: Option<Money>, pub amount_maximum: Option<Money>,
    pub amount_basis: Option<RentBasis>, pub amount_period: Option<RentPeriod>,
    pub building_area_minimum: Option<Area>, pub building_area_maximum: Option<Area>,
    pub land_area_minimum: Option<Area>, pub land_area_maximum: Option<Area>,
    pub near: Option<Near>, pub text: Option<String>, pub exact_state_only: bool,
    pub per_area_unit: Option<AreaUnit>,         // unit for derived price per building area; default: the reported unit
    pub limit: Option<i64> }                     // default 25; 1 to 100 when given. SearchQuery: Default
pub struct Near { pub latitude: f64, pub longitude: f64, pub radius_meters: f64 }   // an object on the wire, not an array
impl Store {
    pub fn resolve_for(&mut self, kind: Kind, evidence_id: &Id, allow_later: bool) -> Result<ResolvedState, StoreError>;
    pub fn rebuild_projections(&mut self) -> Result<usize, StoreError>;       // rows written to comparable_index
    pub fn search_records(&mut self, query: &SearchQuery) -> Result<Vec<serde_json::Value>, StoreError>;
}
pub(crate) fn refresh_property(transaction: &mut Transaction<'_>, property: &Id) -> Result<(), StoreError>;
```

Behaviour fixed here:
- **Target date per kind** (first that is set): sale `close_date`, `purchase_contract_date`; lease `commencement_date`, `execution_date`; listing `on_market_date`, `listing_contract_date`, `purchase_contract_date`; rent observation `observed_date`; operating statement `period_end_date`; transfer `recorded_date`, `instrument_date`; assessment the year `tax_year`. None set: the target is undated.
- **`refresh_property`** deletes and rewrites, for one property, its `resolved_state`, `comparable_index` and `search_full_text` rows, each carrying `locker_id`. It is called by `Store::write` for every touched property before commit. A property that is the parent of others also refreshes its children.
- **`comparable_index` columns.** `amount` with `amount_basis` and `amount_period`: sale price (no basis); lease starting rent with its basis and period; listing list price for `for_sale`, asking rent with basis and period for `for_lease`; rent observation rate with basis and period; statement net operating income; transfer consideration; assessment assessed total. `building_area_square_meters` and `land_area_square_meters` are the only converted values in the database: each is `to_square_meters` of the resolved value and its unit. The primary structure is the in-scope structure of kind `building` or `dwelling` with the lowest `ordinal`, else the lowest `ordinal` of any kind. `building_area_square_meters` is the first resolved of its `building_area_total`, `living_area`, `finished_area`, `above_grade_finished_area`, `rentable_area` (a summed value counts); `land_area_square_meters` is the site's `lot_size_area`; `bedrooms` is `bedrooms_total`; `unit_count` is `number_of_units_total`. `state_status` is the resolver's status. `event_date` is NULL when undated.
- **`search_full_text.body`** joins the property name, address `unparsed_address`, party names and remarks.
- **On open**, when `local_metadata.resolver_version` differs from `RESOLVER_VERSION`, `rebuild_projections` runs and the key is updated.
- **`search_records`** is a boxed query on `comparable_index` for the store's locker.
  - When given, `standard_status` selects only live listings with that status in this locker before applying the result limit.
  - Amount filters require `kind` and `currency`; for lease and rent observation they also require `amount_basis` and `amount_period`. For listings, both omitted matches rows with no basis (for-sale prices) and both given matches asking rents; one without the other is `MissingRequired`. A missing one is `MissingRequired` at its name with the hint "Amounts are compared only within one currency, basis and period." Rows are matched on all of them; nothing is converted.
  - Undated rows are excluded when a date bound is given unless `include_undated`.
  - `text` uses `diesel::sql_query` against `search_full_text`, as a bound parameter in which every whitespace-separated token is wrapped in double quotes with inner quotes doubled, so `C-3` or `O'Brien` is a phrase and never a syntax error; `near` applies a bounding box in SQL and `haversine_meters` in Rust; area bounds are given as `{value, unit}` in any unit and go through `to_square_meters` before comparing with `building_area_square_meters` (land bounds with `land_area_square_meters`). Bounds are inclusive with a relative tolerance of 1e-9, so a bound equal to the stored value in another unit includes the row. `limit` defaults to 25 and must be 1 to 100 when given.
  - Each result: `{kind, id, property_id, space_id, event_date, property_name, address, source_record_id, source_name, currency, amount, amount_basis, amount_period, building_area, land_area, year_built, state_status, review_status, derived}`, with areas as `{value, unit}` exactly as reported (read from the resolved state, not from the normalized copy) and `derived` from `sale_metrics` or `lease_metrics`. `address` is the primary address on one line and `source_name` the source's name, so a list of results can be shown without one more call per row.
- **`get_record`** for a sale or lease gains the same `derived` object. `Store::get_record_with(kind, id, per_area_unit: Option<AreaUnit>, allow_later: bool)` takes the same unit choice and whether later observations may fill gaps. Following spec §5.3 rule 6, `get_record` uses `None` and `false`. Search projections also exclude later observations by default.

- [x] **Step 1: Write the failing tests**

```rust
// projection.rs
#[test] fn sale_without_its_own_observation_carries_state_forward() {
    // observation 2020-03-14 (gross area 48200 square_feet, year 1987); sale 2025-03-14, $12,500,000
    // -> comparable_index: kind 'sale', amount 125_000_000_000, building_area_square_meters ≈ 4477.926528, year_built 1987,
    //    state_status 'carried', locker_id set
}
#[test] fn backdated_observation_updates_search_in_the_same_transaction() {
    // sale 2025-03-14 written first (state_status 'none'); then an observation dated 2024-01-10 is written
    // -> immediately: state_status 'carried', building area present. Close and reopen the file: unchanged,
    //    and equal to the result of rebuild_projections().
}
#[test] fn property_rename_updates_text_search() { /* update_property name "Midtown Tower" -> "Peachtree Center"; text "center" finds the sale */ }
#[test] fn undated_event_is_indexed_as_undated() { /* listing with no dates -> event_date NULL, state_status 'undated' */ }
#[test] fn retract_removes_the_index_row() { /* 0 comparable_index rows for it */ }
#[test] fn resolver_version_change_rebuilds_on_open() { /* set local_metadata resolver_version "0", delete comparable_index rows, reopen -> rows back */ }
#[test] fn resolve_for_sums_units() { /* 3 suites with rentable areas, building without -> structure rentable_area present, summed_units 3 */ }
// search.rs
#[test] fn amount_filter_needs_kind_and_currency() { /* amount_minimum alone -> MissingRequired at "kind" and "currency" */ }
#[test] fn rent_filter_needs_basis_and_period() {
    // leases: 38.50 per_square_foot/year and 5000.00 total/month. Filter 30-40 per_square_foot year USD -> only the first;
    // without amount_basis -> MissingRequired at "amount_basis"
}
#[test] fn currencies_are_not_mixed() { /* USD and CAD sales at the same number: USD filter returns one */ }
#[test] fn area_bounds_in_any_unit() { /* building_area_minimum {48200, square_feet} includes; {48201, square_feet} excludes; {4477, square_meters} includes */ }
#[test] fn exact_state_only_drops_carried_rows() { /* 0 rows */ }
#[test] fn date_bounds_exclude_undated_unless_asked() { /* include_undated false -> absent; true -> present */ }
#[test] fn text_and_radius_filters() { /* text "peachtree" finds it; near 100 meters includes; a point 5 kilometers away excludes */ }
#[test] fn results_carry_derived_metrics() { /* the 12.5M sale: derived.price_per_building_area == {"amount":"259.34","per":"square_feet"} */ }
#[test] fn limit_is_bounded() { /* Some(0) or Some(101) -> InvalidValue at "limit", expected "1 to 100"; None -> at most 25 rows; SearchQuery::default() is accepted */ }
#[test] fn text_search_survives_punctuation() { /* text "C-3" and text "O'Brien \"quoted\"" -> Ok, no database error */ }
#[test] fn land_bounds_and_requested_unit() {
    // the 0.85 acre sale: land_area_minimum {0.8, acres} includes; {3500, square_meters} excludes; {37026, square_feet} includes (0.85 acres exactly)
    // the 12.5M sale with per_area_unit square_meters -> derived.price_per_building_area {"amount":"2791.47","per":"square_meters"}
}
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement**
- [x] **Step 4: Run tests** — expected: 18 pass. Then `cargo test -p complocker-store` and `cargo check --target wasm32-unknown-unknown -p complocker-store`.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker-store/src/ crates/complocker-store/tests/`. Message: `feat: add projections, resolved state and search`

---

### Task 14: Public library start and command-line tool

The `complocker` crate is the one public surface (spec §5.10). This task creates it with what the command line needs; Part C adds one typed method per tool.

**Files:**
- Create: `crates/complocker/Cargo.toml`, `src/lib.rs`, `src/locker.rs`, `src/error.rs`
- Create: `crates/complocker-cli/Cargo.toml`, `src/main.rs`
- Test: `crates/complocker/tests/locker.rs`, `crates/complocker-cli/tests/command_line.rs`

**Interfaces:**
- Consumes: the `Store` API. Nothing outside `crates/complocker` uses `complocker-store` from here on.
- Produces:

```rust
// crates/complocker — Cargo features: default = []; `mcp` and `rest` are added in Parts C and D
#[non_exhaustive]
pub enum Error { Problems(Vec<Problem>), Database(String), Migration(String) }   // thiserror; From<StoreError>
impl Error { pub fn problems(&self) -> &[Problem]; }                             // empty unless Problems
pub struct Caller { pub kind: ActorKind, pub name: String, pub started_at: i64 }
pub struct Locker { /* Store, Caller, the caller's actor id */ }
impl Locker {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Locker, Error>;    // acts as the user, name "owner"
    pub fn open_in_memory() -> Result<Locker, Error>;
    pub fn acting_as(self, kind: ActorKind, name: &str) -> Result<Locker, Error>;
    pub fn set_caller(&mut self, caller: Caller) -> Result<(), Error>;          // the same, in place; adapters call it per request
    pub fn caller(&self) -> &Caller;
    pub fn catalog(&self) -> &Catalog;
    // reading (these two become tools in Part C)
    pub fn search_records(&mut self, query: &SearchQuery) -> Result<RecordList, Error>;
    pub fn list_unverified(&mut self, query: &UnverifiedQuery) -> Result<RecordList, Error>;
    // owner only: never a tool, never reachable over MCP or REST
    pub fn verify_record(&mut self, kind: Kind, id: &Id, method: Option<&str>, note: Option<&str>) -> Result<(), Error>;
    pub fn define_attribute(&mut self, definition: &AttributeDefinition) -> Result<Id, Error>;
    pub fn set_setting(&mut self, key: &str, on: bool) -> Result<(), Error>;
    pub fn check_integrity(&mut self) -> Result<Vec<String>, Error>;
    pub fn rebuild_projections(&mut self) -> Result<usize, Error>;
}
pub struct UnverifiedQuery { pub source_record_id: Option<Id>, pub session: Option<SessionScope>, pub limit: Option<i64> }
pub enum SessionScope { Current }               // rows this caller created since Caller::started_at; resolved here, not in an adapter
pub struct RecordList { pub records: Vec<serde_json::Value>, pub count: usize }   // Serialize, JsonSchema, non_exhaustive
// lib.rs re-exports, and nothing else from the two implementation crates:
//   inputs (NewDocument, PropertyInput, ObservationInput, NewSale, NewLease, NewListing, NewRentObservation,
//   NewOperatingStatement, NewTransfer, NewAssessment and their parts), value types (Id, Money, Currency, Area,
//   Length, AreaUnit, LengthUnit, PartialDate), Kind, ActorKind, Problem, ProblemCode, Catalog, FieldDocumentation,
//   AttributeDefinition, BatchOptions, OnDuplicate, ItemResult, ItemStatus, Written, WriteStatus, PropertyQuery,
//   Candidate, SearchQuery, Near, UnverifiedQuery, SessionScope, and the vocabulary enums and amount types that appear in any public input (`Rate`, `RangeRate`, `AreaRange`, `LookupCode`, `StandardStatus`, ...). A test builds one value of every public input using only `complocker::` paths.
```

Behaviour fixed here:
- No public signature of `complocker` names a Diesel type, `Store`, `Transaction`, a row struct or `StoreError`.
- `verify_record` returns `Error::Problems` with one problem, code `tool_disabled` and path `""`, for every caller whose kind is not `user`. The rule is the store's (Task 11); the `Locker` only passes the caller on.
- `acting_as` finds or creates the actor; every write made through the `Locker` afterwards is recorded under it.
- `complocker` with default features builds for `wasm32-unknown-unknown`.

Binary `complocker` (crate `complocker-cli`, depending only on `complocker`) with `--database <path>` (default `./complocker.sqlite3`):

| Command | Does | Output |
|---|---|---|
| `init` | Opens (creating) the database | `Created <path>` or `Already initialised <path>` |
| `search [--kind K] [--text T] [--from D] [--to D] [--limit N]` | `Locker::search_records` | One JSON object per line |
| `unverified [--source ID] [--limit N]` | `Locker::list_unverified` | One JSON object per line |
| `verify <kind> <id> [--method M] [--note N]` | `Locker::verify_record` | `Verified <kind> <id>` |
| `field add <table.key> --type T --label L --description D` | `Locker::define_attribute` | `Registered <table.key>` |
| `check` | `Locker::check_integrity` | `OK`, or one line per finding and exit code 1 |
| `rebuild` | `Locker::rebuild_projections` | `Rebuilt <count> rows` |

Part C adds `mcp` and `settings`; Part D adds `serve` and `call`.

- [x] **Step 1: Write the failing tests**

```rust
// crates/complocker/tests/locker.rs
#[test] fn open_acts_as_the_user() { /* caller().kind == ActorKind::User, name "owner"; reopening the same path finds the same actor */ }
#[test] fn acting_as_changes_who_writes() {
    // open_in_memory().acting_as(ActorKind::Import, "county-loader"); define_attribute(...) -> the field_definition row's
    // created_by is an actor of kind 'import' named "county-loader"
}
#[test] fn automated_callers_cannot_verify() {
    // acting_as(ActorKind::Mcp, "mcp:test").verify_record(Kind::Sale, &id, None, None) -> Error::Problems, code ToolDisabled
}
#[test] fn store_errors_become_problems() { /* define_attribute for "sale.condition" -> Error::Problems, problems()[0].code == NotAFact */ }
// crates/complocker-cli/tests/command_line.rs (spawn the built binary on a temporary database)
#[test] fn init_is_idempotent() { /* "Created", then "Already initialised"; exit 0 both */ }
#[test] fn check_reports_ok_on_fresh_database() { /* stdout "OK\n", exit 0 */ }
#[test] fn verify_moves_a_record_out_of_unverified() { /* seed one sale with `complocker-store` directly (a dev-dependency of this test; the typed record methods arrive in Part C); listed; verify; no longer listed */ }
#[test] fn field_add_refuses_a_rating() { /* `field add sale.condition ...` -> exit 1, stderr mentions ratings */ }
#[test] fn unknown_kind_is_a_usage_error() { /* `verify nonsense x` -> exit code 2 */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement the `complocker` crate, then `main.rs` with `clap` derive**
- [x] **Step 4: Run the whole workspace** — `cargo test --workspace`; expected: all pass (9 new). `cargo check -p complocker --target wasm32-unknown-unknown`.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker/ crates/complocker-cli/ Cargo.toml`. Message: `feat: add public library crate and command-line tool`

---

## Self-review notes

- **Spec coverage in Part B:** §5.1 provenance, deterministic ids, change log → Tasks 7–10. §5.4 store-side integrity and the polymorphic-link pass → Tasks 8, 10, 11. Property waterfall → Task 12. Resolver use, projections, search → Task 13. §5.8 CLI and §5.10 public library start → Task 14.
- **Not built by design:** an R*Tree (search uses the `latitude`/`longitude` index and a bounding box), merge operations (only following `merged_into_id`), and `artifact` storage.
