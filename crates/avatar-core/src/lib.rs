pub mod appearance;
pub mod atomic;
pub mod charter;
pub mod compose_bridge;
pub mod config;
pub mod deep;
pub mod download;
pub mod draw_bridge;
pub mod free_will;
pub mod garden;
pub mod mailbox;
pub mod models;
pub mod paths;
pub mod proc;
pub mod reminders;
pub mod show_bridge;
pub mod sim;
pub mod state;
pub mod time;

pub use config::{
    AppConfig, BrainSources, EmbeddedModelEntry, LOCAL_MODEL_PREFIX, embedded_model_name,
    is_local_model_id, load_config, local_model_name, normalize_model_id, save_config,
    validate_gpu_backend, validate_model_id, validate_selected_model,
};
pub use free_will::{
    MIN_SELF_WAKE_INTERVAL_SECS, WakePolicy, alarm_allowed, alarm_due, parse_wake_policy,
};
pub use mailbox::{AgentBubble, ArtifactMeta, Mailbox, Signal};
pub use paths::{base_dir, config_path, mailbox_dir, state_path};
pub use state::{AvatarMood, AvatarState, load_state, save_state};
pub use time::now_unix;

/// Creature-facing texts name the owner's role through the `{owner}` marker
/// and get the configured owner name substituted at the last moment before
/// the text reaches a mind. Positions are written in the nominative case or
/// replaced by pronouns, because no substitution engine can decline an
/// arbitrary owner-chosen Russian word — see ses45.
pub fn substitute_owner(text: &str, owner: &str) -> String {
    text.replace("{owner}", owner)
}
