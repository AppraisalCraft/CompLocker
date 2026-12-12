use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use complocker_core::{
    catalog::{AttributeDefinition, Catalog},
    id::Id,
    problem::{Problem, ProblemCode},
    resolver::RESOLVER_VERSION,
    vocabulary::ActorKind,
};
use diesel::{connection::SimpleConnection, prelude::*, sql_types::Text};
use diesel_migrations::MigrationHarness;
use thiserror::Error;

#[cfg(not(target_arch = "wasm32"))]
use libsqlite3_sys as sqlite;
#[cfg(target_arch = "wasm32")]
use sqlite_wasm_rs as sqlite;

use crate::{
    MIGRATIONS, Transaction,
    rows::{ActorRow, FieldDefinitionRow, LocalMetadataRow, LockerRow},
    schema::{actor, field_definition, local_metadata, locker},
};

const REPLICA_ID: &str = "replica_id";
const CATALOG_VERSION: &str = "catalog_version";
const SYSTEM_NAME: &str = "System";

/// A preview actor is resolved only inside a transaction that will roll back.
#[derive(Clone, Copy)]
pub enum WriteActor<'a> {
    Registered(Id),
    Preview(ActorKind, &'a str),
}

impl From<&Id> for WriteActor<'_> {
    fn from(id: &Id) -> Self {
        Self::Registered(*id)
    }
}

pub struct Store {
    pub(crate) connection: SqliteConnection,
    pub(crate) locker_id: Id,
    replica_id: Id,
    was_created: bool,
    pub(crate) catalog: Catalog,
    catalog_version: Option<String>,
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("Database error: {0}")]
    Database(String),
    #[error("Migration error: {0}")]
    Migration(String),
    #[error("Validation problems: {0:?}")]
    Problems(Vec<Problem>),
}

impl From<diesel::result::Error> for StoreError {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error.to_string())
    }
}

impl From<Problem> for StoreError {
    fn from(problem: Problem) -> Self {
        Self::Problems(vec![problem])
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Database(error.to_string())
    }
}

enum TransactionResult<T> {
    DryRun(T),
    Error(StoreError),
}

impl<T> From<StoreError> for TransactionResult<T> {
    fn from(error: StoreError) -> Self {
        Self::Error(error)
    }
}

impl<T> From<diesel::result::Error> for TransactionResult<T> {
    fn from(error: diesel::result::Error) -> Self {
        Self::Error(error.into())
    }
}

impl Store {
    pub fn open(path: &str) -> Result<Self, StoreError> {
        let mut connection = SqliteConnection::establish(path)
            .map_err(|error| StoreError::Database(error.to_string()))?;
        configure_connection(&mut connection)?;

        let (locker_id, replica_id, was_created) =
            connection.immediate_transaction(|connection| {
                connection
                    .run_pending_migrations(MIGRATIONS)
                    .map_err(|error| StoreError::Migration(error.to_string()))?;
                bootstrap(connection)
            })?;
        let catalog_version = get_metadata(&mut connection, CATALOG_VERSION)?;
        let catalog = load_catalog(&mut connection, &locker_id)?;

        let mut store = Self {
            connection,
            locker_id,
            replica_id,
            was_created,
            catalog,
            catalog_version,
        };
        if store.get_metadata("resolver_version")?.as_deref() != Some(&RESOLVER_VERSION.to_string())
        {
            store.rebuild_projections()?;
        }
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::open(":memory:")
    }

    pub fn was_created(&self) -> bool {
        self.was_created
    }

    pub fn locker_id(&self) -> &Id {
        &self.locker_id
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Pick up field definitions committed by other connections.
    pub fn refresh_catalog(&mut self) -> Result<(), StoreError> {
        let version = self.get_metadata(CATALOG_VERSION)?;
        if self.catalog_version != version {
            self.catalog = load_catalog(&mut self.connection, &self.locker_id)?;
            self.catalog_version = version;
        }
        Ok(())
    }

    /// Look up an existing caller without registering a new actor.
    pub fn find_actor(&mut self, kind: ActorKind, name: &str) -> Result<Option<Id>, StoreError> {
        find_actor(&mut self.connection, &self.locker_id, kind, name)
    }

    pub fn actor(&mut self, kind: ActorKind, display_name: &str) -> Result<Id, StoreError> {
        self.connection.immediate_transaction(|connection| {
            resolve_actor(
                connection,
                self.locker_id,
                self.replica_id,
                &self.catalog,
                kind,
                display_name,
            )
        })
    }

    // Loaders share a snapshot across all children of a record.
    pub(crate) fn read<T>(
        &mut self,
        operation: impl FnOnce(&mut Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        self.connection.transaction(|connection| {
            let system = find_actor(connection, &self.locker_id, ActorKind::System, SYSTEM_NAME)?
                .ok_or_else(|| StoreError::Database("Missing system actor".into()))?;
            operation(&mut Transaction::new(
                connection,
                self.locker_id,
                system,
                ActorKind::System,
                self.replica_id,
                &self.catalog,
            ))
        })
    }

    pub fn write<'a, T>(
        &mut self,
        actor: impl Into<WriteActor<'a>>,
        operation: impl FnOnce(&mut Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        self.run_write(actor.into(), operation, false)
    }

    pub fn dry_run<'a, T>(
        &mut self,
        actor: impl Into<WriteActor<'a>>,
        operation: impl FnOnce(&mut Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        self.run_write(actor.into(), operation, true)
    }

    fn run_write<T>(
        &mut self,
        actor: WriteActor<'_>,
        operation: impl FnOnce(&mut Transaction<'_>) -> Result<T, StoreError>,
        dry_run: bool,
    ) -> Result<T, StoreError> {
        let mut panic = None;
        let result = self.connection.immediate_transaction(|connection| {
            let actor_id = match actor {
                WriteActor::Registered(id) => id,
                WriteActor::Preview(kind, name) if dry_run => resolve_actor(
                    connection,
                    self.locker_id,
                    self.replica_id,
                    &self.catalog,
                    kind,
                    name,
                )?,
                WriteActor::Preview(..) => {
                    return Err(StoreError::Database(
                        "A preview actor cannot commit changes.".into(),
                    )
                    .into());
                }
            };
            let kind = actor::table
                .filter(actor::id.eq(actor_id.to_string()))
                .filter(actor::locker_id.eq(self.locker_id.to_string()))
                .filter(actor::deleted_at.is_null())
                .select(actor::kind)
                .first::<String>(connection)
                .optional()?
                .ok_or_else(|| Problem {
                    code: ProblemCode::NotFound,
                    path: "actor_id".into(),
                    message: "Actor is not in this locker".into(),
                    expected: None,
                    received: Some(serde_json::json!(actor_id)),
                    hint: None,
                })
                .map_err(StoreError::from)?;
            let mut transaction = Transaction::new(
                connection,
                self.locker_id,
                actor_id,
                ActorKind::parse(&kind).map_err(StoreError::from)?,
                self.replica_id,
                &self.catalog,
            );
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                let value = operation(&mut transaction)?;
                transaction.refresh_projections()?;
                if dry_run {
                    check_deferred_foreign_keys(transaction.connection)?;
                }
                Ok::<_, StoreError>(value)
            }));
            let value = match outcome {
                Ok(result) => result?,
                Err(payload) => {
                    panic = Some(payload);
                    return Err(diesel::result::Error::RollbackTransaction.into());
                }
            };
            if dry_run {
                // Returning the value through the rollback branch also propagates rollback errors.
                Err(TransactionResult::DryRun(value))
            } else {
                if transaction.catalog_dirty {
                    set_metadata(
                        transaction.connection,
                        CATALOG_VERSION,
                        &Id::new_v7().to_string(),
                    )?;
                }
                Ok((value, transaction.catalog_dirty))
            }
        });

        if let Some(payload) = panic {
            resume_unwind(payload);
        }
        match result {
            Ok((value, dirty)) => {
                if dirty {
                    self.refresh_catalog()?;
                }
                Ok(value)
            }
            Err(TransactionResult::DryRun(value)) => Ok(value),
            Err(TransactionResult::Error(error)) => Err(error),
        }
    }

    pub fn get_metadata(&mut self, key: &str) -> Result<Option<String>, StoreError> {
        get_metadata(&mut self.connection, key)
    }

    pub fn set_metadata(&mut self, key: &str, value: &str) -> Result<(), StoreError> {
        self.connection.immediate_transaction(|connection| {
            if key == REPLICA_ID && value != self.replica_id.to_string() {
                return Err(StoreError::Database(
                    "The replica ID cannot be changed".into(),
                ));
            }
            set_metadata(connection, key, value)
        })
    }
}

fn check_deferred_foreign_keys(connection: &mut SqliteConnection) -> Result<(), StoreError> {
    let mut current = 0;
    let mut high_water = 0;
    // SAFETY: The handle is borrowed only for this read-only status call. SQLite
    // writes to the two live output variables and retains none of the pointers.
    let status = unsafe {
        connection.with_raw_connection(|raw| {
            sqlite::sqlite3_db_status(
                raw,
                sqlite::SQLITE_DBSTATUS_DEFERRED_FKS,
                &mut current,
                &mut high_water,
                0,
            )
        })
    };
    if status != sqlite::SQLITE_OK {
        return Err(StoreError::Database(format!(
            "Unable to check deferred foreign keys (SQLite status {status})"
        )));
    }
    if current != 0 {
        return Err(StoreError::Database("FOREIGN KEY constraint failed".into()));
    }
    Ok(())
}

fn configure_connection(connection: &mut SqliteConnection) -> Result<(), StoreError> {
    connection.batch_execute("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;

    #[derive(QueryableByName)]
    struct JournalMode {
        #[diesel(sql_type = Text)]
        journal_mode: String,
    }
    let JournalMode { journal_mode } =
        diesel::sql_query("PRAGMA journal_mode = WAL").get_result(connection)?;

    #[cfg(not(target_arch = "wasm32"))]
    if journal_mode != "wal" {
        #[derive(QueryableByName)]
        struct DatabaseFile {
            #[diesel(sql_type = Text)]
            name: String,
            #[diesel(sql_type = Text)]
            file: String,
        }
        let databases =
            diesel::sql_query("PRAGMA database_list").load::<DatabaseFile>(connection)?;
        if databases
            .iter()
            .any(|database| database.name == "main" && !database.file.is_empty())
        {
            return Err(StoreError::Database(format!(
                "Expected WAL journal mode, got {journal_mode}"
            )));
        }
    }

    // Some browser VFS implementations use rollback journals even when WAL is requested.
    #[cfg(target_arch = "wasm32")]
    let _ = journal_mode;

    Ok(())
}

fn bootstrap(connection: &mut SqliteConnection) -> Result<(Id, Id, bool), StoreError> {
    let replica_id = match get_metadata(connection, REPLICA_ID)? {
        Some(id) => Id::parse(&id)?,
        None => {
            let id = Id::new_v7();
            set_metadata(connection, REPLICA_ID, &id.to_string())?;
            id
        }
    };
    let existing_locker = locker::table
        .filter(locker::deleted_at.is_null())
        .order(locker::created_at.asc())
        .then_order_by(locker::id.asc())
        .select(locker::id)
        .first::<String>(connection)
        .optional()?;
    if let Some(id) = existing_locker {
        return Ok((Id::parse(&id)?, replica_id, false));
    }

    let locker_id = Id::new_v7();
    let system_id = Id::new_v7();
    let mut transaction = Transaction::new(
        connection,
        locker_id,
        system_id,
        ActorKind::System,
        replica_id,
        Catalog::builtin(),
    );
    let row = LockerRow {
        id: locker_id.to_string(),
        kind: "personal".into(),
        name: "Default".into(),
        default_currency: None,
        default_area_unit: None,
        revision: 1,
        created_at: transaction.now_milliseconds,
        updated_at: transaction.now_milliseconds,
        deleted_at: None,
    };
    diesel::insert_into(locker::table)
        .values(&row)
        .execute(transaction.connection)?;
    transaction.log_insert("locker", &locker_id, &serde_json::to_value(&row)?)?;
    insert_actor(
        &mut transaction,
        system_id,
        ActorKind::System,
        SYSTEM_NAME,
        None,
    )?;
    Ok((locker_id, replica_id, true))
}

fn resolve_actor(
    connection: &mut SqliteConnection,
    locker_id: Id,
    replica_id: Id,
    catalog: &Catalog,
    kind: ActorKind,
    display_name: &str,
) -> Result<Id, StoreError> {
    if let Some(id) = find_actor(connection, &locker_id, kind, display_name)? {
        return Ok(id);
    }

    let system = find_actor(connection, &locker_id, ActorKind::System, SYSTEM_NAME)?
        .ok_or_else(|| StoreError::Database("Missing system actor".into()))?;
    let mut transaction = Transaction::new(
        connection,
        locker_id,
        system,
        ActorKind::System,
        replica_id,
        catalog,
    );
    insert_actor(
        &mut transaction,
        Id::new_v7(),
        kind,
        display_name,
        Some(system),
    )
}

fn find_actor(
    connection: &mut SqliteConnection,
    locker_id: &Id,
    kind: ActorKind,
    display_name: &str,
) -> Result<Option<Id>, StoreError> {
    actor::table
        .filter(actor::locker_id.eq(locker_id.to_string()))
        .filter(actor::kind.eq(kind.as_str()))
        .filter(actor::display_name.eq(display_name))
        .filter(actor::deleted_at.is_null())
        .order(actor::id.asc())
        .select(actor::id)
        .first::<String>(connection)
        .optional()?
        .map(|text| Id::parse(&text).map_err(StoreError::from))
        .transpose()
}

fn insert_actor(
    transaction: &mut Transaction<'_>,
    id: Id,
    kind: ActorKind,
    display_name: &str,
    created_by: Option<Id>,
) -> Result<Id, StoreError> {
    let row = ActorRow {
        id: id.to_string(),
        locker_id: transaction.locker_id.to_string(),
        revision: 1,
        created_at: transaction.now_milliseconds,
        updated_at: transaction.now_milliseconds,
        deleted_at: None,
        created_by: created_by.map(|id| id.to_string()),
        origin_id: None,
        kind: kind.to_string(),
        display_name: display_name.into(),
    };
    diesel::insert_into(actor::table)
        .values(&row)
        .execute(transaction.connection)?;
    transaction.log_insert("actor", &id, &serde_json::to_value(&row)?)?;
    Ok(id)
}

fn get_metadata(
    connection: &mut SqliteConnection,
    key: &str,
) -> Result<Option<String>, StoreError> {
    Ok(local_metadata::table
        .find(key)
        .select(local_metadata::value)
        .first(connection)
        .optional()?)
}

pub(crate) fn set_metadata(
    connection: &mut SqliteConnection,
    key: &str,
    value: &str,
) -> Result<(), StoreError> {
    let row = LocalMetadataRow {
        key: key.into(),
        value: value.into(),
    };
    diesel::insert_into(local_metadata::table)
        .values(&row)
        .on_conflict(local_metadata::key)
        .do_update()
        .set(&row)
        .execute(connection)?;
    Ok(())
}

pub(crate) fn load_catalog(
    connection: &mut SqliteConnection,
    locker_id: &Id,
) -> Result<Catalog, StoreError> {
    let definitions = field_definition::table
        .filter(field_definition::locker_id.eq(locker_id.to_string()))
        .filter(field_definition::deleted_at.is_null())
        .order((field_definition::applies_to, field_definition::key))
        .select(FieldDefinitionRow::as_select())
        .load(connection)?
        .into_iter()
        .map(|row| {
            let allowed = row
                .options
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?
                .unwrap_or_default();
            Ok(AttributeDefinition {
                applies_to: row.applies_to,
                key: row.key,
                value_type: row.value_type,
                allowed,
                description: row.description.unwrap_or_default(),
                example: serde_json::Value::Null,
            })
        })
        .collect::<Result<_, serde_json::Error>>()?;
    Ok(Catalog::builtin().with_attributes(definitions)?)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{rows::ActorRow, schema::change_log};
    use diesel::sql_types::{Integer, Text};

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn test_directory() -> std::path::PathBuf {
        let directory = std::env::temp_dir().join(format!("complocker-test-{}", Id::new_v7()));
        std::fs::create_dir(&directory).unwrap();
        directory
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn first_open_bootstraps_once() {
        let directory = test_directory();
        let database = directory.join("locker.sqlite");
        let path = database.to_str().unwrap();
        let mut store = Store::open(path).unwrap();
        let first_id = *store.locker_id();
        let replica = store.get_metadata("replica_id").unwrap().unwrap();
        assert_eq!(replica.as_bytes()[14], b'7');
        assert_eq!(
            store.get_metadata("resolver_version").unwrap().as_deref(),
            Some(RESOLVER_VERSION.to_string().as_str()),
        );
        store.set_metadata("setting", "first").unwrap();
        store.set_metadata("setting", "second").unwrap();
        assert!(
            store
                .set_metadata("replica_id", &Id::new_v7().to_string())
                .is_err()
        );
        for (key, deleted_at) in [("test_live", None), ("test_deleted", Some(1))] {
            let definition = FieldDefinitionRow {
                id: Id::new_v7().to_string(),
                locker_id: first_id.to_string(),
                revision: 1,
                created_at: 1,
                updated_at: 1,
                deleted_at,
                created_by: None,
                origin_id: None,
                applies_to: "sale".into(),
                key: key.into(),
                value_type: "enum".into(),
                unit: None,
                options: Some(r#"["listed", "private"]"#.into()),
                use_scope: None,
                label: key.into(),
                description: None,
                mappings: None,
            };
            diesel::insert_into(field_definition::table)
                .values(&definition)
                .execute(&mut store.connection)
                .unwrap();
        }
        drop(store);

        let mut store = Store::open(path).unwrap();
        assert_eq!(*store.locker_id(), first_id);
        let definition = store.catalog().attribute("sale", "test_live").unwrap();
        assert_eq!(definition.allowed, ["listed", "private"]);
        assert!(store.catalog().attribute("sale", "test_deleted").is_none());
        let lockers = locker::table
            .select((locker::kind, locker::name))
            .load::<(String, String)>(&mut store.connection)
            .unwrap();
        assert_eq!(lockers, [("personal".into(), "Default".into())]);
        let actors = actor::table
            .select(actor::kind)
            .load::<String>(&mut store.connection)
            .unwrap();
        assert_eq!(actors, ["system"]);
        assert_eq!(store.get_metadata("replica_id").unwrap(), Some(replica));
        assert_eq!(
            store.get_metadata("setting").unwrap().as_deref(),
            Some("second"),
        );

        drop(store);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pragmas_are_set() {
        #[derive(QueryableByName)]
        struct ForeignKeys {
            #[diesel(sql_type = Integer)]
            foreign_keys: i32,
        }
        #[derive(QueryableByName)]
        struct BusyTimeout {
            #[diesel(sql_type = Integer)]
            timeout: i32,
        }
        #[derive(QueryableByName)]
        struct JournalMode {
            #[diesel(sql_type = Text)]
            journal_mode: String,
        }

        let directory = test_directory();
        let database = directory.join("locker.sqlite");
        let mut store = Store::open(database.to_str().unwrap()).unwrap();
        assert_eq!(
            diesel::sql_query("PRAGMA foreign_keys")
                .get_result::<ForeignKeys>(&mut store.connection)
                .unwrap()
                .foreign_keys,
            1,
        );
        assert_eq!(
            diesel::sql_query("PRAGMA busy_timeout")
                .get_result::<BusyTimeout>(&mut store.connection)
                .unwrap()
                .timeout,
            5000,
        );
        assert_eq!(
            diesel::sql_query("PRAGMA journal_mode")
                .get_result::<JournalMode>(&mut store.connection)
                .unwrap()
                .journal_mode,
            "wal",
        );
        drop(store);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn actor_is_found_or_created() {
        let mut store = Store::open_in_memory().unwrap();
        let actor_id = store.actor(ActorKind::Mcp, "mcp:test").unwrap();
        assert_eq!(store.actor(ActorKind::Mcp, "mcp:test").unwrap(), actor_id);
        assert_ne!(store.actor(ActorKind::Rest, "mcp:test").unwrap(), actor_id);
        assert_eq!(
            actor::table
                .count()
                .get_result::<i64>(&mut store.connection)
                .unwrap(),
            3,
        );
    }

    #[test]
    fn dry_run_discards_first_time_actor_and_log() {
        let mut store = Store::open_in_memory().unwrap();
        let before = change_log_count(&mut store);
        let actor_count = |store: &mut Store| {
            actor::table
                .count()
                .get_result::<i64>(&mut store.connection)
                .unwrap()
        };
        let actors = actor_count(&mut store);
        let actor = WriteActor::Preview(ActorKind::Mcp, "mcp:first");
        assert!(store.write(actor, |_| Ok(())).is_err());
        store
            .dry_run(actor, |transaction| {
                assert_eq!(transaction.actor_kind, ActorKind::Mcp);
                insert_test_actor(transaction, "discarded")
            })
            .unwrap();
        assert_eq!(actor_count(&mut store), actors);
        assert_eq!(change_log_count(&mut store), before);
    }

    #[test]
    fn failed_write_rolls_back_rows_and_log() {
        let mut store = Store::open_in_memory().unwrap();
        let acting = store.actor(ActorKind::Mcp, "mcp:test").unwrap();
        let previous_count = change_log_count(&mut store);
        let result = store.write(&acting, |transaction| {
            insert_test_actor(transaction, "discarded")?;
            Err::<(), _>(StoreError::Database("test failure".into()))
        });
        assert!(matches!(result, Err(StoreError::Database(message)) if message == "test failure"));
        assert_rolled_back(&mut store, previous_count);
    }

    #[test]
    fn dry_run_leaves_nothing() {
        let mut store = Store::open_in_memory().unwrap();
        let acting = store.actor(ActorKind::Mcp, "mcp:test").unwrap();
        let previous_count = change_log_count(&mut store);
        let discarded = store
            .dry_run(&acting, |transaction| {
                insert_test_actor(transaction, "discarded")
            })
            .unwrap();
        assert_ne!(discarded, acting);
        assert_rolled_back(&mut store, previous_count);
    }

    #[test]
    fn panicked_write_and_dry_run_roll_back_and_keep_the_handle_usable() {
        use std::panic::{AssertUnwindSafe, catch_unwind};

        let mut store = Store::open_in_memory().unwrap();
        let acting = store.actor(ActorKind::Mcp, "mcp:test").unwrap();
        let previous_count = change_log_count(&mut store);
        for dry_run in [false, true] {
            let panic = catch_unwind(AssertUnwindSafe(|| {
                let operation = |transaction: &mut Transaction<'_>| -> Result<(), StoreError> {
                    insert_test_actor(transaction, "discarded").unwrap();
                    panic!("test panic");
                };
                if dry_run {
                    store.dry_run(&acting, operation)
                } else {
                    store.write(&acting, operation)
                }
            }))
            .unwrap_err();
            assert_eq!(panic.downcast_ref::<&str>(), Some(&"test panic"));
            assert_rolled_back(&mut store, previous_count);
        }
        store
            .write(&acting, |transaction| {
                insert_test_actor(transaction, "kept")
            })
            .unwrap();
        assert_eq!(change_log_count(&mut store), previous_count + 1);
    }

    #[test]
    fn dry_run_and_write_both_reject_a_deferred_foreign_key_violation() {
        let mut store = Store::open_in_memory().unwrap();
        let acting = store.actor(ActorKind::User, "Owner").unwrap();
        let previous_count = change_log_count(&mut store);
        let operation = |transaction: &mut Transaction<'_>| {
            let locker = transaction.locker_id.to_string();
            diesel::sql_query(
                "INSERT INTO property (id, locker_id, created_at, updated_at)
                 VALUES ('property', ?, 0, 0)",
            )
            .bind::<Text, _>(&locker)
            .execute(transaction.connection)?;
            diesel::sql_query(
                "INSERT INTO space (id, locker_id, created_at, updated_at, property_id,
                                    structure_id, kind, identifier)
                 VALUES ('space', ?, 0, 0, 'property', 'missing', 'unit', '1')",
            )
            .bind::<Text, _>(&locker)
            .execute(transaction.connection)?;
            insert_test_actor(transaction, "discarded")?;
            Ok(())
        };
        for result in [
            store.write(&acting, operation),
            store.dry_run(&acting, operation),
        ] {
            assert!(
                matches!(result, Err(StoreError::Database(ref message))
                    if message.contains("FOREIGN KEY constraint failed")),
                "{result:?}",
            );
        }
        assert_rolled_back(&mut store, previous_count);
        let count = crate::schema::property::table
            .count()
            .get_result::<i64>(&mut store.connection)
            .unwrap();
        assert_eq!(count, 0);

        #[derive(Debug)]
        struct PanicOnDrop;
        impl Drop for PanicOnDrop {
            fn drop(&mut self) {
                panic!("test destructor panic");
            }
        }

        let panic = catch_unwind(AssertUnwindSafe(|| {
            store.dry_run(&acting, |transaction| {
                operation(transaction)?;
                Ok(PanicOnDrop)
            })
        }))
        .unwrap_err();
        assert_eq!(panic.downcast_ref::<&str>(), Some(&"test destructor panic"));
        assert_rolled_back(&mut store, previous_count);
        store
            .write(&acting, |transaction| {
                insert_test_actor(transaction, "kept")
            })
            .unwrap();
        assert_eq!(change_log_count(&mut store), previous_count + 1);
    }

    fn change_log_count(store: &mut Store) -> i64 {
        change_log::table
            .count()
            .get_result(&mut store.connection)
            .unwrap()
    }

    fn assert_rolled_back(store: &mut Store, previous_count: i64) {
        assert_eq!(change_log_count(store), previous_count);
        assert_eq!(
            actor::table
                .filter(actor::display_name.eq("discarded"))
                .count()
                .get_result::<i64>(&mut store.connection)
                .unwrap(),
            0,
        );
    }

    pub(crate) fn insert_test_actor(
        transaction: &mut Transaction<'_>,
        display_name: &str,
    ) -> Result<Id, StoreError> {
        let id = Id::new_v7();
        let row = ActorRow {
            id: id.to_string(),
            locker_id: transaction.locker_id.to_string(),
            revision: 1,
            created_at: transaction.now_milliseconds,
            updated_at: transaction.now_milliseconds,
            deleted_at: None,
            created_by: Some(transaction.actor_id.to_string()),
            origin_id: None,
            kind: ActorKind::Mcp.to_string(),
            display_name: display_name.into(),
        };
        diesel::insert_into(actor::table)
            .values(&row)
            .execute(transaction.connection)?;
        transaction.log_insert("actor", &id, &serde_json::to_value(&row).unwrap())?;
        Ok(id)
    }
}
