//! Runs the shared geographic search fixtures in `fixtures/geography/`. The format is
//! described in that directory's README. Each scenario runs against a fresh in-memory
//! locker, and every failing case is reported with its file and index.

#[allow(dead_code)] // Only `caller` is used here.
mod support;

use complocker::{Dispatcher, Locker, ToolReply};
use complocker_core::matching::haversine_meters;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

const REFERENCE_PREFIX: &str = "$ref:";

/// A setup step must write: a dry run, a skipped duplicate or a rejected batch item
/// fails the scenario even though the reply is not an error.
const SUCCESSFUL_WRITE_STATUSES: [&str; 3] = ["created", "updated", "deleted"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scenario {
    description: String,
    setup: Vec<SetupStep>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetupStep {
    tool: String,
    arguments: Value,
    #[serde(default)]
    bind: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    tool: String,
    arguments: Value,
    expect: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expectation {
    property_ids: Option<Vec<String>>,
    record_ids: Option<Vec<String>>,
    #[serde(default)]
    ordered: bool,
    excluded_without_location: Option<u64>,
    distance_meters: Option<BTreeMap<String, u64>>,
    boundary: Option<Value>,
    problem: Option<ExpectedProblem>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpectedProblem {
    code: String,
    path: String,
}

#[test]
fn shared_geographic_fixtures_pass() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/geography");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{}: {error}", directory.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no fixtures in {}", directory.display());
    let mut failures = vec![];
    let mut case_count = 0;
    for file in &files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(file).unwrap();
        match serde_json::from_str::<Scenario>(&text) {
            Ok(scenario) => {
                case_count += scenario.cases.len();
                failures.extend(
                    run_scenario(&scenario)
                        .into_iter()
                        .map(|failure| format!("{name}: {failure}")),
                );
            }
            Err(error) => failures.push(format!("{name}: unreadable scenario: {error}")),
        }
    }
    println!("{} scenarios, {case_count} cases", files.len());
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Ids and the points they stand at, for checking the radius margins of spec §5.6.
#[derive(Default)]
struct Locations {
    points: HashMap<String, (f64, f64)>,
}

impl Locations {
    fn record_step(&mut self, tool: &str, arguments: &Value, reply: &Value) {
        if tool == "upsert_property" {
            if let (Some(latitude), Some(longitude), Some(id)) = (
                arguments["latitude"].as_f64(),
                arguments["longitude"].as_f64(),
                reply["property_id"].as_str(),
            ) {
                self.points.insert(id.into(), (latitude, longitude));
            }
        } else if let (Some(inputs), Some(results)) =
            (arguments["records"].as_array(), reply["results"].as_array())
        {
            for (input, result) in inputs.iter().zip(results) {
                let point = input["property_id"]
                    .as_str()
                    .and_then(|property| self.points.get(property).copied());
                if let (Some(point), Some(id)) = (point, result["id"].as_str()) {
                    self.points.insert(id.into(), point);
                }
            }
        }
    }

    /// Fixture defects against spec §5.6: a point within a meter of the radius edge,
    /// or an expected distance that is not the rounded distance or is near a half.
    fn radius_margin_failures(&self, arguments: &Value, expectation: &Expectation) -> Vec<String> {
        let near = &arguments["near"];
        let (Some(latitude), Some(longitude), Some(radius)) = (
            near["latitude"].as_f64(),
            near["longitude"].as_f64(),
            near["radius_meters"].as_f64(),
        ) else {
            return vec![];
        };
        let distance = |point: &(f64, f64)| haversine_meters(latitude, longitude, point.0, point.1);
        let mut failures = vec![];
        for (id, point) in &self.points {
            let meters = distance(point);
            if (meters - radius).abs() < 1.0 && !(radius == 0.0 && meters == 0.0) {
                failures.push(format!(
                    "{id} is {meters} m away, within a meter of {radius}"
                ));
            }
        }
        for (id, expected) in expectation.distance_meters.iter().flatten() {
            let Some(point) = self.points.get(id) else {
                failures.push(format!("no known point for distance of {id}"));
                continue;
            };
            let meters = distance(point);
            if meters.round() != *expected as f64 || (meters.fract() - 0.5).abs() < 0.1 {
                failures.push(format!("{id} is {meters} m away, expected {expected}"));
            }
        }
        failures
    }
}

fn run_scenario(scenario: &Scenario) -> Vec<String> {
    if scenario.description.trim().is_empty() {
        return vec!["empty description".into()];
    }
    if scenario.cases.is_empty() {
        return vec!["no cases".into()];
    }
    let mut dispatcher = Dispatcher::new(Locker::open_in_memory().unwrap());
    let mut labels = HashMap::new();
    let mut locations = Locations::default();
    for (index, step) in scenario.setup.iter().enumerate() {
        let outcome = resolve(&step.arguments, &labels).and_then(|arguments| {
            let reply = dispatcher.call(&support::caller(), &step.tool, &arguments);
            let statuses = std::iter::once(&reply.body["status"]).chain(
                reply.body["results"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|result| &result["status"]),
            );
            let wrote = |status: &Value| {
                status.is_null()
                    || status
                        .as_str()
                        .is_some_and(|status| SUCCESSFUL_WRITE_STATUSES.contains(&status))
            };
            if reply.is_error || !statuses.into_iter().all(wrote) {
                return Err(format!("{} failed: {}", step.tool, reply.body));
            }
            locations.record_step(&step.tool, &arguments, &reply.body);
            for (label, pointer) in &step.bind {
                let value = reply
                    .body
                    .pointer(pointer)
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("no string at {pointer} in {}", reply.body))?;
                if labels.insert(label.clone(), value.to_owned()).is_some() {
                    return Err(format!("label {label} bound twice"));
                }
            }
            Ok(())
        });
        if let Err(failure) = outcome {
            return vec![format!("setup {index}: {failure}")];
        }
    }
    let mut failures = vec![];
    for (index, case) in scenario.cases.iter().enumerate() {
        let outcome = resolve(&case.arguments, &labels).and_then(|arguments| {
            let expect = resolve(&case.expect, &labels)?;
            let expectation: Expectation =
                serde_json::from_value(expect).map_err(|error| format!("bad expect: {error}"))?;
            let margins = locations.radius_margin_failures(&arguments, &expectation);
            if !margins.is_empty() {
                return Err(format!("radius margins: {}", margins.join("; ")));
            }
            let reply = dispatcher.call(&support::caller(), &case.tool, &arguments);
            check(&reply, &expectation)
        });
        if let Err(failure) = outcome {
            failures.push(format!("case {index} ({}): {failure}", case.tool));
        }
    }
    failures
}

/// Replaces every `"$ref:<label>"` string and object key with the bound value.
fn resolve(value: &Value, labels: &HashMap<String, String>) -> Result<Value, String> {
    let substitute = |text: &str| match text.strip_prefix(REFERENCE_PREFIX) {
        Some(label) => labels
            .get(label)
            .cloned()
            .ok_or_else(|| format!("unbound label {label}")),
        None => Ok(text.to_owned()),
    };
    Ok(match value {
        Value::String(text) => Value::String(substitute(text)?),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| resolve(item, labels))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(members) => {
            let mut resolved = Map::new();
            for (key, member) in members {
                resolved.insert(substitute(key)?, resolve(member, labels)?);
            }
            Value::Object(resolved)
        }
        other => other.clone(),
    })
}

fn check(reply: &ToolReply, expectation: &Expectation) -> Result<(), String> {
    let body = &reply.body;
    let listed = [
        expectation
            .property_ids
            .as_ref()
            .map(|ids| ("properties", "property_id", ids)),
        expectation
            .record_ids
            .as_ref()
            .map(|ids| ("records", "id", ids)),
    ];
    let kinds = listed.iter().flatten().count()
        + usize::from(expectation.boundary.is_some())
        + usize::from(expectation.problem.is_some());
    if kinds != 1 {
        return Err(
            "expect needs exactly one of property_ids, record_ids, boundary, problem".into(),
        );
    }
    let Some((list, field, expected)) = listed.into_iter().flatten().next() else {
        if expectation.ordered
            || expectation.excluded_without_location.is_some()
            || expectation.distance_meters.is_some()
        {
            return Err("ordered, excluded_without_location and distance_meters need ids".into());
        }
        if let Some(problem) = &expectation.problem {
            let first = &body["problems"][0];
            if !reply.is_error || first["code"] != problem.code || first["path"] != problem.path {
                return Err(format!(
                    "expected {} at {}, got {body}",
                    problem.code, problem.path
                ));
            }
            return Ok(());
        }
        let boundary = expectation.boundary.as_ref().unwrap();
        if reply.is_error || !same_geometry(&body["boundary"], boundary) {
            return Err(format!("expected boundary {boundary}, got {body}"));
        }
        return Ok(());
    };
    if reply.is_error {
        return Err(format!("unexpected error {body}"));
    }
    let results = body[list]
        .as_array()
        .ok_or_else(|| format!("no {list} in {body}"))?;
    let actual = results
        .iter()
        .map(|result| result[field].as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| format!("a result has no {field}: {body}"))?;
    let matched = if expectation.ordered {
        actual == *expected
    } else {
        let unique: HashSet<_> = actual.iter().collect();
        unique.len() == actual.len() && unique == expected.iter().collect::<HashSet<_>>()
    };
    if !matched {
        return Err(format!("expected {list} {expected:?}, got {actual:?}"));
    }
    if let Some(excluded) = expectation.excluded_without_location
        && body["excluded_without_location"].as_u64() != Some(excluded)
    {
        return Err(format!(
            "expected excluded_without_location {excluded}, got {}",
            body["excluded_without_location"]
        ));
    }
    for (id, meters) in expectation.distance_meters.iter().flatten() {
        let result = results
            .iter()
            .find(|result| result[field] == *id)
            .ok_or_else(|| format!("distance expected for {id}, which was not returned"))?;
        if result["distance_meters"].as_u64() != Some(*meters) {
            return Err(format!(
                "expected {id} at {meters} m, got {}",
                result["distance_meters"]
            ));
        }
    }
    Ok(())
}

/// Compares parsed JSON with numbers as 64-bit floats, so `1` equals `1.0`.
fn same_geometry(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| same_geometry(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| {
                    right
                        .get(key)
                        .is_some_and(|other| same_geometry(value, other))
                })
        }
        (left, right) => left == right,
    }
}
