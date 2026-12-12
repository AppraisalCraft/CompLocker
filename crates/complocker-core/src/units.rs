use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_json::json;

use crate::vocabulary::vocabulary;

vocabulary!(AreaUnit {
    SquareFeet = "square_feet",
    SquareMeters = "square_meters",
    Acres = "acres",
    Hectares = "hectares",
});

vocabulary!(LengthUnit {
    Feet = "feet",
    Meters = "meters",
    Yards = "yards",
});

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    #[serde(deserialize_with = "non_negative")]
    pub value: f64,
    pub unit: AreaUnit,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Length {
    #[serde(deserialize_with = "non_negative")]
    pub value: f64,
    pub unit: LengthUnit,
}

fn non_negative<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(D::Error::custom(
            "expected a finite, non-negative measurement",
        ))
    }
}

fn measurement_schema(unit: Schema, kind: &str) -> Schema {
    let mut unit = unit.to_value();
    let (unit_kind, example, value) = if kind == "area" {
        ("AreaUnit", "square_feet", 1850.0)
    } else {
        ("LengthUnit", "feet", 24.0)
    };
    unit["description"] = json!("Measurement unit reported alongside the value.");
    unit["examples"] = json!([example]);
    unit["x-unit"] = json!(unit_kind);
    unit["x-source-labels"] = json!(["Measurement Units"]);
    json_schema!({
        "type": "object",
        "properties": {
            "value": {
                "type": "number", "minimum": 0.0,
                "description": "Numeric measurement reported by the source.",
                "examples": [value], "x-source-labels": ["Measurement"]
            },
            "unit": unit
        },
        "required": ["value", "unit"],
        "additionalProperties": false,
        "x-kind": kind
    })
}

impl JsonSchema for Area {
    fn schema_name() -> Cow<'static, str> {
        "Area".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        measurement_schema(generator.subschema_for::<AreaUnit>(), "area")
    }
}

impl JsonSchema for Length {
    fn schema_name() -> Cow<'static, str> {
        "Length".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        measurement_schema(generator.subschema_for::<LengthUnit>(), "length")
    }
}

fn square_meter_factor(unit: AreaUnit) -> f64 {
    match unit {
        AreaUnit::SquareFeet => 0.09290304,
        AreaUnit::SquareMeters => 1.0,
        AreaUnit::Acres => 4046.8564224,
        AreaUnit::Hectares => 10_000.0,
    }
}

fn meter_factor(unit: LengthUnit) -> f64 {
    match unit {
        LengthUnit::Feet => 0.3048,
        LengthUnit::Meters => 1.0,
        LengthUnit::Yards => 0.9144,
    }
}

pub fn to_square_meters(value: f64, unit: AreaUnit) -> f64 {
    value * square_meter_factor(unit)
}

pub fn from_square_meters(square_meters: f64, unit: AreaUnit) -> f64 {
    square_meters / square_meter_factor(unit)
}

pub fn to_meters(value: f64, unit: LengthUnit) -> f64 {
    value * meter_factor(unit)
}

pub fn from_meters(meters: f64, unit: LengthUnit) -> f64 {
    meters / meter_factor(unit)
}
