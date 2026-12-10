use crate::atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AvatarState {
    pub energy: u8,
    pub bond: u8,
    pub curiosity: u8,
    pub last_user_message_unix: u64,
    pub last_wake_unix: u64,
    pub wakes_launched: u64,
    /// The language THIS life speaks — stamped once at the first wake of an
    /// incarnation and never changed within it: the creature talks the way
    /// its history is written, so a language switch in settings reaches the
    /// creature only through a rebirth (which resets this state). Empty
    /// means unstamped — the next wake stamps it.
    pub incarnation_language: String,
}

impl Default for AvatarState {
    fn default() -> Self {
        Self {
            energy: 72,
            bond: 48,
            curiosity: 42,
            last_user_message_unix: 0,
            last_wake_unix: 0,
            wakes_launched: 0,
            incarnation_language: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AvatarMood {
    Sleeping,
    Listening,
    Waking,
    Thinking,
    Writing,
    Curious,
    Attention,
    Error,
    Muted,
}

impl AvatarState {
    pub fn on_user_message(&mut self, now_unix: u64) {
        self.last_user_message_unix = now_unix;
        self.bond = self.bond.saturating_add(4).min(100);
        self.curiosity = self.curiosity.saturating_add(3).min(100);
    }

    pub fn on_wake_started(&mut self, now_unix: u64) {
        self.last_wake_unix = now_unix;
        self.energy = self.energy.saturating_sub(7);
        self.wakes_launched = self.wakes_launched.saturating_add(1);
    }

    pub fn on_rest(&mut self, elapsed_secs: u64) {
        let recovered = (elapsed_secs / 300).min(20) as u8;
        self.energy = self.energy.saturating_add(recovered).min(100);
        self.bond = self
            .bond
            .saturating_sub((elapsed_secs / 86_400).min(5) as u8);
    }

    pub fn mood(&self, status: &str, free_will_enabled: bool, wake_running: bool) -> AvatarMood {
        let status = status.to_lowercase();
        if status.contains("ошиб") || status.contains("error") {
            return AvatarMood::Error;
        }
        if wake_running {
            return if status.contains("пиш") || status.contains("writ") {
                AvatarMood::Writing
            } else {
                AvatarMood::Thinking
            };
        }
        if !free_will_enabled {
            return AvatarMood::Muted;
        }
        if status.contains("слуш") || status.contains("listen") {
            return AvatarMood::Listening;
        }
        if self.curiosity >= 70 && self.energy >= 30 {
            return AvatarMood::Curious;
        }
        if self.bond <= 25 {
            return AvatarMood::Attention;
        }
        AvatarMood::Sleeping
    }
}

pub fn load_state(path: &Path) -> AvatarState {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_state(path: &Path, state: &AvatarState) -> io::Result<()> {
    let raw = serde_json::to_vec_pretty(state)?;
    write_atomic(path, &raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_message_increases_bond_and_curiosity() {
        let mut state = AvatarState::default();
        let bond = state.bond;
        let curiosity = state.curiosity;
        state.on_user_message(10);
        assert!(state.bond > bond);
        assert!(state.curiosity > curiosity);
        assert_eq!(state.last_user_message_unix, 10);
    }

    #[test]
    fn error_status_wins_over_other_moods() {
        let state = AvatarState::default();
        assert_eq!(state.mood("ошибка", true, true), AvatarMood::Error);
    }

    #[test]
    fn disabled_free_will_is_muted_when_not_running() {
        let state = AvatarState::default();
        assert_eq!(state.mood("сплю", false, false), AvatarMood::Muted);
    }
}
