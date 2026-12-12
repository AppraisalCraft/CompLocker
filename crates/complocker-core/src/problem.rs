use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProblemCode {
    UnknownField,
    MissingRequired,
    InvalidValue,
    UnitRequired,
    NotAFact,
    PropertyAmbiguous,
    PossibleDuplicate,
    LocatorConflict,
    StaleRevision,
    NotFound,
    ToolDisabled,
    Unauthorized,
    Internal,
    NonStandardValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Problem {
    pub code: ProblemCode,
    pub path: String,
    pub message: String,
    pub expected: Option<String>,
    pub received: Option<Value>,
    pub hint: Option<String>,
}

impl Problem {
    pub(crate) fn invalid_value(received: &str, expected: &str, message: &str) -> Self {
        Self {
            code: ProblemCode::InvalidValue,
            path: String::new(),
            message: message.into(),
            expected: Some(expected.into()),
            received: Some(received.into()),
            hint: None,
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.path.is_empty() {
            write!(formatter, "{}: ", self.path)?;
        }
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Problem {}
