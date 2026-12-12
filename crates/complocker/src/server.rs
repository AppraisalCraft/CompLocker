//! rmcp 3.13.0: ServerHandler::get_info, list_tools and call_tool expose the
//! dispatcher via ServiceExt::serve(transport::stdio()) or StreamableHttpService::new
//! with LocalSessionManager. The HTTP service implements Tower Service and mounts
//! directly with axum 0.8 Router::route_service("/mcp", service).
//!
//! ProtocolVersion::KNOWN_VERSIONS includes 2024-11-05, 2025-03-26, 2025-06-18
//! and 2025-11-25 (initialize.clientInfo, held in Peer::peer_info per session).
//! HTTP identifies these sessions by Mcp-Session-Id. The 2026-07-28 revision
//! has no initialize and carries clientInfo in each request's _meta, exposed
//! by RequestContext.meta.client_info(). Stateless HTTP has no cross-request session.
//! Unnamed clients are mcp:unknown.

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    body::Body,
    http::{HeaderMap, HeaderValue, Request, StatusCode, header},
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tower_http::validate_request::{ValidateRequest, ValidateRequestHeaderLayer};

use crate::{Dispatcher, Problem, ProblemCode};

/// Dispatcher shared by requests on the same listener.
pub type SharedDispatcher = Arc<Mutex<Dispatcher>>;

/// Loopback binding and credentials for the HTTP adapters.
pub struct ServerOptions {
    /// Local address and port. Use port zero to select an available port.
    pub address: SocketAddr,
    /// Shared bearer token without the authorization scheme.
    pub token: String,
}

fn refused(status: StatusCode) -> Response {
    let problem = Problem {
        code: ProblemCode::Unauthorized,
        path: String::new(),
        message: "Request refused.".into(),
        expected: None,
        received: None,
        hint: Some("Send the bearer token from the same machine.".into()),
    };
    (status, Json(serde_json::json!({"problems":[problem]}))).into_response()
}

fn single(headers: &HeaderMap, name: header::HeaderName) -> Option<&HeaderValue> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    values.next().is_none().then_some(value)
}

/// Validate host, token and optional origin before dispatch.
pub fn guard(
    options: &ServerOptions,
) -> ValidateRequestHeaderLayer<
    impl ValidateRequest<Body, ResponseBody = Body> + Clone + Send + Sync + 'static,
> {
    let port = options.address.port();
    let hosts = ["127.0.0.1", "localhost", "[::1]"].map(|host| format!("{host}:{port}"));
    let origins = hosts.each_ref().map(|host| format!("http://{host}"));
    // Compare fixed-size digests even when the submitted token has a different length.
    let expected = Sha256::digest(format!("Bearer {}", options.token));
    let enabled = !options.token.trim().is_empty();
    ValidateRequestHeaderLayer::custom(move |request: &mut Request<Body>| {
        let headers = request.headers();
        if !single(headers, header::HOST)
            .is_some_and(|value| hosts.iter().any(|host| value == host))
        {
            return Err(refused(StatusCode::FORBIDDEN));
        }
        if !enabled
            || !single(headers, header::AUTHORIZATION).is_some_and(|value| {
                bool::from(
                    Sha256::digest(value.as_bytes())
                        .as_slice()
                        .ct_eq(expected.as_slice()),
                )
            })
        {
            return Err(refused(StatusCode::UNAUTHORIZED));
        }
        // Match only serialized origins. Paths, credentials and other URL parts are invalid.
        if headers.contains_key(header::ORIGIN)
            && !single(headers, header::ORIGIN).is_some_and(|value| {
                origins
                    .iter()
                    .any(|origin| value.as_bytes().eq_ignore_ascii_case(origin.as_bytes()))
            })
        {
            return Err(refused(StatusCode::FORBIDDEN));
        }
        Ok(())
    })
}

/// Mount the enabled HTTP interfaces behind the shared request guard.
pub fn router(dispatcher: SharedDispatcher, options: &ServerOptions) -> Router {
    let router = Router::new();
    #[cfg(feature = "rest")]
    let router = router.fallback(crate::rest::not_found).nest(
        "/v1",
        crate::rest::routes(
            dispatcher.clone(),
            complocker_core::clock::now_milliseconds(),
        ),
    );
    #[cfg(feature = "mcp")]
    let router = router.route_service("/mcp", crate::mcp::service(dispatcher));
    router.layer(guard(options))
}

/// Bind a loopback listener and serve every enabled HTTP interface.
pub async fn serve_http(dispatcher: Dispatcher, options: ServerOptions) -> anyhow::Result<()> {
    serve_with(dispatcher, options, router).await
}

/// Serve only MCP, even when the REST feature is enabled.
#[cfg(feature = "mcp")]
pub async fn serve_mcp_http(dispatcher: Dispatcher, options: ServerOptions) -> anyhow::Result<()> {
    serve_with(dispatcher, options, |dispatcher, options| {
        Router::new()
            .route_service("/mcp", crate::mcp::service(dispatcher))
            .layer(guard(options))
    })
    .await
}

async fn serve_with(
    dispatcher: Dispatcher,
    mut options: ServerOptions,
    build: fn(SharedDispatcher, &ServerOptions) -> Router,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        options.address.ip().is_loopback(),
        "Expected a loopback address"
    );
    anyhow::ensure!(!options.token.trim().is_empty(), "Expected a bearer token");
    let listener = tokio::net::TcpListener::bind(options.address).await?;
    options.address = listener.local_addr()?;
    eprintln!("Listening on http://{}", options.address);
    let application = build(Arc::new(Mutex::new(dispatcher)), &options);
    axum::serve(listener, application).await?;
    Ok(())
}
