#![cfg(not(target_arch = "wasm32"))]

#[cfg(feature = "diesel-stack")]
#[test]
fn diesel_checks_native() {
    use diesel::{Connection, SqliteConnection};

    let mut connection = SqliteConnection::establish(":memory:").unwrap();
    storage_wasm::run_checks(&mut connection).unwrap();
}

#[test]
fn rusqlite_links_native() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
        .unwrap();
    let value: i64 = connection
        .query_row("SELECT 1", [], |row| row.get(0))
        .unwrap();
    assert_eq!(value, 1);
}
