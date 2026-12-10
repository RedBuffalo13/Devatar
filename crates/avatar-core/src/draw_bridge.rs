//! Mailbox bridge for image generation ordered by the cloud mind.
//!
//! The creature owns only the order file; the house owns execution and the
//! result. This module keeps that file contract small and testable without
//! knowing how the desktop scheduler drives the diffusion server.
//!
//! Files:
//! - `mailbox/draw_request.json` — one JSON object written by the creature.
//! - `mailbox/draw_request.processing` — rename-aside consumption slot.
//! - `mailbox/draw_result.json` — the latest completed or failed outcome.
//! - `mailbox/draw_trigger` — consume-once notification that the result is ready.

use crate::atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const REQUEST_FILE: &str = "draw_request.json";
pub const PROCESSING_FILE: &str = "draw_request.processing";
pub const RESULT_FILE: &str = "draw_result.json";
pub const TRIGGER_FILE: &str = "draw_trigger";
pub const PROMPT_CAP: usize = 1200;

/// One image-generation order. The prompt is the only creative payload;
/// canvas, backend and model stay owner configuration, never creature input.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DrawRequest {
    pub prompt: String,
    #[serde(default)]
    pub created_unix: u64,
}

impl DrawRequest {
    pub fn validate(&self, lang: crate::config::Lang) -> Result<(), String> {
        if self.prompt.trim().is_empty() {
            return Err(match lang {
                crate::config::Lang::Ru => "заказ рисования без prompt".to_string(),
                crate::config::Lang::En => "picture order without a prompt".to_string(),
            });
        }
        if self.prompt.chars().count() > PROMPT_CAP {
            return Err(match lang {
                crate::config::Lang::Ru => format!("prompt длиннее {PROMPT_CAP} символов"),
                crate::config::Lang::En => format!("prompt is longer than {PROMPT_CAP} characters"),
            });
        }
        if self.created_unix == 0 {
            return Err(match lang {
                crate::config::Lang::Ru => "заказ рисования без created_unix".to_string(),
                crate::config::Lang::En => "picture order without created_unix".to_string(),
            });
        }
        Ok(())
    }
}

/// Consumed request plus its crash provenance. A recovered `.processing`
/// request is reported as interrupted instead of silently run again: image
/// generation is expensive, and an honest resubmission beats a duplicate GPU
/// job after a house crash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsumedDrawRequest {
    pub request: Result<DrawRequest, String>,
    pub interrupted: bool,
}

/// Final outcome of exactly one consumed order. `Completed` requires an
/// artifact name; `Failed` requires an owner/creature-readable error. The
/// semantic pair is validated before the result is durably written.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DrawOutcome {
    Completed,
    Failed,
}

impl DrawOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DrawResult {
    pub outcome: DrawOutcome,
    pub prompt: String,
    #[serde(default)]
    pub artifact: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    pub created_unix: u64,
    pub started_unix: u64,
    pub finished_unix: u64,
    pub duration_secs: u64,
}

impl DrawResult {
    pub fn validate(&self) -> Result<(), String> {
        match self.outcome {
            DrawOutcome::Completed => {
                if self
                    .artifact
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
                {
                    return Err("completed draw result has no artifact".to_string());
                }
                if self.error.is_some() {
                    return Err("completed draw result must not carry an error".to_string());
                }
            }
            DrawOutcome::Failed => {
                if self
                    .error
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
                {
                    return Err("failed draw result has no error".to_string());
                }
                if self.artifact.is_some() {
                    return Err("failed draw result must not carry an artifact".to_string());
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

fn parse_request(raw: &str, lang: crate::config::Lang) -> Result<DrawRequest, String> {
    serde_json::from_str::<DrawRequest>(raw)
        .map_err(|err| match lang {
            crate::config::Lang::Ru => format!("заказ рисования не читается как json: {err}"),
            crate::config::Lang::En => format!("picture order unreadable as json: {err}"),
        })
        .and_then(|request| {
            request.validate(lang)?;
            Ok(request)
        })
}

fn read_request(path: &Path, lang: crate::config::Lang) -> Result<DrawRequest, String> {
    fs::read_to_string(path)
        .map_err(|err| match lang {
            crate::config::Lang::Ru => format!("заказ рисования не читается с диска: {err}"),
            crate::config::Lang::En => format!("picture order unreadable from disk: {err}"),
        })
        .and_then(|raw| parse_request(&raw, lang))
}

/// Consume one request without the read/delete loss race. The `.processing`
/// file intentionally survives this call: it is the caller's durable in-flight
/// marker while generation runs. Call `clear_draw_processing` only after the
/// outcome/notification path has become durable enough that recovery must not
/// mistake this finished order for an interrupted one. Recovery of a
/// crash-after-rename is explicit in `interrupted`; callers must not silently
/// execute that order a second time.
pub fn take_draw_request(
    mailbox_dir: &Path,
    lang: crate::config::Lang,
) -> Option<ConsumedDrawRequest> {
    let processing_path = mailbox_dir.join(PROCESSING_FILE);
    if processing_path.exists() {
        let request = read_request(&processing_path, lang);
        return Some(ConsumedDrawRequest {
            request,
            interrupted: true,
        });
    }
    fs::rename(request_path(mailbox_dir), &processing_path).ok()?;
    let request = read_request(&processing_path, lang);
    Some(ConsumedDrawRequest {
        request,
        interrupted: false,
    })
}

/// Clear the in-flight marker after the outcome path has been attempted.
/// This is deliberately separate from consumption: a diffusion job can outlive
/// the house process, and deleting the marker at read time would make that
/// crash indistinguishable from a request that never existed.
pub fn clear_draw_processing(mailbox_dir: &Path) {
    let _ = fs::remove_file(mailbox_dir.join(PROCESSING_FILE));
}

pub fn write_draw_result(mailbox_dir: &Path, result: &DrawResult) -> Result<(), String> {
    result.validate()?;
    let raw = serde_json::to_vec_pretty(result)
        .map_err(|err| format!("cannot serialize draw result: {err}"))?;
    write_atomic(&result_path(mailbox_dir), &raw)
        .map_err(|err| format!("cannot write draw result: {err}"))
}

pub fn read_draw_result(
    mailbox_dir: &Path,
    lang: crate::config::Lang,
) -> Option<Result<DrawResult, String>> {
    let raw = fs::read_to_string(result_path(mailbox_dir)).ok()?;
    if raw.trim().is_empty() {
        return None;
    }
    Some(
        serde_json::from_str::<DrawResult>(&raw)
            .map_err(|err| match lang {
                crate::config::Lang::Ru => {
                    format!("результат рисования не читается как json: {err}")
                }
                crate::config::Lang::En => format!("picture result unreadable as json: {err}"),
            })
            .and_then(|result| {
                result.validate()?;
                Ok(result)
            }),
    )
}

/// The trigger is deliberately content-light: it is a consume-once wake
/// reason, while `draw_result.json` remains the durable outcome payload.
pub fn write_draw_trigger(mailbox_dir: &Path, finished_unix: u64) -> Result<(), String> {
    write_atomic(
        &trigger_path(mailbox_dir),
        finished_unix.to_string().as_bytes(),
    )
    .map_err(|err| format!("cannot write draw trigger: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        std::env::temp_dir().join(format!("avatar-draw-bridge-{tag}-{stamp}"))
    }

    fn valid_request() -> DrawRequest {
        DrawRequest {
            prompt: "a glass petri dish glowing in a dark room".to_string(),
            created_unix: 1000,
        }
    }

    fn completed_result() -> DrawResult {
        DrawResult {
            outcome: DrawOutcome::Completed,
            prompt: valid_request().prompt,
            artifact: Some("1001-cloud-draw.png".to_string()),
            error: None,
            created_unix: 1000,
            started_unix: 1001,
            finished_unix: 1010,
            duration_secs: 9,
        }
    }

    #[test]
    fn request_validation_accepts_honest_prompt() {
        assert!(valid_request().validate(crate::config::Lang::Ru).is_ok());
    }

    #[test]
    fn request_validation_rejects_empty_and_overflow() {
        let mut request = valid_request();
        request.prompt = "  ".to_string();
        assert!(request.validate(crate::config::Lang::Ru).is_err());
        let mut request = valid_request();
        request.prompt = "x".repeat(PROMPT_CAP + 1);
        assert!(request.validate(crate::config::Lang::Ru).is_err());
        let mut request = valid_request();
        request.created_unix = 0;
        assert!(request.validate(crate::config::Lang::Ru).is_err());
    }

    #[test]
    fn request_consume_once_and_does_not_replay() {
        let root = temp_root("consume");
        fs::create_dir_all(&root).expect("mailbox");
        let raw = serde_json::to_string(&valid_request()).expect("json");
        fs::write(request_path(&root), raw).expect("write");
        let taken = take_draw_request(&root, crate::config::Lang::Ru).expect("taken");
        assert!(!taken.interrupted);
        assert_eq!(taken.request.expect("valid"), valid_request());
        assert!(!request_path(&root).exists());
        let in_flight = take_draw_request(&root, crate::config::Lang::Ru)
            .expect("processing marker is visible");
        assert!(
            in_flight.interrupted,
            "a second reader sees recovery, not a fresh order"
        );
        clear_draw_processing(&root);
        assert!(take_draw_request(&root, crate::config::Lang::Ru).is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn invalid_request_is_consumed_as_error_not_left_forever() {
        let root = temp_root("invalid");
        fs::create_dir_all(&root).expect("mailbox");
        fs::write(request_path(&root), "{\"prompt\":\"\"}").expect("write");
        let taken = take_draw_request(&root, crate::config::Lang::Ru).expect("taken");
        assert!(taken.request.is_err());
        clear_draw_processing(&root);
        assert!(take_draw_request(&root, crate::config::Lang::Ru).is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn crash_after_rename_is_reported_interrupted_not_rerun() {
        let root = temp_root("interrupted");
        fs::create_dir_all(&root).expect("mailbox");
        let raw = serde_json::to_string(&valid_request()).expect("json");
        fs::write(root.join(PROCESSING_FILE), raw).expect("write processing");
        let taken = take_draw_request(&root, crate::config::Lang::Ru).expect("recovered");
        assert!(taken.interrupted);
        assert_eq!(taken.request.expect("valid"), valid_request());
        clear_draw_processing(&root);
        assert!(take_draw_request(&root, crate::config::Lang::Ru).is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn result_roundtrip_and_semantic_validation() {
        let root = temp_root("result");
        fs::create_dir_all(&root).expect("mailbox");
        let result = completed_result();
        write_draw_result(&root, &result).expect("write result");
        let read = read_draw_result(&root, crate::config::Lang::Ru)
            .expect("present")
            .expect("valid");
        assert_eq!(read, result);

        let mut broken = result.clone();
        broken.artifact = None;
        assert!(broken.validate().is_err());
        let mut broken = result;
        broken.outcome = DrawOutcome::Failed;
        broken.error = Some("sd server died".to_string());
        assert!(
            broken.validate().is_err(),
            "failed result cannot keep artifact"
        );
        broken.artifact = None;
        assert!(broken.validate().is_ok());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn trigger_roundtrip_is_a_file_marker() {
        let root = temp_root("trigger");
        fs::create_dir_all(&root).expect("mailbox");
        write_draw_trigger(&root, 1234).expect("trigger");
        assert_eq!(
            fs::read_to_string(trigger_path(&root)).expect("read"),
            "1234"
        );
        let _ = fs::remove_dir_all(root);
    }
}
