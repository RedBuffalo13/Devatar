//! The creature's workshop: the one directory it may overwrite and delete
//! freely. Everything path-shaped passes the canonical-resolution guard —
//! `..`, absolute paths, drive letters and symlink escapes reject honestly
//! with a message the model can act on, because a silent refusal teaches
//! nothing and a wrong path taught the ses22 sandbox to fill with files
//! literally named `search` and `read`.

use crate::reply::extract_sections;
use crate::wake::write_journal_line;
use avatar_core::Mailbox;
use avatar_core::atomic::write_atomic;
use std::fs;
use std::path::{Path, PathBuf};

/// Resolve a creature-supplied relative path inside the sandbox root.
/// The file may not exist yet — canonicalize the nearest existing ancestor
/// and reattach the tail; the prefix check on the canonical root decides.
/// Returns the rejection REASON (not feedback text) so callers phrase it.
pub(crate) fn resolve_sandbox_path(
    sandbox_dir: &Path,
    rel: &str,
    lang: avatar_core::config::Lang,
) -> Result<PathBuf, String> {
    if rel.is_empty() || rel.len() > 200 {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "путь пуст или длиннее 200 символов".to_string(),
            avatar_core::config::Lang::En => {
                "path is empty or longer than 200 characters".to_string()
            }
        });
    }
    // Memory files are written through response keys, never through workshop
    // orders — even capable models keep confusing the two channels, so the
    // rejection names the right mechanism instead of just failing.
    let memoryish = rel.strip_prefix("memory/").unwrap_or(rel);
    if matches!(memoryish, "me.md" | "memory.md" | "interests.md") {
        return Err(match lang {
            avatar_core::config::Lang::Ru => {
                "это файл памяти — он пишется не заказом work, а ключом memory_op/memory_body"
                    .to_string()
            }
            avatar_core::config::Lang::En => {
                "this is a memory file — it is written not by a work order but by the memory_op/memory_body keys"
                    .to_string()
            }
        });
    }
    let path = Path::new(rel);
    if path.is_absolute() || rel.starts_with('/') || rel.contains(':') {
        return Err(match lang {
            avatar_core::config::Lang::Ru => {
                "путь должен быть относительным внутри песочницы".to_string()
            }
            avatar_core::config::Lang::En => "path must be relative inside the sandbox".to_string(),
        });
    }
    if rel.split('/').any(|part| part == ".." || part.is_empty()) {
        return Err(match lang {
            avatar_core::config::Lang::Ru => {
                "путь не должен содержать .. или пустые части".to_string()
            }
            avatar_core::config::Lang::En => "path must not contain .. or empty parts".to_string(),
        });
    }
    let root = match sandbox_dir.canonicalize() {
        Ok(root) => root,
        Err(_) => {
            if fs::create_dir_all(sandbox_dir).is_err() {
                return Err(match lang {
                    avatar_core::config::Lang::Ru => "песочница недоступна".to_string(),
                    avatar_core::config::Lang::En => "sandbox unavailable".to_string(),
                });
            }
            sandbox_dir.canonicalize().map_err(|_| match lang {
                avatar_core::config::Lang::Ru => "песочница недоступна".to_string(),
                avatar_core::config::Lang::En => "sandbox unavailable".to_string(),
            })?
        }
    };
    let target = root.join(rel);
    let resolved = {
        let mut existing = target.clone();
        let mut tail = Vec::new();
        loop {
            if existing.exists() {
                break;
            }
            match existing.file_name() {
                Some(name) => {
                    tail.push(name.to_os_string());
                    existing.pop();
                }
                None => break,
            }
        }
        match existing.canonicalize() {
            Ok(base) => {
                let mut out = base;
                for part in tail.iter().rev() {
                    out.push(part);
                }
                out
            }
            Err(_) => {
                return Err(match lang {
                    avatar_core::config::Lang::Ru => "не удалось разрешить путь".to_string(),
                    avatar_core::config::Lang::En => "could not resolve the path".to_string(),
                });
            }
        }
    };
    if !resolved.starts_with(&root) {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "путь выходит за пределы песочницы".to_string(),
            avatar_core::config::Lang::En => "path escapes the sandbox".to_string(),
        });
    }
    Ok(resolved)
}

/// Recursive tree of the workshop, depth-capped and count-capped: the point
/// is orientation ("what do I have?"), not a full backup listing.
pub fn work_list_feedback(sandbox_dir: &Path, lang: avatar_core::config::Lang) -> String {
    let mut entries: Vec<String> = Vec::new();
    let mut truncated = false;
    fn walk(
        dir: &Path,
        root: &Path,
        depth: usize,
        entries: &mut Vec<String>,
        truncated: &mut bool,
        lang: avatar_core::config::Lang,
    ) {
        if depth > 4 || entries.len() >= 100 {
            *truncated = true;
            return;
        }
        let Ok(read) = fs::read_dir(dir) else {
            return;
        };
        let mut items: Vec<_> = read.flatten().collect();
        items.sort_by_key(|item| item.file_name());
        for item in items {
            if entries.len() >= 100 {
                *truncated = true;
                return;
            }
            let path = item.path();
            let rel = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| path.to_string_lossy().to_string());
            if path.is_dir() {
                entries.push(format!("{rel}/"));
                walk(&path, root, depth + 1, entries, truncated, lang);
            } else {
                let size = item.metadata().map(|m| m.len()).unwrap_or(0);
                entries.push(match lang {
                    avatar_core::config::Lang::Ru => format!("{rel} ({size} байт)"),
                    avatar_core::config::Lang::En => format!("{rel} ({size} bytes)"),
                });
            }
        }
    }
    if sandbox_dir.exists() {
        walk(
            sandbox_dir,
            sandbox_dir,
            1,
            &mut entries,
            &mut truncated,
            lang,
        );
    }
    if entries.is_empty() {
        return match lang {
            avatar_core::config::Lang::Ru => "Мастерская пуста — файлов пока нет.".to_string(),
            avatar_core::config::Lang::En => "The workshop is empty — no files yet.".to_string(),
        };
    }
    let mut out = match lang {
        avatar_core::config::Lang::Ru => format!(
            "Настоящее содержимое твоей мастерской:\n{}",
            entries.join("\n")
        ),
        avatar_core::config::Lang::En => format!(
            "The true contents of your workshop:\n{}",
            entries.join("\n")
        ),
    };
    if truncated {
        out.push_str(match lang {
            avatar_core::config::Lang::Ru => "\n[...список обрезан домом: слишком много файлов...]",
            avatar_core::config::Lang::En => {
                "\n[...list truncated by the house: too many files...]"
            }
        });
    }
    out
}

/// Read a workshop file in chunks: `path` or `path:offset`. The chunk cap
/// matches the page-read cap — the continuation context cannot carry more,
/// and a model that needs the rest orders the next chunk.
pub fn work_read_feedback(
    sandbox_dir: &Path,
    arg: &str,
    lang: avatar_core::config::Lang,
) -> String {
    let (rel, offset) = split_offset(arg);
    let rel = rel.trim().replace('\\', "/");
    let resolved = match resolve_sandbox_path(sandbox_dir, &rel, lang) {
        Ok(path) => path,
        Err(reason) => {
            return match lang {
                avatar_core::config::Lang::Ru => format!(
                    "Дом ОТКЛОНИЛ чтение «{}»: {reason}.",
                    rel.replace('\n', " ")
                ),
                avatar_core::config::Lang::En => format!(
                    "The house REJECTED reading «{}»: {reason}.",
                    rel.replace('\n', " ")
                ),
            };
        }
    };
    let Ok(bytes) = fs::read(&resolved) else {
        return match lang {
            avatar_core::config::Lang::Ru => format!(
                "Файл «{rel}» не существует в мастерской — закажи work_list и посмотри, что есть на самом деле."
            ),
            avatar_core::config::Lang::En => format!(
                "The file «{rel}» does not exist in the workshop — order work_list and look at what is really there."
            ),
        };
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return match lang {
            avatar_core::config::Lang::Ru => {
                format!("«{rel}» — бинарный файл, текстом не читается.")
            }
            avatar_core::config::Lang::En => {
                format!("«{rel}» is a binary file — not readable as text.")
            }
        };
    };
    let total = text.chars().count();
    let chunk: String = text.chars().skip(offset).take(2200).collect();
    if chunk.is_empty() && offset > 0 {
        return match lang {
            avatar_core::config::Lang::Ru => format!(
                "«{rel}» прочитан весь ({total} символов) — смещение {offset} уже за концом файла."
            ),
            avatar_core::config::Lang::En => format!(
                "«{rel}» is fully read ({total} characters) — offset {offset} is already past the end of the file."
            ),
        };
    }
    let read_to = offset + chunk.chars().count();
    let more = if read_to < total {
        match lang {
            avatar_core::config::Lang::Ru => format!(
                "\n[...есть ещё {} символов — закажи work_read «{rel}:{read_to}»...]",
                total - read_to
            ),
            avatar_core::config::Lang::En => format!(
                "\n[...{} more characters — order work_read «{rel}:{read_to}»...]",
                total - read_to
            ),
        }
    } else {
        String::new()
    };
    match lang {
        avatar_core::config::Lang::Ru => format!(
            "Настоящее содержимое «{rel}» (символы {offset}–{read_to} из {total}):\n{chunk}{more}"
        ),
        avatar_core::config::Lang::En => format!(
            "The true contents of «{rel}» (characters {offset}–{read_to} of {total}):\n{chunk}{more}"
        ),
    }
}

/// `notes/x.md:2200` → (`notes/x.md`, 2200). The colon split respects that
/// windows drive letters never reach here (the guard rejects `:` in paths,
/// so a trailing `:digits` is unambiguous).
fn split_offset(arg: &str) -> (&str, usize) {
    let trimmed = arg.trim();
    if let Some(pos) = trimmed.rfind(':')
        && let Ok(offset) = trimmed[pos + 1..].parse::<usize>()
    {
        return (&trimmed[..pos], offset);
    }
    (trimmed, 0)
}

/// Execute a write/delete order inside the sandbox. Rust does the real work
/// and the feedback says exactly what physically happened — the model never
/// has to take its own word for file existence.
/// Journal-rendering context for work feedback: the model name, the date
/// stamp and the incarnation language travel together because they only ever
/// serve the feedback text — packing them keeps the order boundary narrow.
pub(crate) struct WorkFeedbackContext<'a> {
    pub model: &'a str,
    pub date: &'a str,
    pub lang: avatar_core::config::Lang,
}

pub(crate) fn execute_work(
    mailbox: &Mailbox,
    rel_path: &str,
    raw_reply: &str,
    keys: (Option<&str>, bool),
    sandbox_dir: &Path,
    feedback: WorkFeedbackContext<'_>,
) -> String {
    let WorkFeedbackContext { model, date, lang } = feedback;
    let (key_content, key_delete) = keys;
    let journal = |text: String| {
        let header = match lang {
            avatar_core::config::Lang::Ru => format!("- {date} — мастерская ({model}): {text}"),
            avatar_core::config::Lang::En => format!("- {date} — workshop ({model}): {text}"),
        };
        write_journal_line(mailbox, &header);
    };
    let rel = rel_path.trim().replace('\\', "/");
    let reject = |reason: &str| -> String {
        let text = match lang {
            avatar_core::config::Lang::Ru => {
                format!("«{}» отклонён: {reason}", rel.replace('\n', " "))
            }
            avatar_core::config::Lang::En => {
                format!("«{}» rejected: {reason}", rel.replace('\n', " "))
            }
        };
        journal(text.clone());
        match lang {
            avatar_core::config::Lang::Ru => format!(
                "Дом ОТКЛОНИЛ работу с «{rel}»: {reason}. Расскажи ему честно или выбери другой путь."
            ),
            avatar_core::config::Lang::En => format!(
                "The house REJECTED the work on «{rel}»: {reason}. Tell it honestly or choose another path."
            ),
        }
    };
    let resolved = match resolve_sandbox_path(sandbox_dir, &rel, lang) {
        Ok(path) => path,
        Err(reason) => return reject(&reason),
    };

    let sections = extract_sections(raw_reply);
    if key_delete || sections.iter().any(|(name, _)| name == "DELETE") {
        return match fs::remove_file(&resolved) {
            Ok(()) => {
                journal(match lang {
                    avatar_core::config::Lang::Ru => format!("удалён {rel}"),
                    avatar_core::config::Lang::En => format!("deleted {rel}"),
                });
                match lang {
                    avatar_core::config::Lang::Ru => format!("Дом удалил «{rel}» в песочнице."),
                    avatar_core::config::Lang::En => {
                        format!("The house deleted «{rel}» in the sandbox.")
                    }
                }
            }
            Err(_) => {
                journal(match lang {
                    avatar_core::config::Lang::Ru => {
                        format!("удаление {rel} не удалось — файла нет")
                    }
                    avatar_core::config::Lang::En => {
                        format!("deleting {rel} failed — no such file")
                    }
                });
                match lang {
                    avatar_core::config::Lang::Ru => {
                        format!("Файл «{rel}» не существует — удалять нечего.")
                    }
                    avatar_core::config::Lang::En => {
                        format!("The file «{rel}» does not exist — nothing to delete.")
                    }
                }
            }
        };
    }
    // Content-in-key is the primary channel for the same reason as in
    // execute_file_write; the ===WORK=== section is the unconstrained fallback.
    let content = key_content
        .map(str::trim)
        .filter(|body| !body.is_empty())
        .map(str::to_string)
        .or_else(|| {
            sections
                .iter()
                .find(|(name, _)| name == "WORK")
                .map(|(_, body)| body.trim().to_string())
                .filter(|body| !body.is_empty())
        });
    let Some(content) = content else {
        return reject(match lang {
            avatar_core::config::Lang::Ru => {
                "ключ work_content/tool_body пуст и нет work_delete — операция не определена"
            }
            avatar_core::config::Lang::En => {
                "the work_content/tool_body key is empty and there is no work_delete — the operation is undefined"
            }
        });
    };
    if content.len() > 1024 * 1024 {
        return reject(match lang {
            avatar_core::config::Lang::Ru => "файл больше 1 МиБ — лимит песочницы",
            avatar_core::config::Lang::En => "file larger than 1 MiB — the sandbox limit",
        });
    }
    if let Some(parent) = resolved.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return reject(match lang {
            avatar_core::config::Lang::Ru => "не удалось создать подпапку",
            avatar_core::config::Lang::En => "could not create the subfolder",
        });
    }
    match write_atomic(&resolved, content.as_bytes()) {
        Ok(()) => {
            journal(match lang {
                avatar_core::config::Lang::Ru => {
                    format!("записан {rel} ({} байт)", content.len())
                }
                avatar_core::config::Lang::En => {
                    format!("written {rel} ({} bytes)", content.len())
                }
            });
            match lang {
                avatar_core::config::Lang::Ru => format!(
                    "Дом записал «{rel}» в песочнице ({} байт). Файл реально существует — можно ссылаться на него.",
                    content.len()
                ),
                avatar_core::config::Lang::En => format!(
                    "The house wrote «{rel}» in the sandbox ({} bytes). The file really exists — it can be referenced.",
                    content.len()
                ),
            }
        }
        Err(err) => {
            journal(match lang {
                avatar_core::config::Lang::Ru => format!("запись {rel} не удалась: {err}"),
                avatar_core::config::Lang::En => format!("writing {rel} failed: {err}"),
            });
            match lang {
                avatar_core::config::Lang::Ru => {
                    format!("Запись «{rel}» не удалась ({err}) — скажи ему честно.")
                }
                avatar_core::config::Lang::En => {
                    format!("Writing «{rel}» failed ({err}) — tell it honestly.")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("sandbox-{tag}-{}", std::process::id()))
    }

    #[test]
    fn escape_attempts_are_rejected() {
        let dir = sandbox("escape");
        fs::create_dir_all(&dir).unwrap();
        for bad in [
            "../outside.md",
            "notes/../../escape.md",
            "/absolute.md",
            "C:/windows/win.ini",
            "memory.md",
            "memory/me.md",
        ] {
            assert!(
                resolve_sandbox_path(&dir, bad, avatar_core::config::Lang::Ru).is_err(),
                "{bad} must reject"
            );
        }
        assert!(resolve_sandbox_path(&dir, "notes/ok.md", avatar_core::config::Lang::Ru).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn symlink_escape_is_caught() {
        let dir = sandbox("symlink");
        let outside = sandbox("symlink-outside");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&outside).unwrap();
        #[cfg(windows)]
        if std::os::windows::fs::symlink_dir(&outside, dir.join("link")).is_ok() {
            assert!(
                resolve_sandbox_path(&dir, "link/evil.md", avatar_core::config::Lang::Ru).is_err()
            );
        }
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn read_paginates_and_reports_position() {
        let dir = sandbox("read");
        fs::create_dir_all(&dir).unwrap();
        let long = "x".repeat(5000);
        fs::write(dir.join("long.txt"), &long).unwrap();
        let first = work_read_feedback(&dir, "long.txt", avatar_core::config::Lang::Ru);
        assert!(first.contains("0–2200 из 5000"));
        assert!(first.contains("long.txt:2200"));
        let second = work_read_feedback(&dir, "long.txt:4400", avatar_core::config::Lang::Ru);
        assert!(second.contains("4400–5000 из 5000"));
        assert!(!second.contains("есть ещё"));
        let past = work_read_feedback(&dir, "long.txt:9999", avatar_core::config::Lang::Ru);
        assert!(past.contains("за концом"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_shows_tree_with_sizes() {
        let dir = sandbox("list");
        fs::create_dir_all(dir.join("notes")).unwrap();
        fs::write(dir.join("notes/ideas.md"), "abc").unwrap();
        let out = work_list_feedback(&dir, avatar_core::config::Lang::Ru);
        assert!(out.contains("notes/"));
        assert!(out.contains("notes/ideas.md (3 байт)"));
        assert!(
            work_list_feedback(&sandbox("empty-x"), avatar_core::config::Lang::Ru)
                .contains("пуста")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_offset_parses_trailing_digits() {
        assert_eq!(split_offset("notes/x.md"), ("notes/x.md", 0));
        assert_eq!(split_offset("notes/x.md:2200"), ("notes/x.md", 2200));
    }
}
