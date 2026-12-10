use crate::atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentBubble {
    pub timestamp: String,
    pub body: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactMeta {
    pub name: String,
    pub created_unix: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Doorbell,
    Alarm,
    None,
}

#[derive(Clone, Debug)]
pub struct Mailbox {
    dir: PathBuf,
    /// Shared so clones see the same live setting — they are the same mailbox.
    artifacts_override: std::sync::Arc<std::sync::Mutex<Option<PathBuf>>>,
    /// Serializes read-modify-write cycles on to_devin.txt: the UI append
    /// and the wake's consume otherwise race (append lands between the
    /// wake's read and its rewrite and gets silently eaten).
    mail_io_lock: std::sync::Arc<std::sync::Mutex<()>>,
}

impl Mailbox {
    pub fn new(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            artifacts_override: std::sync::Arc::new(std::sync::Mutex::new(None)),
            mail_io_lock: std::sync::Arc::new(std::sync::Mutex::new(())),
        })
    }

    /// Live-update the artifact showcase location. None restores the default
    /// (mailbox/artifacts). Existing artifacts are NOT moved — migration is a
    /// deliberate separate operation.
    pub fn set_artifacts_dir(&self, dir: Option<PathBuf>) {
        *self.artifacts_override.lock().unwrap() = dir;
    }

    /// Where artifacts live right now.
    pub fn artifacts_dir(&self) -> PathBuf {
        self.artifacts_override
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| self.path("artifacts"))
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn append_message(&self, message: &str) -> io::Result<()> {
        self.append_message_with_attachment(message, None)
    }

    pub fn append_message_with_attachment(
        &self,
        message: &str,
        attachment: Option<(&str, &[u8])>,
    ) -> io::Result<()> {
        let trimmed = message.trim();
        if trimmed.len() > 4000 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "message exceeds 4000 bytes",
            ));
        }
        let mut line = trimmed.to_string();
        if let Some((name, bytes)) = attachment {
            let stored = self.write_attachment(name, bytes)?;
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&format!("[вложение: attachments/{stored}]"));
        }
        if line.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "message is empty",
            ));
        }
        let _guard = self
            .mail_io_lock
            .lock()
            .map_err(|_| io::Error::other("mail io lock poisoned"))?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path("to_devin.txt"))?;
        writeln!(file, "{line}")
    }

    /// Remove exactly the lines a wake read from to_devin.txt, preserving
    /// anything appended mid-wake. Runs under the same lock as appends, so
    /// no letter can slip into the gap between read and rewrite.
    pub fn consume_mail(&self, consumed: &str) -> io::Result<()> {
        let _guard = self
            .mail_io_lock
            .lock()
            .map_err(|_| io::Error::other("mail io lock poisoned"))?;
        let path = self.path("to_devin.txt");
        let current = fs::read_to_string(&path).unwrap_or_default();
        let remainder = if current == consumed {
            String::new()
        } else if let Some(tail) = current.strip_prefix(consumed) {
            tail.to_string()
        } else {
            let mut lines: Vec<&str> = current.lines().collect();
            for consumed_line in consumed.lines().filter(|l| !l.trim().is_empty()) {
                if let Some(pos) = lines.iter().position(|l| *l == consumed_line) {
                    lines.remove(pos);
                }
            }
            let mut joined = lines.join("\n");
            if !joined.is_empty() {
                joined.push('\n');
            }
            joined
        };
        write_atomic(&path, remainder.as_bytes())
    }

    fn write_attachment(&self, name: &str, bytes: &[u8]) -> io::Result<String> {
        const MAX_BYTES: usize = 8 * 1024 * 1024;
        if bytes.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "attachment is empty",
            ));
        }
        if bytes.len() > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "attachment exceeds 8 MiB",
            ));
        }
        let sanitized = sanitize_attachment_name(name);
        let stored = format!("{}-{}", crate::now_unix(), sanitized);
        let dir = self.path("attachments");
        fs::create_dir_all(&dir)?;
        write_atomic(&dir.join(&stored), bytes)?;
        Ok(stored)
    }

    pub fn doorbell(&self) -> bool {
        fs::read_to_string(self.path("to_devin.txt"))
            .map(|raw| !raw.trim().is_empty())
            .unwrap_or(false)
    }

    pub fn response(&self) -> Option<AgentBubble> {
        let raw = fs::read_to_string(self.path("from_devin.txt")).ok()?;
        if raw.trim().is_empty() {
            return None;
        }
        let mut lines = raw.lines();
        let timestamp = lines.next().unwrap_or_default().trim().to_string();
        let body = lines.collect::<Vec<_>>().join("\n");
        Some(AgentBubble { timestamp, body })
    }

    pub fn status(&self, lang: crate::config::Lang) -> String {
        fs::read_to_string(self.path("status.txt"))
            .map(|raw| raw.trim().to_string())
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| match lang {
                crate::config::Lang::Ru => "сплю".to_string(),
                crate::config::Lang::En => "sleeping".to_string(),
            })
    }

    pub fn wake_policy_raw(&self) -> String {
        fs::read_to_string(self.path("wake_policy.txt"))
            .map(|raw| raw.trim().to_string())
            .unwrap_or_else(|_| "never".to_string())
    }

    pub fn lock_pid(&self) -> Option<u32> {
        fs::read_to_string(self.path("session.lock"))
            .ok()
            .and_then(|raw| raw.trim().parse::<u32>().ok())
    }

    pub fn write_lock(&self, pid: u32) -> io::Result<()> {
        write_atomic(&self.path("session.lock"), pid.to_string().as_bytes())
    }

    pub fn clear_lock(&self) -> io::Result<()> {
        match fs::remove_file(self.path("session.lock")) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        }
    }

    pub fn signal(&self, free_will_enabled: bool, now_unix: u64, last_wake_unix: u64) -> Signal {
        if self.doorbell() {
            return Signal::Doorbell;
        }
        if crate::free_will::alarm_allowed(
            free_will_enabled,
            &self.wake_policy_raw(),
            now_unix,
            last_wake_unix,
        ) {
            return Signal::Alarm;
        }
        Signal::None
    }

    /// Write a long-form result artifact (search results, reports) authored by
    /// a brain. Stored as `artifacts/<unix>-<slug>.md`; rotated to MAX_ARTIFACTS.
    pub fn write_artifact(&self, slug: &str, content: &str) -> io::Result<String> {
        const MAX_BYTES: usize = 1024 * 1024;
        let trimmed = content.trim();
        if trimmed.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "artifact is empty",
            ));
        }
        if trimmed.len() > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "artifact exceeds 1 MiB",
            ));
        }
        let sanitized = sanitize_attachment_name(slug).replace('.', "_");
        let dir = self.artifacts_dir();
        fs::create_dir_all(&dir)?;
        let stamp = crate::now_unix();
        let mut stored = format!("{stamp}-{}.md", sanitized.trim_end_matches('_'));
        for attempt in 2..100 {
            if !dir.join(&stored).exists() {
                break;
            }
            stored = format!("{stamp}-{}-{attempt}.md", sanitized.trim_end_matches('_'));
        }
        write_atomic(&dir.join(&stored), trimmed.as_bytes())?;
        self.prune_artifacts(&dir);
        Ok(stored)
    }

    /// Binary sibling of `write_artifact` — same deterministic naming and
    /// pruning, arbitrary extension (png for drawn images). The model never
    /// touches the filesystem; Rust writes what it actually produced.
    pub fn write_artifact_bytes(&self, slug: &str, ext: &str, bytes: &[u8]) -> io::Result<String> {
        const MAX_BYTES: usize = 8 * 1024 * 1024;
        if bytes.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "artifact is empty",
            ));
        }
        if bytes.len() > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "artifact exceeds 8 MiB",
            ));
        }
        let clean_ext: String = ext
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .take(8)
            .collect();
        if clean_ext.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad extension"));
        }
        let sanitized = sanitize_attachment_name(slug).replace('.', "_");
        let dir = self.artifacts_dir();
        fs::create_dir_all(&dir)?;
        let stamp = crate::now_unix();
        let mut stored = format!("{stamp}-{}.{clean_ext}", sanitized.trim_end_matches('_'));
        for attempt in 2..100 {
            if !dir.join(&stored).exists() {
                break;
            }
            stored = format!(
                "{stamp}-{}-{attempt}.{clean_ext}",
                sanitized.trim_end_matches('_')
            );
        }
        write_atomic(&dir.join(&stored), bytes)?;
        self.prune_artifacts(&dir);
        Ok(stored)
    }

    #[allow(clippy::needless_return)]
    fn prune_artifacts(&self, dir: &std::path::Path) {
        const MAX_ARTIFACTS: usize = 30;
        let mut artifacts = self.list_artifacts();
        if artifacts.len() > MAX_ARTIFACTS {
            for old in artifacts.split_off(MAX_ARTIFACTS) {
                let _ = fs::remove_file(dir.join(old.name));
            }
        }
    }

    /// Newest-first list of stored artifacts; metadata parsed from filenames.
    pub fn list_artifacts(&self) -> Vec<ArtifactMeta> {
        let Ok(entries) = fs::read_dir(self.artifacts_dir()) else {
            return Vec::new();
        };
        let mut artifacts: Vec<ArtifactMeta> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().to_string();
                let stem = name
                    .strip_suffix(".md")
                    .or_else(|| name.strip_suffix(".png"))
                    .or_else(|| name.strip_suffix(".svg"))
                    .or_else(|| name.strip_suffix(".wav"))?;
                let (stamp, _) = stem.split_once('-')?;
                let created_unix = stamp.parse::<u64>().ok()?;
                Some(ArtifactMeta { name, created_unix })
            })
            .collect();
        artifacts.sort_by_key(|meta| std::cmp::Reverse(meta.created_unix));
        artifacts
    }

    /// Read an artifact by its stored name. The name is validated strictly:
    /// no separators, no parent references, must end with `.md`.
    pub fn read_artifact(&self, name: &str) -> io::Result<String> {
        if name.is_empty()
            || !name.ends_with(".md")
            || name.contains("..")
            || name.contains('/')
            || name.contains('\\')
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid artifact name",
            ));
        }
        fs::read_to_string(self.artifacts_dir().join(name))
    }

    /// Binary sibling of `read_artifact` for drawn images. Same strict
    /// name validation; any artifact extension already vetted at write time.
    pub fn read_artifact_bytes(&self, name: &str) -> io::Result<Vec<u8>> {
        if name.is_empty()
            || name.contains("..")
            || name.contains('/')
            || name.contains('\\')
            || (!name.ends_with(".md")
                && !name.ends_with(".png")
                && !name.ends_with(".svg")
                && !name.ends_with(".wav"))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid artifact name",
            ));
        }
        fs::read(self.artifacts_dir().join(name))
    }

    /// Delete one artifact by name. Same strict validation as reads — the
    /// name must be a plain artifact filename, never a path.
    pub fn delete_artifact(&self, name: &str) -> io::Result<()> {
        if name.is_empty()
            || name.contains("..")
            || name.contains('/')
            || name.contains('\\')
            || (!name.ends_with(".md") && !name.ends_with(".png") && !name.ends_with(".svg"))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid artifact name",
            ));
        }
        fs::remove_file(self.artifacts_dir().join(name))
    }

    pub fn wake_output_path(&self, unix_stamp: u64) -> PathBuf {
        self.dir
            .parent()
            .unwrap_or(self.dir.as_path())
            .join("wakes")
            .join(format!("wake-{unix_stamp}.out.txt"))
    }
}

fn sanitize_attachment_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    let cleaned = cleaned.trim_matches('.');
    if cleaned.is_empty() {
        "file".to_string()
    } else {
        cleaned.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_mailbox() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        std::env::temp_dir().join(format!("avatar-core-mailbox-{stamp}"))
    }

    #[test]
    fn message_append_creates_doorbell() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        assert!(!mailbox.doorbell());
        mailbox.append_message("привет").expect("append");
        assert!(mailbox.doorbell());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn response_splits_timestamp_and_body() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        fs::write(
            mailbox.path("from_devin.txt"),
            "2026-12-02T00:00:00Z\nстрока\nещё",
        )
        .expect("write");
        let bubble = mailbox.response().expect("bubble");
        assert_eq!(bubble.timestamp, "2026-12-02T00:00:00Z");
        assert_eq!(bubble.body, "строка\nещё");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn artifacts_honor_override_dir() {
        // Regression for B-12: the desktop artifact commands joined names
        // onto path("artifacts") even when the user moved the showcase —
        // every artifact operation must agree on artifacts_dir().
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        let showcase = dir.join("custom-showcase");
        mailbox.set_artifacts_dir(Some(showcase.clone()));
        let name = mailbox.write_artifact("note", "содержимое").expect("write");
        assert!(showcase.join(&name).exists());
        assert!(!mailbox.path("artifacts").join(&name).exists());
        assert_eq!(mailbox.read_artifact(&name).expect("read"), "содержимое");
        assert!(mailbox.list_artifacts().iter().any(|a| a.name == name));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn consume_mail_preserves_midwake_appends() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        mailbox.append_message("первая").expect("append");
        let consumed = fs::read_to_string(mailbox.path("to_devin.txt")).expect("read");
        mailbox.append_message("вторая").expect("append");
        mailbox.consume_mail(&consumed).expect("consume");
        let left = fs::read_to_string(mailbox.path("to_devin.txt")).expect("read");
        assert!(left.contains("вторая"), "new letter must survive consume");
        assert!(!left.contains("первая"), "consumed letter must be gone");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn attachment_written_and_marked_on_message_line() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        mailbox
            .append_message_with_attachment("посмотри", Some(("отчёт final.txt", b"data")))
            .expect("append");
        let raw = fs::read_to_string(mailbox.path("to_devin.txt")).expect("raw");
        assert!(raw.contains("[вложение: attachments/"));
        assert!(raw.contains("отчёт_final.txt"));
        let stored = raw
            .split("[вложение: attachments/")
            .nth(1)
            .and_then(|tail| tail.split(']').next())
            .expect("marker");
        let bytes = fs::read(mailbox.path("attachments").join(stored.trim())).expect("file");
        assert_eq!(bytes, b"data");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn attachment_without_text_is_valid_message() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        mailbox
            .append_message_with_attachment("", Some(("a.bin", b"x")))
            .expect("append");
        assert!(mailbox.doorbell());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn empty_attachment_rejected() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        assert!(
            mailbox
                .append_message_with_attachment("текст", Some(("a.bin", b"")))
                .is_err()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn artifact_roundtrip_and_listing() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        let stored = mailbox
            .write_artifact(
                "поиск руст",
                "# Результаты

- ссылка",
            )
            .expect("write");
        assert!(stored.ends_with(".md"));
        assert!(stored.contains("поиск_руст"));
        let list = mailbox.list_artifacts();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, stored);
        assert!(list[0].created_unix > 0);
        let body = mailbox.read_artifact(&stored).expect("read");
        assert!(body.contains("# Результаты"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn artifact_rotation_keeps_newest() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        for index in 0..35 {
            mailbox
                .write_artifact("rot", &format!("artifact {index}"))
                .expect("write");
        }
        let list = mailbox.list_artifacts();
        assert_eq!(list.len(), 30);
        let disk = fs::read_dir(mailbox.path("artifacts"))
            .expect("dir")
            .count();
        assert_eq!(disk, 30);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn artifact_read_rejects_traversal() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        assert!(mailbox.read_artifact("../journal.md").is_err());
        assert!(mailbox.read_artifact("..\\x.md").is_err());
        assert!(mailbox.read_artifact("not-markdown.txt").is_err());
        assert!(mailbox.read_artifact("").is_err());
        assert!(mailbox.delete_artifact("../journal.md").is_err());
        assert!(mailbox.delete_artifact("x.txt").is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn artifact_delete_roundtrip() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        let name = mailbox.write_artifact("doomed", "content").expect("write");
        assert_eq!(mailbox.list_artifacts().len(), 1);
        mailbox.delete_artifact(&name).expect("delete");
        assert!(mailbox.list_artifacts().is_empty());
        assert!(mailbox.delete_artifact(&name).is_err());
        let png = mailbox
            .write_artifact_bytes("pic", "png", b"\x89PNG fake")
            .expect("write png");
        mailbox.delete_artifact(&png).expect("delete png");
        assert!(mailbox.list_artifacts().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn empty_artifact_rejected() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        assert!(mailbox.write_artifact("x", "   ").is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn dangerous_filename_chars_sanitized() {
        let dir = temp_mailbox();
        let mailbox = Mailbox::new(dir.clone()).expect("mailbox");
        mailbox
            .append_message_with_attachment("", Some(("../../evil.txt", b"x")))
            .expect("append");
        let entries = fs::read_dir(mailbox.path("attachments")).expect("dir");
        for entry in entries {
            let name = entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .to_string();
            assert!(!name.contains('/'));
            assert!(!name.chars().any(|c| c == '\\' || c == '/'));
            assert!(!name.starts_with('.'));
            assert!(name.chars().any(|c| c != '.' && c != '-'));
        }
        let _ = fs::remove_dir_all(dir);
    }
}
