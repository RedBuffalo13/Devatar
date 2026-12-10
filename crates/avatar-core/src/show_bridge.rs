//! Mailbox bridge for the cloud creature pointing at its own shelf: it names
//! an artifact, the house opens that artifact in the owner's system viewer.
//!
//! Deliberately the smallest of the three bridges. Opening a window is
//! instant, fire-and-forget and idempotent — there is no minute-long async
//! gap like diffusion and no artifact bytes to write like composition, so
//! there is no crash window in which an order could be lost or meaningfully
//! doubled: a recovered `.processing` order is simply executed again, and
//! opening the same viewer twice is harmless. Consequently there is no wake
//! trigger either — the creature does not wait on an outcome; `show_result.txt`
//! is there for honesty, readable whenever it next wakes naturally.
//!
//! Files:
//! - `mailbox/show_request.txt` — exact artifact filename, one line.
//! - `mailbox/show_request.processing` — rename-aside consumption slot.
//! - `mailbox/show_result.txt` — latest outcome, human- and creature-readable.

use crate::atomic::write_atomic;
use std::fs;
use std::path::{Path, PathBuf};

pub const REQUEST_FILE: &str = "show_request.txt";
pub const PROCESSING_FILE: &str = "show_request.processing";
pub const RESULT_FILE: &str = "show_result.txt";
/// Artifact names are house-generated (`<unix>-<slug>.<ext>`); the cap only
/// rejects input that cannot possibly name a real shelf entry.
pub const NAME_CAP: usize = 200;

pub fn request_path(mailbox_dir: &Path) -> PathBuf {
    mailbox_dir.join(REQUEST_FILE)
}

pub fn result_path(mailbox_dir: &Path) -> PathBuf {
    mailbox_dir.join(RESULT_FILE)
}

/// Validate the raw payload shape — nonempty, single line, no path syntax.
/// Whether the name exists on the shelf is the caller's check: the shelf
/// listing belongs to the mailbox, not to this file contract.
pub fn validate_name(raw: &str, lang: crate::config::Lang) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(match lang {
            crate::config::Lang::Ru => "заказ показа без имени артефакта".to_string(),
            crate::config::Lang::En => "show order without an artifact name".to_string(),
        });
    }
    if name.chars().count() > NAME_CAP {
        return Err(match lang {
            crate::config::Lang::Ru => format!("имя длиннее {NAME_CAP} символов"),
            crate::config::Lang::En => format!("name is longer than {NAME_CAP} characters"),
        });
    }
    if name.contains(['/', '\\']) || name.contains("..") {
        return Err(match lang {
            crate::config::Lang::Ru => "имя артефакта не может содержать путь".to_string(),
            crate::config::Lang::En => "artifact name must not contain a path".to_string(),
        });
    }
    Ok(name.to_string())
}

/// Consume one order rename-aside, mirroring the sibling bridges. The
/// processing slot is removed by the caller after execution; a survivor is
/// crash provenance and is returned first, to be executed again — harmless
/// for an idempotent window open.
pub fn take_show_request(
    mailbox_dir: &Path,
    lang: crate::config::Lang,
) -> Option<Result<String, String>> {
    let processing_path = mailbox_dir.join(PROCESSING_FILE);
    if !processing_path.exists() {
        fs::rename(request_path(mailbox_dir), &processing_path).ok()?;
    }
    let raw = fs::read_to_string(&processing_path).map_err(|err| match lang {
        crate::config::Lang::Ru => format!("заказ показа не читается с диска: {err}"),
        crate::config::Lang::En => format!("show order unreadable from disk: {err}"),
    });
    Some(raw.and_then(|text| validate_name(&text, lang)))
}

pub fn clear_show_processing(mailbox_dir: &Path) {
    let _ = fs::remove_file(mailbox_dir.join(PROCESSING_FILE));
}

pub fn write_show_result(mailbox_dir: &Path, text: &str) -> Result<(), String> {
    write_atomic(&result_path(mailbox_dir), text.as_bytes())
        .map_err(|err| format!("cannot write show result: {err}"))
}

pub fn read_show_result(mailbox_dir: &Path) -> Option<String> {
    let text = fs::read_to_string(result_path(mailbox_dir)).ok()?;
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        std::env::temp_dir().join(format!("avatar-show-bridge-{tag}-{stamp}"))
    }

    #[test]
    fn name_validation_rejects_paths_and_empty() {
        assert!(validate_name("", crate::config::Lang::Ru).is_err());
        assert!(validate_name("  \n", crate::config::Lang::Ru).is_err());
        assert!(validate_name("../charter.md", crate::config::Lang::Ru).is_err());
        assert!(validate_name("a/b.md", crate::config::Lang::Ru).is_err());
        assert!(validate_name("sub\\file.md", crate::config::Lang::Ru).is_err());
        assert_eq!(
            validate_name("1796747329-cloud-draw.png", crate::config::Lang::Ru).expect("valid"),
            "1796747329-cloud-draw.png"
        );
    }

    #[test]
    fn take_is_rename_aside_and_result_roundtrips() {
        let root = temp_root("take");
        fs::create_dir_all(&root).expect("root");
        assert!(take_show_request(&root, crate::config::Lang::Ru).is_none());
        fs::write(request_path(&root), "1001-report.md\n").expect("request");
        let taken = take_show_request(&root, crate::config::Lang::Ru)
            .expect("taken")
            .expect("valid");
        assert_eq!(taken, "1001-report.md");
        // While in flight the same order is what a second take sees — never
        // a new one and never a loss.
        let again = take_show_request(&root, crate::config::Lang::Ru)
            .expect("again")
            .expect("valid");
        assert_eq!(again, "1001-report.md");
        clear_show_processing(&root);
        assert!(take_show_request(&root, crate::config::Lang::Ru).is_none());

        write_show_result(&root, "«1001-report.md» показан хозяину.").expect("result");
        assert_eq!(
            read_show_result(&root).expect("read"),
            "«1001-report.md» показан хозяину."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_payload_is_consumed_as_error_not_looped() {
        let root = temp_root("invalid");
        fs::create_dir_all(&root).expect("root");
        fs::write(request_path(&root), "../escape").expect("request");
        let taken = take_show_request(&root, crate::config::Lang::Ru).expect("taken");
        assert!(taken.is_err(), "traversal payload surfaces as error");
        let _ = fs::remove_dir_all(&root);
    }
}
