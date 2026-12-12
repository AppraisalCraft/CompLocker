use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
};

pub struct Client {
    child: Child,
    output: BufReader<ChildStdout>,
    request_id: u32,
}

impl Client {
    pub fn spawn(database: &Path, client_name: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_complocker"))
            .arg("--database")
            .arg(database)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut client = Self {
            child,
            output,
            request_id: 0,
        };
        client.request("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":client_name,"version":"1"}}));
        client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        client
    }

    fn send(&mut self, message: Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.request_id += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.request_id,"method":method,"params":params}));
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let mut response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], self.request_id);
        assert!(response.get("result").is_some(), "{response}");
        response["result"].take()
    }

    pub fn call(&mut self, tool: &str, arguments: Value) -> (bool, Value) {
        let reply = self.request("tools/call", json!({"name":tool,"arguments":arguments}));
        let body = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        (reply["isError"].as_bool().unwrap(), body)
    }

    #[track_caller]
    pub fn ok(&mut self, tool: &str, arguments: Value) -> Value {
        let (error, body) = self.call(tool, arguments);
        assert!(!error, "{tool}: {body}");
        body
    }

    #[track_caller]
    pub fn batch(
        &mut self,
        tool: &str,
        records: &[Value],
        created: usize,
        skipped: usize,
        rejected: usize,
    ) -> Vec<Value> {
        let reply = self.ok(tool, json!({"records":records}));
        assert_eq!(
            reply["summary"],
            json!({"created":created,"skipped_duplicate":skipped,"rejected":rejected,"updated":0,"valid":0}),
            "{reply}"
        );
        let results = reply["results"].as_array().unwrap();
        assert_eq!(results.len(), records.len());
        results.clone()
    }

    pub fn get(&mut self, kind: &str, id: &Value) -> Value {
        let record = self.ok("get_record", json!({"kind":kind,"id":id}));
        assert_eq!(record["review_status"], "unverified");
        record
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.wait();
    }
}
