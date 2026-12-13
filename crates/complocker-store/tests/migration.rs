use complocker_core::naming::banned_words;
use complocker_store::MIGRATIONS;
use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::result::{DatabaseErrorKind, Error};
use diesel::sql_types::Text;
use diesel_migrations::MigrationHarness;

fn migrated_database() -> SqliteConnection {
    let mut connection = SqliteConnection::establish(":memory:").unwrap();
    connection
        .batch_execute("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
        .unwrap();
    assert_eq!(
        connection.run_pending_migrations(MIGRATIONS).unwrap().len(),
        1
    );
    connection
}

fn user_tables(connection: &mut SqliteConnection) -> Vec<String> {
    #[derive(QueryableByName)]
    struct Table {
        #[diesel(sql_type = Text)]
        name: String,
    }

    diesel::sql_query(
        "SELECT name FROM sqlite_schema
         WHERE type = 'table' AND name NOT GLOB 'sqlite_*'
           AND name <> '__diesel_schema_migrations'
         ORDER BY name",
    )
    .load::<Table>(connection)
    .unwrap()
    .into_iter()
    .map(|table| table.name)
    .collect()
}

#[test]
fn migrations_create_expected_tables() {
    assert_eq!(
        user_tables(&mut migrated_database()),
        [
            "actor",
            "address",
            "area",
            "artifact",
            "artifact_link",
            "assessment",
            "change_log",
            "citation",
            "comparable_index",
            "feature",
            "field_definition",
            "identifier",
            "lease",
            "lease_term",
            "listing",
            "listing_event",
            "local_metadata",
            "locker",
            "observation",
            "operating_statement",
            "parcel",
            "party",
            "party_role",
            "property",
            "property_address",
            "property_location_key",
            "property_location_tree",
            "property_location_tree_node",
            "property_location_tree_parent",
            "property_location_tree_rowid",
            "property_parcel",
            "rent_observation",
            "resolved_state",
            "sale",
            "sale_component",
            "sale_portfolio",
            "search_full_text",
            "search_full_text_config",
            "search_full_text_content",
            "search_full_text_data",
            "search_full_text_docsize",
            "search_full_text_idx",
            "site_state",
            "source",
            "source_record",
            "space",
            "space_state",
            "statement_line",
            "structure",
            "structure_state",
            "transfer",
            "verification",
        ],
    );
}

fn seed_database(connection: &mut SqliteConnection) {
    connection
        .batch_execute(
            "INSERT INTO locker (id, kind, name, created_at, updated_at)
                 VALUES ('locker', 'personal', 'Test Locker', 0, 0);
             INSERT INTO property (id, locker_id, created_at, updated_at)
                 VALUES ('p', 'locker', 0, 0), ('q', 'locker', 0, 0);
             INSERT INTO source (id, locker_id, created_at, updated_at, kind, name)
                 VALUES ('source', 'locker', 0, 0, 'user', 'Test Source');
             INSERT INTO source_record
                 (id, locker_id, created_at, updated_at, source_id, record_kind, capture_method, retrieved_at)
                 VALUES ('record', 'locker', 0, 0, 'source', 'document', 'manual', 0);
             INSERT INTO observation
                 (id, locker_id, created_at, updated_at, property_id, as_of_date, method, source_record_id)
                 VALUES ('observation', 'locker', 0, 0, 'q', '2026-12-12', 'inspection', 'record');
             INSERT INTO space (id, locker_id, created_at, updated_at, property_id, kind, identifier)
                 VALUES ('space', 'locker', 0, 0, 'q', 'suite', '1');
             INSERT INTO lease (id, locker_id, created_at, updated_at, property_id, source_record_id, currency)
                 VALUES ('lease', 'locker', 0, 0, 'p', 'record', 'USD');",
        )
        .unwrap();
}

fn assert_database_error(
    connection: &mut SqliteConnection,
    sql: &str,
    expected: DatabaseErrorKind,
) {
    let result = diesel::sql_query(sql).execute(connection);
    assert!(
        matches!(&result, Err(Error::DatabaseError(kind, _)) if *kind == expected),
        "expected {expected:?} for {sql}, got {result:?}",
    );
}

#[test]
fn text_primary_keys_reject_null() {
    let mut connection = migrated_database();
    seed_database(&mut connection);
    for sql in [
        "INSERT INTO locker (id, kind, name, created_at, updated_at)
         VALUES (NULL, 'personal', 'Another Locker', 0, 0)",
        "INSERT INTO property (id, locker_id, created_at, updated_at)
         VALUES (NULL, 'locker', 0, 0)",
    ] {
        assert_database_error(&mut connection, sql, DatabaseErrorKind::NotNullViolation);
    }
}

#[test]
fn schema_rejects_known_bad_rows() {
    let mut connection = migrated_database();
    seed_database(&mut connection);

    for (sql, kind) in [
        ("INSERT INTO sale (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, close_date, listing_id)
          VALUES ('sale', 'locker', 0, 0, 'p', 'record', 'USD', '2026-12-12', 'missing')", DatabaseErrorKind::ForeignKeyViolation),
        ("INSERT INTO sale (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, close_date, price_basis)
          VALUES ('sale', 'locker', 0, 0, 'p', 'record', 'USD', '2026-12-12', 'portfolio_unallocated')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO sale (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, close_date, attributes)
          VALUES ('sale', 'locker', 0, 0, 'p', 'record', 'USD', '2026-12-12', 'null')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO sale (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, close_date)
          VALUES ('sale', 'locker', 0, 0, 'p', 'record', 'usd', '2026-12-12')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO site_state (id, locker_id, created_at, updated_at, observation_id, lot_size_area, lot_size_area_unit)
          VALUES ('site', 'locker', 0, 0, 'observation', -1, 'acres')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO site_state (id, locker_id, created_at, updated_at, observation_id, lot_size_area_unit)
          VALUES ('site', 'locker', 0, 0, 'observation', 'acres')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO lease (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, space_id)
          VALUES ('lease2', 'locker', 0, 0, 'p', 'record', 'USD', 'space')", DatabaseErrorKind::ForeignKeyViolation),
        ("INSERT INTO listing (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, offering_type, standard_status, asking_rent_maximum)
          VALUES ('listing', 'locker', 0, 0, 'p', 'record', 'USD', 'for_lease', 'active', 10000)", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO observation (id, locker_id, created_at, updated_at, property_id, as_of_date, method, source_record_id, currency, association_fee)
          VALUES ('observation2', 'locker', 0, 0, 'p', '2026-12-12', 'inspection', 'record', 'USD', 10000)", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO lease (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, effective_rent, rent_period)
          VALUES ('lease2', 'locker', 0, 0, 'p', 'record', 'USD', 10000, 'month')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO site_state (id, locker_id, created_at, updated_at, observation_id, frontage_length, frontage_length_unit)
          VALUES ('site', 'locker', 0, 0, 'observation', 1, 'furlongs')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO site_state (id, locker_id, created_at, updated_at, observation_id, lot_size_area)
          VALUES ('site', 'locker', 0, 0, 'observation', 1)", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO site_state (id, locker_id, created_at, updated_at, observation_id, lot_size_area, lot_size_area_unit)
          VALUES ('site', 'locker', 0, 0, 'observation', 1, 'yards')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO lease_term (id, locker_id, created_at, updated_at, lease_id, kind, rent)
          VALUES ('term', 'locker', 0, 0, 'lease', 'base_rent', 10000)", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO lease (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, rent, rent_period)
          VALUES ('lease2', 'locker', 0, 0, 'p', 'record', 'USD', 10000, 'month')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO feature (id, locker_id, created_at, updated_at, observation_id, subject_kind, subject_id, category, code)
          VALUES ('feature', 'locker', 0, 0, 'observation', 'site', 'p', 'heating', 'none')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO property (id, locker_id, created_at, updated_at, merged_into_id)
          VALUES ('r', 'locker', 0, 0, 'r')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO source_record (id, locker_id, created_at, updated_at, source_id, record_kind, capture_method, retrieved_at, byte_length)
          VALUES ('record2', 'locker', 0, 0, 'source', 'document', 'manual', 0, -1)", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO sale (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, close_date, special_listing_conditions)
          VALUES ('sale', 'locker', 0, 0, 'p', 'record', 'USD', '2026-12-12', '{}')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO listing (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, offering_type, standard_status)
          VALUES ('listing', 'locker', 0, 0, 'p', 'record', 'USD', 'for_sale', 'sold')", DatabaseErrorKind::CheckViolation),
        ("INSERT INTO area (id, locker_id, created_at, updated_at, name, name_normalized, boundary_geojson)
          VALUES ('area', 'locker', 0, 0, 'Area', 'AREA', '[]')", DatabaseErrorKind::CheckViolation),
    ] {
        assert_database_error(&mut connection, sql, kind);
    }

    connection
        .batch_execute(
            "INSERT INTO site_state (id, locker_id, created_at, updated_at, observation_id)
             VALUES ('site', 'locker', 0, 0, 'observation')",
        )
        .unwrap();
    let second_site =
        "INSERT INTO site_state (id, locker_id, created_at, updated_at, observation_id)
                       VALUES ('site2', 'locker', 0, 0, 'observation')";
    assert_database_error(
        &mut connection,
        second_site,
        DatabaseErrorKind::UniqueViolation,
    );
    connection
        .batch_execute("UPDATE site_state SET deleted_at = 1 WHERE id = 'site'")
        .unwrap();
    assert_eq!(
        diesel::sql_query(second_site)
            .execute(&mut connection)
            .unwrap(),
        1
    );

    connection
        .batch_execute(
            "INSERT INTO area (id, locker_id, created_at, updated_at, name, name_normalized, boundary_geojson)
             VALUES ('area', 'locker', 0, 0, 'Area', 'AREA', '{}')",
        )
        .unwrap();
    let second_area =
        "INSERT INTO area (id, locker_id, created_at, updated_at, name, name_normalized, boundary_geojson)
                       VALUES ('area2', 'locker', 0, 0, 'Area', 'AREA', '{}')";
    assert_database_error(
        &mut connection,
        second_area,
        DatabaseErrorKind::UniqueViolation,
    );
    connection
        .batch_execute("UPDATE area SET deleted_at = 1 WHERE id = 'area'")
        .unwrap();
    assert_eq!(
        diesel::sql_query(second_area)
            .execute(&mut connection)
            .unwrap(),
        1
    );
}

#[test]
fn deferred_keys_fail_at_commit() {
    let mut connection = migrated_database();
    seed_database(&mut connection);
    connection.batch_execute("BEGIN IMMEDIATE").unwrap();
    connection
        .batch_execute(
            "INSERT INTO sale (id, locker_id, created_at, updated_at, property_id, source_record_id, currency, close_date, observation_id)
             VALUES ('sale', 'locker', 0, 0, 'p', 'record', 'USD', '2026-12-12', 'observation')",
        )
        .unwrap();
    assert_database_error(
        &mut connection,
        "COMMIT",
        DatabaseErrorKind::ForeignKeyViolation,
    );
    connection.batch_execute("ROLLBACK").unwrap();
}

#[test]
fn down_migrations_leave_no_tables() {
    let mut connection = migrated_database();
    seed_database(&mut connection);
    assert_eq!(
        connection.revert_all_migrations(MIGRATIONS).unwrap().len(),
        1
    );
    assert!(user_tables(&mut connection).is_empty());
}

#[test]
fn no_banned_abbreviations_in_migrations_or_schema() {
    // Read the files at test time so an edit to SQL is checked even without recompilation.
    let crate_directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for path in [
        "../../migrations/sqlite/2026-12-12-000000_initial/up.sql",
        "../../migrations/sqlite/2026-12-12-000000_initial/down.sql",
        "src/schema.rs",
    ] {
        let text = std::fs::read_to_string(crate_directory.join(path)).unwrap();
        let violations = banned_words(&text);
        assert!(violations.is_empty(), "{path}: {violations:?}");
    }
}

#[test]
fn abbreviation_lint_catches_what_it_bans() {
    assert_eq!(banned_words("close_price_amt BIGINT"), ["amt"]);
    assert_eq!(banned_words("created_at_ms"), ["ms"]);
    assert_eq!(banned_words("rate_pct, area_sqm"), ["pct", "sqm"]);
    assert!(
        banned_words(
            "close_price, living_area_unit, json_valid(attributes), id, -- noi in a comment"
        )
        .is_empty()
    );
    assert!(banned_words("mls_status, pool_private_yn, heating_yn, complocker-cli").is_empty());
}
