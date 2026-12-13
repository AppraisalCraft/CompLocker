# CompLocker v1: schema and MCP ingestion design

Date: 2026-12-12
Status: design approved for a first build; nothing here is implemented yet.
Companion file: [`2026-12-12-complocker-v1-schema.sql`](2026-12-12-complocker-v1-schema.sql) (the full v1 DDL, 37 tables).

Throughout this document, **[Owner]** marks a decision the project owner made, and **[Design call]** marks a choice made in this design that the owner has not explicitly ruled on and may overrule.

---

## 1. Intent

CompLocker is a local-first database of property facts for people who work with comparables: appraisers, brokers, analysts and lenders.

Comparable data usually lives in PDFs, spreadsheets and the memory of whoever last used it. A comp gets retyped into each new report, its source is forgotten, and nobody can say what the building looked like on the day it sold. CompLocker gives those facts one durable home, with a source on every record and an honest account of what was known as of each date.

The first way data gets in is an AI agent. A user drops a PDF or a CSV into the assistant they already use and says "extract these comps and add them to my comp database". The agent reads the document, works out what kind of records it holds, finds or creates the properties, and writes the records through CompLocker's MCP server. The user reviews and verifies them afterwards.

## 2. Goals, non-goals, anti-goals

### Goals

- Store objective property facts: identity, parcels, addresses, physical characteristics, and market evidence (sales, recorded transfers, listings, leases, rent observations, operating statements, assessments).
- Hold enough facts to feed the factual cells of comparable grids for UAD 3.6 (URAR), the legacy 1004, 1073, 1025 and 2055 forms, and common commercial patterns (sale, lease and land comps).
- Never present a fact as of the wrong date. A sale from 2019 must not silently show the 2025 kitchen.
- Give every record a source and an author.
- Make an MCP server the first-class way to read and write, designed so an agent can discover the schema, match properties, write in batches and recover from its own mistakes.
- Run from a single SQLite file with no server.
- Be embeddable as a library in native and browser (WASM) applications, and usable standalone from a command line.
- **[Owner]** Give Rust programs a deliberate, documented public API as an alternative to MCP, with one method per tool, so that MCP, the command line and REST are thin adapters over one definition of behaviour.
- **[Owner]** Offer the same operations over REST with an OpenAPI document, on the device only.
- Use replication-friendly ids and a change log so data can later be synced or merged, and keep record-level provenance and origin lineage so individual records can be exported or shared.

### Non-goals for v1

- **[Owner]** Import formats. There is no CSV mapper and no PHDS, UAD or MLS importer in v1. The MCP server is the ingestion path.
- **[Owner]** Comp sets, adjustments, reconciliation and any other analysis.
- Sync, sharing and multi-user access. The schema leaves room; nothing is built.
- A Postgres deployment. This library stays SQLite-only. A Postgres deployment, if one is built, is a separate implementation that keeps the same data format and the same tool contract; it is not a second Diesel backend.
- A network API. The REST interface listens on the loopback interface only; there is no remote access, TLS or accounts.
- A user interface.

### Anti-goals

- **[Owner]** No opinions of value and no appraiser judgment. That excludes condition and quality ratings (C1–C6, Q1–Q6), location and view ratings, view type, functional utility, effective age, building class and market rent.
- No back-filling. A newer fact is never copied onto an older event.
- No unsourced facts.
- No business logic in triggers. Rules live in one Rust store layer that every caller uses.

## 3. Constraints

- **Local first.** SQLite, one file, on local disk.
- **Rust core.** One library, usable natively and in the browser.
- **[Owner] Diesel 2.4 with `diesel_migrations`** for queries and migrations; **`rmcp`** for the MCP server.
- **Compatibility.** Stay compatible with common `rusqlite` and `libsqlite3-sys` versions (0.38.x), so the library can be linked into applications that also use `rusqlite`.
- **Postgres as a separate implementation.** A future Postgres deployment reimplements the store against the same data format and tool contract. Shared, language-neutral test fixtures keep the two in step; see the [geographic search design](2026-12-13-geographic-search-design.md) for the first of them.
- **Standards as mappings, not as the model.** UAD, RESO and PHDS are mapped to; none of them dictates table shapes. PHDS is a possible future interchange format.
- **Existing crates before new code.** Where something needs new logic, the design names the smallest piece.
- **Licence.** Elastic License 2.0.

## 4. Approaches considered

### 4.1 One events table, or typed evidence tables

| | One `event` table with a JSON body | Typed table per kind of evidence |
|---|---|---|
| Table count | Low | Higher |
| Meaning of "price" | Overloaded: sale price, asking price or rent | One meaning per column |
| Commercial leases (steps, escalations, expense stops) | Buried in JSON | Typed columns and child rows |
| Indexing and filtering | JSON extraction | Ordinary indexes |
| Recorded transfer versus market sale | Hard to keep apart | Separate tables |

**Choice: typed tables.** A sale, a lease and a rent survey have different columns, different units and different rules. A single table trades those away for a smaller table count, which is not a goal. Long-tail fields still get a governed JSON column and a typed child table, so new fields do not need new columns.

A middle option, a thin shared parent row for every evidence record, was also considered and rejected. Rows are soft-deleted, so a foreign key to a parent would not detect the orphan case it is meant to catch, and every insert would become two.

### 4.2 Current-fact columns, or observations plus a resolver

| | Facts on the property, snapshots beside them | Observations only |
|---|---|---|
| Where a fact lives | Two places | One place |
| Write paths | Two, which can disagree | One |
| "As of this sale" | Needs a snapshot or falls back to current | Computed from dated observations |
| Disagreeing sources | Last writer wins | Each source keeps its own observation |
| Read cost | Low | Needs a resolver and a local projection |

**Choice: observations only.** Physical facts are stored as dated, sourced observations. "Current" and "as of this sale" are both answers computed by a resolver with fixed rules (section 5.3). The known risk is that carrying individual fields forward can assemble a building that never existed. The resolver's rules exist to control that, and every resolved value is labelled with where it came from and how old it is. Keeping a second "current" copy would not remove the inference; it would only hide it.

### 4.3 `rusqlite` with `refinery`, or Diesel

| | `rusqlite` + `refinery` | Diesel + `diesel_migrations` |
|---|---|---|
| Queries | Hand-written SQL | Typed query DSL, checked at compile time |
| Schema in Rust | Hand-written row mapping | Generated `schema.rs` |
| Migrations | `refinery`, SQLite and Postgres | `diesel_migrations`, one directory per backend |
| Postgres later | Second implementation | Same DSL (no longer a factor; see the update below) |
| Browser WASM | Known to work with `sqlite-wasm-rs` | Supported on paper; unproven for this project |
| Fit with STRICT tables | Fine | Conflicts (section 5.7) |

**[Owner] Choice: Diesel.** It gives one typed query layer across SQLite and Postgres. The cost is that STRICT tables are dropped and that browser support must be proven first. **The first implementation milestone is a throwaway spike** showing Diesel on native SQLite and on browser WASM. If the spike fails, the stated fallback is `rusqlite` with `refinery` over the same DDL.

**Update, 2026-12-13.** A Postgres deployment will be a separate implementation, not a second Diesel backend, so the cross-backend rows above no longer drive the choice. Diesel stays for its typed SQLite queries and compiled-in migrations. The spike passed all five checks with Diesel 2.4.1 and `diesel_migrations` 2.4.0 on Rust 1.97: native SQLite, `rusqlite` linked in the same native binary, the same checks in a real browser, `rusqlite` linked in the same WebAssembly binary, and persistence across a page reload through `sqlite-wasm-vfs` 0.2.0 on IndexedDB (`relaxed-idb`, `synchronous=OFF`). Crash durability in the browser remains untested. The throwaway spike project has been removed.

## 5. The design

### 5.1 Principles

**Identity**

- Ids are 36-character lowercase UUID text. A row a person or agent creates gets a UUIDv7. A row derived from a registered source document gets a UUIDv5 computed from the source record, the record kind and the locator within the source. Writing the same document twice produces the same rows. A document registered with a SHA-256 gets an id computed from the hash; without one it gets a UUIDv7, and a second document with the same name and length is only treated as the same file when the caller says so.
- Every table has a single-column `id` primary key, declared `NOT NULL` (SQLite otherwise accepts NULL in a text key).
- `property` is a thin identity anchor. Descriptive facts are evidence and live elsewhere.
- Parcels, addresses and identifiers attach many-to-many with validity dates. An address is never unique.
- Natural keys are indexed, not UNIQUE. Two sources describing the same sale produce two rows that matching finds and the user merges. `merged_into_id` exists on every mergeable root.

**Three clocks**

| Clock | Question | Where |
|---|---|---|
| Effective date | When was this true in the world? | `as_of_date`, `close_date`, `commencement_date` |
| Capture time | When did the source say so? | `source_record.retrieved_at` |
| Record time | When did this row change here? | `created_at`, `updated_at`, `change_log` |

**Provenance**

- `source_record_id` is required on every observation and every evidence row, with an optional `source_locator` ("p. 3", "row 17").
- `created_by` names the actor that wrote the row. `origin_id` holds the id of the record it was copied from.
- `source.redistributable` records whether data from that source may be passed on.
- `review_status` starts at `unverified`. `verification` is an append-only log of confirmations.

**Facts only [Owner]**

No table stores an opinion. Three boundary calls are stated here so they are visible:

- **[Owner]** View type is out, along with every other view and location descriptor.
- **[Owner]** `special_listing_conditions` stays, as the categories the source reported (real estate owned, short sale, auction, related party).
- **[Owner]** Reported forward-looking figures stay, but only on an `operating_statement` whose `basis` is `pro_forma` (or `budget`, `projected`, `stabilized`). They are never blended into actuals. `sale.net_operating_income` and `sale.capitalization_rate_percent` hold in-place figures only.

**Units and money [Design call]**

| Kind | Storage |
|---|---|
| Money | BIGINT holding exact integer ten-thousandths of the row's currency (1.50 is stored as 15000), one `currency` per row. Money columns carry no suffix, so the type comes from the DDL, not the name; the `currency` column on the same row says which currency. |
| Area, length | DOUBLE holding the value as the source reported it, with its unit in a `<name>_unit` column beside it (`living_area` 1850, `living_area_unit` `square_feet`). Nothing is converted in the fact tables. A CHECK requires the unit whenever the value is present. `area_standard` records the measurement standard where reported. |
| Cross-unit search | The local search projection keeps normalized copies (`building_area_square_meters`, `land_area_square_meters`). Search bounds in any unit are converted the same way before comparing. Derived price-per-area figures use the reported unit, or convert when the caller asks for one. |
| Percent | DOUBLE percentage points (`_percent`); 5.75 means 5.75% |
| Business dates | TEXT `YYYY-MM-DD` (`_date`), with a precision column where partial dates occur |
| System times | BIGINT Unix epoch milliseconds (UTC) in every column ending in `_at`; this is the one meaning of `_at` throughout the schema |

- Money crosses every JSON boundary as a decimal string. Arithmetic is checked.
- One conversion function is used for stored values and for search bounds.
- Typed columns hold what the source reported. Price per square foot, gross rent multiplier and net effective rent (starting rent and stated steps less free months; allowances are not deducted) are computed on read and never written back.

**Extensibility [Design call]**

1. A typed column for anything that screens, sorts or joins comps across asset classes.
2. The `attributes` JSON object for single-valued facts specific to an asset class or a user. Keys must match a field definition.
3. `feature` rows for anything repeating, countable or measurable.

Built-in field definitions ship as a data file inside the crate. The `field_definition` table holds user-defined fields only. The same catalog feeds the MCP schema-discovery tools.

**Replication friendliness**

Every row carries `id`, `locker_id`, `revision`, `created_at`, `updated_at`, `deleted_at`, `created_by` and `origin_id`. `change_log` is written in the same transaction as each change, with a global change id, a transaction id, the device and its counter, and the revision the author saw. A `locker` is the unit that holds records; v1 creates one. References stay inside one locker.

### 5.2 Tables by domain

The full DDL is in the companion SQL file. The eight standard columns are omitted below.

**Identity**

| Table | Purpose and key columns |
|---|---|
| `locker` | Holder of records. `kind`, `name`, default currency and area unit. |
| `actor` | Who wrote a row: user, MCP client, system. |
| `property` | Identity anchor. `name`, `use_class`, `use_type`, `parent_property_id`, `merged_into_id`, `latitude`, `longitude`. |
| `address` | Components, `unparsed_address` as received, and three finding keys: `street_key` (number, street, unit), `postal_key`, `locality_key`. Two addresses match on the street key when their postal codes agree, or their localities agree when a postal code is missing. |
| `property_address` | Role, primary flag, validity dates. |
| `parcel` | `jurisdiction_code`, `parcel_number`, `parcel_number_normalized`, legal description. |
| `property_parcel` | Many-to-many with validity dates. |
| `identifier` | `scheme`, `namespace`, `value` for any subject. |
| `structure` | `kind`, `label`, `ordinal`, `valid_from_date`, `valid_to_date`. |
| `space` | Unit or suite, with lifecycle dates. |
| `party` | `kind`, `name`, `name_normalized`. |

**Physical state**

| Table | Purpose and key columns |
|---|---|
| `observation` | `as_of_date` and precision, `method`, source. Use, rights, occupant type, unit count and basis, project and subdivision names, common interest, association fee and frequency. |
| `site_state` | One per observation. Lot size area, frontage length, depth, zoning, flood zone, topography, entitlement status, buildable units and area. |
| `structure_state` | Whole-structure figures as reported: living area with its source, above-grade finished, all finished, building total, rentable and below-grade areas; `area_standard`; year built and renovated; stories; total and above-grade bed and bath counts; clear height, docks, parking. |
| `space_state` | Per-unit detail when the source reports per unit: floor, levels, bed and bath counts, finished and unfinished area above and below grade. |
| `feature` | `category`, `code`, `count`, `quantity`, `unit`, `year`, `detail`. Never a rating. |

**Market evidence**

| Table | Purpose and key columns |
|---|---|
| `transfer` | Recorded instrument: jurisdiction, type, dates, document number, consideration, transfer tax, interest conveyed. |
| `assessment` | Per parcel or property, authority and tax year: assessed values, the authority's market figure, tax. |
| `sale` | Dates with precision, close and contract price, reported special listing conditions, rights, buyer financing, concessions, in-place capitalization rate, net operating income and occupancy, gross rent at sale. |
| `sale_component` | Reported breakdown: real property, personal property, business value, concession. |
| `sale_portfolio` | Total price and property count for a multi-property deal. |
| `listing`, `listing_event` | Offering, standard status and the source's own status, on-market and listing-contract dates, prices, asking rent and area ranges, reported days on market; status and price history. |
| `lease`, `lease_term` | Type, dates, term, area, rent with basis and period, free rent, tenant improvement allowance, who pays what, expense stop; dated rent steps, escalation rules and abatements. |
| `rent_observation` | Asking, effective or contract rent by unit type. |
| `operating_statement`, `statement_line` | Period and its length, annualized flag, basis label, potential gross income, vacancy, effective gross income, expenses, net operating income; line detail. |

**Links, provenance, history**

| Table | Purpose |
|---|---|
| `source`, `source_record` | Where data comes from; one immutable capture or registered document. |
| `citation`, `verification` | Extra or field-level support; confirmation log. |
| `artifact`, `artifact_link` | Content-addressed file; its attachment to a subject. |
| `party_role` | Buyer, seller, grantor, grantee, tenant, landlord, broker. |
| `field_definition` | User-defined fields. |
| `change_log` | Append-only history. |

**Local, not replicated:** A second migration defines four tables. The three rebuildable search tables (`resolved_state`, `comparable_index` and an FTS5 table) each carry `locker_id`. Every write that touches a property refreshes them in the same transaction, so search is never behind the data. The `local_metadata` table holds the device id and device-wide settings without a `locker_id`. An R*Tree is optional: v1 search uses the `latitude` and `longitude` index with a bounding box.

**Reserved for later:** comp sets, adjustments and ratings; locker membership and record sharing; `lease_space`, multi-parcel junctions for transfers and assessments, parcel lineage, rent rolls, loans, liens, permits, valuations.

### 5.3 Resolver rules [Design call]

1. An event's own observation wins outright.
2. Otherwise each field takes the most recent earlier report. Date decides; `method` only breaks ties on the same date.
3. A partial date is an interval. A sale dated to June does not inherit an observation from 28 June.
4. Nothing is carried past a structure's or space's `valid_to_date`.
5. Features are replaced by whole category. A row with code `none` says the category was checked and is empty. For columns, absence is an explicit zero.
6. Using a later report for an earlier event is off unless the caller asks. When asked, earlier reports still come first; a report inside the event's own interval, then a later one, only fills fields no earlier report gave.
7. Every resolved field reports its observation, its age in days (positive when the report is older than the event, negative when newer), and whether it was exact, carried forward or taken from later.
8. An event with no date resolves only its own observation and is marked undated. Where a kind has a second date (contract, execution, instrument), that date is used when the main one is missing.

Whole-structure figures and per-unit rows are never derived from each other in storage. The read layer sums units only when the structure figure is absent and every unit is present.

### 5.4 Integrity in the database

- Foreign keys throughout, including composite, deferrable keys that bind a sale, listing or lease to an observation of the same property.
- CHECKs for structural enums, non-negative measures, upper-case currency codes, JSON objects, and "an amount needs its basis and period".
- Partial unique indexes on live rows, so a soft-deleted row does not block its replacement.
- Domain vocabularies are TEXT. House vocabularies (lease type) are validated in Rust; lookups taken from the data dictionary are open, so an unknown value is kept and flagged (section 5.9). `standard_status` is closed and has a CHECK.

The DDL was loaded into SQLite 3.51.0, and seventeen invalid inserts (wrong-property observation, dangling listing, negative area, an area without its unit, an unknown unit, JSON `null` attributes, a non-array multi-select, an unknown `standard_status` and others) were each rejected by the intended constraint.

### 5.5 Coverage matrix

Mapped from the label groups of the UAD 3.6 field set and the legacy grid rows, not field by field.

"Attr" is governed `attributes`. "Feature" is `feature` rows. **"Comp layer, not v1"** marks judgment or subject-relative cells.

**UAD 3.6**

| Grid field group | Home |
|---|---|
| Property address | `address` via `property_address` |
| List price, listing status, days on market | `listing` |
| Contract price and date; sale price and date | `sale` |
| Sales concessions, financing type, transfer terms | `sale.concessions_amount`, `sale_component`, `buyer_financing`, `special_listing_conditions` |
| Property rights, annual ground rent | `sale.rights_conveyed`, `observation.rights`; attributes |
| Attached or detached, structure design, dwelling style | `structure_state` |
| Project name, monthly fee, special assessments | `observation`; attributes |
| Common amenities; fee inclusions | Feature |
| Site size, topography, hazard zone | `site_state` |
| Neighborhood name, drainage, primary access, street type | Attr on `site_state` |
| Easements, restrictions, site characteristics | Feature |
| Water frontage and its length | Feature with `quantity` |
| **View type, range and rating; site influence (location)** | **Comp layer, not v1** |
| **Zoning compliance** | **Comp layer, not v1** |
| Year built, construction method | `structure_state` |
| Gross building finished area | `structure_state.finished_area` |
| Noncontinuous finished area, dwelling volume, window surface area | Feature `measure` |
| Heating, cooling, energy features, disaster mitigation | Feature |
| **Functional issues** | **Comp layer, not v1** |
| Unit: floor, levels, bedrooms, baths, areas by grade | `space_state` |
| **Exterior, interior and overall quality and condition; component status; updated or remodeled status** | **Comp layer, not v1** |
| Renovation year | Feature `renovation` with `year` |
| Amenities, vehicle storage, outbuildings | Feature; a `structure` of kind `outbuilding` |
| Data source | `source_record` to `source` |
| Listing history, prior transfers, sales contract | `listing_event`; `transfer` and `sale`; `sale` with status `in_contract` |
| Rent schedule and comparable rentals | `lease`, `rent_observation`; attributes |
| **Opinion of market rent** | **Comp layer, not v1** |
| Gross rent multiplier comparables | `sale.gross_rent` with period and kind |
| **Proximity, weight, adjustments, adjusted and indicated values** | **Comp layer, not v1** |

**Legacy 1004, 1073, 1025, 2055**

| Row | Home |
|---|---|
| Address, sale price, date of sale | As above; precision `month` |
| Data source, verification source | `source_record`; `verification` |
| Sale or financing concessions | `sale` |
| Leasehold or fee simple; site; design (style) | `sale.rights_conveyed`; `site_state`; `structure_state` |
| **Location, view, quality of construction, condition, functional utility** | **Comp layer, not v1** |
| Actual age | `structure_state.year_built` |
| Above-grade room count, bedrooms, baths, gross living area | `structure_state` above-grade columns |
| Basement and finished rooms below grade | Basement area columns; counts are total minus above-grade |
| Heating and cooling, energy items, porch, patio, deck, garage | Feature |
| 1073: HOA assessment, common elements, floor location, project | `observation`; feature; `space_state`; `parent_property_id` |
| 1025: unit breakdown, gross monthly rent | `space_state`; `sale.gross_rent` |
| Price per unit, room and bedroom; gross rent multiplier | Derived on read |

**Commercial**

| Field | Home |
|---|---|
| Sale price, date, buyer, seller | `sale`; `party_role` |
| Price per square foot, unit, acre, buildable unit | Derived on read |
| Real estate versus FF&E and business value | `sale_component` |
| In-place capitalization rate, net operating income, occupancy at sale | `sale` |
| Projected net operating income and income | `operating_statement` with basis `pro_forma` |
| Building area, year built and renovated, clear height, docks, parking | `structure_state` |
| **Building class** | **Comp layer, not v1** |
| Tenant, landlord, suite, floor | `party_role`; `space`; `space_state` |
| Rent per area, lease type, term, dates, free rent, tenant improvement allowance | `lease` |
| Escalations, including fixed then indexed | `lease_term` |
| Expense structure, expense stop, base year | `lease` |
| Options, percentage rent, roof and structure responsibility | Attr on `lease` |
| Land area, zoning, entitlements, buildable units and area | `site_state` |
| Asking rent and available area ranges | `listing` |

**Known gaps**

1. A locker cannot fill a residential grid by itself: the rating cells belong to the comp layer. This is the direct cost of the facts-only decision.
2. A lease over several suites records only its principal space.
3. Money inside `attributes` is a decimal string and cannot be range-indexed.
4. Address matching ships with a simple, versioned normalizer behind a trait. No existing crate was verified as suitable for both native and browser builds.

### 5.6 MCP tool surface [Owner: first-class, read and write]

The MCP server is how records get in. It is designed for an agent that has never seen this database before and is holding a document.

**The workflow the tools are shaped around**

1. Discover the schema.
2. Register the document being read.
3. For each record: find the property, or create it.
4. Write the records in batches, citing the document.
5. Read the per-record results, correct what was rejected, and retry.
6. Tell the user what was written and what needs their review.

**Discovery tools (read)**

| Tool | Returns |
|---|---|
| `describe_schema` | The record kinds, a plain-language description of each, how they relate, and which tool writes each one. Includes the facts-only rule so the agent does not try to write ratings. |
| `describe_fields` (kind) | The field catalog for one kind: name, label, plain-language description, type, unit, allowed values, an example, whether it is required, and common source labels it corresponds to. |
| `map_source_fields` (headers) | For each column heading of an export: the field to write, the transform, how exact the fit is, and whether it is refused as opinion or not stored (section 5.9). |
| `get_settings` | Whether writes are enabled and which tools are available. |

**Source tool (write)**

| Tool | Purpose |
|---|---|
| `register_source_document` | Records the document every later write must cite: file name, media type, SHA-256 if the agent can compute it, byte length, what kind of source it is, and its date. Returns a `source_record_id`. Calling it again for the same document returns the same id. Without a hash, a document with the same name and length is reported, and the agent says whether to reuse it or register a distinct one. |

**Property tools**

| Tool | Purpose |
|---|---|
| `find_property` (read) | Takes any of: address text or components, parcel number and jurisdiction, an external identifier, coordinates, a name. Returns ranked candidates, each with the reason it matched (identifier, parcel, address, street only, name, nearby), a confidence level, its parcel ids, and a short summary of what is already on file. Name and nearby matches are low confidence. |
| `upsert_property` (write) | Creates a property with its address, parcel, identifiers and optional parent property in one call, or updates one by id. If any candidate exists it does not create; it returns them and asks for either a chosen id or an explicit `confirm_new`. |
| `record_observation` (write) | Writes dated physical facts: site, structures, units and features. |

**Evidence tools (write, batched)**

`record_sales`, `record_leases`, `record_listings`, `record_rent_observations`, `record_operating_statements`, `record_transfers`, `record_assessments`.

Each takes an array of records (up to 100) and shares one shape:

| Part | Meaning |
|---|---|
| `property_id` | From `find_property` or `upsert_property`. An assessment may give a `parcel_id` instead. |
| `source` | `source_record_id` and a `locator` such as "p. 3 #2" or "row 17". Each record needs its own locator. |
| Fields | As listed by `describe_fields`. |
| `observation` (optional) | Physical facts as of this event, written and linked in the same call. Sales, leases and listings only; for other kinds use `record_observation`. |
| `space` (optional) | The suite or unit, on leases, listings and rent observations. |
| `portfolio` (optional) | On a sale that is part of a multi-property transaction: a reference shared by its sales, with the total price and property count. |
| `attributes` (optional) | Registered attribute keys only. An unregistered key is refused. |
| `parties` (optional) | Names and roles. |
| `client_reference` | The agent's own label, echoed in the result. |
| `on_duplicate` | `skip` (default), `update` or `create`, per record or as a batch default. `update` needs the record's `revision`. |

Options on every write tool: `dry_run` validates without writing; `atomic` makes the whole batch succeed or fail together (default is per record).

**Values are accepted as the document states them:**

- Money as a decimal string with a currency: `"425000.00"`, `"USD"`. The store keeps it as an exact integer count of ten-thousandths of that currency (`4250000000`); money columns and fields have no name suffix, so `close_price` and `rent` are money because the catalog says so (`type_name` `money`), not because of their names.
- Areas and lengths as a value with a unit: `1850` `square_feet`, `0.25` `acres`. The store keeps the value and the unit exactly as given.
- Dates as `2021-06-15`, `2021-06`, `2021-Q2` or `2021`. The store sets the precision.

**Maintenance and review tools**

| Tool | Purpose |
|---|---|
| `get_record`, `search_records` (read) | Read back by id, or search by kind, property, date range, amount range and area. Results include figures derived on read. An amount range must name its currency, and for rents its basis and period; nothing is converted. |
| `update_record` (write) | Patch a record by id, passing the `revision` it was read at. Changing a record the user has verified also needs `reset_review`, and returns it to unverified. |
| `retract_record` (write) | Soft-delete a record. Limited to unverified records written through MCP. |
| `list_unverified` (read) | Everything written from a given source document or session, for the user's review. |

There is deliberately no tool to mark a record verified. Verification belongs to the user.

**What every write does**

- Runs under an actor named for the MCP client, recorded in `created_by` and `change_log`.
- Lands with `review_status = 'unverified'`.
- Gets a deterministic id from the source record, kind and locator, so a retried call does not create a duplicate.
- Is checked three ways before it is stored. The same locator with the same content is a replay and is skipped. The same locator with different content is a `locator_conflict`. A different record that matches an existing one on its key fields is skipped by default, and when it comes from another document that document is added as a citation, so no source is lost.
- Goes through the same store validation as any other caller.

**Errors an agent can act on**

Each rejected record returns a list of problems with this shape:

| Field | Example |
|---|---|
| `code` | `unknown_field`, `missing_required`, `invalid_value`, `unit_required`, `not_a_fact`, `property_ambiguous`, `possible_duplicate`, `locator_conflict`, `stale_revision`, `not_found`, `tool_disabled`; `unauthorized` and `internal` from the remote interfaces only; and `non_standard_value`, a note that does not reject |
| `path` | `records[3].rent.basis` |
| `message` | "Rent was given without a basis." |
| `expected` | "One of: total, per_square_foot, per_square_meter, per_unit" |
| `received` | `null` |
| `hint` | "A rent quoted as $24.00/SF/yr is basis per_square_foot, period year." |

`not_a_fact` is returned when the agent tries to write a rating or an opinion; the hint says the field is outside v1. `possible_duplicate` returns the existing record's id so the agent can choose `skip` or `update`.

**Settings [Owner]**

- The server can be turned on and off. Enabled is the default.
- A read/write switch and a per-tool switch live in device-local settings. The default is read and write on.
- Settings are checked on every request, so turning the server or a tool off stops a session that is already running.

**Transports**

- stdio, started by the MCP client (`complocker mcp`).
- Streamable HTTP on the loopback interface for applications that embed the library, with a bearer token and `Host` and `Origin` checks. The same listener serves the REST interface (section 5.10).

The MCP adapter is native only, because `rmcp` requires `tokio`. A browser build has the library and no local server.

### 5.7 Diesel mapping notes

`diesel print-schema` infers SQLite types from the declared type name (read from the `diesel_cli` 2.4.1 source):

| Declared name | Diesel type | Rust |
|---|---|---|
| contains `big` and `int` | `BigInt` | `i64` |
| any other name containing `int` | `Integer` | `i32` |
| contains `real` or `float` | `Float` | `f32` |
| contains `double`, `numeric` or `decimal` | `Double` | `f64` |
| `boolean` | `Bool` | `bool` |
| contains `text` or `char` | `Text` | `String` |

**STRICT tables are not used. [Design call]** STRICT permits only INTEGER, REAL and TEXT as type names, which Diesel reads as `i32` and `f32`. Money and epoch milliseconds overflow `i32`, and areas lose precision in `f32`. The DDL therefore declares `BIGINT`, `DOUBLE` and `BOOLEAN`, and the generated `schema.rs` is correct without a patch file. What is lost is SQLite rejecting a value of the wrong storage type, which can only happen through raw SQL. Foreign keys and CHECKs stay.

| Schema concept | Diesel SQL type | Rust side |
|---|---|---|
| UUID text id | `Text` | `String` in the row struct; `Id` at the store boundary |
| Money columns (no suffix; declared `BIGINT`) | `BigInt` | `i64` in the row struct; `Money` at the boundary |
| `_at` | `BigInt` | `i64` |
| measures, `_percent` | `Double` | `f64` |
| `_unit` | `Text` | `String`; `AreaUnit` or `LengthUnit` at the boundary |
| `_date` | `Text` | `String`; not Diesel's `Date`, so the text form stays portable |
| Date precision and other CHECKed enums | `Text` | `String`; Rust enums at the boundary |
| `attributes` | `Text` | `String`; a JSON map at the boundary |
| Flags | `Bool` | `bool` |

Other points for the builder:

- Row structs hold plain values and the store converts to the core types, so the core crate needs no database traits and stays free of Diesel.
- CHECKs and composite foreign keys are invisible to Diesel; a violation arrives as a database error. `joinable!` is generated only for single-column keys.
- Five tables exceed 32 columns (`sale`, `lease`, `structure_state`, `space_state`, `listing`), so the `64-column-tables` feature is needed.
- `change_log.sequence` is the one rowid key; set `sqlite_integer_primary_key_is_bigint = true`.
- Exclude the FTS5 table from `print-schema`.

| Query | Approach |
|---|---|
| CRUD and change-log writes | Typed DSL |
| Dynamic comp search | Typed DSL with `.into_boxed()` |
| Full-text search, filters on `attributes` keys | `diesel::sql_query` |
| Great-circle distance | Rust, after a bounding-box prefilter |

Migrations use the `diesel_migrations` layout and are compiled in with `embed_migrations!`:

```
migrations/sqlite/<timestamp>_initial/up.sql
migrations/sqlite/<timestamp>_initial/down.sql
```

There is no Postgres migrations directory. A Postgres deployment keeps its own schema, which must read and write the same data format as this one.

Every write transaction is `BEGIN IMMEDIATE`. The database file must not live in a cloud-synced folder.

### 5.8 Crate layout

```
CompLocker/
  crates/
    complocker-core/     types, units, money, typed record inputs and their schemas, resolver, matching rules; no I/O
    complocker-store/    Diesel schema, models, repositories, search, change log, validation
    complocker/          the public library: `Locker`, one typed method per tool, the tool table and dispatcher;
                         features `mcp` (rmcp adapter) and `rest` (axum routes, OpenAPI), both native only
    complocker-cli/      `complocker` binary: init, search, unverified, verify, check, mcp
  migrations/sqlite/     Diesel migration directories
  registry/              attribute keys and house feature categories; standards/data_dictionary/ holds the
                         generated dictionary subset, the routing file and its NOTICE
  xtask/                 generator that fetches the pinned dictionary file and writes the subset
  diesel.toml
```

- `complocker-core` knows no SQL, so the resolver and matching can be tested without a database.
- `complocker-store` is the only crate that depends on Diesel. Every write passes through it.
- `complocker` is the only crate applications depend on (section 5.10). Its `mcp` and `rest` adapters hold no rules of their own. They translate a call into a dispatcher call and its reply into the protocol's form.

### 5.9 Naming from the RESO Data Dictionary [Owner]

Many users will bring in MLS exports, so residential fields follow the RESO Data Dictionary 2.1 closely.

> Residential field names and lookup values in CompLocker are derived from the RESO Data Dictionary 2.1, published by the Real Estate Standards Organization (RESO), and converted to snake_case. CompLocker is an independent project. It is not certified by, endorsed by, sponsored by, or affiliated with RESO. "RESO" is a trademark of the Real Estate Standards Organization.

The README and the `NOTICE.md` beside the generated dictionary subset must carry that paragraph word for word. A field description may use the short form: "Corresponds to the RESO Data Dictionary field `ClosePrice`."

**Wording and naming rules**

- Never say "RESO compliant", "RESO compatible", "RESO certified", "RESO-ready" or anything that implies certification, endorsement or affiliation. No RESO logos or badges.
- "reso" never appears in a crate, binary, command, package or module name. Data labels (the identifier scheme `reso_listing_key`, the code system `reso_data_dictionary`) are descriptive and allowed.
- Only a generated subset of the dictionary is committed, in `registry/standards/data_dictionary/`, with its own `NOTICE.md`: it is derived from RESO material under the RESO EULA and is not covered by this project's licence. The full upstream file is fetched by a generator script that pins it by commit and SHA-256.

**How names are derived**

1. Take the dictionary field name and convert it to snake_case by rule alone: `BedroomsTotal` → `bedrooms_total`, `MLSAreaMajor` → `mls_area_major`, `BuyerAgentAOR` → `buyer_agent_aor`, `PoolPrivateYN` → `pool_private_yn`. Acronyms are not expanded and `YN` is kept, because the dictionary pairs fields such as `Heating` and `HeatingYN`. Every name that differs from the rule's output (`StateOrProvince` → `region`, `CapRate` → `capitalization_rate_percent`, `FrontageLengthNumeric` → `frontage_length`) is a row in the routing file, which is the one override table. Names that do not come from the dictionary are spelled out in full words; the only short tokens allowed anywhere are `id`, `url`, `json`, `sql`, `uuid`, `http`, `mcp`, `pdf`, `csv`, `mls`, `cli` and `yn`.
2. Money columns take the dictionary name with no suffix, and percent columns end in `_percent`: `ClosePrice` → `close_price`, `CapRate` → `capitalization_rate_percent`. A measure keeps the dictionary name and gains a unit column: `LivingArea` → `living_area` with `living_area_unit`, `FrontageLengthNumeric` → `frontage_length` with `frontage_length_unit`.
3. The table follows the observation and evidence split; the column takes the dictionary-derived name. `ClosePrice` is on `sale`, `BedroomsTotal` on `structure_state`, `StandardStatus` on `listing`.
4. A dictionary name is used only where the meaning is the same. `finished_area`, the `*_above_grade` counts, `rights`, `attachment`, `use*` and `project_name` keep house names. So do all of `lease`, `lease_term`, `operating_statement`, `transfer`, `assessment`, and the international address columns `region` and `administrative_area`.
5. **An overloaded dictionary field never lands in a same-named column when its meaning changes.** On a lease record (`PropertyType` Residential Lease or Commercial Lease), `ClosePrice` is the rent and goes to `lease.rent`, and `ListPrice` goes to `listing.asking_rent`. Neither is ever written to `close_price` or `list_price`. This is a tested rule.

**Lookup values**

- Stored in snake_case: `active_under_contract`, `real_estate_owned`, `planned_development`.
- A generated table maps each stored key back to the dictionary's exact strings (key, display name, synonyms). The reverse cannot be done by rule: 334 values do not survive a mechanical round trip.
- On the way in, the dictionary key, its display name, the snake form, or a synonym that belongs to exactly one value are all accepted. Some dictionary synonyms belong to two values ("Temp Off Market" to Hold and Withdrawn, "Flat" to Apartment and Condominium). Those are never guessed: in an open lookup the text is kept as a local value with a note naming the candidates, and in a closed lookup it is `invalid_value`.
- `MlsStatus`, `City` and `Country` have no enumerated values in the dictionary and are stored as given.
- Lookups are open. A value the lookup does not know is kept, in snake_case, and flagged with a `non_standard_value` note; it is never refused. `standard_status` is the one closed lookup: nine of the dictionary's eleven values. `Delete` and `Incomplete` describe a feed record, not a listing, so a record carrying one is skipped.
- Values the dictionary lacks are added as extension keys in the same style, such as `related_party` and `arms_length` for `special_listing_conditions`. `standard` in the dictionary does not mean arm's length, and that is never inferred.
- Single-choice lookups are TEXT columns. The three multi-select lookups that are columns (`special_listing_conditions`, `buyer_financing`, `architectural_style`) are JSON arrays, like `attributes`. The long tail of multi-select lookups (heating, cooling, roof, parking features and the rest) are `feature` rows whose category is the lookup's snake_case name, with `code_system` recording whether the code is a dictionary value, an extension, or local to the source.
- Area and length units are a closed set with a CHECK (`square_feet`, `square_meters`, `acres`, `hectares`; `feet`, `meters`, `yards`), shared with lease and commercial fields. The dictionary's unit strings ("Square Feet", "Acres", "Yards") are accepted on input. A dictionary unit field (`LivingAreaUnits`, `BuildingAreaUnits`, `LotSizeUnits`, `FrontageLengthNumericUnit`) fills the unit of its measure; a column with no unit field needs the caller to state the unit. The value is stored in the unit the source used.

**Mapping** (dictionary field → where it is stored; this list is the source for the routing file)

| Table | Dictionary fields |
|---|---|
| `sale` | `ClosePrice` → `close_price` (sale records only); `CloseDate`; `PurchaseContractDate`; `SpecialListingConditions`; `BuyerFinancing`; `ConcessionsAmount` → `concessions_amount`; `ConcessionsComments` |
| `lease` | On lease records: `LeaseRate` with `LeaseRateUnit` and `LeaseRateFrequency` → `rent` with its basis and period; `LeaseAmount` with `LeaseAmountFrequency` → `rent`, basis `total`; `ClosePrice` → `rent` only when the caller states basis and period (`unit_required` otherwise); `CloseDate` → `execution_date`, an approximate fit, never `commencement_date`; `LeaseTerm` → `term_months` for its fixed-length values, otherwise the attribute `lease.lease_term` |
| `listing` | `StandardStatus`; `MlsStatus`; `ListPrice` → `list_price` (lease records: `asking_rent`); `OriginalListPrice` (lease records: the first event's `rent`); `ListingKey` and `ListingId` as identifiers of the listing; `OnMarketDate`; `ListingContractDate`; `PurchaseContractDate`; `OffMarketDate`; `DaysOnMarket`; `CumulativeDaysOnMarket` |
| `listing_event` | Dated status fields (`WithdrawnDate`, `CancellationDate`, `BackOnMarketDate`, `ContractStatusChangeDate`) → one event each with `standard_status`; price history → `list_price` (lease records: `rent`) |
| `structure_state` | `LivingArea` → `living_area` with `LivingAreaSource`; `AboveGradeFinishedArea` with its source; `BelowGradeFinishedArea`; `BelowGradeUnfinishedArea`; `BuildingAreaTotal`; `BedroomsTotal`; `BathroomsFull`; `BathroomsThreeQuarter`; `BathroomsHalf`; `StoriesTotal`; `YearBuilt` with `YearBuiltSource`; `YearRenovated`; `ArchitecturalStyle`; `PropertyCondition` (construction-stage values only) → `construction_status`; `ParkingTotal`; `NumberOfUnitsTotal`; `NumberOfDockDoors`; `NumberOfDriveInDoors` |
| `space_state` | The same area, bedroom and bath fields for a unit; `EntryLevel`; `Stories` |
| `site_state` | `LotSizeArea` with `LotSizeUnits` → `lot_size_area` (`LotSizeAcres` and `LotSizeSquareFeet` only when it is absent); `FrontageLengthNumeric`; `Zoning`; `Topography` |
| `observation` | `PropertyType` (the use part only) → `use_class`; `PropertySubType` → `use_type`; `CommonInterest`; `SubdivisionName`; `OccupantType`; `NumberOfUnitsTotal`; `NumberOfBuildings`; `AssociationFee` with `AssociationFeeFrequency` |
| `rent_observation` | Unit-type rows: beds → `bedrooms_total`, baths, unit count, actual rent → `rate` |
| `address` | `UnparsedAddress`; `StreetNumber`; `StreetDirPrefix`; `StreetName`; `StreetSuffix`; `StreetDirSuffix`; `UnitNumber`; `City`; `StateOrProvince` → `region`; `PostalCode`; `CountyOrParish` → `administrative_area`; `Country`; `Latitude`; `Longitude` |
| `parcel` | `ParcelNumber`; `TaxLegalDescription` → `legal_description`; `TaxLot` and `TaxBlock` → `attributes` |
| `assessment` | `TaxAnnualAmount` → `tax_amount`; `TaxYear`; `TaxAssessedValue` → `assessed_total` |
| `identifier` | `ListingKey` → scheme `reso_listing_key` and `ListingId` → `reso_listing_id`, both on the listing; `UniversalParcelId` → `universal_parcel_id` on the parcel; `UniversalPropertyId` → `universal_property_id` on the property |
| `feature` | Multi-select component and system lookups, one row per value: `Heating`, `Cooling`, `Basement`, `Roof`, `Flooring`, `ConstructionMaterials`, `FoundationDetails`, `ParkingFeatures`, `PoolFeatures`, `FireplaceFeatures`, `Appliances`, `Utilities`, `WaterSource`, `Sewer`, `WaterfrontFeatures`, `LotFeatures`, `Levels`, `CommonWalls`, `AssociationAmenities`, `AssociationFeeIncludes`, `AccessibilityFeatures`, `GreenEnergyEfficient`, `PatioAndPorchFeatures`; garage and carport counts → `vehicle_storage` |

**Points that need care**

- `LivingArea` has its own column. The dictionary does not say whether it includes below-grade space, and practice varies by MLS, so it is never written to `above_grade_finished_area`.
- `listing.on_market_date` and `listing.listing_contract_date` are separate, as in the dictionary. The earlier single list date was ambiguous.
- Both universal identifiers are stored as identifiers only. A match on the parcel one ranks like a parcel-number match; neither decides property identity.
- The dictionary has no currency. It comes from the feed or the locker default.
- Dictionary counts are decimals. A fractional count (2.5 garage spaces) goes in a feature's `quantity`; a fractional value for an integer column is `invalid_value`.

**Facts-only exclusions**

- Refused as opinion (`not_a_fact`): `View`, `ViewYN`, `YearBuiltEffective`, `BuildingClass`, `BedroomsPossible`, `PossibleUse`, `WalkScore`, `ProFormaCapRate`; the `PropertyCondition` values `fixer` and `updated_remodeled`; the `LotFeatures` values `private`, `secluded` and `views`; the `ExteriorFeatures` value `private_yard`. The construction-stage values of `PropertyCondition` (`new_construction`, `under_construction`, `to_be_built`) are facts and go to `construction_status`. The field is multi-select: each value is routed on its own, and two construction-stage values in one record are `invalid_value`. `GeneralCondition` is a rating and is refused.
- Not stored: `PublicRemarks`, `PrivateRemarks`, other marketing text, showing and compensation fields. The `remarks` columns on `sale`, `lease` and `listing` are the user's own notes about the record, and are documented that way to agents. A fact stated in source remarks can be recorded in its own field, citing the document.

**The header-mapping tool**

`map_source_fields` takes the column headings of an export and returns, for each, the field to write, the transform to apply, how exact the fit is, and whether the heading is refused or not stored. It is an index over the dictionary's field names, display names and synonyms plus this project's own labels. It holds no mapping of its own.

### 5.10 Public library API and REST interface [Owner: both; shapes are design calls]

**Intent.** A Rust program can use CompLocker without MCP, through a small documented API. An application on the same device that does not speak MCP can use it over HTTP. Every interface runs the same code, so a rule is written once.

```
 Rust caller ──────────────► complocker::Locker  (typed methods, one per tool)
 MCP client ──► mcp adapter ─┐                 │
 HTTP client ─► rest adapter ┴► Dispatcher ────┘ (tool name + JSON arguments)
 command line ─────────────► complocker::Locker
```

**The library [Owner: a stable public surface; Design call: where and how]**

- **One facade crate, `complocker`.** It is the only crate with a stability promise. `complocker-core` and `complocker-store` are implementation crates; applications depend on `complocker`.
- **`Locker`** is the entry point: `Locker::open(path)` and `Locker::open_in_memory()`. It has one method per tool, with the tool's name, taking the typed inputs of section 5.6 and returning typed outcomes.

| Group | Methods |
|---|---|
| Discovery | `describe_schema`, `describe_fields`, `map_source_fields`, `get_settings` |
| Sources and properties | `register_source_document`, `find_property`, `upsert_property`, `record_observation` |
| Evidence | `record_sales`, `record_leases`, `record_listings`, `record_rent_observations`, `record_operating_statements`, `record_transfers`, `record_assessments` |
| Reading and maintenance | `get_record`, `search_records`, `update_record`, `retract_record`, `list_unverified` |
| Owner only (no tool) | `verify_record`, `define_attribute`, `set_setting`, `check_integrity`, `rebuild_projections` |

- **Typed in, typed out.** `record_sales(&[NewSale], &BatchOptions)` returns one result per record, as the tool does. A caller holding JSON uses the dispatcher instead; both paths end in the same store function and give the same result.
- **Who is calling.** A `Locker` acts as one caller: a kind and a name, recorded in `created_by` and the change log. `open` acts as the user. An importer or an adapter names itself with `acting_as`. Rules that depend on the caller (an MCP or REST caller cannot verify, and can retract only unverified records it wrote) are decided inside the `Locker` methods from the caller's kind.
- **Errors.** One `complocker::Error`: `Problems(Vec<Problem>)` for anything the caller can fix, in the error shape of section 5.6, and `Database` or `Migration` for failures it cannot. The enum is `#[non_exhaustive]`.
- **What is public.** The typed inputs, value types (`Id`, `Money`, `Currency`, `Area`, `Length`, `PartialDate`, the rate and range types, `LookupCode` and the vocabulary enums), `Kind`, `Problem` (which is a standard error), the outcome and query types, the field documentation types, and the tool table. **What is not:** the store, transactions, row structs, the Diesel schema and every Diesel type, migrations, and the projection tables. No public signature names a Diesel type, so the storage stack can change without breaking callers.
- **Features.** Default features give the library alone, and that is what builds for the browser. `mcp` adds the MCP adapter and `rest` adds the REST adapter. Both are off by default, native only, and refuse to compile for `wasm32`.
- **Versioning before 1.0.** A breaking change to the public API, a tool or a REST route raises the minor version (0.x) and is listed in the changelog; patch releases only add. Public enums and reply structs are `#[non_exhaustive]`. A database file is always migrated forward on open; a release never requires a new file. The minimum Rust version is stated, and raising it is a minor release.
- **Documentation.** Every public item has a doc comment. The crate documentation carries three examples that run as tests: write a sale from a registered document and find it again; read the problems from a rejected record; list unverified records and verify one.

**The REST interface [Owner: on device, 1:1 with the tools; Design call: the details]**

- **Routes are the tools.** Each tool has exactly one route, `/v1/<tool name>`, and there is no route without a tool except the OpenAPI document. The five read tools whose arguments are plain values use `GET` with query parameters: `describe_schema`, `describe_fields`, `get_settings`, `get_record`, `list_unverified`. Every other tool uses `POST` with the tool's arguments as a JSON body. The reply body is the tool's reply, unchanged.

| Example | Meaning |
|---|---|
| `GET /v1/describe_fields?kind=sale` | The field catalog for sales |
| `POST /v1/record_sales` with `{"records": [...]}` | Write a batch of sales |
| `GET /v1/openapi.json` | The OpenAPI 3.1 document |

- **Generated, not written.** The router and the OpenAPI document are both built from the tool table. Request and reply schemas are the `schemars` schemas of the same Rust types the library takes and returns. Adding a tool adds its route and its documentation.
- **One loopback server.** REST and the MCP HTTP transport share one listener: `/mcp` and `/v1/...`. They share the bearer token and the `Host` and `Origin` checks, which run before either.
- **Settings.** `rest.enabled` turns REST off on its own and `mcp.enabled` does the same for MCP; neither affects the other. The write switch (`remote.writes`) and the per-tool switches (`remote.tool.<name>`) apply to both remote interfaces and to `complocker call`, and are read on every request. They do not apply to direct library calls: the embedding application is the owner.
- **Attribution.** A REST write runs under an actor of kind `rest`, named from the `X-Client-Name` header, and lands unverified like an MCP write. Every holder of the token is trusted equally: a client name is attribution, not authentication. Only the owner verifies; an automated caller needs `reset_review` to change a verified record and can retract only unverified records it created itself.
- **Errors.** The body is the same `{"problems": [...]}` as MCP, including for failures that happen before any tool runs (a bad token, a refused `Host`, a body that is not JSON, an unknown route), so a client parses one shape. The status code comes from the first problem's code:

| Status | When |
|---|---|
| 200 | The call ran. A batch with some rejected records is still 200; each record carries its own result. |
| 400 | The body is not JSON, or a query parameter cannot be read |
| 401, 403 | Token missing or wrong (401, `unauthorized`); `Host` or `Origin` refused (403, `unauthorized`); `tool_disabled` (403) |
| 404 | `not_found`, or no such route |
| 409 | `stale_revision`, `locator_conflict`, `possible_duplicate`, `property_ambiguous` |
| 422 | `unknown_field`, `missing_required`, `invalid_value`, `unit_required`, `not_a_fact` |
| 500 | A database failure (`internal`) |

- **On device only.** The server binds to the loopback interface and nothing else. There is no TLS, no user accounts and no remote access in v1.

**One contract [Design call]**

- The **tool table** in the `complocker` crate is the canonical contract: for each tool its name, description, whether it writes, its argument type and its reply type. Both types are Rust structs with `serde` and `schemars`.
- Everything else is derived from it or tested against it: the `Locker` methods, the MCP tool list, the REST routes, the OpenAPI document and `describe_schema`.
- The contract has a version, `1.<minor>`, separate from the crate version. Adding a tool, an optional field, a lookup value or a problem code raises the minor. Removing or changing one is a new major and a new `/v2` prefix. Clients must ignore fields they do not know.
- A generated snapshot of the contract (tool names and schemas) is committed. A test fails when the code and the snapshot differ, so the contract changes only on purpose.

**Version and capability negotiation**

- `describe_schema` returns the contract version and the tools available to this caller right now, after settings.
- Over MCP, the protocol's own version negotiation is used; the server also reports the contract version under an experimental capability named `complocker`. No handshake of its own is added, and nothing depends on the opening exchange alone: `describe_schema` always answers. Every MCP tool declares an output schema and replies with structured content.
- Over REST, the contract version is `info.version` of the OpenAPI document and the major is the path prefix.
- A tool that exists but is switched off answers `tool_disabled`; a tool this build does not have answers `not_found`. A caller can rely on those two answers instead of guessing from version numbers.

**Which interface for which use**

| Use | Interface | Why |
|---|---|---|
| A Rust application embedding the library, native | The `complocker` crate, in process | Typed, no serialization, one process, one file |
| A Rust application embedding the library, in the browser | The `complocker` crate, in process, default features | A browser cannot start a process or open a listener |
| An application that loads plugins as separate programs | `complocker mcp` over stdio | It is JSON-RPC over stdio with a standard handshake, a crash cannot take the application down, and it is the same surface agents use |
| AI agents | MCP over stdio, or over loopback HTTP | Section 5.6 |
| Scripts in other languages on the same device | REST with OpenAPI, or `complocker call <tool>` for one call with no server | Any language has an HTTP client; generated clients come from the OpenAPI document |

- **One adapter, two transports.** An application that runs natively and in the browser can write its adapter once against tool names and JSON arguments: over stdio MCP to a separate `complocker` process on the desktop, and to the in-process dispatcher in the browser. The separate process gives crash isolation and independent upgrades, and keeps each program's SQLite its own; linking in process ties both to one SQLite build.
- **No protocol of its own.** An embedding application whose plugin protocol is JSON-RPC over stdio can start `complocker mcp` as it is. If such a protocol adds its own greeting or encoding, the adapter for it is a few lines over the dispatcher, like the MCP and REST adapters. v1 does not build one, and does not add a binary encoding: batches are small.
- **The dispatcher builds for the browser.** It needs no async runtime. A browser embedding can pass the same tool calls over its own message channel.
- **Not in v1:** a sandboxed WebAssembly component build. The database needs a file system the sandbox would have to supply; the in-process crate covers the browser.
- **Provider adapters.** An application that defines its own comparable-source and property-record provider interfaces can implement them over two calls each: `search_records` and `get_record` for comparables, `find_property` and `get_record` for property records. Results already carry their source and review status. The adapters belong to the application; CompLocker keeps the calls stable.

**Library choice [Design call]**

| Option | Verdict |
|---|---|
| `axum` 0.8 for routing, with the OpenAPI document assembled by one function from the tool table and the `schemars` schemas | **Chosen.** The routes are a table, so the document is a loop over it. OpenAPI 3.1 uses the JSON Schema dialect `schemars` 1.x already emits. `axum` shares `hyper` and `tower` with `rmcp`, so `/mcp` mounts in the same router. |
| `aide` | Not now. Its stable release (0.15.1) is built on `schemars` 0.9; this project uses 1.2, and the release that moves is still an alpha. Worth revisiting when it is stable. |
| `utoipa` | No. It has its own schema derive, which would be a second definition of every field beside the `schemars` one. |

**Contract tests**

- Every tool has exactly one route and every route has a tool.
- Every route appears in the OpenAPI document with the tool's name as `operationId`, and its request schema equals the MCP input schema.
- The same input gives the same result through the typed method, the dispatcher and REST, compared after removing generated ids and timestamps.

## 6. What is left to the builder

In order:

1. **The spike.** (Done; see the update in section 4.3.) A throwaway project that opens a database with Diesel on native SQLite and on browser WASM through `sqlite-wasm-rs`, runs an embedded migration, and writes and reads a row with an `i64` and an `f64`. In the browser the row must still be there after the page is reloaded, on a persistent storage backend, not only in memory. The browser half runs in a real browser, and the migration includes an FTS5 table, a JSON CHECK, a deferred composite key and a clock read. It must also link alongside `rusqlite` in one binary on each target. If the browser half fails, the fallback is `rusqlite` with `refinery`, which must pass the same checks before it is chosen; the DDL does not change.
2. **The migration.** The companion SQL file becomes the first `up.sql`. Write the matching `down.sql`.
3. **The field catalog.** Every record a caller can write is a typed input struct in the core crate; its fields carry the description, unit, allowed values and example, and the MCP schemas and discovery output are generated from it. Attribute keys and feature categories are registered in a small built-in file. A test writes every advertised example through the real tools and reads it back. Residential names and lookups come from the generated dictionary subset (section 5.9).
4. **The store.** Validation, deterministic ids, the change log, locker-local reference checks, and an integrity pass for the polymorphic link tables.
5. **Matching.** The property waterfall and the address normalizer.
6. **The resolver and local projections**, including their table definitions.
7. **The public library.** `Locker` with the owner-only methods first, used by the command line; then one typed method per tool, built together with that tool.
8. **The MCP server**, starting with discovery, `register_source_document`, `find_property`, `upsert_property` and `record_sales`, then the remaining kinds.
9. **An end-to-end test**: a real sample PDF of sale comps (with its extracted text kept as a golden file) and a sample CSV of lease comps, driven through the MCP tools by a scripted client, including a deliberately wrong mapping that the error shape must let the client correct. A second test ingests a committed, fully synthetic residential export (messy headers, an overloaded `ClosePrice` on lease rows, opinion columns, a duplicate row) with a golden mapping file for its header row; it asserts exact counts per outcome.

Not verified in this design, and to be confirmed while building:

- That Diesel works in the browser for this project (the spike).
- The exact `rmcp` macro and handler names.
- That the `rmcp` streamable HTTP service mounts inside an `axum` 0.8 router, and the `schemars` setting that places shared definitions under `components/schemas`.
- Whether Diesel has a native JSON type for SQLite; mapping `attributes` as text works either way.
- That FTS5 is available in the SQLite build each target ends up with.

Settled points [Design call]:

1. `find_property` candidates that match only as "nearby" are never accepted automatically. The agent must pass a chosen property id or an explicit `confirm_new`, which in practice means asking the user.
2. v1 stores the source document's name, media type, hash, byte length and per-record locators, not the document bytes. Agents often cannot pass file bytes over MCP. Storing the document as an artifact can be added later without a schema change to `source_record`.
