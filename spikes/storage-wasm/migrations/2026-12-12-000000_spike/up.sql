CREATE TABLE parent (id TEXT PRIMARY KEY NOT NULL, owner TEXT NOT NULL);
CREATE UNIQUE INDEX parent_id_owner_unique ON parent (id, owner);
CREATE TABLE probe (
  id TEXT PRIMARY KEY NOT NULL, owner TEXT NOT NULL, parent_id TEXT,
  amount BIGINT NOT NULL, square_meters DOUBLE NOT NULL,
  attributes TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attributes) AND json_type(attributes) = 'object'),
  FOREIGN KEY (parent_id, owner) REFERENCES parent (id, owner) DEFERRABLE INITIALLY DEFERRED);
CREATE VIRTUAL TABLE probe_full_text USING fts5(reference UNINDEXED, body);
