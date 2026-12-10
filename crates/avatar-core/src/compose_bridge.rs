//! Mailbox bridge for music composition ordered by the cloud mind.
//!
//! Sibling of `draw_bridge`: the creature owns only the order file, the house
//! owns execution and the result. The structural difference is honest: melody
//! synthesis is sub-second pure arithmetic, not a minutes-long GPU job, so the
//! scheduler renders inline on its heartbeat instead of spawning a worker —
//! and a crash-interrupted `.processing` order is simply rendered again
//! (cheap and deterministic), where a diffusion job must never run twice.
//!
//! Files:
//! - `mailbox/compose_request.json` — one JSON object written by the creature.
//! - `mailbox/compose_request.processing` — rename-aside consumption slot.
//! - `mailbox/compose_result.json` — the latest completed or failed outcome.
//! - `mailbox/compose_trigger` — consume-once notification that the result is ready.

use crate::atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const REQUEST_FILE: &str = "compose_request.json";
pub const PROCESSING_FILE: &str = "compose_request.processing";
pub const RESULT_FILE: &str = "compose_result.json";
pub const TRIGGER_FILE: &str = "compose_trigger";
/// 200 notes at ~15 characters per line fit comfortably; the cap rejects a
/// score that would fail rendering anyway before the house spends the work.
pub const SCORE_CAP: usize = 4000;

/// One composition order. The score is the only creative payload; synthesis
/// parameters stay house constants, never creature input.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComposeRequest {
    pub score: String,
    #[serde(default)]
    pub created_unix: u64,
}

impl ComposeRequest {
    pub fn validate(&self, lang: crate::config::Lang) -> Result<(), String> {
        if self.score.trim().is_empty() {
            return Err(match lang {
                crate::config::Lang::Ru => "заказ мелодии без партитуры".to_string(),
                crate::config::Lang::En => "melody order without a score".to_string(),
            });
        }
        if self.score.chars().count() > SCORE_CAP {
            return Err(match lang {
                crate::config::Lang::Ru => format!("партитура длиннее {SCORE_CAP} символов"),
                crate::config::Lang::En => {
                    format!("score is longer than {SCORE_CAP} characters")
                }
            });
        }
        if self.created_unix == 0 {
            return Err(match lang {
                crate::config::Lang::Ru => "заказ мелодии без created_unix".to_string(),
                crate::config::Lang::En => "melody order without created_unix".to_string(),
            });
        }
        Ok(())
    }
}

/// Consumed request plus its crash provenance. Unlike diffusion, a recovered
/// `.processing` order is rendered again — synthesis is cheap and
/// deterministic, so an honest replay beats teaching the creature a
/// resubmission ritual for a sub-second job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsumedComposeRequest {
    pub request: Result<ComposeRequest, String>,
    pub interrupted: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ComposeOutcome {
    Completed,
    Failed,
}

impl ComposeOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComposeResult {
    pub outcome: ComposeOutcome,
    #[serde(default)]
    pub artifact: Option<String>,
    #[serde(default)]
    pub notes: usize,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub error: Option<String>,
    pub created_unix: u64,
    pub finished_unix: u64,
}

impl ComposeResult {
    pub fn validate(&self) -> Result<(), String> {
        match self.outcome {
            ComposeOutcome::Completed => {
                if self
                    .artifact
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
                {
                    return Err("completed compose result has no artifact".to_string());
                }
                if self.error.is_some() {
                    return Err("completed compose result must not carry an error".to_string());
                }
            }
            ComposeOutcome::Failed => {
                if self
                    .error
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
                {
                    return Err("failed compose result has no error".to_string());
                }
                if self.artifact.is_some() {
                    return Err("failed compose result must not carry an artifact".to_string());
                }
            }
        }
        Ok(())
    }
}

pub fn request_path(mailbox_dir: &Path) -> PathBuf {
    mailbox_dir.join(REQUEST_FILE)
}

pub fn result_path(mailbox_dir: &Path) -> PathBuf {
    mailbox_dir.join(RESULT_FILE)
}

pub fn trigger_path(mailbox_dir: &Path) -> PathBuf {
    mailbox_dir.join(TRIGGER_FILE)
}

fn parse_request(raw: &str, lang: crate::config::Lang) -> Result<ComposeRequest, String> {
    serde_json::from_str::<ComposeRequest>(raw)
        .map_err(|err| match lang {
            crate::config::Lang::Ru => format!("заказ мелодии не читается как json: {err}"),
            crate::config::Lang::En => format!("melody order unreadable as json: {err}"),
        })
        .and_then(|request| {
            request.validate(lang)?;
            Ok(request)
        })
}

fn read_request(path: &Path, lang: crate::config::Lang) -> Result<ComposeRequest, String> {
    fs::read_to_string(path)
        .map_err(|err| match lang {
            crate::config::Lang::Ru => format!("заказ мелодии не читается с диска: {err}"),
            crate::config::Lang::En => format!("melody order unreadable from disk: {err}"),
        })
        .and_then(|raw| parse_request(&raw, lang))
}

/// Consume one request without the read/delete loss race — same discipline
/// as the draw bridge: the `.processing` file survives this call as the
/// durable in-flight marker and is cleared only after the outcome path has
/// become durable.
pub fn take_compose_request(
    mailbox_dir: &Path,
    lang: crate::config::Lang,
) -> Option<ConsumedComposeRequest> {
    let processing_path = mailbox_dir.join(PROCESSING_FILE);
    if processing_path.exists() {
        let request = read_request(&processing_path, lang);
        return Some(ConsumedComposeRequest {
            request,
            interrupted: true,
        });
    }
    fs::rename(request_path(mailbox_dir), &processing_path).ok()?;
    let request = read_request(&processing_path, lang);
    Some(ConsumedComposeRequest {
        request,
        interrupted: false,
    })
}

pub fn clear_compose_processing(mailbox_dir: &Path) {
    let _ = fs::remove_file(mailbox_dir.join(PROCESSING_FILE));
}

pub fn write_compose_result(mailbox_dir: &Path, result: &ComposeResult) -> Result<(), String> {
    result.validate()?;
    let raw = serde_json::to_vec_pretty(result)
        .map_err(|err| format!("cannot serialize compose result: {err}"))?;
    write_atomic(&result_path(mailbox_dir), &raw)
        .map_err(|err| format!("cannot write compose result: {err}"))
}

pub fn read_compose_result(
    mailbox_dir: &Path,
    lang: crate::config::Lang,
) -> Option<Result<ComposeResult, String>> {
    let raw = fs::read_to_string(result_path(mailbox_dir)).ok()?;
    if raw.trim().is_empty() {
        return None;
    }
    Some(
        serde_json::from_str::<ComposeResult>(&raw)
            .map_err(|err| match lang {
                crate::config::Lang::Ru => {
                    format!("результат мелодии не читается как json: {err}")
                }
                crate::config::Lang::En => {
                    format!("melody result unreadable as json: {err}")
                }
            })
            .and_then(|result| {
                result.validate()?;
                Ok(result)
            }),
    )
}

/// The trigger is deliberately content-light: it is a consume-once wake
/// reason, while `compose_result.json` remains the durable outcome payload.
pub fn write_compose_trigger(mailbox_dir: &Path, finished_unix: u64) -> Result<(), String> {
    write_atomic(
        &trigger_path(mailbox_dir),
        finished_unix.to_string().as_bytes(),
    )
    .map_err(|err| format!("cannot write compose trigger: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        std::env::temp_dir().join(format!("avatar-compose-bridge-{tag}-{stamp}"))
    }

    fn valid_request() -> ComposeRequest {
        ComposeRequest {
            score: "A4 400\nC5 300\nR 200".to_string(),
            created_unix: 1000,
        }
    }

    #[test]
    fn request_validation_rejects_empty_overflow_and_missing_time() {
        let mut request = valid_request();
        request.score = "  ".to_string();
        assert!(request.validate(crate::config::Lang::Ru).is_err());
        let mut request = valid_request();
        request.score = "A4 100\n".repeat(600);
        assert!(request.validate(crate::config::Lang::Ru).is_err());
        let mut request = valid_request();
        request.created_unix = 0;
        assert!(request.validate(crate::config::Lang::Ru).is_err());
    }

    #[test]
    fn take_is_consume_once_with_processing_provenance() {
        let root = temp_root("take");
        fs::create_dir_all(&root).expect("root");
        let raw = serde_json::to_string(&valid_request()).expect("json");
        fs::write(request_path(&root), raw).expect("request");

        let first = take_compose_request(&root, crate::config::Lang::Ru).expect("first take");
        assert!(!first.interrupted);
        assert!(first.request.is_ok());
        // While the order is in flight the .processing marker exists: a second
        // take IS the crash-recovery read of that same order, never a new one.
        let recovered = take_compose_request(&root, crate::config::Lang::Ru).expect("recovery");
        assert!(recovered.interrupted, ".processing reads as interrupted");
        clear_compose_processing(&root);
        assert!(
            take_compose_request(&root, crate::config::Lang::Ru).is_none(),
            "after the marker clears the order is spent"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn result_semantics_validated_before_write() {
        let root = temp_root("result");
        fs::create_dir_all(&root).expect("root");
        let mut result = ComposeResult {
            outcome: ComposeOutcome::Completed,
            artifact: None,
            notes: 3,
            duration_ms: 900,
            error: None,
            created_unix: 1000,
            finished_unix: 1010,
        };
        assert!(write_compose_result(&root, &result).is_err());
        result.artifact = Some("1001-melody.wav".to_string());
        write_compose_result(&root, &result).expect("write");
        let read = read_compose_result(&root, crate::config::Lang::Ru)
            .expect("some")
            .expect("ok");
        assert_eq!(read.notes, 3);
        assert_eq!(read.duration_ms, 900);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_request_is_consumed_not_looped() {
        let root = temp_root("invalid");
        fs::create_dir_all(&root).expect("root");
        fs::write(request_path(&root), "{\"score\":\"\"}").expect("request");
        let taken = take_compose_request(&root, crate::config::Lang::Ru).expect("take");
        assert!(
            taken.request.is_err(),
            "invalid json shape surfaces as error"
        );
        let _ = fs::remove_dir_all(&root);
    }
}
