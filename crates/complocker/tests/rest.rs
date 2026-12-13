#![cfg(all(feature = "rest", not(target_arch = "wasm32")))]

use axum::{
    Router,
    body::Body,
    http::{Request, header},
};
use complocker::{
    ActorKind, Caller, Dispatcher, Locker, Route, TOOLS,
    server::{ServerOptions, SharedDispatcher, router},
};
use complocker_store::{Store, UnverifiedFilter};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

fn application(locker: Locker) -> (Router, SharedDispatcher) {
    let dispatcher = SharedDispatcher::new(Dispatcher::new(locker).into());
    let options = ServerOptions {
        address: "127.0.0.1:4567".parse().unwrap(),
        token: "secret".into(),
    };
    (router(dispatcher.clone(), &options), dispatcher)
}

fn app() -> Router {
    application(Locker::open_in_memory().unwrap()).0
}

fn request(method: &str, path: &str, body: impl Into<Body>) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(format!("/v1/{path}"))
        .header(header::HOST, "localhost:4567")
        .header(header::AUTHORIZATION, "Bearer secret")
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.into())
        .unwrap()
}

async fn send(app: &Router, request: Request<Body>, status: u16) -> Value {
    let path = request.uri().to_string();
    let response = app.clone().oneshot(request).await.unwrap();
    let actual = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual, status, "{path}: {body}");
    if status >= 400 {
        assert!(body["problems"][0]["message"].is_string(), "{body}");
    }
    body
}

async fn get(app: &Router, path: &str, status: u16) -> Value {
    send(app, request("GET", path, ""), status).await
}

async fn post(app: &Router, path: &str, input: Value, status: u16) -> Value {
    send(app, request("POST", path, input.to_string()), status).await
}

fn problem(body: Value, code: &str, path: &str) {
    let first = &body["problems"][0];
    assert_eq!(first["code"], code, "{body}");
    assert_eq!(first["path"], path, "{body}");
}

#[tokio::test]
async fn every_tool_has_exactly_one_route() {
    let app = app();
    assert_eq!(TOOLS.len(), 25);
    for tool in TOOLS {
        let (method, other) = match tool.name {
            "describe_schema" | "describe_fields" | "get_settings" | "get_record"
            | "list_unverified" | "list_areas" | "get_area" => {
                assert_eq!(tool.route, Route::Get);
                ("GET", "POST")
            }
            _ => {
                assert_eq!(tool.route, Route::Post);
                ("POST", "GET")
            }
        };
        let response = app
            .clone()
            .oneshot(request(method, tool.name, "{}"))
            .await
            .unwrap();
        assert!(
            matches!(response.status().as_u16(), 200 | 422),
            "{}: {}",
            tool.name,
            response.status()
        );
        let response = app
            .clone()
            .oneshot(request(other, tool.name, "{}"))
            .await
            .unwrap();
        assert_eq!(response.status(), 405);
        assert_eq!(response.headers()[header::ALLOW], method);
        let body: Value =
            serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert!(body["problems"][0]["code"].is_string());
    }
    problem(get(&app, "verify_record", 404).await, "not_found", "tool");
}

#[tokio::test]
async fn get_reads_query_parameters() {
    let app = app();
    let fields = get(&app, "describe_fields?kind=sale", 200).await;
    assert_eq!(fields["kind"], "sale");
    assert!(
        fields["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|field| field["path"] == "close_price")
    );
    problem(
        get(&app, "describe_fields?kind=nonsense", 422).await,
        "invalid_value",
        "kind",
    );
    let boundary = json!({"type": "Polygon",
        "coordinates": [[[-84.3, 33.0], [-83.3, 33.0], [-83.3, 34.0], [-84.3, 33.0]]]});
    let saved = post(
        &app,
        "save_area",
        json!({"name": "Decatur City Schools", "boundary": boundary}),
        200,
    )
    .await;
    let view = get(&app, "get_area?name=Decatur%20City%20Schools", 200).await;
    assert_eq!(view["id"], saved["id"]);
    assert_eq!(view["boundary"]["type"], "MultiPolygon");
    problem(
        get(&app, "get_area?name=Nowhere", 404).await,
        "not_found",
        "name",
    );
    get(&app, "list_unverified?limit=5", 200).await;
    problem(
        get(&app, "list_unverified?limit=five", 400).await,
        "invalid_value",
        "limit",
    );
}

async fn sale(app: &Router) -> Value {
    let source = post(
        app,
        "register_source_document",
        json!({"file_name":"comps.pdf","source_kind":"broker","source_name":"Example Brokerage"}),
        200,
    )
    .await;
    let property = post(
        app,
        "upsert_property",
        json!({"address":"500 Main St, Springfield, IL 62701"}),
        200,
    )
    .await;
    json!({"property_id":property["property_id"],"source":{"source_record_id":source["source_record_id"],"locator":"page 1"},"currency":"USD","close_price":"12500000.00","close_date":"2025-03-14"})
}

#[tokio::test]
async fn post_writes_a_batch_as_a_rest_actor() {
    let long_name = "a".repeat(65);
    let shortened = format!("rest:{}", "a".repeat(64));
    for (client, name) in [
        (Some("script-a"), "rest:script-a"),
        (None, "rest:unknown"),
        (Some(long_name.as_str()), shortened.as_str()),
        (Some(" s/cr!ipt.a_b- "), "rest:script.a_b-"),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("locker.sqlite");
        let (app, _) = application(Locker::open(&path).unwrap());
        let mut write = request(
            "POST",
            "record_sales",
            json!({"records":[sale(&app).await]}).to_string(),
        );
        if let Some(value) = client {
            write
                .headers_mut()
                .insert("x-client-name", value.parse().unwrap());
        }
        let reply = send(&app, write, 200).await;
        let result = &reply["results"][0];
        assert_eq!(result["status"], "created", "{reply}");
        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        let actor = store.actor(ActorKind::Rest, name).unwrap();
        let records = store
            .list_unverified(&UnverifiedFilter {
                created_by: Some(actor),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["id"], result["id"]);
        assert_eq!(records[0]["created_by"], name);
        assert_eq!(records[0]["review_status"], "unverified");
    }
}

#[tokio::test]
async fn a_batch_with_a_bad_record_is_still_200() {
    let app = app();
    let valid = sale(&app).await;
    let mut bad = valid.clone();
    bad["close_price"] = json!("12,500,000");
    let batch = post(&app, "record_sales", json!({"records":[valid,bad]}), 200).await;
    assert_eq!(batch["results"][0]["status"], "created");
    assert_eq!(batch["results"][1]["status"], "rejected");
    problem(
        batch["results"][1].clone(),
        "invalid_value",
        "records[1].close_price",
    );
    let rejected = post(&app, "record_sales", json!({"records":[bad]}), 200).await;
    assert_eq!(rejected["results"][0]["status"], "rejected");
}

#[tokio::test]
async fn problems_map_to_status_codes() {
    let app = app();
    for body in ["{not json", "[]", "null"] {
        problem(
            send(&app, request("POST", "find_property", body), 400).await,
            "invalid_value",
            "",
        );
    }
    let mut plain = request("POST", "find_property", "{}");
    plain
        .headers_mut()
        .insert(header::CONTENT_TYPE, "text/plain".parse().unwrap());
    send(&app, plain, 415).await;
    let mut no_type = request("POST", "find_property", "{}");
    no_type.headers_mut().remove(header::CONTENT_TYPE);
    send(&app, no_type, 415).await;
    let mut boundary = request(
        "POST",
        "find_property",
        String::from("{}") + &" ".repeat(8 * 1024 * 1024 - 2),
    );
    boundary.headers_mut().insert(
        header::CONTENT_TYPE,
        "application/json; charset=utf-8".parse().unwrap(),
    );
    problem(send(&app, boundary, 422).await, "missing_required", "");

    send(
        &app,
        request("POST", "find_property", " ".repeat(9 * 1024 * 1024)),
        413,
    )
    .await;
    let missing = get(
        &app,
        "get_record?kind=sale&id=01938833-4000-7000-8000-000000000000",
        404,
    )
    .await;
    assert_eq!(missing["problems"][0]["code"], "not_found");
    problem(
        post(
            &app,
            "upsert_property",
            json!({"name":"Building","condition":"C3"}),
            422,
        )
        .await,
        "not_a_fact",
        "condition",
    );
    problem(
        post(&app, "find_property", json!({}), 422).await,
        "missing_required",
        "",
    );
    let reply = post(
        &app,
        "record_sales",
        json!({"records":[sale(&app).await]}),
        200,
    )
    .await;
    let patch = json!({"kind":"sale","id":reply["results"][0]["id"],"revision":1,"patch":{"close_price":"12400000.00"}});
    post(&app, "update_record", patch.clone(), 200).await;
    problem(
        post(&app, "update_record", patch, 409).await,
        "stale_revision",
        "revision",
    );
    for error in [
        complocker::Error::Database("private".into()),
        complocker::Error::Migration("private".into()),
    ] {
        let reply = complocker::ToolReply::from(error);
        assert!(reply.internal);
        assert_eq!(complocker::rest::status_for(&reply), 500);
        assert!(!reply.body.to_string().contains("private"));
        problem(reply.body, "internal", "");
    }
}

#[tokio::test]
async fn rest_sits_behind_the_same_checks() {
    let app = app();
    for (header, value, status) in [
        (header::AUTHORIZATION, None, 401),
        (header::AUTHORIZATION, Some("Bearer wrong"), 401),
        (header::HOST, Some("example.com"), 403),
        (header::ORIGIN, Some("https://example.com"), 403),
        (header::ORIGIN, Some("http://localhost:4567"), 200),
    ] {
        let mut read = request("GET", "describe_schema", "");
        read.headers_mut().remove(&header);
        if let Some(value) = value {
            read.headers_mut().insert(header, value.parse().unwrap());
        }
        let body = send(&app, read, status).await;
        if status != 200 {
            assert_eq!(
                body["problems"][0]["hint"],
                "Send the bearer token from the same machine."
            );
            problem(body, "unauthorized", "");
        }
    }
    get(&app, "describe_schema", 200).await;
}

#[tokio::test]
async fn switches_apply_to_rest() {
    let (app, dispatcher) = application(Locker::open_in_memory().unwrap());
    let set = |key: &str, on: bool| {
        dispatcher
            .lock()
            .unwrap()
            .locker()
            .set_setting(key, on)
            .unwrap()
    };
    set("rest.enabled", false);
    problem(get(&app, "describe_schema", 403).await, "tool_disabled", "");
    let caller = Caller {
        kind: ActorKind::Mcp,
        name: "mcp:client".into(),
        started_at: 0,
    };
    assert!(
        !dispatcher
            .lock()
            .unwrap()
            .call(&caller, "describe_schema", &json!({}))
            .is_error
    );
    set("rest.enabled", true);
    set("mcp.enabled", false);
    get(&app, "describe_schema", 200).await;
    set("remote.writes", false);
    problem(
        post(&app, "record_sales", json!({}), 403).await,
        "tool_disabled",
        "",
    );
    get(&app, "describe_schema", 200).await;
    set("remote.tool.search_records", false);
    problem(
        post(&app, "search_records", json!({}), 403).await,
        "tool_disabled",
        "",
    );
}

#[tokio::test]
async fn unknown_paths_return_problems_outside_the_version_prefix() {
    let mut unknown = request("GET", "unknown", "");
    *unknown.uri_mut() = "/unknown".parse().unwrap();
    problem(send(&app(), unknown, 404).await, "not_found", "tool");
}

#[tokio::test]
async fn repeated_scalar_parameters_are_ambiguous() {
    problem(
        get(&app(), "describe_fields?kind=sale&kind=lease", 400).await,
        "invalid_value",
        "kind",
    );
}

#[test]
fn internal_encoding_failure_is_a_server_error() {
    let reply = complocker::ToolReply {
        is_error: true,
        internal: false,
        body: json!({"problems":[{"code":"internal"}]}),
    };
    assert_eq!(complocker::rest::status_for(&reply), 500);
}
