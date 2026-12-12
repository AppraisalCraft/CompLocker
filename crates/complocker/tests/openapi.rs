#![cfg(all(feature = "rest", not(target_arch = "wasm32")))]

use axum::{
    body::Body,
    http::{Request, header},
};
use complocker::{
    CONTRACT_VERSION, Dispatcher, Locker, Route, TOOLS, ToolSpec,
    rest::openapi,
    server::{ServerOptions, SharedDispatcher, router},
};
use complocker_core::data_dictionary::NOTICE;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

fn operation<'a>(document: &'a Value, tool: &ToolSpec) -> &'a Value {
    let path = &document["paths"][format!("/v1/{}", tool.name)];
    assert_eq!(path.as_object().unwrap().len(), 1);
    &path[if tool.route == Route::Get {
        "get"
    } else {
        "post"
    }]
}

#[test]
fn document_lists_every_tool_once() {
    let document = openapi(TOOLS);
    assert_eq!(document["openapi"], "3.1.0");
    assert_eq!(document["info"]["title"], "CompLocker");
    assert_eq!(document["info"]["version"], CONTRACT_VERSION);
    assert_eq!(CONTRACT_VERSION, "1.0");
    assert!(
        document["info"]["description"]
            .as_str()
            .unwrap()
            .contains(NOTICE)
    );
    assert!(document.get("servers").is_none());
    assert_eq!(document["paths"].as_object().unwrap().len(), 20);
    let mut writes = 0;
    for tool in TOOLS {
        let operation = operation(&document, tool);
        assert_eq!(operation["operationId"], tool.name);
        assert_eq!(operation["summary"], tool.description);
        assert_eq!(operation["x-writes"], tool.writes);
        writes += usize::from(tool.writes);
    }
    assert_eq!(writes, 12);
    assert_eq!(openapi(&TOOLS[..1])["paths"].as_object().unwrap().len(), 1);
}

fn inline(document: &Value, schema: &Value) -> Value {
    match schema {
        Value::Array(values) => values.iter().map(|value| inline(document, value)).collect(),
        Value::Object(fields) => {
            let mut result = fields.get("$ref").map_or_else(
                || json!({}),
                |reference| {
                    let name = reference
                        .as_str()
                        .unwrap()
                        .strip_prefix("#/components/schemas/")
                        .unwrap();
                    inline(
                        document,
                        document["components"]["schemas"].get(name).unwrap(),
                    )
                },
            );
            for (name, value) in fields {
                if name != "$ref" {
                    result[name] = inline(document, value);
                }
            }
            result
        }
        _ => schema.clone(),
    }
}

#[test]
fn request_schemas_are_the_tool_schemas() {
    let document = openapi(TOOLS);
    for tool in TOOLS {
        let operation = operation(&document, tool);
        if tool.route == Route::Post {
            let schema = inline(
                &document,
                &operation["requestBody"]["content"]["application/json"]["schema"],
            );
            assert_eq!(schema, (tool.input_schema)(), "{}", tool.name);
            if tool.name == "record_sales" {
                assert!(schema["properties"]["records"]["items"]["properties"]["close_price"]["description"].is_string());
            }
        }
        let reply = &operation["responses"]["200"]["content"]["application/json"]["schema"];
        assert_eq!(
            inline(&document, reply),
            (tool.reply_schema)(),
            "{}",
            tool.name
        );
    }
}

#[test]
fn get_operations_declare_query_parameters() {
    let document = openapi(TOOLS);
    for tool in TOOLS.iter().filter(|tool| tool.route == Route::Get) {
        let parameters = operation(&document, tool)["parameters"].as_array().unwrap();
        let arguments = (tool.input_schema)();
        let properties = arguments["properties"].as_object();
        assert_eq!(
            parameters.len(),
            properties.map_or(0, |fields| fields.len())
        );
        for (name, schema) in properties.into_iter().flatten() {
            let parameter = parameters
                .iter()
                .find(|parameter| parameter["name"] == *name)
                .unwrap();
            assert_eq!(parameter["in"], "query");
            assert_eq!(
                parameter["required"],
                tool.name == "describe_fields" || tool.name == "get_record"
            );
            assert_eq!(&inline(&document, &parameter["schema"]), schema);
        }
    }
}

#[test]
fn every_reference_resolves() {
    let document = openapi(TOOLS);
    inline(&document, &document);
}

#[test]
fn errors_and_security_are_declared() {
    let document = openapi(TOOLS);
    let components = &document["components"];
    assert_eq!(
        components["securitySchemes"]["bearerAuth"],
        json!({"type":"http","scheme":"bearer"})
    );
    assert_eq!(
        components["schemas"]["Problems"]["properties"]["problems"]["items"]["$ref"],
        "#/components/schemas/Problem"
    );
    let properties = components["schemas"]["Problem"]["properties"]
        .as_object()
        .unwrap();
    assert_eq!(
        properties.keys().map(String::as_str).collect::<Vec<_>>(),
        ["code", "expected", "hint", "message", "path", "received"]
    );
    for tool in TOOLS {
        let operation = operation(&document, tool);
        assert_eq!(operation["security"], json!([{"bearerAuth": []}]));
        assert_eq!(
            operation["responses"]["default"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/Problems"
        );
    }
}

#[tokio::test]
async fn document_is_served_at_a_stable_path() {
    let dispatcher =
        SharedDispatcher::new(Dispatcher::new(Locker::open_in_memory().unwrap()).into());
    let options = ServerOptions {
        address: "127.0.0.1:4567".parse().unwrap(),
        token: "secret".into(),
    };
    let app = router(dispatcher.clone(), &options);
    let request = || Request::get("/v1/openapi.json").header(header::HOST, "localhost:4567");
    let authorized = || {
        request()
            .header(header::AUTHORIZATION, "Bearer secret")
            .body(Body::empty())
            .unwrap()
    };
    let response = app.clone().oneshot(authorized()).await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        openapi(TOOLS)
    );
    assert_eq!(
        app.clone()
            .oneshot(request().body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        401
    );
    dispatcher
        .lock()
        .unwrap()
        .locker()
        .set_setting("rest.enabled", false)
        .unwrap();
    let response = app.oneshot(authorized()).await.unwrap();
    assert_eq!(response.status(), 403);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["problems"][0]["code"],
        "tool_disabled"
    );
}
