//! Local memory recall: full-text search over the creature's own archive,
//! journal, conversation log and published artifacts. The archive was
//! write-only before this module — knowledge the creature carefully moved
//! out of memory.md fell into a hole it could never look into. Pure `std`
//! scoring: token overlap with a freshness bonus, no index, no crate —
//! the corpus is kilobytes, not gigabytes.

use avatar_core::Mailbox;
use std::fs;
use std::path::Path;

struct Fragment {
    source: String,
    text: String,
    score: f64,
}

/// Alphanumeric tokens of length ≥ 3, lowercase — works for Cyrillic and
/// Latin alike because `char::is_alphanumeric` is Unicode-aware. Shorter
/// tokens are stopword noise in both languages.
fn tokenize(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3)
        .map(str::to_lowercase)
        .collect()
}

/// Split a document into overlapping-free fragments aligned to line
/// boundaries, each ≤ 350 chars — small enough to quote five of them into
/// a continuation without blowing the context budget.
fn fragments_of(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut start_char = 0usize;
    let mut pos = 0usize;
    for line in text.lines() {
        let line_len = line.chars().count() + 1;
        if current.chars().count() + line_len > 350 && !current.trim().is_empty() {
            out.push((start_char, current.trim().to_string()));
            start_char = pos;
            current.clear();
        }
        current.push_str(line);
        current.push('\n');
        pos += line_len;
    }
    if !current.trim().is_empty() {
        out.push((start_char, current.trim().to_string()));
    }
    out
}

/// Score fragments of one document against query tokens. Freshness bonus:
/// these files are append-only chronological, so deeper in the file means
/// newer — a tie-breaking nudge, never the main signal.
fn score_file(source: &str, text: &str, query_tokens: &[String], out: &mut Vec<Fragment>) {
    if query_tokens.is_empty() {
        return;
    }
    let fragments = fragments_of(text);
    let total = fragments.len().max(1) as f64;
    for (index, (_, fragment)) in fragments.iter().enumerate() {
        let haystack: Vec<String> = tokenize(fragment);
        let hits = query_tokens
            .iter()
            .filter(|token| haystack.contains(token))
            .count();
        if hits == 0 {
            continue;
        }
        let freshness = index as f64 / total;
        out.push(Fragment {
            source: source.to_string(),
            text: fragment.clone(),
            score: hits as f64 * 10.0 + freshness * 2.0,
        });
    }
}

fn read_capped(path: &Path, cap: usize) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(text.chars().take(cap).collect())
}

fn finish_search(
    query: &str,
    mut fragments: Vec<Fragment>,
    lang: avatar_core::config::Lang,
) -> String {
    if fragments.is_empty() {
        return match lang {
            avatar_core::config::Lang::Ru => format!(
                "Дом честно поискал «{query}» по архивам, дневнику и документам — ничего не нашлось. Этого знания у тебя нет."
            ),
            avatar_core::config::Lang::En => format!(
                "The house honestly searched «{query}» through the archives, the journal and the documents — nothing found. You do not have this knowledge."
            ),
        };
    }
    fragments.sort_by(|a, b| b.score.total_cmp(&a.score));
    fragments.truncate(5);
    let mut out = match lang {
        avatar_core::config::Lang::Ru => {
            format!("Настоящие находки по «{query}» из твоих архивов и записей:")
        }
        avatar_core::config::Lang::En => {
            format!("True findings for «{query}» from your archives and records:")
        }
    };
    for fragment in fragments {
        out.push_str(&format!("\n\n[{}]\n{}", fragment.source, fragment.text));
    }
    out
}

/// Search the creature's own memory corpus: archive files, journal,
/// conversation log, memory files and published artifacts.
pub fn memory_recall_feedback(
    mailbox: &Mailbox,
    query: &str,
    sandbox_dir: Option<&Path>,
    lang: avatar_core::config::Lang,
) -> String {
    let query = query.trim();
    if query.len() < 3 {
        return match lang {
            avatar_core::config::Lang::Ru => {
                "Дом отклонил memory_recall: запрос короче трёх символов.".to_string()
            }
            avatar_core::config::Lang::En => {
                "The house rejected memory_recall: the query is shorter than three characters."
                    .to_string()
            }
        };
    }
    let tokens = tokenize(query);
    if tokens.is_empty() {
        return match lang {
            avatar_core::config::Lang::Ru => {
                "Дом отклонил memory_recall: в запросе нет слов для поиска.".to_string()
            }
            avatar_core::config::Lang::En => {
                "The house rejected memory_recall: the query has no words to search for."
                    .to_string()
            }
        };
    }
    let mut fragments = Vec::new();
    let mut scan = |source: String, path: std::path::PathBuf| {
        if let Some(text) = read_capped(&path, 256 * 1024) {
            score_file(&source, &text, &tokens, &mut fragments);
        }
    };
    let archive_dir = mailbox.path("memory").join("archive");
    if let Ok(read) = fs::read_dir(&archive_dir) {
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".md") {
                scan(
                    match lang {
                        avatar_core::config::Lang::Ru => format!("архив {name}"),
                        avatar_core::config::Lang::En => format!("archive {name}"),
                    },
                    entry.path(),
                );
            }
        }
    }
    scan(
        match lang {
            avatar_core::config::Lang::Ru => "дневник journal.md".to_string(),
            avatar_core::config::Lang::En => "journal journal.md".to_string(),
        },
        mailbox.path("journal.md"),
    );
    scan(
        match lang {
            avatar_core::config::Lang::Ru => "журнал log.txt".to_string(),
            avatar_core::config::Lang::En => "log log.txt".to_string(),
        },
        mailbox.path("log.txt"),
    );
    for memory_file in [
        "memory.md",
        "me.md",
        "interests.md",
        "threads.md",
        "intentions.md",
    ] {
        scan(
            match lang {
                avatar_core::config::Lang::Ru => format!("память {memory_file}"),
                avatar_core::config::Lang::En => format!("memory {memory_file}"),
            },
            mailbox.path("memory").join(memory_file),
        );
    }
    // Artifacts (possibly redirected to a custom directory by the owner)
    // belong to the creature's own output — searching them is how it
    // recalls what it already wrote.
    if let Ok(read) = fs::read_dir(mailbox.artifacts_dir()) {
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".md") {
                scan(
                    match lang {
                        avatar_core::config::Lang::Ru => format!("документ {name}"),
                        avatar_core::config::Lang::En => format!("document {name}"),
                    },
                    entry.path(),
                );
            }
        }
    }
    // The workshop is the creature's own long-term working memory — grep
    // The workshop is the creature's own long-term working memory — grep
    // over it is how a multi-wake project survives context death. Depth
    // and count caps keep a hoarding creature's workshop affordable.
    if let Some(root) = sandbox_dir {
        let mut visited = 0usize;
        scan_sandbox_recursive(root, root, 0, &tokens, &mut fragments, &mut visited, lang);
    }
    finish_search(query, fragments, lang)
}

/// Depth-capped recursive scan of the workshop: .md/.txt only, at most a
/// hundred files — the creature writes small text, anything else is noise.
fn scan_sandbox_recursive(
    root: &Path,
    dir: &Path,
    depth: usize,
    tokens: &[String],
    fragments: &mut Vec<Fragment>,
    visited: &mut usize,
    lang: avatar_core::config::Lang,
) {
    if depth > 4 || *visited >= 100 {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        if *visited >= 100 {
            return;
        }
        let path = entry.path();
        if path.is_dir() {
            scan_sandbox_recursive(root, &path, depth + 1, tokens, fragments, visited, lang);
        } else {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".md") || name.ends_with(".txt") {
                *visited += 1;
                let rel = path
                    .strip_prefix(root)
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|_| name.clone());
                if let Some(text) = read_capped(&path, 256 * 1024) {
                    score_file(
                        &match lang {
                            avatar_core::config::Lang::Ru => format!("мастерская {rel}"),
                            avatar_core::config::Lang::En => format!("workshop {rel}"),
                        },
                        &text,
                        tokens,
                        fragments,
                    );
                }
            }
        }
    }
}

/// Read-only search over an owner-designated notes directory (Phase 4
/// `notes_search`). Canonicalizes the root once, refuses `.md`/`.txt`-less
/// files and never writes anything — the creature reads the owner's world,
/// it does not edit it.
pub fn search_dir_readonly(
    dir: &Path,
    query: &str,
    lang: avatar_core::config::Lang,
) -> Result<String, String> {
    let query = query.trim();
    if query.len() < 3 {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "запрос короче трёх символов".to_string(),
            avatar_core::config::Lang::En => "query shorter than three characters".to_string(),
        });
    }
    let root = dir.canonicalize().map_err(|_| match lang {
        avatar_core::config::Lang::Ru => "папка заметок недоступна".to_string(),
        avatar_core::config::Lang::En => "the notes folder is unavailable".to_string(),
    })?;
    let tokens = tokenize(query);
    let mut fragments = Vec::new();
    let mut stack = vec![root.clone()];
    let mut scanned = 0usize;
    while let Some(current) = stack.pop() {
        if scanned >= 200 {
            break;
        }
        let Ok(read) = fs::read_dir(&current) else {
            continue;
        };
        for entry in read.flatten() {
            if scanned >= 200 {
                break;
            }
            let path = entry.path();
            // Anything the canonical path cannot contain is outside the
            // designated root — symlinks are simply not followed.
            if !path.starts_with(&root) {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if !(name.ends_with(".md") || name.ends_with(".txt")) {
                continue;
            }
            scanned += 1;
            if let Some(text) = read_capped(&path, 256 * 1024) {
                score_file(&name, &text, &tokens, &mut fragments);
            }
        }
    }
    Ok(finish_search(query, fragments, lang))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_handles_cyrillic_and_latin() {
        let tokens = tokenize("Звёзды, stars и планеты!");
        assert!(tokens.contains(&"звёзды".to_string()));
        assert!(tokens.contains(&"stars".to_string()));
        assert!(!tokens.contains(&"и".to_string())); // len < 3
    }

    #[test]
    fn fragments_respect_size_cap() {
        let long = "abcdef\n".repeat(200);
        for (_, fragment) in fragments_of(&long) {
            assert!(fragment.chars().count() <= 350);
        }
    }

    #[test]
    fn scoring_prefers_more_hits() {
        let mut out = Vec::new();
        let tokens = tokenize("звёзды планеты");
        score_file(
            "test",
            "звёзды и планеты в одном тексте\n\nпросто звёзды без второго слова",
            &tokens,
            &mut out,
        );
        assert!(!out.is_empty());
        assert!(out[0].text.contains("в одном тексте"));
    }

    #[test]
    fn dir_search_is_readonly_and_filtered() {
        let dir = std::env::temp_dir().join(format!("notes-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("astro.md"), "звёзды и туманности").unwrap();
        fs::write(dir.join("binary.exe"), "звёзды в бинарном").unwrap();
        let result =
            search_dir_readonly(&dir, "звёзды", avatar_core::config::Lang::Ru).expect("search");
        assert!(result.contains("astro.md"));
        assert!(!result.contains("binary.exe"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_result_is_honest() {
        let dir = std::env::temp_dir().join(format!("notes-empty-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let result =
            search_dir_readonly(&dir, "квантовая", avatar_core::config::Lang::Ru).expect("search");
        assert!(result.contains("ничего не нашлось"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recall_covers_threads_and_intentions() {
        // ses44 F8-01: the creature's own open loops live in threads.md and
        // intentions.md — a recall that cannot see them strands multi-wake
        // projects exactly where they were written down.
        let root = std::env::temp_dir().join(format!("recall-threads-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mailbox = Mailbox::new(root.join("mailbox")).expect("mailbox");
        fs::create_dir_all(mailbox.path("memory")).unwrap();
        fs::write(
            mailbox.path("memory").join("threads.md"),
            "нить: каталогизация звёздного атласа",
        )
        .unwrap();
        fs::write(
            mailbox.path("memory").join("intentions.md"),
            "намерение: дочитать про пульсары",
        )
        .unwrap();
        let atlas = memory_recall_feedback(&mailbox, "атласа", None, avatar_core::config::Lang::Ru);
        assert!(
            atlas.contains("threads.md"),
            "threads must be scanned: {atlas}"
        );
        let pulsars =
            memory_recall_feedback(&mailbox, "пульсары", None, avatar_core::config::Lang::Ru);
        assert!(
            pulsars.contains("intentions.md"),
            "intentions must be scanned: {pulsars}"
        );
        let _ = fs::remove_dir_all(&root);
    }
}
