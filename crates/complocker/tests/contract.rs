mod support;
use complocker::{
    BatchOptions, Dispatcher, ItemStatus, Kind, Locker, NewLease, NewSale, PropertyInput,
    RecordView, TOOLS,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use support::*;

fn compare_fields(expected: &Value, actual: &Value, path: &str) {
    match expected {
        Value::Object(fields) => {
            assert!(actual.is_object(), "{path}: {actual}");
            for (key, value) in fields {
                assert!(actual.get(key).is_some(), "missing {path}.{key}");
                compare_fields(value, &actual[key], &format!("{path}.{key}"));
            }
        }
        Value::Array(items) => {
            assert_eq!(items.len(), actual.as_array().unwrap().len(), "{path}");
            for (index, item) in items.iter().enumerate() {
                compare_fields(item, &actual[index], &format!("{path}[{index}]"));
            }
        }
        _ => assert_eq!(expected, actual, "{path}"),
    }
}

#[test]
fn every_advertised_example_writes_and_reads_back() {
    let mut dispatcher = Dispatcher::new(Locker::open_in_memory().unwrap());
    let mut tools: BTreeMap<String, String> =
        call(&mut dispatcher, "describe_schema", json!({}))["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| {
                (
                    entry["kind"].as_str().unwrap().into(),
                    entry["write_tool"].as_str().unwrap().into(),
                )
            })
            .collect();
    let parent = call(
        &mut dispatcher,
        "upsert_property",
        json!({"name":"Parent project"}),
    );
    let mut references = json!({"parent_property_id":parent["property_id"]});
    for kind in [
        "document",
        "property",
        "observation",
        "transfer",
        "operating_statement",
        "listing",
        "sale",
        "lease",
        "rent_observation",
        "assessment",
    ] {
        let tool = tools.remove(kind).unwrap();
        let mut example =
            call(&mut dispatcher, "describe_fields", json!({"kind":kind}))["example"].take();
        for (name, id) in references.as_object().unwrap() {
            if example.get(name).is_some() {
                example[name] = id.clone();
            }
        }
        if example.get("source").is_some() {
            example["source"]["source_record_id"] = references["source_record_id"].clone();
        }
        let mut result = match kind {
            "property" | "document" | "observation" => {
                call(&mut dispatcher, &tool, example.clone())
            }
            _ => call(&mut dispatcher, &tool, json!({"records":[example]}))["results"][0].take(),
        };
        assert_eq!(result["status"], "created", "{kind}: {result}");
        assert!(
            result
                .get("problems")
                .is_none_or(|issues| issues == &json!([])),
            "{kind}: {result}"
        );
        let key = match kind {
            "document" => "source_record_id",
            "property" => "property_id",
            "observation" => "observation_id",
            _ => "id",
        };
        let id = result[key].take();
        match kind {
            "document" | "property" => {
                references[key] = id.clone();
                if kind == "property" {
                    references["parcel_id"] = result["parcel_ids"][0].take();
                }
            }
            "transfer" => references["transfer_id"] = id.clone(),
            "listing" => references["listing_id"] = id.clone(),
            "operating_statement" => references["statement_id"] = id.clone(),
            _ => {}
        }
        let mut record = call(&mut dispatcher, "get_record", json!({"kind":kind,"id":id}));
        assert_eq!(record["id"], id);
        assert_eq!(record["kind"], kind);
        if kind == "property" {
            let view: RecordView = serde_json::from_value(record.clone()).unwrap();
            let property = view.parse::<PropertyInput>().unwrap();
            assert_eq!(json!(property), example);
            assert_eq!(
                view.parse::<NewSale>().unwrap_err().problems()[0].path,
                "kind"
            );
        }
        if example["observation"].is_object() {
            record["observation"] = call(
                &mut dispatcher,
                "get_record",
                json!({"kind":"observation","id":record["observation_id"]}),
            );
        }
        compare_fields(&example, &record, kind);
    }
    assert!(tools.is_empty(), "{tools:?}");
}

fn paths(schema: &Value, parent: &str, output: &mut BTreeSet<String>) {
    for keyword in ["anyOf", "oneOf", "allOf"] {
        if let Some(branches) = schema[keyword].as_array() {
            for branch in branches {
                paths(branch, parent, output);
            }
        }
    }
    if let Some(properties) = schema["properties"].as_object() {
        for (key, field) in properties {
            let mut path = if parent.is_empty() {
                key.clone()
            } else {
                format!("{parent}.{key}")
            };
            let mut nested = BTreeSet::new();
            paths(field, &path, &mut nested);
            if nested
                .iter()
                .any(|entry| entry.starts_with(&format!("{path}[].")))
            {
                path.push_str("[]");
            }
            output.insert(path);
            output.extend(nested);
        }
    }
    if let Some(items) = schema.get("items") {
        paths(items, &format!("{parent}[]"), output);
    }
}

#[test]
fn every_schema_property_appears_in_describe_fields() {
    let mut dispatcher = Dispatcher::new(Locker::open_in_memory().unwrap());
    for entry in dispatcher.locker().describe_schema().kinds {
        let tool = TOOLS
            .iter()
            .find(|tool| tool.name == entry.write_tool)
            .unwrap();
        let mut actual = BTreeSet::new();
        paths(&(tool.input_schema)(), "", &mut actual);
        let (prefix, options): (&str, &[&str]) = match entry.kind {
            Kind::Document | Kind::Observation => ("", &["dry_run"]),
            Kind::Property => ("", &["property_id", "revision", "confirm_new", "dry_run"]),
            _ => (
                "records[].",
                &["records[]", "dry_run", "atomic", "on_duplicate"],
            ),
        };
        let catalog = call(
            &mut dispatcher,
            "describe_fields",
            json!({"kind":entry.kind}),
        );
        let mut expected: BTreeSet<_> = catalog["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| format!("{prefix}{}", field["path"].as_str().unwrap()))
            .collect();
        expected.extend(options.iter().map(|name| name.to_string()));
        assert_eq!(actual, expected, "{}", entry.kind);
    }
    for tool in TOOLS {
        assert!((tool.input_schema)()["type"] == "object", "{}", tool.name);
        assert!((tool.reply_schema)().is_object(), "{}", tool.name);
    }
}

fn comparable(mut record: Value) -> Value {
    for key in [
        "id",
        "property_id",
        "observation_id",
        "created_at",
        "updated_at",
    ] {
        record.as_object_mut().unwrap().remove(key);
    }
    record["source"]
        .as_object_mut()
        .unwrap()
        .remove("source_record_id");
    record
}

#[test]
fn typed_and_json_paths_give_the_same_result() {
    let (mut typed, sale, lease) = fixture();
    let (mut dispatcher, json_sale, json_lease) = fixture();
    let options = BatchOptions::default();
    let locker = typed.locker();
    let sales = locker
        .record_sales(
            &[serde_json::from_value::<NewSale>(sale).unwrap()],
            &options,
        )
        .unwrap();
    let leases = locker
        .record_leases(
            &[serde_json::from_value::<NewLease>(lease).unwrap()],
            &options,
        )
        .unwrap();
    for (kind, tool, batch, input) in [
        (Kind::Sale, "record_sales", sales, json_sale),
        (Kind::Lease, "record_leases", leases, json_lease),
    ] {
        let result = &batch.results[0];
        assert_eq!(result.status, ItemStatus::Created, "{result:?}");
        let id = write(&mut dispatcher, tool, input);
        let actual = call(&mut dispatcher, "get_record", json!({"kind":kind,"id":id}));
        let view = locker.get_record(kind, &result.id.unwrap()).unwrap();
        let expected = json!(view);
        if kind == Kind::Lease {
            assert_eq!(view.parse::<NewLease>().unwrap().term_months, Some(84));
        }
        if kind == Kind::Sale {
            assert_eq!(
                json!(view.parse::<NewSale>().unwrap().close_price),
                "12500000.00"
            );
            let observation = call(
                &mut dispatcher,
                "get_record",
                json!({"kind":"observation","id":actual["observation_id"]}),
            );
            let observation_id =
                serde_json::from_value(expected["observation_id"].clone()).unwrap();
            let typed_observation = locker
                .get_record(Kind::Observation, &observation_id)
                .unwrap();
            assert_eq!(
                comparable(observation),
                comparable(json!(typed_observation))
            );
        }
        assert_eq!(comparable(actual), comparable(expected));
    }
}

#[test]
fn tool_table_is_complete() {
    let names = [
        "describe_schema",
        "describe_fields",
        "map_source_fields",
        "get_settings",
        "register_source_document",
        "find_property",
        "upsert_property",
        "record_observation",
        "record_sales",
        "record_leases",
        "record_listings",
        "record_rent_observations",
        "record_operating_statements",
        "record_transfers",
        "record_assessments",
        "get_record",
        "search_records",
        "update_record",
        "retract_record",
        "list_unverified",
        "save_area",
        "list_areas",
        "get_area",
        "delete_area",
        "search_properties",
    ];
    assert_eq!(
        TOOLS.iter().map(|tool| tool.name).collect::<Vec<_>>(),
        names
    );
    assert_eq!(TOOLS.iter().filter(|tool| tool.writes).count(), 14);
    assert_eq!(
        Locker::open_in_memory()
            .unwrap()
            .describe_schema()
            .available_tools,
        names
    );
}

fn contract_snapshot() -> Value {
    let tools: Vec<_> = TOOLS
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "writes": tool.writes,
                "route": tool.route,
                "input_schema": (tool.input_schema)(),
                "reply_schema": (tool.reply_schema)()
            })
        })
        .collect();
    json!({"contract_version": complocker::CONTRACT_VERSION, "tools": tools})
}

const SNAPSHOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/contract/v1.json");

#[test]
fn contract_snapshot_is_current() {
    let expected: Value = serde_json::from_slice(&std::fs::read(SNAPSHOT).unwrap()).unwrap();
    let current = contract_snapshot();
    assert_eq!(current["contract_version"], expected["contract_version"]);
    for (index, tool) in TOOLS.iter().enumerate() {
        assert!(
            current["tools"][index] == expected["tools"][index],
            "contract changed for {}",
            tool.name
        );
    }
    assert!(current == expected, "contract snapshot differs");
}

#[test]
#[ignore = "regenerate after a deliberate contract change"]
fn write_contract_snapshot() {
    std::fs::create_dir_all(std::path::Path::new(SNAPSHOT).parent().unwrap()).unwrap();
    std::fs::write(
        SNAPSHOT,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&contract_snapshot()).unwrap()
        ),
    )
    .unwrap();
}

#[test]
fn every_tool_has_a_locker_method() {
    use complocker::{
        AreaDeletion, AreaInput, AreaReference, Id, Input, NewDocument, ObservationInput,
        UpdateRecord,
    };
    let mut locker = Locker::open_in_memory().unwrap();
    let options = BatchOptions::default();
    let id = Id::new_v7();
    for tool in TOOLS {
        match tool.name {
            "describe_schema" => {
                locker.describe_schema();
            }
            "describe_fields" => {
                locker.describe_fields(Kind::Sale);
            }
            "map_source_fields" => {
                locker
                    .map_source_fields(
                        &serde_json::from_value(json!({"headers":["City"]})).unwrap(),
                    )
                    .unwrap();
            }
            "get_settings" => {
                locker.get_settings().unwrap();
            }
            "register_source_document" => {
                let _ = locker.register_source_document(&NewDocument::example(), true);
            }
            "find_property" => {
                let _ = locker.find_property(&Default::default());
            }
            "upsert_property" => {
                let _ = locker.upsert_property(&Default::default());
            }
            "record_observation" => {
                let _ = locker.record_observation(&ObservationInput::example(), true);
            }
            "record_sales" => {
                let _ = locker.record_sales(&[], &options);
            }
            "record_leases" => {
                let _ = locker.record_leases(&[], &options);
            }
            "record_listings" => {
                let _ = locker.record_listings(&[], &options);
            }
            "record_rent_observations" => {
                let _ = locker.record_rent_observations(&[], &options);
            }
            "record_operating_statements" => {
                let _ = locker.record_operating_statements(&[], &options);
            }
            "record_transfers" => {
                let _ = locker.record_transfers(&[], &options);
            }
            "record_assessments" => {
                let _ = locker.record_assessments(&[], &options);
            }
            "get_record" => {
                let _ = locker.get_record(Kind::Sale, &id);
            }
            "search_records" => {
                locker.search_records(&Default::default()).unwrap();
            }
            "update_record" => {
                let _ = locker.update_record(&UpdateRecord::new(Kind::Sale, id, 1, json!({})));
            }
            "retract_record" => {
                let _ = locker.retract_record(Kind::Sale, &id);
            }
            "list_unverified" => {
                locker.list_unverified(&Default::default()).unwrap();
            }
            "save_area" => {
                let input: AreaInput =
                    serde_json::from_value(json!({"name":"Example","boundary":{}})).unwrap();
                let _ = locker.save_area(&input, true);
            }
            "list_areas" => {
                locker.list_areas().unwrap();
            }
            "get_area" => {
                let reference: AreaReference = serde_json::from_value(json!({"id": id})).unwrap();
                let _ = locker.get_area(&reference);
            }
            "delete_area" => {
                let _ = locker.delete_area(&AreaDeletion { id, revision: 1 });
            }
            "search_properties" => {
                locker.search_properties(&Default::default()).unwrap();
            }
            other => panic!("missing Locker method for {other}"),
        }
    }
}

#[test]
fn contract_names_pass_the_abbreviation_lint() {
    fn check(name: &str) {
        let banned = complocker_core::naming::banned_words(name);
        assert!(banned.is_empty(), "{name}: {banned:?}");
    }
    fn visit(value: &Value) {
        match value {
            Value::Object(object) => {
                if let Some(properties) = value["properties"].as_object() {
                    properties.keys().for_each(|name| check(name));
                }
                object.values().for_each(visit);
            }
            Value::Array(items) => items.iter().for_each(visit),
            _ => {}
        }
    }
    for tool in TOOLS {
        check(tool.name);
        visit(&(tool.input_schema)());
        visit(&(tool.reply_schema)());
    }
}

#[test]
fn batch_dry_run_is_optional_but_not_nullable() {
    type Arguments = complocker::BatchArguments<Value>;
    let omitted: Arguments = serde_json::from_value(json!({"records":[]})).unwrap();
    assert!(
        serde_json::to_value(omitted)
            .unwrap()
            .get("dry_run")
            .is_none()
    );
    assert!(serde_json::from_value::<Arguments>(json!({"records":[],"dry_run":null})).is_err());
    let mut dispatcher = Dispatcher::new(Locker::open_in_memory().unwrap());
    for tool in TOOLS {
        let schema = (tool.input_schema)();
        if schema["properties"].get("records").is_none() {
            continue;
        }
        assert_eq!(
            schema["properties"]["dry_run"]["type"], "boolean",
            "{}",
            tool.name
        );
        assert!(
            !schema["required"]
                .as_array()
                .unwrap()
                .contains(&json!("dry_run"))
        );
        let reply = dispatcher.call(&caller(), tool.name, &json!({"records":[],"dry_run":null}));
        assert!(reply.is_error);
        assert_eq!(reply.body["problems"][0]["path"], "dry_run");
    }
}
