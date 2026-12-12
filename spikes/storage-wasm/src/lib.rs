#[cfg(feature = "diesel-stack")]
mod diesel_stack {
    use diesel::connection::SimpleConnection;
    use diesel::prelude::*;
    use diesel::result::{DatabaseErrorKind, Error};
    use diesel::sql_query;
    use diesel::sql_types::{BigInt, Double};
    use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};

    const MIGRATIONS: EmbeddedMigrations = embed_migrations!();
    const AMOUNT: i64 = 9_007_199_254_740_993;
    const SQUARE_METERS: f64 = 171.870624;

    #[derive(QueryableByName)]
    struct Probe {
        #[diesel(sql_type = BigInt)]
        amount: i64,
        #[diesel(sql_type = Double)]
        square_meters: f64,
    }

    #[derive(QueryableByName)]
    struct RowCount {
        #[diesel(sql_type = BigInt)]
        row_count: i64,
    }

    pub fn run_checks(connection: &mut SqliteConnection) -> Result<(), String> {
        connection
            .batch_execute("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
            .map_err(|error| format!("connection setup: {error}"))?;
        connection
            .immediate_transaction(|connection| {
                connection.run_pending_migrations(MIGRATIONS).map(|_| ())
            })
            .map_err(|error| format!("embedded migration: {error}"))?;

        connection
            .immediate_transaction(|connection| {
                sql_query(
                    "INSERT INTO probe (id, owner, amount, square_meters)
                     VALUES ('precision', 'owner', ?, ?)",
                )
                .bind::<BigInt, _>(AMOUNT)
                .bind::<Double, _>(SQUARE_METERS)
                .execute(connection)
            })
            .map_err(|error| format!("numeric insert: {error}"))?;
        let probe: Probe =
            sql_query("SELECT amount, square_meters FROM probe WHERE id = 'precision'")
                .get_result(connection)
                .map_err(|error| format!("numeric read: {error}"))?;
        if (probe.amount, probe.square_meters) != (AMOUNT, SQUARE_METERS) {
            return Err(format!(
                "numeric values changed: {:?}",
                (probe.amount, probe.square_meters)
            ));
        }

        let invalid_attributes = connection.immediate_transaction(|connection| {
            sql_query(
                "INSERT INTO probe (id, owner, amount, square_meters, attributes)
                 VALUES ('invalid', 'owner', 1, 1.0, 'null')",
            )
            .execute(connection)
        });
        if !matches!(
            invalid_attributes,
            Err(Error::DatabaseError(DatabaseErrorKind::CheckViolation, _))
        ) {
            return Err(format!(
                "expected JSON CHECK violation: {invalid_attributes:?}"
            ));
        }

        let mut insert_succeeded = false;
        let missing_parent = connection.immediate_transaction(|connection| {
            sql_query(
                "INSERT INTO probe (id, owner, parent_id, amount, square_meters)
                 VALUES ('orphan', 'owner', 'missing', 1, 1.0)",
            )
            .execute(connection)?;
            insert_succeeded = true;
            Ok(())
        });
        if !insert_succeeded {
            return Err(format!(
                "deferred foreign key rejected INSERT: {missing_parent:?}"
            ));
        }
        if !matches!(
            missing_parent,
            Err(Error::DatabaseError(
                DatabaseErrorKind::ForeignKeyViolation,
                _
            ))
        ) {
            return Err(format!(
                "expected foreign key violation at COMMIT: {missing_parent:?}"
            ));
        }

        connection
            .immediate_transaction(|connection| {
                sql_query(
                    "INSERT INTO probe_full_text (reference, body)
                     VALUES ('precision', 'A peachtree in the yard')",
                )
                .execute(connection)
            })
            .map_err(|error| format!("full-text insert: {error}"))?;
        let matches: RowCount = sql_query(
            "SELECT COUNT(*) AS row_count FROM probe_full_text
             WHERE probe_full_text MATCH 'peachtree'",
        )
        .get_result(connection)
        .map_err(|error| format!("full-text search: {error}"))?;
        if matches.row_count != 1 {
            return Err(format!(
                "expected one full-text match, got {}",
                matches.row_count
            ));
        }

        let now = jiff::Timestamp::now().as_millisecond();
        if now <= 1_700_000_000_000 {
            return Err(format!("unexpected clock value: {now}"));
        }
        Ok(())
    }
}

#[cfg(feature = "diesel-stack")]
pub use diesel_stack::run_checks;
