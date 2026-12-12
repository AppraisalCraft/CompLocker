use complocker::{ActorKind, Caller, Dispatcher, Kind, Locker, TOOLS, UnverifiedQuery};
use complocker_store::Store;
use serde_json::{Value, json};

fn dispatcher() -> Dispatcher {
    Dispatcher::new(Locker::open_in_memory().unwrap())
}

fn caller() -> Caller {
    Caller {
        kind: ActorKind::Mcp,
        name: "mcp:example-agent".into(),
        started_at: 0,
    }
}

#[track_caller]
fn call(dispatcher: &mut Dispatcher, tool: &str, input: Value) -> Value {
    let reply = dispatcher.call(&caller(), tool, &input);
    assert!(!reply.is_error, "{tool}: {}", reply.body);
    reply.body
}

#[track_caller]
fn problem(dispatcher: &mut Dispatcher, tool: &str, input: Value, code: &str) -> Value {
    let reply = dispatcher.call(&caller(), tool, &input);
    assert!(reply.is_error, "{tool}: {}", reply.body);
    let problems = reply.body["problems"].as_array().unwrap();
    assert_eq!(problems[0]["code"], code, "{problems:?}");
    if code == "property_ambiguous" {
        assert_eq!(problems.len(), 1);
    }
    problems[0].clone()
}

fn document() -> Value {
    json!({"file_name":"report.pdf","source_kind":"broker","source_name":"Midtown Brokerage","byte_length":1200})
}

#[test]
fn registering_the_same_document_twice_returns_one_id() {
    let mut dispatcher = dispatcher();
    let mut input = document();
    input["sha256"] = json!("a".repeat(64));
    input["dry_run"] = json!(true);
    assert_eq!(
        call(&mut dispatcher, "register_source_document", input.clone())["status"],
        "valid"
    );
    input["dry_run"] = json!(false);
    let first = call(&mut dispatcher, "register_source_document", input.clone());
    let second = call(&mut dispatcher, "register_source_document", input);
    assert_eq!(first["status"], "created");
    assert_eq!(second["status"], "already_registered");
    assert!(first["source_record_id"].is_string());
    assert_eq!(first["source_record_id"], second["source_record_id"]);
}

#[test]
fn unhashed_duplicate_document_asks_for_a_decision() {
    let mut dispatcher = dispatcher();
    let first = call(&mut dispatcher, "register_source_document", document());
    let issue = problem(
        &mut dispatcher,
        "register_source_document",
        document(),
        "possible_duplicate",
    );
    assert_eq!(issue["path"], "sha256");
    let mut input = document();
    input["reuse"] = json!(true);
    let second = call(&mut dispatcher, "register_source_document", input);
    assert_eq!(second["status"], "already_registered");
    assert_eq!(first["source_record_id"], second["source_record_id"]);
}

#[test]
fn find_property_needs_a_hint() {
    let mut dispatcher = dispatcher();
    for input in [
        json!({}),
        json!({"address":" ","name":" ","latitude":12}),
        json!({"address":{}}),
        json!({"longitude":0,"latitude":91}),
    ] {
        let issue = problem(&mut dispatcher, "find_property", input, "missing_required");
        assert_eq!(issue["path"], "");
        assert_eq!(
            issue["expected"],
            "address, parcel, identifier, name, or latitude and longitude"
        );
    }
}

const ADDRESS: &str = "1200 Peachtree St NE, Atlanta, GA 30309";

#[test]
fn create_then_find_by_address_parcel_and_name() {
    for name in ["find_property", "upsert_property"] {
        let tool = TOOLS.iter().find(|tool| tool.name == name).unwrap();
        let schema = (tool.input_schema)();
        let alternatives = schema["properties"]["address"]["anyOf"].as_array().unwrap();
        let alternatives = alternatives
            .iter()
            .find_map(|item| item["anyOf"].as_array())
            .unwrap_or(alternatives);
        assert!(
            alternatives.iter().any(|item| item["type"] == "string"),
            "{name}: {alternatives:?}"
        );
        assert!(
            alternatives
                .iter()
                .any(|item| item["properties"]["unparsed_address"].is_object())
        );
    }
    let mut dispatcher = dispatcher();
    let identifier = json!({"scheme":"universal_parcel_id","value":"P12"});
    let first = call(
        &mut dispatcher,
        "upsert_property",
        json!({"address":ADDRESS,"name":"Midtown Tower","parcel":{"jurisdiction_code":"US-GA/13121","parcel_number":"17-0106-0005-012-3","identifiers":[identifier]}}),
    );
    assert_eq!(first["status"], "created");
    assert_eq!(first["parcel_ids"].as_array().unwrap().len(), 1);
    for (query, reason, confidence) in [
        (
            json!({"address":"1200 Peachtree Street NE, Atlanta, GA 30309"}),
            "address",
            "medium",
        ),
        (
            json!({"address":{"unparsed_address":ADDRESS}}),
            "address",
            "medium",
        ),
        (
            json!({"parcel":{"jurisdiction_code":"US-GA/13121","parcel_number":"17 0106 0005 0123"}}),
            "parcel",
            "high",
        ),
        (json!({"name":"midtown tower"}), "name", "low"),
    ] {
        let result = call(&mut dispatcher, "find_property", query);
        let candidate = &result["candidates"][0];
        assert_eq!(candidate["reason"], reason);
        assert_eq!(candidate["confidence"], confidence);
        assert_eq!(candidate["property_id"], first["property_id"]);
    }
    let issue = problem(
        &mut dispatcher,
        "upsert_property",
        json!({"parcel":{"jurisdiction_code":"US-GA/13121","parcel_number":"Other","identifiers":[identifier]}}),
        "property_ambiguous",
    );
    assert_eq!(issue["received"][0]["reason"], "parcel");
}

#[test]
fn create_with_candidates_requires_confirm_new() {
    let mut dispatcher = dispatcher();
    let input = json!({"address":ADDRESS});
    let first = call(&mut dispatcher, "upsert_property", input.clone());
    let issue = problem(
        &mut dispatcher,
        "upsert_property",
        input.clone(),
        "property_ambiguous",
    );
    assert_eq!(issue["received"][0]["property_id"], first["property_id"]);
    assert_eq!(
        call(&mut dispatcher, "find_property", input.clone())["candidates"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let second = call(
        &mut dispatcher,
        "upsert_property",
        json!({"address":ADDRESS,"confirm_new":true}),
    );
    assert_eq!(second["status"], "created");
    assert_eq!(
        call(&mut dispatcher, "find_property", input)["candidates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn name_only_and_nearby_only_candidates_also_block_creation() {
    let mut dispatcher = dispatcher();
    call(
        &mut dispatcher,
        "upsert_property",
        json!({"address":ADDRESS,"name":"Midtown Tower","latitude":33.7,"longitude":-84.3}),
    );
    for (input, reason) in [
        (
            json!({"address":"88 Oak Road","name":"Midtown Tower"}),
            "name",
        ),
        (
            json!({"address":"88 Oak Road","latitude":33.7001,"longitude":-84.3}),
            "nearby",
        ),
    ] {
        let issue = problem(
            &mut dispatcher,
            "upsert_property",
            input,
            "property_ambiguous",
        );
        assert_eq!(issue["received"][0]["reason"], reason);
        assert_eq!(issue["received"][0]["confidence"], "low");
    }
}

#[test]
fn condominium_unit_is_created_under_its_project() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("locker.sqlite");
    let mut dispatcher = Dispatcher::new(Locker::open(&path).unwrap());
    let project = call(
        &mut dispatcher,
        "upsert_property",
        json!({"name":"Midtown Tower"}),
    );
    let identifier = json!({"scheme":"vendor_id","value":"unit-9"});
    let unit = call(
        &mut dispatcher,
        "upsert_property",
        json!({"parent_property_id":project["property_id"],"identifiers":[{"scheme":"vendor_id","value":"a"},identifier]}),
    );
    assert_eq!(unit["status"], "created");
    let mut store = Store::open(path.to_str().unwrap()).unwrap();
    let record = store
        .get_record(
            Kind::Property,
            &serde_json::from_value(unit["property_id"].clone()).unwrap(),
        )
        .unwrap();
    assert_eq!(record["parent_property_id"], project["property_id"]);
    assert_eq!(record["identifiers"].as_array().unwrap().len(), 2);
    let issue = problem(
        &mut dispatcher,
        "upsert_property",
        json!({"identifiers":[{"scheme":"vendor_id","value":"unused"},identifier]}),
        "property_ambiguous",
    );
    assert_eq!(issue["received"][0]["property_id"], unit["property_id"]);
}

#[test]
fn update_with_stale_revision_is_reported() {
    let mut dispatcher = dispatcher();
    let first = call(&mut dispatcher, "upsert_property", json!({"name":"Tower"}));
    let mut update = json!({"property_id":first["property_id"],"revision":0,"name":"X"});
    let issue = problem(
        &mut dispatcher,
        "upsert_property",
        update.clone(),
        "stale_revision",
    );
    assert_eq!(issue["received"], 1);
    update["revision"] = json!(1);
    let updated = call(&mut dispatcher, "upsert_property", update);
    assert_eq!(updated["status"], "updated");
    assert_eq!(updated["revision"], 2);
}

#[test]
fn upsert_dry_run_writes_nothing() {
    let mut dispatcher = dispatcher();
    let result = call(
        &mut dispatcher,
        "upsert_property",
        json!({"address":ADDRESS,"dry_run":true}),
    );
    assert_eq!(result["status"], "valid");
    assert!(result["property_id"].is_null());
    assert!(result.get("problems").is_none());
    assert_eq!(dispatcher.locker().caller().kind, ActorKind::User);
    let invalid = dispatcher.call(
        &caller(),
        "upsert_property",
        &json!({"dry_run":true,"unknown":true}),
    );
    assert!(invalid.is_error);
    assert_eq!(dispatcher.locker().caller().kind, ActorKind::User);
    for (tool, arguments) in [
        ("upsert_property", json!({"name":"Tower","dry_run":null})),
        ("record_observation", json!({"dry_run":"true"})),
        ("register_source_document", json!({"dry_run":0})),
        ("update_record", json!({"dry_run":true})),
        ("retract_record", json!({"dry_run":true})),
    ] {
        let issue = problem(&mut dispatcher, tool, arguments, "invalid_value");
        assert_eq!(issue["path"], "dry_run");
        assert_eq!(dispatcher.locker().caller().kind, ActorKind::User);
    }
    assert_eq!(
        call(&mut dispatcher, "find_property", json!({"address":ADDRESS}))["candidates"],
        json!([])
    );
}

fn observation(dispatcher: &mut Dispatcher) -> Value {
    let source = call(dispatcher, "register_source_document", document());
    let property = call(dispatcher, "upsert_property", json!({"address":ADDRESS}));
    json!({"property_id":property["property_id"],"source":{"source_record_id":source["source_record_id"],"locator":"p. 2"},"as_of_date":"2025-01","method":"document","structures":[{"kind":"building","year_built":1987}]})
}

#[test]
fn record_observation_is_idempotent_and_detects_conflicts() {
    let mut dispatcher = dispatcher();
    let mut input = observation(&mut dispatcher);
    let mut invalid = input.clone();
    invalid["site"] = json!({"lot_size_area":{"value":1,"unit":"invalid"}});
    let error = dispatcher.call(&caller(), "record_observation", &invalid);
    assert!(error.is_error);
    assert_eq!(error.body["problems"][0]["path"], "site.lot_size_area.unit");
    input["dry_run"] = json!(true);
    assert_eq!(
        call(&mut dispatcher, "record_observation", input.clone())["status"],
        "valid"
    );
    input["dry_run"] = json!(false);
    let first = call(&mut dispatcher, "record_observation", input.clone());
    let second = call(&mut dispatcher, "record_observation", input.clone());
    assert_eq!(first["status"], "created");
    assert_eq!(second["status"], "skipped_duplicate");
    assert!(first.get("problems").is_none());
    assert_eq!(first["observation_id"], second["observation_id"]);
    input["structures"][0]["year_built"] = json!(1991);
    problem(
        &mut dispatcher,
        "record_observation",
        input,
        "locator_conflict",
    );
}

#[test]
fn writes_are_attributed_to_the_named_client() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("locker.sqlite");
    let mut dispatcher = Dispatcher::new(Locker::open(&path).unwrap());
    let input = observation(&mut dispatcher);
    let written = call(&mut dispatcher, "record_observation", input);
    let mut store = Store::open(path.to_str().unwrap()).unwrap();
    let actor = store.actor(ActorKind::Mcp, "mcp:example-agent").unwrap();
    let records = dispatcher
        .locker()
        .list_unverified(&UnverifiedQuery::default())
        .unwrap();
    assert_eq!(records.records[0]["id"], written["observation_id"]);
    assert_eq!(records.records[0]["created_by"], "mcp:example-agent");
    let attributed = store
        .list_unverified(&complocker_store::UnverifiedFilter {
            created_by: Some(actor),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(attributed, records.records);
}

#[test]
fn single_write_lookup_notes_keep_source_spelling_and_field_paths() {
    let mut dispatcher = dispatcher();
    let mut observation = observation(&mut dispatcher);
    let local = "Custom Studio - Annex";
    observation["use_type"] = json!(local);
    let check = |reply: &Value| {
        let notes = reply["problems"].as_array().expect("missing lookup note");
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0]["code"], "non_standard_value");
        assert_eq!(notes[0]["path"], "use_type");
        assert_eq!(notes[0]["received"], local);
    };
    for dry_run in [true, false] {
        check(&call(
            &mut dispatcher,
            "upsert_property",
            json!({"name":"Unique Studio","use_type":local,"dry_run":dry_run}),
        ));
        observation["dry_run"] = json!(dry_run);
        let reply = call(&mut dispatcher, "record_observation", observation.clone());
        check(&reply);
        if !dry_run {
            check(&call(
                &mut dispatcher,
                "update_record",
                json!({"kind":"observation","id":reply["observation_id"],"revision":1,"patch":{"use_type":local,"number_of_units_total":2}}),
            ));
        }
    }
}
