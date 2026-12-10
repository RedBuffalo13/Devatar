//! Симуляции — длинные creature-authored процессы под надзором дома (фаза 7).
//! Здесь только честные данные контракта: манифест, статус, валидация. Никакого
//! исполнения — супервизор принадлежит desktop, tool-сахар — avatar-local.
//!
//! Раскладка каталога `sandbox/sims/<name>/`:
//! - `sim.json` — манифест, пишет существо: команда, аргументы, заметка.
//!   Появление файла и есть заказ на запуск.
//! - `status.json` — пишет ДОМ: pid, состояние, времена. Существо только читает.
//! - `sim.stop` — маркер остановки: пишет существо или владелец, дом исполняет.
//! - `frames/`, `metrics.jsonl` — продукция самой симуляции, дом не трогает.
//! - `stdout.log`/`stderr.log` — захват дома для диагностики.

use crate::atomic::write_atomic;
use crate::config::Lang;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Потолок одновременно живых симуляций: машина несёт ещё и LLM-inference,
/// а неограниченный параллелизм creature-authored кода — нечестный расход
/// хозяйского железа. Константа, не настройка: решение бюджета — одно на дом.
pub const MAX_CONCURRENT_SIMS: usize = 2;

pub const MANIFEST_FILE: &str = "sim.json";
pub const STATUS_FILE: &str = "status.json";
pub const STOP_FILE: &str = "sim.stop";

/// Заказ на симуляцию, написанный существом. Дом валидирует форму и имя,
/// но не судит содержимое команды — как и в deep-exec, закон здесь хартия,
/// а не механизм; техника лишь честно фиксирует и ограничивает числом.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SimManifest {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub created_unix: u64,
}

/// Состояние, которое дом пишет о симуляции. Слово honest в том, что
/// промежуточных приукрашиваний нет: запущена, жива, завершилась с кодом,
/// убита, отклонена или оборвана смертью самого дома.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SimStatus {
    pub state: String,
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub started_unix: u64,
    #[serde(default)]
    pub ended_unix: u64,
    #[serde(default)]
    pub detail: String,
}

impl SimStatus {
    pub fn running(pid: u32, started_unix: u64) -> Self {
        Self {
            state: "running".to_string(),
            pid,
            started_unix,
            ended_unix: 0,
            detail: String::new(),
        }
    }

    pub fn terminal(state: &str, started_unix: u64, ended_unix: u64, detail: String) -> Self {
        Self {
            state: state.to_string(),
            pid: 0,
            started_unix,
            ended_unix,
            detail,
        }
    }

    pub fn is_alive_state(&self) -> bool {
        self.state == "running"
    }
}

/// Корень всех симуляций внутри мастерской существа.
pub fn sims_root(sandbox_dir: &Path) -> PathBuf {
    sandbox_dir.join("sims")
}

pub fn sim_dir(sandbox_dir: &Path, name: &str) -> PathBuf {
    sims_root(sandbox_dir).join(name)
}

/// Имя симуляции — та же дисциплина, что grammar-имена: маленькие буквы,
/// цифры, дефис и подчёркивание, непустое, короткое. Имя становится каталогом
/// и частью файловых путей — произвольный юникод здесь недопустим.
pub fn validate_sim_name(name: &str, lang: Lang) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(match lang {
            Lang::Ru => "имя симуляции пустое".to_string(),
            Lang::En => "simulation name is empty".to_string(),
        });
    }
    if trimmed.chars().count() > 40 {
        return Err(match lang {
            Lang::Ru => "имя симуляции длиннее 40 знаков".to_string(),
            Lang::En => "simulation name is longer than 40 characters".to_string(),
        });
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(match lang {
            Lang::Ru => {
                "имя симуляции — только маленькие латинские буквы, цифры, дефис и подчёркивание"
                    .to_string()
            }
            Lang::En => {
                "simulation name may contain only lowercase Latin letters, digits, hyphens and underscores"
                    .to_string()
            }
        });
    }
    Ok(())
}

/// Валидация заказа: имя грамматично, команда непуста. Дубликат живого имени
/// и потолок concurrent — забота супервизора/исполнителя, не этой функции:
/// они зависят от состояния, а функция чиста.
pub fn validate_manifest(name: &str, manifest: &SimManifest, lang: Lang) -> Result<(), String> {
    validate_sim_name(name, lang)?;
    if manifest.command.trim().is_empty() {
        return Err(match lang {
            Lang::Ru => "команда симуляции пустая".to_string(),
            Lang::En => "simulation command is empty".to_string(),
        });
    }
    Ok(())
}

pub fn read_manifest(dir: &Path) -> Option<SimManifest> {
    let text = fs::read_to_string(dir.join(MANIFEST_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_status(dir: &Path, status: &SimStatus) -> io::Result<()> {
    let raw = serde_json::to_vec_pretty(status)?;
    write_atomic(&dir.join(STATUS_FILE), &raw)
}

pub fn read_status(dir: &Path) -> Option<SimStatus> {
    let text = fs::read_to_string(dir.join(STATUS_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Перечень каталогов симуляций — только имена, reconcile сам решает, что
/// с каждым делать. Несуществующий корень — пустой перечень, не ошибка:
/// отсутствие симуляций нормальное состояние дома.
pub fn list_sim_dirs(sandbox_dir: &Path) -> Vec<(String, PathBuf)> {
    let root = sims_root(sandbox_dir);
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()
                .map(|name| (name.to_string(), entry.path()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_validation_accepts_grammar_and_rejects_freeform() {
        assert!(validate_sim_name("murve-seeds-5", Lang::Ru).is_ok());
        assert!(validate_sim_name("vlife_eta1", Lang::Ru).is_ok());
        assert!(validate_sim_name("", Lang::Ru).is_err());
        assert!(
            validate_sim_name("Murve", Lang::Ru).is_err(),
            "uppercase is not grammar"
        );
        assert!(
            validate_sim_name("мурве", Lang::Ru).is_err(),
            "cyrillic is not grammar"
        );
        assert!(
            validate_sim_name("a b", Lang::Ru).is_err(),
            "spaces are not grammar"
        );
        assert!(validate_sim_name(&"x".repeat(41), Lang::Ru).is_err());
    }

    #[test]
    fn manifest_validation_requires_command() {
        let mut manifest = SimManifest {
            command: String::new(),
            args: vec![],
            note: String::new(),
            created_unix: 0,
        };
        assert!(validate_manifest("ok-name", &manifest, Lang::Ru).is_err());
        manifest.command = "python".to_string();
        assert!(validate_manifest("ok-name", &manifest, Lang::Ru).is_ok());
        assert!(validate_manifest("Bad Name", &manifest, Lang::Ru).is_err());
    }

    #[test]
    fn validation_errors_keep_russian_bytes_and_have_english_twins() {
        assert_eq!(
            validate_sim_name("", Lang::Ru).unwrap_err(),
            "имя симуляции пустое"
        );
        assert_eq!(
            validate_sim_name("", Lang::En).unwrap_err(),
            "simulation name is empty"
        );
        let english = validate_sim_name("Bad Name", Lang::En).unwrap_err();
        assert_eq!(
            english,
            "simulation name may contain only lowercase Latin letters, digits, hyphens and underscores"
        );
        assert!(
            !english
                .chars()
                .any(|ch| matches!(ch, 'А'..='я' | 'Ё' | 'ё')),
            "English sim validation must not leak Cyrillic: {english}"
        );
        let manifest = SimManifest {
            command: " ".to_string(),
            args: vec![],
            note: String::new(),
            created_unix: 0,
        };
        assert_eq!(
            validate_manifest("ok-name", &manifest, Lang::Ru).unwrap_err(),
            "команда симуляции пустая"
        );
        assert_eq!(
            validate_manifest("ok-name", &manifest, Lang::En).unwrap_err(),
            "simulation command is empty"
        );
    }

    #[test]
    fn status_roundtrip() {
        let root = std::env::temp_dir().join(format!("simtest-{}", std::process::id()));
        fs::create_dir_all(&root).expect("root");
        let status = SimStatus::running(4242, 1000);
        write_status(&root, &status).expect("write");
        let read = read_status(&root).expect("read");
        assert_eq!(read.pid, 4242);
        assert!(read.is_alive_state());
        let terminal = SimStatus::terminal("exited:0", 1000, 2000, String::new());
        write_status(&root, &terminal).expect("write2");
        let read = read_status(&root).expect("read2");
        assert!(!read.is_alive_state());
        assert_eq!(read.state, "exited:0");
        let _ = fs::remove_dir_all(&root);
    }
}
