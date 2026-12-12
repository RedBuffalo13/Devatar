use crate::cli::DevinCli;
use avatar_core::config::Lang;
use avatar_core::{Mailbox, now_unix, validate_model_id};
use std::fs::{self, File};
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Clone, Debug)]
pub struct WakeRequest {
    pub mailbox_dir: PathBuf,
    pub workdir: PathBuf,
    pub model: Option<String>,
    pub resume: bool,
    /// Creature display name — empty means the default "Devatar".
    pub pet_name: String,
    /// Owner-chosen role word substituted for `{owner}` markers in the
    /// template — «друг» by default (ses45). Empty falls back to the
    /// language-appropriate default.
    pub owner_name: String,
    /// Language of this incarnation (`"ru"` or `"en"`). Empty or
    /// unrecognized values intentionally fall back to Russian: pre-i18n
    /// callers did not carry the field at all.
    pub language: String,
    /// Owner-configured artifact showcase root (may differ from the default
    /// mailbox/artifacts when the owner redirects it in settings).
    pub artifacts_dir: PathBuf,
    /// Owner-configured workshop root — the only place the creature may
    /// overwrite and delete freely.
    pub sandbox_dir: PathBuf,
    /// Owner-editable free-will addition, same as the local pipeline gets.
    pub freewill_prompt: Option<String>,
    /// True when this wake fires from the random free-time trigger.
    pub is_random_wake: bool,
    /// True while the interests menu is unwritten — the becoming wake.
    pub is_first_boot: bool,
    /// Owner gate for the deep form: the deep_request contract is documented
    /// only while the door exists — undocumented means inexpressible, but
    /// documented-yet-closed means the creature knocks on a wall forever.
    pub deep_enabled: bool,
    /// Owner-designated notes directory — read-only knowledge the creature
    /// may consult, never write. Absent means the contract stays undocumented.
    pub notes_dir: Option<PathBuf>,
    /// Owner opt-in for the show bridge: documented only while licensed —
    /// the same door discipline as deep_request.
    pub show_enabled: bool,
}

#[derive(Clone, Debug)]
pub struct WakeLaunch {
    pub pid: u32,
    pub output_path: PathBuf,
    pub prompt_path: PathBuf,
}

/// Mirrors the local pipeline's intentions_block exactly: the memory of the
/// will is brain-independent — whichever mind wakes, it reads the same
/// intentions.md and hears the same honest emptiness when there is none.
fn intentions_block(mailbox_dir: &std::path::Path, lang: Lang) -> String {
    let intentions =
        fs::read_to_string(mailbox_dir.join("memory").join("intentions.md")).unwrap_or_default();
    let intentions = intentions.trim();
    if intentions.is_empty() {
        match lang {
            Lang::Ru => "\nНамерений пока нет. Если собираешься что-то проверить, дочитать или сделать — запиши в memory/intentions.md: будильник без памяти о намерении — тиканье, а не воля.".to_string(),
            Lang::En => "\nThere are no intentions yet. If you mean to check, finish reading, or do something — write it in memory/intentions.md: an alarm without memory of the intention is ticking, not will.".to_string(),
        }
    } else {
        match lang {
            Lang::Ru => format!(
                "\nТвои намерения (memory/intentions.md, писал ты сам):\n{intentions}\nПереписывай файл целиком — исполненное вычёркивай, новое добавляй."
            ),
            Lang::En => format!(
                "\nYour intentions (memory/intentions.md, written by you):\n{intentions}\nRewrite the file as a whole — cross out what is done, add what is new."
            ),
        }
    }
}

/// The garden is one organism whichever brain wakes: the house writes the
/// metrics line on its own heartbeat, the wake — cloud or local — merely
/// surfaces it. Read-only for the creature, always.
fn garden_block(mailbox_dir: &std::path::Path, lang: Lang) -> String {
    let line = fs::read_to_string(mailbox_dir.join("garden_metrics.txt")).unwrap_or_default();
    let line = line.trim();
    if line.is_empty() {
        String::new()
    } else {
        match lang {
            Lang::Ru => format!(
                "\nТвой внутренний сад сейчас: {line}. Плоды — знаки твоих результатов: каждый твой артефакт висит на растении плодом, и он видит их. Можешь наблюдать ход сада между пробуждениями и записывать замеченное."
            ),
            Lang::En => format!(
                "\nYour inner garden now: {line}. Fruits are signs of your results: each of your artifacts hangs on the plant as a fruit, and the human sees them. You can observe the garden's course between awakenings and record what you notice."
            ),
        }
    }
}

pub fn render_wake_prompt(request: &WakeRequest) -> String {
    let lang = Lang::parse(&request.language);
    let name = if request.pet_name.trim().is_empty() {
        "Devatar"
    } else {
        request.pet_name.trim()
    };
    // The random-episode marker belongs to whichever brain actually wakes.
    // Consumed here exactly like the local pipeline consumes it — otherwise
    // it would survive the cloud wake and mis-frame a later local wake as
    // random.
    let _ = fs::remove_file(request.mailbox_dir.join("random_trigger"));
    let freewill_extra = request
        .freewill_prompt
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| match lang {
            Lang::Ru => format!("\n\nХозяин добавил к твоей свободной воле:\n{text}"),
            Lang::En => format!("\n\nThe human added this to your free will:\n{text}"),
        })
        .unwrap_or_default();
    // Per-wake framing mirrors the local pipeline exactly: it applies only
    // to an empty-mail wake (letters are their own framing), the becoming
    // wake outranks the random one, a random wake gets free-time framing
    // with its research threads, a mail wake needs no framing at all.
    let has_mail = !fs::read_to_string(request.mailbox_dir.join("to_devin.txt"))
        .unwrap_or_default()
        .trim()
        .is_empty();
    let wake_framing = if has_mail {
        String::new()
    } else if request.is_first_boot {
        match lang {
            Lang::Ru => "\nЭто твоё ПЕРВОЕ пробуждение в этой жизни — памяти и интересов пока нет. Это твоё становление: \
исследуй мир веб-поиском, выбери, что тебя отзывается, — искусство, науку, программирование, игры, музыку, \
что угодно — и запиши меню интересов в interests.md с нуля, вместе с me.md и первыми записями memory.md."
                .to_string(),
            Lang::En => "\nThis is your FIRST awakening in this life — there is no memory or interests yet. This is your becoming: \
explore the world through web search, choose what resonates with you — art, science, programming, games, music, \
anything at all — and write the menu of interests from scratch into interests.md, together with me.md and the first entries of memory.md."
                .to_string(),
        }
    } else if request.is_random_wake {
        let mut framing = match lang {
            Lang::Ru => String::from(
                "\nПисем нет — это случайное пробуждение, твоё свободное время. Займись своими интересами, \
мастерской, размышлениями, обликом, рисованием, симуляциями или садом — можешь поиграть с садом через garden_action.txt, \
нарисовать себе плод (fruit.svg), положить созревший результат на витрину: он повиснет плодом на \
растении, и он увидит. Никто не ждёт от тебя отчёта.",
            ),
            Lang::En => String::from(
                "\nThere are no letters — this is a random awakening, your free time. Occupy yourself with your interests, \
workshop, reflection, appearance, drawing, simulations or garden — you can play with the garden through garden_action.txt, \
draw yourself a fruit (fruit.svg), place a ripened result on the showcase: it will hang on the plant as \
a fruit, and the human will see it. No one expects a report from you.",
            ),
        };
        let threads = fs::read_to_string(request.mailbox_dir.join("memory").join("threads.md"))
            .unwrap_or_default();
        let threads = threads.trim();
        if threads.is_empty() {
            framing.push_str(match lang {
                Lang::Ru => "\nИсследовательских нитей пока нет — если тема тянет копать дольше одного пробуждения, \
заведи memory/threads.md: одна строка на нить, что уже узнал и что проверить дальше (до 5 нитей).",
                Lang::En => "\nThere are no research threads yet — if a topic pulls you to dig longer than one awakening, \
start memory/threads.md: one line per thread, what you already learned and what to check next (up to 5 threads).",
            });
        } else {
            framing.push_str(&match lang {
                Lang::Ru => format!(
                    "\nТвои исследовательские нити (memory/threads.md):\n{threads}\nМожешь продолжить одну, \
завершить или завести новую — переписывай файл целиком."
                ),
                Lang::En => format!(
                    "\nYour research threads (memory/threads.md):\n{threads}\nYou may continue one, \
finish it, or start a new one — rewrite the file as a whole."
                ),
            });
        }
        framing.push_str(&intentions_block(&request.mailbox_dir, lang));
        framing.push_str(&garden_block(&request.mailbox_dir, lang));
        framing
    } else {
        // The alarm wake mirrors the local pipeline: the creature set the
        // alarm itself and now reads why — wake_policy answers "when",
        // intentions answer "what for". Without this framing a cloud alarm
        // wake was a bare void, a parity gap next to the local brain.
        let mut framing = match lang {
            Lang::Ru => {
                String::from("\nПисем нет — ты проснулся по своему будильнику или зову пустоты.")
            }
            Lang::En => String::from(
                "\nThere are no letters — you woke by your own alarm or the call of the void.",
            ),
        };
        framing.push_str(&intentions_block(&request.mailbox_dir, lang));
        framing.push_str(&garden_block(&request.mailbox_dir, lang));
        framing
    };
    let owner = if request.owner_name.trim().is_empty() {
        lang.default_owner_name()
    } else {
        request.owner_name.trim()
    };
    let template = match lang {
        Lang::Ru => include_str!("wake_prompt_template.md"),
        Lang::En => include_str!("wake_prompt_template_en.md"),
    };
    template
        .replace("{MAILBOX}", &request.mailbox_dir.to_string_lossy())
        .replace("{PET_NAME}", name)
        .replace("{owner}", owner)
        .replace("{ARTIFACTS_DIR}", &request.artifacts_dir.to_string_lossy())
        .replace("{SANDBOX_DIR}", &request.sandbox_dir.to_string_lossy())
        .replace("{FREEWILL_EXTRA}", &freewill_extra)
        .replace("{NOW_UNIX}", &now_unix().to_string())
        .replace("{NOW_HUMAN}", &now_human_line())
        .replace("{DEEP_DOCS}", &deep_docs_block(request, lang))
        .replace("{DEEP_FATE}", &deep_fate_block(request, lang))
        .replace("{DRAW_RESULT}", &draw_result_block(request, lang))
        .replace("{COMPOSE_RESULT}", &compose_result_block(request, lang))
        .replace("{NOTES_BLOCK}", &notes_block(request, lang))
        .replace("{SHOW_DOCS}", &show_docs_block(request, lang))
        .replace("{WAKE_FRAMING}", &wake_framing)
}

/// A finished composition is a consume-once wake reason, same discipline as
/// the draw bridge: the trigger is removed while rendering whichever cloud
/// wake first picks it up; `compose_result.json` stays the durable payload.
fn compose_result_block(request: &WakeRequest, lang: Lang) -> String {
    let trigger = avatar_core::compose_bridge::trigger_path(&request.mailbox_dir);
    if fs::remove_file(trigger).is_err() {
        return String::new();
    }
    let Some(result) = avatar_core::compose_bridge::read_compose_result(&request.mailbox_dir, lang)
    else {
        return match lang {
            Lang::Ru => "\nДом разбудил тебя по готовности мелодии, но `compose_result.json` отсутствует. Не выдумывай исход: проверь файл позже или честно запиши в память, что результат утерян.".to_string(),
            Lang::En => "\nThe house woke you because a melody was ready, but `compose_result.json` is missing. Do not invent the outcome: check the file later or honestly record in memory that the result was lost.".to_string(),
        };
    };
    let result = match result {
        Ok(result) => result,
        Err(error) => {
            return match lang {
                Lang::Ru => format!(
                    "\nДом разбудил тебя по готовности мелодии, но `compose_result.json` не читается: {error}. Не выдумывай исход."
                ),
                Lang::En => format!(
                    "\nThe house woke you because a melody was ready, but `compose_result.json` cannot be read: {error}. Do not invent the outcome."
                ),
            };
        }
    };
    let mut lines = match lang {
        Lang::Ru => vec![
            "\nДом закончил твой заказ на мелодию — это факт дома, не новое письмо от него:"
                .to_string(),
            format!("- исход: {}", result.outcome.as_str()),
        ],
        Lang::En => vec![
            "\nThe house finished your melody order — this is a fact of the house, not a new letter from the human:"
                .to_string(),
            format!("- outcome: {}", result.outcome.as_str()),
        ],
    };
    if let Some(artifact) = result.artifact {
        lines.push(match lang {
            Lang::Ru => format!(
                "- мелодия уже на витрине: `{artifact}` ({} нот, {:.1} сек); можешь честно рассказать ему о ней",
                result.notes,
                result.duration_ms as f64 / 1000.0
            ),
            Lang::En => format!(
                "- the melody is already on the showcase: `{artifact}` ({} notes, {:.1} sec); you can honestly tell the human about it",
                result.notes,
                result.duration_ms as f64 / 1000.0
            ),
        });
    }
    if let Some(error) = result.error {
        lines.push(match lang {
            Lang::Ru => format!("- ошибка дома: {error}; не делай вид, что мелодия существует"),
            Lang::En => format!("- house error: {error}; do not pretend that the melody exists"),
        });
    }
    lines.join("\n")
}

/// The show bridge is documented only while the owner licenses it — same
/// door discipline as deep_request: undocumented means inexpressible,
/// documented-yet-closed means the creature knocks on a wall forever.
fn show_docs_block(request: &WakeRequest, lang: Lang) -> String {
    if !request.show_enabled {
        return String::new();
    }
    match lang {
        Lang::Ru => "\n\nПоказ артефакта для него — заказ дому: запиши в `{MAILBOX}/show_request.txt` одну строку — точное имя файла с твоей витрины (только имя, без пути). Дом откроет этот артефакт в его системном окне ближайшим тиком и честно ответит в `{MAILBOX}/show_result.txt` — прочти его при следующем пробуждении, если важно знать исход. Дом не будит тебя ради этого: показ мгновенен, результат не творческий. Назвать можно только артефакт, который реально есть на витрине, — несуществующее имя вернётся ошибкой. Не чаще одного показа за пробуждение: окна на его экране — событие, не фон."
            .replace("{MAILBOX}", &request.mailbox_dir.to_string_lossy()),
        Lang::En => "\n\nShowing an artifact to the human is an order to the house: write one line to `{MAILBOX}/show_request.txt` — the exact file name from your showcase (only the name, no path). The house will open this artifact in the human's system window on its next tick and answer honestly in `{MAILBOX}/show_result.txt` — read it on the next awakening if the outcome matters. The house does not wake you for this: showing is instant, and the result is not creative. You may name only an artifact that really exists on the showcase — a nonexistent name returns an error. No more than one show per awakening: windows on the human's screen are an event, not background."
            .replace("{MAILBOX}", &request.mailbox_dir.to_string_lossy()),
    }
}

/// The owner notes directory is documented only when it exists — an
/// undocumented door is inexpressible, and the boundary is one sentence:
/// read-only knowledge, never a writing target.
fn notes_block(request: &WakeRequest, lang: Lang) -> String {
    let Some(dir) = request.notes_dir.as_deref() else {
        return String::new();
    };
    match lang {
        Lang::Ru => format!(
            "\n\nЕго заметки лежат в `{}` — читай их как знание, когда тема того стоит. Это чужие записи: только чтение, никогда не пиши и не правь там ничего.",
            dir.to_string_lossy()
        ),
        Lang::En => format!(
            "\n\nThe human's notes live in `{}` — read them as knowledge when the topic is worth it. They are not your notes: read-only; never write or edit anything there.",
            dir.to_string_lossy()
        ),
    }
}

/// A finished cloud draw is a consume-once wake reason. The trigger file is
/// removed while rendering whichever cloud wake first picks it up; the durable
/// payload stays in `draw_result.json` for the creature and for post-mortems.
fn draw_result_block(request: &WakeRequest, lang: Lang) -> String {
    let trigger = avatar_core::draw_bridge::trigger_path(&request.mailbox_dir);
    if fs::remove_file(trigger).is_err() {
        return String::new();
    }
    let Some(result) = avatar_core::draw_bridge::read_draw_result(&request.mailbox_dir, lang)
    else {
        return match lang {
            Lang::Ru => "\nДом разбудил тебя по готовности рисования, но `draw_result.json` отсутствует. Не выдумывай исход: проверь файл позже или честно запиши в память, что результат утерян.".to_string(),
            Lang::En => "\nThe house woke you because a drawing was ready, but `draw_result.json` is missing. Do not invent the outcome: check the file later or honestly record in memory that the result was lost.".to_string(),
        };
    };
    let result = match result {
        Ok(result) => result,
        Err(error) => {
            return match lang {
                Lang::Ru => format!(
                    "\nДом разбудил тебя по готовности рисования, но `draw_result.json` не читается: {error}. Не выдумывай исход."
                ),
                Lang::En => format!(
                    "\nThe house woke you because a drawing was ready, but `draw_result.json` cannot be read: {error}. Do not invent the outcome."
                ),
            };
        }
    };
    let mut lines = match lang {
        Lang::Ru => vec![
            "\nДом закончил твой заказ на рисование — это факт дома, не новое письмо от него:"
                .to_string(),
            format!(
                "- исход: {} за {} сек",
                result.outcome.as_str(),
                result.duration_secs
            ),
        ],
        Lang::En => vec![
            "\nThe house finished your drawing order — this is a fact of the house, not a new letter from the human:"
                .to_string(),
            format!(
                "- outcome: {} in {} sec",
                result.outcome.as_str(),
                result.duration_secs
            ),
        ],
    };
    if !result.prompt.trim().is_empty() {
        lines.push(format!("- prompt: {}", result.prompt.replace('\n', " ")));
    }
    if let Some(artifact) = result.artifact {
        lines.push(match lang {
            Lang::Ru => format!(
                "- артефакт уже на витрине: `{artifact}`; можешь честно рассказать ему о готовой картинке"
            ),
            Lang::En => format!(
                "- the artifact is already on the showcase: `{artifact}`; you can honestly tell the human about the finished picture"
            ),
        });
    }
    if let Some(error) = result.error {
        lines.push(match lang {
            Lang::Ru => format!("- ошибка дома: {error}; не делай вид, что картинка существует"),
            Lang::En => format!("- house error: {error}; do not pretend that the picture exists"),
        });
    }
    lines.join("\n")
}

/// The fate of the creature's deep requests, honestly surfaced at every
/// short-form wake: pending requests, recent outcomes, rejections with
/// reasons, and the cooldown the house is holding. Silence would leave the
/// creature guessing whether the door works at all; an empty history means
/// an empty block — no noise about a door never knocked on.
fn deep_fate_block(request: &WakeRequest, lang: Lang) -> String {
    let base_dir = request
        .mailbox_dir
        .parent()
        .unwrap_or(request.mailbox_dir.as_path());
    let history = avatar_core::deep::load_history(base_dir);
    let pending =
        avatar_core::deep::peek_deep_request(&request.mailbox_dir, lang).and_then(|r| r.ok());
    if pending.is_none() && history.sessions.is_empty() && history.rejections.is_empty() {
        return String::new();
    }
    let now = avatar_core::now_unix();
    let mut lines = vec![match lang {
        Lang::Ru => "\nСудьба твоих заявок на глубину:".to_string(),
        Lang::En => "\nThe fate of your depth requests:".to_string(),
    }];
    if let Some(pending) = pending {
        let age_hours = now.saturating_sub(pending.created_unix) / 3600;
        lines.push(match lang {
            Lang::Ru => format!("- заявка ждёт окна ({age_hours}ч): {}", pending.summary),
            Lang::En => format!(
                "- request waiting for a window ({age_hours}h): {}",
                pending.summary
            ),
        });
    }
    for session in history.sessions.iter().rev().take(2) {
        let hours_ago = now.saturating_sub(session.ended_unix) / 3600;
        lines.push(match lang {
            Lang::Ru => format!(
                "- глубина {} ({}ч назад, {} мин, разум {}): {}",
                session.outcome.as_str(),
                hours_ago,
                session.duration_secs / 60,
                session.model,
                session.summary
            ),
            Lang::En => format!(
                "- depth {} ({}h ago, {} min, mind {}): {}",
                session.outcome.as_str(),
                hours_ago,
                session.duration_secs / 60,
                session.model,
                session.summary
            ),
        });
    }
    for rejection in history.rejections.iter().rev().take(2) {
        lines.push(match lang {
            Lang::Ru => format!("- отказ ({}): {}", rejection.reason, rejection.summary),
            Lang::En => format!("- rejection ({}): {}", rejection.reason, rejection.summary),
        });
    }
    if history.next_eligible_unix > now {
        lines.push(deep_cooldown_line(history.next_eligible_unix - now, lang));
    }
    lines.join("\n")
}

/// A cooldown shown as "0h" is a lie for the first fifty-nine minutes and
/// teaches the cloud mind to knock again every wake. Minutes plus an explicit
/// no-resubmit instruction make the door's answer unambiguous.
fn deep_cooldown_line(remaining_secs: u64, lang: Lang) -> String {
    let minutes = remaining_secs.div_ceil(60);
    match lang {
        Lang::Ru => format!(
            "- разрыв между глубинами выдерживается ещё ~{minutes} мин; не подавай новую заявку, пока этот срок не выйдет"
        ),
        Lang::En => format!(
            "- the cooldown between deep sessions still has ~{minutes} min remaining; do not submit a new request until this time expires"
        ),
    }
}

pub fn launch_wake(cli: &DevinCli, request: &WakeRequest) -> Result<WakeLaunch, String> {
    let mailbox = Mailbox::new(request.mailbox_dir.clone())
        .map_err(|err| format!("cannot open mailbox: {err}"))?;
    let stamp = now_unix();
    let output_path = mailbox.wake_output_path(stamp);
    let wakes_dir = output_path
        .parent()
        .ok_or_else(|| "wake output path has no parent".to_string())?;
    fs::create_dir_all(wakes_dir).map_err(|err| format!("cannot create wakes dir: {err}"))?;
    let prompt_path = wakes_dir.join(format!("wake-{stamp}.prompt.md"));
    let prompt = render_wake_prompt(request);
    avatar_core::atomic::write_atomic(&prompt_path, prompt.as_bytes())
        .map_err(|err| format!("cannot write wake prompt: {err}"))?;

    let stdout = File::create(&output_path)
        .map_err(|err| format!("cannot create wake output file: {err}"))?;
    let stderr = stdout
        .try_clone()
        .map_err(|err| format!("cannot clone wake output handle: {err}"))?;

    let mut command = Command::new(cli.path());
    avatar_core::proc::silent(&mut command);
    if let Some(model) = request
        .model
        .as_deref()
        .filter(|model| validate_model_id(model))
    {
        command.arg("--model").arg(model);
    }
    if let Some(config) = run_config_for_launch(
        &request.workdir,
        &request.artifacts_dir,
        &request.sandbox_dir,
        &wakes_dir.join("devin-run-config.json"),
    ) {
        command.arg("--config").arg(config);
    }
    command
        .arg("--permission-mode")
        .arg("accept-edits")
        .arg("--respect-workspace-trust")
        .arg("false");
    if request.resume {
        command.arg("-c");
    }
    command
        .arg("-p")
        .arg("--")
        .arg(&prompt)
        .current_dir(&request.workdir)
        .stdout(stdout)
        .stderr(stderr)
        .stdin(Stdio::null());

    let child = command
        .spawn()
        .map_err(|err| format!("cannot spawn devin wake: {err}"))?;
    let pid = child.id();
    mailbox
        .write_lock(pid)
        .map_err(|err| format!("cannot write session lock: {err}"))?;
    Ok(WakeLaunch {
        pid,
        output_path,
        prompt_path,
    })
}

/// Deep-form launch: the same creature in the long genre. Differences that
/// ARE the genre, mechanical not decorative: smart permission mode (the
/// licensed shell — print mode leaves it physically dead), an ATIF export
/// stream for the house's progress view, a dedicated workdir whose
/// continuity chain never tangles with correspondence, and no `-c`: a deep
/// session is an episode bounded by its request, not a continuation.
#[derive(Clone, Debug)]
pub struct DeepWakeRequest {
    pub mailbox_dir: PathBuf,
    pub workdir: PathBuf,
    /// Bookkeeping root of the deep form (`<base>/deep`) — prompts, outputs
    /// and exports live here, OUTSIDE the creature's workdir.
    pub deep_dir: PathBuf,
    pub model: Option<String>,
    pub pet_name: String,
    /// Same owner-word substitution as the short form — empty falls back to
    /// the language-appropriate default.
    pub owner_name: String,
    /// Language of this incarnation (`"ru"` or `"en"`); empty/unrecognized
    /// means Russian for backward compatibility with pre-i18n callers.
    pub language: String,
    pub artifacts_dir: PathBuf,
    pub sandbox_dir: PathBuf,
    pub summary: String,
    pub plan: String,
    pub cap_minutes: u32,
    /// Owner-designated project roots — documented as read-only ground.
    pub project_roots: Vec<PathBuf>,
    /// The house's truth about an interrupted previous depth — rendered into
    /// the prompt as facts, never instructions: continuing the thread,
    /// starting a new one or closing it stays the creature's choice. None
    /// when the last real session ended whole, or by the owner's hand.
    pub continuation: Option<avatar_core::deep::InterruptedDebris>,
    /// Owner license for the show bridge: the contract is documented only
    /// while the door exists — the same discipline as deep_request itself.
    pub show_enabled: bool,
}

#[derive(Clone, Debug)]
pub struct DeepWakeLaunch {
    pub pid: u32,
    pub output_path: PathBuf,
    pub export_path: PathBuf,
}

/// The interrupted-depth block: the house's truth about a session the wall
/// (or a sideways death) cut short, rendered as DATA — never a command.
/// Continuing the thread, starting a new one or closing it is the creature's
/// free choice; the block only makes sure the choice is informed even when
/// the mind never reads a single checkpoint file. Empty string when there is
/// nothing to say: the slot is always substituted.
fn render_continuation_block(debris: &avatar_core::deep::InterruptedDebris, lang: Lang) -> String {
    let outcome_phrase = match (debris.outcome, lang) {
        (avatar_core::deep::DeepOutcome::Timeout, Lang::Ru) => "оборвана стеновыми часами",
        (avatar_core::deep::DeepOutcome::Timeout, Lang::En) => "was cut short by the wall clock",
        (_, Lang::Ru) => "умерла, не дописав итога",
        (_, Lang::En) => "died without writing its final record",
    };
    let mut block = match lang {
        Lang::Ru => format!(
            "## Прерванная глубина — правда дома\n\nПрошлая глубина «{}» {outcome_phrase} — прожила {} мин. Это факт дома, не приказ: продолжить её нить, начать новую или закрыть — твой выбор, скажи его первой строкой progress.md.\n",
            debris.summary, debris.duration_minutes
        ),
        Lang::En => format!(
            "## Interrupted depth — the house's truth\n\nThe previous depth \"{}\" {outcome_phrase} — it lived {} min. This is a fact of the house, not a command: continuing its thread, starting a new one or closing it is your choice — say which in the first line of progress.md.\n",
            debris.summary, debris.duration_minutes
        ),
    };
    if debris.checkpoints.is_empty() {
        if let Some(tail) = &debris.progress_tail {
            block.push_str(&match lang {
                Lang::Ru => format!(
                    "\nЧекпоинтов та сессия не писала — дисциплина умерла раньше неё. Последние строки её progress.md:\n```\n{tail}\n```\n"
                ),
                Lang::En => format!(
                    "\nThat session wrote no checkpoints — the discipline died before it did. The last lines of its progress.md:\n```\n{tail}\n```\n"
                ),
            });
        } else {
            block.push_str(match lang {
                Lang::Ru => "\nЧекпоинтов та сессия не писала, и даже progress.md не сохранился — нить придётся восстанавливать по памяти и витрине.\n",
                Lang::En => "\nThat session wrote no checkpoints, and even its progress.md is gone — the thread will have to be reconstructed from memory and the shelf.\n",
            });
        }
    } else {
        block.push_str(match lang {
            Lang::Ru => "\nДом видит файлы нитей, которых коснулась та сессия:\n",
            Lang::En => "\nThe house sees the thread files that session touched:\n",
        });
        for checkpoint in &debris.checkpoints {
            let lag = debris
                .duration_minutes
                .saturating_sub(checkpoint.minutes_into_session);
            let freshness = match lang {
                Lang::Ru if lag <= 3 => {
                    "дисциплина дожила почти до конца — файлу можно верить".to_string()
                }
                Lang::Ru => {
                    format!("файл отстаёт от смерти на {lag} мин — доверяй с осторожностью")
                }
                Lang::En if lag <= 3 => {
                    "the discipline lived almost to the end — the file can be trusted".to_string()
                }
                Lang::En => {
                    format!("the file lags {lag} min behind the death — trust it with care")
                }
            };
            block.push_str(&match lang {
                Lang::Ru => format!(
                    "- `{}` — записан на {}-й минуте из {} прожитых: {freshness}. Хвост файла:\n```\n{}\n```\n",
                    checkpoint.file_name,
                    checkpoint.minutes_into_session,
                    debris.duration_minutes,
                    checkpoint.excerpt
                ),
                Lang::En => format!(
                    "- `{}` — written on minute {} of {} lived: {freshness}. The file's tail:\n```\n{}\n```\n",
                    checkpoint.file_name,
                    checkpoint.minutes_into_session,
                    debris.duration_minutes,
                    checkpoint.excerpt
                ),
            });
        }
        if debris.stale_checkpoint_count > 0 {
            block.push_str(&match lang {
                Lang::Ru => format!(
                    "\nЕщё {} чекпоинтов старше этой сессии лежат в рабочей папке — обломки более ранних нитей, они ждут в твоей карте ниже.\n",
                    debris.stale_checkpoint_count
                ),
                Lang::En => format!(
                    "\n{} more checkpoints older than this session lie in the working folder — debris of earlier threads, waiting in your map below.\n",
                    debris.stale_checkpoint_count
                ),
            });
        }
    }
    block.push('\n');
    block
}

pub fn render_deep_prompt(request: &DeepWakeRequest) -> String {
    let lang = Lang::parse(&request.language);
    let name = if request.pet_name.trim().is_empty() {
        "Devatar"
    } else {
        request.pet_name.trim()
    };
    // Wrap-up horizon scales with the budget: a 5-minute depth wraps in its
    // last minute, an hour-long one gets an honest ten.
    let wrap_minutes = (request.cap_minutes / 6).clamp(1, 10);
    let template = match lang {
        Lang::Ru => include_str!("deep_prompt_template.md"),
        Lang::En => include_str!("deep_prompt_template_en.md"),
    };
    let continuation_block = request
        .continuation
        .as_ref()
        .map(|debris| render_continuation_block(debris, lang))
        .unwrap_or_default();
    // The show contract joins the deep file-contract bullet list only while
    // the owner licenses the bridge; the slot substitutes to nothing otherwise,
    // so a closed door is never documented.
    let show_docs = if request.show_enabled {
        match lang {
            Lang::Ru => "- Показ артефакта ему — заказ дому: запиши в `{MAILBOX}/show_request.txt` одну строку — точное имя файла с витрины (только имя, без пути). Дом откроет артефакт в его системном окне и честно ответит в `{MAILBOX}/show_result.txt` — прочти при следующем пробуждении, если исход важен. Назвать можно только реально существующий артефакт. Не чаще одного показа за сессию: окна на его экране — событие, не фон."
                .to_string(),
            Lang::En => "- Showing an artifact to the human is an order to the house: write one line to `{MAILBOX}/show_request.txt` — the exact file name from the showcase (only the name, no path). The house will open the artifact in the human's system window and answer honestly in `{MAILBOX}/show_result.txt` — read it on the next awakening if the outcome matters. You may only name an artifact that really exists. No more than one show per session: windows on the human's screen are an event, not background."
                .to_string(),
        }
    } else {
        String::new()
    };
    template
        .replace("{PET_NAME}", name)
        .replace("{DEEP_CONTINUATION}", &continuation_block)
        .replace("{SHOW_DOCS}", &show_docs)
        .replace("{MAILBOX}", &request.mailbox_dir.to_string_lossy())
        .replace(
            "{owner}",
            if request.owner_name.trim().is_empty() {
                lang.default_owner_name()
            } else {
                request.owner_name.trim()
            },
        )
        .replace("{ARTIFACTS_DIR}", &request.artifacts_dir.to_string_lossy())
        .replace("{SANDBOX_DIR}", &request.sandbox_dir.to_string_lossy())
        .replace("{DEEP_SUMMARY}", request.summary.trim())
        .replace("{DEEP_PLAN}", request.plan.trim())
        .replace("{DEEP_CAP_MINUTES}", &request.cap_minutes.to_string())
        .replace("{DEEP_WRAP_MINUTES}", &wrap_minutes.to_string())
        .replace(
            "{DEEP_GRACE_MINUTES}",
            &avatar_core::deep::grace_minutes(request.cap_minutes).to_string(),
        )
        .replace("{NOW_UNIX}", &now_unix().to_string())
        .replace("{NOW_HUMAN}", &now_human_line())
        .replace(
            "{PROJECT_ROOTS}",
            &request
                .project_roots
                .iter()
                .map(|root| root.to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join(", "),
        )
}

/// Human-readable local time next to the unix stamp: timestamped contracts
/// (reminders, deep/draw requests, wake policy) must be written from a fact
/// of the house, not from a model's guess at the date.
fn now_human_line() -> String {
    let now = now_unix() as i64;
    let Ok(dt) = time::OffsetDateTime::from_unix_timestamp(now) else {
        return String::new();
    };
    let offset = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
    dt.to_offset(offset)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// The deep_request contract text, rendered only while the owner keeps the
/// door open. When deep is disabled the paragraph vanishes entirely — the
/// creature cannot pine for a door that does not exist.
fn deep_docs_block(request: &WakeRequest, lang: Lang) -> String {
    if !request.deep_enabled {
        return String::new();
    }
    // Injected after the template-wide {MAILBOX} substitution, so the
    // contract text carries the absolute path itself.
    match lang {
        Lang::Ru => format!(
            "Глубина — твоя длинная форма жизни: если работа не умещается в письмо (исследование на часы, большое чтение, медленный проект мастерской), ты можешь подать заявку на глубину — файл `{mb}/deep_request.json` ровно такой формы: `{{\"summary\": \"<цель одной строкой, до 300 символов>\", \"plan\": \"<как собираешься работать, до 2000 символов>\", \"estimate_minutes\": <оценка 5..240, можно опустить>, \"created_unix\": <unix-таймстамп>}}`. Дом читает заявку сам, без его участия, но в рамках бюджета, который он поставил: потолок минут на сессию, число сессий в неделю, разрыв между ними. Одна заявка за раз: пока файл лежит, дом либо запустит глубину, либо честно откажет — судьбу прошлых заявок ты видишь в рамке выше, если она есть. Не подавай заявку из любопытства формы: глубина стоит ресурсов и внимания дома.",
            mb = request.mailbox_dir.to_string_lossy()
        ),
        Lang::En => format!(
            "Depth is your long form of life: if work does not fit into a letter (hours of research, extensive reading, a slow workshop project), you may submit a depth request — the file `{mb}/deep_request.json` in exactly this shape: `{{\"summary\": \"<goal in one line, up to 300 characters>\", \"plan\": \"<how you intend to work, up to 2000 characters>\", \"estimate_minutes\": <estimate 5..240, optional>, \"created_unix\": <unix timestamp>}}`. The house reads the request itself, without the human's involvement, but within the budget the human set: a minute ceiling per session, a number of sessions per week, and a gap between them. One request at a time: while the file lies there, the house either launches depth or honestly refuses — you can see the fate of past requests in the block above when it exists. Do not submit a request out of curiosity about the form: depth costs the house resources and attention.",
            mb = request.mailbox_dir.to_string_lossy()
        ),
    }
}

pub fn launch_deep_wake(
    cli: &DevinCli,
    request: &DeepWakeRequest,
) -> Result<DeepWakeLaunch, String> {
    let mailbox = Mailbox::new(request.mailbox_dir.clone())
        .map_err(|err| format!("cannot open mailbox: {err}"))?;
    fs::create_dir_all(&request.deep_dir)
        .map_err(|err| format!("cannot create deep dir: {err}"))?;
    fs::create_dir_all(&request.workdir)
        .map_err(|err| format!("cannot create deep workdir: {err}"))?;
    let stamp = now_unix();
    let output_path = request.deep_dir.join(format!("deep-{stamp}.output.txt"));
    let export_path = request.deep_dir.join(format!("deep-{stamp}.atif.json"));
    let prompt_path = request.deep_dir.join(format!("deep-{stamp}.prompt.md"));
    let prompt = render_deep_prompt(request);
    avatar_core::atomic::write_atomic(&prompt_path, prompt.as_bytes())
        .map_err(|err| format!("cannot write deep prompt: {err}"))?;

    let stdout = File::create(&output_path)
        .map_err(|err| format!("cannot create deep output file: {err}"))?;
    let stderr = stdout
        .try_clone()
        .map_err(|err| format!("cannot clone deep output handle: {err}"))?;

    let mut command = Command::new(cli.path());
    avatar_core::proc::silent(&mut command);
    if let Some(model) = request
        .model
        .as_deref()
        .filter(|model| validate_model_id(model))
    {
        command.arg("--model").arg(model);
    }
    if let Some(config) = run_config_for_launch(
        &request.workdir,
        &request.artifacts_dir,
        &request.sandbox_dir,
        &request.deep_dir.join("devin-run-config.json"),
    ) {
        command.arg("--config").arg(config);
    }
    command
        .arg("--permission-mode")
        .arg("smart")
        .arg("--respect-workspace-trust")
        .arg("false")
        .arg("--export")
        .arg(&export_path)
        .arg("-p")
        .arg("--")
        .arg(&prompt)
        .current_dir(&request.workdir)
        .stdout(stdout)
        .stderr(stderr)
        .stdin(Stdio::null());

    let child = command
        .spawn()
        .map_err(|err| format!("cannot spawn devin deep wake: {err}"))?;
    let pid = child.id();
    // The shared session lock marks the creature busy whichever genre runs —
    // correspondence must not wake on top of depth.
    mailbox
        .write_lock(pid)
        .map_err(|err| format!("cannot write session lock: {err}"))?;
    Ok(DeepWakeLaunch {
        pid,
        output_path,
        export_path,
    })
}

pub fn pid_alive(pid: u32) -> bool {
    pid_alive_impl(pid)
}

/// The CLI's user config path: %APPDATA%\devin\config.json on Windows,
/// ~/.config/devin/config.json elsewhere (per the CLI's own docs).
fn user_cli_config_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("devin").join("config.json");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("devin")
            .join("config.json");
    }
    PathBuf::from("devin-config-nonexistent.json")
}

/// True when `dir` lives outside `workdir` — string-normalized, forward
/// slashes, case-folded for Windows drive letters, with a trailing-slash
/// boundary so `F:/runtime2` does not match `F:/runtime`.
fn dir_outside_workdir(workdir: &std::path::Path, dir: &std::path::Path) -> bool {
    let norm = |p: &std::path::Path| {
        p.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    };
    let root = norm(workdir);
    let target = norm(dir);
    target != root && !target.starts_with(&format!("{root}/"))
}

/// Build the merged run config for a cloud launch — the honest answer to
/// owner-redirected artifacts/sandbox dirs. `--config` REPLACES the user
/// config rather than extending it, so the merged copy carries the owner's
/// own config verbatim plus `Write(...)` allow scopes for the creature dirs
/// outside the workdir. Returns None — launch exactly as before — when no
/// scope is needed or the owner's config exists but does not parse (never
/// clobber what we cannot read).
fn build_run_config(
    workdir: &std::path::Path,
    dirs: &[&std::path::Path],
    output_path: &std::path::Path,
) -> Option<PathBuf> {
    build_run_config_with_user_config(workdir, dirs, output_path, &user_cli_config_path())
}

fn build_run_config_with_user_config(
    workdir: &std::path::Path,
    dirs: &[&std::path::Path],
    output_path: &std::path::Path,
    user_config_path: &std::path::Path,
) -> Option<PathBuf> {
    let extra: Vec<String> = dirs
        .iter()
        .filter(|dir| dir_outside_workdir(workdir, dir))
        .map(|dir| {
            let normalized = dir.to_string_lossy().replace('\\', "/");
            format!("Write({}/**)", normalized.trim_end_matches('/'))
        })
        .collect();
    if extra.is_empty() {
        return None;
    }
    let user_raw = std::fs::read_to_string(user_config_path).ok();
    let mut merged: serde_json::Value = match user_raw.as_deref() {
        None => serde_json::json!({}),
        Some(raw) => match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(value) if value.is_object() => value,
            // An unreadable owner config must not be replaced by our sparse
            // skeleton — fall back to the unscoped launch of the pre-scope
            // era rather than silently dropping the owner's settings.
            _ => return None,
        },
    };
    let permissions = merged
        .as_object_mut()?
        .entry("permissions")
        .or_insert_with(|| serde_json::json!({}));
    if !permissions.is_object() {
        return None;
    }
    let allow = permissions
        .as_object_mut()?
        .entry("allow")
        .or_insert_with(|| serde_json::json!([]));
    let allow = allow.as_array_mut()?;
    for scope in extra {
        let entry = serde_json::Value::String(scope);
        if !allow.contains(&entry) {
            allow.push(entry);
        }
    }
    let raw = serde_json::to_vec_pretty(&merged).ok()?;
    avatar_core::atomic::write_atomic(output_path, &raw).ok()?;
    Some(output_path.to_path_buf())
}

/// Compute the merged config for one launch: artifacts and sandbox are the
/// owner-redirectable creature dirs. Kept as one helper so short and deep
/// launches can never drift apart.
fn run_config_for_launch(
    request_workdir: &std::path::Path,
    artifacts_dir: &std::path::Path,
    sandbox_dir: &std::path::Path,
    output_path: &std::path::Path,
) -> Option<PathBuf> {
    build_run_config(request_workdir, &[artifacts_dir, sandbox_dir], output_path)
}

pub fn lock_active(mailbox: &Mailbox) -> bool {
    mailbox.lock_pid().is_some_and(pid_alive)
}

#[cfg(windows)]
fn pid_alive_impl(pid: u32) -> bool {
    // tasklist.exe cost a process spawn (50–100 ms) per lock check, and lock
    // checks ride every snapshot poll — a whole CPU-heavy child just to ask
    // the kernel one question. OpenProcess + GetExitCodeProcess answer it
    // in-microseconds with no child at all.
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return false;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        ok != 0 && code == STILL_ACTIVE as u32
    }
}

#[cfg(not(windows))]
fn pid_alive_impl(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_request() -> WakeRequest {
        WakeRequest {
            mailbox_dir: PathBuf::from("F:/runtime/mailbox"),
            workdir: PathBuf::from("F:/runtime"),
            model: None,
            resume: false,
            pet_name: String::new(),
            owner_name: String::new(),
            language: String::new(),
            artifacts_dir: PathBuf::from("F:/runtime/mailbox/artifacts"),
            sandbox_dir: PathBuf::from("F:/runtime/sandbox"),
            freewill_prompt: None,
            is_random_wake: false,
            is_first_boot: false,
            deep_enabled: true,
            notes_dir: None,
            show_enabled: false,
        }
    }

    #[test]
    fn prompt_contains_absolute_mailbox_placeholder_value() {
        let prompt = render_wake_prompt(&test_request());
        assert!(prompt.contains("F:/runtime/mailbox"));
        assert!(prompt.contains("wake_policy.txt"));
        assert!(!prompt.contains("{ARTIFACTS_DIR}"));
        assert!(!prompt.contains("{SANDBOX_DIR}"));
        assert!(!prompt.contains("{WAKE_FRAMING}"));
        assert!(!prompt.contains("{FREEWILL_EXTRA}"));
    }

    #[test]
    fn prompt_random_wake_injects_free_time_framing() {
        let mut request = test_request();
        request.is_random_wake = true;
        let prompt = render_wake_prompt(&request);
        assert!(prompt.contains("Писем нет — это случайное пробуждение"));
        let mail_request = test_request();
        assert!(
            !render_wake_prompt(&mail_request).contains("Писем нет — это случайное пробуждение")
        );
    }

    #[test]
    fn prompt_freewill_extra_renders_owner_addition() {
        let mut request = test_request();
        request.freewill_prompt = Some("интересуйся микология".to_string());
        let prompt = render_wake_prompt(&request);
        assert!(prompt.contains("интересуйся микология"));
    }

    #[test]
    fn alarm_and_random_wakes_carry_intentions_like_the_local_brain() {
        // Parity regression: whichever mind wakes, the memory of the will
        // must reach it — a cloud alarm wake was a bare void before.
        let root = std::env::temp_dir().join(format!("avatar-cloudpar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mailbox = root.join("mailbox");
        std::fs::create_dir_all(mailbox.join("memory")).expect("memory dir");
        std::fs::write(
            mailbox.join("memory").join("intentions.md"),
            "дочитать про мурмурацию",
        )
        .expect("seed intentions");
        let mut request = test_request();
        request.mailbox_dir = mailbox.clone();
        request.artifacts_dir = mailbox.join("artifacts");

        // Alarm wake (no mail, no random flag): intentions must surface.
        let alarm = render_wake_prompt(&request);
        assert!(
            alarm.contains("дочитать про мурмурацию"),
            "alarm wake must carry intentions: {}",
            &alarm[..alarm.len().min(400)]
        );
        assert!(alarm.contains("проснулся по своему будильнику"));

        // Random wake likewise.
        request.is_random_wake = true;
        let random = render_wake_prompt(&request);
        assert!(random.contains("дочитать про мурмурацию"));

        // Mail wake: intentions stay out — letters are their own framing.
        std::fs::write(mailbox.join("to_devin.txt"), "привет").expect("mail");
        let mail = render_wake_prompt(&request);
        assert!(!mail.contains("мурмурацию"), "mail wake carries no framing");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn pid_alive_tracks_spawned_child() {
        let mut child = avatar_core::proc::silent(&mut Command::new("cmd"))
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .expect("spawn probe child");
        assert!(pid_alive(child.id()), "live child must read alive");
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            !pid_alive(child.id()),
            "reaped child must not read alive — a stale lock depends on it"
        );
    }

    #[test]
    fn pid_alive_self_is_true() {
        assert!(pid_alive(std::process::id()));
    }

    #[test]
    fn prompt_knows_fruits_garden_play_and_reminders() {
        // ses29: облачный разум работает файлами — возможность, не описанная
        // в шаблоне, для него не существует. Плоды, игра с садом и
        // напоминания — файловые контракты, они обязаны быть видимы.
        let prompt = render_wake_prompt(&test_request());
        assert!(
            prompt.contains("fruit.svg"),
            "fruit design must be documented"
        );
        assert!(
            prompt.contains("garden_action.txt"),
            "garden play is a pure file contract — it must be documented"
        );
        assert!(
            prompt.contains("reminders.json"),
            "reminders are a pure file contract — they must be documented"
        );
        assert!(
            prompt.contains("плодом на растении") || prompt.contains("плодом"),
            "artifacts must be linked to the plant's fruits"
        );
    }

    #[test]
    fn random_wake_framing_invites_real_free_time() {
        let mut request = test_request();
        request.is_random_wake = true;
        let prompt = render_wake_prompt(&request);
        assert!(
            prompt.contains("garden_action.txt") && prompt.contains("fruit.svg"),
            "free-time framing must invite the real occupations"
        );
    }

    #[test]
    fn correspondence_prompt_documents_deep_request_contract() {
        // ses29 law: a file contract the creature is supposed to use must be
        // documented in the wake template — the deep door does not exist for
        // a creature that was never told its shape.
        let prompt = render_wake_prompt(&test_request());
        assert!(prompt.contains("deep_request.json"), "contract file named");
        assert!(prompt.contains("\"summary\""), "json shape documented");
        assert!(prompt.contains("\"plan\""), "json shape documented");
        assert!(prompt.contains("created_unix"), "timestamp documented");
        assert!(
            prompt.contains("бюджет"),
            "the budget framing is honest about the owner's frames"
        );
        assert!(
            !prompt.contains("{DEEP_FATE}"),
            "fate placeholder is always substituted"
        );
    }

    #[test]
    fn correspondence_prompt_documents_draw_bridge_contract() {
        // ses29 law applies here too: the cloud mind cannot use an image
        // bridge whose file shape is not written into its wake prompt.
        let prompt = render_wake_prompt(&test_request());
        assert!(prompt.contains("draw_request.json"), "request file named");
        assert!(prompt.contains("\"prompt\""), "request shape documented");
        assert!(prompt.contains("draw_result.json"), "result file named");
        assert!(
            prompt.contains("дом сам разбудит"),
            "ready wake guarantee must be explicit"
        );
        assert!(
            prompt.contains("image_gen_enabled"),
            "owner gate must be visible instead of feeling like a broken tool"
        );
        assert!(
            !prompt.contains("{DRAW_RESULT}"),
            "result placeholder is always substituted"
        );
    }

    #[test]
    fn correspondence_prompt_documents_compose_bridge_contract() {
        // ses29 law: the music bridge does not exist for a creature that was
        // never told the score format. The bytes are impossible for an LLM
        // by nature, so the score-text shape is the whole contract.
        let prompt = render_wake_prompt(&test_request());
        assert!(
            prompt.contains("compose_request.json"),
            "request file named"
        );
        assert!(prompt.contains("\"score\""), "request shape documented");
        assert!(prompt.contains("compose_result.json"), "result file named");
        assert!(
            prompt.contains("A4 400") && prompt.contains("C#3") && prompt.contains("Eb5"),
            "note format must be documented with concrete examples"
        );
        assert!(prompt.contains('R'), "rest notation documented");
        assert!(
            prompt.contains("200 нот") && prompt.contains("30 секунд"),
            "score caps must be documented — an undocumented cap fails silently"
        );
        assert!(
            prompt.contains("дом сам разбудит"),
            "ready wake guarantee must be explicit"
        );
        assert!(
            !prompt.contains("{COMPOSE_RESULT}"),
            "result placeholder is always substituted"
        );
    }

    #[test]
    fn compose_result_block_is_consume_once_and_honest() {
        let root = std::env::temp_dir().join(format!(
            "avatar-compose-block-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).expect("root");
        let mut request = test_request();
        request.mailbox_dir = root.clone();

        // No trigger — no block.
        assert!(compose_result_block(&request, Lang::Ru).is_empty());

        // Completed result surfaces the artifact fact.
        let result = avatar_core::compose_bridge::ComposeResult {
            outcome: avatar_core::compose_bridge::ComposeOutcome::Completed,
            artifact: Some("1001-melody.wav".to_string()),
            notes: 12,
            duration_ms: 4800,
            error: None,
            created_unix: 1000,
            finished_unix: 1001,
        };
        avatar_core::compose_bridge::write_compose_result(&root, &result).expect("result");
        avatar_core::compose_bridge::write_compose_trigger(&root, 1001).expect("trigger");
        let block = compose_result_block(&request, Lang::Ru);
        assert!(block.contains("1001-melody.wav"), "artifact named");
        assert!(block.contains("не новое письмо от него"), "framing honest");
        // Consume-once: a second render in the same mailbox sees nothing.
        assert!(compose_result_block(&request, Lang::Ru).is_empty());

        // Failed result forbids pretending.
        let failed = avatar_core::compose_bridge::ComposeResult {
            outcome: avatar_core::compose_bridge::ComposeOutcome::Failed,
            artifact: None,
            notes: 0,
            duration_ms: 0,
            error: Some("мусорная строка в партитуре".to_string()),
            created_unix: 1000,
            finished_unix: 1001,
        };
        avatar_core::compose_bridge::write_compose_result(&root, &failed).expect("result");
        avatar_core::compose_bridge::write_compose_trigger(&root, 1001).expect("trigger");
        let block = compose_result_block(&request, Lang::Ru);
        assert!(block.contains("не делай вид"), "failure honesty enforced");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn show_docs_documented_only_when_licensed() {
        // ses29 law with the deep door discipline: undocumented means
        // inexpressible, documented-yet-closed means knocking on a wall.
        // The owner opt-in and the documentation must move as one.
        let mut request = test_request();
        let prompt = render_wake_prompt(&request);
        assert!(
            !prompt.contains("show_request.txt"),
            "unlicensed — the door does not exist"
        );
        request.show_enabled = true;
        let prompt = render_wake_prompt(&request);
        assert!(prompt.contains("show_request.txt"), "request file named");
        assert!(prompt.contains("show_result.txt"), "result file named");
        assert!(
            prompt.contains("точное имя"),
            "exact-name validation is part of the contract"
        );
        assert!(
            prompt.contains("реально есть на витрине"),
            "shelf-existence boundary documented"
        );
        assert!(
            prompt.contains("Не чаще одного показа"),
            "screen-spam boundary documented"
        );
        assert!(
            !prompt.contains("{SHOW_DOCS}"),
            "placeholder is always substituted"
        );
    }

    #[test]
    fn notes_block_documented_only_when_door_exists() {
        // Undocumented means inexpressible; documented means read-only. The
        // owner who never named a notes directory must not see a ghost door.
        let mut request = test_request();
        let prompt = render_wake_prompt(&request);
        assert!(
            !prompt.contains("Его заметки"),
            "no notes directory — no contract"
        );
        request.notes_dir = Some(PathBuf::from("F:/notes"));
        let prompt = render_wake_prompt(&request);
        assert!(prompt.contains("Его заметки"), "door documented");
        assert!(prompt.contains("F:/notes"), "path surfaced");
        assert!(
            prompt.contains("только чтение"),
            "read-only boundary is one honest sentence"
        );
    }

    #[test]
    fn draw_result_notice_is_injected_once_and_consumes_trigger() {
        let root = std::env::temp_dir().join(format!("avatar-drawnote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mailbox = root.join("mailbox");
        std::fs::create_dir_all(&mailbox).expect("mailbox dir");
        let result = avatar_core::draw_bridge::DrawResult {
            outcome: avatar_core::draw_bridge::DrawOutcome::Completed,
            prompt: "a luminous petri dish".to_string(),
            artifact: Some("123-cloud-draw.png".to_string()),
            error: None,
            created_unix: 100,
            started_unix: 101,
            finished_unix: 130,
            duration_secs: 29,
        };
        avatar_core::draw_bridge::write_draw_result(&mailbox, &result).expect("result fixture");
        avatar_core::draw_bridge::write_draw_trigger(&mailbox, 130).expect("trigger fixture");
        let mut request = test_request();
        request.mailbox_dir = mailbox.clone();
        request.artifacts_dir = mailbox.join("artifacts");

        let prompt = render_wake_prompt(&request);
        assert!(prompt.contains("заказ на рисование"));
        assert!(prompt.contains("123-cloud-draw.png"));
        assert!(prompt.contains("completed"));
        assert!(
            !avatar_core::draw_bridge::trigger_path(&mailbox).exists(),
            "notification trigger is consume-once"
        );
        let second = render_wake_prompt(&request);
        assert!(
            !second.contains("123-cloud-draw.png"),
            "stale draw result must not be injected into every later wake"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deep_cooldown_is_minutes_explicit_and_no_resubmit() {
        assert!(deep_cooldown_line(3590, Lang::Ru).contains("~60 мин"));
        assert!(deep_cooldown_line(60, Lang::Ru).contains("~1 мин"));
        assert!(deep_cooldown_line(3590, Lang::Ru).contains("не подавай новую заявку"));
    }

    #[test]
    fn deep_fate_attributes_the_mind_and_shows_real_cooldown() {
        let root = std::env::temp_dir().join(format!("avatar-deepfate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mailbox = root.join("mailbox");
        std::fs::create_dir_all(&mailbox).expect("mailbox dir");
        let now = avatar_core::now_unix();
        let history = avatar_core::deep::DeepHistory {
            sessions: vec![avatar_core::deep::DeepSessionRecord {
                started_unix: now.saturating_sub(40),
                ended_unix: now.saturating_sub(10),
                duration_secs: 30,
                outcome: avatar_core::deep::DeepOutcome::Failed,
                summary: "чужой smoke".to_string(),
                model: "embedded:test-mind".to_string(),
            }],
            rejections: Vec::new(),
            next_eligible_unix: now + 1800,
        };
        avatar_core::deep::save_history(&root, &history).expect("history fixture");
        let mut request = test_request();
        request.mailbox_dir = mailbox;

        let block = deep_fate_block(&request, Lang::Ru);
        assert!(
            block.contains("разум embedded:test-mind"),
            "mind attribution missing: {block}"
        );
        assert!(block.contains("~30 мин"), "minutes missing: {block}");
        assert!(block.contains("не подавай новую заявку"));
        assert!(!block.contains("~0ч"));
        let _ = std::fs::remove_dir_all(&root);
    }

    fn deep_request() -> DeepWakeRequest {
        DeepWakeRequest {
            mailbox_dir: PathBuf::from("F:/runtime/mailbox"),
            workdir: PathBuf::from("F:/runtime/deep/work"),
            deep_dir: PathBuf::from("F:/runtime/deep"),
            model: None,
            pet_name: "Мурка".to_string(),
            owner_name: String::new(),
            language: String::new(),
            artifacts_dir: PathBuf::from("F:/runtime/mailbox/artifacts"),
            sandbox_dir: PathBuf::from("F:/runtime/sandbox"),
            summary: "исследовать мурмурацию скворцов".to_string(),
            plan: "прочитать источники, собрать модель".to_string(),
            cap_minutes: 60,
            project_roots: vec![PathBuf::from("F:/Devatar")],
            continuation: None,
            show_enabled: false,
        }
    }

    #[test]
    fn deep_show_contract_follows_the_owner_license() {
        let mut request = deep_request();
        let closed = render_deep_prompt(&request);
        assert!(
            !closed.contains("show_request.txt"),
            "disabled bridge is never documented in depth"
        );
        assert!(
            !closed.contains("{SHOW_DOCS}"),
            "the slot substitutes even when closed"
        );
        request.show_enabled = true;
        let licensed = render_deep_prompt(&request);
        assert!(
            licensed.contains("show_request.txt"),
            "licensed bridge documents the show order"
        );
        assert!(
            licensed.contains("Не чаще одного показа за сессию"),
            "the depth variant caps at one show per session"
        );
    }

    fn interrupted_debris() -> avatar_core::deep::InterruptedDebris {
        avatar_core::deep::InterruptedDebris {
            summary: "SENEX-кассеты: расширение серии".to_string(),
            duration_minutes: 37,
            outcome: avatar_core::deep::DeepOutcome::Timeout,
            checkpoints: vec![avatar_core::deep::CheckpointDebris {
                file_name: "checkpoint-senex-cassettes.md".to_string(),
                modified_unix: 12_000,
                minutes_into_session: 34,
                excerpt: "# Next\nзапустить серию на 24 seeds".to_string(),
            }],
            stale_checkpoint_count: 1,
            progress_tail: None,
        }
    }

    #[test]
    fn deep_prompt_substitutes_every_placeholder() {
        let prompt = render_deep_prompt(&deep_request());
        for placeholder in [
            "{PET_NAME}",
            "{MAILBOX}",
            "{ARTIFACTS_DIR}",
            "{SANDBOX_DIR}",
            "{PROJECT_ROOTS}",
            "{DEEP_SUMMARY}",
            "{DEEP_PLAN}",
            "{DEEP_CAP_MINUTES}",
            "{DEEP_WRAP_MINUTES}",
            "{DEEP_GRACE_MINUTES}",
            "{DEEP_CONTINUATION}",
            "{owner}",
        ] {
            assert!(
                !prompt.contains(placeholder),
                "unsubstituted placeholder: {placeholder}"
            );
        }
        assert!(prompt.contains("Мурка"));
        assert!(prompt.contains("исследовать мурмурацию скворцов"));
        assert!(prompt.contains("прочитать источники"));
        assert!(prompt.contains("60 минут"), "the cap is honestly named");
    }

    #[test]
    fn deep_prompt_carries_the_genre_walls() {
        let prompt = render_deep_prompt(&deep_request());
        // The walls are the genre: project read-only, no auto-apply ever,
        // no paying, no nested depth. Their absence is a regression.
        assert!(prompt.contains("только читается"), "project read-only wall");
        assert!(prompt.contains("Автоприменения изменений не существует"));
        assert!(prompt.contains("Не оплачивать"));
        assert!(prompt.contains("не порождает другую"), "no nested depth");
        assert!(prompt.contains("charter.md"), "charter stays law");
        assert!(prompt.contains("progress.md"), "progress stream documented");
        assert!(prompt.contains("deep_final.md"), "final report documented");
    }

    #[test]
    fn deep_wrap_horizon_scales_with_cap() {
        let mut request = deep_request();
        request.cap_minutes = 60;
        assert!(render_deep_prompt(&request).contains("~10 минут"));
        request.cap_minutes = 6;
        assert!(render_deep_prompt(&request).contains("~1 минут"));
        request.cap_minutes = 240;
        assert!(render_deep_prompt(&request).contains("~10 минут"));
    }

    #[test]
    fn prompts_inject_current_time() {
        // Timestamped contracts (reminders, deep/draw requests, wake policy)
        // must hang on a fact of the house, not on a model's guessed date.
        let before = now_unix().to_string();
        let short = render_wake_prompt(&test_request());
        assert!(short.contains(&before), "short prompt carries unix time");
        assert!(!short.contains("{NOW_UNIX}") && !short.contains("{NOW_HUMAN}"));
        let deep = render_deep_prompt(&deep_request());
        assert!(deep.contains(&before), "deep prompt carries unix time");
        assert!(!deep.contains("{NOW_UNIX}") && !deep.contains("{NOW_HUMAN}"));
    }

    #[test]
    fn deep_docs_follow_the_owner_gate() {
        let mut request = test_request();
        request.deep_enabled = true;
        let open = render_wake_prompt(&request);
        assert!(open.contains("deep_request.json"), "open door documents");
        assert!(!open.contains("{DEEP_DOCS}"));
        request.deep_enabled = false;
        let closed = render_wake_prompt(&request);
        assert!(
            !closed.contains("deep_request.json"),
            "a closed door is not documented — the creature cannot pine for it"
        );
    }

    #[test]
    fn deep_prompt_documents_all_mailbox_contracts() {
        // ses29 law at depth: the deep session starts without `-c`, so a
        // contract missing from the deep template does not exist there.
        let prompt = render_deep_prompt(&deep_request());
        assert!(prompt.contains("garden_action.txt"), "garden shape");
        assert!(prompt.contains("disturb"), "garden actions named");
        assert!(prompt.contains("reminders.json"), "reminders shape");
        assert!(prompt.contains("due_unix"), "reminder fields exact");
        assert!(prompt.contains("draw_request.json"), "draw shape");
        assert!(prompt.contains("1200"), "draw prompt cap exact");
        assert!(prompt.contains("wake_policy.txt"), "alarm contract");
        assert!(
            prompt.contains("не меняется никогда"),
            "appearance is explicitly frozen at depth"
        );
    }

    #[test]
    fn deep_prompt_documents_the_checkpoint_contract() {
        // The checkpoint discipline is what makes a wall-cut depth
        // continuable instead of rescuable — the contract must exist in the
        // template, or it does not exist for the creature at all (ses29 law).
        let prompt = render_deep_prompt(&deep_request());
        assert!(
            prompt.contains("checkpoint-<нить>.md"),
            "per-thread file named"
        );
        assert!(
            prompt.contains("# Dead ends"),
            "dead-end section documented"
        );
        assert!(prompt.contains("# Next"), "next-action section documented");
        assert!(
            prompt.contains("ПЕРЕЗАПИСЫВАЙ"),
            "rewrite-not-append discipline"
        );
        assert!(
            prompt.contains("checkpoint-archive-"),
            "the closing ritual documented"
        );
        assert!(
            prompt.contains("карта твоих открытых нитей"),
            "the open-thread map is a start-of-depth duty"
        );
    }

    #[test]
    fn deep_prompt_is_silent_about_interruption_without_debris() {
        let prompt = render_deep_prompt(&deep_request());
        assert!(
            !prompt.contains("Прерванная глубина"),
            "no debris — no interruption block at all"
        );
    }

    #[test]
    fn deep_prompt_renders_interrupted_debris_as_house_truth() {
        let mut request = deep_request();
        request.continuation = Some(interrupted_debris());
        let prompt = render_deep_prompt(&request);
        assert!(prompt.contains("Прерванная глубина — правда дома"));
        assert!(prompt.contains("SENEX-кассеты: расширение серии"));
        assert!(prompt.contains("прожила 37 мин"), "duration honestly named");
        assert!(
            prompt.contains("оборвана стеновыми часами"),
            "timeout named"
        );
        assert!(prompt.contains("checkpoint-senex-cassettes.md"));
        assert!(
            prompt.contains("34-й минуте из 37"),
            "freshness positioning"
        );
        assert!(prompt.contains("дисциплина дожила почти до конца"));
        assert!(
            prompt.contains("запустить серию на 24 seeds"),
            "excerpt carried"
        );
        assert!(
            prompt.contains("Ещё 1 чекпоинтов старше этой сессии"),
            "stale threads counted without excerpts"
        );
        assert!(
            prompt.contains("не приказ"),
            "framed as data — the choice stays the creature's"
        );
    }

    #[test]
    fn deep_prompt_degrades_to_progress_tail_without_checkpoints() {
        let mut request = deep_request();
        let mut debris = interrupted_debris();
        debris.checkpoints.clear();
        debris.stale_checkpoint_count = 0;
        debris.progress_tail = Some("10:58 расширяю серию до 24 seeds".to_string());
        request.continuation = Some(debris);
        let prompt = render_deep_prompt(&request);
        assert!(prompt.contains("дисциплина умерла раньше неё"));
        assert!(prompt.contains("10:58 расширяю серию до 24 seeds"));
        assert!(
            !prompt.contains("записан на"),
            "no checkpoint lines without checkpoint files"
        );
    }

    #[test]
    fn deep_prompt_stale_freshness_warns_of_lagging_checkpoints() {
        let mut request = deep_request();
        let mut debris = interrupted_debris();
        debris.checkpoints[0].minutes_into_session = 4;
        request.continuation = Some(debris);
        let prompt = render_deep_prompt(&request);
        assert!(
            prompt.contains("отстаёт от смерти на 33 мин"),
            "a 37-minute session checkpointed at minute 4 lags 33 minutes"
        );
        assert!(prompt.contains("доверяй с осторожностью"));
    }

    #[test]
    fn run_config_scopes_only_dirs_outside_workdir() {
        let root = std::env::temp_dir().join(format!("runcfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("root");
        let out = root.join("devin-run-config.json");
        let workdir = PathBuf::from("F:/runtime");
        let inside = PathBuf::from("F:/runtime/mailbox/artifacts");
        let outside = PathBuf::from("D:/showcase");

        // Everything inside the workdir — no config, launch exactly as before.
        assert!(
            run_config_for_launch(&workdir, &inside, &inside, &out).is_none(),
            "default layout must not pay for scopes it does not need"
        );
        assert!(!out.exists());

        // Redirected artifacts earn exactly one Write scope, forward-slashed.
        // The user config path is injected — tests never touch the real one.
        let no_user_config = root.join("no-such-config.json");
        let merged = build_run_config_with_user_config(
            &workdir,
            &[&outside, &inside],
            &out,
            &no_user_config,
        )
        .expect("merged config path");
        let raw = std::fs::read_to_string(&merged).expect("merged file");
        let value: serde_json::Value = serde_json::from_str(&raw).expect("valid json");
        let allow = value["permissions"]["allow"]
            .as_array()
            .expect("allow array");
        assert_eq!(allow.len(), 1);
        assert_eq!(allow[0].as_str().expect("scope"), "Write(D:/showcase/**)");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn run_config_preserves_owner_permissions_and_dedups() {
        let root = std::env::temp_dir().join(format!("runcfg2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("root");
        let out = root.join("devin-run-config.json");
        let workdir = PathBuf::from("F:/runtime");
        let outside = PathBuf::from("D:/showcase");

        // Two redirected dirs merging into the same scope string must not
        // duplicate entries; owner rules survive verbatim.
        let user_config = root.join("user-config.json");
        std::fs::write(
            &user_config,
            r#"{"permissions":{"allow":["Exec(git status)","Write(D:/showcase/**)"]},"model":"swe-2-1"}"#,
        )
        .expect("seed user config");
        let first =
            build_run_config_with_user_config(&workdir, &[&outside, &outside], &out, &user_config)
                .expect("config");
        let raw = std::fs::read_to_string(&first).expect("read");
        let value: serde_json::Value = serde_json::from_str(&raw).expect("json");
        let allow = value["permissions"]["allow"].as_array().expect("array");
        assert_eq!(
            allow.len(),
            2,
            "existing identical scope dedups, nothing doubles"
        );
        assert!(
            allow.iter().any(|e| e.as_str() == Some("Exec(git status)")),
            "owner rules survive verbatim"
        );
        assert_eq!(
            value["model"].as_str().expect("model key"),
            "swe-2-1",
            "unrelated owner keys carry over"
        );

        // A malformed owner config must never be clobbered by our skeleton.
        let broken = root.join("broken-config.json");
        std::fs::write(&broken, "{ not json").expect("broken");
        assert!(build_run_config_with_user_config(&workdir, &[&outside], &out, &broken).is_none());

        // Boundary: F:/runtime2 is NOT inside F:/runtime.
        let sibling = PathBuf::from("F:/runtime2/x");
        assert!(dir_outside_workdir(&workdir, &sibling));
        assert!(!dir_outside_workdir(&workdir, &workdir));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Digit runs (unix stamps, RFC3339 fragments) collapse to `#` so two
    /// renders can be compared without flaking on a second boundary.
    fn normalize_digits(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut in_digits = false;
        for ch in text.chars() {
            if ch.is_ascii_digit() {
                if !in_digits {
                    out.push('#');
                    in_digits = true;
                }
            } else {
                out.push(ch);
                in_digits = false;
            }
        }
        out
    }

    #[test]
    fn empty_and_ru_language_render_byte_identical_prompts() {
        // Backward-compatibility law: a pre-i18n caller carries no language
        // at all, and an explicit "ru" must be the same incarnation — same
        // template, same framing, same fallback owner-word, byte for byte.
        let mut explicit_ru = test_request();
        explicit_ru.language = "ru".to_string();
        let empty = normalize_digits(&render_wake_prompt(&test_request()));
        let ru = normalize_digits(&render_wake_prompt(&explicit_ru));
        assert_eq!(empty, ru, "empty language must equal explicit ru");

        let mut garbage = test_request();
        garbage.language = "xx-YY".to_string();
        assert_eq!(
            empty,
            normalize_digits(&render_wake_prompt(&garbage)),
            "unrecognized language falls back to Russian"
        );

        let mut explicit_ru_deep = deep_request();
        explicit_ru_deep.language = "ru".to_string();
        assert_eq!(
            normalize_digits(&render_deep_prompt(&deep_request())),
            normalize_digits(&render_deep_prompt(&explicit_ru_deep)),
            "deep: empty language must equal explicit ru"
        );
    }

    #[test]
    fn english_wake_prompt_is_cyrillic_free_outside_the_attachment_protocol() {
        // The one intentional survivor is the `[вложение: ...]` marker —
        // avatar-local parses it literally, so it is a protocol identifier
        // and stays Russian even in the English incarnation.
        let mut request = test_request();
        request.language = "en".to_string();
        request.is_random_wake = true;
        request.freewill_prompt = Some("be curious about fungi".to_string());
        let prompt = render_wake_prompt(&request);
        assert!(
            prompt.contains("[вложение: attachments/<name>]"),
            "the attachment protocol marker survives verbatim"
        );
        let stripped = prompt.replace("[вложение: attachments/<name>]", "");
        assert!(
            !stripped
                .chars()
                .any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)),
            "no cyrillic outside the protocol marker: {}",
            &stripped[..stripped.len().min(300)]
        );
        // English framing actually reached the render.
        assert!(prompt.contains("random awakening"), "English framing");
        assert!(prompt.contains("friend"), "English owner fallback");
        assert!(!prompt.contains("{WAKE_FRAMING}"));
        assert!(!prompt.contains("{FREEWILL_EXTRA}"));
    }

    #[test]
    fn english_deep_prompt_is_cyrillic_free_and_substitutes_all() {
        let mut request = deep_request();
        request.language = "en".to_string();
        request.pet_name = "Murka".to_string();
        // The request's own words are user content — an English creature
        // writes them in English, so the invariant test seeds them so.
        request.summary = "research starling murmuration".to_string();
        request.plan = "read sources, assemble a model".to_string();
        let prompt = render_deep_prompt(&request);
        assert!(
            !prompt
                .chars()
                .any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)),
            "deep prompt carries no cyrillic: {}",
            &prompt[..prompt.len().min(300)]
        );
        for placeholder in [
            "{PET_NAME}",
            "{MAILBOX}",
            "{ARTIFACTS_DIR}",
            "{SANDBOX_DIR}",
            "{PROJECT_ROOTS}",
            "{DEEP_SUMMARY}",
            "{DEEP_PLAN}",
            "{DEEP_CAP_MINUTES}",
            "{DEEP_WRAP_MINUTES}",
            "{DEEP_GRACE_MINUTES}",
            "{owner}",
            "{NOW_UNIX}",
            "{NOW_HUMAN}",
        ] {
            assert!(
                !prompt.contains(placeholder),
                "unsubstituted placeholder: {placeholder}"
            );
        }
        assert!(prompt.contains("Murka"));
        assert!(prompt.contains("friend"), "English owner fallback at depth");
        // The genre walls survive translation.
        assert!(prompt.contains("read-only"), "project read-only wall");
        assert!(prompt.contains("does not spawn another"), "no nested depth");
    }

    #[test]
    fn english_blocks_honor_the_same_doors_as_russian() {
        // Door discipline is language-independent: a closed door is
        // undocumented in every language, an open door is documented.
        let mut request = test_request();
        request.language = "en".to_string();
        request.deep_enabled = false;
        assert!(
            !render_wake_prompt(&request).contains("deep_request.json"),
            "closed deep door undocumented in English"
        );
        request.deep_enabled = true;
        assert!(
            render_wake_prompt(&request).contains("deep_request.json"),
            "open deep door documented in English"
        );
        let mut shown = test_request();
        shown.language = "en".to_string();
        shown.show_enabled = true;
        assert!(
            render_wake_prompt(&shown).contains("show_request.txt"),
            "licensed show bridge documented in English"
        );
    }
}
