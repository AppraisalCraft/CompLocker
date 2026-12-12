#![cfg(target_arch = "wasm32")]

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

use wasm_bindgen_test::wasm_bindgen_test;

#[cfg(feature = "diesel-stack")]
#[wasm_bindgen_test]
fn diesel_checks_web() {
    use diesel::{Connection, SqliteConnection};

    let mut connection = SqliteConnection::establish(":memory:").unwrap();
    storage_wasm::run_checks(&mut connection).unwrap();
}

#[wasm_bindgen_test]
fn rusqlite_links_web() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
        .unwrap();
    let value: i64 = connection
        .query_row("SELECT 1", [], |row| row.get(0))
        .unwrap();
    assert_eq!(value, 1);
}

#[cfg(feature = "diesel-stack")]
#[wasm_bindgen_test]
async fn persists_across_reload() {
    use diesel::connection::SimpleConnection;
    use diesel::prelude::*;
    use diesel::sql_types::BigInt;
    use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
    use sqlite_wasm_rs::WasmOsCallback;
    use sqlite_wasm_vfs::relaxed_idb::{RelaxedIdbCfg, install};
    use wasm_bindgen_test::console_log;

    const MIGRATIONS: EmbeddedMigrations = embed_migrations!();
    const SESSION_KEY: &str = "storage-spike-reload";
    let session = web_sys::window()
        .unwrap()
        .session_storage()
        .unwrap()
        .unwrap();
    let reloaded = session.get_item(SESSION_KEY).unwrap().is_some();
    let expected_count = i64::from(reloaded);

    #[derive(QueryableByName)]
    struct RowCount {
        #[diesel(sql_type = BigInt)]
        row_count: i64,
    }

    let storage = install::<WasmOsCallback>(&RelaxedIdbCfg::default(), false)
        .await
        .unwrap();
    let mut connection =
        SqliteConnection::establish("file:storage-spike.db?vfs=relaxed-idb").unwrap();
    connection
        .batch_execute(
            "PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000; PRAGMA synchronous = OFF;",
        )
        .unwrap();
    connection
        .immediate_transaction(|connection| {
            connection.run_pending_migrations(MIGRATIONS).map(|_| ())
        })
        .unwrap();
    let count: RowCount = diesel::sql_query("SELECT COUNT(*) AS row_count FROM probe")
        .get_result(&mut connection)
        .unwrap();
    console_log!(
        "probe rows before insert: {} (expected {expected_count})",
        count.row_count
    );
    assert_eq!(count.row_count, expected_count);
    connection
        .immediate_transaction(|connection| {
            diesel::sql_query(
                "INSERT INTO probe (id, owner, amount, square_meters)
                 VALUES (?, 'owner', 1, 1.0)",
            )
            .bind::<diesel::sql_types::Text, _>(if reloaded { "second" } else { "first" })
            .execute(connection)
        })
        .unwrap();
    drop(connection);
    // The VFS processes writes and deletes on one queue. Wait for an operation
    // on a separate name before the runner reloads the page.
    storage
        .delete_db("storage-spike-commit-barrier")
        .unwrap()
        .await
        .unwrap();
    session.set_item(SESSION_KEY, "inserted").unwrap();
}
