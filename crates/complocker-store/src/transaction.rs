use std::collections::BTreeSet;

use complocker_core::{catalog::Catalog, id::Id, problem::Problem, vocabulary::ActorKind};
use diesel::{Connection, SqliteConnection};

use crate::StoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteStatus {
    Created,
    AlreadyRegistered,
    SkippedDuplicate,
    Updated,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub id: Id,
    pub status: WriteStatus,
    pub revision: i32,
    pub review_reset: bool,
    pub cited: bool,
    pub notes: Vec<Problem>,
}

pub struct Transaction<'a> {
    pub(crate) connection: &'a mut SqliteConnection,
    pub(crate) locker_id: Id,
    pub(crate) actor_id: Id,
    pub(crate) actor_kind: ActorKind,
    pub(crate) transaction_id: Id,
    pub(crate) replica_id: Id,
    pub(crate) now_milliseconds: i64,
    pub(crate) catalog: &'a Catalog,
    pub(crate) catalog_dirty: bool,
    touched_properties: BTreeSet<Id>,
}

impl<'a> Transaction<'a> {
    pub(crate) fn new(
        connection: &'a mut SqliteConnection,
        locker_id: Id,
        actor_id: Id,
        actor_kind: ActorKind,
        replica_id: Id,
        catalog: &'a Catalog,
    ) -> Self {
        Self {
            connection,
            locker_id,
            actor_id,
            actor_kind,
            transaction_id: Id::new_v7(),
            replica_id,
            now_milliseconds: complocker_core::clock::now_milliseconds(),
            catalog,
            catalog_dirty: false,
            touched_properties: BTreeSet::new(),
        }
    }

    pub(crate) fn savepoint<T>(
        &mut self,
        operation: impl FnOnce(&mut Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let (result, properties, dirty) = self.connection.transaction(|connection| {
            let mut nested = Transaction {
                connection,
                locker_id: self.locker_id,
                actor_id: self.actor_id,
                actor_kind: self.actor_kind,
                transaction_id: self.transaction_id,
                replica_id: self.replica_id,
                now_milliseconds: self.now_milliseconds,
                catalog: self.catalog,
                catalog_dirty: false,
                touched_properties: BTreeSet::new(),
            };
            let result = operation(&mut nested)?;
            Ok::<_, StoreError>((result, nested.touched_properties, nested.catalog_dirty))
        })?;
        self.touched_properties.extend(properties);
        self.catalog_dirty |= dirty;
        Ok(result)
    }

    pub(crate) fn touch(&mut self, property: &Id) {
        self.touched_properties.insert(*property);
    }

    pub(crate) fn refresh_projections(&mut self) -> Result<(), StoreError> {
        let properties = std::mem::take(&mut self.touched_properties);
        crate::projection::refresh_properties(self, properties)
    }
}
