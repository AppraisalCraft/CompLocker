#![cfg(all(feature = "mcp", feature = "rest", not(target_arch = "wasm32")))]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use complocker::{
    server::{ServerOptions, router},
    *,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use tower::ServiceExt;

const ADDRESS: &str = "500 Main St, Springfield, IL 62701";
const SEARCH: &str = "500 Main Street, Springfield IL";

fn application() -> Router {
    router(
        std::sync::Arc::new(Dispatcher::new(Locker::open_in_memory().unwrap()).into()),
        &ServerOptions {
            address: "127.0.0.1:4567".parse().unwrap(),
            token: "secret".into(),
        },
    )
}

async fn request(app: &Router, name: &str, arguments: &Value) -> (u16, Value) {
    let tool = TOOLS.iter().find(|tool| tool.name == name).unwrap();
    let path = format!("/v1/{name}");
    let (builder, body) = match tool.route {
        Route::Get => {
            // Only UUIDs and kind names occur in the GET cases here.
            let query = arguments
                .as_object()
                .unwrap()
                .iter()
                .map(|(key, value)| format!("{key}={}", value.as_str().unwrap()))
                .collect::<Vec<_>>()
                .join("&");
            (
                Request::get(if query.is_empty() {
                    path
                } else {
                    format!("{path}?{query}")
                }),
                Body::empty(),
            )
        }
        Route::Post => (
            Request::post(path).header("content-type", "application/json"),
            Body::from(arguments.to_string()),
        ),
        _ => panic!("unknown route"),
    };
    let response = app
        .clone()
        .oneshot(
            builder
                .header("host", "localhost:4567")
                .header("authorization", "Bearer secret")
                .body(body)
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn caller() -> Caller {
    Caller {
        kind: ActorKind::Import,
        name: "cli".into(),
        started_at: 0,
    }
}

#[tokio::test]
async fn every_tool_answers_identically_to_empty_arguments() {
    let mut dispatcher = Dispatcher::new(Locker::open_in_memory().unwrap());
    let app = application();
    assert_eq!(TOOLS.len(), 25);
    for tool in TOOLS {
        let mut reply = dispatcher.call(&caller(), tool.name, &json!({}));
        let (status, mut body) = request(&app, tool.name, &json!({})).await;
        assert_eq!(status, rest::status_for(&reply), "{}", tool.name);
        // An empty upsert creates a property with a fresh ID in each locker,
        // which an empty property search then returns.
        if matches!(tool.name, "upsert_property" | "search_properties") {
            normalize(&mut body, &mut HashMap::new());
            normalize(&mut reply.body, &mut HashMap::new());
        }
        assert_eq!(body, reply.body, "{}", tool.name);
        match tool.name {
            "describe_schema" => assert_eq!(status, 200),
            "record_sales" => {
                assert_eq!(status, 422);
                assert_eq!(body["problems"][0]["code"], "missing_required");
                assert_eq!(body["problems"][0]["path"], "records");
            }
            _ => {}
        }
    }
}

fn typed() -> Result<Vec<Value>, Box<dyn std::error::Error>> {
    let mut locker = Locker::open_in_memory()?;
    let mut input = NewDocument::new("comps.pdf", "broker", "Example Brokerage");
    input.sha256 = Some("ab12".repeat(16));
    let document = locker.register_source_document(&input, false)?;
    let property =
        locker.upsert_property(&UpsertProperty::create(PropertyInput::at_address(ADDRESS)))?;
    let mut sale = NewSale::new(
        property.property_id.unwrap(),
        SourceReference::record(document.source_record_id.unwrap()),
        "USD".parse()?,
    );
    sale.close_date = Some("2025-03-14".parse()?);
    sale.close_price = Some("12500000.00".parse()?);
    let created = locker.record_sales(std::slice::from_ref(&sale), &BatchOptions::default())?;
    sale.close_price = Some("9000000.00".parse()?);
    sale.price_basis = PriceBasis::Allocated;
    let rejected = locker.record_sales(&[sale], &BatchOptions::default())?;
    let candidates = locker.find_property(&PropertyQuery {
        address: PropertyInput::at_address(SEARCH).address,
        ..Default::default()
    })?;
    let found = locker.search_records(&SearchQuery {
        kind: Some(Kind::Sale),
        ..Default::default()
    })?;
    let record = locker.get_record(Kind::Sale, created.results[0].id.as_ref().unwrap())?;
    Ok(vec![
        json!(document),
        json!(property),
        json!(created),
        json!(rejected),
        json!(candidates),
        json!(found),
        json!(record),
        json!(locker.describe_fields(Kind::Sale)),
    ])
}

enum Interface {
    Direct(Box<Dispatcher>),
    Http(Router),
}
impl Interface {
    async fn call(&mut self, name: &str, arguments: Value) -> Value {
        match self {
            Self::Direct(dispatcher) => {
                let reply = dispatcher.call(&caller(), name, &arguments);
                assert!(!reply.is_error, "{name}: {}", reply.body);
                reply.body
            }
            Self::Http(app) => {
                let (status, body) = request(app, name, &arguments).await;
                assert_eq!(status, 200, "{name}: {body}");
                body
            }
        }
    }

    async fn exercise(mut self) -> (Vec<Value>, Value) {
        let document = self
            .call(
                "register_source_document",
                json!({
                    "file_name":"comps.pdf",
                    "source_kind":"broker",
                    "source_name":"Example Brokerage",
                    "sha256":"ab12".repeat(16)
                }),
            )
            .await;
        let property = self
            .call("upsert_property", json!({"address":ADDRESS}))
            .await;
        let mut sale = json!({
            "source":{"source_record_id":document["source_record_id"]},
            "property_id":property["property_id"],
            "currency":"USD",
            "close_date":"2025-03-14",
            "close_price":"12500000.00"
        });
        let created = self.call("record_sales", json!({"records":[sale]})).await;
        sale["close_price"] = json!("9000000.00");
        sale["price_basis"] = json!("allocated");
        let rejected = self.call("record_sales", json!({"records":[sale]})).await;
        let candidates = self.call("find_property", json!({"address":SEARCH})).await;
        let found = self.call("search_records", json!({"kind":"sale"})).await;
        let record = self
            .call(
                "get_record",
                json!({"kind":"sale","id":created["results"][0]["id"]}),
            )
            .await;
        let fields = self.call("describe_fields", json!({"kind":"sale"})).await;
        sale["close_price"] = json!("12,500,000");
        sale["price_basis"] = json!("actual");
        let malformed = self.call("record_sales", json!({"records":[sale]})).await;
        (
            vec![
                document, property, created, rejected, candidates, found, record, fields,
            ],
            malformed,
        )
    }
}

fn normalize(value: &mut Value, ids: &mut HashMap<String, String>) {
    match value {
        Value::Object(object) => {
            object.retain(|key, _| !key.ends_with("_at"));
            for child in object.values_mut() {
                normalize(child, ids);
            }
        }
        Value::Array(items) => {
            for item in items {
                normalize(item, ids);
            }
        }
        Value::String(text) if text.parse::<Id>().is_ok() => {
            let next = ids.len() + 1;
            *text = ids
                .entry(text.clone())
                .or_insert_with(|| format!("<id {next}>"))
                .clone();
        }
        _ => {}
    }
}

#[tokio::test]
async fn three_ways_give_the_same_results() {
    let mut expected = typed().unwrap();
    assert_eq!(expected[2]["results"][0]["status"], "created");
    let rejected = &expected[3]["results"][0];
    assert_eq!(rejected["status"], "rejected");
    assert_eq!(rejected["problems"][0]["code"], "missing_required");
    assert_eq!(rejected["problems"][0]["path"], "records[0].portfolio");
    assert_eq!(expected[4]["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(expected[4]["candidates"][0]["reason"], "address");
    assert_eq!(expected[5]["count"], 1);
    assert_eq!(expected[6]["close_price"], "12500000.00");
    let (mut direct, bad) =
        Interface::Direct(Box::new(Dispatcher::new(Locker::open_in_memory().unwrap())))
            .exercise()
            .await;
    let (mut http, other) = Interface::Http(application()).exercise().await;
    assert_eq!(bad, other);
    assert_eq!(bad["results"][0]["problems"][0]["code"], "invalid_value");
    assert_eq!(
        bad["results"][0]["problems"][0]["path"],
        "records[0].close_price"
    );
    for replies in [&mut expected, &mut direct, &mut http] {
        let mut ids = HashMap::new();
        for reply in replies {
            normalize(reply, &mut ids);
        }
    }
    for ((expected, direct), http) in expected.iter().zip(direct).zip(http) {
        assert_eq!(expected, &direct);
        assert_eq!(expected, &http);
    }
}
