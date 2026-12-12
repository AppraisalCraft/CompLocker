#[path = "../../crates/complocker-core/src/dictionary_names.rs"]
mod dictionary_names;

use dictionary_names::{loose, snake};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs,
    path::Path,
    process::{Command, ExitCode},
};

const COMMIT: &str = "34687f05059ca8a19134f83b5285fe2123fc95ad";
const SHA256: &str = "ff2ba0eea7c1812edec5f360afb643b4a8dfcfcf9c3b6ca2c0fbf675df2b2559";
const LOOKUP_NAMESPACE: &str = "org.reso.metadata.enums.";
const STANDARD_NAME: &str = "RESO.OData.Metadata.StandardName";
const SYNONYMS: &str = "RESO.OData.Metadata.Synonyms";

#[derive(Deserialize)]
struct Upstream {
    fields: Vec<UpstreamField>,
    lookups: Vec<UpstreamValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpstreamField {
    resource_name: String,
    field_name: String,
    #[serde(rename = "type")]
    field_type: String,
    annotations: Vec<Annotation>,
    synonyms: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpstreamValue {
    lookup_name: String,
    lookup_value: String,
    annotations: Vec<Annotation>,
}

#[derive(Deserialize)]
struct Annotation {
    term: String,
    value: String,
}

#[derive(Deserialize)]
struct Routing {
    route: Vec<FieldReference>,
    not_a_fact: Vec<FieldReference>,
    not_stored: Vec<FieldReference>,
    excluded_value: Vec<ValueReference>,
    refused_value: Vec<ValueReference>,
}

#[derive(Deserialize)]
struct FieldReference {
    data_dictionary_field: String,
    #[serde(default = "property")]
    resource: String,
}

fn property() -> String {
    "Property".into()
}

#[derive(Deserialize)]
struct ValueReference {
    lookup: String,
    key: String,
}

#[derive(Serialize)]
struct Header {
    source_url: String,
    commit: &'static str,
    sha256: &'static str,
}

#[derive(Serialize)]
struct Subset {
    header: Header,
    fields: Vec<Field>,
    lookups: BTreeMap<String, Lookup>,
}

#[derive(Serialize)]
struct Field {
    resource: String,
    name: String,
    snake_name: String,
    #[serde(rename = "type")]
    field_type: String,
    display_name: String,
    synonyms: Vec<String>,
    lookup: Option<String>,
}

#[derive(Serialize)]
struct Lookup {
    values: Vec<Value>,
    ambiguous_synonyms: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Serialize)]
struct Value {
    key: String,
    snake_key: String,
    display_name: String,
    synonyms: Vec<String>,
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let result = match arguments.as_slice() {
        [command] if command == "gen-standards" => generate(),
        _ => Err("usage: cargo xtask gen-standards".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::FAILURE
        }
    }
}

fn generate() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let registry = root.join("registry/standards/data_dictionary");
    let cache = root.join("target/standards");
    fs::create_dir_all(&cache)?;
    let source = cache.join("dd-2.1.json");
    let source_url = format!(
        "https://raw.githubusercontent.com/RESOStandards/transport/{COMMIT}/references/dd/json/dd-2.1.json"
    );
    let bytes = match fs::read(&source) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let download = cache.join(format!("dd-2.1.{}.download", std::process::id()));
            let result = (|| -> Result<Vec<u8>, Box<dyn Error>> {
                let status = Command::new("curl")
                    .args([
                        "--fail",
                        "--silent",
                        "--show-error",
                        "--location",
                        "--retry",
                        "2",
                        "--connect-timeout",
                        "15",
                        "--max-time",
                        "180",
                    ])
                    .arg(&source_url)
                    .arg("--output")
                    .arg(&download)
                    .status()?;
                if !status.success() {
                    return Err(format!("fetching {source_url} failed ({status})").into());
                }
                let bytes = fs::read(&download)?;
                verify_source(&bytes)?;
                fs::rename(&download, &source)?;
                Ok(bytes)
            })();
            if result.is_err() {
                let _ = fs::remove_file(&download);
            }
            result?
        }
        Err(error) => return Err(error.into()),
    };
    verify_source(&bytes)?;

    let upstream: Upstream = serde_json::from_slice(&bytes)?;
    let routing: Routing = toml::from_str(&fs::read_to_string(registry.join("routing.toml"))?)?;
    let requested_fields: BTreeSet<_> = routing
        .route
        .into_iter()
        .chain(routing.not_a_fact)
        .chain(routing.not_stored)
        .map(|field| (field.resource, field.data_dictionary_field))
        .collect();

    let mut all_lookup_values = BTreeMap::<String, Vec<Value>>::new();
    let mut lookup_keys = BTreeSet::new();
    for value in upstream.lookups {
        let lookup = lookup_name(&value.lookup_name)
            .ok_or_else(|| format!("unexpected lookup name {}", value.lookup_name))?;
        let snake_key = snake(&value.lookup_value);
        insert_unique(&mut lookup_keys, lookup, &snake_key)?;
        let display_name = display_name(&value.annotations)?.to_owned();
        let aliases = synonyms(annotation(&value.annotations, SYNONYMS));
        all_lookup_values
            .entry(lookup.to_owned())
            .or_default()
            .push(Value {
                key: value.lookup_value,
                snake_key,
                display_name,
                synonyms: aliases,
            });
    }

    let mut all_field_keys = BTreeSet::new();
    let mut all_fields = BTreeMap::new();
    for field in upstream.fields {
        let snake_name = snake(&field.field_name);
        insert_unique(&mut all_field_keys, &field.resource_name, &snake_name)?;
        let identity = (field.resource_name.clone(), field.field_name.clone());
        if requested_fields.contains(&identity) {
            let lookup = lookup_name(&field.field_type)
                .filter(|name| all_lookup_values.contains_key(*name))
                .map(str::to_owned);
            let display_name = display_name(&field.annotations)?.to_owned();
            all_fields.insert(
                identity,
                Field {
                    resource: field.resource_name,
                    name: field.field_name,
                    snake_name,
                    field_type: field.field_type,
                    display_name,
                    synonyms: synonyms(field.synonyms.as_deref()),
                    lookup,
                },
            );
        }
    }

    let mut fields = Vec::new();
    let mut requested_lookups = BTreeSet::new();
    for identity in requested_fields {
        let field = all_fields
            .remove(&identity)
            .ok_or_else(|| format!("unknown dictionary field {}.{}", identity.0, identity.1))?;
        requested_lookups.extend(field.lookup.iter().cloned());
        fields.push(field);
    }

    for rule in routing
        .excluded_value
        .into_iter()
        .chain(routing.refused_value)
    {
        if !all_lookup_values
            .get(&rule.lookup)
            .is_some_and(|values| values.iter().any(|value| value.snake_key == rule.key))
        {
            return Err(format!("unknown dictionary value {}.{}", rule.lookup, rule.key).into());
        }
        requested_lookups.insert(rule.lookup);
    }

    let lookups = requested_lookups
        .into_iter()
        .map(|name| {
            let mut values = all_lookup_values.remove(&name).expect("validated lookup");
            values.sort_unstable_by(|left, right| left.snake_key.cmp(&right.snake_key));
            let ambiguous_synonyms = ambiguous_synonyms(&values);
            (
                name,
                Lookup {
                    values,
                    ambiguous_synonyms,
                },
            )
        })
        .collect();

    let field_count = fields.len();
    let subset = Subset {
        header: Header {
            source_url,
            commit: COMMIT,
            sha256: SHA256,
        },
        fields,
        lookups,
    };
    let mut encoded = serde_json::to_vec_pretty(&subset)?;
    encoded.push(b'\n');
    let output = registry.join("data-dictionary-2.1-subset.json");
    let temporary = cache.join(format!("subset.{}.json", std::process::id()));
    fs::write(&temporary, encoded)?;
    fs::rename(temporary, output)?;
    println!(
        "Generated {field_count} fields and {} lookups",
        subset.lookups.len()
    );
    Ok(())
}

fn verify_source(bytes: &[u8]) -> Result<(), Box<dyn Error>> {
    let actual: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != SHA256 {
        return Err(format!(
            "SECURITY: dictionary SHA-256 mismatch: expected {SHA256}, got {actual}"
        )
        .into());
    }
    Ok(())
}

fn lookup_name(field_type: &str) -> Option<&str> {
    field_type
        .strip_prefix("Collection(")
        .and_then(|item| item.strip_suffix(')'))
        .unwrap_or(field_type)
        .strip_prefix(LOOKUP_NAMESPACE)
}

fn insert_unique(
    keys: &mut BTreeSet<(String, String)>,
    scope: &str,
    snake_key: &str,
) -> Result<(), Box<dyn Error>> {
    if !keys.insert((scope.to_owned(), snake_key.to_owned())) {
        return Err(format!("dictionary snake_case collision: {scope}.{snake_key}").into());
    }
    Ok(())
}

fn display_name(annotations: &[Annotation]) -> Result<&str, Box<dyn Error>> {
    annotation(annotations, STANDARD_NAME).ok_or_else(|| "missing dictionary display name".into())
}

fn annotation<'a>(annotations: &'a [Annotation], term: &str) -> Option<&'a str> {
    annotations
        .iter()
        .find(|annotation| annotation.term == term)
        .map(|annotation| annotation.value.as_str())
}

fn synonyms(text: Option<&str>) -> Vec<String> {
    let mut aliases: Vec<_> = text
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_owned)
        .collect();
    aliases.sort_unstable();
    aliases.dedup();
    aliases
}

fn ambiguous_synonyms(values: &[Value]) -> BTreeMap<String, BTreeSet<String>> {
    let mut claims = BTreeMap::<String, (BTreeSet<String>, BTreeSet<String>)>::new();
    for value in values {
        for alias in &value.synonyms {
            let (spellings, candidates) = claims.entry(loose(alias)).or_default();
            spellings.insert(alias.clone());
            candidates.insert(value.snake_key.clone());
        }
    }
    claims
        .into_values()
        .filter(|(_, candidates)| candidates.len() > 1)
        .flat_map(|(spellings, candidates)| {
            spellings
                .into_iter()
                .map(move |spelling| (spelling, candidates.clone()))
        })
        .collect()
}
