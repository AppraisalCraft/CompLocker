//! Serve the tool table over MCP.

use std::sync::{Arc, Mutex};

use complocker_core::clock::now_milliseconds;
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, JsonObject,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    transport::{
        stdio,
        streamable_http_server::{StreamableHttpService, session::local::LocalSessionManager},
    },
};
use serde_json::Value;

use crate::{ActorKind, CONTRACT_VERSION, Caller, Dispatcher, TOOLS, server::SharedDispatcher};

struct Session {
    dispatcher: SharedDispatcher,
    started_at: i64,
}

impl Session {
    fn new(dispatcher: SharedDispatcher) -> Self {
        Self {
            dispatcher,
            started_at: now_milliseconds(),
        }
    }

    fn caller(&self, context: &RequestContext<RoleServer>) -> Caller {
        // Keep the handshake identity fixed even if a legacy request sends metadata.
        let client = match context.peer.peer_info() {
            Some(peer) if peer.protocol_version.has_initialize() => Some(peer.client_info.clone()),
            _ => context.meta.client_info(),
        };
        let name = client
            .map(|client| client.name)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "unknown".into());
        Caller {
            kind: ActorKind::Mcp,
            name: format!("mcp:{name}"),
            started_at: self.started_at,
        }
    }
}

fn schema(generate: fn() -> Value) -> Result<JsonObject, ErrorData> {
    match generate() {
        Value::Object(schema) => Ok(schema),
        _ => Err(ErrorData::internal_error("Invalid tool schema", None)),
    }
}

impl ServerHandler for Session {
    fn get_info(&self) -> ServerConfig {
        let mut capabilities = ServerCapabilities::builder().enable_tools().build();
        let contract =
            JsonObject::from_iter([("contract_version".into(), CONTRACT_VERSION.into())]);
        capabilities.experimental = Some([("complocker".into(), contract)].into());
        ServerConfig::new(capabilities).with_server_info(Implementation::new(
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION"),
        ))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let mut tools = Vec::with_capacity(TOOLS.len());
        for spec in TOOLS {
            let mut tool = Tool::new(spec.name, spec.description, schema(spec.input_schema)?);
            tool.output_schema = Some(Arc::new(schema(spec.reply_schema)?));
            tools.push(tool);
        }
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let caller = self.caller(&context);
        let dispatcher = self.dispatcher.clone();
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let reply = tokio::task::spawn_blocking(move || {
            let mut dispatcher = dispatcher
                .lock()
                .map_err(|_| ErrorData::internal_error("Dispatcher unavailable", None))?;
            Ok::<_, ErrorData>(dispatcher.call(&caller, &request.name, &arguments))
        })
        .await
        .map_err(|_| ErrorData::internal_error("Tool execution failed", None))??;
        let result = if reply.is_error {
            CallToolResult::structured_error(reply.body)
        } else {
            CallToolResult::structured(reply.body)
        };
        Ok(result.into())
    }
}

/// Serve a single MCP session over standard input and output.
pub async fn serve_stdio(dispatcher: Dispatcher) -> anyhow::Result<()> {
    let session = Session::new(Arc::new(Mutex::new(dispatcher)));
    session.serve(stdio()).await?.waiting().await?;
    Ok(())
}

/// Build the MCP HTTP service for mounting behind the loopback request guard.
pub fn service(
    dispatcher: SharedDispatcher,
) -> StreamableHttpService<impl ServerHandler, LocalSessionManager> {
    StreamableHttpService::new(
        move || Ok(Session::new(dispatcher.clone())),
        Arc::new(LocalSessionManager::default()),
        Default::default(),
    )
}
