use std::{borrow::Cow, fmt};

use rust_decimal::{Decimal, prelude::ToPrimitive};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize, Serializer};

use crate::problem::Problem;

const SCALE: i64 = 10_000;
const MONEY_PATTERN: &str = r"^-?[0-9]+(\.[0-9]{1,4})?$";

/// An exact amount in ten-thousandths of the associated currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Money(pub i64);

impl Money {
    pub fn parse(text: &str) -> Result<Money, Problem> {
        let invalid = || {
            Problem::invalid_value(
                text,
                "decimal string with up to four fractional digits",
                "Invalid money amount",
            )
        };
        let unsigned = text.strip_prefix('-').unwrap_or(text);
        let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        if integer.is_empty()
            || !integer.bytes().all(|byte| byte.is_ascii_digit())
            || fraction.len() > 4
            || (fraction.is_empty() && unsigned.ends_with('.'))
            || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(invalid());
        }
        Decimal::from_str_exact(text)
            .ok()
            .and_then(|amount| amount.checked_mul(Decimal::from(SCALE)))
            .and_then(|amount| amount.to_i64())
            .map(Money)
            .ok_or_else(|| {
                let mut problem = invalid();
                problem.hint = Some("amount is too large".into());
                problem
            })
    }

    pub fn to_decimal_string(&self) -> String {
        let amount = self.0.unsigned_abs();
        let integer = amount / SCALE as u64;
        let mut fraction = format!("{:04}", amount % SCALE as u64);
        while fraction.len() > 2 && fraction.ends_with('0') {
            fraction.pop();
        }
        let sign = if self.0 < 0 { "-" } else { "" };
        format!("{sign}{integer}.{fraction}")
    }
}

impl TryFrom<String> for Money {
    type Error = Problem;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl Serialize for Money {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_decimal_string())
    }
}

impl JsonSchema for Money {
    fn schema_name() -> Cow<'static, str> {
        "Money".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": MONEY_PATTERN, "x-kind": "money" })
    }
}

const CURRENCY_PATTERN: &str = "^[A-Z]{3}$";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Currency(String);

impl Currency {
    pub fn parse(text: &str) -> Result<Currency, Problem> {
        if text.len() == 3 && text.bytes().all(|byte| byte.is_ascii_uppercase()) {
            return Ok(Currency(text.into()));
        }
        Err(Problem::invalid_value(
            text,
            "Three uppercase ASCII letters",
            "Invalid currency code",
        ))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Currency {
    type Error = Problem;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl JsonSchema for Currency {
    fn schema_name() -> Cow<'static, str> {
        "Currency".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": CURRENCY_PATTERN, "x-kind": "currency" })
    }
}
