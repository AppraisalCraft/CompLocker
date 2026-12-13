use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
};

use complocker::TOOLS;
use serde_json::{Value, json};

fn command(database: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_complocker"));
    command.arg("--database").arg(database);
    command
}

struct Client {
    child: Child,
    output: BufReader<ChildStdout>,
}

impl Client {
    fn spawn(database: &Path) -> Self {
        let mut child = command(database)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self { child, output }
    }

    fn start(database: &Path) -> Self {
        let mut client = Self::spawn(database);
        let server = client.request(
            1,
            "initialize",
            json!({
                "protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":"scripted-client","version":"1"}
            }),
        );
        assert_eq!(
            server["capabilities"]["experimental"]["complocker"]["contract_version"],
            "1.0"
        );
        assert_eq!(server["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
        client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        client
    }

    fn send(&mut self, message: Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    fn request(&mut self, id: u32, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}));
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let mut response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], id);
        assert!(response.get("result").is_some(), "{response}");
        response["result"].take()
    }

    fn describe(&mut self, error: bool) -> Value {
        let result = self.request(
            3,
            "tools/call",
            json!({"name":"describe_schema","arguments":{}}),
        );
        assert_eq!(result["isError"], error);
        assert_eq!(result["content"].as_array().unwrap().len(), 1);
        assert_eq!(result["content"][0]["type"], "text");
        let body: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(result["structuredContent"], body);
        body
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.wait();
    }
}

#[test]
fn stdio_lists_all_tools_and_answers_a_call() {
    let directory = tempfile::tempdir().unwrap();
    let mut client = Client::start(&directory.path().join("database"));
    let page = client.request(2, "tools/list", json!({}));
    let tools = page["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 25);
    for spec in TOOLS {
        let tool = tools.iter().find(|tool| tool["name"] == spec.name).unwrap();
        assert_eq!(tool["description"], spec.description);
        assert_eq!(tool["inputSchema"], (spec.input_schema)());
        assert_eq!(tool["outputSchema"], (spec.reply_schema)());
    }
    assert!(client.describe(false)["kinds"].is_array());
    drop(client);
    let mut modern = Client::spawn(&directory.path().join("database"));
    let result = modern.request(
        1,
        "tools/call",
        json!({
            "name":"describe_schema","arguments":{},
            "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28",
                "io.modelcontextprotocol/clientCapabilities":{}}
        }),
    );
    assert_eq!(result["structuredContent"]["contract_version"], "1.0");
}

#[test]
fn stdio_reports_disabled_server() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("database");
    for key in ["mcp.enabled", "writes", "tool.upsert_property"] {
        assert!(
            command(&database)
                .args(["settings", "set", key, "off"])
                .status()
                .unwrap()
                .success()
        );
    }
    let output = command(&database)
        .args(["settings", "show"])
        .output()
        .unwrap();
    let settings: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(settings["mcp_enabled"], false);
    assert_eq!(settings["writes"], false);
    assert_eq!(settings["tools"]["upsert_property"], false);
    assert_eq!(
        Client::start(&database).describe(true)["problems"][0]["code"],
        "tool_disabled"
    );
}

#[test]
fn mcp_refuses_non_loopback_http() {
    let directory = tempfile::tempdir().unwrap();
    let output = command(&directory.path().join("database"))
        .args(["mcp", "--http", "0.0.0.0:7777", "--token", "t"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("loopback"));
}
