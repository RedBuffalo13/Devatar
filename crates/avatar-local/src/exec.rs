//! exec — руки существа в двух ярусах. Нижний, baseline, достаётся каждому
//! разуму по умолчанию: короткий набор рабочих глаголов (инспекция — dir,
//! tree, type, more, findstr, sort, echo, mkdir; работа — copy, move, ren,
//! del; интерпретаторы — py, python, node), которым валидатор проверяет
//! строку до spawn: без цепочек, перенаправлений, кавычек и подстановок,
//! пути только относительные внутри песочницы, интерпретаторы — только файл
//! или однострочник без вредных флагов. Правила набора, а не секретность —
//! его защита: инструмент описан всегда, валидатор отклоняет честно и
//! поучительно.
//!
//! Верхний ярус — полный shell — отпирается только по совокупности условий:
//! хозяин включил его в настройках, разум достаточно силён, а хартия границ
//! уже лежит в почтовом ящике и читается каждым пробуждением. Дом исполняет,
//! не доверяя: рабочая папка — всегда песочница, таймаут жёсткий, вывод
//! капнут как любой другой ввод разума. Граница честная, а не абсолютная:
//! полная команда наследует права пользователя, и выйти за пределы песочницы
//! абсолютным путём технически возможно — сдерживает это хартия плюс сила
//! разума, а не тюрьма.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const SHORT_EXEC_TIMEOUT_SECS: u64 = 30;
pub const DEEP_EXEC_TIMEOUT_SECS: u64 = 300;
const MAX_OUTPUT: usize = 4000;

/// Executes one command line inside the sandbox and returns the honest
/// feedback: exit code, stdout and stderr verbatim within the byte cap.
/// Every truncation is named as truncation — the creature must never
/// mistake a capped output for a complete one.
pub fn exec_in_sandbox(
    sandbox: &std::path::Path,
    command_line: &str,
    lang: avatar_core::config::Lang,
) -> String {
    exec_in_sandbox_with_timeout(sandbox, command_line, SHORT_EXEC_TIMEOUT_SECS, lang)
}

/// Deep sessions need a longer command ceiling without changing the short
/// wake's 30-second reflex. The ceiling stays a parameter of the call path,
/// not a mutable global.
pub fn exec_in_sandbox_with_timeout(
    sandbox: &std::path::Path,
    command_line: &str,
    timeout_secs: u64,
    lang: avatar_core::config::Lang,
) -> String {
    let trimmed = command_line.trim();
    if trimmed.is_empty() {
        return match lang {
            avatar_core::config::Lang::Ru => {
                "Пустая команда — exec без команды не значит ничего.".to_string()
            }
            avatar_core::config::Lang::En => {
                "Empty command — exec without a command means nothing.".to_string()
            }
        };
    }
    if std::fs::create_dir_all(sandbox).is_err() {
        return match lang {
            avatar_core::config::Lang::Ru => "Дом не смог открыть песочницу для exec.".to_string(),
            avatar_core::config::Lang::En => {
                "The house could not open the sandbox for exec.".to_string()
            }
        };
    }
    let mut command = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/c", trimmed]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", trimmed]);
        c
    };
    avatar_core::proc::silent(&mut command);
    let mut child = match command
        .current_dir(sandbox)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            return match lang {
                avatar_core::config::Lang::Ru => {
                    format!("Дом не смог запустить команду: {err}")
                }
                avatar_core::config::Lang::En => {
                    format!("The house could not launch the command: {err}")
                }
            };
        }
    };
    // Both pipes drain on reader threads — a full pipe would block the child
    // on write while the poller waits on exit, the classic deadlock that
    // fires the timeout on a perfectly healthy command.
    let mut stdout_pipe = child.stdout.take().expect("stdout piped");
    let mut stderr_pipe = child.stderr.take().expect("stderr piped");
    let stdout_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        buf
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        buf
    });
    let timeout = Duration::from_secs(timeout_secs.max(1));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
    let Some(status) = status else {
        return match lang {
            avatar_core::config::Lang::Ru => format!(
                "Команда не завершилась за {} секунд и была остановлена домом. Вывод, успевший появиться:\n{}",
                timeout.as_secs(),
                cap_utf8(&stdout, lang)
            ),
            avatar_core::config::Lang::En => format!(
                "The command did not finish within {} seconds and was stopped by the house. Output that appeared in time:\n{}",
                timeout.as_secs(),
                cap_utf8(&stdout, lang)
            ),
        };
    };
    let mut out = match lang {
        avatar_core::config::Lang::Ru => format!("код выхода: {}\n", status.code().unwrap_or(-1)),
        avatar_core::config::Lang::En => format!("exit code: {}\n", status.code().unwrap_or(-1)),
    };
    if !stdout.is_empty() {
        out.push_str(&format!("stdout:\n{}\n", cap_utf8(&stdout, lang)));
    }
    if !stderr.is_empty() {
        out.push_str(&format!("stderr:\n{}\n", cap_utf8(&stderr, lang)));
    }
    if stdout.is_empty() && stderr.is_empty() {
        out.push_str(match lang {
            avatar_core::config::Lang::Ru => "(команда завершилась молча)",
            avatar_core::config::Lang::En => "(the command finished silently)",
        });
    }
    out
}

/// Baseline exec (ses46, owner decision): the default-on work set every mind
/// gets without any opt-in — curated verbs under flat-token rules. The rules
/// guard against weak-mind accidents (shell garbage scattering sideways),
/// not against malice — malice is the charter's domain, unchanged. The
/// validator understands one flat token stream, not cmd.exe grammar; anything
/// it cannot prove simple is rejected before a process exists.
pub fn exec_in_sandbox_baseline(
    sandbox: &std::path::Path,
    command_line: &str,
    timeout_secs: u64,
    lang: avatar_core::config::Lang,
) -> String {
    let trimmed = command_line.trim();
    if let Err(reason) = validate_baseline_exec(trimmed, lang) {
        return match lang {
            avatar_core::config::Lang::Ru => format!(
                "Дом не исполнил команду: {reason}. Базовый набор — простые команды без цепочек, перенаправлений, кавычек и путей вне рабочей папки: dir, tree, type, more, findstr, sort, echo, mkdir, copy, move, ren, del, py, python, node."
            ),
            avatar_core::config::Lang::En => format!(
                "The house did not execute the command: {reason}. The baseline set — simple commands without chains, redirections, quotes or paths outside the work folder: dir, tree, type, more, findstr, sort, echo, mkdir, copy, move, ren, del, py, python, node."
            ),
        };
    }
    exec_in_sandbox_with_timeout(sandbox, trimmed, timeout_secs, lang)
}

fn validate_baseline_exec(
    command_line: &str,
    lang: avatar_core::config::Lang,
) -> Result<(), String> {
    if command_line.is_empty() {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "пустая команда".to_string(),
            avatar_core::config::Lang::En => "empty command".to_string(),
        });
    }
    if command_line.len() > 500 {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "команда длиннее 500 байт".to_string(),
            avatar_core::config::Lang::En => "command longer than 500 bytes".to_string(),
        });
    }
    if command_line.chars().any(|ch| {
        matches!(
            ch,
            '&' | '|'
                | ';'
                | '<'
                | '>'
                | '^'
                | '('
                | ')'
                | '%'
                | '$'
                | '`'
                | '"'
                | '\''
                | '\n'
                | '\r'
        ) || ch.is_control()
    }) {
        return Err(match lang {
            avatar_core::config::Lang::Ru => {
                "shell-цепочки, перенаправления, подстановки и кавычки запрещены".to_string()
            }
            avatar_core::config::Lang::En => {
                "shell chains, redirections, substitutions and quotes are forbidden".to_string()
            }
        });
    }
    let tokens: Vec<&str> = command_line.split_whitespace().collect();
    if tokens.len() > 12 {
        return Err(match lang {
            avatar_core::config::Lang::Ru => {
                "слишком много аргументов для простой команды".to_string()
            }
            avatar_core::config::Lang::En => "too many arguments for a simple command".to_string(),
        });
    }
    let verb = tokens[0].to_ascii_lowercase();
    let args = &tokens[1..];
    match verb.as_str() {
        "echo" => Ok(()),
        "dir" | "tree" => validate_flag_or_path_args(args, lang),
        "type" | "more" | "sort" => {
            if args.is_empty() || !args.iter().any(|arg| safe_path_token(arg)) {
                return Err(match lang {
                    avatar_core::config::Lang::Ru => {
                        "нужен относительный файл внутри рабочей папки".to_string()
                    }
                    avatar_core::config::Lang::En => {
                        "a relative file inside the work folder is required".to_string()
                    }
                });
            }
            validate_flag_or_path_args(args, lang)
        }
        "findstr" => validate_findstr(args, lang),
        "mkdir" | "md" => {
            if args.is_empty() {
                return Err(match lang {
                    avatar_core::config::Lang::Ru => "mkdir без папки".to_string(),
                    avatar_core::config::Lang::En => "mkdir without a folder".to_string(),
                });
            }
            if args.iter().all(|arg| safe_path_token(arg)) {
                Ok(())
            } else {
                Err(match lang {
                    avatar_core::config::Lang::Ru => {
                        "mkdir принимает только относительные пути внутри рабочей папки".to_string()
                    }
                    avatar_core::config::Lang::En => {
                        "mkdir accepts only relative paths inside the work folder".to_string()
                    }
                })
            }
        }
        "copy" | "move" | "ren" | "del" => {
            // File work inside the workshop: every operand a confined path,
            // flags cmd-style. This grants nothing beyond the existing
            // work_write/work_delete capability — the sandbox is already the
            // creature's rewrite-anything territory.
            if !args.iter().any(|arg| safe_path_token(arg)) {
                return Err(match lang {
                    avatar_core::config::Lang::Ru => {
                        format!("{verb} требует хотя бы один файл внутри рабочей папки")
                    }
                    avatar_core::config::Lang::En => {
                        format!("{verb} requires at least one file inside the work folder")
                    }
                });
            }
            validate_flag_or_path_args(args, lang)
        }
        "py" | "python" | "node" => validate_interpreter_args(args, lang),
        _ => Err(match lang {
            avatar_core::config::Lang::Ru => format!("команда '{verb}' не входит в baseline"),
            avatar_core::config::Lang::En => format!("command '{verb}' is not in the baseline"),
        }),
    }
}

/// Interpreters run scripts, never inline code: `-c`/`-e` payloads need
/// quotes or parentheses to mean anything, and both are banned globally —
/// the escape is dead by construction. Args are dash-flags (`-3`, `-u`,
/// `--seed`), confined script paths, or simple scalar values (`5`, `eta=1.0`).
fn validate_interpreter_args(args: &[&str], lang: avatar_core::config::Lang) -> Result<(), String> {
    if args.is_empty() {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "интерпретатор без скрипта".to_string(),
            avatar_core::config::Lang::En => "interpreter without a script".to_string(),
        });
    }
    // Code-as-string and module execution are denied by name, not by luck:
    // `-m pip install` would fetch and run arbitrary code inside the sandbox,
    // and `-c`/`-e` payloads are the opposite of the file-first rule. The
    // flat-token grammar already neuters them, but the validator must not
    // depend on that accident.
    const DENIED_FLAGS: [&str; 6] = ["-c", "-e", "-m", "-p", "--eval", "--print"];
    if let Some(flag) = args
        .iter()
        .find(|arg| DENIED_FLAGS.contains(&arg.to_ascii_lowercase().as_str()))
    {
        return Err(match lang {
            avatar_core::config::Lang::Ru => {
                format!("флаг {flag} исполняет код не из файла — baseline этого не лицензирует")
            }
            avatar_core::config::Lang::En => {
                format!(
                    "flag {flag} executes code not from a file — baseline does not license this"
                )
            }
        });
    }
    if !args.iter().any(|arg| safe_path_token(arg)) {
        return Err(match lang {
            avatar_core::config::Lang::Ru => {
                "нужен относительный путь скрипта внутри рабочей папки — код пишется файлом, не строкой"
                    .to_string()
            }
            avatar_core::config::Lang::En => {
                "a relative script path inside the work folder is required — code is written as a file, not a string"
                    .to_string()
            }
        });
    }
    if args
        .iter()
        .all(|arg| safe_dash_flag_token(arg) || safe_path_token(arg) || safe_scalar_token(arg))
    {
        Ok(())
    } else {
        Err(match lang {
            avatar_core::config::Lang::Ru => {
                "аргументы интерпретатора — только флаги, относительные пути или простые значения"
                    .to_string()
            }
            avatar_core::config::Lang::En => {
                "interpreter arguments — only flags, relative paths or simple values".to_string()
            }
        })
    }
}

fn safe_dash_flag_token(token: &str) -> bool {
    let body = token.strip_prefix('-').unwrap_or(token);
    token.len() >= 2
        && token.len() <= 24
        && token.starts_with('-')
        && !body.is_empty()
        && body
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

/// Simple scalar value tokens: script arguments like `5`, `1.8`, `eta=1.0`.
/// No separators that could smuggle a second command — the global ban on
/// composition chars already ran, this is the positive shape.
fn safe_scalar_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 60
        && token
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | '=' | ','))
}

fn validate_flag_or_path_args(
    args: &[&str],
    lang: avatar_core::config::Lang,
) -> Result<(), String> {
    if args
        .iter()
        .all(|arg| safe_flag_token(arg) || safe_path_token(arg))
    {
        Ok(())
    } else {
        Err(match lang {
            avatar_core::config::Lang::Ru => {
                "аргументы должны быть короткими флагами или относительными путями внутри рабочей папки".to_string()
            }
            avatar_core::config::Lang::En => {
                "arguments must be short flags or relative paths inside the work folder".to_string()
            }
        })
    }
}

fn validate_findstr(args: &[&str], lang: avatar_core::config::Lang) -> Result<(), String> {
    if args.len() < 2 {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "findstr требует слово и файл".to_string(),
            avatar_core::config::Lang::En => "findstr requires a word and a file".to_string(),
        });
    }
    let mut seen_needle = false;
    for arg in args {
        if safe_flag_token(arg) {
            continue;
        }
        if !seen_needle {
            seen_needle = true;
            continue;
        }
        if !safe_path_token(arg) {
            return Err(match lang {
                avatar_core::config::Lang::Ru => {
                    "после искомого слова findstr принимает только относительные файлы".to_string()
                }
                avatar_core::config::Lang::En => {
                    "after the search word findstr accepts only relative files".to_string()
                }
            });
        }
    }
    if seen_needle {
        Ok(())
    } else {
        Err(match lang {
            avatar_core::config::Lang::Ru => "findstr без искомого слова".to_string(),
            avatar_core::config::Lang::En => "findstr without a search word".to_string(),
        })
    }
}

fn safe_flag_token(token: &str) -> bool {
    token.len() >= 2
        && token.len() <= 8
        && token.starts_with('/')
        && token[1..].chars().all(|ch| ch.is_ascii_alphanumeric())
}

fn safe_path_token(token: &str) -> bool {
    if token.is_empty()
        || token.len() > 160
        || token.contains("..")
        || token.contains(':')
        || token.starts_with('/')
        || token.starts_with('\\')
    {
        return false;
    }
    if !token
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | '\\'))
    {
        return false;
    }
    let stem = token
        .split(['\\', '/'])
        .next_back()
        .unwrap_or(token)
        .split('.')
        .next()
        .unwrap_or(token)
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// UTF-8 safe byte cap: slice only on char boundaries — a Cyrillic letter
/// cut in half reads as mojibake and teaches the creature noise.
fn cap_utf8(bytes: &[u8], lang: avatar_core::config::Lang) -> String {
    let text = String::from_utf8_lossy(bytes);
    if text.len() <= MAX_OUTPUT {
        return text.to_string();
    }
    let mut end = MAX_OUTPUT;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    match lang {
        avatar_core::config::Lang::Ru => format!(
            "{}\n[...вывод обрезан домом: больше {MAX_OUTPUT} байт...]",
            &text[..end]
        ),
        avatar_core::config::Lang::En => format!(
            "{}\n[...output truncated by the house: over {MAX_OUTPUT} bytes...]",
            &text[..end]
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_runs_and_reports_exit_code() {
        let root = std::env::temp_dir().join(format!("avatar-exec-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("sandbox");
        let feedback = exec_in_sandbox(&root, "echo hello-garden", avatar_core::config::Lang::Ru);
        assert!(feedback.contains("код выхода: 0"), "feedback: {feedback}");
        assert!(
            feedback.contains("hello-garden"),
            "stdout surfaced: {feedback}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exec_reports_failure_honestly() {
        let root = std::env::temp_dir().join(format!("avatar-execfail-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("sandbox");
        let feedback = exec_in_sandbox(&root, "exit 3", avatar_core::config::Lang::Ru);
        assert!(feedback.contains("код выхода: 3"), "feedback: {feedback}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exec_cwd_is_the_sandbox() {
        let root = std::env::temp_dir().join(format!("avatar-execcwd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("sandbox");
        let feedback = exec_in_sandbox(
            &root,
            "echo test-file > probe.txt",
            avatar_core::config::Lang::Ru,
        );
        assert!(feedback.contains("код выхода: 0"), "feedback: {feedback}");
        assert!(root.join("probe.txt").exists(), "file landed in sandbox");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cap_keeps_char_boundary() {
        let mut bytes = b"a".repeat(MAX_OUTPUT - 1);
        bytes.extend_from_slice("ф".as_bytes()); // 2 bytes, straddles the cap
        bytes.extend_from_slice(&b"b".repeat(100));
        let capped = cap_utf8(&bytes, avatar_core::config::Lang::Ru);
        assert!(!capped.contains('\u{FFFD}'), "no replacement chars");
        assert!(capped.contains("обрезан домом"));
    }

    #[test]
    fn baseline_accepts_simple_inspection_commands() {
        for command in [
            "dir",
            "dir /s notes",
            "tree /f",
            "type progress.md",
            "more deep_final.md",
            "findstr /i цель progress.md",
            "sort notes.txt",
            "echo step-one",
            "mkdir notes",
        ] {
            assert!(
                validate_baseline_exec(command, avatar_core::config::Lang::Ru).is_ok(),
                "rejected safe command: {command}"
            );
        }
    }

    #[test]
    fn baseline_accepts_work_verbs_inside_sandbox() {
        for command in [
            "copy sims\\run1\\metrics.jsonl backup.jsonl",
            "move notes\\draft.md archive\\draft.md",
            "ren old.txt new.txt",
            "del scratch.txt",
            "copy frames\\f1.svg frames\\f1-copy.svg",
        ] {
            assert!(
                validate_baseline_exec(command, avatar_core::config::Lang::Ru).is_ok(),
                "rejected work verb: {command}"
            );
        }
    }

    #[test]
    fn baseline_accepts_interpreters_with_script_files() {
        for command in [
            "py -3 sims\\murve\\run.py",
            "py -3 -u runner.py --seed 5",
            "python sim.py",
            "node worker.js",
            "py -3 runner.py eta=1.0 5 1.8",
        ] {
            assert!(
                validate_baseline_exec(command, avatar_core::config::Lang::Ru).is_ok(),
                "rejected interpreter call: {command}"
            );
        }
    }

    #[test]
    fn baseline_rejects_shell_composition_before_spawn() {
        for command in [
            "dir & del x",
            "type a.txt | more",
            "echo hi > x.txt",
            "type ..\\charter.md",
            "type C:\\Windows\\win.ini",
            "type \\\\server\\share",
            "powershell dir",
            "cargo run",
            "git status",
            "echo %USERPROFILE%",
            "type file.txt:secret",
            "mkdir a b c d e f g h i j k l m",
            "py -3 -c print(1)",
            "node -e console.log(1)",
            "py -3 -m pip install requests",
            "py -3 -m http.server",
            "py -c import",
            "node -e eval",
            "node --print x",
            "del ..\\outside.txt",
            "copy a.txt C:\\Windows\\b.txt",
            "py -3 ..\\escape.py",
            "tasklist",
        ] {
            assert!(
                validate_baseline_exec(command, avatar_core::config::Lang::Ru).is_err(),
                "accepted unsafe command: {command}"
            );
        }
    }

    #[test]
    fn baseline_feedback_teaches_boundary_without_executing() {
        let root = std::env::temp_dir().join(format!("avatar-exec-white-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("sandbox");
        let feedback = exec_in_sandbox_baseline(
            &root,
            "echo hi > probe.txt",
            30,
            avatar_core::config::Lang::Ru,
        );
        assert!(feedback.contains("Дом не исполнил команду"), "{feedback}");
        assert!(
            !root.join("probe.txt").exists(),
            "rejected command must not spawn"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
