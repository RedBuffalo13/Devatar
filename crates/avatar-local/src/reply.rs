use serde::Deserialize;
use serde_json::Value;
use std::borrow::Cow;

type LegacyField<'a> = (ToolKind, &'a Option<String>, Option<&'a Option<String>>);

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct WakeReply {
    pub bubble: String,
    pub status: String,
    pub wake_policy: String,
    pub journal: String,
    #[serde(default)]
    pub redraw: bool,
    #[serde(default)]
    pub redraw_intent: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub read: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub draw: Option<String>,
    #[serde(default)]
    pub work: Option<String>,
    #[serde(default)]
    pub work_content: Option<String>,
    #[serde(default)]
    pub work_delete: bool,
    #[serde(default)]
    pub file_content: Option<String>,
    #[serde(default)]
    pub memory: Option<String>,
    #[serde(default)]
    pub me: Option<String>,
    #[serde(default)]
    pub interests: Option<String>,
    #[serde(default)]
    pub archive: Option<String>,
    #[serde(default)]
    pub threads: Option<String>,
    #[serde(default)]
    pub intentions: Option<String>,
    // tool-enum protocol fields: the grammar-constrained format carries one
    // action per reply instead of a flat field per tool. Legacy flat fields
    // above stay populated by the lenient parser for LM Studio / fallback
    // output and are mapped into the same ToolCall representation.
    #[serde(default)]
    pub wake_in_minutes: Option<i64>,
    #[serde(default)]
    pub tool: Option<String>,
    #[serde(default)]
    pub tool_arg: Option<String>,
    #[serde(default)]
    pub tool_body: Option<String>,
    #[serde(default)]
    pub memory_op: Option<String>,
    #[serde(default)]
    pub memory_body: Option<String>,
    #[serde(default)]
    pub suggest_cloud: bool,
}

/// One action per iteration, structurally. The enum is the single internal
/// representation both wire formats normalize into — the execution loop
/// never looks at the raw fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    None,
    Search,
    Read,
    FileWrite,
    Draw,
    WorkWrite,
    WorkDelete,
    WorkList,
    WorkRead,
    MemoryRecall,
    Remind,
    Calc,
    Datetime,
    AttachmentRead,
    NotesSearch,
    FeedRead,
    Compose,
    Exec,
    Show,
    Look,
    Garden,
    DeepRequest,
    ProjectSearch,
    ProjectRead,
    LookFile,
    Sim,
    Mcp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCall {
    pub kind: ToolKind,
    pub arg: String,
    pub body: String,
}

impl ToolCall {
    pub fn none() -> Self {
        Self {
            kind: ToolKind::None,
            arg: String::new(),
            body: String::new(),
        }
    }
}

/// Sentinel junk small models emit into tool-order fields when they mean
/// "nothing": literal `none`/`null` filler, or the schema key echoed back —
/// the sandbox once filled with files literally named `search`, `read`,
/// `file` and `draw` because the key echo passed as a path (B-07).
/// Exact-match only: a real query or path never IS one of these words.
pub fn order_is_sentinel(value: &str) -> bool {
    let lower = value.trim().trim_end_matches('.').to_lowercase();
    matches!(
        lower.as_str(),
        "none"
            | "null"
            | "n/a"
            | "-"
            | "нет"
            | "пусто"
            | "nothing"
            | "не актуально"
            | "search"
            | "read"
            | "file"
            | "draw"
            | "work"
            | "поиск"
            | "чтение"
    )
}

fn clean_arg(value: &Option<String>) -> String {
    value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty() && !order_is_sentinel(v))
        .unwrap_or("")
        .to_string()
}

fn tool_from_name(name: &str) -> ToolKind {
    match name.trim().to_lowercase().as_str() {
        "search" => ToolKind::Search,
        "read" => ToolKind::Read,
        "file" | "file_write" => ToolKind::FileWrite,
        "draw" => ToolKind::Draw,
        "work_write" | "work" => ToolKind::WorkWrite,
        "work_delete" => ToolKind::WorkDelete,
        "work_list" => ToolKind::WorkList,
        "work_read" => ToolKind::WorkRead,
        "memory_recall" | "recall" => ToolKind::MemoryRecall,
        "remind" => ToolKind::Remind,
        "calc" => ToolKind::Calc,
        "datetime" => ToolKind::Datetime,
        "attachment_read" => ToolKind::AttachmentRead,
        "notes_search" => ToolKind::NotesSearch,
        "feed_read" | "feed" => ToolKind::FeedRead,
        "compose" | "music" | "sing" => ToolKind::Compose,
        "exec" | "shell" | "run" => ToolKind::Exec,
        "show" => ToolKind::Show,
        "look" | "see" => ToolKind::Look,
        "garden" | "plant" => ToolKind::Garden,
        "deep_request" | "deep" => ToolKind::DeepRequest,
        "project_search" => ToolKind::ProjectSearch,
        "project_read" => ToolKind::ProjectRead,
        "look_file" | "lookfile" => ToolKind::LookFile,
        "sim" | "simulation" => ToolKind::Sim,
        other if other.starts_with("mcp_") => ToolKind::Mcp,
        _ => ToolKind::None,
    }
}

impl WakeReply {
    /// Resolve this reply to the ONE tool order it carries. New-format
    /// `tool`/`tool_arg`/`tool_body` win; legacy flat fields fall back in
    /// pipeline order — information gathering first, deliverables last, so
    /// a reply carrying both a search and a finished file runs the search
    /// and lets the continuation re-decide the file with real material.
    pub fn tool_call(&self) -> ToolCall {
        let make = |kind: ToolKind, arg: String, body: String| {
            if kind == ToolKind::None || (arg.is_empty() && body.is_empty()) {
                ToolCall::none()
            } else {
                ToolCall { kind, arg, body }
            }
        };
        if let Some(tool) = &self.tool {
            let kind = tool_from_name(tool);
            if kind != ToolKind::None {
                let arg = clean_arg(&self.tool_arg);
                let body = self
                    .tool_body
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty() && !order_is_sentinel(v))
                    .unwrap_or("")
                    .to_string();
                // Query-like tools need an arg; write tools need a body OR
                // an arg (work_delete/attachment reads live on arg alone).
                let usable = match kind {
                    ToolKind::FileWrite | ToolKind::WorkWrite => !arg.is_empty(),
                    ToolKind::DeepRequest | ToolKind::Mcp => !arg.is_empty() && !body.is_empty(),
                    ToolKind::WorkDelete | ToolKind::WorkList | ToolKind::Datetime => true,
                    _ => !arg.is_empty(),
                };
                if usable {
                    return ToolCall { kind, arg, body };
                }
                return ToolCall::none();
            }
        }
        // Legacy flat-field fallback. `clean_arg` already strips sentinels.
        let legacy: [LegacyField; 5] = [
            (ToolKind::Search, &self.search, None),
            (ToolKind::Read, &self.read, None),
            (ToolKind::FileWrite, &self.file, Some(&self.file_content)),
            (ToolKind::WorkWrite, &self.work, Some(&self.work_content)),
            (ToolKind::Draw, &self.draw, None),
        ];
        for (kind, arg, body) in &legacy {
            let clean = clean_arg(arg);
            if clean.is_empty() {
                continue;
            }
            // work_delete rides the same legacy `work` field: a delete flag
            // turns the write into a delete, and deletes need no content.
            let (kind, body_text) = if *kind == ToolKind::WorkWrite && self.work_delete {
                (ToolKind::WorkDelete, String::new())
            } else {
                let text = body
                    .and_then(|b| b.as_deref())
                    .map(str::trim)
                    .filter(|v| !v.is_empty() && !order_is_sentinel(v))
                    .unwrap_or("")
                    .to_string();
                (*kind, text)
            };
            return make(kind, clean, body_text);
        }
        ToolCall::none()
    }
}

/// Post-parse normalization both wire formats share:
/// - `wake_in_minutes` (relative, small-model friendly) becomes the unix
///   timestamp `wake_policy` the scheduler already understands; ≤ 0 means
///   sleep until mail (`never`).
/// - `memory_op`/`memory_body` map onto the legacy memory fields so the
///   write path stays single — new format never populates both channels.
pub fn normalize_protocol(reply: &mut WakeReply, now_unix: u64) {
    if let Some(minutes) = reply.wake_in_minutes {
        reply.wake_policy = if minutes <= 0 {
            "never".to_string()
        } else {
            let minutes = minutes.min(60 * 24 * 14) as u64; // two weeks is far enough
            (now_unix + minutes * 60).to_string()
        };
    }
    let Some(op) = reply.memory_op.as_deref().map(str::trim) else {
        return;
    };
    let Some(body) = reply
        .memory_body
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty() && !order_is_sentinel(b))
    else {
        return;
    };
    let target = match op.to_lowercase().as_str() {
        "memory" => &mut reply.memory,
        "me" => &mut reply.me,
        "interests" => &mut reply.interests,
        "archive" => &mut reply.archive,
        "threads" => &mut reply.threads,
        "intentions" => &mut reply.intentions,
        _ => return,
    };
    if target.is_none() {
        *target = Some(body.chars().take(9000).collect());
    }
}

/// Leniently extract the first complete JSON object from model output.
/// Weak local models often wrap the answer in prose or markdown fences.
pub fn extract_json_object(raw: &str) -> Option<String> {
    let start = raw.find('{')?;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in raw.char_indices().filter(|(i, _)| *i >= start) {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '{' if !in_string => depth += 1,
            '}' if !in_string => {
                depth -= 1;
                if depth == 0 {
                    return Some(raw[start..=index].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

/// Salvage one `"key":"value"` string field from malformed JSON — weak models
/// sometimes break object structure in a single field while writing the rest fine.
pub fn extract_field_value(raw: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let key_pos = raw.find(&needle)?;
    let after_key = &raw[key_pos + needle.len()..];
    let colon = after_key.find(':')?;
    let after_colon = after_key[colon + 1..].trim_start();
    if !after_colon.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for ch in after_colon[1..].chars() {
        if escaped {
            out.push(if ch == 'n' { '\n' } else { ch });
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out.trim().to_string()).filter(|s| !s.is_empty());
        } else {
            out.push(ch);
        }
    }
    None
}

fn truthy_word(raw: &str) -> Option<bool> {
    match raw.trim().to_lowercase().as_str() {
        "true" | "1" | "yes" | "да" => Some(true),
        "false" | "0" | "no" | "нет" => Some(false),
        _ => None,
    }
}

fn extract_bool_field(raw: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let key_pos = raw.find(&needle)?;
    let after_key = &raw[key_pos + needle.len()..];
    let colon = after_key.find(':')?;
    let after_colon = after_key[colon + 1..].trim_start();
    if after_colon.starts_with('"') {
        return extract_field_value(raw, key).and_then(|value| truthy_word(&value));
    }
    let token = after_colon
        .chars()
        .take_while(|ch| ch.is_alphabetic() || ch.is_ascii_digit())
        .collect::<String>();
    truthy_word(&token)
}

/// Extract `===NAME===` ... `===END===` sections appended after the JSON reply.
/// Weak models cannot escape multi-line CSS inside JSON strings; plain fenced
/// sections avoid escaping entirely.
pub fn extract_sections(raw: &str) -> Vec<(String, String)> {
    let mut sections = Vec::new();
    let mut current_name: Option<String> = None;
    let mut buffer = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(raw_name) = trimmed
            .strip_prefix("===")
            .and_then(|inner| inner.strip_suffix("==="))
        {
            let name = raw_name.trim().to_ascii_uppercase();
            if name == "END" || name.starts_with("END ") {
                if let Some(opened) = current_name.take() {
                    sections.push((opened, buffer.trim().to_string()));
                    buffer.clear();
                }
            } else if current_name.is_none() && !name.is_empty() && name.len() <= 16 {
                current_name = Some(name);
            }
            continue;
        }
        if current_name.is_some() {
            if trimmed.starts_with("```") {
                continue;
            }
            buffer.push_str(line);
            buffer.push('\n');
        }
    }
    if let Some(opened) = current_name.take() {
        let body = buffer.trim().to_string();
        if !body.is_empty() {
            sections.push((opened, body));
        }
    }
    sections
}

/// Remove Gemma-style reasoning-channel preamble before protocol parsing.
/// The embedded server is launched with reasoning disabled, but Gemma 4 can
/// still emit `<|channel>thought ... <channel|>` around its private planning.
/// That text is not a user bubble and, worse, often contains example braces —
/// scanning it as protocol JSON makes the parser choose a fragment of the
/// reasoning instead of the real reply after the channel marker.
pub(crate) fn strip_reasoning_channels(raw: &str, lang: avatar_core::config::Lang) -> Cow<'_, str> {
    const OPEN: &str = "<|channel>thought";
    const CLOSE: &str = "<channel|>";
    if !raw.contains(OPEN) {
        return Cow::Borrowed(raw);
    }
    let mut cleaned = String::with_capacity(raw.len());
    let mut rest = raw;
    let mut truncated = false;
    while let Some(start) = rest.find(OPEN) {
        cleaned.push_str(&rest[..start]);
        let after_open = &rest[start..];
        let Some(close) = after_open.find(CLOSE) else {
            // A truncated reasoning channel has no trustworthy protocol after
            // it; dropping the remainder is safer than showing private planning.
            truncated = true;
            break;
        };
        rest = &after_open[close + CLOSE.len()..];
    }
    if !truncated && !rest.is_empty() {
        cleaned.push_str(rest);
    }
    if truncated && cleaned.trim().is_empty() {
        let message = match lang {
            avatar_core::config::Lang::Ru => "Ответ модели оборвался до структурированного ответа.",
            avatar_core::config::Lang::En => {
                "The model output was cut off before the structured reply."
            }
        };
        cleaned.push_str(message);
    }
    Cow::Owned(cleaned)
}

pub fn parse_wake_reply(raw: &str, fallback_bubble: &str) -> WakeReply {
    parse_wake_reply_in_language(raw, fallback_bubble, avatar_core::config::Lang::Ru)
}

pub fn parse_wake_reply_in_language(
    raw: &str,
    fallback_bubble: &str,
    lang: avatar_core::config::Lang,
) -> WakeReply {
    let clean_raw = strip_reasoning_channels(raw, lang);
    let clean_fallback = strip_reasoning_channels(fallback_bubble, lang);
    let raw = clean_raw.as_ref();
    let fallback_bubble = clean_fallback.as_ref();
    let fallback_status = match lang {
        avatar_core::config::Lang::Ru => "сплю",
        avatar_core::config::Lang::En => "sleeping",
    };
    let fallback_journal = match lang {
        avatar_core::config::Lang::Ru => "ответ без структуры",
        avatar_core::config::Lang::En => "answer without structure",
    };
    let fallback = || WakeReply {
        bubble: fallback_bubble.trim().to_string(),
        status: fallback_status.to_string(),
        wake_policy: "never".to_string(),
        journal: fallback_journal.to_string(),
        redraw: false,
        redraw_intent: None,
        search: None,
        read: None,
        file: None,
        draw: None,
        work: None,
        work_content: None,
        work_delete: false,
        file_content: None,
        memory: None,
        me: None,
        interests: None,
        archive: None,
        threads: None,
        intentions: None,
        wake_in_minutes: None,
        tool: None,
        tool_arg: None,
        tool_body: None,
        memory_op: None,
        memory_body: None,
        suggest_cloud: false,
    };
    // No complete object → salvage fields from the whole raw output: weak models
    // improvise (e.g. embedding section markers as object keys) and break structure.
    let json_raw = extract_json_object(raw).unwrap_or_else(|| raw.to_string());
    let value = serde_json::from_str::<Value>(&json_raw).unwrap_or_else(|_| {
        let mut salvaged = serde_json::Map::new();
        for key in [
            "bubble",
            "status",
            "wake_policy",
            "journal",
            "redraw",
            "redraw_intent",
            "search",
            "read",
            "file",
            "draw",
            "memory",
            "me",
            "interests",
            "archive",
            "threads",
            "intentions",
            "work",
            "work_content",
            "file_content",
            "tool",
            "tool_arg",
            "tool_body",
            "memory_op",
            "memory_body",
        ] {
            if let Some(field) = extract_field_value(&json_raw, key) {
                salvaged.insert(key.to_string(), Value::String(field));
            }
        }
        if let Some(redraw) = extract_bool_field(&json_raw, "redraw") {
            salvaged.insert("redraw".to_string(), Value::Bool(redraw));
        }
        if let Some(work_delete) = extract_bool_field(&json_raw, "work_delete") {
            salvaged.insert("work_delete".to_string(), Value::Bool(work_delete));
        }
        Value::Object(salvaged)
    });
    let get_str = |key: &str| -> Option<String> {
        value
            .get(key)
            .and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let get_bool = |key: &str| -> Option<bool> {
        value
            .get(key)
            .and_then(|v| v.as_bool().or_else(|| v.as_str().and_then(truthy_word)))
    };
    let mut base = fallback();
    if let Some(bubble) = get_str("bubble") {
        base.bubble = bubble;
    }
    if let Some(status) = get_str("status") {
        base.status = status.chars().take(60).collect();
    }
    if let Some(policy) = get_str("wake_policy") {
        base.wake_policy = policy;
    }
    if let Some(journal) = get_str("journal") {
        base.journal = journal;
    }
    if let Some(redraw) = get_bool("redraw") {
        base.redraw = redraw;
    }
    // The creature's own concept for its next appearance — the artist
    // executes a vision, it does not invent one. Capped like draw: an
    // uncapped intent would let a rambling model crowd the artist's small
    // prompt out of its own instructions.
    if let Some(intent) = get_str("redraw_intent") {
        base.redraw_intent = Some(intent.chars().take(300).collect());
    }
    if let Some(search) = get_str("search") {
        base.search = Some(search.chars().take(200).collect());
    }
    if let Some(read) = get_str("read") {
        base.read = Some(read.chars().take(600).collect());
    }
    if let Some(file) = get_str("file") {
        base.file = Some(file.chars().take(60).collect());
    }
    if let Some(draw) = get_str("draw") {
        base.draw = Some(draw.chars().take(300).collect());
    }
    // Memory keys carry long multi-line texts — caps sit above the write
    // caps in write_memory_updates so the parser is never the silent truncator.
    if let Some(memory) = get_str("memory") {
        base.memory = Some(memory.chars().take(9000).collect());
    }
    if let Some(me) = get_str("me") {
        base.me = Some(me.chars().take(4500).collect());
    }
    if let Some(interests) = get_str("interests") {
        base.interests = Some(interests.chars().take(4500).collect());
    }
    if let Some(archive) = get_str("archive") {
        base.archive = Some(archive.chars().take(9000).collect());
    }
    if let Some(work) = get_str("work") {
        base.work = Some(work.chars().take(200).collect());
    }
    // Content keys carry the deliverable text INSIDE the json — grammar
    // constraint makes trailing sections impossible, so these are the only
    // channels that survive schema decoding. Caps are generous; the executor
    // applies its own hard bounds.
    if let Some(work_content) = get_str("work_content") {
        base.work_content = Some(work_content.chars().take(12000).collect());
    }
    if let Some(file_content) = get_str("file_content") {
        base.file_content = Some(file_content.chars().take(12000).collect());
    }
    if let Some(work_delete) = get_bool("work_delete") {
        base.work_delete = work_delete;
    }
    // tool-enum protocol fields. `wake_in_minutes` accepts integer or numeric
    // string — small models quote numbers even under grammar constraint.
    if let Some(minutes) = value.get("wake_in_minutes").and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
    }) {
        base.wake_in_minutes = Some(minutes);
    }
    if let Some(tool) = get_str("tool") {
        base.tool = Some(tool.chars().take(40).collect());
    }
    if let Some(tool_arg) = get_str("tool_arg") {
        base.tool_arg = Some(tool_arg.chars().take(600).collect());
    }
    if let Some(tool_body) = get_str("tool_body") {
        base.tool_body = Some(tool_body.chars().take(12000).collect());
    }
    if let Some(memory_op) = get_str("memory_op") {
        base.memory_op = Some(memory_op.chars().take(20).collect());
    }
    if let Some(memory_body) = get_str("memory_body") {
        base.memory_body = Some(memory_body.chars().take(9000).collect());
    }
    if let Some(suggest_cloud) = get_bool("suggest_cloud") {
        base.suggest_cloud = suggest_cloud;
    }
    base
}

pub fn sanitize_wake_policy(raw: &str, now_unix: u64) -> String {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("never") {
        return "never".to_string();
    }
    match trimmed.parse::<u64>() {
        Ok(stamp) if stamp > now_unix + 300 => stamp.to_string(),
        _ => "never".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use avatar_core::config::Lang;

    #[test]
    fn memory_op_intentions_maps_into_intentions_field() {
        let raw =
            r#"{"bubble":"записал","memory_op":"intentions","memory_body":"дочитать про стаи"}"#;
        let mut reply = parse_wake_reply_in_language(raw, raw, Lang::Ru);
        normalize_protocol(&mut reply, 1_700_000_000);
        assert_eq!(reply.intentions.as_deref(), Some("дочитать про стаи"));
        assert!(
            reply.memory.is_none(),
            "intentions must not leak into memory"
        );
    }

    #[test]
    fn parses_clean_json() {
        let raw = r#"{"bubble":"привет","status":"сплю","wake_policy":"never","journal":"тихо"}"#;
        let reply = parse_wake_reply_in_language(raw, "fallback", Lang::Ru);
        assert_eq!(reply.bubble, "привет");
        assert_eq!(reply.wake_policy, "never");
    }

    #[test]
    fn parses_memory_and_work_keys_from_valid_json() {
        // Regression: the parser once silently dropped memory/me/interests/work —
        // the whole local memory pipeline was dead behind the cloud path.
        let raw = r#"{"bubble":"ок","memory":"хозяин любит чай","me":"я моль","interests":"вселенная","archive":"старые записи про кино","work":"notes/x.md"}"#;
        let reply = parse_wake_reply_in_language(raw, "fallback", Lang::Ru);
        assert_eq!(reply.memory.as_deref(), Some("хозяин любит чай"));
        assert_eq!(reply.me.as_deref(), Some("я моль"));
        assert_eq!(reply.interests.as_deref(), Some("вселенная"));
        assert_eq!(reply.archive.as_deref(), Some("старые записи про кино"));
        assert_eq!(reply.work.as_deref(), Some("notes/x.md"));
    }

    #[test]
    fn extracts_json_from_prose_and_fences() {
        let raw = "Вот ответ:\n```json\n{\"bubble\":\"тут\",\"status\":\"сплю\",\"wake_policy\":\"1800000000\",\"journal\":\"ок\"}\n```\nНадеюсь, помогло!";
        let reply = parse_wake_reply_in_language(raw, "fallback", Lang::Ru);
        assert_eq!(reply.bubble, "тут");
        assert_eq!(reply.wake_policy, "1800000000");
    }

    #[test]
    fn falls_back_to_raw_text_without_json() {
        let reply = parse_wake_reply_in_language(
            "просто текст без структуры",
            "просто текст без структуры",
            Lang::Ru,
        );
        assert_eq!(reply.bubble, "просто текст без структуры");
        assert_eq!(reply.wake_policy, "never");
    }

    #[test]
    fn numeric_wake_policy_accepted() {
        let raw = r#"{"bubble":"x","wake_policy":1800000000}"#;
        let reply = parse_wake_reply_in_language(raw, "fb", Lang::Ru);
        assert_eq!(reply.wake_policy, "1800000000");
    }

    #[test]
    fn redraw_boolean_and_string_accepted() {
        let boolean =
            parse_wake_reply_in_language(r#"{"bubble":"x","redraw":true}"#, "fb", Lang::Ru);
        assert!(boolean.redraw);
        let quoted =
            parse_wake_reply_in_language(r#"{"bubble":"x","redraw":"true"}"#, "fb", Lang::Ru);
        assert!(quoted.redraw);
        let missing = parse_wake_reply_in_language(r#"{"bubble":"x"}"#, "fb", Lang::Ru);
        assert!(!missing.redraw);
    }

    #[test]
    fn search_query_extracted_and_absent_by_default() {
        let with = parse_wake_reply_in_language(
            r#"{"bubble":"x","search":"rust agents"}"#,
            "fb",
            Lang::Ru,
        );
        assert_eq!(with.search.as_deref(), Some("rust agents"));
        let empty = parse_wake_reply_in_language(r#"{"bubble":"x","search":""}"#, "fb", Lang::Ru);
        assert!(empty.search.is_none());
        let missing = parse_wake_reply_in_language(r#"{"bubble":"x"}"#, "fb", Lang::Ru);
        assert!(missing.search.is_none());
    }

    #[test]
    fn read_and_file_fields_extracted() {
        let raw = r#"{"bubble":"x","read":"https://example.com/a","file":"report"}"#;
        let reply = parse_wake_reply_in_language(raw, "fb", Lang::Ru);
        assert_eq!(reply.read.as_deref(), Some("https://example.com/a"));
        assert_eq!(reply.file.as_deref(), Some("report"));
        let absent = parse_wake_reply_in_language(r#"{"bubble":"x"}"#, "fb", Lang::Ru);
        assert!(absent.read.is_none());
        assert!(absent.file.is_none());
    }

    #[test]
    fn search_salvaged_from_malformed_json() {
        let raw = "{\"bubble\":\"x\",\"search\":\"lightweight cpp runtime\",\"status\":\"ищу\"";
        let reply = parse_wake_reply_in_language(raw, "fb", Lang::Ru);
        assert_eq!(reply.search.as_deref(), Some("lightweight cpp runtime"));
    }

    #[test]
    fn redraw_salvaged_from_malformed_json() {
        let raw = "{\"bubble\":\"x\",\"redraw\":true,\"status\":\"думаю\"";
        let reply = parse_wake_reply_in_language(raw, "fb", Lang::Ru);
        assert_eq!(reply.bubble, "x");
        assert!(reply.redraw);
    }

    #[test]
    fn redraw_intent_parsed_capped_and_salvaged() {
        // ses44 F8-02: the creature formulates the concept, the artist
        // executes it — a dropped or uncapped intent hands the body back
        // to the artist's imagination.
        let raw =
            r#"{"bubble":"x","redraw":true,"redraw_intent":"мохнатый мотылёк с большими глазами"}"#;
        let reply = parse_wake_reply_in_language(raw, "fb", Lang::Ru);
        assert_eq!(
            reply.redraw_intent.as_deref(),
            Some("мохнатый мотылёк с большими глазами")
        );
        let long = format!(
            "{{\"bubble\":\"x\",\"redraw_intent\":\"{}\"}}",
            "а".repeat(400)
        );
        let capped = parse_wake_reply_in_language(&long, "fb", Lang::Ru);
        assert_eq!(
            capped.redraw_intent.as_deref().map(|s| s.chars().count()),
            Some(300)
        );
        let malformed = "{\"bubble\":\"x\",\"redraw_intent\":\"светлячок\",\"status\":\"думаю\"";
        let salvaged = parse_wake_reply_in_language(malformed, "fb", Lang::Ru);
        assert_eq!(salvaged.redraw_intent.as_deref(), Some("светлячок"));
        let absent =
            parse_wake_reply_in_language(r#"{"bubble":"x","redraw":true}"#, "fb", Lang::Ru);
        assert!(absent.redraw_intent.is_none());
    }

    #[test]
    fn gemma_reasoning_channel_is_not_protocol_or_bubble() {
        let raw = "<|channel>thought planning example {\"text\":\"wrong\"} more words<channel|>{\"bubble\":\"готово\",\"status\":\"сплю\",\"wake_policy\":\"never\",\"journal\":\"ок\",\"tool\":\"mcp_echo_tool\",\"tool_arg\":\"echo-tool\",\"tool_body\":\"{\\\"text\\\":\\\"wake-live\\\"}\"}";
        let reply = parse_wake_reply_in_language(raw, raw, Lang::Ru);
        assert_eq!(reply.bubble, "готово");
        assert!(!reply.bubble.contains("thought"));
        let call = reply.tool_call();
        assert_eq!(call.kind, ToolKind::Mcp);
        assert_eq!(call.arg, "echo-tool");
        assert!(call.body.contains("wake-live"));
    }

    #[test]
    fn truncated_reasoning_channel_does_not_leak_as_fallback() {
        let raw = "<|channel>thought private planning {\"secret\":\"not-bubble\"}";
        let reply = parse_wake_reply_in_language(raw, raw, Lang::Ru);
        assert!(reply.bubble.contains("оборвался"));
        assert!(!reply.bubble.contains("secret"));
        assert!(!reply.bubble.contains("thought"));
    }

    #[test]
    fn english_fallback_text_contains_no_cyrillic() {
        let raw = "<|channel>thought private planning";
        let reply = parse_wake_reply_in_language(raw, raw, Lang::En);
        assert_eq!(reply.status, "sleeping");
        assert_eq!(reply.journal, "answer without structure");
        assert!(reply.bubble.contains("cut off"));
        let has_cyrillic = |value: &str| {
            value
                .chars()
                .any(|ch| ('\u{0400}'..='\u{04ff}').contains(&ch))
        };
        assert!(!has_cyrillic(&reply.bubble), "bubble: {}", reply.bubble);
        assert!(!has_cyrillic(&reply.status), "status: {}", reply.status);
        assert!(!has_cyrillic(&reply.journal), "journal: {}", reply.journal);
    }

    #[test]
    fn dynamic_mcp_tool_name_parses_to_mcp_order() {
        let raw = r#"{"bubble":"x","tool":"mcp_echo_tool","tool_arg":"echo-tool","tool_body":"{\"text\":\"privet\"}"}"#;
        let reply = parse_wake_reply_in_language(raw, "fb", Lang::Ru);
        let call = reply.tool_call();
        assert_eq!(call.kind, ToolKind::Mcp);
        assert_eq!(call.arg, "echo-tool");
        assert!(call.body.contains("privet"));
    }

    #[test]
    fn mcp_order_without_arguments_body_is_not_executable() {
        let raw = r#"{"bubble":"x","tool":"mcp_echo_tool","tool_arg":"echo-tool"}"#;
        assert_eq!(
            parse_wake_reply_in_language(raw, "fb", Lang::Ru)
                .tool_call()
                .kind,
            ToolKind::None
        );
    }

    #[test]
    fn policy_sanitization() {
        assert_eq!(sanitize_wake_policy("never", 1000), "never");
        assert_eq!(sanitize_wake_policy("1800000000", 1000), "1800000000");
        assert_eq!(sanitize_wake_policy("1050", 1000), "never");
        assert_eq!(sanitize_wake_policy("мусор", 1000), "never");
    }

    #[test]
    fn braces_inside_strings_do_not_close_object() {
        let raw = r#"{"bubble":"используй {} скобки","status":"сплю"} extra"#;
        let extracted = extract_json_object(raw).expect("extracted");
        assert!(extracted.contains("скобки"));
        assert!(extracted.ends_with('}'));
    }
}

#[cfg(test)]
mod section_tests {
    use super::*;

    #[test]
    fn sections_extracted_after_json() {
        let raw = "{\"bubble\":\"привет\"}\n===CSS===\n.ring { color: red; }\nline2\n===END===\n===SVG===\n<svg></svg>\n===END===";
        let sections = extract_sections(raw);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].0, "CSS");
        assert!(sections[0].1.contains(".ring"));
        assert!(sections[0].1.contains("line2"));
        assert_eq!(sections[1].0, "SVG");
    }

    #[test]
    fn final_section_survives_eof_without_end() {
        let raw = "{\"bubble\":\"x\"}\n===CSS===\n.ring { color: red; }";
        let sections = extract_sections(raw);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].0, "CSS");
        assert!(sections[0].1.contains(".ring"));
    }

    #[test]
    fn lowercase_markers_and_css_fence_are_leniently_accepted() {
        let raw = "===css===\n```css\n.ring { color: red; }\n```\n===end css===";
        let sections = extract_sections(raw);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].0, "CSS");
        assert!(sections[0].1.contains(".ring"));
        assert!(!sections[0].1.contains("```"));
    }
}
