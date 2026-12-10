//! Reminder storage: `mailbox/reminders.json`, atomically written. The
//! creature orders reminders in whatever words it knows; the house keeps
//! them honest — capped, deduplicated by id, fired exactly once by the
//! scheduler tick INDEPENDENT of free_will (a reminder is the owner's
//! explicit request, not the creature's autonomy).

use crate::atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reminder {
    pub id: u64,
    pub due_unix: u64,
    pub text: String,
    pub created_unix: u64,
}

const MAX_ACTIVE: usize = 20;

fn load(path: &Path) -> Vec<Reminder> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn store(path: &Path, reminders: &[Reminder]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(reminders)
        .map_err(|err| format!("cannot encode reminders: {err}"))?;
    write_atomic(path, json.as_bytes()).map_err(|err| format!("cannot write reminders: {err}"))
}

/// Add a reminder; returns its id. The cap rejects honestly — twenty
/// pending reminders is a pathology, not a use case.
pub fn add(
    path: &Path,
    due_unix: u64,
    text: &str,
    now_unix: u64,
    lang: crate::config::Lang,
) -> Result<u64, String> {
    let mut reminders = load(path);
    if reminders.len() >= MAX_ACTIVE {
        return Err(match lang {
            crate::config::Lang::Ru => {
                format!("уже есть {MAX_ACTIVE} активных напоминаний — лимит дома")
            }
            crate::config::Lang::En => {
                format!("already {MAX_ACTIVE} active reminders — the house cap")
            }
        });
    }
    let text = text.trim();
    if text.is_empty() {
        return Err(match lang {
            crate::config::Lang::Ru => "текст напоминания пуст".to_string(),
            crate::config::Lang::En => "reminder text is empty".to_string(),
        });
    }
    let id = reminders.iter().map(|r| r.id).max().unwrap_or(0) + 1;
    reminders.push(Reminder {
        id,
        due_unix,
        text: text.chars().take(300).collect(),
        created_unix: now_unix,
    });
    store(path, &reminders)?;
    Ok(id)
}

pub fn list(path: &Path) -> Vec<Reminder> {
    let mut reminders = load(path);
    reminders.sort_by_key(|r| r.due_unix);
    reminders
}

pub fn remove(path: &Path, id: u64) -> Result<bool, String> {
    let mut reminders = load(path);
    let before = reminders.len();
    reminders.retain(|r| r.id != id);
    if reminders.len() == before {
        return Ok(false);
    }
    store(path, &reminders)?;
    Ok(true)
}

/// Take everything due at `now_unix` OUT of the store — fired exactly once,
/// even if the widget restarts mid-minute.
pub fn take_due(path: &Path, now_unix: u64) -> Vec<Reminder> {
    let reminders = load(path);
    let (due, pending): (Vec<_>, Vec<_>) =
        reminders.into_iter().partition(|r| r.due_unix <= now_unix);
    if !due.is_empty() {
        let _ = store(path, &pending);
    }
    due
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn store_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("remind-{tag}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("reminders.json")
    }

    #[test]
    fn add_list_take_due_roundtrip() {
        let path = store_path("roundtrip");
        let id = add(
            &path,
            2000,
            "проверить чайник",
            1000,
            crate::config::Lang::Ru,
        )
        .unwrap();
        add(&path, 3000, "второе", 1000, crate::config::Lang::Ru).unwrap();
        assert_eq!(list(&path).len(), 2);
        let due = take_due(&path, 2000);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, id);
        assert_eq!(due[0].text, "проверить чайник");
        // fired exactly once
        assert!(take_due(&path, 2000).is_empty());
        assert_eq!(list(&path).len(), 1);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn remove_and_cap() {
        let path = store_path("cap");
        for index in 0..MAX_ACTIVE {
            add(
                &path,
                2000 + index as u64,
                "x",
                1000,
                crate::config::Lang::Ru,
            )
            .unwrap();
        }
        assert!(add(&path, 9999, "лишнее", 1000, crate::config::Lang::Ru).is_err());
        assert!(remove(&path, 1).unwrap());
        assert!(!remove(&path, 999).unwrap());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
