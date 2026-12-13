-- CompLocker v1 DDL (SQLite), written for Diesel: declared type names are the ones diesel print-schema maps correctly
-- (BIGINT -> BigInt/i64, DOUBLE -> Double/f64, BOOLEAN -> Bool, INTEGER -> Integer/i32, TEXT -> Text). Not STRICT for that reason.
-- Every synced table starts with the same eight columns:
--   id, locker_id, revision, created_at, updated_at, deleted_at, created_by, origin_id
-- id is UUIDv7 for rows a person or agent creates and UUIDv5 for rows an importer derives from a capture.
-- origin_id is the id of the record this row was copied from (record-level sharing lineage); no foreign key on purpose.
-- Money columns are BIGINT holding exact integer ten-thousandths of the row's currency; the currency column on the same row names the currency.
-- Percent columns end in _percent (DOUBLE, percentage points). _date = TEXT 'YYYY-MM-DD'.
-- System timestamps (every column ending in _at) are BIGINT Unix epoch milliseconds (UTC).
-- An area or length column (DOUBLE) holds the value as the source reported it; its unit is in <name>_unit beside it.
-- Nothing in these tables is converted. Cross-unit search uses normalized copies in the local search projection.
-- Residential column names are derived from RESO Data Dictionary 2.1 field names, converted to snake_case.
-- No table stores a condition, quality, desirability, view or value opinion.
-- Run with PRAGMA foreign_keys = ON on every connection.

CREATE TABLE locker (
  id            TEXT PRIMARY KEY NOT NULL,
  kind          TEXT NOT NULL CHECK (kind IN ('personal','shared','reference')),
  name          TEXT NOT NULL,
  default_currency  TEXT CHECK (default_currency GLOB '[A-Z][A-Z][A-Z]'),
  default_area_unit TEXT CHECK (default_area_unit IN ('square_feet','square_meters')),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT
);

CREATE TABLE actor (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  kind          TEXT NOT NULL CHECK (kind IN ('user','import','mcp','rest','sync','system')),
  display_name  TEXT NOT NULL
);

-- ---------- provenance ----------
CREATE TABLE source (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  kind          TEXT NOT NULL,                     -- 'mls','public_record','vendor','broker','owner','inspection','report_file','user'
  name          TEXT NOT NULL,
  namespace     TEXT,
  redistributable BOOLEAN CHECK (redistributable IN (0,1)),   -- NULL = unknown; gates any future record sharing
  license_note  TEXT
);

CREATE TABLE artifact (                            -- content-addressed blob: deed, photo, flyer
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  sha256        TEXT NOT NULL,
  media_type    TEXT NOT NULL,
  byte_length      BIGINT NOT NULL CHECK (byte_length >= 0),
  storage_reference   TEXT NOT NULL,
  title         TEXT
);
CREATE INDEX artifact_sha256_index ON artifact (sha256);

CREATE TABLE source_record (                       -- immutable capture; a correction is a new row
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  source_id     TEXT NOT NULL REFERENCES source(id),
  record_kind   TEXT NOT NULL,
  external_id   TEXT,
  file_name     TEXT,                              -- for a registered document
  media_type    TEXT,
  byte_length      BIGINT CHECK (byte_length >= 0),     -- length of the registered document, when known
  document_date TEXT,                              -- the date the document carries, as stated
  document_date_precision TEXT NOT NULL DEFAULT 'day' CHECK (document_date_precision IN ('day','month','quarter','year')),
  capture_method TEXT NOT NULL CHECK (capture_method IN ('feed','scrape','language_model_extraction','manual','bulk','import')),
  retrieved_at BIGINT NOT NULL,
  source_modified_at BIGINT,
  url           TEXT,
  payload       TEXT CHECK (payload IS NULL OR json_valid(payload)),
  payload_sha256 TEXT,
  artifact_id   TEXT REFERENCES artifact(id),
  confidence    DOUBLE CHECK (confidence BETWEEN 0 AND 1),
  supersedes_id TEXT REFERENCES source_record(id)
);
CREATE INDEX source_record_external_index ON source_record (source_id, record_kind, external_id);

-- ---------- identity ----------
CREATE TABLE property (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  merged_into_id TEXT CHECK (merged_into_id <> id),
  name          TEXT,
  name_normalized     TEXT,                              -- upper-cased letters and digits of name; a weak finding key
  use_class     TEXT,                              -- finding label only; dated use lives on observation
  use_type      TEXT,
  parent_property_id TEXT REFERENCES property(id) CHECK (parent_property_id <> id),
  latitude      DOUBLE CHECK (latitude BETWEEN -90 AND 90),
  longitude     DOUBLE CHECK (longitude BETWEEN -180 AND 180),
  geocode_accuracy TEXT
);
CREATE INDEX property_locker_index ON property (locker_id, deleted_at);
CREATE INDEX property_location_index ON property (latitude, longitude);
CREATE INDEX property_name_index ON property (name_normalized);
CREATE INDEX property_parent_index ON property (parent_property_id);
CREATE INDEX property_merged_index ON property (merged_into_id);
CREATE INDEX property_origin_index ON property (origin_id);

CREATE TABLE address (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  merged_into_id TEXT CHECK (merged_into_id <> id),
  country       TEXT NOT NULL CHECK (country GLOB '[A-Z][A-Z]'),
  unparsed_address TEXT,                              -- as received; always kept
  street_number TEXT, street_direction_prefix TEXT, street_name TEXT,
  street_suffix TEXT, street_direction_suffix TEXT,
  unit_type     TEXT, unit_number TEXT,
  sublocality   TEXT, city TEXT, region TEXT,
  postal_code   TEXT, administrative_area TEXT, administrative_area_code TEXT,
  latitude      DOUBLE CHECK (latitude BETWEEN -90 AND 90),
  longitude     DOUBLE CHECK (longitude BETWEEN -180 AND 180),
  geocode_accuracy TEXT,
  street_key    TEXT,                              -- normalizer output: number, street and unit; not unique
  postal_key    TEXT,                              -- normalized postal code, when given
  locality_key  TEXT,                              -- normalized city and region, when given
  match_scheme  TEXT,
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object')
);
CREATE INDEX address_match_index ON address (match_scheme, country, street_key);

CREATE TABLE property_address (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  property_id   TEXT NOT NULL REFERENCES property(id),
  address_id    TEXT NOT NULL REFERENCES address(id),
  role          TEXT NOT NULL DEFAULT 'situs',
  is_primary    BOOLEAN NOT NULL DEFAULT 0 CHECK (is_primary IN (0,1)),
  valid_from_date TEXT, valid_to_date TEXT
);
CREATE INDEX property_address_property_index ON property_address (property_id);
CREATE INDEX property_address_address_index ON property_address (address_id);

CREATE TABLE parcel (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  merged_into_id TEXT CHECK (merged_into_id <> id),
  jurisdiction_code TEXT NOT NULL,                 -- ISO 3166-2 plus local authority code, e.g. 'US-GA/13121'
  parcel_number TEXT NOT NULL,                     -- as issued
  parcel_number_normalized TEXT NOT NULL,                -- alphanumerics only, upper-cased
  unit_designator TEXT,
  legal_description TEXT,
  land_area DOUBLE CHECK (land_area >= 0),
  land_area_unit TEXT CHECK (land_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((land_area IS NULL) = (land_area_unit IS NULL)),
  boundary_geojson TEXT CHECK (boundary_geojson IS NULL OR (json_valid(boundary_geojson) AND json_type(boundary_geojson) = 'object')),
  retired_date  TEXT,
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object')
);
CREATE INDEX parcel_natural_index ON parcel (jurisdiction_code, parcel_number_normalized);  -- deliberately not UNIQUE

CREATE TABLE property_parcel (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  property_id   TEXT NOT NULL REFERENCES property(id),
  parcel_id     TEXT NOT NULL REFERENCES parcel(id),
  is_primary    BOOLEAN NOT NULL DEFAULT 0 CHECK (is_primary IN (0,1)),
  valid_from_date TEXT, valid_to_date TEXT
);
CREATE INDEX property_parcel_property_index ON property_parcel (property_id);
CREATE INDEX property_parcel_parcel_index ON property_parcel (parcel_id);

CREATE TABLE area (                                -- a named boundary drawn or imported by a person
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  name          TEXT NOT NULL,                     -- as the person gave it
  name_normalized     TEXT NOT NULL,
  category      TEXT,                              -- free finding label: 'school_district', 'market_area'
  description   TEXT,
  boundary_geojson TEXT NOT NULL CHECK (json_valid(boundary_geojson) AND json_type(boundary_geojson) = 'object'),
  source_record_id TEXT REFERENCES source_record(id)   -- the document the boundary came from
);
CREATE UNIQUE INDEX area_name_live_unique ON area (locker_id, name_normalized) WHERE deleted_at IS NULL;

CREATE TABLE identifier (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  subject_kind  TEXT NOT NULL CHECK (subject_kind IN ('property','parcel','address','structure','space','observation','sale','transfer','listing','lease','rent_observation','operating_statement','assessment','party')),
  subject_id    TEXT NOT NULL,
  scheme        TEXT NOT NULL,                     -- 'reso_listing_key','reso_listing_id','universal_parcel_id','universal_property_id','assessor_account','vendor_id',...
  namespace     TEXT NOT NULL DEFAULT '',          -- issuing authority, e.g. a multiple listing service or vendor code
  value         TEXT NOT NULL,
  value_normalized    TEXT NOT NULL
);
CREATE INDEX identifier_lookup_index ON identifier (scheme, namespace, value_normalized);
CREATE INDEX identifier_subject_index ON identifier (subject_kind, subject_id);

CREATE TABLE structure (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  property_id   TEXT NOT NULL REFERENCES property(id),
  kind          TEXT NOT NULL,                     -- 'dwelling','accessory_dwelling_unit','outbuilding','building',...
  label         TEXT,
  ordinal       INTEGER NOT NULL DEFAULT 1,
  valid_from_date TEXT,                            -- when it came into existence, if known
  valid_to_date TEXT                               -- demolished or replaced; facts never carry past this date
);
CREATE INDEX structure_property_index ON structure (property_id);
CREATE UNIQUE INDEX structure_id_property_unique ON structure (id, property_id);

CREATE TABLE space (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  property_id   TEXT NOT NULL REFERENCES property(id),
  structure_id  TEXT,
  kind          TEXT NOT NULL,                     -- 'dwelling_unit','accessory_dwelling_unit','suite','floorplan','pad',...
  identifier    TEXT NOT NULL,                     -- unit / suite number as known
  valid_from_date TEXT,
  valid_to_date TEXT,                              -- suite split, combined or removed
  FOREIGN KEY (structure_id, property_id) REFERENCES structure (id, property_id) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX space_property_index ON space (property_id);
CREATE UNIQUE INDEX space_id_property_unique ON space (id, property_id);

CREATE TABLE party (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  merged_into_id TEXT CHECK (merged_into_id <> id),
  kind          TEXT NOT NULL CHECK (kind IN ('person','organization')),
  name          TEXT NOT NULL,
  name_normalized     TEXT NOT NULL
);
CREATE INDEX party_name_index ON party (name_normalized);

-- ---------- dated physical state ----------
CREATE TABLE observation (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  property_id   TEXT NOT NULL REFERENCES property(id),
  as_of_date    TEXT NOT NULL,
  as_of_precision TEXT NOT NULL DEFAULT 'day' CHECK (as_of_precision IN ('day','month','quarter','year')),
  method        TEXT NOT NULL CHECK (method IN ('measurement','inspection','document','public_record','listing','party_report','inferred','other')),
  source_record_id TEXT NOT NULL REFERENCES source_record(id),
  source_locator TEXT,                             -- where in the source: 'p. 3', 'row 17', 'sheet Sales!A12'
  -- property-level facts; NULL = not asserted by this observation
  use_system    TEXT, use_class TEXT, use_type TEXT, use_subtype TEXT,
  rights        TEXT,                              -- fee_simple | leased_fee | leasehold | ...
  occupant_type TEXT,                              -- RESO OccupantType key: owner | tenant | vacant
  occupancy_percent DOUBLE CHECK (occupancy_percent BETWEEN 0 AND 100),
  number_of_units_total INTEGER CHECK (number_of_units_total >= 0),
  unit_basis    TEXT,                              -- unit | key | bed | pad | slip | stall
  number_of_buildings INTEGER CHECK (number_of_buildings >= 0),
  project_name  TEXT,
  subdivision_name TEXT,                           -- RESO SubdivisionName
  common_interest TEXT,                            -- RESO CommonInterest key: condominium | planned_development | stock_cooperative | community_apartment | timeshare | none
  currency      TEXT CHECK (currency GLOB '[A-Z][A-Z][A-Z]'),
  association_fee BIGINT, association_fee_frequency TEXT,   -- RESO FeeFrequency key: monthly | quarterly | annually | ...
  review_status TEXT NOT NULL DEFAULT 'unverified' CHECK (review_status IN ('unverified','verified','disputed')),
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object'),
  CHECK (association_fee IS NULL OR currency IS NOT NULL),
  CHECK (association_fee IS NULL OR association_fee_frequency IS NOT NULL)
);
CREATE INDEX observation_property_index ON observation (property_id, as_of_date);
CREATE UNIQUE INDEX observation_id_property_unique ON observation (id, property_id);

CREATE TABLE site_state (                          -- at most one live row per observation
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  observation_id TEXT NOT NULL REFERENCES observation(id),
  lot_size_area DOUBLE CHECK (lot_size_area >= 0),
  lot_size_area_unit TEXT CHECK (lot_size_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((lot_size_area IS NULL) = (lot_size_area_unit IS NULL)),
  usable_land_area DOUBLE CHECK (usable_land_area >= 0),
  usable_land_area_unit TEXT CHECK (usable_land_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((usable_land_area IS NULL) = (usable_land_area_unit IS NULL)),
  frontage_length DOUBLE CHECK (frontage_length >= 0),
  frontage_length_unit TEXT CHECK (frontage_length_unit IN ('feet','meters','yards')) CHECK ((frontage_length IS NULL) = (frontage_length_unit IS NULL)),
  depth DOUBLE CHECK (depth >= 0),
  depth_unit TEXT CHECK (depth_unit IN ('feet','meters','yards')) CHECK ((depth IS NULL) = (depth_unit IS NULL)),
  zoning        TEXT,
  flood_zone    TEXT,
  topography    TEXT,                                 -- RESO Topography, as reported (free text in the dictionary)
  is_corner     BOOLEAN CHECK (is_corner IN (0,1)),
  entitlement_status TEXT,
  buildable_units INTEGER CHECK (buildable_units >= 0),
  buildable_area DOUBLE CHECK (buildable_area >= 0),
  buildable_area_unit TEXT CHECK (buildable_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((buildable_area IS NULL) = (buildable_area_unit IS NULL)),
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object')
);
CREATE UNIQUE INDEX site_state_live_unique ON site_state (observation_id) WHERE deleted_at IS NULL;

CREATE TABLE structure_state (                     -- whole-structure figures as the source reported them
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  observation_id TEXT NOT NULL REFERENCES observation(id),
  structure_id  TEXT NOT NULL REFERENCES structure(id),
  area_standard TEXT,                              -- e.g. 'ANSI Z765-2021', 'BOMA 2017 Office', 'assessor'
  living_area DOUBLE CHECK (living_area >= 0),   -- RESO LivingArea as reported; the source's grade rule is not assumed
  living_area_unit TEXT CHECK (living_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((living_area IS NULL) = (living_area_unit IS NULL)),
  living_area_source TEXT,                         -- RESO AreaSource key: appraiser | assessor | builder | estimated | plans | public_records | owner | other | see_remarks
  above_grade_finished_area DOUBLE CHECK (above_grade_finished_area >= 0),   -- legacy gross living area
  above_grade_finished_area_unit TEXT CHECK (above_grade_finished_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((above_grade_finished_area IS NULL) = (above_grade_finished_area_unit IS NULL)),
  above_grade_finished_area_source TEXT,
  finished_area DOUBLE CHECK (finished_area >= 0), -- all finished area, every level (UAD 3.6 gross building finished area)
  finished_area_unit TEXT CHECK (finished_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((finished_area IS NULL) = (finished_area_unit IS NULL)),
  building_area_total DOUBLE CHECK (building_area_total >= 0),
  building_area_total_unit TEXT CHECK (building_area_total_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((building_area_total IS NULL) = (building_area_total_unit IS NULL)),
  rentable_area DOUBLE CHECK (rentable_area >= 0),
  rentable_area_unit TEXT CHECK (rentable_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((rentable_area IS NULL) = (rentable_area_unit IS NULL)),
  below_grade_unfinished_area DOUBLE CHECK (below_grade_unfinished_area >= 0),
  below_grade_unfinished_area_unit TEXT CHECK (below_grade_unfinished_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((below_grade_unfinished_area IS NULL) = (below_grade_unfinished_area_unit IS NULL)),
  below_grade_finished_area DOUBLE CHECK (below_grade_finished_area >= 0),
  below_grade_finished_area_unit TEXT CHECK (below_grade_finished_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((below_grade_finished_area IS NULL) = (below_grade_finished_area_unit IS NULL)),
  year_built    INTEGER,
  year_built_source TEXT,                          -- RESO YearBuiltSource key; 'estimated' marks an estimate
  year_renovated INTEGER,
  stories_total DOUBLE CHECK (stories_total >= 0),
  number_of_units_total INTEGER CHECK (number_of_units_total >= 0),
  bedrooms_total INTEGER CHECK (bedrooms_total >= 0),
  bedrooms_above_grade INTEGER CHECK (bedrooms_above_grade >= 0),
  bathrooms_full INTEGER CHECK (bathrooms_full >= 0),
  bathrooms_full_above_grade INTEGER CHECK (bathrooms_full_above_grade >= 0),
  bathrooms_three_quarter INTEGER CHECK (bathrooms_three_quarter >= 0),
  bathrooms_half INTEGER CHECK (bathrooms_half >= 0),
  bathrooms_half_above_grade INTEGER CHECK (bathrooms_half_above_grade >= 0),
  rooms_above_grade INTEGER CHECK (rooms_above_grade >= 0),
  architectural_style TEXT CHECK (architectural_style IS NULL OR (json_valid(architectural_style) AND json_type(architectural_style) = 'array')),   -- RESO ArchitecturalStyle keys; NULL = not reported, '[]' = reported as none
  attachment    TEXT,
  construction_method TEXT, construction_status TEXT, construction_type TEXT,
  clear_height DOUBLE CHECK (clear_height >= 0),
  clear_height_unit TEXT CHECK (clear_height_unit IN ('feet','meters','yards')) CHECK ((clear_height IS NULL) = (clear_height_unit IS NULL)),
  number_of_dock_doors INTEGER CHECK (number_of_dock_doors >= 0),
  number_of_drive_in_doors INTEGER CHECK (number_of_drive_in_doors >= 0),
  parking_total INTEGER CHECK (parking_total >= 0),
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object')
);
CREATE UNIQUE INDEX structure_state_live_unique ON structure_state (observation_id, structure_id) WHERE deleted_at IS NULL;
CREATE INDEX structure_state_structure_index ON structure_state (structure_id);

CREATE TABLE space_state (                         -- per-unit detail, only when the source reported it per unit
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  observation_id TEXT NOT NULL REFERENCES observation(id),
  space_id      TEXT NOT NULL REFERENCES space(id),
  area_standard TEXT,
  entry_level   INTEGER, stories INTEGER CHECK (stories >= 0),
  bedrooms_total INTEGER CHECK (bedrooms_total >= 0),
  bedrooms_above_grade INTEGER CHECK (bedrooms_above_grade >= 0),
  bathrooms_full INTEGER CHECK (bathrooms_full >= 0),
  bathrooms_full_above_grade INTEGER CHECK (bathrooms_full_above_grade >= 0),
  bathrooms_three_quarter INTEGER CHECK (bathrooms_three_quarter >= 0),
  bathrooms_half INTEGER CHECK (bathrooms_half >= 0),
  bathrooms_half_above_grade INTEGER CHECK (bathrooms_half_above_grade >= 0),
  rooms_above_grade INTEGER CHECK (rooms_above_grade >= 0),
  living_area DOUBLE CHECK (living_area >= 0),
  living_area_unit TEXT CHECK (living_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((living_area IS NULL) = (living_area_unit IS NULL)),
  living_area_source TEXT,
  above_grade_finished_area DOUBLE CHECK (above_grade_finished_area >= 0),
  above_grade_finished_area_unit TEXT CHECK (above_grade_finished_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((above_grade_finished_area IS NULL) = (above_grade_finished_area_unit IS NULL)),
  above_grade_unfinished_area DOUBLE CHECK (above_grade_unfinished_area >= 0),
  above_grade_unfinished_area_unit TEXT CHECK (above_grade_unfinished_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((above_grade_unfinished_area IS NULL) = (above_grade_unfinished_area_unit IS NULL)),
  below_grade_finished_area DOUBLE CHECK (below_grade_finished_area >= 0),
  below_grade_finished_area_unit TEXT CHECK (below_grade_finished_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((below_grade_finished_area IS NULL) = (below_grade_finished_area_unit IS NULL)),
  below_grade_unfinished_area DOUBLE CHECK (below_grade_unfinished_area >= 0),
  below_grade_unfinished_area_unit TEXT CHECK (below_grade_unfinished_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((below_grade_unfinished_area IS NULL) = (below_grade_unfinished_area_unit IS NULL)),
  rentable_area DOUBLE CHECK (rentable_area >= 0),
  rentable_area_unit TEXT CHECK (rentable_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((rentable_area IS NULL) = (rentable_area_unit IS NULL)),
  usable_area DOUBLE CHECK (usable_area >= 0),
  usable_area_unit TEXT CHECK (usable_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((usable_area IS NULL) = (usable_area_unit IS NULL)),
  occupancy     TEXT,
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object')
);
CREATE UNIQUE INDEX space_state_live_unique ON space_state (observation_id, space_id) WHERE deleted_at IS NULL;
CREATE INDEX space_state_space_index ON space_state (space_id);

CREATE TABLE feature (                             -- repeating, countable or measurable descriptors; never a rating
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  observation_id TEXT NOT NULL REFERENCES observation(id),
  subject_kind  TEXT NOT NULL CHECK (subject_kind IN ('property','site','structure','space')),
  subject_id    TEXT,                              -- structure.id / space.id; NULL for property and site
  category      TEXT NOT NULL,                     -- the snake_case RESO lookup name where one exists ('heating','cooling','roof','parking_features',...), else a house category ('vehicle_storage','easement','hazard_zone','measure','renovation','room')
  code          TEXT NOT NULL,                     -- 'none' asserts that the category was checked and is empty
  code_system   TEXT,                              -- 'reso_data_dictionary' | 'complocker' | 'local:<source system id>'
  count         INTEGER CHECK (count >= 0),
  quantity      DOUBLE, unit TEXT,                   -- as quoted by the source
  year          INTEGER,                           -- installed / completed
  detail        TEXT,
  sort_order    INTEGER NOT NULL DEFAULT 0,
  CHECK ((subject_kind IN ('property','site')) = (subject_id IS NULL))
);
CREATE INDEX feature_observation_index ON feature (observation_id, category);

-- ---------- market evidence ----------
CREATE TABLE transfer (                            -- recorded instrument; never a comparable by itself
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  merged_into_id TEXT CHECK (merged_into_id <> id),
  property_id   TEXT NOT NULL REFERENCES property(id),
  parcel_id     TEXT REFERENCES parcel(id),
  source_record_id TEXT NOT NULL REFERENCES source_record(id),
  source_locator TEXT,                             -- where in the source: 'p. 3', 'row 17', 'sheet Sales!A12'
  jurisdiction_code TEXT,
  instrument_type TEXT NOT NULL,                   -- warranty_deed | quitclaim | trustee_deed | tax_deed | ...
  instrument_date TEXT, recorded_date TEXT,
  document_number TEXT, book TEXT, page TEXT,
  currency      TEXT CHECK (currency GLOB '[A-Z][A-Z][A-Z]'),
  consideration BIGINT, transfer_tax BIGINT,
  price_disclosure TEXT,
  interest_conveyed TEXT,
  interest_percent  DOUBLE CHECK (interest_percent BETWEEN 0 AND 100),
  review_status TEXT NOT NULL DEFAULT 'unverified' CHECK (review_status IN ('unverified','verified','disputed')),
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object'),
  CHECK (currency IS NOT NULL OR (consideration IS NULL AND transfer_tax IS NULL))
);
CREATE INDEX transfer_property_index ON transfer (property_id, recorded_date);

CREATE TABLE assessment (                          -- one roll entry or bill per parcel, authority and tax year
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  property_id   TEXT REFERENCES property(id),
  parcel_id     TEXT REFERENCES parcel(id),
  source_record_id TEXT NOT NULL REFERENCES source_record(id),
  source_locator TEXT,                             -- where in the source: 'p. 3', 'row 17', 'sheet Sales!A12'
  tax_year      INTEGER NOT NULL,
  taxing_authority TEXT,
  roll_type     TEXT,
  period_start_date TEXT, period_end_date TEXT,
  currency      TEXT NOT NULL CHECK (currency GLOB '[A-Z][A-Z][A-Z]'),
  assessed_land BIGINT, assessed_improvement BIGINT, assessed_total BIGINT,
  market_total BIGINT,                        -- the authority's published figure, stored as public record
  taxable_amount   BIGINT, tax_amount BIGINT,
  review_status TEXT NOT NULL DEFAULT 'unverified' CHECK (review_status IN ('unverified','verified','disputed')),
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object'),
  CHECK (property_id IS NOT NULL OR parcel_id IS NOT NULL)
);
CREATE INDEX assessment_parcel_index ON assessment (parcel_id, tax_year);
CREATE INDEX assessment_property_index ON assessment (property_id, tax_year);

CREATE TABLE listing (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  merged_into_id TEXT CHECK (merged_into_id <> id),
  property_id   TEXT NOT NULL REFERENCES property(id),
  space_id      TEXT,
  observation_id TEXT,
  source_record_id TEXT NOT NULL REFERENCES source_record(id),
  source_locator TEXT,                             -- where in the source: 'p. 3', 'row 17', 'sheet Sales!A12'
  offering_type TEXT NOT NULL CHECK (offering_type IN ('for_sale','for_lease')),
  standard_status TEXT NOT NULL CHECK (standard_status IN ('active','active_under_contract','pending','closed','canceled','expired','withdrawn','hold','coming_soon')),   -- RESO StandardStatus (locked lookup), snake_case
  mls_status    TEXT,                              -- RESO MlsStatus: the source's own status label, verbatim
  on_market_date TEXT,                             -- RESO OnMarketDate
  on_market_date_precision TEXT NOT NULL DEFAULT 'day' CHECK (on_market_date_precision IN ('day','month','quarter','year')),
  listing_contract_date TEXT,                      -- RESO ListingContractDate: when the listing agreement was signed
  purchase_contract_date TEXT, off_market_date TEXT, available_date TEXT,
  currency      TEXT NOT NULL CHECK (currency GLOB '[A-Z][A-Z][A-Z]'),
  original_list_price BIGINT, list_price BIGINT,
  asking_rent BIGINT, asking_rent_maximum BIGINT,   -- the maximum is set only when a range is quoted
  rent_basis    TEXT, rent_period TEXT, lease_type_offered TEXT,
  available_area_minimum DOUBLE CHECK (available_area_minimum >= 0),
  available_area_maximum DOUBLE CHECK (available_area_maximum >= 0),
  available_area_unit TEXT CHECK (available_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((available_area_minimum IS NULL AND available_area_maximum IS NULL) = (available_area_unit IS NULL)),
  days_on_market INTEGER CHECK (days_on_market >= 0),   -- as reported; computed values belong to the read layer
  cumulative_days_on_market INTEGER CHECK (cumulative_days_on_market >= 0),
  review_status TEXT NOT NULL DEFAULT 'unverified' CHECK (review_status IN ('unverified','verified','disputed')),
  remarks       TEXT,                              -- the user's own note about this record; source remarks are not stored
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object'),
  CHECK (asking_rent IS NULL OR (rent_basis IS NOT NULL AND rent_period IS NOT NULL)),
  CHECK (asking_rent_maximum IS NULL OR asking_rent IS NOT NULL),
  FOREIGN KEY (observation_id, property_id) REFERENCES observation (id, property_id) DEFERRABLE INITIALLY DEFERRED,
  FOREIGN KEY (space_id, property_id) REFERENCES space (id, property_id) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX listing_property_index ON listing (property_id, on_market_date);

CREATE TABLE listing_event (                       -- status, price and asking-rent history
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  listing_id    TEXT NOT NULL REFERENCES listing(id),
  event_date    TEXT NOT NULL,
  standard_status TEXT CHECK (standard_status IN ('active','active_under_contract','pending','closed','canceled','expired','withdrawn','hold','coming_soon')),
  list_price BIGINT,
  rent      BIGINT                            -- same currency, basis and period as the listing
);
CREATE INDEX listing_event_listing_index ON listing_event (listing_id, event_date);

CREATE TABLE operating_statement (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  property_id   TEXT NOT NULL REFERENCES property(id),
  source_record_id TEXT NOT NULL REFERENCES source_record(id),
  source_locator TEXT,                             -- where in the source: 'p. 3', 'row 17', 'sheet Sales!A12'
  period_start_date TEXT, period_end_date TEXT NOT NULL,
  period_months INTEGER NOT NULL DEFAULT 12 CHECK (period_months > 0),   -- length of the period the amounts cover
  is_annualized BOOLEAN NOT NULL DEFAULT 0 CHECK (is_annualized IN (0,1)),
  basis         TEXT NOT NULL CHECK (basis IN ('actual','budget','pro_forma','stabilized','projected','other')),   -- as labelled by the source
  currency      TEXT NOT NULL CHECK (currency GLOB '[A-Z][A-Z][A-Z]'),
  potential_gross_income BIGINT, vacancy_loss BIGINT, vacancy_percent DOUBLE,
  effective_gross_income BIGINT, operating_expenses BIGINT, net_operating_income BIGINT,
  reimbursements BIGINT, reserves BIGINT, capital_expenditures BIGINT,
  reserves_in_operating_expenses BOOLEAN CHECK (reserves_in_operating_expenses IN (0,1)),
  review_status TEXT NOT NULL DEFAULT 'unverified' CHECK (review_status IN ('unverified','verified','disputed')),
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object')
);
CREATE INDEX operating_statement_property_index ON operating_statement (property_id, period_end_date);

CREATE TABLE statement_line (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  statement_id  TEXT NOT NULL REFERENCES operating_statement(id),
  category      TEXT NOT NULL CHECK (category IN ('income','expense','capital','other')),
  code          TEXT,                              -- governed chart-of-accounts key, when mapped
  label         TEXT NOT NULL,
  amount    BIGINT NOT NULL,
  sort_order    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX statement_line_statement_index ON statement_line (statement_id);

CREATE TABLE sale_portfolio (                      -- one multi-property transaction
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  source_record_id TEXT NOT NULL REFERENCES source_record(id),
  source_locator TEXT,                             -- where in the source: 'p. 3', 'row 17', 'sheet Sales!A12'
  name          TEXT,
  currency      TEXT NOT NULL CHECK (currency GLOB '[A-Z][A-Z][A-Z]'),
  total_price BIGINT,
  property_count INTEGER CHECK (property_count > 0)
);

CREATE TABLE sale (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  merged_into_id TEXT CHECK (merged_into_id <> id),
  property_id   TEXT NOT NULL REFERENCES property(id),
  observation_id TEXT,                             -- physical state as of this sale, when asserted
  source_record_id TEXT NOT NULL REFERENCES source_record(id),
  source_locator TEXT,                             -- where in the source: 'p. 3', 'row 17', 'sheet Sales!A12'
  transfer_id   TEXT REFERENCES transfer(id),
  listing_id    TEXT REFERENCES listing(id),
  portfolio_id  TEXT REFERENCES sale_portfolio(id),
  statement_id  TEXT REFERENCES operating_statement(id),
  status        TEXT NOT NULL DEFAULT 'closed' CHECK (status IN ('closed','in_contract','fell_through')),
  purchase_contract_date TEXT,
  purchase_contract_date_precision TEXT NOT NULL DEFAULT 'day' CHECK (purchase_contract_date_precision IN ('day','month','quarter','year')),
  close_date    TEXT,
  close_date_precision TEXT NOT NULL DEFAULT 'day' CHECK (close_date_precision IN ('day','month','quarter','year')),
  currency      TEXT NOT NULL CHECK (currency GLOB '[A-Z][A-Z][A-Z]'),
  close_price BIGINT,                         -- RESO ClosePrice: total consideration as reported, for-sale records only; sale_component breaks it down
  contract_price BIGINT,
  price_basis   TEXT NOT NULL DEFAULT 'actual' CHECK (price_basis IN ('actual','allocated','portfolio_unallocated')),
  price_disclosure TEXT,
  special_listing_conditions TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(special_listing_conditions) AND json_type(special_listing_conditions) = 'array'),   -- RESO SpecialListingConditions keys in snake_case, as reported; never inferred
  rights_conveyed TEXT,
  interest_percent  DOUBLE CHECK (interest_percent BETWEEN 0 AND 100),
  buyer_financing TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(buyer_financing) AND json_type(buyer_financing) = 'array'),   -- RESO BuyerFinancing keys in snake_case
  concessions_amount BIGINT, concessions_comments TEXT,
  capitalization_rate_percent  DOUBLE, net_operating_income BIGINT,             -- in-place figures as reported; never back-computed; projections go on an operating_statement with basis pro_forma
  occupancy_percent DOUBLE CHECK (occupancy_percent BETWEEN 0 AND 100),
  gross_rent BIGINT,                          -- reported gross rent at sale, for the gross rent multiplier
  gross_rent_period TEXT CHECK (gross_rent_period IN ('month','year')),
  gross_rent_kind TEXT CHECK (gross_rent_kind IN ('actual','asking')),
  review_status TEXT NOT NULL DEFAULT 'unverified' CHECK (review_status IN ('unverified','verified','disputed')),
  remarks       TEXT,                              -- the user's own note about this record; source remarks are not stored
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object'),
  CHECK (status <> 'closed' OR close_date IS NOT NULL),
  CHECK (price_basis = 'actual' OR portfolio_id IS NOT NULL),
  CHECK (price_basis <> 'portfolio_unallocated' OR close_price IS NULL),
  CHECK (gross_rent IS NULL OR (gross_rent_period IS NOT NULL AND gross_rent_kind IS NOT NULL)),
  FOREIGN KEY (observation_id, property_id) REFERENCES observation (id, property_id) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX sale_property_index ON sale (property_id, close_date);
CREATE INDEX sale_date_index ON sale (locker_id, close_date);
CREATE INDEX sale_observation_index ON sale (observation_id);
CREATE INDEX sale_listing_index ON sale (listing_id);
CREATE INDEX sale_portfolio_index ON sale (portfolio_id);
CREATE INDEX sale_transfer_index ON sale (transfer_id);

CREATE TABLE sale_component (                      -- reported breakdown of the consideration
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  sale_id       TEXT NOT NULL REFERENCES sale(id),
  kind          TEXT NOT NULL CHECK (kind IN ('real_property','personal_property','business_value','concession','assumed_debt','deferred_maintenance','other')),
  amount    BIGINT NOT NULL,                  -- same currency as the sale
  description   TEXT
);
CREATE INDEX sale_component_sale_index ON sale_component (sale_id);

CREATE TABLE lease (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  merged_into_id TEXT CHECK (merged_into_id <> id),
  property_id   TEXT NOT NULL REFERENCES property(id),
  space_id      TEXT,         -- principal premises
  observation_id TEXT,
  source_record_id TEXT NOT NULL REFERENCES source_record(id),
  source_locator TEXT,                             -- where in the source: 'p. 3', 'row 17', 'sheet Sales!A12'
  transaction_type TEXT,                           -- new | renewal | expansion | sublease | month_to_month
  lease_type    TEXT,                              -- gross | modified_gross | triple_net | ground | residential | ...
  execution_date TEXT, commencement_date TEXT,
  commencement_date_precision TEXT NOT NULL DEFAULT 'day' CHECK (commencement_date_precision IN ('day','month','quarter','year')),
  expiration_date TEXT,
  term_months   INTEGER CHECK (term_months > 0),
  leased_area DOUBLE CHECK (leased_area >= 0),
  leased_area_unit TEXT CHECK (leased_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((leased_area IS NULL) = (leased_area_unit IS NULL)),
  area_basis    TEXT,                              -- rentable | usable | gross | land
  currency      TEXT NOT NULL CHECK (currency GLOB '[A-Z][A-Z][A-Z]'),
  rent      BIGINT,                           -- starting contract rent, in rent_basis / rent_period terms
  rent_basis    TEXT CHECK (rent_basis IN ('total','per_square_foot','per_square_meter','per_acre','per_hectare','per_unit','per_bedroom','per_key')),
  rent_period   TEXT CHECK (rent_period IN ('month','year','week','day')),
  effective_rent BIGINT,                      -- only when the source reported it; same basis and period
  free_rent_months DOUBLE CHECK (free_rent_months >= 0),
  tenant_improvement_allowance BIGINT, tenant_improvement_allowance_basis TEXT CHECK (tenant_improvement_allowance_basis IN ('total','per_square_foot','per_square_meter')),
  taxes_paid_by TEXT, insurance_paid_by TEXT, common_area_maintenance_paid_by TEXT, utilities_paid_by TEXT,
  expense_stop BIGINT,
  expense_stop_basis TEXT CHECK (expense_stop_basis IN ('total','per_square_foot','per_square_meter')),
  expense_stop_period TEXT CHECK (expense_stop_period IN ('month','year')),
  base_year     INTEGER,
  review_status TEXT NOT NULL DEFAULT 'unverified' CHECK (review_status IN ('unverified','verified','disputed')),
  remarks       TEXT,                              -- the user's own note about this record; source remarks are not stored
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object'),
  CHECK (rent IS NULL OR (rent_basis IS NOT NULL AND rent_period IS NOT NULL)),
  CHECK (effective_rent IS NULL OR (rent_basis IS NOT NULL AND rent_period IS NOT NULL)),
  CHECK (tenant_improvement_allowance IS NULL OR tenant_improvement_allowance_basis IS NOT NULL),
  CHECK (expense_stop IS NULL OR (expense_stop_basis IS NOT NULL AND expense_stop_period IS NOT NULL)),
  FOREIGN KEY (observation_id, property_id) REFERENCES observation (id, property_id) DEFERRABLE INITIALLY DEFERRED,
  FOREIGN KEY (space_id, property_id) REFERENCES space (id, property_id) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX lease_property_index ON lease (property_id, commencement_date);

CREATE TABLE lease_term (                          -- dated terms: rent steps, escalation rules, abatements
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  lease_id      TEXT NOT NULL REFERENCES lease(id),
  kind          TEXT NOT NULL CHECK (kind IN ('base_rent','escalation','abatement')),
  from_date     TEXT, from_month INTEGER,          -- exactly one: a date, or a lease month number
  to_month      INTEGER,
  rent      BIGINT,                           -- base_rent: same currency, basis and period as the lease
  escalation_type TEXT,                            -- fixed_percent | fixed_amount | consumer_price_index | fair_market_value
  escalation_percent DOUBLE, escalation_amount BIGINT, interval_months INTEGER CHECK (interval_months > 0),
  index_name    TEXT, floor_percent DOUBLE, ceiling_percent DOUBLE,
  abatement_percent DOUBLE CHECK (abatement_percent BETWEEN 0 AND 100),
  CHECK ((from_date IS NULL) <> (from_month IS NULL)),
  CHECK (kind <> 'base_rent' OR rent IS NOT NULL)
);
CREATE INDEX lease_term_lease_index ON lease_term (lease_id);

CREATE TABLE rent_observation (                    -- asking / surveyed rents, not executed leases
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  property_id   TEXT NOT NULL REFERENCES property(id),
  space_id      TEXT,
  source_record_id TEXT NOT NULL REFERENCES source_record(id),
  source_locator TEXT,                             -- where in the source: 'p. 3', 'row 17', 'sheet Sales!A12'
  observed_date TEXT NOT NULL,
  unit_type     TEXT NOT NULL,                     -- '2BR/2BA', '10x10', 'office suite'
  bedrooms_total INTEGER CHECK (bedrooms_total >= 0),
  bathrooms_full INTEGER CHECK (bathrooms_full >= 0),
  bathrooms_three_quarter INTEGER CHECK (bathrooms_three_quarter >= 0),
  bathrooms_half INTEGER CHECK (bathrooms_half >= 0),
  unit_area     DOUBLE CHECK (unit_area >= 0),
  unit_area_maximum DOUBLE CHECK (unit_area_maximum >= 0),
  unit_area_unit TEXT CHECK (unit_area_unit IN ('square_feet','square_meters','acres','hectares')) CHECK ((unit_area IS NULL AND unit_area_maximum IS NULL) = (unit_area_unit IS NULL)),
  unit_count    INTEGER CHECK (unit_count >= 0),
  units_available INTEGER CHECK (units_available >= 0),
  currency      TEXT NOT NULL CHECK (currency GLOB '[A-Z][A-Z][A-Z]'),
  rate      BIGINT NOT NULL,
  rate_maximum  BIGINT,                           -- set only when a range is quoted
  rate_basis    TEXT NOT NULL DEFAULT 'per_unit',
  rate_period   TEXT NOT NULL DEFAULT 'month',
  rate_type     TEXT NOT NULL CHECK (rate_type IN ('asking','effective','contract')),
  concessions_note TEXT,
  review_status TEXT NOT NULL DEFAULT 'unverified' CHECK (review_status IN ('unverified','verified','disputed')),
  attributes    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object'),
  FOREIGN KEY (space_id, property_id) REFERENCES space (id, property_id) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX rent_observation_property_index ON rent_observation (property_id, observed_date);

-- ---------- cross-cutting links (subject_kind + subject_id, validated by the store) ----------
CREATE TABLE party_role (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  subject_kind  TEXT NOT NULL CHECK (subject_kind IN ('property','parcel','address','structure','space','observation','sale','transfer','listing','lease','rent_observation','operating_statement','assessment','party')),
  subject_id    TEXT NOT NULL,
  party_id      TEXT NOT NULL REFERENCES party(id),
  role          TEXT NOT NULL,                     -- buyer | seller | grantor | grantee | tenant | landlord | listing_broker | ...
  interest_percent  DOUBLE CHECK (interest_percent BETWEEN 0 AND 100),
  sequence      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX party_role_subject_index ON party_role (subject_kind, subject_id);
CREATE INDEX party_role_party_index ON party_role (party_id);

CREATE TABLE citation (                            -- additional or field-level support beyond a row's own source_record_id
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  subject_kind  TEXT NOT NULL CHECK (subject_kind IN ('property','parcel','address','structure','space','observation','sale','transfer','listing','lease','rent_observation','operating_statement','assessment','party')),
  subject_id    TEXT NOT NULL,
  field         TEXT,                              -- NULL = whole row
  source_record_id TEXT NOT NULL REFERENCES source_record(id),
  role          TEXT NOT NULL DEFAULT 'supporting' CHECK (role IN ('supporting','conflicting')),
  note          TEXT
);
CREATE INDEX citation_subject_index ON citation (subject_kind, subject_id);
CREATE INDEX citation_source_record_index ON citation (source_record_id);

CREATE TABLE verification (                        -- append-only confirmation log
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  subject_kind  TEXT NOT NULL CHECK (subject_kind IN ('property','parcel','address','structure','space','observation','sale','transfer','listing','lease','rent_observation','operating_statement','assessment','party')),
  subject_id    TEXT NOT NULL,
  field         TEXT,
  status        TEXT NOT NULL CHECK (status IN ('verified','disputed','unable_to_verify')),
  method        TEXT,                              -- party_to_transaction | broker | public_record | document | inspection
  verified_with TEXT,
  verified_date TEXT,
  note          TEXT
);
CREATE INDEX verification_subject_index ON verification (subject_kind, subject_id);

CREATE TABLE artifact_link (
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  subject_kind  TEXT NOT NULL CHECK (subject_kind IN ('property','parcel','address','structure','space','observation','sale','transfer','listing','lease','rent_observation','operating_statement','assessment','party')),
  subject_id    TEXT NOT NULL,
  artifact_id   TEXT NOT NULL REFERENCES artifact(id),
  role          TEXT NOT NULL,                     -- front_photo | deed | flyer | rent_roll | ...
  caption       TEXT,
  taken_date    TEXT,
  sort_order    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX artifact_link_subject_index ON artifact_link (subject_kind, subject_id);

-- ---------- extensibility and history ----------
CREATE TABLE field_definition (                    -- user-defined fields only; built-ins ship embedded in the crate
  id            TEXT PRIMARY KEY NOT NULL,
  locker_id     TEXT NOT NULL REFERENCES locker(id),
  revision      INTEGER NOT NULL DEFAULT 1,
  created_at    BIGINT NOT NULL,
  updated_at    BIGINT NOT NULL,
  deleted_at    BIGINT,
  created_by    TEXT REFERENCES actor(id),
  origin_id     TEXT,
  applies_to    TEXT NOT NULL,                     -- table whose attributes it governs, or 'feature'
  key           TEXT NOT NULL,                     -- attribute key, or 'category/code' for features
  value_type    TEXT NOT NULL CHECK (value_type IN ('text','integer','number','boolean','date','enum','money','area','length','percent')),
  unit          TEXT,
  options       TEXT CHECK (options IS NULL OR json_valid(options)),
  use_scope     TEXT CHECK (use_scope IS NULL OR json_valid(use_scope)),
  label         TEXT NOT NULL,
  description   TEXT,                              -- written for people and for agents
  mappings      TEXT CHECK (mappings IS NULL OR json_valid(mappings))
);
CREATE UNIQUE INDEX field_definition_live_unique ON field_definition (locker_id, applies_to, key) WHERE deleted_at IS NULL;

CREATE TABLE change_log (                          -- append-only; written by the store in the same transaction as the change
  sequence      INTEGER PRIMARY KEY,               -- local arrival order only
  change_id     TEXT NOT NULL UNIQUE,              -- UUIDv7; the identity of this change on every replica
  transaction_id TEXT NOT NULL,                    -- groups the changes of one store transaction
  replica_id    TEXT NOT NULL,                     -- device that authored the change
  replica_sequence BIGINT NOT NULL,                -- that device's own counter
  locker_id     TEXT NOT NULL,
  table_name    TEXT NOT NULL,
  row_id        TEXT NOT NULL,
  operation     TEXT NOT NULL CHECK (operation IN ('insert','update','delete','merge')),
  base_revision INTEGER,                           -- revision the author saw before the change; NULL for insert
  revision      INTEGER NOT NULL,
  patch         TEXT NOT NULL CHECK (json_valid(patch) AND json_type(patch) = 'object'),   -- {"col":[old,new]}; money as decimal strings
  actor_id      TEXT NOT NULL,
  changed_at    BIGINT NOT NULL,
  UNIQUE (replica_id, replica_sequence)
);
CREATE INDEX change_log_row_index ON change_log (table_name, row_id);
CREATE INDEX change_log_locker_index ON change_log (locker_id, sequence);

-- Local metadata and rebuildable search indexes. These tables are never synced.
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
CREATE TABLE property_location_key (
  key INTEGER PRIMARY KEY NOT NULL,        -- stable integer for the R*Tree; property.rowid moves on VACUUM
  property_id TEXT NOT NULL UNIQUE,
  locker_id TEXT NOT NULL);
CREATE VIRTUAL TABLE property_location_tree USING rtree(
  key, minimum_longitude, maximum_longitude, minimum_latitude, maximum_latitude);
CREATE VIRTUAL TABLE search_full_text USING fts5(record_reference UNINDEXED, locker_id UNINDEXED, property_id UNINDEXED, body);
