use diesel_migrations::{EmbeddedMigrations, embed_migrations};

mod batch;
mod changelog;
mod duplicate;
mod evidence;
mod find;
mod identity;
mod integrity;
mod observation;
mod projection;
mod records;
mod rows;
pub mod schema;
mod search;
mod store;
mod transaction;

pub use batch::{BatchOptions, ItemResult, ItemStatus, MAXIMUM_BATCH};
pub use find::{Candidate, PropertyQuery};
pub use identity::{PropertyWritten, normalize_parcel_number};
pub use records::UnverifiedFilter;
pub use search::{Near, SearchQuery};
pub use store::{Store, StoreError, WriteActor};
pub use transaction::{Transaction, WriteStatus, Written};

pub const MIGRATIONS: EmbeddedMigrations = embed_migrations!("../../migrations/sqlite");

#[cfg(feature = "test-support")]
mod test_support;
