use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
    time::Duration,
};

fn command(directory: &tempfile::TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_complocker"));
    command
        .current_dir(directory)
        .env_remove("COMPLOCKER_TOKEN");
    command
}

#[test]
fn call_runs_one_tool() {
    let directory = tempfile::tempdir().unwrap();
    let call = |arguments: &[&str], input: &str, status: i32| -> Value {
        let mut child = command(&directory)
            .arg("call")
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(status));
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let fields = ["describe_fields", "--arguments", r#"{"kind":"sale"}"#];
    assert_eq!(call(&fields, "", 0)["kind"], "sale");
    assert_eq!(
        call(&["describe_fields"], r#"{"kind":"nonsense"}"#, 1)["problems"][0]["code"],
        "invalid_value"
    );
    let unknown = call(&["verify_record"], "", 1);
    assert_eq!(unknown["problems"][0]["code"], "not_found");
    assert_eq!(unknown["problems"][0]["path"], "tool");
    let document = call(
        &["register_source_document"],
        r#"{"file_name":"sales.pdf","source_kind":"broker","source_name":"Example Brokerage"}"#,
        0,
    );
    let property = call(&["upsert_property"], r#"{"address":"500 Main St"}"#, 0);
    let sale = json!({
        "property_id":property["property_id"],
        "source":{"source_record_id":document["source_record_id"]},
        "currency":"USD", "close_date":"2025-03-14"
    });
    let result = call(&["record_sales"], &json!({"records":[sale]}).to_string(), 0);
    assert_eq!(result["results"][0]["status"], "created");
    let pending = call(&["list_unverified"], "", 0);
    assert_eq!(pending["records"][0]["created_by"], "cli");
    for key in [
        "mcp.enabled",
        "rest.enabled",
        "writes",
        "tool.describe_fields",
    ] {
        assert!(
            command(&directory)
                .args(["settings", "set", key, "off"])
                .status()
                .unwrap()
                .success()
        );
        if key == "writes" {
            assert_eq!(call(&fields, "", 0)["kind"], "sale");
            assert_eq!(
                call(&["record_sales"], "{}", 1)["problems"][0]["code"],
                "tool_disabled"
            );
        }
    }
    assert_eq!(call(&fields, "", 1)["problems"][0]["code"], "tool_disabled");
}

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn serve_exposes_both_interfaces_on_one_port() {
    let directory = tempfile::tempdir().unwrap();
    for token_from_environment in [false, true] {
        let mut start = command(&directory);
        start.args(["serve", "--address", "127.0.0.1:0"]);
        if token_from_environment {
            start.env("COMPLOCKER_TOKEN", "t");
        } else {
            start.args(["--token", "t"]);
        }
        let mut server = Server(start.stderr(Stdio::piped()).spawn().unwrap());
        let line = BufReader::new(server.0.stderr.take().unwrap())
            .lines()
            .next()
            .unwrap()
            .unwrap();
        let address = line.strip_prefix("Listening on http://").unwrap();
        let request = |method: &str, path: &str, body: &str| {
            let mut stream = TcpStream::connect(address).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            write!(
                stream,
                "{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\
                 Authorization: Bearer t\r\nContent-Type: application/json\r\n\
                 Accept: application/json, text/event-stream\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            assert!(response.starts_with("HTTP/1.1 200 "), "{response}");
            response.split_once("\r\n\r\n").unwrap().1.to_owned()
        };
        let schema: Value =
            serde_json::from_str(&request("GET", "/v1/describe_schema", "")).unwrap();
        assert_eq!(schema["contract_version"], "1.0");
        request("GET", "/v1/openapi.json", "");
        let initialize = json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{
            "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"tester","version":"1"}
        }});
        assert!(request("POST", "/mcp", &initialize.to_string()).contains("serverInfo"));
    }
}

#[test]
fn serve_refuses_unsafe_starts() {
    let directory = tempfile::tempdir().unwrap();
    for arguments in [
        &["0.0.0.0:7878", "--token", "t"][..],
        &["127.0.0.1:0"],
        &["127.0.0.1:0", "--token", " "],
    ] {
        let output = command(&directory)
            .args(["serve", "--address"])
            .args(arguments)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
    }
}
