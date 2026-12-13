use std::path::Path;

use complocker_core::clock::now_milliseconds;
use complocker_store::{Store, UnverifiedFilter, WriteActor};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    ActorKind, AttributeDefinition, Catalog, Error, Id, Kind, Problem, ProblemCode, SearchQuery,
};

/// Identity and session used for subsequent operations.
#[derive(Clone, Debug)]
pub struct Caller {
    /// Role used for permission checks.
    pub kind: ActorKind,
    /// Display name within the role.
    pub name: String,
    /// Session start in Unix milliseconds.
    pub started_at: i64,
}

/// Restrict results to a caller session.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SessionScope {
    /// Records created by the caller since the session began.
    Current,
}

/// Filters for records awaiting review.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct UnverifiedQuery {
    /// Only include records from this source.
    pub source_record_id: Option<Id>,
    /// Limit the results to this session.
    pub session: Option<SessionScope>,
    /// Maximum number of rows to return. Defaults to 25.
    #[schemars(range(min = 1, max = 100))]
    pub limit: Option<i64>,
}

/// A page of matching records.
#[derive(Debug, Serialize, JsonSchema)]
#[non_exhaustive]
pub struct RecordList {
    /// Matching records in result order.
    pub records: Vec<Value>,
    /// Number of records returned after applying the limit.
    pub count: usize,
    /// For a geographic search, how many matches were left out for lacking coordinates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excluded_without_location: Option<usize>,
}

impl RecordList {
    fn new(records: Vec<Value>) -> Self {
        Self {
            count: records.len(),
            records,
            excluded_without_location: None,
        }
    }
}

/// A database connection acting on behalf of one caller at a time.
pub struct Locker {
    pub(crate) store: Store,
    pub(crate) caller: Caller,
    pub(crate) actor: Id,
    pub(crate) unregistered: bool,
}

impl Locker {
    /// Create or reopen a locker as the owner, applying pending migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path
            .as_ref()
            .to_str()
            .ok_or_else(|| Error::Database("Expected a UTF-8 database path".into()))?;
        Self::owner(Store::open(path)?)
    }

    /// Create a temporary in-memory locker as the owner.
    pub fn open_in_memory() -> Result<Self, Error> {
        Self::owner(Store::open_in_memory()?)
    }

    fn owner(mut store: Store) -> Result<Self, Error> {
        let actor = store.actor(ActorKind::User, "owner")?;
        Ok(Self {
            store,
            actor,
            unregistered: false,
            caller: Caller {
                kind: ActorKind::User,
                name: "owner".into(),
                started_at: now_milliseconds(),
            },
        })
    }

    /// Whether this connection created a new locker when it opened.
    pub fn was_created(&self) -> bool {
        self.store.was_created()
    }

    /// Begin a new session as the named actor.
    pub fn acting_as(mut self, kind: ActorKind, name: &str) -> Result<Self, Error> {
        self.set_caller(Caller {
            kind,
            name: name.into(),
            started_at: now_milliseconds(),
        })?;
        Ok(self)
    }

    /// Switch to an existing session, registering its actor if necessary.
    pub fn set_caller(&mut self, caller: Caller) -> Result<(), Error> {
        self.actor = self.store.actor(caller.kind, &caller.name)?;
        self.caller = caller;
        Ok(())
    }

    pub(crate) fn write_context(&mut self) -> (&mut Store, WriteActor<'_>) {
        let actor = if self.unregistered {
            WriteActor::Preview(self.caller.kind, &self.caller.name)
        } else {
            WriteActor::Registered(self.actor)
        };
        (&mut self.store, actor)
    }

    pub(crate) fn intake_json(
        &mut self,
        kind: Kind,
        records: &[Value],
        options: &crate::BatchOptions,
    ) -> Result<Vec<crate::ItemResult>, Error> {
        let (store, actor) = self.write_context();
        Ok(store.intake_json(actor, kind, records, options)?)
    }

    /// The current caller and session start.
    pub fn caller(&self) -> &Caller {
        &self.caller
    }

    /// Built-in fields and registered attributes.
    pub fn catalog(&self) -> &Catalog {
        self.store.catalog()
    }

    /// Search the local comparable index.
    pub fn search_records(&mut self, query: &SearchQuery) -> Result<RecordList, Error> {
        let results = self.store.search_records(query)?;
        Ok(RecordList {
            excluded_without_location: results.excluded_without_location,
            ..RecordList::new(results.records)
        })
    }

    /// Find records awaiting owner review.
    pub fn list_unverified(&mut self, query: &UnverifiedQuery) -> Result<RecordList, Error> {
        let mut filter = UnverifiedFilter {
            source_record_id: query.source_record_id,
            created_since: query.session.map(|_| self.caller().started_at),
            limit: query.limit,
            ..Default::default()
        };
        if query.session.is_some() {
            filter.created_by = if self.unregistered {
                self.store.find_actor(self.caller.kind, &self.caller.name)?
            } else {
                Some(self.actor)
            };
            // An absent actor has no records. An unfiltered query would return everyone's.
            if filter.created_by.is_none() {
                filter.validated_limit()?;
                return Ok(RecordList::new(Vec::new()));
            }
        }
        Ok(RecordList::new(self.store.list_unverified(&filter)?))
    }

    /// Record an owner's verification of the current revision.
    pub fn verify_record(
        &mut self,
        kind: Kind,
        id: &Id,
        method: Option<&str>,
        note: Option<&str>,
    ) -> Result<(), Error> {
        Ok(self
            .store
            .verify_record(&self.actor, kind, id, method, note)?)
    }

    /// Register a factual attribute using its key as the display label.
    pub fn define_attribute(&mut self, definition: &AttributeDefinition) -> Result<Id, Error> {
        self.define_attribute_with_label(definition, &definition.key)
    }

    /// Register a factual attribute with a separate display label.
    pub fn define_attribute_with_label(
        &mut self,
        definition: &AttributeDefinition,
        label: &str,
    ) -> Result<Id, Error> {
        Ok(self.store.write(&self.actor, |transaction| {
            transaction.define_attribute_with_label(definition, label)
        })?)
    }

    /// Enable or disable a remote transport, writes or an individual tool.
    pub fn set_setting(&mut self, key: &str, on: bool) -> Result<(), Error> {
        if !matches!(key, "mcp.enabled" | "rest.enabled" | "remote.writes")
            && !key
                .strip_prefix("remote.tool.")
                .is_some_and(|name| crate::TOOLS.iter().any(|tool| tool.name == name))
        {
            return Err(Error::Problems(vec![Problem {
                code: ProblemCode::InvalidValue,
                path: "key".into(),
                message: "Unknown setting.".into(),
                expected: None,
                received: Some(key.into()),
                hint: None,
            }]));
        }
        Ok(self
            .store
            .set_metadata(key, if on { "true" } else { "false" })?)
    }

    /// Return all integrity findings. An empty list means the check passed.
    pub fn check_integrity(&mut self) -> Result<Vec<String>, Error> {
        Ok(self.store.integrity_check()?)
    }

    /// Rebuild local projections and return the row count.
    pub fn rebuild_projections(&mut self) -> Result<usize, Error> {
        Ok(self.store.rebuild_projections()?)
    }
}
