use std::{collections::BTreeMap, sync::LazyLock};

use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    data_dictionary::{self, Fit},
    dictionary_names::loose,
    input::*,
    problem::{Problem, ProblemCode},
};

pub use crate::data_dictionary::LookupValue;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FieldDocumentation {
    pub path: String,
    pub label: String,
    pub description: String,
    pub type_name: String,
    pub unit: Option<String>,
    pub allowed: Vec<String>,
    pub example: Value,
    pub required: bool,
    pub source_labels: Vec<String>,
    pub data_dictionary_field: Option<String>,
    pub fit: Option<String>,
    pub lookup: Option<String>,
    pub values: Vec<LookupValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AttributeDefinition {
    pub applies_to: String,
    pub key: String,
    pub value_type: String,
    #[serde(default)]
    pub allowed: Vec<String>,
    pub description: String,
    pub example: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FeatureDefinition {
    pub subject: String,
    pub category: String,
    pub description: String,
    pub codes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Catalog {
    schemas: BTreeMap<Kind, Value>,
    attributes: Vec<AttributeDefinition>,
    features: Vec<FeatureDefinition>,
    refused: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Refusal {
    name: String,
    hint: String,
}

#[derive(Deserialize)]
struct Registry {
    not_a_fact: Vec<Refusal>,
    attribute: Vec<AttributeDefinition>,
    feature: Vec<FeatureDefinition>,
}

const REGISTRY: &str = include_str!("../../../registry/catalog.toml");

static BUILTIN: LazyLock<Catalog> = LazyLock::new(|| {
    let Registry {
        not_a_fact,
        attribute,
        mut feature,
    } = toml::from_str(REGISTRY).expect("built-in attribute and feature definitions are valid");
    for route in data_dictionary::routes_for_target("observation.features[]") {
        if route.transform != "lookups" {
            continue;
        }
        let lookup = route.data_dictionary_field;
        let category = data_dictionary::snake(lookup);
        feature.push(FeatureDefinition {
            subject: "property".into(),
            description: format!(
                "Reported {} for the observed subject.",
                category.replace('_', " ")
            ),
            category,
            codes: known_values(lookup)
                .into_iter()
                .map(|value| value.value)
                .collect(),
        });
    }

    let schemas = BTreeMap::from([
        record_schema::<NewDocument>(),
        record_schema::<PropertyInput>(),
        record_schema::<ObservationInput>(),
        record_schema::<NewSale>(),
        record_schema::<NewLease>(),
        record_schema::<NewListing>(),
        record_schema::<NewRentObservation>(),
        record_schema::<NewOperatingStatement>(),
        record_schema::<NewTransfer>(),
        record_schema::<NewAssessment>(),
    ]);
    Catalog {
        schemas,
        attributes: attribute,
        features: feature,
        refused: not_a_fact
            .into_iter()
            .map(|entry| (loose(&entry.name), entry.hint))
            .collect(),
    }
});

impl Catalog {
    pub fn builtin() -> &'static Catalog {
        &BUILTIN
    }

    pub fn schema(&self, kind: Kind) -> &Value {
        &self.schemas[&kind]
    }

    pub fn fields(&self, kind: Kind) -> Vec<FieldDocumentation> {
        let mut fields = Vec::new();
        collect_fields(self.schema(kind), kind, "", &mut fields);
        fields
    }

    pub fn example(&self, kind: Kind) -> Value {
        self.schema(kind)["examples"][0].clone()
    }

    pub fn attribute(&self, applies_to: &str, key: &str) -> Option<&AttributeDefinition> {
        self.attributes
            .iter()
            .find(|definition| definition.applies_to == applies_to && definition.key == key)
    }

    pub fn attributes(&self) -> &[AttributeDefinition] {
        &self.attributes
    }

    pub fn features(&self) -> &[FeatureDefinition] {
        &self.features
    }

    pub(crate) fn feature(&self, category: &str) -> Option<&FeatureDefinition> {
        let key = loose(category);
        self.features
            .iter()
            .find(|feature| loose(&feature.category) == key)
    }

    pub fn not_a_fact(&self, name: &str) -> Option<&str> {
        self.refused
            .get(&loose(name))
            .map(String::as_str)
            .or_else(|| {
                data_dictionary::resolve_label(name, data_dictionary::RecordContext::Unknown)
                    .not_a_fact
            })
    }

    pub(crate) fn refused_attribute(&self, key: &str) -> Option<&str> {
        self.not_a_fact(key).or_else(|| {
            key.rsplit('.')
                .next()
                .and_then(|last| self.not_a_fact(last))
        })
    }

    pub fn with_attributes(
        &self,
        definitions: Vec<AttributeDefinition>,
    ) -> Result<Catalog, Problem> {
        let mut catalog = self.clone();
        for definition in definitions {
            if let Some(hint) = self.refused_attribute(&definition.key) {
                let mut problem = problem(
                    ProblemCode::NotAFact,
                    "key",
                    "Attribute name is outside the facts-only catalog.",
                );
                problem.received = Some(json!(definition.key));
                problem.hint = Some(hint.into());
                return Err(problem);
            }
            if catalog
                .attribute(&definition.applies_to, &definition.key)
                .is_some()
            {
                let mut problem = problem(
                    ProblemCode::InvalidValue,
                    "key",
                    "An attribute with this name is already registered for the subject.",
                );
                problem.received = Some(json!(definition.key));
                return Err(problem);
            }
            catalog.attributes.push(definition);
        }
        Ok(catalog)
    }
}

fn record_schema<T: Input>() -> (Kind, Value) {
    let mut schema = schema_for::<T>();
    let example = serde_json::to_value(T::example()).expect("input example is serializable");
    add_examples(&mut schema, &example);
    (T::KIND, schema)
}

fn schema_for<T: JsonSchema>() -> Value {
    SchemaSettings::draft2020_12()
        .with(|settings| settings.inline_subschemas = true)
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

pub(crate) fn schema_example<T: JsonSchema>() -> Value {
    let mut example = sample(&schema_for::<T>());
    // Keep write options in field documentation. A complete example describes
    // a new record, without client bookkeeping or duplicate handling.
    if let Some(fields) = example.as_object_mut() {
        for option in [
            "reuse",
            "distinct",
            "client_reference",
            "on_duplicate",
            "reset_review",
        ] {
            fields.remove(option);
        }
    }
    example
}

fn add_examples(schema: &mut Value, example: &Value) {
    if let Some(children) = schema.get_mut("anyOf").and_then(Value::as_array_mut) {
        for child in children {
            add_examples(child, example);
        }
    }
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        for (name, field) in properties {
            add_examples(field, example.get(name).unwrap_or(&Value::Null));
        }
    }
    if let Some(items) = schema.get_mut("items") {
        add_examples(items, example.get(0).unwrap_or(&Value::Null));
    }
    // Object and array examples must satisfy cross-field rules. Keep the schema's
    // individual field examples, even where the record needs mutually exclusive fields.
    let sample = if (example.is_array() && keyword(schema, "items").is_object())
        || (example.is_object() && keyword(schema, "properties").is_object())
    {
        example.clone()
    } else if schema.get("examples").is_none() {
        sample(schema)
    } else {
        return;
    };
    if !sample.is_null()
        && let Some(node) = schema.as_object_mut()
    {
        node.insert("examples".into(), json!([sample]));
    }
}

fn sample(schema: &Value) -> Value {
    if let Some(value) = schema
        .get("examples")
        .and_then(Value::as_array)
        .and_then(|values| values.first())
    {
        return value.clone();
    }
    let schema = non_null(schema);
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        return Value::Object(
            properties
                .iter()
                .map(|(name, field)| (name.clone(), sample(field)))
                .collect(),
        );
    }
    if let Some(items) = schema.get("items") {
        return json!([sample(items)]);
    }
    Value::Null
}

pub(crate) fn non_null(schema: &Value) -> &Value {
    schema
        .get("anyOf")
        .and_then(Value::as_array)
        .and_then(|variants| variants.iter().find(|variant| variant["type"] != "null"))
        .unwrap_or(schema)
}

pub(crate) fn keyword<'a>(schema: &'a Value, name: &str) -> &'a Value {
    schema.get(name).unwrap_or_else(|| &non_null(schema)[name])
}

pub(crate) fn strings(values: &Value) -> Vec<String> {
    values
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

pub(crate) fn known_values(lookup: &str) -> Vec<LookupValue> {
    data_dictionary::lookup_values(lookup)
        .into_iter()
        .filter(|value| !data_dictionary::refused_value(lookup, &value.value))
        .collect()
}

fn collect_fields(schema: &Value, kind: Kind, parent: &str, fields: &mut Vec<FieldDocumentation>) {
    let Some(properties) = keyword(schema, "properties").as_object() else {
        return;
    };
    let required = strings(keyword(schema, "required"));
    for (name, field) in properties {
        let mut path = field_path(parent, name);
        let body = non_null(field);
        let items = body.get("items");
        let nested = match items {
            Some(items) if keyword(items, "properties").is_object() => {
                path.push_str("[]");
                items
            }
            _ => body,
        };
        let lookup = keyword(field, "x-lookup").as_str().map(str::to_owned);
        let values = lookup.as_deref().map(known_values).unwrap_or_default();
        let target = format!("{kind}.{path}");
        let route = data_dictionary::routes_for_target(&target).first().copied();
        let allowed = if values.is_empty() {
            strings(keyword(field, "enum"))
        } else {
            values.iter().map(|value| value.value.to_owned()).collect()
        };
        let source_labels = strings(keyword(field, "x-source-labels"));
        let type_name = keyword(field, "x-kind")
            .as_str()
            .or_else(|| schema_type(body))
            .unwrap_or("json")
            .to_owned();
        fields.push(FieldDocumentation {
            path: path.clone(),
            label: source_labels
                .first()
                .cloned()
                .unwrap_or_else(|| name.replace('_', " ")),
            description: keyword(field, "description")
                .as_str()
                .unwrap_or_default()
                .into(),
            type_name,
            unit: field_unit(name, body),
            allowed,
            example: sample(field),
            required: required.contains(name),
            source_labels,
            data_dictionary_field: route.map(|route| route.data_dictionary_field.into()),
            fit: route.map(|route| fit_name(route.fit).into()),
            lookup,
            values,
        });
        collect_fields(nested, kind, &path, fields);
    }
}

pub(crate) fn schema_type(schema: &Value) -> Option<&str> {
    schema["type"].as_str().or_else(|| {
        schema["type"]
            .as_array()?
            .iter()
            .find_map(|value| value.as_str().filter(|kind| *kind != "null"))
    })
}

fn field_unit(field: &str, schema: &Value) -> Option<String> {
    match schema["x-kind"].as_str() {
        Some("area" | "area_range") => Some("area".into()),
        Some("length") => Some("length".into()),
        _ if field.ends_with("_percent") => Some("percentage points".into()),
        _ if field.ends_with("_months") => Some("months".into()),
        _ => None,
    }
}

fn fit_name(fit: Fit) -> &'static str {
    match fit {
        Fit::Exact => "exact",
        Fit::Renamed => "renamed",
        Fit::UnitConverted => "unit_converted",
        Fit::LookupMapped => "lookup_mapped",
        Fit::Lossy => "lossy",
    }
}
