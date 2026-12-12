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
