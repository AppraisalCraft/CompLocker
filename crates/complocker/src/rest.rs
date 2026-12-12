//! REST routes over the shared tool dispatcher.

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, FromRequest, Query, Request},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::any,
};
use complocker_core::data_dictionary::NOTICE;
use schemars::{JsonSchema, generate::SchemaSettings};
use serde_json::{Value, json};

use crate::{
    ActorKind, CONTRACT_VERSION, Caller, Problem, ProblemCode, Route, TOOLS, ToolReply, ToolSpec,
    server::SharedDispatcher,
};

/// Mount below /v1, behind the same request checks as MCP.
pub fn routes(dispatcher: SharedDispatcher, started_at: i64) -> Router {
    let mut router = Router::new();
    for tool in TOOLS {
        let dispatcher = dispatcher.clone();
        router = router.route(
            &format!("/{}", tool.name),
            any(move |request| execute(dispatcher, tool, started_at, request)),
        );
    }
    router
        .route(
            "/openapi.json",
            any(move |method: Method| document(dispatcher, method)),
        )
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
}

pub(crate) async fn not_found() -> Response {
    response(ToolReply::problem(
        ProblemCode::NotFound,
        "tool",
        "Tool not found.",
    ))
}

/// HTTP status for a completed tool call, including partially accepted batches.
pub fn status_for(reply: &ToolReply) -> u16 {
    if !reply.is_error {
        return 200;
    }
    if reply.internal {
        return 500;
    }
    match reply.body["problems"][0]["code"].as_str() {
        Some("internal") => 500,
        Some("tool_disabled") => 403,
        Some("not_found") => 404,
        Some(
            "stale_revision" | "locator_conflict" | "possible_duplicate" | "property_ambiguous",
        ) => 409,
        _ => 422,
    }
}

fn response(reply: ToolReply) -> Response {
    (
        StatusCode::from_u16(status_for(&reply)).unwrap(),
        Json(reply.body),
    )
        .into_response()
}

fn invalid(status: StatusCode, path: &str, message: &str) -> Response {
    (
        status,
        Json(ToolReply::problem(ProblemCode::InvalidValue, path, message).body),
    )
        .into_response()
}

fn client(headers: &HeaderMap) -> String {
    let name: String = headers
        .get("x-client-name")
        .and_then(|value| std::str::from_utf8(value.as_bytes()).ok())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .take(64)
        .collect();
    if name.is_empty() {
        "rest:unknown".into()
    } else {
        format!("rest:{name}")
    }
}

async fn execute(
    dispatcher: SharedDispatcher,
    tool: &'static ToolSpec,
    started_at: i64,
    request: Request,
) -> Response {
    let method = match tool.route {
        Route::Get => Method::GET,
        Route::Post => Method::POST,
    };
    if request.method() != method {
        return method_not_allowed(method);
    }
    let caller = Caller {
        kind: ActorKind::Rest,
        name: client(request.headers()),
        started_at,
    };
    let arguments = match tool.route {
        Route::Get => query_arguments(tool, &request),
        Route::Post => body_arguments(request).await,
    };
    let arguments = match arguments {
        Ok(arguments) => arguments,
        Err(failure) => return failure,
    };
    match tokio::task::spawn_blocking(move || {
        dispatcher
            .lock()
            .ok()
            .map(|mut dispatcher| dispatcher.call(&caller, tool.name, &arguments))
    })
    .await
    {
        Ok(Some(reply)) => response(reply),
        _ => internal_error(),
    }
}

fn has_type(schema: &Value, kind: &str) -> bool {
    schema["type"] == kind
        || schema["type"]
            .as_array()
            .is_some_and(|types| types.iter().any(|value| value == kind))
        || schema["anyOf"]
            .as_array()
            .is_some_and(|options| options.iter().any(|option| has_type(option, kind)))
}

fn query_arguments(tool: &ToolSpec, request: &Request) -> Result<Value, Response> {
    let Query(parameters) = Query::<Vec<(String, String)>>::try_from_uri(request.uri())
        .map_err(|_| invalid(StatusCode::BAD_REQUEST, "", "Invalid query string."))?;
    let schema = (tool.input_schema)();
    let mut arguments = serde_json::Map::new();
    for (key, value) in parameters {
        if arguments.contains_key(&key) {
            return Err(invalid(
                StatusCode::BAD_REQUEST,
                &key,
                "Supply a single value for this parameter.",
            ));
        }
        let property = &schema["properties"][&key];
        let value = if has_type(property, "integer") {
            value
                .parse::<i64>()
                .map(Value::from)
                .map_err(|_| invalid(StatusCode::BAD_REQUEST, &key, "Expected an integer."))?
        } else if has_type(property, "boolean") {
            value
                .parse::<bool>()
                .map(Value::from)
                .map_err(|_| invalid(StatusCode::BAD_REQUEST, &key, "Expected a boolean."))?
        } else {
            Value::String(value)
        };
        arguments.insert(key, value);
    }
    Ok(Value::Object(arguments))
}

async fn body_arguments(request: Request) -> Result<Value, Response> {
    let mut types = request.headers().get_all(header::CONTENT_TYPE).iter();
    if !types
        .next()
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
        || types.next().is_some()
    {
        return Err(invalid(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "",
            "Expected application/json.",
        ));
    }
    let bytes = Bytes::from_request(request, &())
        .await
        .map_err(|error| invalid(error.status(), "", "Unable to read JSON body within 8 MiB."))?;
    serde_json::from_slice::<serde_json::Map<String, Value>>(&bytes)
        .map(Value::Object)
        .map_err(|_| invalid(StatusCode::BAD_REQUEST, "", "Expected a JSON object."))
}

fn internal_error() -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ToolReply::problem(ProblemCode::Internal, "", "Unable to complete the request.").body),
    )
        .into_response()
}

fn method_not_allowed(method: Method) -> Response {
    let mut failure = invalid(StatusCode::METHOD_NOT_ALLOWED, "", "Method not allowed.");
    failure
        .headers_mut()
        .insert(header::ALLOW, method.as_str().parse().unwrap());
    failure
}

async fn document(dispatcher: SharedDispatcher, method: Method) -> Response {
    if method != Method::GET {
        return method_not_allowed(Method::GET);
    }
    match tokio::task::spawn_blocking(move || {
        let settings = dispatcher.lock().ok()?.locker().get_settings();
        Some(match settings {
            Ok(settings) if settings.rest_enabled => Json(openapi(TOOLS)).into_response(),
            Ok(_) => response(ToolReply::problem(
                ProblemCode::ToolDisabled,
                "",
                "REST is disabled.",
            )),
            Err(error) => response(error.into()),
        })
    })
    .await
    {
        Ok(Some(response)) => response,
        _ => internal_error(),
    }
}

#[derive(JsonSchema, serde::Serialize)]
struct Problems {
    problems: Vec<Problem>,
}

/// Describe the REST operations and their shared JSON Schema definitions.
pub fn openapi(tools: &[ToolSpec]) -> Value {
    let mut generator = SchemaSettings::draft2020_12()
        .for_serialize()
        .with(|settings| {
            settings.definitions_path = "#/components/schemas/".into();
        })
        .into_generator();
    let problems = generator.subschema_for::<Problems>();
    let mut paths = json!({});
    for tool in tools {
        let (arguments, reply) = (tool.describe)(&mut generator);
        let mut operation = json!({
            "operationId": tool.name,
            "summary": tool.description,
            "x-writes": tool.writes,
            "security": [{"bearerAuth": []}],
            "responses": {
                "200": {"description": "Tool reply", "content": {"application/json": {"schema": reply}}},
                "default": {"description": "Problems", "content": {"application/json": {"schema": problems}}}
            }
        });
        let method = match tool.route {
            Route::Post => {
                operation["requestBody"] = json!({
                    "required": true,
                    "content": {"application/json": {"schema": arguments}}
                });
                "post"
            }
            Route::Get => {
                operation["parameters"] = query_parameters(arguments.as_value());
                "get"
            }
        };
        paths[format!("/v1/{}", tool.name)][method] = operation;
    }
    json!({
        "openapi": "3.1.0",
        "info": {"title": "CompLocker", "version": CONTRACT_VERSION, "description": NOTICE},
        "paths": paths,
        "components": {
            "schemas": generator.definitions(),
            "securitySchemes": {"bearerAuth": {"type": "http", "scheme": "bearer"}}
        }
    })
}

fn query_parameters(arguments: &Value) -> Value {
    let required = arguments["required"].as_array();
    arguments["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, schema)| {
            json!({
                "name": name,
                "in": "query",
                "schema": schema,
                "required": required.is_some_and(|names| names.iter().any(|field| field == name))
            })
        })
        .collect()
}
