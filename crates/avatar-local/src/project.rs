//! Read-only access to owner-designated project roots — the deep form's
//! window into the owner's code. Read-only by construction: this module
//! exposes no write API at all, so no grammar confusion or model accident
//! can mutate the project. Confinement is mechanical, not prose: every path
//! is canonicalized (symlinks resolved) and must stay inside one of the
//! canonicalized roots — the same discipline the sandbox applies to the
//! creature's own workshop, pointed outward at read-only ground.

use std::fs;
use std::path::{Path, PathBuf};

/// Read chunk size — mirrors work_read so continuation muscle memory
/// transfers: the model reads a chunk, then asks for `path chunk:2`.
const CHUNK_CHARS: usize = 4000;
/// Content search reads at most this much of any file — large generated
/// files are noise anyway, and the cap keeps a monorepo affordable.
const CONTENT_CAP: usize = 256 * 1024;
/// Walker budgets: deep enough for real module structure, shallow enough
/// that `target/` would bankrupt the budget before finding anything — which
/// is exactly why target-like directories are skipped by name instead.
const MAX_DEPTH: usize = 8;
const MAX_VISITED: usize = 400;
const MAX_MATCHES: usize = 15;
/// Binary detection: a NUL byte in the first block means not-text.
const BINARY_SNIFF: usize = 8192;

const SKIP_DIRS: &[&str] = &[
    "target",
    ".git",
    "node_modules",
    "dist",
    "build",
    ".next",
    "__pycache__",
];

/// Directories considered worth indexing as project text. Extensions not in
/// this list are still readable by exact path — the filter only limits what
/// content-search opens on its own initiative.
const SEARCHABLE_EXTS: &[&str] = &[
    "rs", "md", "toml", "txt", "js", "ts", "html", "css", "json", "py", "yaml", "yml", "sh", "c",
    "cpp", "h", "hpp", "go", "java", "svg",
];

fn canonicalize_lossy(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

/// Resolve a creature-supplied path against the roots. Absolute paths must
/// land inside a root; relative paths are tried against every root in order.
/// Canonicalization happens before the containment check in both cases —
/// `..` segments and symlinks resolve to their truth and are judged there.
pub fn resolve_confined(
    roots: &[PathBuf],
    creature_path: &str,
    lang: avatar_core::config::Lang,
) -> Result<PathBuf, String> {
    let raw = creature_path.trim();
    if raw.is_empty() {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "пустой путь".to_string(),
            avatar_core::config::Lang::En => "empty path".to_string(),
        });
    }
    let candidate = Path::new(raw);
    let canon_roots: Vec<PathBuf> = roots
        .iter()
        .filter_map(|root| canonicalize_lossy(root))
        .collect();
    if canon_roots.is_empty() {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "ни один корень проекта недоступен".to_string(),
            avatar_core::config::Lang::En => "no project root is available".to_string(),
        });
    }
    if candidate.is_absolute() {
        let Some(resolved) = canonicalize_lossy(candidate) else {
            return Err(match lang {
                avatar_core::config::Lang::Ru => format!("путь «{raw}» не существует"),
                avatar_core::config::Lang::En => format!("path «{raw}» does not exist"),
            });
        };
        if canon_roots.iter().any(|root| resolved.starts_with(root)) {
            return Ok(resolved);
        }
        return Err(match lang {
            avatar_core::config::Lang::Ru => {
                "путь вне корней проекта — читать можно только проект".to_string()
            }
            avatar_core::config::Lang::En => {
                "path outside the project roots — only the project can be read".to_string()
            }
        });
    }
    if raw.split(['/', '\\']).any(|part| part == "..") {
        return Err(match lang {
            avatar_core::config::Lang::Ru => {
                "путь с «..» не принимается — называй от корня проекта".to_string()
            }
            avatar_core::config::Lang::En => {
                "paths with «..» are not accepted — name them from the project root".to_string()
            }
        });
    }
    for root in &canon_roots {
        let joined = root.join(raw);
        if let Some(resolved) = canonicalize_lossy(&joined)
            && resolved.starts_with(root)
        {
            return Ok(resolved);
        }
    }
    match lang {
        avatar_core::config::Lang::Ru => Err(format!("«{raw}» не найден в корнях проекта")),
        avatar_core::config::Lang::En => Err(format!("«{raw}» not found in the project roots")),
    }
}

fn looks_binary(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return true;
    };
    bytes.iter().take(BINARY_SNIFF).any(|byte| *byte == 0)
}

/// Read one chunk of a project file. Continuation mirrors work_read:
/// `path chunk:N` — the feedback itself teaches the syntax, so a long file
/// is a walk, not a wall.
pub fn project_read_feedback(
    roots: &[PathBuf],
    arg: &str,
    lang: avatar_core::config::Lang,
) -> String {
    let (path_part, chunk) = match arg.split_once(" chunk:") {
        Some((path, n)) => (path.trim(), n.trim().parse::<usize>().unwrap_or(1).max(1)),
        None => (arg.trim(), 1),
    };
    let resolved = match resolve_confined(roots, path_part, lang) {
        Ok(path) => path,
        Err(err) => {
            return match lang {
                avatar_core::config::Lang::Ru => format!("Дом не смог прочитать проект: {err}"),
                avatar_core::config::Lang::En => {
                    format!("The house could not read the project: {err}")
                }
            };
        }
    };
    if resolved.is_dir() {
        return match fs::read_dir(&resolved) {
            Ok(entries) => {
                let mut names: Vec<String> = entries
                    .filter_map(|entry| entry.ok())
                    .map(|entry| {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if entry.path().is_dir() {
                            format!("{name}/")
                        } else {
                            name
                        }
                    })
                    .collect();
                names.sort();
                names.truncate(80);
                match lang {
                    avatar_core::config::Lang::Ru => format!(
                        "Папка {}:\n{}",
                        resolved.to_string_lossy(),
                        names.join("\n")
                    ),
                    avatar_core::config::Lang::En => format!(
                        "Folder {}:\n{}",
                        resolved.to_string_lossy(),
                        names.join("\n")
                    ),
                }
            }
            Err(err) => match lang {
                avatar_core::config::Lang::Ru => {
                    format!("Дом не смог открыть папку проекта: {err}")
                }
                avatar_core::config::Lang::En => {
                    format!("The house could not open the project folder: {err}")
                }
            },
        };
    }
    if looks_binary(&resolved) {
        return match lang {
            avatar_core::config::Lang::Ru => format!(
                "«{}» — бинарный файл, не текст; читать его буквами бессмысленно.",
                resolved
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            ),
            avatar_core::config::Lang::En => format!(
                "«{}» is a binary file, not text; reading it as letters is pointless.",
                resolved
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            ),
        };
    }
    let text = match fs::read_to_string(&resolved) {
        Ok(text) => text,
        Err(err) => {
            return match lang {
                avatar_core::config::Lang::Ru => {
                    format!("Дом не смог прочитать файл проекта: {err}")
                }
                avatar_core::config::Lang::En => {
                    format!("The house could not read the project file: {err}")
                }
            };
        }
    };
    let chars: Vec<char> = text.chars().collect();
    let start = (chunk - 1) * CHUNK_CHARS;
    if start >= chars.len() {
        return match lang {
            avatar_core::config::Lang::Ru => format!(
                "«{}» закончился — всего {} символов, кусок {chunk} уже за краем.",
                resolved
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                chars.len()
            ),
            avatar_core::config::Lang::En => format!(
                "«{}» is finished — {} characters total, chunk {chunk} is past the end.",
                resolved
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                chars.len()
            ),
        };
    }
    let end = (start + CHUNK_CHARS).min(chars.len());
    let slice: String = chars[start..end].iter().collect();
    let more = if end < chars.len() {
        match lang {
            avatar_core::config::Lang::Ru => {
                format!("\n…продолжение: «{path_part} chunk:{}»", chunk + 1)
            }
            avatar_core::config::Lang::En => {
                format!("\n…continues: «{path_part} chunk:{}»", chunk + 1)
            }
        }
    } else {
        String::new()
    };
    let rel = canon_relative(roots, &resolved);
    match lang {
        avatar_core::config::Lang::Ru => format!("— {rel} (кусок {chunk}) —\n{slice}{more}"),
        avatar_core::config::Lang::En => format!("— {rel} (chunk {chunk}) —\n{slice}{more}"),
    }
}

fn canon_relative(roots: &[PathBuf], resolved: &Path) -> String {
    for root in roots {
        if let Some(canon_root) = canonicalize_lossy(root)
            && let Ok(rel) = resolved.strip_prefix(&canon_root)
        {
            return rel.to_string_lossy().to_string();
        }
    }
    resolved.to_string_lossy().to_string()
}

/// Search the roots by filename substring and by content substring,
/// case-insensitive. A directory walk with hard budgets — the creature's
/// query is a string, never a regex, so injection is structurally absent.
pub fn project_search_feedback(
    roots: &[PathBuf],
    query: &str,
    lang: avatar_core::config::Lang,
) -> String {
    let needle = query.trim().to_lowercase();
    if needle.len() < 2 {
        return match lang {
            avatar_core::config::Lang::Ru => {
                "Запрос короче двух букв — назови конкретнее.".to_string()
            }
            avatar_core::config::Lang::En => {
                "The query is shorter than two letters — be more specific.".to_string()
            }
        };
    }
    let canon_roots: Vec<PathBuf> = roots
        .iter()
        .filter_map(|root| canonicalize_lossy(root))
        .collect();
    if canon_roots.is_empty() {
        return match lang {
            avatar_core::config::Lang::Ru => {
                "Корни проекта недоступны — дом не смог их открыть.".to_string()
            }
            avatar_core::config::Lang::En => {
                "The project roots are unavailable — the house could not open them.".to_string()
            }
        };
    }
    let mut visited = 0usize;
    let mut matches: Vec<String> = Vec::new();
    for root in &canon_roots {
        walk_search(root, root, 0, &needle, &mut visited, &mut matches, lang);
        if matches.len() >= MAX_MATCHES {
            break;
        }
    }
    if matches.is_empty() {
        return match lang {
            avatar_core::config::Lang::Ru => format!(
                "По «{}» в проекте ничего не нашлось — ни в именах, ни в содержимом.",
                query.trim()
            ),
            avatar_core::config::Lang::En => format!(
                "Nothing found for «{}» in the project — neither in names nor in contents.",
                query.trim()
            ),
        };
    }
    let truncated = if matches.len() >= MAX_MATCHES {
        match lang {
            avatar_core::config::Lang::Ru => {
                "\n…первые совпадения; уточни запрос или прочитай файл по имени"
            }
            avatar_core::config::Lang::En => {
                "\n…first matches; refine the query or read a file by name"
            }
        }
    } else {
        ""
    };
    match lang {
        avatar_core::config::Lang::Ru => format!(
            "Нашлось по «{}»:\n{}{truncated}",
            query.trim(),
            matches.join("\n")
        ),
        avatar_core::config::Lang::En => format!(
            "Found for «{}»:\n{}{truncated}",
            query.trim(),
            matches.join("\n")
        ),
    }
}

fn walk_search(
    root: &Path,
    dir: &Path,
    depth: usize,
    needle: &str,
    visited: &mut usize,
    matches: &mut Vec<String>,
    lang: avatar_core::config::Lang,
) {
    if depth > MAX_DEPTH || *visited >= MAX_VISITED || matches.len() >= MAX_MATCHES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if *visited >= MAX_VISITED || matches.len() >= MAX_MATCHES {
            return;
        }
        *visited += 1;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) || name.starts_with('.') {
                continue;
            }
            walk_search(root, &path, depth + 1, needle, visited, matches, lang);
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| name.clone());
        if name.to_lowercase().contains(needle) {
            matches.push(match lang {
                avatar_core::config::Lang::Ru => format!("• {rel} — совпадение в имени"),
                avatar_core::config::Lang::En => format!("• {rel} — match in the name"),
            });
            continue;
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !SEARCHABLE_EXTS.contains(&ext.as_str()) {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.len() as usize > CONTENT_CAP {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if let Some(line_text) = first_match_line(&text, needle, lang) {
            matches.push(format!("• {rel} — {line_text}"));
        }
    }
}

fn first_match_line(text: &str, needle: &str, lang: avatar_core::config::Lang) -> Option<String> {
    for line in text.lines() {
        if line.to_lowercase().contains(needle) {
            let trimmed = line.trim();
            let snippet: String = trimmed.chars().take(100).collect();
            return Some(match lang {
                avatar_core::config::Lang::Ru => format!("строка: {snippet}"),
                avatar_core::config::Lang::En => format!("line: {snippet}"),
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_tree() -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("avatar-project-{stamp}"));
        fs::create_dir_all(root.join("crates/core/src")).expect("tree");
        fs::write(
            root.join("crates/core/src/lib.rs"),
            "pub fn mailbox_law() {}\n// архитектурный закон дома\n",
        )
        .expect("file");
        fs::write(root.join("README.md"), "дом существа\nвторая строка\n").expect("file");
        fs::write(root.join("binary.bin"), [0u8, 159, 146, 150]).expect("bin");
        root
    }

    #[test]
    fn confined_resolution_accepts_inside_rejects_escape() {
        let root = temp_tree();
        let roots = vec![root.clone()];
        let ok = resolve_confined(
            &roots,
            "crates/core/src/lib.rs",
            avatar_core::config::Lang::Ru,
        )
        .expect("inside");
        assert!(ok.ends_with("lib.rs"));
        assert!(resolve_confined(&roots, "../outside.txt", avatar_core::config::Lang::Ru).is_err());
        assert!(
            resolve_confined(
                &roots,
                "crates/../../etc/passwd",
                avatar_core::config::Lang::Ru
            )
            .is_err()
        );
        // Absolute outside the root is rejected; absolute inside is fine.
        let outside = std::env::temp_dir().join("definitely-not-in-project-x");
        fs::write(&outside, "x").expect("outside");
        assert!(
            resolve_confined(
                &roots,
                &outside.to_string_lossy(),
                avatar_core::config::Lang::Ru
            )
            .is_err()
        );
        let inside_abs = root.join("README.md");
        assert!(
            resolve_confined(
                &roots,
                &inside_abs.to_string_lossy(),
                avatar_core::config::Lang::Ru
            )
            .is_ok()
        );
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&outside);
    }

    #[test]
    fn read_rejects_binary_and_chunks_text() {
        let root = temp_tree();
        let roots = vec![root.clone()];
        let binary = project_read_feedback(&roots, "binary.bin", avatar_core::config::Lang::Ru);
        assert!(binary.contains("бинарный"), "binary rejected: {binary}");
        let text = project_read_feedback(
            &roots,
            "crates/core/src/lib.rs",
            avatar_core::config::Lang::Ru,
        );
        assert!(text.contains("mailbox_law"), "content served: {text}");
        assert!(text.contains("кусок 1"), "chunk framing present");
        let missing = project_read_feedback(&roots, "no/such.rs", avatar_core::config::Lang::Ru);
        assert!(missing.contains("не найден"), "honest miss: {missing}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn search_finds_names_and_content_with_caps() {
        let root = temp_tree();
        let roots = vec![root.clone()];
        let by_name = project_search_feedback(&roots, "readme", avatar_core::config::Lang::Ru);
        assert!(by_name.contains("README.md"), "name hit: {by_name}");
        let by_content =
            project_search_feedback(&roots, "mailbox_law", avatar_core::config::Lang::Ru);
        assert!(by_content.contains("lib.rs"), "content hit: {by_content}");
        let empty = project_search_feedback(
            &roots,
            "zzz-no-such-token-zzz",
            avatar_core::config::Lang::Ru,
        );
        assert!(empty.contains("ничего не нашлось"), "honest empty: {empty}");
        let short = project_search_feedback(&roots, "x", avatar_core::config::Lang::Ru);
        assert!(short.contains("конкретнее"), "short query rejected");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sibling_root_is_not_inside() {
        // The boundary-correctness lesson of ses37: F:/runtime2 is NOT inside
        // F:/runtime — containment must be a path-prefix, not a string-prefix.
        let base = std::env::temp_dir().join(format!(
            "avatar-projbound-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        ));
        let inside_root = base.join("runtime");
        let sibling = base.join("runtime2");
        fs::create_dir_all(&inside_root).expect("a");
        fs::create_dir_all(&sibling).expect("b");
        fs::write(sibling.join("secret.txt"), "x").expect("file");
        let roots = vec![inside_root.clone()];
        let target = sibling.join("secret.txt");
        assert!(
            resolve_confined(
                &roots,
                &target.to_string_lossy(),
                avatar_core::config::Lang::Ru
            )
            .is_err(),
            "sibling root must not pass containment"
        );
        let _ = fs::remove_dir_all(&base);
    }
}
