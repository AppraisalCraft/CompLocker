use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::{NoContext, Timestamp, Uuid};

use crate::{clock::now_milliseconds, problem::Problem};

// UUIDv5 under NAMESPACE_OID for b"complocker.v1".
const NAMESPACE: Uuid = Uuid::from_u128(0x66943399_4fa5_53b5_8609_2a3a33fa54e3);

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct Id(Uuid);

impl Id {
    pub fn new_v7() -> Id {
        let milliseconds = now_milliseconds().max(0) as u64;
        let seconds = milliseconds / 1_000;
        let nanoseconds = ((milliseconds % 1_000) * 1_000_000) as u32;
        Id(Uuid::new_v7(Timestamp::from_unix(
            NoContext,
            seconds,
            nanoseconds,
        )))
    }

    pub fn parse(text: &str) -> Result<Id, Problem> {
        Uuid::parse_str(text)
            .map(Id)
            .map_err(|_| Problem::invalid_value(text, "UUID", "Invalid UUID"))
    }

    pub fn for_document(locker: &Id, sha256: &str) -> Id {
        let name = format!("document|{locker}|sha256:{}", sha256.to_ascii_lowercase());
        Id(Uuid::new_v5(&NAMESPACE, name.as_bytes()))
    }

    pub fn derived(parent: &Id, kind: &str, locator: &str, role: &str) -> Id {
        let name = format!("{kind}|{}|{role}", normalize_locator(locator));
        Id(Uuid::new_v5(&parent.0, name.as_bytes()))
    }
}

impl fmt::Display for Id {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.hyphenated().fmt(formatter)
    }
}

pub fn normalize_locator(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
