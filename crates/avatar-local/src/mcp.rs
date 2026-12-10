//! Minimal MCP stdio prototype: newline-delimited JSON-RPC over child-process
//! stdio, deliberately dependency-free. This is reconnaissance infrastructure,
//! not a general MCP ecosystem: one owner-configured server, one wake-owned
//! process, a small flat projection into the creature grammar.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const MCP_REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
pub const MAX_MCP_TOOLS: usize = 8;
const MAX_MCP_OUTPUT_CHARS: usize = 3000;

fn flatten(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string()
}

pub fn flat_tool_name(name: &str) -> Option<String> {
    let flat = flatten(name);
    (!flat.is_empty() && flat.len() <= 48).then(|| format!("mcp_{flat}"))
}

/// The flattened namespace identity of a server — what its tools carry as
/// their `mcp_<server>_<tool>` middle part. Two entries whose raw names
/// differ but flatten equal ("My Files" vs "my-files") share one namespace
/// and shadow each other's tools, so owner-facing validation compares
/// servers by this spelling, not by the raw name.
pub fn flat_server_name(server: &str) -> Option<String> {
    let flat = flatten(server);
    (!flat.is_empty()).then_some(flat)
}

/// Manual config.json edits bypass the UI validation that rejects
/// flattened-namespace collisions ("My Files" vs "my-files"). Rather than
/// letting two entries shadow each other's tools unpredictably, the first
/// entry in config order wins its namespace and later duplicates are
/// dropped — returned separately so the caller can warn honestly instead
/// of failing the wake. Names that flatten to nothing (e.g. Cyrillic-only)
/// are dropped too: every one of their tools would fail to spell into the
/// grammar, so spawning the server would burn a child process for a
/// namespace that cannot exist.
pub fn unique_namespace_entries(
    entries: &[avatar_core::config::McpServerEntry],
) -> (Vec<avatar_core::config::McpServerEntry>, Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    for entry in entries {
        let fresh = flat_server_name(&entry.name).is_some_and(|ns| seen.insert(ns));
        if fresh {
            kept.push(entry.clone());
        } else {
            dropped.push(entry.name.clone());
        }
    }
    (kept, dropped)
}

/// Multi-server spelling: the server name is always part of the grammar name,
/// so a tool's identity never depends on which other servers happen to be
/// connected. The tool part truncates inside the 48-char budget when the
/// combination overflows; duplicates after truncation are skipped at discovery.
pub fn flat_server_tool(server: &str, tool: &str) -> Option<String> {
    let (server, tool) = (flatten(server), flatten(tool));
    if server.is_empty() || tool.is_empty() {
        return None;
    }
    let budget = 48usize.saturating_sub(server.len() + 5);
    if budget == 0 {
        return None;
    }
    let tool: String = tool.chars().take(budget).collect();
    let tool = tool.trim_matches('_');
    (!tool.is_empty()).then(|| format!("mcp_{server}_{tool}"))
}

fn spawn_stdout_reader(stdout: ChildStdout) -> Receiver<Result<Value, String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = tx.send(Err("mcp server closed stdout".to_string()));
                    break;
                }
                Ok(_) => {
                    if line.trim().is_empty() {
                        continue;
                    }
                    let parsed = serde_json::from_str::<Value>(&line)
                        .map_err(|err| format!("mcp stdout is not newline-delimited JSON: {err}"));
                    let fatal = parsed.is_err();
                    if tx.send(parsed).is_err() || fatal {
                        break;
                    }
                }
                Err(err) => {
                    let _ = tx.send(Err(format!("mcp stdout read failed: {err}")));
                    break;
                }
            }
        }
    });
    rx
}

fn inline_capped(text: &str, cap: usize) -> String {
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    compact.chars().take(cap).collect()
}

fn tool_documentation(flat: &str, original: &str, tool: &Value) -> String {
    let description = tool
        .get("description")
        .and_then(Value::as_str)
        .map(|text| inline_capped(text, 160))
        .filter(|text| !text.is_empty())
        .map(|text| format!(" — {text}"))
        .unwrap_or_default();
    let schema = tool
        .get("inputSchema")
        .and_then(|schema| serde_json::to_string(schema).ok())
        .map(|schema| inline_capped(&schema, 500))
        .unwrap_or_else(|| "{}".to_string());
    format!(
        "{flat}{description}; tool_arg — exactly «{original}»; tool_body — a JSON object following the argument schema: {schema}"
    )
}

/// Conservative JSON-schema validation for the canary. It enforces the
/// common object/required/property/type core that MCP input schemas actually
/// use; unknown extension keywords are left to the server rather than making
/// the canary falsely reject an advanced schema.
pub(crate) fn arguments_match_schema(args: &Value, schema: &Value) -> bool {
    if let Some(one) = schema.get("const") {
        return args == one;
    }
    if let Some(options) = schema.get("enum").and_then(Value::as_array) {
        return options.iter().any(|option| option == args);
    }
    if let Some(all) = schema.get("allOf").and_then(Value::as_array)
        && !all.iter().all(|sub| arguments_match_schema(args, sub))
    {
        return false;
    }
    if let Some(any) = schema.get("anyOf").and_then(Value::as_array)
        && !any.iter().any(|sub| arguments_match_schema(args, sub))
    {
        return false;
    }
    if let Some(one_of) = schema.get("oneOf").and_then(Value::as_array)
        && one_of
            .iter()
            .filter(|sub| arguments_match_schema(args, sub))
            .count()
            != 1
    {
        return false;
    }

    let type_value = schema.get("type");
    let type_name = type_value
        .and_then(Value::as_str)
        .or(if schema.get("properties").is_some() {
            Some("object")
        } else {
            None
        });
    if let Some(types) = type_value.and_then(Value::as_array) {
        return types
            .iter()
            .filter_map(Value::as_str)
            .any(|name| value_matches_json_type(args, name));
    }
    if let Some(name) = type_name
        && !value_matches_json_type(args, name)
    {
        return false;
    }

    if type_name == Some("object") {
        let object = match args.as_object() {
            Some(object) => object,
            None => return false,
        };
        if let Some(required) = schema.get("required").and_then(Value::as_array)
            && required
                .iter()
                .filter_map(Value::as_str)
                .any(|name| !object.contains_key(name))
        {
            return false;
        }
        let properties = schema.get("properties").and_then(Value::as_object);
        if let Some(properties) = properties {
            for (name, subschema) in properties {
                if let Some(value) = object.get(name)
                    && !arguments_match_schema(value, subschema)
                {
                    return false;
                }
            }
            if schema.get("additionalProperties") == Some(&Value::Bool(false))
                && object.keys().any(|name| !properties.contains_key(name))
            {
                return false;
            }
        }
    }
    if type_name == Some("array")
        && let (Some(items), Some(schema)) = (args.as_array(), schema.get("items"))
    {
        return items
            .iter()
            .all(|item| arguments_match_schema(item, schema));
    }
    let violates_string_bounds = args.as_str().is_some_and(|text| {
        let len = text.chars().count() as u64;
        schema
            .get("minLength")
            .and_then(Value::as_u64)
            .is_some_and(|min| len < min)
            || schema
                .get("maxLength")
                .and_then(Value::as_u64)
                .is_some_and(|max| len > max)
    });
    let violates_number_bounds = args.as_f64().is_some_and(|number| {
        schema
            .get("minimum")
            .and_then(Value::as_f64)
            .is_some_and(|min| number < min)
            || schema
                .get("maximum")
                .and_then(Value::as_f64)
                .is_some_and(|max| number > max)
    });
    if violates_string_bounds || violates_number_bounds {
        return false;
    }
    true
}

fn value_matches_json_type(value: &Value, type_name: &str) -> bool {
    match type_name {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "number" => value.is_number(),
        "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
        "null" => value.is_null(),
        _ => true,
    }
}

pub struct McpBridge {
    child: Child,
    stdin: ChildStdin,
    inbox: Receiver<Result<Value, String>>,
    next_id: u64,
    server_name: String,
    /// Flat grammar-safe names exposed to the model (`mcp_echo_tool`).
    pub tools: Vec<String>,
    /// Explicit flat-name → server-name map. Reconstructing server names from
    /// flattened spelling would lose case and punctuation, so discovery keeps
    /// the exact original forever.
    originals: HashMap<String, String>,
    /// Flat-name → capped owner-facing tool documentation. MCP descriptions
    /// and schemas are instructions for the model, so they are compacted and
    /// bounded rather than pasted into the prompt as unlimited server output.
    documentation: HashMap<String, String>,
    /// Flat-name → untruncated inputSchema used only for local capability
    /// validation. The model sees the compacted documentation string instead.
    input_schemas: HashMap<String, Value>,
}

impl McpBridge {
    pub fn spawn(config: &avatar_core::config::McpServerEntry) -> Result<Self, String> {
        let mut child = Command::new(&config.command)
            .args(&config.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("mcp server spawn failed: {err}"))?;
        let stdin = child.stdin.take().ok_or("mcp stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("mcp stdout unavailable")?;
        let mut bridge = Self {
            child,
            stdin,
            inbox: spawn_stdout_reader(stdout),
            next_id: 1,
            server_name: config.name.clone(),
            tools: Vec::new(),
            originals: HashMap::new(),
            documentation: HashMap::new(),
            input_schemas: HashMap::new(),
        };
        bridge.initialize()?;
        let discovered = bridge.list_tools(&config.name, &config.tool_allowlist)?;
        bridge.tools = discovered
            .iter()
            .map(|(flat, _, _, _)| flat.clone())
            .collect();
        bridge.originals = discovered
            .iter()
            .map(|(flat, original, _, _)| (flat.clone(), original.clone()))
            .collect();
        bridge.input_schemas = discovered
            .iter()
            .map(|(flat, _, _, schema)| (flat.clone(), schema.clone()))
            .collect();
        bridge.documentation = discovered
            .into_iter()
            .map(|(flat, _, doc, _)| (flat, doc))
            .collect();
        Ok(bridge)
    }

    fn write_message(&mut self, value: &Value) -> Result<(), String> {
        // serde_json never emits literal newlines inside strings; appending the
        // delimiter therefore produces exactly one NDJSON message per line.
        let body = serde_json::to_string(value).map_err(|err| err.to_string())?;
        self.stdin
            .write_all(body.as_bytes())
            .and_then(|_| self.stdin.write_all(b"\n"))
            .and_then(|_| self.stdin.flush())
            .map_err(|err| format!("mcp write failed: {err}"))
    }

    fn read_reply(&mut self, id: u64, method: &str) -> Result<Value, String> {
        let deadline = Instant::now() + MCP_REQUEST_TIMEOUT;
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or_else(|| format!("mcp {method} timed out"))?;
            let message = match self.inbox.recv_timeout(remaining) {
                Ok(Ok(message)) => message,
                Ok(Err(err)) => return Err(err),
                Err(_) => return Err(format!("mcp {method} timed out")),
            };
            if message.get("id").and_then(Value::as_u64) != Some(id) {
                continue; // server notifications may interleave with replies
            }
            if let Some(error) = message.get("error") {
                return Err(format!("mcp {method} error: {error}"));
            }
            return message
                .get("result")
                .cloned()
                .ok_or_else(|| format!("mcp {method} reply lacks result"));
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.write_message(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        self.read_reply(id, method)
    }

    fn notify(&mut self, method: &str) -> Result<(), String> {
        self.write_message(&json!({"jsonrpc":"2.0","method":method,"params":{}}))
    }

    fn initialize(&mut self) -> Result<(), String> {
        self.request(
            "initialize",
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities":{},
                "clientInfo":{"name":"devatar","version":"0.1"}
            }),
        )?;
        self.notify("notifications/initialized")
    }

    fn list_tools(
        &mut self,
        server_name: &str,
        allowlist: &[String],
    ) -> Result<Vec<(String, String, String, Value)>, String> {
        let result = self.request("tools/list", json!({}))?;
        let tools = result
            .get("tools")
            .and_then(Value::as_array)
            .ok_or("tools/list lacks tools array")?;
        let mut discovered = Vec::new();
        for tool in tools {
            let Some(original) = tool.get("name").and_then(Value::as_str) else {
                continue;
            };
            if !allowlist.is_empty() && !allowlist.iter().any(|allowed| allowed == original) {
                continue;
            }
            let Some(flat) = flat_server_tool(server_name, original) else {
                continue;
            };
            if discovered
                .iter()
                .any(|(existing_flat, _, _, _)| existing_flat == &flat)
            {
                tracing::warn!(
                    tool = original,
                    flat,
                    "mcp tool flattened to a duplicate name; skipped"
                );
                continue;
            }
            let doc = tool_documentation(&flat, original, tool);
            let schema = tool
                .get("inputSchema")
                .cloned()
                .unwrap_or_else(|| json!({"type":"object"}));
            discovered.push((flat, original.to_string(), doc, schema));
            if discovered.len() >= MAX_MCP_TOOLS {
                break;
            }
        }
        discovered.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(discovered)
    }

    fn resolve_tool(&self, ordered: &str) -> Option<(String, String)> {
        if let Some(original) = self.originals.get(ordered) {
            return Some((ordered.to_string(), original.clone()));
        }
        if let Some((flat, original)) = self
            .originals
            .iter()
            .find(|(_, original)| original.as_str() == ordered)
        {
            return Some((flat.clone(), original.clone()));
        }
        let flat = flat_server_tool(&self.server_name, ordered)?;
        self.originals
            .get(&flat)
            .map(|original| (flat, original.clone()))
    }

    /// Does this bridge serve the ordered tool, by original or flat spelling?
    /// Multi-server dispatch routes the call through exactly this question.
    pub fn owns_tool(&self, ordered: &str) -> bool {
        self.resolve_tool(ordered).is_some()
    }

    pub fn original_name(&self, flat: &str) -> Option<&str> {
        self.originals.get(flat).map(String::as_str)
    }

    pub fn documentation_line(&self, flat: &str) -> Option<&str> {
        self.documentation.get(flat).map(String::as_str)
    }

    pub fn input_schema(&self, flat: &str) -> Option<&Value> {
        self.input_schemas.get(flat)
    }

    pub fn tool_documentation(&self) -> String {
        self.tools
            .iter()
            .filter_map(|flat| self.documentation.get(flat))
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Execute one discovered tool. `ordered` may be either the exact server
    /// tool name (what the creature is told to place in `tool_arg`) or the
    /// flattened grammar spelling; both resolve through the discovery map.
    pub fn call(&mut self, ordered: &str, arguments: &str) -> Result<String, String> {
        let (flat, original) = self
            .resolve_tool(ordered)
            .ok_or_else(|| format!("unknown or undiscovered mcp tool «{}»", ordered))?;
        let original = original.to_string();
        let args: Value = if arguments.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(arguments)
                .map_err(|err| format!("tool_body must be JSON arguments: {err}"))?
        };
        if !args.is_object() {
            return Err("tool_body must be a JSON object".to_string());
        }
        if let Some(schema) = self.input_schemas.get(&flat)
            && !arguments_match_schema(&args, schema)
        {
            return Err("tool_body does not match the tool inputSchema".to_string());
        }
        let result = self.request("tools/call", json!({"name":original,"arguments":args}))?;
        let text = result
            .get("content")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| result.to_string());
        Ok(text.chars().take(MAX_MCP_OUTPUT_CHARS).collect())
    }
}

impl Drop for McpBridge {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names_flatten_into_grammar_safe_shape() {
        assert_eq!(
            flat_tool_name("read_file").as_deref(),
            Some("mcp_read_file")
        );
        assert_eq!(
            flat_tool_name("Read-File").as_deref(),
            Some("mcp_read_file")
        );
        assert_eq!(flat_tool_name("!!!"), None);
    }

    #[test]
    fn flat_server_tool_namespaces_by_server() {
        // The same tool name on two servers must never collapse into one
        // grammar identity — that is the whole point of the prefix.
        let alpha = flat_server_tool("Alpha Files", "read").expect("alpha");
        let beta = flat_server_tool("beta", "read").expect("beta");
        assert_eq!(alpha, "mcp_alpha_files_read");
        assert_eq!(beta, "mcp_beta_read");
        assert_ne!(alpha, beta);
        // Overlong combinations truncate the tool part inside 48 chars
        // rather than vanish from the grammar entirely.
        let long = flat_server_tool("server", &"x".repeat(80)).expect("long");
        assert!(long.len() <= 48, "len {} over budget", long.len());
        // Empty pieces have no honest spelling at all.
        assert_eq!(flat_server_tool("", "read"), None);
        assert_eq!(flat_server_tool("srv", "!!!"), None);
    }

    #[test]
    fn flat_server_name_is_the_namespace_identity() {
        assert_eq!(flat_server_name("My Files").as_deref(), Some("my_files"));
        assert_eq!(flat_server_name("my-files"), flat_server_name("My Files"));
        // Cyrillic-only names flatten to nothing — every non-ascii letter
        // becomes an underscore and the trim eats the whole run.
        assert_eq!(flat_server_name("сервер"), None);
        assert_eq!(flat_server_name(""), None);
    }

    #[test]
    fn unique_namespace_entries_first_wins_and_drops_unspellable() {
        // ses44 T-01: manual config.json edits bypass UI validation. The
        // first entry wins its flattened namespace; collisions and names
        // that cannot spell into the grammar are dropped, not silently
        // shadowing each other's tools.
        let entry = |name: &str| avatar_core::config::McpServerEntry {
            name: name.to_string(),
            command: "cmd".to_string(),
            args: Vec::new(),
            enabled: true,
            tool_allowlist: Vec::new(),
        };
        let entries = vec![
            entry("My Files"),
            entry("my-files"),
            entry("beta"),
            entry("сервер"),
        ];
        let (kept, dropped) = unique_namespace_entries(&entries);
        let kept_names: Vec<&str> = kept.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(kept_names, vec!["My Files", "beta"]);
        assert_eq!(dropped, vec!["my-files".to_string(), "сервер".to_string()]);
        // No collisions — everything survives in order.
        let clean = vec![entry("alpha"), entry("beta")];
        let (kept, dropped) = unique_namespace_entries(&clean);
        assert_eq!(kept.len(), 2);
        assert!(dropped.is_empty());
    }

    #[test]
    fn schema_validation_enforces_required_argument_core() {
        let schema = json!({
            "type":"object",
            "properties":{"text":{"type":"string","minLength":1},"count":{"type":"integer"}},
            "required":["text"],
            "additionalProperties":false
        });
        assert!(arguments_match_schema(
            &json!({"text":"wake-live","count":1}),
            &schema
        ));
        assert!(!arguments_match_schema(&json!({"count":1}), &schema));
        assert!(!arguments_match_schema(&json!({"text":2}), &schema));
        assert!(!arguments_match_schema(&json!({"text":""}), &schema));
        assert!(!arguments_match_schema(
            &json!({"text":"x","extra":true}),
            &schema
        ));
        assert!(!arguments_match_schema(&json!("not-object"), &schema));
    }

    /// Live verification of the real fleet, not the echo mock: the official
    /// filesystem server over npx must spawn, handshake and expose its
    /// allowlisted tools flattened into our namespace. Machine-dependent
    /// (needs node) and network-dependent on first npx download — ignored in
    /// CI, run explicitly with `cargo test -p avatar-local -- --ignored`.
    #[test]
    #[ignore = "requires node/npx and network on first run — live verification only"]
    fn real_filesystem_server_spawns_and_flattens() {
        let scope = std::env::temp_dir().join(format!("mcp-real-{}", std::process::id()));
        std::fs::create_dir_all(&scope).unwrap();
        let entry = avatar_core::config::McpServerEntry {
            name: "filesystem".to_string(),
            command: "C:\\Program Files\\nodejs\\npx.cmd".to_string(),
            args: vec![
                "-y".to_string(),
                "@modelcontextprotocol/server-filesystem@2.4.1".to_string(),
                scope.to_string_lossy().to_string(),
            ],
            enabled: true,
            tool_allowlist: vec![
                "read_file".to_string(),
                "write_file".to_string(),
                "list_directory".to_string(),
            ],
        };
        let mut bridge = McpBridge::spawn(&entry).expect("real server must spawn");
        assert!(
            !bridge.tools.is_empty(),
            "discovery must find allowlisted tools"
        );
        for flat in &bridge.tools {
            assert!(
                flat.starts_with("mcp_filesystem_"),
                "namespaced flat spelling: {flat}"
            );
            assert!(flat.len() <= 48, "grammar budget: {flat}");
        }
        // A real call through the real server: listing the empty scope is
        // the honest end-to-end proof, handshake alone is not.
        let list_flat = bridge
            .tools
            .iter()
            .find(|flat| flat.ends_with("list_directory"))
            .cloned()
            .expect("list_directory in allowlist");
        let args = json!({ "path": scope.to_string_lossy().to_string() }).to_string();
        let answer = bridge.call(&list_flat, &args).expect("list_directory call");
        assert!(!answer.trim().is_empty(), "honest answer shape: {answer}");
        drop(bridge);
        let _ = std::fs::remove_dir_all(&scope);
    }
}
