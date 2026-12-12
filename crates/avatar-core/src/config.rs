use crate::atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppConfig {
    pub selected_model: Option<String>,
    pub free_will_enabled: bool,
    pub compact_mode: bool,
    pub embedded_models: Vec<EmbeddedModelEntry>,
    pub gpu_backend: String,
    pub brain_sources: BrainSources,
    pub lmstudio_url: String,
    pub models_dir: Option<String>,
    pub image_gen_enabled: bool,
    pub sd_use_gpu: bool,
    pub sd_model_path: Option<String>,
    /// Creature's display name — tray tooltip, window titles, and the wake
    /// prompt's self-reference. Empty means the default "Devatar".
    #[serde(default)]
    pub pet_name: String,
    /// Override for the artifact showcase directory; None = mailbox/artifacts.
    #[serde(default)]
    pub artifacts_dir: Option<String>,
    /// Root of the creature's workshop — the only place it may overwrite and
    /// delete files freely. None = <base>/sandbox.
    #[serde(default)]
    pub sandbox_dir: Option<String>,
    /// Owner-designated notes directory the creature may search READ-ONLY
    /// (`notes_search` tool). None = the tool is off and absent from the
    /// grammar entirely.
    #[serde(default)]
    pub notes_dir: Option<String>,
    /// First-run wizard completion. False on a fresh install; legacy installs
    /// are migrated in load_config.
    #[serde(default)]
    pub first_run_completed: bool,
    /// Owner-editable addition to the free-will system prompt. None = the
    /// built-in text alone.
    #[serde(default)]
    pub freewill_prompt: Option<String>,
    /// Cloud brain for one-shot handoffs — a Devin CLI model id like
    /// `swe-2.1-max`. None = the CLI's own default. Independent of
    /// `selected_model`: the creature's everyday brain never changes here.
    #[serde(default)]
    pub cloud_model: Option<String>,
    /// Owner opt-in for the exec tool on strong minds (LM Studio). Embedded
    /// brains never see exec regardless — the grammar hides it there by law.
    #[serde(default)]
    pub exec_enabled: bool,
    /// Embedded llama.cpp context size override. None = the house default
    /// (6144); always clamped to the model's GGUF-reported maximum at launch —
    /// the trained length is a hard ceiling, not a preference.
    #[serde(default)]
    pub embedded_ctx_size: Option<u32>,
    /// Diffusion image size as "WxH" — the sd.cpp analog of a context budget:
    /// bigger canvases cost quadratically more VRAM and time, and models
    /// trained at 512 degrade at 1024. None = 512x512, the proven default.
    #[serde(default)]
    pub sd_image_size: Option<String>,
    /// Explicit MCP stdio servers for the strong-brain prototype. Empty by
    /// default; the creature cannot edit this list because it lives in the
    /// owner config, not in mailbox state.
    #[serde(default)]
    pub mcp_servers: Vec<McpServerEntry>,
    /// Owner opt-in for letting embedded minds use configured MCP servers.
    /// LM Studio minds are already strong-brain candidates; embedded needs a
    /// separate door because the prototype's safety evidence is model-size
    /// dependent, even though the protocol itself is identical.
    #[serde(default)]
    pub mcp_embedded_enabled: bool,
    /// Master switch of the long form: deep sessions carry a licensed shell
    /// (cloud) or extended hands (local), so the door is owner-opened, never
    /// default. Inside the budget the creature decides autonomously.
    #[serde(default)]
    pub deep_enabled: bool,
    /// Wall-clock ceiling of one deep session in minutes. The house kills
    /// the session itself when it expires — the CLI has no such limit.
    #[serde(default = "default_deep_cap_minutes")]
    pub deep_session_cap_minutes: u32,
    /// Frequency ceiling: at most this many deep sessions per rolling week —
    /// protection of both the wallet and the short-form genre.
    #[serde(default = "default_deep_sessions_per_week")]
    pub deep_sessions_per_week: u32,
    /// Cooldown range between deep sessions in hours: two depths never run
    /// back to back, the house spreads them inside [min, max].
    #[serde(default = "default_deep_gap_min_hours")]
    pub deep_gap_min_hours: u32,
    #[serde(default = "default_deep_gap_max_hours")]
    pub deep_gap_max_hours: u32,
    /// Short cooldown after a depth the wall cut short while its checkpoints
    /// were alive: continuation of a preserved thread must not cool for days.
    /// Applies only when the interrupted session actually wrote checkpoints —
    /// the reward belongs to the discipline, never to the interrupt itself.
    #[serde(default = "default_deep_continuation_gap_hours")]
    pub deep_continuation_gap_hours: u32,
    /// Owner opt-in for the cloud show bridge: the creature may point at a
    /// shelf artifact and the house opens it in the owner's system viewer
    /// without an owner click. A visible but reversible effect — the same
    /// subset of app-control the local `show` tool already carries.
    #[serde(default)]
    pub show_bridge_enabled: bool,
    /// Owner opt-in for Windows toast notifications fired by house events:
    /// reminders, deep completion, finished draw/compose orders. Off means
    /// the widget alone carries every event.
    #[serde(default)]
    pub notifications_enabled: bool,
    /// Project roots the deep form may read — read-only by construction.
    /// Default is the Devatar repository itself, derived at compile time:
    /// this is a personal tamagotchi built on the owner's machine.
    #[serde(default = "default_project_roots")]
    pub project_roots: Vec<String>,
    /// How the creature knows its human: the role-noun substituted into every
    /// creature-facing text. Default «друг» — the relationship is friendship,
    /// not ownership. Creature-facing positions are written in the nominative
    /// case only, because no declension engine can inflect an arbitrary
    /// owner-chosen word; see ses45.
    #[serde(default = "default_owner_name")]
    pub owner_name: String,
    /// Product language: "ru" or "en". Drives the UI, the wizard, and — as
    /// the i18n megaplan lands in ses48/49 — the creature's whole world.
    /// Default "ru" keeps existing installs unchanged; the first-run wizard
    /// asks explicitly with English pre-selected.
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_language() -> String {
    "ru".to_string()
}

/// Accepted language codes. The set is deliberately closed — every entry is
/// a maintained translation surface, not a spellable preference.
pub fn validate_language(language: &str) -> bool {
    matches!(language, "ru" | "en")
}

/// The product language as a type. Creature-facing text is selected by
/// per-language branching at construction: prompts are long interpolated
/// prose, so keyed-string tables would fracture them; a match on Lang keeps
/// both variants whole and adjacent, which is what keeps the translations
/// honest when either side is edited later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn parse(language: &str) -> Lang {
        match language {
            "en" => Lang::En,
            _ => Lang::Ru,
        }
    }

    /// Owner-address fallback for a creature world in this language — the
    /// word must be speakable inside that world's sentences.
    pub fn default_owner_name(self) -> &'static str {
        match self {
            Lang::Ru => "друг",
            Lang::En => "friend",
        }
    }
}

fn default_owner_name() -> String {
    "друг".to_string()
}

fn default_project_roots() -> Vec<String> {
    // CARGO_MANIFEST_DIR is crates/avatar-core at build time — two parents
    // up is the repository root.
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|crates| crates.parent())
        .map(|root| root.to_string_lossy().to_string())
        .into_iter()
        .collect()
}

fn default_deep_cap_minutes() -> u32 {
    60
}
fn default_deep_sessions_per_week() -> u32 {
    2
}
fn default_deep_gap_min_hours() -> u32 {
    24
}
fn default_deep_gap_max_hours() -> u32 {
    72
}
fn default_deep_continuation_gap_hours() -> u32 {
    3
}

/// Validation bounds for the owner-editable deep budget knobs — anti-typo
/// rails, not policy: the policy is the owner's.
pub const DEEP_CAP_MINUTES_RANGE: std::ops::RangeInclusive<u32> = 5..=240;
pub const DEEP_SESSIONS_PER_WEEK_RANGE: std::ops::RangeInclusive<u32> = 1..=14;
pub const DEEP_GAP_HOURS_RANGE: std::ops::RangeInclusive<u32> = 1..=336;
pub const DEEP_CONTINUATION_GAP_HOURS_RANGE: std::ops::RangeInclusive<u32> = 1..=24;

/// Which brain sources the widget may use. Each one degrades independently:
/// a disabled or dead source never affects the others.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BrainSources {
    pub devin_cli: bool,
    pub lmstudio: bool,
    pub embedded: bool,
}

impl Default for BrainSources {
    fn default() -> Self {
        Self {
            devin_cli: true,
            lmstudio: true,
            embedded: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EmbeddedModelEntry {
    pub name: String,
    pub path: String,
}

/// Owner-configured MCP stdio server. This is prototype configuration, not a
/// marketplace: the first enabled entry is used, and every entry is explicit
/// owner intent rather than something the creature can install itself.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpServerEntry {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub enabled: bool,
    /// Owner's hand on the server's surface: original server-side tool names
    /// the creature may use. Empty means everything the server offers — the
    /// house never invent its own blocklist for owner-configured servers.
    #[serde(default)]
    pub tool_allowlist: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            selected_model: None,
            free_will_enabled: true,
            compact_mode: false,
            embedded_models: Vec::new(),
            gpu_backend: "auto".to_string(),
            brain_sources: BrainSources::default(),
            lmstudio_url: "http://localhost:1234".to_string(),
            models_dir: None,
            image_gen_enabled: true,
            sd_use_gpu: true,
            sd_model_path: None,
            pet_name: String::new(),
            artifacts_dir: None,
            sandbox_dir: None,
            notes_dir: None,
            first_run_completed: false,
            freewill_prompt: None,
            cloud_model: None,
            exec_enabled: false,
            embedded_ctx_size: None,
            sd_image_size: None,
            mcp_servers: Vec::new(),
            mcp_embedded_enabled: false,
            deep_enabled: false,
            deep_session_cap_minutes: default_deep_cap_minutes(),
            deep_sessions_per_week: default_deep_sessions_per_week(),
            deep_gap_min_hours: default_deep_gap_min_hours(),
            deep_gap_max_hours: default_deep_gap_max_hours(),
            deep_continuation_gap_hours: default_deep_continuation_gap_hours(),
            show_bridge_enabled: false,
            notifications_enabled: false,
            project_roots: default_project_roots(),
            owner_name: default_owner_name(),
            language: default_language(),
        }
    }
}

pub fn load_config(path: &Path) -> AppConfig {
    let mut config: AppConfig = fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    // Migration: an install that already picked or registered a model lived
    // before the wizard existed — it is not a first run.
    if config.selected_model.is_some() || !config.embedded_models.is_empty() {
        config.first_run_completed = true;
    }
    config
}

pub fn save_config(path: &Path, config: &AppConfig) -> io::Result<()> {
    let raw = serde_json::to_vec_pretty(config)?;
    write_atomic(path, &raw)
}

pub fn validate_model_id(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 128
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub const LOCAL_MODEL_PREFIX: &str = "local:";
pub const EMBEDDED_MODEL_PREFIX: &str = "embedded:";

pub fn embedded_model_name(model: &str) -> Option<&str> {
    model
        .strip_prefix(EMBEDDED_MODEL_PREFIX)
        .filter(|name| !name.is_empty() && validate_embedded_name(name))
}

pub fn validate_embedded_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 120
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn validate_gpu_backend(value: &str) -> bool {
    matches!(value, "auto" | "cuda" | "vulkan" | "cpu")
}

pub fn is_local_model_id(model: &str) -> bool {
    model.starts_with(LOCAL_MODEL_PREFIX)
}

pub fn local_model_name(model: &str) -> Option<&str> {
    model
        .strip_prefix(LOCAL_MODEL_PREFIX)
        .filter(|name| !name.is_empty())
}

/// Validation for the unified selected-model field: bare ids go to the Devin CLI,
/// `local:`-prefixed ids name a model in the local LM Studio server. Local ids are
/// looser because LM Studio accepts publisher/name slugs.
pub fn validate_selected_model(model: &str) -> bool {
    if let Some(name) = model.strip_prefix(LOCAL_MODEL_PREFIX) {
        return !name.is_empty()
            && name.len() <= 200
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':'));
    }
    if let Some(name) = model.strip_prefix(EMBEDDED_MODEL_PREFIX) {
        return validate_embedded_name(name);
    }
    validate_model_id(model)
}

pub fn normalize_model_id(model: Option<String>) -> Option<String> {
    model.and_then(|value| {
        let trimmed = value.trim();
        if validate_selected_model(trimmed) {
            Some(trimmed.to_string())
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_id_validation_accepts_devin_ids() {
        assert!(validate_model_id("swe-2-1-max"));
        assert!(validate_model_id("claude-sonnet-4.6"));
        assert!(!validate_model_id("bad model"));
        assert!(!validate_model_id("../escape"));
        assert!(!validate_model_id(""));
    }

    #[test]
    fn normalize_model_id_rejects_invalid_values() {
        assert_eq!(normalize_model_id(Some(" swe ".into())), Some("swe".into()));
        assert_eq!(normalize_model_id(Some("bad model".into())), None);
        assert_eq!(normalize_model_id(None), None);
    }

    #[test]
    fn local_namespace_accepts_lmstudio_ids() {
        assert!(validate_selected_model("local:gemma-3-4b"));
        assert!(validate_selected_model("local:qwen/qwen3-4b"));
        assert!(is_local_model_id("local:x"));
        assert!(!is_local_model_id("swe-2-1-max"));
        assert_eq!(
            local_model_name("local:qwen/qwen3-4b"),
            Some("qwen/qwen3-4b")
        );
        assert!(!validate_selected_model("local:"));
        assert!(!validate_selected_model("local:bad model"));
        assert_eq!(
            normalize_model_id(Some("local:gemma-3-4b".into())),
            Some("local:gemma-3-4b".into())
        );
    }

    #[test]
    fn embedded_namespace_rules() {
        assert!(validate_selected_model("embedded:gemma-3-4b-q4"));
        assert_eq!(
            embedded_model_name("embedded:gemma-3-4b-q4"),
            Some("gemma-3-4b-q4")
        );
        assert!(!validate_selected_model("embedded:"));
        assert!(!validate_selected_model("embedded:../evil"));
        assert!(!validate_selected_model("embedded:bad name"));
        assert!(validate_gpu_backend("auto"));
        assert!(validate_gpu_backend("cpu"));
        assert!(validate_gpu_backend("cuda"));
        assert!(validate_gpu_backend("vulkan"));
        assert!(!validate_gpu_backend("opencl"));
    }

    #[test]
    fn legacy_config_without_phase_c_fields_reads() {
        let raw = r#"{
            "selected_model": "embedded:gemma",
            "free_will_enabled": true,
            "compact_mode": false,
            "embedded_models": [],
            "gpu_backend": "auto",
            "brain_sources": { "devin_cli": true, "lmstudio": false, "embedded": true },
            "lmstudio_url": "http://localhost:1234"
        }"#;
        let config: AppConfig = serde_json::from_str(raw).expect("legacy config must parse");
        assert_eq!(config.models_dir, None);
        assert!(config.image_gen_enabled);
        assert!(config.sd_use_gpu);
        assert!(!config.brain_sources.lmstudio);
        assert!(config.mcp_servers.is_empty());
        assert!(!config.mcp_embedded_enabled);
        // Deep budget fields did not exist then either — legacy installs
        // must inherit the safe defaults: door closed, 60min/2-per-week/1-3d.
        assert!(!config.deep_enabled);
        assert_eq!(config.deep_session_cap_minutes, 60);
        assert_eq!(config.deep_sessions_per_week, 2);
        assert_eq!(config.deep_gap_min_hours, 24);
        assert_eq!(config.deep_gap_max_hours, 72);
    }

    #[test]
    fn default_config_has_empty_library() {
        let config = AppConfig::default();
        assert!(config.embedded_models.is_empty());
        assert_eq!(config.gpu_backend, "auto");
    }
}

#[cfg(test)]
mod wizard_migration_tests {
    use super::*;

    #[test]
    fn fresh_install_needs_wizard() {
        let config = AppConfig::default();
        assert!(!config.first_run_completed);
    }

    #[test]
    fn legacy_install_with_model_is_migrated() {
        let root = std::env::temp_dir().join(format!("avatar-mig-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("dir");
        let path = root.join("config.json");
        std::fs::write(
            &path,
            r#"{"selected_model":"embedded:gemma","free_will_enabled":true}"#,
        )
        .expect("write");
        let config = load_config(&path);
        assert!(
            config.first_run_completed,
            "legacy with model must skip wizard"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_config_keeps_wizard() {
        let root = std::env::temp_dir().join(format!("avatar-mig2-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("dir");
        let path = root.join("config.json");
        std::fs::write(&path, r#"{"free_will_enabled":true}"#).expect("write");
        let config = load_config(&path);
        assert!(
            !config.first_run_completed,
            "config without models still needs wizard"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
