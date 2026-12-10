use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct LmStudioClient {
    base_url: String,
}

/// Context-sensitive shape of the wake-reply grammar. Tools the creature may
/// not use RIGHT NOW are excluded from the `tool` enum entirely — a weak
/// model cannot order what the grammar cannot express, which structurally
/// prevents the rejected-order feedback loop (e.g. a third search after the
/// cap, or image generation nobody asked for).
#[derive(Clone, Debug, Default)]
pub struct ProtocolSchemaOptions {
    pub allow_draw: bool,
    pub allow_search: bool,
    pub allow_attachments: bool,
    pub allow_notes: bool,
    pub allow_archive: bool,
    /// exec exists in the schema vocabulary so strong minds can hold it —
    /// and the per-wake grammar hides it entirely from minds too small:
    /// what is not documented is inexpressible, the grammar-law of the house.
    pub allow_exec: bool,
    /// look exists only when the wake carries image attachments AND the
    /// brain has eyes (mmproj present at spawn) — ordering vision from a
    /// blind server would teach the creature hallucinated honesty.
    pub allow_look: bool,
    /// look_file needs eyes but no letters: the creature looks at its own
    /// workshop and shelf, so the flag rides on proven vision alone.
    pub allow_look_file: bool,
    pub allow_deep: bool,
    /// Project read tools exist only in deep form: the short-form genre
    /// does not carry project archaeology. One flag gates both
    /// project_search and project_read.
    pub allow_project: bool,
    /// Flat MCP tool names already proven available for this wake. They are
    /// data, not permanent vocabulary: a configured server can expose a
    /// different set on the next launch.
    pub mcp_tools: Vec<String>,
}

impl ProtocolSchemaOptions {
    /// Everything the implementation currently supports, no context filtering.
    pub fn permissive() -> Self {
        Self {
            allow_draw: true,
            allow_search: true,
            allow_attachments: true,
            allow_notes: true,
            allow_archive: true,
            allow_exec: true,
            allow_look: true,
            allow_look_file: true,
            allow_deep: true,
            allow_project: true,
            mcp_tools: Vec::new(),
        }
    }
}

pub(crate) fn protocol_schema(opts: &ProtocolSchemaOptions) -> Value {
    let mut tools: Vec<String> = [
        "none",
        "read",
        "file",
        "work_write",
        "work_delete",
        "work_list",
        "work_read",
        "memory_recall",
        "remind",
        "calc",
        "datetime",
        "feed_read",
        "compose",
        "show",
        "garden",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    if opts.allow_search {
        tools.push("search".to_string());
    }
    if opts.allow_draw {
        tools.push("draw".to_string());
    }
    if opts.allow_attachments {
        tools.push("attachment_read".to_string());
    }
    if opts.allow_notes {
        tools.push("notes_search".to_string());
    }
    if opts.allow_exec {
        tools.push("exec".to_string());
    }
    if opts.allow_look {
        tools.push("look".to_string());
    }
    if opts.allow_look_file {
        tools.push("look_file".to_string());
    }
    if opts.allow_deep {
        tools.push("deep_request".to_string());
    }
    if opts.allow_project {
        tools.push("project_search".to_string());
        tools.push("project_read".to_string());
    }
    tools.extend(opts.mcp_tools.iter().cloned());
    let mut memory_ops = vec!["none", "memory", "me", "interests", "threads", "intentions"];
    if opts.allow_archive {
        memory_ops.push("archive");
    }
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "bubble": { "type": "string" },
            "status": { "type": "string" },
            "journal": { "type": "string" },
            "wake_in_minutes": { "type": "integer" },
            "redraw": { "type": "boolean" },
            "suggest_cloud": { "type": "boolean" },
            "tool": { "enum": tools },
            "tool_arg": { "type": "string" },
            "tool_body": { "type": "string" },
            "memory_op": { "enum": memory_ops },
            "memory_body": { "type": "string" }
        },
        "required": ["bubble", "status", "journal", "wake_in_minutes", "tool", "memory_op"]
    })
}

#[derive(Clone, Debug, Deserialize)]
struct ModelsResponse {
    data: Vec<ModelEntry>,
}

#[derive(Clone, Debug, Deserialize)]
struct ModelEntry {
    id: String,
}

impl LmStudioClient {
    pub fn new(base_url: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }

    pub fn default_localhost() -> Self {
        Self::new("http://localhost:1234")
    }

    fn agent(timeout_secs: u64) -> ureq::Agent {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(timeout_secs)))
            .build();
        config.into()
    }

    pub fn list_models(&self) -> Result<Vec<String>, String> {
        let url = format!("{}/v1/models", self.base_url);
        let mut response = Self::agent(4)
            .get(&url)
            .call()
            .map_err(|err| format!("lm studio models request failed: {err}"))?;
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|err| format!("cannot read models response: {err}"))?;
        let parsed: ModelsResponse = serde_json::from_str(&body)
            .map_err(|err| format!("cannot parse models response: {err}"))?;
        Ok(parsed.data.into_iter().map(|entry| entry.id).collect())
    }

    pub fn probe(&self) -> bool {
        self.list_models().is_ok()
    }

    fn json_has_string_matching(value: &Value, predicate: impl Fn(&str) -> bool + Copy) -> bool {
        match value {
            Value::String(text) => predicate(&text.to_ascii_lowercase()),
            Value::Array(items) => items
                .iter()
                .any(|item| Self::json_has_string_matching(item, predicate)),
            Value::Object(map) => map
                .values()
                .any(|item| Self::json_has_string_matching(item, predicate)),
            _ => false,
        }
    }

    fn json_declares_vision(value: &Value) -> Option<bool> {
        match value {
            Value::Object(map) => {
                for (key, child) in map {
                    let key = key.to_ascii_lowercase();
                    if key.contains("vision") {
                        if let Some(flag) = child.as_bool() {
                            return Some(flag);
                        }
                        if child
                            .as_str()
                            .is_some_and(|text| text.eq_ignore_ascii_case("yes"))
                        {
                            return Some(true);
                        }
                    }
                    if key.contains("modalit") {
                        // LM Studio versions have exposed this both as a flat
                        // array and as nested input/output capability objects.
                        // Treat any explicit modality payload as declarative;
                        // image/vision anywhere means eyes, text-only means no.
                        if Self::json_has_string_matching(child, |word| {
                            word.contains("image") || word.contains("vision")
                        }) {
                            return Some(true);
                        }
                        if Self::json_has_string_matching(child, |_| true) {
                            return Some(false);
                        }
                    }
                    if key == "type"
                        && Self::json_has_string_matching(child, |word| {
                            word.contains("vlm")
                                || word.contains("vision")
                                || word.contains("image")
                        })
                    {
                        return Some(true);
                    }
                    if let Some(found) = Self::json_declares_vision(child) {
                        return Some(found);
                    }
                }
                None
            }
            Value::Array(items) => items.iter().find_map(Self::json_declares_vision),
            _ => None,
        }
    }

    fn vision_error_is_network(err: &str) -> bool {
        let lower = err.to_ascii_lowercase();
        lower.contains("connection")
            || lower.contains("connect")
            || lower.contains("timeout")
            || lower.contains("timed out")
            || lower.contains("dns")
            || lower.contains("transport")
            || lower.contains("io error")
            || lower.contains("network")
    }

    /// Two-stage multimodality verdict with an on-disk cache. LM Studio
    /// metadata is trusted when it explicitly declares vision/modalities;
    /// otherwise a tiny real image probe is sent. Positive and negative
    /// semantic verdicts are cached per model; network/server reachability
    /// failures are not, because silence is not blindness.
    pub fn detect_vision_capability(&self, model: &str, cache_path: &std::path::Path) -> bool {
        let mut cache: serde_json::Map<String, Value> = std::fs::read_to_string(cache_path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        let cache_key = format!("{}::{}", self.base_url, model);
        if let Some(flag) = cache.get(&cache_key).and_then(Value::as_bool) {
            return flag;
        }

        let mut verdict: Option<bool> = None;
        let models_url = format!("{}/v1/models", self.base_url);
        if let Ok(mut response) = Self::agent(5).get(&models_url).call()
            && let Ok(body) = response.body_mut().read_to_string()
            && let Ok(root) = serde_json::from_str::<Value>(&body)
            && let Some(entry) = root
                .get("data")
                .and_then(Value::as_array)
                .and_then(|items| {
                    items
                        .iter()
                        .find(|item| item.get("id").and_then(Value::as_str) == Some(model))
                })
        {
            verdict = Self::json_declares_vision(entry);
        }

        if verdict.is_none() {
            // Valid 1×1 transparent PNG. The probe deliberately asks for a
            // color word: text-only servers reject the image part, vision
            // servers answer any short description.
            let pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
            match self.vision_describe(model, "image/png", pixel, "What color is this? One word.") {
                Ok(_) => verdict = Some(true),
                Err(err) if !Self::vision_error_is_network(&err) => verdict = Some(false),
                Err(err) => {
                    tracing::warn!(error = %err, model, "vision probe inconclusive — not caching");
                }
            }
        }

        let Some(flag) = verdict else { return false };
        cache.insert(cache_key, Value::Bool(flag));
        if let Ok(json) = serde_json::to_string(&Value::Object(cache.clone())) {
            let _ = avatar_core::atomic::write_atomic(cache_path, json.as_bytes());
        }
        flag
    }

    pub fn chat(&self, model: &str, system: &str, user: &str) -> Result<String, String> {
        self.chat_messages(
            model,
            &[
                ("system".to_string(), system.to_string()),
                ("user".to_string(), user.to_string()),
            ],
        )
    }

    pub fn chat_messages(
        &self,
        model: &str,
        messages: &[(String, String)],
    ) -> Result<String, String> {
        self.chat_messages_with_max_tokens(model, messages, 900)
    }

    pub fn chat_messages_with_max_tokens(
        &self,
        model: &str,
        messages: &[(String, String)],
        max_tokens: u32,
    ) -> Result<String, String> {
        let payload = self.chat_payload(
            model,
            messages,
            max_tokens,
            false,
            &ProtocolSchemaOptions::permissive(),
        );
        self.post_chat(&payload)
    }

    /// Protocol-reply chat: asks the server to constrain decoding to the wake
    /// reply schema (`response_format` json_schema → GBNF grammar in llama.cpp).
    /// Small models cannot be trusted to emit parseable JSON from instructions
    /// alone; grammar constraint guarantees structure, the lenient parser stays
    /// as a second net. Servers that reject `response_format` get one plain
    /// retry — the feature degrades instead of breaking the wake.
    pub fn chat_protocol_json(
        &self,
        model: &str,
        messages: &[(String, String)],
        max_tokens: u32,
        schema_opts: &ProtocolSchemaOptions,
    ) -> Result<String, String> {
        let payload = self.chat_payload(model, messages, max_tokens, true, schema_opts);
        match self.post_chat(&payload) {
            Ok(content) => Ok(content),
            Err(first_err) => {
                // Retry plain ONLY when the server rejected the request shape
                // itself — a server without grammar support answers 4xx fast.
                // A timeout means the model was busy THINKING, and refiring
                // the same prompt would double the wait and the VRAM burn
                // (B-05: blind retry stretched a slow wake to 840s).
                if !first_err.contains("http status: 4") {
                    return Err(first_err);
                }
                let plain = self.chat_payload(model, messages, max_tokens, false, schema_opts);
                self.post_chat(&plain).map_err(|_| first_err)
            }
        }
    }

    fn chat_payload(
        &self,
        model: &str,
        messages: &[(String, String)],
        max_tokens: u32,
        constrain_json: bool,
        schema_opts: &ProtocolSchemaOptions,
    ) -> Value {
        let message_json: Vec<Value> = messages
            .iter()
            .map(|(role, content)| json!({ "role": role, "content": content }))
            .collect();
        let mut payload = json!({
            "model": model,
            "messages": message_json,
            "temperature": 0.7,
            "max_tokens": max_tokens,
            // Degeneration pressure, kept light: GBNF already constrains the
            // structure, so these only shape the free-text values — exactly
            // where small models loop. repeat_penalty is the llama.cpp native
            // sampler; presence_penalty is the OpenAI-compatible spelling
            // both llama-server and LM Studio accept.
            "repeat_penalty": 1.15,
            "presence_penalty": 0.2,
        });
        if constrain_json {
            payload["response_format"] = json!({
                "type": "json_schema",
                "json_schema": {
                    "name": "wake_reply",
                    "schema": protocol_schema(schema_opts)
                }
            });
        }
        payload
    }

    /// One-shot vision inference, deliberately outside the protocol loop:
    /// the creature orders `look`, the house shows the image to the SAME
    /// model in a separate plain completion, and only the description text
    /// enters the creature's context. Small minds never juggle pixels and
    /// grammar in one head — the same law that gave draw its own artist.
    fn vision_payload(model: &str, mime: &str, image_b64: &str, question: &str) -> Value {
        json!({
            "model": model,
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "text", "text": question },
                    { "type": "image_url", "image_url": { "url": format!("data:{mime};base64,{image_b64}") } }
                ]
            }],
            "temperature": 0.3,
            "max_tokens": 400,
            // Vision answers are plain free text, so they need the same
            // light degeneration pressure as the protocol path — a looped
            // description would otherwise re-enter the wake as tool output.
            "repeat_penalty": 1.15,
            "presence_penalty": 0.2,
        })
    }

    pub fn vision_describe(
        &self,
        model: &str,
        mime: &str,
        image_b64: &str,
        question: &str,
    ) -> Result<String, String> {
        let payload = Self::vision_payload(model, mime, image_b64, question);
        self.post_chat(&payload)
    }

    fn post_chat(&self, payload: &Value) -> Result<String, String> {
        let url = format!("{}/v1/chat/completions", self.base_url);
        let mut response = Self::agent(420)
            .post(&url)
            .send_json(payload)
            .map_err(|err| format!("lm studio chat request failed: {err}"))?;
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|err| format!("cannot read chat response: {err}"))?;
        let parsed: Value = serde_json::from_str(&body)
            .map_err(|err| format!("cannot parse chat response: {err}"))?;
        parsed
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|content| !content.trim().is_empty())
            .ok_or_else(|| {
                // Byte slicing at a fixed offset panics mid-codepoint on
                // Cyrillic/Unicode error pages — truncate by chars instead.
                let preview: String = body.chars().take(300).collect();
                format!("chat response has no message content: {preview}")
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vision_payload_carries_degeneration_penalties() {
        let payload = LmStudioClient::vision_payload("model", "image/png", "aGVsbG8=", "что тут?");
        assert_eq!(payload["repeat_penalty"], json!(1.15));
        assert_eq!(payload["presence_penalty"], json!(0.2));
        assert_eq!(payload["temperature"], json!(0.3));
    }

    /// The GBNF grammar must offer exactly the fields WakeReply can consume.
    /// B-01: `"archive"` was missing here while the memory-cap guardrail told
    /// the model to archive — an structurally impossible instruction. When a
    /// field is added to WakeReply, add it to the schema AND this list.
    #[test]
    fn schema_keys_match_wake_reply_fields() {
        let client = LmStudioClient::new("http://localhost:1234");
        let payload = client.chat_payload(
            "test-model",
            &[],
            100,
            true,
            &ProtocolSchemaOptions::permissive(),
        );
        let schema = &payload["response_format"]["json_schema"]["schema"];
        let properties = schema["properties"]
            .as_object()
            .expect("schema properties must be an object");
        let mut schema_keys: Vec<&str> = properties.keys().map(String::as_str).collect();
        schema_keys.sort_unstable();
        // The tool-enum schema carries exactly the fields the lenient parser
        // knows how to read back — no more, no less. When a field is added
        // to the protocol, add it to the schema AND this list.
        let mut reply_keys = vec![
            "bubble",
            "status",
            "journal",
            "wake_in_minutes",
            "redraw",
            "suggest_cloud",
            "tool",
            "tool_arg",
            "tool_body",
            "memory_op",
            "memory_body",
        ];
        reply_keys.sort_unstable();
        assert_eq!(
            schema_keys, reply_keys,
            "GBNF schema and WakeReply drifted apart"
        );
        assert_eq!(
            schema["additionalProperties"], false,
            "unknown keys must be structurally impossible"
        );
    }

    #[test]
    fn schema_enum_filtering_excludes_disallowed_tools() {
        let schema = protocol_schema(&ProtocolSchemaOptions {
            allow_draw: false,
            allow_search: false,
            allow_attachments: false,
            allow_notes: false,
            allow_archive: false,
            allow_exec: false,
            allow_look: false,
            allow_deep: false,
            allow_project: false,
            allow_look_file: false,
            mcp_tools: Vec::new(),
        });
        let tools: Vec<&str> = schema["properties"]["tool"]["enum"]
            .as_array()
            .expect("tool enum")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for forbidden in ["search", "draw", "attachment_read", "notes_search"] {
            assert!(
                !tools.contains(&forbidden),
                "{forbidden} must be excludable"
            );
        }
        for kept in ["none", "read", "file", "work_write", "calc", "remind"] {
            assert!(tools.contains(&kept), "{kept} must stay available");
        }

        // exec and look are never inexpressible-by-accident: hidden unless
        // the per-wake grammar explicitly opens them. This is the house's
        // safety invariant — what the schema omits, the mind cannot order.
        for gated in ["exec", "look", "deep_request"] {
            assert!(
                !tools.contains(&gated),
                "{gated} must be hidden when its gate is closed"
            );
        }
        let open = protocol_schema(&ProtocolSchemaOptions {
            allow_exec: true,
            allow_look: true,
            allow_deep: true,
            allow_project: false,
            ..ProtocolSchemaOptions::permissive()
        });
        let open_tools: Vec<&str> = open["properties"]["tool"]["enum"]
            .as_array()
            .expect("tool enum")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for gated in ["exec", "look", "deep_request"] {
            assert!(
                open_tools.contains(&gated),
                "{gated} must be expressible when its gate opens"
            );
        }
        let memory_ops: Vec<&str> = schema["properties"]["memory_op"]["enum"]
            .as_array()
            .expect("memory_op enum")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(!memory_ops.contains(&"archive"));
        let full = protocol_schema(&ProtocolSchemaOptions::permissive());
        let full_tools: Vec<&str> = full["properties"]["tool"]["enum"]
            .as_array()
            .expect("tool enum")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(full_tools.contains(&"search"));
        assert!(full_tools.contains(&"draw"));
    }

    #[test]
    fn lmstudio_metadata_vision_declarations_are_read_explicitly() {
        assert_eq!(
            LmStudioClient::json_declares_vision(&json!({"vision": true})),
            Some(true)
        );
        assert_eq!(
            LmStudioClient::json_declares_vision(&json!({"capabilities": {"vision": false}})),
            Some(false)
        );
        assert_eq!(
            LmStudioClient::json_declares_vision(&json!({"modalities": ["text", "image"]})),
            Some(true)
        );
        assert_eq!(
            LmStudioClient::json_declares_vision(&json!({"modalities": ["text"]})),
            Some(false)
        );
        assert_eq!(
            LmStudioClient::json_declares_vision(
                &json!({"modalities": {"input": ["text", "image"], "output": ["text"]}})
            ),
            Some(true)
        );
        assert_eq!(
            LmStudioClient::json_declares_vision(&json!({"type": "vlm"})),
            Some(true)
        );
        assert_eq!(
            LmStudioClient::json_declares_vision(&json!({"id": "plain"})),
            None
        );
    }

    #[test]
    fn network_failure_classification_is_not_semantic_blindness() {
        assert!(LmStudioClient::vision_error_is_network(
            "lm studio chat request failed: connection refused"
        ));
        assert!(LmStudioClient::vision_error_is_network(
            "operation timed out"
        ));
        assert!(!LmStudioClient::vision_error_is_network(
            "http status: 400 — image input is not supported"
        ));
    }

    #[test]
    fn mcp_tools_enter_schema_only_through_discovery_list() {
        let closed = protocol_schema(&ProtocolSchemaOptions::permissive());
        let closed_tools: Vec<&str> = closed["properties"]["tool"]["enum"]
            .as_array()
            .expect("tool enum")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(
            !closed_tools.iter().any(|tool| tool.starts_with("mcp_")),
            "MCP tools must not be permanent grammar vocabulary"
        );
        let open = protocol_schema(&ProtocolSchemaOptions {
            mcp_tools: vec!["mcp_echo_tool".to_string()],
            ..ProtocolSchemaOptions::permissive()
        });
        let open_tools: Vec<&str> = open["properties"]["tool"]["enum"]
            .as_array()
            .expect("tool enum")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(open_tools.contains(&"mcp_echo_tool"));
    }

    #[test]
    fn permissive_schema_expresses_every_canonical_tool() {
        // Regression: feed_read was documented in the prompt and parsed in
        // replies but missing from the grammar — under GBNF the tool was
        // structurally unorderable. Every canonical schema tool name must
        // round-trip through the parser to a real ToolKind.
        let schema = protocol_schema(&ProtocolSchemaOptions {
            allow_notes: true,
            ..ProtocolSchemaOptions::permissive()
        });
        let tools: Vec<&str> = schema["properties"]["tool"]["enum"]
            .as_array()
            .expect("tool enum")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for canonical in [
            "search",
            "read",
            "file",
            "draw",
            "work_write",
            "work_delete",
            "work_list",
            "work_read",
            "memory_recall",
            "remind",
            "calc",
            "datetime",
            "attachment_read",
            "notes_search",
            "feed_read",
            "compose",
            "show",
            "exec",
            "look",
            "garden",
            "deep_request",
        ] {
            assert!(
                tools.contains(&canonical),
                "{canonical} must be expressible under the permissive grammar"
            );
        }
    }
}
