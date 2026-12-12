//! Schema-driven validation and normalization of record intake.

use serde_json::{Map, Value, json};

use crate::{
    catalog::{Catalog, FeatureDefinition, keyword, known_values, non_null, schema_type, strings},
    data_dictionary::{self, CodeOrigin, RecordContext},
    date::{PartialDate, Precision},
    dictionary_names::loose,
    id::Id,
    input::{Input, Kind, field_path, problem},
    money::{Currency, Money},
    problem::{Problem, ProblemCode},
    units::{AreaUnit, LengthUnit},
};

#[derive(Debug)]
pub struct Parsed<T> {
    pub value: T,
    pub notes: Vec<Problem>,
}

/// Return schema problems and normalization notes without changing the caller's value.
pub fn validate(kind: Kind, value: &Value, base_path: &str, catalog: &Catalog) -> Vec<Problem> {
    normalize(kind, value, base_path, catalog).1
}

/// Normalize lookups, deserialize the record, and validate typed cross-field rules.
pub fn parse<T: Input>(
    value: &Value,
    base_path: &str,
    catalog: &Catalog,
) -> Result<Parsed<T>, Vec<Problem>> {
    let (value, problems) = normalize(T::KIND, value, base_path, catalog);
    if problems
        .iter()
        .any(|issue| issue.code != ProblemCode::NonStandardValue)
    {
        return Err(problems);
    }
    let record: T = serde_json::from_value(value).map_err(|error| {
        vec![problem(
            ProblemCode::InvalidValue,
            base_path,
            &error.to_string(),
        )]
    })?;
    let mut checks = record.check();
    if checks.is_empty() {
        return Ok(Parsed {
            value: record,
            notes: problems,
        });
    }
    for issue in &mut checks {
        issue.path = field_path(base_path, &issue.path);
    }
    checks.extend(problems);
    Err(checks)
}

fn normalize(
    kind: Kind,
    value: &Value,
    base_path: &str,
    catalog: &Catalog,
) -> (Value, Vec<Problem>) {
    let mut normalized = value.clone();
    let mut walker = Walker {
        kind,
        catalog,
        problems: Vec::new(),
    };
    walker.walk(catalog.schema(kind), &mut normalized, base_path, None);
    (normalized, walker.problems)
}

struct Walker<'a> {
    kind: Kind,
    catalog: &'a Catalog,
    problems: Vec<Problem>,
}

impl Walker<'_> {
    fn walk(
        &mut self,
        schema: &Value,
        value: &mut Value,
        path: &str,
        inherited_lookup: Option<&str>,
    ) {
        if value.is_null() && permits_null(schema) {
            return;
        }
        let lookup = keyword(schema, "x-lookup").as_str().or(inherited_lookup);
        let unit = keyword(schema, "x-unit").as_str();
        let kind = keyword(schema, "x-kind").as_str();
        let day_precision = keyword(schema, "x-day-precision") == true;
        let schema = non_null(schema);
        if let Some(expected) = schema_type(schema)
            && !has_type(value, expected, schema["format"].as_str())
        {
            self.invalid(path, expected, value);
            return;
        }

        if let Some(text) = value.as_str() {
            if let Some(lookup) = lookup {
                let key = self.lookup(lookup, text, path, &strings(&schema["enum"]), None);
                *value = Value::String(key);
                return;
            }
            self.check_string(schema, text, path, kind, unit, day_precision);
        } else if let Some(values) = value.as_array_mut() {
            if let Some(items) = schema.get("items") {
                for (index, item) in values.iter_mut().enumerate() {
                    self.walk(items, item, &format!("{path}[{index}]"), lookup);
                }
            }
        } else if let Some(object) = value.as_object_mut() {
            if let Some(subject) = schema["x-attributes-for"].as_str() {
                self.attributes(subject, object, path);
            } else if let Some(properties) = schema["properties"].as_object() {
                self.object(schema, properties, object, path);
            }
        } else if let Some(number) = value.as_f64() {
            let minimum = schema["minimum"].as_f64();
            let maximum = schema["maximum"].as_f64();
            if minimum.is_some_and(|bound| number < bound)
                || maximum.is_some_and(|bound| number > bound)
            {
                let expected = match (minimum, maximum) {
                    (Some(minimum), Some(maximum)) => format!("from {minimum} to {maximum}"),
                    (Some(minimum), None) => format!("at least {minimum}"),
                    (None, Some(maximum)) => format!("at most {maximum}"),
                    (None, None) => unreachable!(),
                };
                self.invalid(path, &expected, value);
            }
        }
        if let Some(unit) = unit
            && let Some(text) = value.as_str()
        {
            let normalized = unit_key(unit, text);
            let valid = match unit {
                "AreaUnit" => AreaUnit::parse(&normalized).is_ok(),
                "LengthUnit" => LengthUnit::parse(&normalized).is_ok(),
                _ => false,
            };
            if valid {
                *value = Value::String(normalized);
            }
        }
    }

    fn check_string(
        &mut self,
        schema: &Value,
        text: &str,
        path: &str,
        kind: Option<&str>,
        unit: Option<&str>,
        day_precision: bool,
    ) {
        let allowed = strings(&schema["enum"]);
        let enum_text = if let Some(unit) = unit {
            unit_key(unit, text)
        } else {
            text.into()
        };
        if !allowed.is_empty() && !allowed.contains(&enum_text) {
            self.invalid(path, &allowed.join(", "), &json!(text));
            return;
        }
        let parsed = match kind {
            Some("money") => Money::parse(text).map(|_| ()),
            Some("currency") => Currency::parse(text).map(|_| ()),
            Some("partial_date") => PartialDate::parse(text).and_then(|date| {
                if day_precision && date.precision != Precision::Day {
                    Err(Problem::invalid_value(
                        text,
                        "YYYY-MM-DD",
                        "This date requires day precision.",
                    ))
                } else {
                    Ok(())
                }
            }),
            _ if schema["format"] == "uuid" => Id::parse(text).map(|_| ()),
            _ => Ok(()),
        };
        if let Err(mut issue) = parsed {
            issue.path = path.into();
            self.problems.push(issue);
        }
    }

    fn object(
        &mut self,
        schema: &Value,
        fields: &Map<String, Value>,
        values: &mut Map<String, Value>,
        path: &str,
    ) {
        let kind = schema["x-kind"].as_str();
        for (name, value) in values.iter_mut() {
            let path = field_path(path, name);
            if let Some(field) = fields.get(name) {
                self.walk(field, value, &path, None);
            } else {
                self.unknown(path, name, fields);
            }
        }
        for name in strings(&schema["required"]) {
            if !values.contains_key(&name) {
                let unit_required = matches!(
                    (kind, name.as_str()),
                    (Some("area" | "length" | "area_range"), "unit")
                        | (
                            Some("rate" | "range_rate" | "stop_rate" | "basis_amount"),
                            "basis" | "period"
                        )
                        | (Some("gross_rent"), "kind" | "period")
                );
                let mut issue = problem(
                    if unit_required {
                        ProblemCode::UnitRequired
                    } else {
                        ProblemCode::MissingRequired
                    },
                    &field_path(path, &name),
                    "Required field is missing.",
                );
                if unit_required {
                    let field = &fields[&name];
                    issue.expected = Some(match keyword(field, "x-lookup").as_str() {
                        Some(lookup) => lookup_expected(lookup),
                        None => strings(keyword(field, "enum")).join(", "),
                    });
                }
                self.problems.push(issue);
            }
        }
        if kind == Some("feature") {
            self.feature(values, path);
        }
    }

    fn unknown(&mut self, path: String, name: &str, fields: &Map<String, Value>) {
        if let Some(hint) = self.catalog.not_a_fact(name) {
            let mut issue = problem(
                ProblemCode::NotAFact,
                &path,
                "Field contains a rating or opinion.",
            );
            issue.hint = Some(hint.into());
            self.problems.push(issue);
            return;
        }
        let mut issue = problem(
            ProblemCode::UnknownField,
            &path,
            "Field is outside the input schema.",
        );
        issue.hint = match (self.kind, loose(name).as_str()) {
            (_, "propertycondition") => Some(
                "Construction stage goes in construction_status. Condition ratings are outside v1."
                    .into(),
            ),
            (Kind::Lease, "closeprice") => {
                Some("On a lease record the dictionary's ClosePrice is the rent. Use rent.".into())
            }
            (_, "observation") => {
                Some("Use record_observation to record property facts separately.".into())
            }
            _ => {
                let context = match self.kind {
                    Kind::Lease => RecordContext::Lease,
                    Kind::Sale => RecordContext::Sale,
                    _ => RecordContext::Unknown,
                };
                let routes = data_dictionary::resolve_label(name, context);
                routes
                    .routes
                    .into_iter()
                    .find_map(|route| {
                        let (kind, destination) = route.target.split_once('.')?;
                        (kind == self.kind.as_str()).then(|| format!("Use {destination}."))
                    })
                    .or_else(|| {
                        fields
                            .keys()
                            .map(|candidate| (edit_distance(name, candidate), candidate))
                            .min()
                            .filter(|(distance, _)| *distance <= 2)
                            .map(|(_, candidate)| format!("Did you mean {candidate}?"))
                    })
            }
        };
        self.problems.push(issue);
    }

    fn attributes(&mut self, subject: &str, values: &mut Map<String, Value>, path: &str) {
        for (name, value) in values {
            let path = field_path(path, name);
            if let Some(hint) = self.catalog.refused_attribute(name) {
                let mut issue = problem(
                    ProblemCode::NotAFact,
                    &path,
                    "Attribute contains a rating or opinion.",
                );
                issue.hint = Some(hint.into());
                self.problems.push(issue);
            } else if let Some(definition) = self.catalog.attribute(subject, name) {
                let valid = match definition.value_type.as_str() {
                    "text" | "enum" => value.is_string(),
                    "integer" => value.is_i64() || value.is_u64(),
                    "number" | "percent" => value.is_number(),
                    "boolean" => value.is_boolean(),
                    "date" => value
                        .as_str()
                        .is_some_and(|text| PartialDate::parse(text).is_ok()),
                    "money" => value
                        .as_str()
                        .is_some_and(|text| Money::parse(text).is_ok()),
                    "area" => {
                        self.attribute_measure::<crate::units::Area>(value, &path);
                        continue;
                    }
                    "length" => {
                        self.attribute_measure::<crate::units::Length>(value, &path);
                        continue;
                    }
                    _ => false,
                };
                if !valid {
                    self.invalid(&path, &definition.value_type, value);
                } else if !definition.allowed.is_empty()
                    && !value.as_str().is_some_and(|text| {
                        definition.allowed.iter().any(|allowed| allowed == text)
                    })
                {
                    self.invalid(&path, &definition.allowed.join(", "), value);
                }
            } else {
                let mut issue = problem(
                    ProblemCode::UnknownField,
                    &path,
                    "Attribute is unregistered for this subject.",
                );
                issue.hint = Some("Leave it out, or ask the owner to register the field.".into());
                self.problems.push(issue);
            }
        }
    }

    fn attribute_measure<T: schemars::JsonSchema>(&mut self, value: &mut Value, path: &str) {
        let schema = schemars::generate::SchemaSettings::default()
            .with(|settings| settings.inline_subschemas = true)
            .into_generator()
            .into_root_schema_for::<T>()
            .to_value();
        self.walk(&schema, value, path, None);
    }

    fn feature(&mut self, values: &mut Map<String, Value>, path: &str) {
        let Some(category) = values.get_mut("category").filter(|value| value.is_string()) else {
            return;
        };
        let Some(definition) = self.catalog.feature(category.as_str().unwrap()) else {
            self.problems.push(unknown_feature_category(
                self.catalog,
                category,
                &field_path(path, "category"),
            ));
            return;
        };
        *category = Value::String(definition.category.clone());
        if let Some(code) = values.get_mut("code").filter(|value| value.is_string()) {
            *code = Value::String(self.lookup(
                &definition.category,
                code.as_str().unwrap(),
                &field_path(path, "code"),
                &[],
                Some(definition),
            ));
        }
    }

    fn lookup(
        &mut self,
        lookup: &str,
        text: &str,
        path: &str,
        closed: &[String],
        feature: Option<&FeatureDefinition>,
    ) -> String {
        let normalized = match normalize_fact_code(lookup, text, path, self.catalog) {
            Ok(normalized) => normalized,
            Err(issue) => {
                self.problems.push(issue);
                return text.into();
            }
        };
        let key = normalized.key;
        if !closed.is_empty() && !closed.contains(&key) {
            let expected = if normalized.candidates.is_empty() {
                closed.join(", ")
            } else {
                normalized.candidates.join(", ")
            };
            self.invalid(path, &expected, &json!(text));
            if lookup == "StandardStatus" && matches!(key.as_str(), "delete" | "incomplete") {
                self.problems.last_mut().unwrap().hint = Some("Skip this record.".into());
            }
        } else if matches!(normalized.origin, CodeOrigin::Local | CodeOrigin::Ambiguous)
            && !feature.is_some_and(|definition| definition.codes.contains(&key) || key == "none")
        {
            let mut issue = problem(
                ProblemCode::NonStandardValue,
                path,
                "Unrecognized lookup value was retained as a local code.",
            );
            issue.expected = Some(lookup_expected(lookup));
            issue.received = Some(json!(text));
            self.problems.push(issue);
        }
        key
    }

    fn invalid(&mut self, path: &str, expected: &str, received: &Value) {
        self.problems.push(invalid(path, expected, received));
    }
}

fn invalid(path: &str, expected: &str, received: &Value) -> Problem {
    let mut issue = problem(
        ProblemCode::InvalidValue,
        path,
        "Value does not match the input schema.",
    );
    issue.expected = Some(expected.into());
    issue.received = Some(received.clone());
    issue
}

pub(crate) fn unknown_feature_category(catalog: &Catalog, value: &Value, path: &str) -> Problem {
    let categories = catalog
        .features()
        .iter()
        .map(|feature| feature.category.as_str())
        .collect::<Vec<_>>();
    invalid(path, &categories.join(", "), value)
}

pub(crate) fn normalize_fact_code(
    lookup: &str,
    text: &str,
    path: &str,
    catalog: &Catalog,
) -> Result<data_dictionary::Code, Problem> {
    let normalized = data_dictionary::normalize_code(lookup, text);
    if data_dictionary::refused_value(lookup, &normalized.key) {
        let mut issue = problem(
            ProblemCode::NotAFact,
            path,
            "Lookup value contains a rating or opinion.",
        );
        issue.received = Some(json!(text));
        issue.hint = Some(
            catalog
                .not_a_fact(lookup)
                .unwrap_or("Ratings and opinions are outside v1; leave this out.")
                .into(),
        );
        Err(issue)
    } else {
        Ok(normalized)
    }
}

fn lookup_expected(lookup: &str) -> String {
    known_values(lookup)
        .into_iter()
        .map(|value| value.value)
        .collect::<Vec<_>>()
        .join(", ")
}

fn unit_key(unit: &str, text: &str) -> String {
    let lookup = if unit == "LengthUnit" {
        "FrontageLengthUnit"
    } else {
        "LotSizeUnits"
    };
    data_dictionary::normalize_code(lookup, text).key
}

fn permits_null(schema: &Value) -> bool {
    schema["type"] == "null"
        || schema["type"]
            .as_array()
            .is_some_and(|types| types.contains(&json!("null")))
        || schema["anyOf"]
            .as_array()
            .is_some_and(|variants| variants.iter().any(permits_null))
        || (schema_type(schema).is_none()
            && schema.get("anyOf").is_none()
            && schema.get("properties").is_none())
}

fn has_type(value: &Value, expected: &str, format: Option<&str>) -> bool {
    match expected {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" if format == Some("int32") => value
            .as_i64()
            .is_some_and(|number| i32::try_from(number).is_ok()),
        "integer" if format == Some("int64") => value.is_i64(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => true,
    }
}

fn edit_distance(left: &str, right: &str) -> usize {
    let mut previous: Vec<_> = (0..=right.chars().count()).collect();
    let mut next = previous.clone();
    for (left_index, left_char) in left.chars().enumerate() {
        next[0] = left_index + 1;
        for (right_index, right_char) in right.chars().enumerate() {
            next[right_index + 1] = (next[right_index] + 1)
                .min(previous[right_index + 1] + 1)
                .min(previous[right_index] + usize::from(left_char != right_char));
        }
        std::mem::swap(&mut previous, &mut next);
    }
    previous[right.chars().count()]
}
