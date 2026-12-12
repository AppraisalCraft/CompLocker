use std::borrow::Cow;

use jiff::civil::{Date, date};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize, Serializer};

use crate::{problem::Problem, vocabulary::vocabulary};

const DATE_PATTERN: &str = r"^[0-9]{4}(-[0-9]{2}(-[0-9]{2})?|-Q[1-4])?$";

vocabulary!(Precision {
    Day = "day",
    Month = "month",
    Quarter = "quarter",
    Year = "year",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct PartialDate {
    pub start: Date,
    pub precision: Precision,
}

impl PartialDate {
    pub fn parse(text: &str) -> Result<PartialDate, Problem> {
        fn parse_parts(text: &str) -> Option<PartialDate> {
            let (year, tail) = text.split_at_checked(4)?;
            if !year.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let year = year.parse().ok()?;
            let (month, day, precision) = match tail.as_bytes() {
                [] => (1, 1, Precision::Year),
                [b'-', b'Q', quarter @ b'1'..=b'4'] => {
                    (3 * (quarter - b'1') as i8 + 1, 1, Precision::Quarter)
                }
                [b'-', month_first @ b'0'..=b'9', month_second @ b'0'..=b'9'] => {
                    (two_digits(*month_first, *month_second), 1, Precision::Month)
                }
                [
                    b'-',
                    month_first @ b'0'..=b'9',
                    month_second @ b'0'..=b'9',
                    b'-',
                    day_first @ b'0'..=b'9',
                    day_second @ b'0'..=b'9',
                ] => (
                    two_digits(*month_first, *month_second),
                    two_digits(*day_first, *day_second),
                    Precision::Day,
                ),
                _ => return None,
            };
            Some(PartialDate {
                start: Date::new(year, month, day).ok()?,
                precision,
            })
        }

        parse_parts(text).ok_or_else(|| {
            Problem::invalid_value(
                text,
                "YYYY-MM-DD, YYYY-MM, YYYY-Qn or YYYY",
                "Invalid partial date",
            )
        })
    }

    pub fn interval(&self) -> (Date, Date) {
        let end = match self.precision {
            Precision::Day => self.start,
            Precision::Month => self.start.last_of_month(),
            Precision::Quarter => date(self.start.year(), self.quarter() * 3, 1).last_of_month(),
            Precision::Year => date(self.start.year(), 12, 31),
        };
        (self.start, end)
    }

    pub fn to_wire(&self) -> String {
        let year = self.start.year();
        let month = self.start.month();
        match self.precision {
            Precision::Day => self.start.to_string(),
            Precision::Month => format!("{year:04}-{month:02}"),
            Precision::Quarter => format!("{year:04}-Q{}", self.quarter()),
            Precision::Year => format!("{year:04}"),
        }
    }

    fn quarter(&self) -> i8 {
        (self.start.month() - 1) / 3 + 1
    }
}

fn two_digits(first: u8, second: u8) -> i8 {
    ((first - b'0') * 10 + (second - b'0')) as i8
}

impl TryFrom<String> for PartialDate {
    type Error = Problem;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl Serialize for PartialDate {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_wire())
    }
}

impl JsonSchema for PartialDate {
    fn schema_name() -> Cow<'static, str> {
        "PartialDate".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": DATE_PATTERN, "x-kind": "partial_date" })
    }
}
