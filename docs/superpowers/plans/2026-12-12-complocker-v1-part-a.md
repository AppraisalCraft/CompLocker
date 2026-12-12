# CompLocker v1 Implementation Plan — Part A: spike, schema and the pure core

> Checked checkpoints record the file list and suggested message. All commits are deferred until owner approval. Task 1 passed P1–P5, so Steps 5 and 6 do not apply. The Task 4A subset was generated and verified. Its commit is deferred.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A proven storage stack, the v1 migrations, and a tested pure-Rust core: value types, typed record inputs with their generated schemas, address matching rules, the state resolver and derived metrics.

**Architecture:** `complocker-core` has no I/O and no SQL. It defines every record an outside caller can write as a typed input struct; the struct, with its doc comments and examples, is the one definition of each field, and JSON Schemas are generated from it. `complocker-store` (Part B) is the only crate that touches SQLite. The public `complocker` crate (Parts B to D) wraps the store in one typed method per tool and exposes it to agents over MCP and to scripts over REST.

**Tech Stack:** Rust 1.97 (edition 2024), Diesel 2.4.1 + diesel_migrations 2.4.0 on SQLite, uuid 1.29, jiff 1.1, rust_decimal 1.43, serde, schemars 1.2, toml 1.2. Field and lookup names for residential data come from a generated subset of RESO Data Dictionary 2.1.

**Spec:** `docs/superpowers/specs/2026-12-12-complocker-v1-schema-design.md` and its DDL `docs/superpowers/specs/2026-12-12-complocker-v1-schema.sql`. Part B: `2026-12-12-complocker-v1-part-b.md` (store and CLI). Part C: `2026-12-12-complocker-v1-part-c.md` (MCP and end-to-end test).

## Global Constraints

These apply to Parts A to D.

- **Pinned versions** (checked on crates.io 2026-12-12): `diesel = "=2.4.1"` (features `sqlite`, `returning_clauses_for_sqlite_3_35`, `64-column-tables`), `diesel_migrations = "=2.4.0"`, `libsqlite3-sys = "=0.38.2"` (feature `bundled`), `uuid = "1.29"` (features `v5`, `v7`, `serde`; plus `js` on wasm), `jiff = "1.1"` (plus `js` on wasm), `rust_decimal = "1.43"`, `serde = "1.0"`, `serde_json = "1.0"`, `schemars = "1.2"`, `toml = "1.2"`, `thiserror = "2.0"`, `sha2 = "0.11"`, `clap = "4.6"`. `diesel_cli` 2.4.1 is a developer tool only.
- **Compatibility:** stay compatible with common `rusqlite`/`libsqlite3-sys` versions (0.38.x). Do not raise `libsqlite3-sys` above 0.38.x.
- **Browser target:** `complocker-core` and `complocker-store` must pass `cargo check --target wasm32-unknown-unknown`.
- **Only `complocker-store` depends on Diesel.** Core types have no database traits; row structs in the store hold plain `String`, `i64`, `f64`, `bool` and convert at the boundary.
- **One definition per field.** A field's name, type, description and example live on its input struct in `complocker-core`. Nothing else restates them; schemas, discovery output and validation are derived.
- **Facts only:** no column, attribute key, feature category or fixture stores a condition, quality, view, location, functional-utility, effective-age, building-class or market-rent value. Attribute keys must be registered; there is no free-form escape.
- **Every observation and evidence row cites a `source_record_id`.** New rows land with `review_status = 'unverified'`.
- **Storage conventions** (spec §5.1): money is `i64` holding exact integer ten-thousandths of the row's currency (the name carries no suffix), with a per-row `currency`; an area or length is the `f64` the source reported, with its unit in the `<name>_unit` column beside it, and is never converted in a fact table (cross-unit search uses normalized copies in the local `comparable_index`); percent is `f64` percentage points; dates are `YYYY-MM-DD` text with a precision column; system times (every column ending in `_at`) are `i64` Unix epoch milliseconds.
- **Integrity lives in the DDL and in `complocker-store`.** No triggers.
- **Writes:** every write transaction is `BEGIN IMMEDIATE`; every connection sets `foreign_keys = ON` and `busy_timeout = 5000`.
- **Clock:** the only time source is `complocker_core::clock::now_milliseconds()`. No `std::time::SystemTime`.
- **Licence:** Elastic License 2.0; every crate sets `license-file = "../../LICENSE"`.
- **Public repository.** In code, comments, docs, test data and commit messages: do not name any other product or application this library might be embedded in, any other repository or prior design it drew on, any AI model, assistant or review process, any commercial packaging (plans, pricing levels, paid features), or hosted sync and multi-user sharing as a product. Describe needs generically ("embeddable as a library", "replication-friendly").
- **Naming from the RESO Data Dictionary.** Residential columns and fields use RESO Data Dictionary 2.1 names converted to snake_case (`close_price`, which holds exact integer ten-thousandths of the row's currency, `living_area` with `living_area_unit`, `bedrooms_total`). Lookup values are stored in snake_case and are open: an unknown value is kept, never refused. Lease, operating-statement, transfer, assessment and international address fields keep house names.
- **Names.** Identifiers are spelled out in full words, with no storage suffixes. Allowed short tokens: `id`, `url`, `json`, `sql`, `uuid`, `http`, `mcp`, `pdf`, `csv`, `mls`, `cli`, `yn`, and the Rust convention `xtask`. A name derived from the data dictionary is exactly the mechanical snake_case of the dictionary name (`mls_status`, `mls_area_major`, `buyer_agent_aor`, `pool_private_yn`, `street_dir_prefix`): no acronym is expanded and `YN` is kept, because the dictionary pairs `Heating` with `HeatingYN`. Where a house name is used instead of the mechanical one, the route says so (`fit = "renamed"`). Names that are not from the dictionary stay spelled out. Task 2 lints the migrations for this.
- **Trademark.** Never write "RESO compliant", "RESO compatible", "RESO certified", "RESO-ready" or similar, never use a RESO logo, and never put "reso" in a crate, binary, command, package or module name. Where the dictionary is mentioned, use the disclaimer in spec §5.9 word for word. Data labels such as the identifier scheme `reso_listing_key` are allowed.
- **Source remarks are not stored.** `remarks` columns hold the user's own note about a record.
- **Commits:** nobody runs `git commit` or `git push` without the owner's explicit OK at that moment. Each task ends with a Checkpoint listing files to stage and a suggested message: type prefix, imperative, 60 characters or fewer, no co-author trailer and no tool attribution.
- **Browsers:** use a browser and driver that are already installed. Never download or install either, and do not change system settings to enable one. If none is usable, record NOT RUN and stop for the owner.

## Review Focus

Inputs the spec implies but does not spell out. Each has a test in the task named.

1. **Money with more than four decimals, or at the edge of `i64`.** Rejected with a problem, never rounded or wrapped (Task 3, `money_rejects_excess_precision_and_overflow`, `money_extremes_print_exactly`).
2. **The same address with and without a postal code.** One document gives a ZIP, the next gives only the city. They must still match (Task 4, `street_matches_when_one_side_lacks_postal`).
3. **A fact with no field for it.** An unregistered attribute, or a rating smuggled in as one, is refused with a usable hint (Task 5, `unregistered_attribute_is_unknown_field`, `rating_as_attribute_is_not_a_fact`).
4. **A month-precision sale next to a day-precision observation in the same month.** The sale must not inherit it (Task 6, `partial_date_does_not_inherit_inside_its_interval`).
5. **A record with no date at all.** It resolves nothing by date and says so, instead of failing (Task 6, `undated_target_uses_only_its_linked_observation`).

## File structure

```
Cargo.toml                         workspace; members = crates/*; exclude = ["spikes"]; xtask is a member
rust-toolchain.toml                channel = "1.97.0", targets = ["wasm32-unknown-unknown"]
diesel.toml
spikes/storage-wasm/               throwaway (Task 1)
migrations/sqlite/2026-12-12-000000_initial/{up,down}.sql
migrations/sqlite/2026-12-12-000001_local/{up,down}.sql
registry/catalog.toml              attribute keys, house feature categories, refused names
registry/standards/data_dictionary/  routing.toml, data-dictionary-2.1-subset.json (generated), NOTICE.md
xtask/                             generator: cargo xtask gen-standards
crates/complocker-core/src/
  lib.rs clock.rs id.rs money.rs units.rs date.rs vocabulary.rs problem.rs
  address.rs matching.rs data_dictionary.rs
  input/{mod,amounts,property,observation,evidence}.rs
  catalog.rs validate.rs
  resolver.rs derived.rs
crates/complocker-store/           Task 2 creates the crate with migrations and schema.rs; Part B fills it
```

---

### Task 1: Throwaway spike — the storage stack in a real browser

This task decides the storage stack. Nothing from it is reused; only `RESULT.md` is kept.

**Files:**
- Create: `spikes/storage-wasm/Cargo.toml` (own empty `[workspace]` table; cargo features `diesel-stack` (default) and `fallback-stack`)
- Create: `spikes/storage-wasm/migrations/2026-12-12-000000_spike/{up,down}.sql`, `spikes/storage-wasm/refinery/V1__spike.sql` (same SQL)
- Create: `spikes/storage-wasm/src/lib.rs`, `tests/native.rs`, `tests/web.rs`, `RESULT.md`

**Interfaces:**
- Produces: `spikes/storage-wasm/RESULT.md` with PASS, FAIL or NOT RUN for each check, the browser and driver name and version used, and the chosen stack. Every later task reads it.

Dependencies. Diesel stack: `diesel`, `diesel_migrations` as pinned. Native: `libsqlite3-sys = "=0.38.2"` (`bundled`), `rusqlite = "=0.40.2"` (`bundled`). Wasm: `sqlite-wasm-rs = "=0.5.5"`, `rusqlite = "=0.40.2"` with `default-features = false, features = ["ffi-sqlite-wasm-rs"]`, `jiff` with `js`, `wasm-bindgen-test = "=0.3.80"` (runner from `wasm-bindgen-cli` 0.2.130). `rusqlite` 0.40.2 requires `sqlite-wasm-rs ^0.5.1` and Diesel accepts `>=0.4, <0.7`, so 0.5.5 is the version both can share. Fallback stack: `rusqlite` as above plus `refinery = { version = "0.10", default-features = false, features = ["rusqlite"] }`.

The spike migration exercises what the real DDL relies on:

```sql
CREATE TABLE parent (id TEXT PRIMARY KEY NOT NULL, owner TEXT NOT NULL);
CREATE UNIQUE INDEX parent_id_owner_unique ON parent (id, owner);
CREATE TABLE probe (
  id TEXT PRIMARY KEY NOT NULL, owner TEXT NOT NULL, parent_id TEXT,
  amount BIGINT NOT NULL, square_meters DOUBLE NOT NULL,
  attributes TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object'),
  FOREIGN KEY (parent_id, owner) REFERENCES parent (id, owner) DEFERRABLE INITIALLY DEFERRED);
CREATE VIRTUAL TABLE probe_full_text USING fts5(reference UNINDEXED, body);
```

`src/lib.rs` exposes one function per stack, `pub fn run_checks(connection) -> Result<(), String>`, which with `foreign_keys = ON`:

1. runs the embedded migration;
2. inserts `amount = 9_007_199_254_740_993`, `square_meters = 171.870624` and reads back exactly those values;
3. confirms `attributes = 'null'` is rejected;
4. inside a transaction, inserts a `probe` with a missing parent and confirms the INSERT succeeds and the COMMIT fails;
5. inserts into `probe_full_text` and gets one row from `MATCH 'peachtree'`;
6. confirms `jiff::Timestamp::now().as_millisecond() > 1_700_000_000_000`.

| Check | Pass means |
|---|---|
| P1 | `run_checks` passes with Diesel on native SQLite |
| P2 | `rusqlite` opens a database in the same native binary; `cargo tree -i libsqlite3-sys` shows one `0.38.2` |
| P3 | `run_checks` passes with Diesel on `wasm32-unknown-unknown` **in a browser** |
| P4 | `rusqlite` opens a database in the same wasm binary; `cargo tree --target wasm32-unknown-unknown -i sqlite-wasm-rs` shows one version |
| P5 | In a browser, a database opened on a persistent storage backend still holds its row after the page is reloaded. An in-memory pass does not count. |
| F1–F5 | The same five with `--no-default-features --features fallback-stack` (refinery migration, rusqlite queries) |

- [x] **Step 1: Write the migration, `run_checks` for the Diesel stack, and `tests/native.rs`** (`diesel_checks_native`, `rusqlite_links_native`).
- [x] **Step 2: Run native** — `cd spikes/storage-wasm && cargo test --test native && cargo tree -i libsqlite3-sys`. Expected: 2 pass, one `libsqlite3-sys v0.38.2`.
- [x] **Step 3: Write `tests/web.rs`** with `wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);` at the top, and the same two tests on `:memory:`. Read the `sqlite-wasm-rs` 0.5.5 README for any initialisation call, and the `wasm-bindgen-test` guide's browser section for how the runner finds a driver.
- [x] **Step 4: Run in a browser** — `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner cargo test --target wasm32-unknown-unknown --test web`, pointing the runner at an installed driver. Record browser and driver versions. A run that did not open a browser does not count. No usable browser or driver: record P3 and P4 as NOT RUN and stop for the owner.
- [x] **Step 4a: Prove persistence (P5).** Read the `sqlite-wasm-rs` 0.5.5 README for its persistent storage backends (origin-private file system, IndexedDB) and which of them needs a worker. Add `persists_across_reload` to `tests/web.rs`: open a named, persistent database; count the rows in `probe`; insert one. Run it, reload the page in the same browser profile (or run the test a second time against the same profile), and require that the second run counts 1 row before inserting. Record in `RESULT.md` the backend used, whether it ran in a worker, and how the reload was done. If the driver gives every run a fresh profile, do the reload inside one run and say so.
- [ ] **Step 5: If P3 or P4 fails, isolate.** Remove `rusqlite` and its test from the wasm target, set `sqlite-wasm-rs = "=0.6.3"`, rerun Step 4, and record whether Diesel alone works.
- [ ] **Step 6: If P3, P4 or P5 failed, prove the fallback.** Implement `run_checks` for the fallback stack and run Steps 2, 4 and 4a with `--no-default-features --features fallback-stack`. Record F1–F5.
- [x] **Step 7: Write `RESULT.md` and apply the gate.**

**Decision gate.**
- P1–P5 pass: continue with Diesel.
- P1 or P2 fails: stop and report; the plan's premise is wrong.
- P3, P4 or P5 fails and F1–F5 pass: switch to `rusqlite` 0.40.2 with `refinery` 0.10 over the same DDL, with the changes below.
- P3, P4 or P5 fails and any of F1–F5 fails (a browser build that cannot keep its data is not usable): stop for the owner with `RESULT.md`. Do not choose another stack unasked.

| Task | Change under the fallback |
|---|---|
| 2 | Migrations become `migrations/sqlite/V1__initial.sql` and `V2__local.sql`, embedded with `refinery::embed_migrations!`. No `down.sql`, `diesel.toml` or `schema.rs`. |
| 7–13 (Part B) | Repositories use hand-written SQL with the same public signatures; row structs are mapped by hand. |
| 3–6, 14, Part C | Unchanged. |

- [x] **Step 8: Checkpoint** — Stage: `spikes/storage-wasm/`. Message: `chore: add storage stack spike for native and wasm`

---

### Task 2: Workspace and migrations

**Files:**
- Create: `Cargo.toml`, `rust-toolchain.toml`, `diesel.toml`
- Create: `migrations/sqlite/2026-12-12-000000_initial/up.sql` (byte-for-byte copy of the spec SQL file), `down.sql`
- Create: `migrations/sqlite/2026-12-12-000001_local/up.sql`, `down.sql`
- Create: `crates/complocker-core/Cargo.toml`, `src/lib.rs` (empty), `crates/complocker-store/Cargo.toml` (depends on `complocker-core`), `src/lib.rs`, `src/schema.rs`
- Test: `crates/complocker-store/tests/migration.rs`

**Interfaces:**
- Produces: `complocker_store::MIGRATIONS: EmbeddedMigrations`; `complocker_store::schema` (generated).

`000001_local/up.sql`, the device-local tables that are never replicated:

```sql
CREATE TABLE local_metadata (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
CREATE TABLE resolved_state (
  id TEXT PRIMARY KEY NOT NULL,            -- '<kind>:<evidence_id>'
  locker_id TEXT NOT NULL, property_id TEXT NOT NULL,
  as_of_date TEXT,                         -- NULL when the event has no date
  resolver_version INTEGER NOT NULL, state TEXT NOT NULL);
CREATE INDEX resolved_state_property_index ON resolved_state (property_id);
CREATE TABLE comparable_index (
  id TEXT PRIMARY KEY NOT NULL,            -- '<kind>:<evidence_id>'
  locker_id TEXT NOT NULL, kind TEXT NOT NULL, evidence_id TEXT NOT NULL,
  property_id TEXT NOT NULL, space_id TEXT,
  event_date TEXT, currency TEXT,
  amount BIGINT, amount_basis TEXT, amount_period TEXT,
  latitude DOUBLE, longitude DOUBLE,
  building_area_square_meters DOUBLE, land_area_square_meters DOUBLE,   -- normalized copies for filtering across units; fact tables keep value and unit
  year_built INTEGER, bedrooms INTEGER, unit_count INTEGER,
  state_status TEXT NOT NULL,              -- exact | carried | later | none | undated
  review_status TEXT NOT NULL);
CREATE INDEX comparable_index_kind_date_index ON comparable_index (locker_id, kind, event_date);
CREATE INDEX comparable_index_property_index ON comparable_index (property_id);
CREATE VIRTUAL TABLE search_full_text USING fts5(record_reference UNINDEXED, locker_id UNINDEXED, property_id UNINDEXED, body);
```

`diesel.toml`: `file = "crates/complocker-store/src/schema.rs"`, `sqlite_integer_primary_key_is_bigint = true`, and a filter excluding `search_full_text` and its shadow tables.

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn migrations_create_expected_tables() { /* 37 replicated + 3 local ordinary tables, plus search_full_text */ }
#[test] fn text_primary_keys_reject_null() { /* INSERT INTO locker (id, ...) VALUES (NULL, ...) fails; same for property */ }
#[test] fn schema_rejects_known_bad_rows() { /* one assertion per row below, each run in autocommit */ }
#[test] fn deferred_keys_fail_at_commit() {
    // BEGIN; insert a sale on property P citing property Q's observation -> the INSERT succeeds; COMMIT fails
}
#[test] fn down_migrations_leave_no_tables() { /* revert all, then 0 user tables */ }
#[test] fn no_banned_abbreviations_in_migrations_or_schema() {
    // scans both `up.sql` files and the generated `src/schema.rs` with `banned_words`; for each file the result must be empty,
    // and the failure message names the file and the offending words, so `close_price_amt` or `created_at_ms` fails with ["amt"] or ["ms"]
}
#[test] fn abbreviation_lint_catches_what_it_bans() {
    // banned_words("close_price_amt BIGINT") == ["amt"]; banned_words("created_at_ms") == ["ms"]; banned_words("rate_pct, area_sqm") == ["pct", "sqm"];
    // banned_words("close_price, living_area_unit, json_valid(attributes), id, -- noi in a comment") is empty (comments are skipped, whole words only)
    // banned_words("mls_status, pool_private_yn, heating_yn, complocker-cli") is empty (allowed tokens)
}
```

The lint helper lives in `migration.rs`:

```rust
const BANNED: &[&str] = &["amt", "pct", "sqm", "sqft", "ms", "noi", "egi", "pgi", "ti", "cam", "grm", "yr", "mo", "qty", "num", "desc", "addr", "apn"];
const ALLOWED: &[&str] = &["id", "url", "json", "sql", "uuid", "http", "mcp", "pdf", "csv", "mls", "cli", "yn", "xtask"];   // universal tokens, never reported
// `mls` and `yn` are the data dictionary's own tokens (MlsStatus; HeatingYN beside Heating, which would collide if `yn` were dropped).
// banned_words(text): drop `--` comments, split what is left into words on every character that is not a letter or digit (so `_` ends a word), skip any word
//   that contains an upper-case letter (SQL keywords and Diesel type names), skip ALLOWED words, and return each remaining word found in BANNED.
//   Identifiers and quoted values (enum, lookup and unit codes) are both scanned. Whole words only: `description` and `amount` pass, `amt` does not.
fn banned_words(text: &str) -> Vec<String>;
```

`schema_rejects_known_bad_rows` asserts a database error for each: a sale with a nonexistent `listing_id`; `price_basis = 'portfolio_unallocated'` with no portfolio; `attributes = 'null'`; `currency = 'usd'`; `site_state.lot_size_area = -1`; a `lot_size_area_unit` with no `lot_size_area`; a lease whose `space_id` belongs to another property (fails at COMMIT); a listing `asking_rent_maximum` with no `asking_rent`; an observation `association_fee` with no frequency; a lease `effective_rent` with no `rent_basis`; a `frontage_length_unit` of `furlongs`; a `site_state.lot_size_area` with no `lot_size_area_unit`; a `lot_size_area_unit` of `yards`; a second live `site_state` for one observation; a `lease_term` with neither `from_date` nor `from_month`; a lease `rent` with no `rent_basis`; a `feature` with `subject_kind = 'site'` and a `subject_id`; `property.merged_into_id = id`; `source_record.byte_length = -1`; a `sale.special_listing_conditions` that is not a JSON array; a `listing.standard_status` of `sold`. It also asserts that re-adding a `site_state` after soft-deleting the first succeeds.

- [x] **Step 2: Run to verify failure** — `cargo test -p complocker-store --test migration`; expected: does not compile.
- [x] **Step 3: Create the workspace, copy the DDL, write both `down.sql` files, add `MIGRATIONS`**
- [x] **Step 4: Generate `schema.rs`** — `diesel migration run --database-url <scratch>/dev.db --migration-dir migrations/sqlite && diesel print-schema --database-url <scratch>/dev.db > crates/complocker-store/src/schema.rs`. Check that `sale.id` is `Text` (not `Nullable<Text>`), `sale.close_price` is `Nullable<BigInt>`, `site_state.lot_size_area` is `Nullable<Double>`, `property_address.is_primary` is `Bool`.
- [x] **Step 5: Run tests** — expected: 7 pass. Then `cargo check --target wasm32-unknown-unknown -p complocker-store`.
- [x] **Step 6: Checkpoint** — Stage: `Cargo.toml rust-toolchain.toml diesel.toml migrations/ crates/`. Message: `feat: add workspace and initial migrations`

---

### Task 3: Core value types

**Files:**
- Create: `crates/complocker-core/src/clock.rs`, `id.rs`, `money.rs`, `units.rs`, `date.rs`, `vocabulary.rs`, `problem.rs`
- Test: inline `#[cfg(test)]` modules

**Interfaces:**
- Produces:

```rust
// clock.rs
pub fn now_milliseconds() -> i64;                                    // jiff::Timestamp::now().as_millisecond()
// id.rs
pub struct Id(uuid::Uuid);                                 // Display, serde: lowercase hyphenated text
impl Id { pub fn new_v7() -> Id; pub fn parse(s: &str) -> Result<Id, Problem>;
          pub fn for_document(locker: &Id, sha256: &str) -> Id;
          pub fn derived(parent: &Id, kind: &str, locator: &str, role: &str) -> Id; }
pub fn normalize_locator(s: &str) -> String;               // lower-case, runs of whitespace -> one space, trimmed
// money.rs
pub struct Money(pub i64);                                // serde: decimal string
impl Money { pub fn parse(s: &str) -> Result<Money, Problem>; pub fn to_decimal_string(&self) -> String; }
pub struct Currency(String);                               // three upper-case letters; serde: string
// units.rs
pub enum AreaUnit { SquareFeet, SquareMeters, Acres, Hectares }   pub enum LengthUnit { Feet, Meters, Yards }
pub struct Area { pub value: f64, pub unit: AreaUnit }     // serde: {"value": 1850, "unit": "square_feet"}; value >= 0
                                                           // stored as given: `living_area` = value, `living_area_unit` = unit
pub struct Length { pub value: f64, pub unit: LengthUnit }
pub fn to_square_meters(value: f64, unit: AreaUnit) -> f64;   pub fn from_square_meters(square_meters: f64, unit: AreaUnit) -> f64;
pub fn to_meters(value: f64, unit: LengthUnit) -> f64;   pub fn from_meters(meters: f64, unit: LengthUnit) -> f64;
// date.rs
pub enum Precision { Day, Month, Quarter, Year }
pub struct PartialDate { pub start: jiff::civil::Date, pub precision: Precision }   // serde: string
impl PartialDate { pub fn parse(s: &str) -> Result<PartialDate, Problem>;
                   pub fn interval(&self) -> (jiff::civil::Date, jiff::civil::Date);
                   pub fn to_wire(&self) -> String; }      // "2024-06-15" | "2024-06" | "2024-Q2" | "2024"
// vocabulary.rs — closed vocabularies only: one enum per CHECKed enum in the DDL and per house vocabulary that guards
//   arithmetic, serde snake_case, each with as_str()/parse(): Method, ReviewStatus, SubjectKind, ActorKind,
//   OfferingType, SaleStatus, PriceBasis, StandardStatus (the nine storable values), LeaseType, TransactionType,
//   RentBasis, RentPeriod, AreaRateBasis (total|per_square_foot|per_square_meter), MonthYear, GrossRentKind, StatementBasis,
//   RateType, LeaseTermKind, EscalationType, LineCategory, ComponentKind, PartyKind, InstrumentType, ChangeOperation.
//   Open lookups from the data dictionary (property type, special listing conditions, common interest, ...)
//   are not enums; they are `LookupCode` strings checked through data_dictionary (Task 4A).
pub struct LookupCode(pub String);                         // a snake_case key; serde: string
// problem.rs
pub enum ProblemCode { UnknownField, MissingRequired, InvalidValue, UnitRequired, NotAFact, PropertyAmbiguous,
                       PossibleDuplicate, LocatorConflict, StaleRevision, NotFound, ToolDisabled, Unauthorized, Internal,   // the last two are used only by the remote adapters
                       NonStandardValue }                     // a note, never a rejection
pub struct Problem { pub code: ProblemCode, pub path: String, pub message: String,
                     pub expected: Option<String>, pub received: Option<serde_json::Value>, pub hint: Option<String> }
```

`Money`, `Currency`, `Area`, `Length` and `PartialDate` implement `schemars::JsonSchema` by hand, each adding an extension key `x-kind` (`money`, `currency`, `area`, `length`, `partial_date`) that Task 5's validator reads.

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn derived_ids_are_stable_and_distinct() {
    let document = Id::for_document(&locker, "AB12");
    assert_eq!(document, Id::for_document(&locker, "ab12"));
    assert_eq!(Id::derived(&document, "sale", "p. 3 #1", ""), Id::derived(&document, "sale", "P.  3 #1 ", ""));
    assert_ne!(Id::derived(&document, "sale", "p. 3 #1", ""), Id::derived(&document, "sale", "p. 3 #2", ""));
    assert_ne!(Id::derived(&document, "sale", "p. 3 #1", ""), Id::derived(&document, "sale", "p. 3 #1", "observation"));
}
#[test] fn money_parses_and_prints_exactly() {
    assert_eq!(Money::parse("425000.00").unwrap().0, 4_250_000_000);
    assert_eq!(Money::parse("24.375").unwrap().0, 243_750);
    assert_eq!(Money::parse("-0.50").unwrap().0, -5_000);
    assert_eq!(Money(243_750).to_decimal_string(), "24.375");
    assert_eq!(Money(-5_000).to_decimal_string(), "-0.50");
    assert_eq!(Money(4_250_000_000).to_decimal_string(), "425000.00");
}
#[test] fn money_rejects_excess_precision_and_overflow() {
    for bad in ["1.23456", "1e3", "$5", "", "8,250,000", "922337203685478"] {
        assert_eq!(Money::parse(bad).unwrap_err().code, ProblemCode::InvalidValue);
    }
}
#[test] fn money_extremes_print_exactly() {
    assert_eq!(Money(i64::MIN).to_decimal_string(), "-922337203685477.5808");
    assert_eq!(Money::parse("922337203685477.5807").unwrap().0, i64::MAX);
}
#[test] fn area_conversion_is_exact_and_reversible() {
    assert!((to_square_meters(1850.0, AreaUnit::SquareFeet) - 171.870624).abs() < 1e-9);
    assert!((from_square_meters(to_square_meters(48200.0, AreaUnit::SquareFeet), AreaUnit::SquareFeet) - 48200.0).abs() < 1e-6);
    assert_eq!(from_square_meters(192.90304, AreaUnit::SquareMeters), 192.90304);          // no rounding
    assert!((to_meters(10.0, LengthUnit::Yards) - 9.144).abs() < 1e-12);
    assert!((to_square_meters(0.85, AreaUnit::Acres) - 3439.82795904).abs() < 1e-8);
    assert_eq!(to_meters(10.0, LengthUnit::Feet), 3.048);
}
#[test] fn partial_dates_parse_with_precision() {
    let parse = |text| PartialDate::parse(text).unwrap();
    assert_eq!(parse("2021-06").interval(), (date(2021,6,1), date(2021,6,30)));
    assert_eq!(parse("2021-Q2").interval(), (date(2021,4,1), date(2021,6,30)));
    assert_eq!(parse("2021").interval(),    (date(2021,1,1), date(2021,12,31)));
    assert_ne!(parse("2021"), parse("2021-01-01"));                 // a year is not 1 January
    for s in ["2021-06-15", "2021-06", "2021-Q2", "2021"] { assert_eq!(parse(s).to_wire(), s); }
    for bad in ["2024-02-31", "2021-Q5", "06/2021", "21", "March 2025"] { assert!(PartialDate::parse(bad).is_err()); }
}
#[test] fn wire_types_round_trip_through_serde() { /* Money <-> "24.375"; Area <-> {"value":1850.0,"unit":"square_feet"}; PartialDate <-> "2021-Q2" */ }
```

- [x] **Step 2: Run to verify failure** — `cargo test -p complocker-core`.
- [x] **Step 3: Implement.** The parts the tests do not determine:

```rust
// id.rs
const NAMESPACE: Uuid = /* Uuid::new_v5(&Uuid::NAMESPACE_OID, b"complocker.v1"), written out as a constant */;
pub fn for_document(locker: &Id, sha256: &str) -> Id {
    Id(Uuid::new_v5(&NAMESPACE, format!("document|{locker}|sha256:{}", sha256.to_ascii_lowercase()).as_bytes()))
}
pub fn derived(parent: &Id, kind: &str, locator: &str, role: &str) -> Id {
    Id(Uuid::new_v5(&parent.0, format!("{kind}|{}|{role}", normalize_locator(locator)).as_bytes()))
}
// A document registered without a hash gets a UUIDv7; the store decides whether it is new (Part B Task 8).
```

```rust
// money.rs — parse: must match ^-?[0-9]+(\.[0-9]{1,4})?$ ; rust_decimal from_str_exact; checked_mul(10_000);
//   to_i64, None -> InvalidValue with hint "amount is too large".
// to_decimal_string: work on unsigned_abs(); integer part, then the 4 fractional digits with trailing zeros
//   trimmed down to a minimum of 2.
// units.rs — SQUARE_FEET 0.09290304, ACRES 4046.8564224, HECTARES 10_000.0, FEET 0.3048.
//   YARDS 0.9144. to_square_meters = value * factor; from_square_meters = value / factor, with no rounding (the unit's own value is returned
//   unchanged when the unit is already square meters or meters). Rounding happens once, on the final figure shown. These four functions are the only
//   conversion code in the project. Nothing written to a fact table goes through them. They are used where values
//   in different units meet: the comparable_index copies, search bounds, derived metrics and the resolver's unit sums.
//   The projection and the search bounds both call to_square_meters, so comparisons see identical bits.
// date.rs — "YYYY-MM-DD" Day; "YYYY-MM" Month; "YYYY-Qn" (n 1..=4) Quarter starting month 3n-2; "YYYY" Year.
//   Anything else -> InvalidValue, expected "YYYY-MM-DD, YYYY-MM, YYYY-Qn or YYYY".
```

- [x] **Step 4: Run tests** — expected: all pass. Then `cargo check -p complocker-core --target wasm32-unknown-unknown`.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker-core/`. Message: `feat: add core ids, money, units and dates`

---

### Task 4: Address keys and match ranking

**Files:**
- Create: `crates/complocker-core/src/address.rs`, `matching.rs`
- Test: inline

**Interfaces:**
- Produces:

```rust
// address.rs
pub struct AddressInput { pub country: String /* default "US" */, pub unparsed_address: Option<String>,
    pub street_number: Option<String>, pub street_dir_prefix: Option<String>, pub street_name: Option<String>,
    pub street_suffix: Option<String>, pub street_dir_suffix: Option<String>, pub unit_number: Option<String>,
    pub unit_type: Option<String>, pub city: Option<String>, pub sublocality: Option<String>,
    pub region: Option<String>, pub administrative_area: Option<String>, pub administrative_area_code: Option<String>,
    pub postal_code: Option<String>, pub latitude: Option<f64>, pub longitude: Option<f64>,
    pub geocode_accuracy: Option<String>, pub attributes: Attributes }   // serde + JsonSchema; every Option and collection is #[serde(default)]
pub struct AddressKeys { pub street_key: String, pub postal_key: Option<String>, pub locality_key: Option<String> }
pub const MATCH_SCHEME: &str = "simple-v2";
pub fn address_keys(a: &AddressInput) -> Option<AddressKeys>;       // None: no street number or no street name
pub enum AreaAgreement { Agree, Unknown, Conflict }
pub fn area_agreement(a: &AddressKeys, b: &AddressKeys) -> AreaAgreement;
pub fn name_normalized(name: &str) -> Option<String>;                     // upper-cased letters and digits; None if < 4 chars
// matching.rs
pub enum MatchReason { Identifier, Parcel, Address, AddressStreetOnly, Name, Nearby }
pub enum Confidence { High, Medium, Low }
pub struct Hit { pub property_id: Id, pub reason: MatchReason, pub distance_meters: Option<f64> }
pub const NEARBY_RADIUS_METERS: f64 = 50.0;
pub fn haversine_meters(from_latitude: f64, from_longitude: f64, to_latitude: f64, to_longitude: f64) -> f64;
pub fn rank(hits: Vec<Hit>) -> Vec<(Id, MatchReason, Confidence, Option<f64>)>;
```

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn address_variants_share_keys() {
    let keys_of = |text: &str| address_keys(&AddressInput { unparsed_address: Some(text.into()), ..Default::default() }).unwrap();
    let first = keys_of("1200 Peachtree Street NE, Suite 1400, Atlanta, GA 30309");
    let second = keys_of("1200 PEACHTREE ST NE #1400, Atlanta GA 30309-1234");
    assert_eq!(first.street_key, "1200 PEACHTREE ST NE|1400"); assert_eq!(first.street_key, second.street_key);
    assert_eq!(first.postal_key.as_deref(), Some("30309")); assert_eq!(first.locality_key.as_deref(), Some("ATLANTA GA"));
    assert_eq!(keys_of("1200 Peachtree St Northeast, Atlanta, GA 30309").street_key, "1200 PEACHTREE ST NE|");
}
#[test] fn five_digit_street_number_is_not_a_postal_code() {
    let short_number = keys_of("12345 Main St, Atlanta, GA");
    assert_eq!(short_number.street_key, "12345 MAIN ST|"); assert_eq!(short_number.postal_key, None);
}
#[test] fn street_matches_when_one_side_lacks_postal() {
    assert!(matches!(area_agreement(&keys_of("75 14th St NW, Atlanta, GA 30309"), &keys_of("75 14th Street NW, Atlanta, GA")), AreaAgreement::Agree));
}
#[test] fn area_parts_can_be_unknown_or_conflict() {
    assert!(matches!(area_agreement(&keys_of("75 14th St NW"), &keys_of("75 14th St NW, Atlanta, GA 30309")), AreaAgreement::Unknown));
    assert!(matches!(area_agreement(&keys_of("75 14th St NW, Atlanta, GA 30309"), &keys_of("75 14th St NW, Atlanta, GA 30318")), AreaAgreement::Conflict));
    assert!(matches!(area_agreement(&keys_of("75 14th St NW, Atlanta, GA"), &keys_of("75 14th St NW, Macon, GA")), AreaAgreement::Conflict));
}
#[test] fn insufficient_address_has_no_keys() { /* "Peachtree St, Atlanta, GA" and "Midtown Tower" -> None */ }
#[test] fn rank_keeps_strongest_reason_per_property_and_orders() {
    // hits: (A, Nearby 12m), (A, Address), (B, Parcel), (C, Nearby 40m), (D, Name), (E, AddressStreetOnly), (F, Nearby 8m)
    // -> [(B, Parcel, High), (A, Address, Medium), (E, AddressStreetOnly, Low), (D, Name, Low), (F, Nearby, Low, 8), (C, Nearby, Low, 40)]
}
#[test] fn haversine_matches_known_distance() { /* (33.7866,-84.3832) to (33.7870,-84.3832) ≈ 44.5 m ± 0.5 */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement.**

```rust
// address_keys (scheme "simple-v2")
// 1. If street_number and street_name are absent, parse unparsed_address: split on commas. Segment 0 is the street line.
//    Within it, a trailing token group starting APT|UNIT|STE|SUITE|# gives the unit. A later segment that starts
//    with one of those words also gives the unit. The remaining later segments are the locality tail.
// 2. Postal code: only from the locality tail (or the postal_code field): the last run of 5 digits, ignoring a
//    -NNNN suffix. For non-US countries: the postal_code field upper-cased with spaces removed, else None.
// 3. Locality: city and region fields, else from the tail with the postal code removed. Upper-case, letters and
//    digits only, single spaces: "ATLANTA GA". None when empty.
// 4. Street line: upper-case; replace every character that is not a letter, digit or '#' with a space; collapse.
//    Fold: STREET->ST AVENUE->AVE ROAD->RD DRIVE->DR BOULEVARD->BLVD LANE->LN COURT->CT PLACE->PL HIGHWAY->HWY
//    PARKWAY->PKWY CIRCLE->CIR TERRACE->TER NORTH->N SOUTH->S EAST->E WEST->W NORTHEAST->NE NORTHWEST->NW
//    SOUTHEAST->SE SOUTHWEST->SW.
// 5. None unless the street line starts with a token containing a digit and has at least one more token.
// 6. street_key = "{street line}|{unit value or empty}".
// area_agreement: both have postal -> Agree if equal else Conflict; otherwise both have locality -> Agree if
//    equal else Conflict; otherwise Unknown.
// rank: one entry per property with its strongest reason (enum order above). Identifier, Parcel -> High;
//    Address -> Medium; AddressStreetOnly, Name, Nearby -> Low. Order by confidence, reason, then distance.
```

- [x] **Step 4: Run tests** — expected: 7 pass.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker-core/src/address.rs crates/complocker-core/src/matching.rs crates/complocker-core/src/lib.rs`. Message: `feat: add address keys and match ranking`

---

### Task 4A: Data-dictionary subset, generator and vocabulary

Residential fields and lookup values are named after RESO Data Dictionary 2.1. This task brings in only the part of that dictionary the schema uses, as generated data, and builds the lookups over it.

**Files:**
- Create: `xtask/Cargo.toml`, `xtask/src/main.rs`, `.cargo/config.toml` (alias `xtask = "run -p xtask --"`), `.gitignore` entry for `target/standards/`
- Create: `registry/standards/data_dictionary/routing.toml` (hand-written), `data-dictionary-2.1-subset.json` (generated, committed), `NOTICE.md`
- Create: `README.md`
- Create: `crates/complocker-core/src/data_dictionary.rs`
- Test: inline in `data_dictionary.rs`; `xtask/tests/generator.rs`

**Interfaces:**
- Produces:

```rust
// data_dictionary.rs — reads the committed subset and routing file with include_str!, parsed once
pub fn snake(name: &str) -> String;
pub enum CodeOrigin { Standard, Extension, Local, Ambiguous }
pub struct Code { pub key: String, pub origin: CodeOrigin, pub candidates: Vec<String> }   // candidates: set only when ambiguous
pub fn normalize_code(lookup: &str, input: &str) -> Code;           // never fails: lookups are open
pub fn export_code(lookup: &str, key: &str) -> Option<&'static str>; // the dictionary's exact display string
pub struct LookupValue { pub value: &'static str, pub dictionary_value: &'static str }   // stored key, exact display string
pub fn lookup_values(lookup: &str) -> Vec<LookupValue>;             // without the values routing.toml excludes
pub fn ambiguous_synonyms(lookup: &str) -> Vec<(&'static str, Vec<&'static str>)>;   // (synonym, the values that claim it)
pub fn refused_value(lookup: &str, key: &str) -> bool;              // opinion values inside factual lookups
pub enum RecordContext { Sale, Lease, Unknown }
pub fn record_context(property_type: &str) -> RecordContext;        // "Residential Lease", "ResidentialLease", "Commercial Lease", "CommercialLease" -> Lease
pub enum Fit { Exact, Renamed, UnitConverted, LookupMapped, Lossy }
pub struct Route { pub data_dictionary_field: &'static str, pub target: &'static str,   // "sale.close_price", "observation.structures[].living_area"
                   pub transform: &'static str, pub fit: Fit, pub when: RecordContext, pub note: Option<&'static str> }
pub struct LabelMatch { pub routes: Vec<&'static Route>, pub not_a_fact: Option<&'static str>,
                        pub not_stored: Option<&'static str> }
pub fn resolve_label(label: &str, context: RecordContext) -> LabelMatch;
pub fn routes_for_target(target: &str) -> Vec<&'static Route>;     // several dictionary fields can feed one target; the first is primary
pub fn fee_frequency_months(key: &str) -> Option<f64>;              // monthly 1, annually 12, bi_monthly 2, ...; one_time, seasonal None
pub const NOTICE: &str;                                             // the disclaimer in spec §5.9, verbatim
```

`cargo xtask gen-standards`:
- Fetches `https://raw.githubusercontent.com/RESOStandards/transport/34687f05059ca8a19134f83b5285fe2123fc95ad/references/dd/json/dd-2.1.json` with `curl` into `target/standards/` (never committed), and stops unless its SHA-256 is `ff2ba0eea7c1812edec5f360afb643b4a8dfcfcf9c3b6ca2c0fbf675df2b2559`.
- Checks that `snake` produces no collisions among field names per resource or values per lookup across the whole file, and stops if it does.
- Finds every synonym claimed by more than one value of a lookup ("Temp Off Market" is a synonym of both `Hold` and `Withdrawn` in `StandardStatus`; "Flat" of both `Apartment` and `Condominium` in `PropertySubType`) and writes them to the subset as `ambiguous_synonyms`. They are never guessed.
- Reads `routing.toml` and writes `data-dictionary-2.1-subset.json`: a header (source URL, commit, SHA-256), then for each dictionary field named in `routing.toml` its resource, name, snake name, type, display name and synonyms, and for each lookup those fields use, every value with its key, snake key, display name and synonyms. Output is sorted, so a rerun with no change produces no diff.
- The full upstream file is never committed. Only the generated subset is.

`routing.toml` is written by hand from the mapping in spec §5.9:
- `[[route]]`: `data_dictionary_field`, `target`, `transform` (`copy`, `money`, `area`, `length`, `unit`, `date`, `count`, `lookup`, `lookups`, `lease_term`, `lease_rate`), `fit`, `when` (`always`, `sale`, `lease`), optional `note`. A route whose target name is not `snake(data_dictionary_field)` has `fit = "renamed"`; those routes are the complete list of naming overrides (`StateOrProvince` → `region`, `CountyOrParish` → `administrative_area`, `TaxLegalDescription` → `legal_description`, `PropertyType` → `use_class`, `PropertySubType` → `use_type`).
- Unit companions are routed with transform `unit` to the unit of their measure: `LivingAreaUnits`, `BuildingAreaUnits`, `AboveGradeFinishedAreaUnits`, `BelowGradeFinishedAreaUnits`, `LotSizeUnits`, `FrontageLengthNumericUnit` (`Feet`, `Meters`, `Yards`, all three stored as given).
- Listing identifiers: `ListingKey` and `ListingId` route to `listing.identifiers[]` with schemes `reso_listing_key` and `reso_listing_id`. They identify a listing, never a property.
- Lease records (`when = "lease"`), because the dictionary overloads sale fields:
  - `LeaseRate` with `LeaseRateUnit` and `LeaseRateFrequency` → `lease.rent` (transform `lease_rate`): unit `SquareFeet`, `SquareMeters`, `Acres` → basis `per_square_foot`, `per_square_meter`, `per_acre`; frequency `Annually`, `Monthly`, `Weekly`, `Daily` → period `year`, `month`, `week`, `day`. Any other frequency is left for the caller to state.
  - `LeaseAmount` with `LeaseAmountFrequency` → `lease.rent` with basis `total` and the same period mapping.
  - `ClosePrice` → `lease.rent` amount only, `fit = "lossy"`, note "The dictionary gives no basis or period for this amount. State both." The validator then asks for them with `unit_required`.
  - `ListPrice` → `listing.asking_rent`, with the same note. `OriginalListPrice` and any price history → `listing.events[].rent`; neither is written to `original_list_price`.
  - `CloseDate` → `lease.execution_date`, `fit = "lossy"`, note "The dictionary does not say whether this is signing or commencement. Set commencement_date from the lease itself." It is never written to `commencement_date`.
  - `LeaseTerm` (transform `lease_term`): `ThreeMonths`, `SixMonths`, `NineMonths`, `TwelveMonths`, `TwentyFourMonths` → `lease.term_months` 3, 6, 9, 12, 24. `MonthToMonth`, `Weekly`, `Negotiable`, `ShortTermLease`, `RenewalOption`, `None`, `Other` are not a number of months: the key is kept in the registered attribute `lease.lease_term` and `term_months` stays empty.
- `PropertyCondition` is multi-select. `NewConstruction`, `ToBeBuilt` and `UnderConstruction` are facts and route to `observation.structures[].construction_status`; when a record carries more than one of them the validator returns `invalid_value` naming them, and never picks one. `Fixer` and `UpdatedRemodeled` are refused (below).
- `[[excluded_value]]`: `StandardStatus`: `Delete`, `Incomplete`. The dictionary has 11 values; a deleted or incomplete listing is not market evidence, so these two are not advertised and a record carrying one is rejected with `invalid_value` and the hint "Skip this record." The stored set, and the CHECK, is the other nine.
- `[[not_a_fact]]`: dictionary fields refused as opinion: `View`, `ViewYN`, `YearBuiltEffective`, `BuildingClass`, `BedroomsPossible`, `PossibleUse`, `WalkScore`, `ProFormaCapRate`, and `GeneralCondition` (from the dictionary's Building resource).
- `[[not_stored]]`: `PublicRemarks`, `PrivateRemarks`, `SyndicationRemarks`, `Directions` and the other marketing, showing and compensation fields, with the note "Source remarks are not stored. A fact stated in them can be recorded in its own field."
- `[[refused_value]]`: `PropertyCondition`: `fixer`, `updated_remodeled`; `LotFeatures`: `private`, `secluded`, `views`; `ExteriorFeatures`: `private_yard`.
- `[[extension_code]]`: values the dictionary lacks, in the same style: `special_listing_conditions`: `arms_length`, `related_party`, `partial_interest`, `land_contract`.
- `[property_type]`: which values mean a lease record.
- `[fee_frequency]`: months per key.

`NOTICE.md` states that the subset is derived from RESO material under the RESO EULA (linked: `https://www.reso.org/eula/`), that it is not covered by this project's Elastic License 2.0, and carries the disclaimer from spec §5.9 word for word. This task also creates `README.md` at the repository root (one paragraph on what CompLocker is, then the same disclaimer paragraph, word for word).

Behaviour fixed here:

```rust
// snake() is purely mechanical. It expands no acronym and strips nothing: MLSAreaMajor -> mls_area_major,
// PoolPrivateYN -> pool_private_yn, BuyerAgentAOR -> buyer_agent_aor. A name that should differ is a route with
// fit "renamed" in routing.toml, never a special case in this function.
// snake(): (a) insert '_' before a capital that starts a new word after a run of capitals (MLSArea -> MLS_Area);
// (b) insert '_' between a lower-case letter or digit and a following capital; (c) lower-case.
// Digits are not split off: PostalCodePlus4 -> postal_code_plus4.
//
// normalize_code(lookup, input): compare with case, spaces, hyphens and underscores removed, in this order:
//   1. each value's key, snake key and display name          -> (snake key, Standard)
//   2. the extension codes                                     -> (key, Extension)
//   3. synonyms claimed by exactly one value                   -> (snake key, Standard)
//   4. a synonym claimed by several values                     -> (snake(input), Ambiguous, candidates = their snake keys)
//   5. otherwise -> (snake(input with non-alphanumerics turned into word breaks), Local)
// A lookup with no enumerated values in the dictionary (MlsStatus, City) and Country are not normalized at all:
// their routes use transform "copy", so "Contingent - Show" and "US" are stored exactly as given.
//
// resolve_label(label, context): the same loose comparison against each routed field's name, display name and
// synonyms, plus the house field name and its source labels. Routes whose `when` conflicts with context are
// dropped; with context Unknown all are returned, each carrying its `when`.
```

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn snake_follows_the_three_rules() {
    for (a, b) in [("ClosePrice","close_price"), ("ActiveUnderContract","active_under_contract"),
                   ("MLSAreaMajor","mls_area_major"), ("PoolPrivateYN","pool_private_yn"),
                   ("PostalCodePlus4","postal_code_plus4"), ("BuyerAgentAOR","buyer_agent_aor")] {
        assert_eq!(snake(a), b);
    }
}
#[test] fn lookup_values_normalize_from_any_spelling() {
    for spelling in ["ActiveUnderContract", "Active Under Contract", "active_under_contract", "ACTIVE UNDER CONTRACT"] {
        let code = normalize_code("StandardStatus", spelling); assert_eq!((code.key.as_str(), code.origin), ("active_under_contract", CodeOrigin::Standard));
    }
    assert_eq!(normalize_code("SpecialListingConditions", "Real Estate Owned").key, "real_estate_owned");
    assert_eq!(normalize_code("CommonInterest", "Planned Development").key, "planned_development");
}
#[test] fn every_subset_value_round_trips_exactly() {
    // for every lookup and value in the subset: export_code(lookup, snake) == display name, and
    // normalize_code(lookup, key), (lookup, display name) and each synonym that only this value claims give that snake key
}
#[test] fn snake_is_mechanical_and_overrides_are_routes() {
    // every route whose fit is not "renamed": the last segment of its target == snake(data_dictionary_field)
    // the renamed routes are exactly: StateOrProvince, CountyOrParish, TaxLegalDescription, PropertyType, PropertySubType,
    // and the lease-record routes of ClosePrice, ListPrice, OriginalListPrice, CloseDate, LeaseRate, LeaseAmount, LeaseTerm
}
#[test] fn dictionary_synonyms_resolve_when_unambiguous() {
    assert_eq!(normalize_code("StandardStatus", "Sold").key, "closed");            // a synonym of Closed only
    assert_eq!(normalize_code("StandardStatus", "Contingent").key, "active_under_contract");
}
#[test] fn ambiguous_synonyms_are_never_guessed() {
    let code = normalize_code("StandardStatus", "Temp Off Market");
    assert_eq!(code.origin, CodeOrigin::Ambiguous); assert_eq!(code.candidates, ["hold", "withdrawn"]);
    let code = normalize_code("PropertySubType", "Flat");
    assert_eq!(code.origin, CodeOrigin::Ambiguous); assert_eq!(code.candidates, ["apartment", "condominium"]);
    // ambiguous_synonyms("StandardStatus") contains ("Temp Off Market", ["hold", "withdrawn"]); an exact key still wins:
    assert_eq!(normalize_code("StandardStatus", "Hold").origin, CodeOrigin::Standard);
}
#[test] fn excluded_values_are_not_advertised() { /* lookup_values("StandardStatus") has 9 entries, without delete and incomplete */ }
#[test] fn lease_fields_route_with_their_dimensions() {
    // Lease context: LeaseRate -> lease.rent (transform "lease_rate"); LeaseTerm -> lease.term_months (transform "lease_term");
    // CloseDate -> lease.execution_date with fit Lossy, and never lease.commencement_date; OriginalListPrice -> listing.events[].rent
    // record_context("Commercial Lease") == Lease; FrontageLengthNumericUnit -> observation.site.frontage_length (transform "unit")
}
#[test] fn unknown_values_are_kept_as_local() {
    let code = normalize_code("SpecialListingConditions", "Estate Sale - As Is");
    assert_eq!((code.key.as_str(), code.origin), ("estate_sale_as_is", CodeOrigin::Local));
}
#[test] fn extension_codes_are_recognised() { /* ("SpecialListingConditions", "related_party") -> Extension; export_code -> None */ }
#[test] fn close_price_on_a_lease_is_rent() {
    assert_eq!(targets(resolve_label("ClosePrice", RecordContext::Sale)),  ["sale.close_price"]);
    assert_eq!(targets(resolve_label("ClosePrice", RecordContext::Lease)), ["lease.rent"]);
    assert_eq!(targets(resolve_label("ListPrice",  RecordContext::Lease)), ["listing.asking_rent"]);
    assert_eq!(targets(resolve_label("ClosePrice", RecordContext::Unknown)), ["sale.close_price", "lease.rent"]);
    assert_eq!(record_context("Residential Lease"), RecordContext::Lease);
}
#[test] fn labels_resolve_through_synonyms() {
    // "Sold Price", "SoldPrice", "sale price" -> sale.close_price; "LivingArea" -> observation.structures[].living_area
    // also the local labels of the simulated export (Part C Task 21): "SqFt" -> observation.structures[].living_area; "Baths Full" -> observation.structures[].bathrooms_full;
    // "Lot Acres" -> observation.site.lot_size_area (route of LotSizeAcres); "DOM" -> listing.days_on_market. Each must be a synonym or source label in the subset or routing file.
    // "BedroomsTotal" -> observation.structures[].bedrooms_total
}
#[test] fn opinion_and_remark_fields_are_flagged() {
    // "View", "YearBuiltEffective", "BedroomsPossible", "WalkScore" -> not_a_fact set, no routes
    // "PublicRemarks" -> not_stored set, no routes; refused_value("LotFeatures", "secluded") is true
}
#[test] fn fee_frequencies_convert_to_months() { /* monthly 1.0, quarterly 3.0, annually 12.0, one_time None */ }
#[test] fn notice_never_claims_a_relationship() {
    // The disclaimer paragraph of spec §5.9 appears, character for character, in NOTICE, in NOTICE.md and in README.md.
    // Outside that paragraph none of the three contains "compliant", "compatible" or "certified". NOTICE.md links the RESO EULA.
}
// xtask/tests/generator.rs
#[test] fn subset_header_names_the_pinned_source() { /* header.commit == "34687f05059ca8a19134f83b5285fe2123fc95ad"; header.sha256 == "ff2ba0eea7c1812edec5f360afb643b4a8dfcfcf9c3b6ca2c0fbf675df2b2559" */ }
#[test] fn every_routed_field_and_lookup_is_in_the_subset() { /* each routing.toml data_dictionary_field and each lookup it uses has an entry */ }
#[test] #[ignore] fn regeneration_is_stable() { /* needs the network: gen-standards twice -> no diff */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Write `routing.toml`, `snake` and the generator; run `cargo xtask gen-standards`; commit the subset it writes.** If the fetch is not possible, stop for the owner; do not hand-write the subset.
- [x] **Step 4: Write the rest of `data_dictionary.rs` and `NOTICE.md`**
- [x] **Step 5: Run tests** — expected: 17 pass, 1 ignored. `cargo check -p complocker-core --target wasm32-unknown-unknown`.
- [x] **Step 6: Checkpoint** — Stage: `xtask/ .cargo/config.toml .gitignore README.md registry/standards/ crates/complocker-core/src/data_dictionary.rs crates/complocker-core/src/lib.rs Cargo.toml`. Message: `feat: add data dictionary subset and vocabulary`

---

### Task 5: Typed inputs, catalog and validator

Every record a caller can write is one of these structs. The store takes them directly (Part B); MCP schemas are generated from them (Part C).

**Files:**
- Create: `crates/complocker-core/src/input/mod.rs`, `amounts.rs`, `property.rs`, `observation.rs`, `evidence.rs`
- Create: `crates/complocker-core/src/catalog.rs`, `validate.rs`, `registry/catalog.toml`
- Test: `crates/complocker-core/tests/inputs.rs`

**Interfaces:**
- Produces:

```rust
// input/amounts.rs — one type per shape of amount column group in the DDL
pub struct Rate { pub amount: Money, pub basis: RentBasis, pub period: RentPeriod }          // lease.rent
pub struct StopRate { pub amount: Money, pub basis: AreaRateBasis, pub period: MonthYear }    // lease.expense_stop
pub struct RangeRate { pub amount: Money, pub maximum: Option<Money>, pub basis: RentBasis, pub period: RentPeriod }
                                                                    // listing.asking_rent, rent_observation.rate
pub struct AreaRange { pub minimum: Option<f64>, pub maximum: Option<f64>, pub unit: AreaUnit }   // listing.available_area, rent_observation.unit_area
pub struct BasisAmount { pub amount: Money, pub basis: AreaRateBasis }                        // lease.tenant_improvement_allowance
pub struct FeeAmount { pub amount: Money, pub frequency: LookupCode }                        // observation.association_fee (FeeFrequency)
pub struct GrossRent { pub amount: Money, pub period: MonthYear, pub kind: GrossRentKind }    // sale.gross_rent
// input/mod.rs
pub enum Kind { Document, Property, Observation, Sale, Lease, Listing, RentObservation, OperatingStatement,
                Transfer, Assessment }
pub enum OnDuplicate { Skip, Update, Create }
pub struct SourceReference { pub source_record_id: Id, pub locator: Option<String> }
pub struct PartyInput { pub name: String, pub kind: PartyKind, pub role: String, pub interest_percent: Option<f64> }
pub struct SpaceReference { pub identifier: String, pub kind: Option<String> }       // default kind "suite"
pub type Attributes = std::collections::BTreeMap<String, serde_json::Value>;
pub trait Input: serde::Serialize + serde::de::DeserializeOwned + schemars::JsonSchema {
    const KIND: Kind;
    fn example() -> Self;                       // complete: every field populated with a realistic value
    fn check(&self) -> Vec<Problem>;            // cross-field rules; paths relative to the record
}
// input/property.rs
pub struct NewDocument { file_name, media_type, sha256, byte_length, source_kind, source_name, document_date,
                         reuse: bool, distinct: bool }
pub struct PropertyInput { name, use_class, use_type, parent_property_id, latitude, longitude, geocode_accuracy,
                           address: Option<AddressInput>, parcel: Option<ParcelInput>, identifiers: Vec<IdentifierInput> }
pub struct ParcelInput { pub jurisdiction_code: String, pub parcel_number: String, pub unit_designator: Option<String>,
    pub legal_description: Option<String>, pub land_area: Option<Area>, pub boundary_geojson: Option<serde_json::Value>,
    pub retired_date: Option<PartialDate>, pub attributes: Attributes }
pub struct IdentifierInput { pub scheme: String, pub namespace: Option<String>, pub value: String }
// input/observation.rs
pub struct ObservationFacts { /* every factual field below; flattened into both observation inputs */ }
pub struct InlineObservationInput { /* ObservationFacts only; property and source come from the parent record */ }
pub struct ObservationInput { property_id, source, as_of_date: Option<PartialDate>, method, <property-level fields>,
    association_fee: Option<FeeAmount>, currency, site: Option<SiteInput>, structures: Vec<StructureInput>,
    spaces: Vec<SpaceInput>, features: Vec<FeatureInput>, attributes }
pub struct StructureInput { kind, label, ordinal /* default 1 */, valid_from_date: Option<PartialDate>,
    valid_to_date: Option<PartialDate>, <structure_state fields>, features, attributes }
pub struct SpaceInput { identifier, kind, structure_ordinal, valid_from_date, valid_to_date, <space_state fields>, features, attributes }
pub struct SiteInput { <site_state fields>, features: Vec<FeatureInput>, attributes }
pub struct FeatureInput { category, code, count, quantity, unit, year, detail }
// input/evidence.rs
pub struct NewSale { ..., components: Option<Vec<SaleComponentInput>>, portfolio: Option<PortfolioInput>,
                     gross_rent: Option<GrossRent>, observation: Option<InlineObservationInput>, ... }
pub struct PortfolioInput { pub reference: String, pub name: Option<String>, pub total_price: Option<Money>,
                            pub property_count: Option<i32> }
pub struct NewLease { ..., space: Option<SpaceReference>, rent: Option<Rate>, effective_rent: Option<Money>,
                      tenant_improvement_allowance: Option<BasisAmount>, expense_stop: Option<StopRate>,
                      terms: Option<Vec<LeaseTermInput>>, observation: Option<InlineObservationInput>, ... }
pub struct NewListing { ..., space, asking_rent: Option<RangeRate>, available_area: Option<AreaRange>, events: Option<Vec<ListingEventInput>>, observation,
                         identifiers: Vec<IdentifierInput> /* reso_listing_key, reso_listing_id; stored on the listing */, ... }
pub struct NewRentObservation { ..., space, rate: RangeRate, unit_area: Option<AreaRange>, ... }
pub struct NewOperatingStatement { ..., lines: Option<Vec<StatementLineInput>> }
pub struct NewTransfer { ..., parcel_id: Option<Id>, currency: Option<Currency>, ... }
pub struct NewAssessment { property_id: Option<Id>, parcel_id: Option<Id>, ... }
// catalog.rs
pub struct FieldDocumentation { pub path: String, pub label: String, pub description: String, pub type_name: String,
    pub unit: Option<String>, pub allowed: Vec<String>, pub example: serde_json::Value, pub required: bool,
    pub source_labels: Vec<String>,
    pub data_dictionary_field: Option<String>, pub fit: Option<String>,       // from the primary route of routes_for_target, e.g. "ClosePrice", "unit_converted"
    pub lookup: Option<String>, pub values: Vec<LookupValue> }       // named fields on the wire: {value, dictionary_value}
pub struct AttributeDefinition { pub applies_to: String, pub key: String, pub value_type: String, pub allowed: Vec<String>,
                          pub description: String, pub example: serde_json::Value }
pub struct FeatureDefinition { pub subject: String, pub category: String, pub description: String, pub codes: Vec<String> }
pub struct Catalog { /* private */ }
impl Catalog {
    pub fn builtin() -> &'static Catalog;
    pub fn schema(&self, kind: Kind) -> &serde_json::Value;          // JSON Schema generated by schemars
    pub fn fields(&self, kind: Kind) -> Vec<FieldDocumentation>;               // flattened; nested paths like "structures[].building_area_total"
    pub fn example(&self, kind: Kind) -> serde_json::Value;          // Input::example() serialized
    pub fn attribute(&self, applies_to: &str, key: &str) -> Option<&AttributeDefinition>;
    pub fn features(&self) -> &[FeatureDefinition];
    pub fn not_a_fact(&self, name: &str) -> Option<&str>;            // the hint, when the name is refused
    pub fn with_attributes(&self, definitions: Vec<AttributeDefinition>) -> Result<Catalog, Problem>;   // user-defined; refuses not_a_fact names
}
// validate.rs
pub fn validate(kind: Kind, value: &serde_json::Value, base_path: &str, catalog: &Catalog) -> Vec<Problem>;
pub struct Parsed<T> { pub value: T, pub notes: Vec<Problem> }
pub fn parse<T: Input>(value: &serde_json::Value, base_path: &str, catalog: &Catalog) -> Result<Parsed<T>, Vec<Problem>>;
```

Rules that fix the structs without listing every field:

- **Fields.** Each struct has one field per ingestible column of its table (the inventory test in Part B Task 10 enforces this). The field name is the column name (`close_price`, `capitalization_rate_percent`), and measure fields have the column's name. Money columns are `Money` (a decimal string on the wire, an integer count of ten-thousandths in storage), and `_percent` columns are `f64`. A measure column with a `<name>_unit` sibling is one `Area` or `Length` field named after the column: `living_area {"value": 1850, "unit": "square_feet"}` is stored as `living_area = 1850`, `living_area_unit = 'square_feet'`. A range is one `AreaRange { minimum, maximum, unit }` field (`listing.available_area`, `rent_observation.unit_area`, where a single figure is `minimum` alone), stored in the `_minimum`, `_maximum` and `_unit` columns (`unit_area`, `unit_area_maximum`, `unit_area_unit` for the rent observation); `check()` requires `minimum <= maximum`. Every measure value must be finite and not negative; `check()` enforces that for typed callers, who do not pass through the JSON validator. A date with a `_precision` column is `PartialDate`; other dates are `PartialDate` restricted to day precision by `check()`.
- **Lookups.** A field backed by an open data-dictionary lookup is a `LookupCode`, with the lookup named in the schema extension `x-lookup`; a multi-select lookup (`special_listing_conditions`, `buyer_financing`, `architectural_style`) is a `Vec<LookupCode>` stored as a JSON array. `architectural_style` is `Option<Vec<LookupCode>>`: absent means not reported (NULL), an empty list means reported as none. `standard_status` is the closed `StandardStatus` enum (nine values). It is normalized like any lookup first, so "Sold" and "Active Under Contract" are accepted; an ambiguous synonym, an excluded value (`Delete`, `Incomplete`) or an unknown value is `InvalidValue`. `mls_status`, `city` and `country` are plain strings stored as given. `year_built_source`, `living_area_source` and `above_grade_finished_area_source` use the dictionary's source lookups.
- **Remarks.** The `remarks` field on a sale, lease or listing is described as "Your own note about this record, such as how it was confirmed. Do not copy listing or marketing remarks from the source."
- **Amount groups.** The seven groups named in the comments above use those types. `lease.effective_rent`, `lease_term.rent`, `listing_event.rent` are plain `Money` and take the parent's basis and period; `check()` requires the parent rate.
- **Evidence envelope.** Every evidence struct begins with `property_id: Id` (optional on `NewAssessment`), `source: SourceReference`, `client_reference: Option<String>`, `on_duplicate: Option<OnDuplicate>`, `revision: Option<i32>`, `reset_review: Option<bool>`, then `currency` (required except on `NewTransfer`), the kind's fields, `parties: Vec<PartyInput>`, `attributes`. Optional links `transfer_id`, `listing_id`, `statement_id` on `NewSale` are `Option<Id>`.
- **Inline observation** exists only on `NewSale`, `NewLease`, `NewListing`, the three tables with `observation_id`. Its type is `InlineObservationInput`: the same factual fields as `ObservationInput` (both flatten one shared `ObservationFacts` struct with `#[serde(flatten)]`) without `property_id` and `source`, which come from the parent record. Its `as_of_date` defaults to the event date.
- **Defaults.** Every `Option`, `Vec` and `Attributes` field is `#[serde(default)]`, so an omitted collection is empty and an omitted option is `None`. Fields with a stated default (`ordinal` 1, address `country` "US", space `kind` "suite") use a serde default function, and the generated schema shows the default.
- **Children** are `Option<Vec<_>>`: `None` leaves existing children alone on update, `Some(vec![])` clears them.
- **Descriptions** are the struct's doc comments, written for someone mapping a document, at least 20 characters. Examples and `x-source-labels` (the headings a field usually appears under, for example `close_price`: "Sale Price", "Sold Price", "Closed Price", "Consideration") are attached with schemars attributes. Confirm the attribute syntax for examples and schema extensions against `docs.rs/schemars/1.2.3` before writing them.
- **`check()` rules:** a closed sale needs `close_date`; `price_basis` other than `actual` needs `portfolio` (`MissingRequired` at `portfolio`); `portfolio_unallocated` has no `close_price`; a `lease_term` has exactly one of `from_date` and `from_month`, and `base_rent` needs `rent`; money on a transfer or observation needs `currency`; an assessment needs `property_id` or `parcel_id`; percent fields that the DDL bounds are 0 to 100; `NewDocument` cannot set both `reuse` and `distinct`.
- **`registry/catalog.toml`** holds only what no struct carries:
  - `[[not_a_fact]]` names with the shared hint "Ratings and opinions are outside v1; leave this out.": `condition`, `quality`, `overall_condition`, `overall_quality`, `view`, `view_type`, `view_rating`, `location`, `location_rating`, `functional_utility`, `effective_age`, `effective_year_built`, `year_built_effective`, `bedrooms_possible`, `possible_use`, `walk_score`, `view_yn`, `general_condition`, `building_class`, `market_class`, `market_rent`, `zoning_compliance`, `adjustment`, `adjusted_price`.
  - `[[attribute]]` definitions (spec §5.5): `sale.weighted_average_lease_term_months`, `sale.sale_conditions`, `sale.ground_rent_annual`, `site.flood_map_panel`, `site.flood_map_date`, `site.maximum_floor_area_ratio`, `site.neighborhood_name`, `site.drainage`, `site.primary_access`, `site.street_type`, `structure.basement_access`, `structure.townhouse_end_unit`, `structure.manufactured_home_width`, `lease.furnished`, `lease.utilities_included`, `lease.rent_control`, `lease.renewal_options`, `lease.percentage_rent`, `lease.structural_paid_by`, `lease.management_paid_by`, `observation.special_assessments`, `observation.native_american_lands`, `parcel.tax_lot`, `parcel.tax_block`, `address.postal_city`, `address.township`, `address.street_suffix_modifier`, `observation.mls_area_major`, `observation.mls_area_minor`, `lease.lease_term`.
  - `[[feature]]` house categories, for descriptors the data dictionary has no lookup for: `vehicle_storage`, `easement`, `restriction`, `hazard_zone`, `disaster_mitigation`, `measure`, `renovation`, `room`. Every other category is the snake_case name of a data-dictionary lookup routed to features in `routing.toml` (`heating`, `cooling`, `basement`, `roof`, `flooring`, `construction_materials`, `foundation_details`, `parking_features`, `pool_features`, `fireplace_features`, `appliances`, `utilities`, `water_source`, `sewer`, `waterfront_features`, `lot_features`, `levels`, `common_walls`, `association_amenities`, `association_fee_includes`, `accessibility_features`, `green_energy_efficient`, `patio_and_porch_features`, and the rest of that list), with codes from the lookup. No `view` category.

Validator rules. `validate` walks the value against the generated schema and reports every problem, not the first:

- An absent required property: `MissingRequired` at its path.
- Wrong JSON type, unknown enum value, or a bad `x-kind` value (money, date, currency): `InvalidValue` with `expected` (the type, format or allowed list) and `received`.
- An area or length `unit` given in the data dictionary's spelling ("Square Feet", "Acres", "Square Meters", "Yards") is accepted and stored as the house code (`square_feet`, `acres`, `square_meters`, `yards`). The same holds for the `unit` of an `AreaRange`. A unit outside the set is `InvalidValue` with the set as `expected`.
- An `area` or `length` object without `unit`, or an amount-group object without `basis`, `period` or `kind`: `UnitRequired` at `"{path}.unit"` (or `.basis`, `.period`, `.kind`) with `expected` listing the choices.
- `property_condition` is not a field. The validator answers it with an `UnknownField` hint: "Construction stage goes in construction_status. Condition ratings are outside v1."
- A property not in the schema: `NotAFact` with the catalog hint when `not_a_fact(name)` is set; otherwise `UnknownField`, with a hint naming the closest property when one is within edit distance 2.
- Each key of `attributes`: `NotAFact` when the key or its last dotted segment is a refused name; `UnknownField` when not registered for that table, with the hint "Leave it out, or ask the owner to register the field."; otherwise checked against the definition's type and allowed values.
- A feature whose category is not registered: `InvalidValue` at `"...features[index].category"` with the categories as `expected`. A feature code is normalized like any lookup value; a refused value (`refused_value`) gives `NotAFact` at the code.
- A `LookupCode` is normalized with `normalize_code`. A value the lookup does not know is kept in snake_case and reported as a `NonStandardValue` note at its path, with the known values in `expected`; the record is not rejected.
- A property that is not in the schema but resolves through `resolve_label` to a field of this kind gets an `UnknownField` hint naming that field. On a lease, `close_price` gets the hint "On a lease record the dictionary's ClosePrice is the rent. Use rent."
- `parse` runs `validate`, replaces each lookup value with its normalized key, deserializes, then runs `check()`. Notes are returned beside the value. A serde failure after a clean `validate` is a bug in the schema walker; it is reported as `InvalidValue` at the record path with serde's message.

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn every_field_is_documented() {
    for kind in ALL_KINDS { for field in Catalog::builtin().fields(kind) {
        assert!(field.description.len() >= 20 && !field.example.is_null(), "{kind:?}.{}", field.path);
    }}
    assert!(Catalog::builtin().fields(Kind::Sale).iter().any(|field| field.path == "close_price" && field.type_name == "money"
        && field.source_labels.contains(&"Sale Price".to_string())));
    assert!(Catalog::builtin().fields(Kind::Lease).iter().any(|field| field.path == "terms[].escalation_percent"));
    assert!(Catalog::builtin().fields(Kind::Observation).iter().any(|field| field.path == "structures[].valid_to_date"));
}
#[test] fn every_example_validates_and_round_trips() {
    // for each kind: validate(example) is empty; parse(example) succeeds; serialize(parse(example)) == example
}
#[test] fn problems_carry_paths_for_every_error_at_once() {
    let record = json!({"property_id": PROPERTY_ID, "source": {"source_record_id": SOURCE_RECORD_ID}, "currency": "USD",
                   "close_price": "12,500,000", "close_date": "March 2025", "condition": "C3", "close_prise": "1"});
    assert_eq!(codes_and_paths(&validate(Kind::Sale, &record, "records[0]", cat)), vec![
        (InvalidValue, "records[0].close_price"), (InvalidValue, "records[0].close_date"),
        (NotAFact, "records[0].condition"), (UnknownField, "records[0].close_prise")]);
    // the UnknownField hint contains "close_price"; the close_price problem's expected mentions "decimal"
}
#[test] fn amount_groups_ask_only_for_their_own_parts() {
    // lease rent {"amount":"38.50"} -> (UnitRequired, "records[0].rent.basis") and (UnitRequired, "records[0].rent.period")
    // lease tenant_improvement_allowance {"amount":"65.00","basis":"per_square_foot"} -> no problems (it has no period)
    // sale gross_rent {"amount":"1250000.00","period":"year"} -> (UnitRequired, "records[0].gross_rent.kind")
    // area {"value": 0.85} -> (UnitRequired, "records[0].observation.site.lot_size_area.unit"), expected lists square_feet, square_meters, acres, hectares
}
#[test] fn currency_is_required_where_the_table_requires_it() {
    // sale without currency -> (MissingRequired, "records[0].currency"), even when close_price is also invalid
    // transfer with consideration and no currency -> check() gives (MissingRequired, "currency"); with neither -> ok
}
#[test] fn unregistered_attribute_is_unknown_field() { /* attributes {"lender_name":"x"} -> UnknownField at "records[0].attributes.lender_name" */ }
#[test] fn rating_as_attribute_is_not_a_fact() { /* attributes {"condition":"C3"} and {"x.condition":"C3"} -> NotAFact */ }
#[test] fn user_attribute_definitions_cannot_be_ratings() { /* with_attributes([key "sale.quality"]) -> Err NotAFact */ }
#[test] fn inline_observation_exists_only_where_it_can_be_linked() {
    // rent_observation with "observation": {...} -> UnknownField whose hint names record_observation
}
#[test] fn cross_field_rules_report_relative_paths() {
    // lease term with both from_date and from_month -> (InvalidValue, "terms[0].from_month"); closed sale without close_date -> (MissingRequired, "close_date")
}
#[test] fn lookup_values_are_normalized_and_unknown_ones_kept() {
    // sale special_listing_conditions ["Real Estate Owned", "Estate Sale - As Is"] -> parsed ["real_estate_owned", "estate_sale_as_is"];
    // one NonStandardValue note at "records[0].special_listing_conditions[1]"; no rejection
    // listing standard_status "Active Under Contract" -> ActiveUnderContract; "Sold" -> Closed (a dictionary synonym);
    // "Temp Off Market" -> InvalidValue with expected naming hold and withdrawn; "Delete" -> InvalidValue, hint "Skip this record.";
    // "Bogus" -> InvalidValue (closed lookup)
}
#[test] fn close_price_on_a_lease_points_to_rent() { /* lease with "close_price" -> UnknownField at "records[0].close_price", hint contains "rent" */ }
#[test] fn refused_feature_values_are_not_facts() { /* features [{category:"lot_features", code:"Secluded"}] -> NotAFact; code "Cul-De-Sac" -> ok, stored "cul_de_sac" */ }
#[test] fn dictionary_opinion_fields_are_refused() { /* structures[0].year_built_effective, bedrooms_possible -> NotAFact */ }
#[test] fn every_route_targets_a_real_field() { /* each routing.toml target is a FieldDocumentation path of its kind; FieldDocumentation for sale.close_price has data_dictionary_field "ClosePrice" */ }
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Write the input structs, `catalog.rs`, `validate.rs` and `registry/catalog.toml`**
- [x] **Step 4: Run tests** — expected: 15 pass; `cargo check -p complocker-core --target wasm32-unknown-unknown`.
- [x] **Step 5: Checkpoint** — Stage: `registry/ crates/complocker-core/`. Message: `feat: add typed record inputs, catalog and validator`

---

### Task 6: Resolver and derived metrics

**Files:**
- Create: `crates/complocker-core/src/resolver.rs`, `derived.rs`
- Test: inline

**Interfaces:**
- Produces:

```rust
// resolver.rs
pub const RESOLVER_VERSION: i32 = 1;
pub enum Subject { Property, Site, Structure(Id), Space(Id) }
pub enum Value { Integer(i64), Number(f64), Text(String), Boolean(bool), Area(Area), Length(Length),
                 Money(Money), List(Vec<String>) }             // measures keep their unit; List is a multi-select such as architectural_style
pub struct FeatureFact { pub code: String, pub count: Option<i32>, pub quantity: Option<f64>,
                         pub unit: Option<String>, pub year: Option<i32>, pub detail: Option<String> }
pub struct ObservationFacts { pub id: Id, pub as_of: PartialDate, pub method: Method,
    pub fields: Vec<(Subject, String, Value)>,                 // only non-NULL columns, named as input fields
    pub features: Vec<(Subject, String, FeatureFact)> }        // (subject, category, row)
pub struct Lifecycle { pub subject: Subject, pub valid_from: Option<Date>, pub valid_to: Option<Date> }
pub struct ResolveInput { pub target: Option<PartialDate>, pub linked_observation: Option<Id>,
    pub observations: Vec<ObservationFacts>, pub lifecycles: Vec<Lifecycle>,
    pub space_parents: Vec<(Id, Id)>,                          // (space, structure)
    pub allow_later: bool }
pub enum Origin { Exact, CarriedForward, FromLater }
pub struct ResolvedField { pub subject: Subject, pub name: String, pub value: Value, pub observation_id: Id,
    pub origin: Origin, pub age_days: i64,                     // positive: report older than the event; negative: newer
    pub summed_units: u32,                                     // 0 unless summed from that many spaces
    pub summed_from: Vec<Id> }                                 // the observation behind each part, in space order
pub struct ResolvedFeatures { pub subject: Subject, pub category: String, pub rows: Vec<FeatureFact>,
                              pub observation_id: Id, pub origin: Origin, pub age_days: i64 }
pub enum StateStatus { Exact, Carried, Later, None, Undated }
pub struct ResolvedState { pub fields: Vec<ResolvedField>, pub features: Vec<ResolvedFeatures>,
                           pub status: StateStatus, pub version: i32 }
pub fn resolve(input: &ResolveInput) -> ResolvedState;
// derived.rs
pub struct SaleFacts { pub price: Option<Money>, pub gross_rent: Option<GrossRent>,
    pub building_area: Option<Area>, pub land_area: Option<Area>,      // as reported, with their units
    pub per_area_unit: Option<AreaUnit>,                               // when set, building rates are converted to it
    pub unit_count: Option<i64> }
pub struct LeaseFacts { pub rent: Option<Rate>, pub term_months: Option<i32>, pub free_rent_months: Option<f64>,
                        pub steps: Vec<RentStep>, pub has_escalation_rules: bool }
pub struct RentStep { pub from_month: i32, pub rent: Money }
pub fn sale_metrics(facts: &SaleFacts) -> serde_json::Map<String, serde_json::Value>;
pub fn lease_metrics(facts: &LeaseFacts) -> serde_json::Map<String, serde_json::Value>;
```

- [x] **Step 1: Write the failing tests**

```rust
// resolver — each builds a ResolveInput by hand
#[test] fn linked_observation_wins_outright() { /* linked says area 100; a more recent earlier unlinked one says 120 -> 100, Exact, age 0 */ }
#[test] fn most_recent_earlier_report_wins_regardless_of_method() {
    // 2010-05-01 measurement: 1800; 2020-03-14 listing: 2200; target 2025-03-14 -> 2200, CarriedForward, age_days 1826
}
#[test] fn method_breaks_same_date_ties() { /* same date: listing 1850, measurement 1842 -> 1842 */ }
#[test] fn fields_resolve_independently() { /* 2019: area + year_built; 2022: area only -> area from 2022, year_built from 2019 */ }
#[test] fn same_day_unlinked_observation_counts_as_earlier() { /* observation 2025-03-14, target 2025-03-14 -> CarriedForward, age 0 */ }
#[test] fn partial_date_does_not_inherit_inside_its_interval() {
    // target "2024-06"; A: 2023-01-10 reports area 100; B: 2024-06-28 reports area 120 and year_built 1987
    // allow_later false -> area 100 (CarriedForward); no year_built
    // allow_later true  -> area still 100 (earlier reports come first); year_built 1987, FromLater, age_days 0
}
#[test] fn later_reports_only_fill_gaps_and_have_negative_age() {
    // only observation 2026-03-14, target 2025-03-14: allow_later false -> no fields, status None;
    // true -> FromLater, age_days -365, status Later
}
#[test] fn nothing_carries_past_valid_to() {
    // S1 valid_to 2020-05-01, facts 2018; S2 valid_from 2021-01-15, facts dated "2021" (year precision); target 2025-01-01
    // -> no Structure(S1) fields; S2's fields present (a year-precision report overlaps S2's lifetime)
}
#[test] fn structure_not_yet_built_is_excluded() { /* S2 valid_from 2021; target 2019-06-01 -> no S2 fields even with allow_later */ }
#[test] fn features_replace_by_whole_category() {
    // 2018: vehicle_storage [garage x2, carport x1], heating [forced_air]; 2022: vehicle_storage [garage x1]
    // -> vehicle_storage == [garage x1] from 2022; heating from 2018
}
#[test] fn feature_none_empties_the_category() { /* 2022: vehicle_storage "none" -> rows empty, observation_id = the 2022 one */ }
#[test] fn zero_is_a_reported_value() { /* 2022 below_grade_finished_area 0.0 overrides 2018 below_grade_finished_area 60.0 */ }
#[test] fn undated_target_uses_only_its_linked_observation() {
    // target None, linked L: fields from L only, Exact, status Undated; target None, no link: no fields, status Undated
}
#[test] fn units_are_summed_only_when_all_are_present() {
    // structure S (number_of_units_total 3) with spaces U1, U2, U3; S has no rentable_area. All three report 100, 150, 250
    // -> Structure(S).rentable_area 500, summed_units 3, summed_from has 3 observation ids
    // U3 missing -> no Structure(S).rentable_area.  S reports 480 itself -> 480, summed_units 0
    // S reports number_of_units_total 10 and only U1, U2 are known -> no sum (two known units are not the building)
    // S has no number_of_units_total -> no sum
}
// derived
#[test] fn sale_metrics_use_reported_units() {
    // price 12_500_000.00, building {48200, square_feet} -> price_per_building_area {"amount":"259.34","per":"square_feet"}
    // price 5_100_000.00, land {0.85, acres} -> price_per_land_area {"amount":"6000000.00","per":"acres"}
    // unit_count 24, price 4_800_000.00 -> price_per_unit "200000.00"
    // gross_rent 1_250_000.00 per year -> gross_rent_multiplier "10.00"; 100_000.00 per month with price 12_000_000.00 -> "10.00"
}
#[test] fn price_per_area_converts_units_on_request() {
    // price 12_500_000.00, building {4477.926528, square_meters}, per_area_unit square_feet -> {"amount":"259.34","per":"square_feet"}
    // the same with per_area_unit None -> {"amount":"2791.47","per":"square_meters"}
}
#[test] fn unit_sums_convert_mixed_units() {
    // spaces report rentable_area {1000, square_feet}, {1500, square_feet} -> structure {2500, square_feet};
    // {1000, square_feet} and {100, square_meters} -> structure {192.90304, square_meters}
}
#[test] fn metrics_are_absent_without_a_denominator() { /* no area, area 0, no unit_count, unit_count 0, no gross rent, no price -> empty map */ }
#[test] fn net_effective_rent_spreads_free_months() {
    // rent 38.50 per_square_foot/year, 84 months, 4 free -> net_effective_rent {"amount":"36.67","basis":"per_square_foot","period":"year"}
    // steps: months 1-36 at 30.00, from month 37 at 33.00, 60 months, 0 free -> "31.20"
    // no term_months, or has_escalation_rules -> absent
}
```

- [x] **Step 2: Run to verify failure**
- [x] **Step 3: Implement**

```rust
pub fn resolve(input: &ResolveInput) -> ResolvedState {
    // Undated target: return only the linked observation's fields and features, all Exact, status Undated.
    let (target_start, target_end) = target.interval();

    // Scope (rule 4): a subject with a lifecycle is in scope only if [valid_from, valid_to] overlaps [target_start, target_end].
    // A fact is usable only if its observation's interval [observation_start, observation_end] overlaps the subject's lifetime.
    // Open ends are unbounded.

    // Class of each observation relative to the target:
    //   Exact       : it is the linked observation (rule 1)
    //   Earlier     : observation_end <= target_start                      (rules 2 and 3; a same-day report counts)
    //   Overlapping : not Earlier and observation_start <= target_end      (inside or straddling the target's interval)
    //   Later       : observation_start > target_end
    // Order tried for each field:
    //   1. Exact
    //   2. Earlier, latest observation_end first, then method rank
    //   3. only if allow_later (rule 6): Overlapping, earliest observation_start first, then method rank
    //   4. only if allow_later: Later, earliest observation_start first, then method rank
    //   Method rank: Measurement > Inspection > Document > PublicRecord > Listing > PartyReport > Inferred > Other
    // Origin: Exact; Earlier -> CarriedForward; Overlapping and Later -> FromLater.
    // age_days: Exact 0; Earlier days(target_start - observation_end) >= 0; Overlapping 0; Later -days(observation_start - target_end) < 0.

    // Fields (rules 2, 7): for each (subject, name) seen in any observation with the subject in scope, take the
    //   first observation in that order which reports the field and whose fact is usable.
    // A List field (architectural_style) resolves like any field: an absent value (NULL) is not a report, an
    //   empty list is a report of none and overrides an earlier list.
    // Features (rule 5): for each (subject, category) seen, take the first observation in that order with ANY row
    //   in the category; rows = its rows, or empty when its only code is "none".

    // Unit sums: for each in-scope structure S and each pair in SUMMABLE, if S has no resolved value for the
    //   structure field, S has a resolved number_of_units_total equal to the count of its in-scope spaces (the
    //   inventory is known to be complete), and every in-scope space of S has a resolved value for the space field, add a field with the sum, summed_units = the count, the weakest origin among the parts
    //   (FromLater < CarriedForward < Exact), the age of largest magnitude, and the newest part's observation.
    //   SUMMABLE (the same field name on space and structure): living_area, above_grade_finished_area,
    //   below_grade_finished_area, rentable_area, bedrooms_total, bedrooms_above_grade, bathrooms_full,
    //   bathrooms_full_above_grade, bathrooms_three_quarter, bathrooms_half, bathrooms_half_above_grade,
    //   rooms_above_grade.
    //   Areas: when every part has the same unit the sum is in that unit; otherwise each part goes through
    //   to_square_meters and the sum is reported in square_meters.

    // status: None when no field resolved; Later if any FromLater; else Carried if any CarriedForward; else Exact.
}
```

```rust
// derived.rs — all division in rust_decimal, rounded half-up to 2 places; a key is absent when its numerator is
//   missing or its denominator is missing or zero.
// sale_metrics:
//   price_per_building_area = price / area.value in the area's own unit, {"amount", "per": unit}. With per_area_unit
//     set and different, the area is first converted: from_square_meters(to_square_meters(value, unit), per_area_unit).
//   price_per_land_area     = price / land_area.value, in the land area's own unit (never converted)
//   price_per_unit          = price / unit_count
//   gross_rent_multiplier                     = price / (gross_rent.amount * 12 if period is month, else * 1)
// lease_metrics: net_effective_rent, in the lease's own basis and period. Absent without rent or term_months,
//   or when has_escalation_rules (v1 does not expand an escalation rule into a schedule; stated rent steps are used).
//     rent_in_month(m) = the rent of the last step with from_month <= m, else the starting rent
//     total = sum of rent_in_month(m) for m in 1..=term_months
//     free  = free_rent_months * rent_in_month(1)          // free months are taken at the starting rent
//     net_effective_rent.amount = (total - free) / term_months
//   Tenant improvement allowances are not deducted; the reply carries `"net_effective_rent_basis": "free_rent_only"` beside the figure.
```

- [x] **Step 4: Run tests** — expected: 19 pass. Then `cargo test -p complocker-core` and the wasm check.
- [x] **Step 5: Checkpoint** — Stage: `crates/complocker-core/src/resolver.rs crates/complocker-core/src/derived.rs crates/complocker-core/src/lib.rs`. Message: `feat: add state resolver and derived metrics`

---

## Self-review notes

- **Spec coverage in Part A:** §5.1 ids, money, units, dates → Task 3. §5.2 tables and §5.4 integrity → Task 2. §5.3 rules 1–7 and the unit-sum rule → Task 6, one test each. §5.5 coverage (fields, attributes, features) → Task 5. §5.9 data-dictionary naming, lookups and routing → Task 4A. Derived-on-read figures → Task 6. Matching rules → Task 4. §6 item 1 → Task 1.
- **Deferred to Part B:** everything that touches SQLite beyond the migration tests.
