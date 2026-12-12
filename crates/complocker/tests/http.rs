#![cfg(feature = "mcp")]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
    response::Response,
};
use complocker::{
    Dispatcher, Locker,
    server::{ServerOptions, router},
};
use serde_json::{Value, json};
use tower::ServiceExt;

fn application(address: &str) -> Router {
    let dispatcher = Dispatcher::new(Locker::open_in_memory().unwrap());
    router(
        std::sync::Arc::new(std::sync::Mutex::new(dispatcher)),
        &ServerOptions {
            address: address.parse().unwrap(),
            token: "secret".into(),
        },
    )
}

fn initialize(name: &str) -> Value {
    json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":name,"version":"1"}
    }})
}

fn post(message: Value) -> Request<Body> {
    Request::post("/mcp")
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .body(Body::from(message.to_string()))
        .unwrap()
}

async fn body(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    let message = text
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .find(|data| !data.trim().is_empty())
        .unwrap_or(text);
    serde_json::from_str(message).unwrap_or_else(|_| panic!("{text}"))
}

#[tokio::test]
async fn http_checks_token_host_and_origin() {
    let application = application("127.0.0.1:7777");
    let valid = "Bearer secret";
    let local = "127.0.0.1:7777";
    for (host, authorization, origin, status) in [
        (local, "", "", 401),
        (local, "Bearer wrong!", "", 401),
        (local, "Bearer wrong", "https://example.com", 401),
        ("example.com", valid, "", 403),
        ("example.com", "", "", 403),
        ("localhost:7778", valid, "", 403),
        (local, valid, "https://example.com", 403),
        (local, valid, "https://localhost:7777", 403),
        (local, valid, "http://localhost:7778", 403),
        (local, valid, "http://example.com@localhost:7777", 403),
        (local, valid, "http://localhost:7777/path", 403),
        (local, valid, "http://localhost:7777", 200),
        ("localhost:7777", valid, "", 200),
        (local, valid, "", 200),
        ("[::1]:7777", valid, "http://[::1]:7777", 200),
    ] {
        let mut request = post(initialize("tester"));
        for (key, value) in [
            ("host", host),
            ("authorization", authorization),
            ("origin", origin),
        ] {
            if !value.is_empty() {
                request.headers_mut().insert(key, value.parse().unwrap());
            }
        }
        let router = if host.starts_with('[') {
            self::application("[::1]:7777")
        } else {
            application.clone()
        };
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), status, "{host} {origin}");
        if status != 200 {
            assert_eq!(body(response).await["problems"][0]["code"], "unauthorized");
        }
    }
    for (key, status) in [("host", 403), ("authorization", 401), ("origin", 403)] {
        let mut request = post(initialize("tester"));
        let headers = request.headers_mut();
        headers.insert("host", local.parse().unwrap());
        headers.insert("authorization", valid.parse().unwrap());
        headers.insert("origin", "http://localhost:7777".parse().unwrap());
        headers.append(key, "invalid".parse().unwrap());
        let response = application.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), status);
    }
}

async fn send(application: &Router, session: Option<&str>, message: Value) -> Response {
    let mut request = post(message);
    let headers = request.headers_mut();
    headers.insert("host", "localhost:7777".parse().unwrap());
    headers.insert("authorization", "Bearer secret".parse().unwrap());
    if let Some(session) = session {
        headers.insert("mcp-session-id", session.parse().unwrap());
        headers.insert("mcp-protocol-version", "2025-11-25".parse().unwrap());
    }
    application.clone().oneshot(request).await.unwrap()
}

async fn connect(application: &Router, name: &str) -> String {
    let response = send(application, None, initialize(name)).await;
    let session = response.headers()["mcp-session-id"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        body(response).await["result"]["protocolVersion"],
        "2025-11-25"
    );
    let ready = send(
        application,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    assert_eq!(ready.status(), 202);
    session
}

async fn call(application: &Router, session: &str, tool: &str, arguments: Value) -> Value {
    let message = json!({
        "jsonrpc":"2.0","id":2,"method":"tools/call",
        "params":{"name":tool,"arguments":arguments}
    });
    let response = send(application, Some(session), message).await;
    assert_eq!(response.status(), 200);
    let mut reply = body(response).await;
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    reply["result"]["structuredContent"].take()
}

#[tokio::test]
async fn two_http_clients_are_attributed_separately() {
    let application = application("127.0.0.1:7777");
    let first = connect(&application, "agent-a").await;
    let second = connect(&application, "agent-b").await;
    assert_ne!(first, second);
    let mut properties = vec![];
    for (session, name) in [(&first, "Midtown Tower"), (&second, "Downtown Hotel")] {
        let property = call(
            &application,
            session,
            "upsert_property",
            json!({"name":name}),
        )
        .await;
        let id = &property["property_id"];
        assert!(id.is_string(), "{property}");
        let persisted = call(
            &application,
            session,
            "get_record",
            json!({"kind":"property","id":id}),
        )
        .await;
        assert_eq!(persisted["name"], name);
        let source = json!({
            "file_name":format!("{name}.pdf"),"source_kind":"broker","source_name":"Example"
        });
        let document = call(&application, session, "register_source_document", source).await;
        let observation = json!({
            "property_id":id,
            "source":{"source_record_id":document["source_record_id"],"locator":"p. 1"},
            "as_of_date":"2025-01","method":"document",
            "structures":[{"kind":"building","year_built":1987}]
        });
        call(&application, session, "record_observation", observation).await;
        properties.push(id.clone());
    }
    assert_ne!(properties[0], properties[1]);
    for ((session, actor), id) in [(&first, "mcp:agent-a"), (&second, "mcp:agent-b")]
        .into_iter()
        .zip(properties)
    {
        let page = call(
            &application,
            session,
            "list_unverified",
            json!({"session":"current"}),
        )
        .await;
        assert_eq!(page["count"], 1, "{page}");
        assert_eq!(page["records"][0]["property_id"], id);
        assert_eq!(page["records"][0]["created_by"], actor);
    }
}
