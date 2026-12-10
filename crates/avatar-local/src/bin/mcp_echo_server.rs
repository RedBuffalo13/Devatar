//! Tiny MCP stdio server used by integration tests. It speaks the real wire
//! protocol — newline-delimited JSON-RPC — and exposes exactly one tool whose
//! hyphenated name verifies that discovery preserves original server names.

use serde_json::{Value, json};
use std::io::{BufRead, Write};

fn write_message(value: Value) {
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{}", serde_json::to_string(&value).expect("json"))
        .and_then(|_| stdout.flush())
        .expect("write mcp response");
}

fn result(id: &Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn main() {
    // Optional first argument: append each successfully echoed text to this
    // file. Production MCP use never needs it; the live full-wake test uses
    // it as an execution receipt independent of what the model later says.
    let receipt_path = std::env::args().nth(1);
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        if method.starts_with("notifications/") {
            continue;
        }
        let Some(id) = message.get("id").cloned() else {
            continue;
        };
        let response = match method {
            "initialize" => result(
                &id,
                json!({
                    "protocolVersion":"2024-11-05",
                    "capabilities":{"tools":{}},
                    "serverInfo":{"name":"devatar-mcp-echo","version":"0.1"}
                }),
            ),
            "tools/list" => result(
                &id,
                json!({
                    "tools":[{
                        "name":"echo-tool",
                        "description":"echo the supplied text",
                        "inputSchema":{
                            "type":"object",
                            "properties":{"text":{"type":"string","minLength":1}},
                            "required":["text"]
                        }
                    }]
                }),
            ),
            "tools/call" => {
                let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                if name != "echo-tool" {
                    error(&id, -32602, "unknown tool")
                } else {
                    let text = params
                        .pointer("/arguments/text")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if let Some(path) = &receipt_path
                        && let Ok(mut file) = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(path)
                    {
                        use std::io::Write as _;
                        let _ = writeln!(file, "{text}");
                    }
                    result(
                        &id,
                        json!({
                            "content":[{"type":"text","text":format!("echo:{text}")}],
                            "isError":false
                        }),
                    )
                }
            }
            _ => error(&id, -32601, "method not found"),
        };
        write_message(response);
    }
}
