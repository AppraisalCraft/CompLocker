use complocker::{ActorKind, Caller, Dispatcher, FieldCatalog, Kind, Locker, TOOLS};
use serde_json::json;

fn caller(kind: ActorKind) -> Caller {
    Caller {
        kind,
        name: format!("{kind}:test"),
        started_at: 0,
    }
}

fn dispatcher() -> Dispatcher {
    Dispatcher::new(Locker::open_in_memory().unwrap())
}

#[test]
fn typed_method_and_dispatcher_agree() {
    let mut dispatcher = dispatcher();
    let caller = caller(ActorKind::Mcp);
    let fields = dispatcher.locker().describe_fields(Kind::Sale);
    let reply = dispatcher.call(&caller, "describe_fields", &json!({"kind":"sale"}));
    assert!(!reply.is_error);
    assert_eq!(json!(fields), reply.body);
    serde_json::from_value::<FieldCatalog>(reply.body).unwrap();
    let description = dispatcher.call(&caller, "describe_schema", &json!({})).body;
    assert_eq!(description["contract_version"], "1.0");
    let mut names: Vec<_> = TOOLS.iter().map(|tool| tool.name).collect();
    assert_eq!(description["available_tools"], json!(names));
    dispatcher
        .locker()
        .set_setting("remote.tool.describe_fields", false)
        .unwrap();
    names.retain(|name| *name != "describe_fields");
    assert_eq!(
        dispatcher.call(&caller, "describe_schema", &json!({})).body["available_tools"],
        json!(names)
    );
    assert_eq!(
        json!(dispatcher.locker().describe_fields(Kind::Sale)),
        json!(fields)
    );
}

#[test]
fn tool_table_matches_the_spec() {
    let names: Vec<_> = TOOLS.iter().map(|tool| tool.name).collect();
    assert_eq!(
        names,
        [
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
            "search_properties"
        ]
    );
    assert!(
        names
            .iter()
            .all(|name| !name.contains("verify") && !name.contains("reso"))
    );
    let mut dispatcher = dispatcher();
    let caller = caller(ActorKind::Mcp);
    for (tool, arguments, code, path) in [
        ("unknown", json!({}), "not_found", "tool"),
        ("describe_fields", json!([]), "invalid_value", ""),
        (
            "record_sales",
            json!({"records":false}),
            "invalid_value",
            "records",
        ),
    ] {
        let reply = dispatcher.call(&caller, tool, &arguments);
        assert!(reply.is_error);
        assert_eq!(reply.body["problems"][0]["code"], code);
        assert_eq!(reply.body["problems"][0]["path"], path);
    }
}

#[test]
fn record_tool_schema_is_the_core_struct() {
    let properties = |name: &str| {
        let tool = TOOLS.iter().find(|tool| tool.name == name).unwrap();
        (tool.input_schema)()["properties"]["records"]["items"]["properties"].clone()
    };
    let lease = properties("record_leases");
    for (name, period) in [("rent", true), ("tenant_improvement_allowance", false)] {
        let field = &lease[name];
        let object = field
            .get("anyOf")
            .map(|variants| &variants[0])
            .unwrap_or(field);
        let keys = object["properties"].as_object().unwrap();
        assert!(keys.contains_key("amount") && keys.contains_key("basis"));
        assert_eq!(keys.contains_key("period"), period);
    }
    assert!(
        properties("record_sales")["close_price"]["description"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
}

#[test]
fn describe_schema_lists_kinds_and_the_facts_rule() {
    let description = Locker::open_in_memory().unwrap().describe_schema();
    assert!(description.facts_only.contains("not_a_fact"));
    for (kind, tool) in [(Kind::Sale, "record_sales"), (Kind::Lease, "record_leases")] {
        assert!(
            description
                .kinds
                .iter()
                .any(|entry| entry.kind == kind && entry.write_tool == tool)
        );
    }
}

#[test]
fn describe_fields_documents_nested_fields() {
    let locker = Locker::open_in_memory().unwrap();
    let sale = locker.describe_fields(Kind::Sale);
    let price = sale
        .fields
        .iter()
        .find(|field| field.path == "close_price")
        .unwrap();
    assert_eq!(price.type_name, "money");
    assert!(
        price
            .source_labels
            .iter()
            .any(|label| label == "Sale Price")
    );
    assert_eq!(price.data_dictionary_field.as_deref(), Some("ClosePrice"));
    assert!(price.fit.is_some());
    for (kind, path) in [
        (Kind::Lease, "terms[].escalation_percent"),
        (Kind::Observation, "structures[].building_area_total"),
    ] {
        assert!(
            locker
                .describe_fields(kind)
                .fields
                .iter()
                .any(|field| field.path == path)
        );
    }
}

#[test]
fn describe_fields_unknown_kind_lists_valid_kinds() {
    let reply = dispatcher().call(
        &caller(ActorKind::Mcp),
        "describe_fields",
        &json!({"kind":"invalid"}),
    );
    assert!(reply.is_error);
    let problem = &reply.body["problems"][0];
    assert_eq!(problem["code"], "invalid_value");
    assert_eq!(problem["path"], "kind");
    assert!(
        problem["expected"]
            .as_str()
            .unwrap()
            .contains("rent_observation")
    );
}

#[test]
fn settings_are_rechecked_on_every_call() {
    let mut dispatcher = dispatcher();
    let check = |dispatcher: &mut Dispatcher, kind, tool: &str, disabled| {
        let reply = dispatcher.call(&caller(kind), tool, &json!({}));
        assert_eq!(reply.is_error, disabled, "{:?}", reply.body);
        if disabled {
            let problem = &reply.body["problems"][0];
            assert_eq!(problem["code"], "tool_disabled");
            assert_eq!(problem["path"], "");
            assert_eq!(problem["hint"], "The owner can turn this on in settings.");
        }
    };
    let mcp = ActorKind::Mcp;
    check(&mut dispatcher, mcp, "describe_schema", false);
    dispatcher
        .locker()
        .set_setting("mcp.enabled", false)
        .unwrap();
    check(&mut dispatcher, mcp, "describe_schema", true);
    check(&mut dispatcher, ActorKind::Rest, "describe_schema", false);
    dispatcher
        .locker()
        .set_setting("rest.enabled", false)
        .unwrap();
    check(&mut dispatcher, ActorKind::Rest, "describe_schema", true);
    check(&mut dispatcher, ActorKind::Import, "describe_schema", false);
    dispatcher
        .locker()
        .set_setting("mcp.enabled", true)
        .unwrap();
    dispatcher
        .locker()
        .set_setting("remote.writes", false)
        .unwrap();
    check(&mut dispatcher, mcp, "register_source_document", true);
    check(&mut dispatcher, mcp, "describe_schema", false);
    let settings = dispatcher
        .call(&caller(mcp), "get_settings", &json!({}))
        .body;
    assert_eq!(settings["writes"], false);
    assert_eq!(settings["tools"]["get_settings"], true);
    dispatcher
        .locker()
        .set_setting("remote.tool.get_settings", false)
        .unwrap();
    check(&mut dispatcher, mcp, "get_settings", true);
}
