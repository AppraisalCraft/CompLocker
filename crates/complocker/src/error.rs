use crate::Problem;
use complocker_store::StoreError;

/// A rejected request or a storage failure.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Problems the caller can correct before retrying.
    #[error("Validation problems: {0:?}")]
    Problems(Vec<Problem>),
    /// Failed to access the locker.
    #[error("Database error: {0}")]
    Database(String),
    /// Failed to migrate the locker.
    #[error("Migration error: {0}")]
    Migration(String),
}

impl Error {
    /// All request problems, or an empty slice for storage failures.
    pub fn problems(&self) -> &[Problem] {
        match self {
            Self::Problems(problems) => problems,
            _ => &[],
        }
    }
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Problems(problems) => Self::Problems(problems),
            StoreError::Database(message) => Self::Database(message),
            StoreError::Migration(message) => Self::Migration(message),
        }
    }
}
