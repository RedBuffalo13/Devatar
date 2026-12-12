//! Длинная форма жизни — глубина. Здесь живут только честные данные дома:
//! контракт заявки существа, бухгалтерия бюджета и активная сессия. Никакой
//! политики запуска — маршрутизация разума и сторожа принадлежат desktop.
//!
//! Раскладка файлов:
//! - `mailbox/deep_request.json` — пишет существо (облако — напрямую файлом,
//!   локальный разум — через дом, инструментом); дом потребляет rename-aside.
//! - `<base>/deep/history.json` — бухгалтерия дома: сессии, отказы, cooldown.
//!   Лежит ВНЕ почтового ящика и вне workdir глубины — существо не может
//!   переписать собственный бюджет.
//! - `<base>/deep/active.json` — идущая сессия: pid, потолок, задание.
//!   Присутствие файла и есть признак «существо в глубине».

use crate::atomic::write_atomic;
use crate::config::Lang;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const REQUEST_FILE: &str = "deep_request.json";
pub const SUMMARY_CAP: usize = 300;
pub const PLAN_CAP: usize = 2000;
pub const ESTIMATE_MIN: u32 = 5;
pub const ESTIMATE_MAX: u32 = 240;

/// Заявка на глубину, написанная самим существом. Все поля — честные
/// намерения: дом валидирует форму, но не судит содержимое — судит бюджет.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeepRequest {
    pub summary: String,
    pub plan: String,
    #[serde(default)]
    pub estimate_minutes: Option<u32>,
    #[serde(default)]
    pub created_unix: u64,
}

impl DeepRequest {
    pub fn validate(&self, lang: Lang) -> Result<(), String> {
        let summary = self.summary.trim();
        if summary.is_empty() {
            return Err(match lang {
                Lang::Ru => "заявка без цели (summary пуст)".to_string(),
                Lang::En => "request without a goal (summary is empty)".to_string(),
            });
        }
        if summary.chars().count() > SUMMARY_CAP {
            return Err(match lang {
                Lang::Ru => format!("summary длиннее {SUMMARY_CAP} символов"),
                Lang::En => format!("summary is longer than {SUMMARY_CAP} characters"),
            });
        }
        if self.plan.chars().count() > PLAN_CAP {
            return Err(match lang {
                Lang::Ru => format!("plan длиннее {PLAN_CAP} символов"),
                Lang::En => format!("plan is longer than {PLAN_CAP} characters"),
            });
        }
        if let Some(estimate) = self.estimate_minutes
            && !(ESTIMATE_MIN..=ESTIMATE_MAX).contains(&estimate)
        {
            return Err(match lang {
                Lang::Ru => {
                    format!("estimate_minutes вне диапазона {ESTIMATE_MIN}..{ESTIMATE_MAX}")
                }
                Lang::En => {
                    format!("estimate_minutes is outside the range {ESTIMATE_MIN}..{ESTIMATE_MAX}")
                }
            });
        }
        Ok(())
    }
}

/// Исход deep-сессии для истории. Раздельные честные слова: completed —
/// сессия сама завершилась; timeout — дом убил по стеновым часам; killed —
/// стоп-кран хозяина; failed — не смогла стартовать или умерла боком.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeepOutcome {
    Completed,
    Timeout,
    Killed,
    Failed,
}

impl DeepOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            DeepOutcome::Completed => "completed",
            DeepOutcome::Timeout => "timeout",
            DeepOutcome::Killed => "killed",
            DeepOutcome::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeepSessionRecord {
    pub started_unix: u64,
    pub ended_unix: u64,
    pub duration_secs: u64,
    pub outcome: DeepOutcome,
    pub summary: String,
    pub model: String,
}

/// Отказ заявке — тоже учёт: существо читает его в следующем пробуждении,
/// хозяин видит в статистике, что дверь работала, а не молчала.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeepRejection {
    pub unix: u64,
    pub reason: String,
    pub summary: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DeepHistory {
    pub sessions: Vec<DeepSessionRecord>,
    pub rejections: Vec<DeepRejection>,
    /// consume-once кулдауна: после каждой сессии дом бросает разрыв в
    /// [min,max] часов и пишет сюда — повторный бросок на следующем тике
    /// невозможен, ритм стабилен между перезапусками.
    pub next_eligible_unix: u64,
}

fn deep_dir(base_dir: &Path) -> PathBuf {
    base_dir.join("deep")
}

/// Пощада после потолка — решение хозяина 2026-12-09: cap рекомендательный,
/// не строгий. Сеть обязана получить возможность завершить этап и занести
/// записи: дом обрывает сессию не в cap, а в cap + grace. Пропорция четверти
/// капа с зажимом [5, 20]: пятиминутной глубине хватает пяти минут пощады,
/// часовой — пятнадцати, а четырёхчасовая не растягивается больше двадцати.
/// Единственный источник правды — промпт (оба разума), сторож kill/cancel и
/// mid-loop нотификация локальной глубины считают по этой функции.
pub fn grace_minutes(cap_minutes: u32) -> u32 {
    (cap_minutes / 4).clamp(5, 20)
}

/// Стена без пощады: момент, когда дом реально обрывает сессию. Исходный кап
/// восстанавливается из слепка точно — cap_unix вычислен при старте как
/// started + cap*60, поэтому деление обратно не теряет ни секунды, а поздняя
/// смена настройки не двигает уже идущую сессию.
pub fn hard_wall_unix(active: &ActiveDeep) -> u64 {
    let cap_minutes = active.cap_unix.saturating_sub(active.started_unix) / 60;
    active.cap_unix + grace_minutes(cap_minutes as u32) as u64 * 60
}

pub fn history_path(base_dir: &Path) -> PathBuf {
    deep_dir(base_dir).join("history.json")
}

pub fn active_path(base_dir: &Path) -> PathBuf {
    deep_dir(base_dir).join("active.json")
}

/// Workdir deep-сессий — отдельный от base_dir, потому что `devin -c`
/// привязан к текущей директории: общий workdir склеивал бы цепочки
/// переписки и глубины — жанровая эрозия механизмом, а не словом.
pub fn work_dir(base_dir: &Path) -> PathBuf {
    deep_dir(base_dir).join("work")
}

pub fn load_history(base_dir: &Path) -> DeepHistory {
    fs::read_to_string(history_path(base_dir))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_history(base_dir: &Path, history: &DeepHistory) -> io::Result<()> {
    fs::create_dir_all(deep_dir(base_dir))?;
    let raw = serde_json::to_vec_pretty(history)?;
    write_atomic(&history_path(base_dir), &raw)
}

/// Активная глубина: дом пишет при запуске, снимает при финализации.
/// cap_unix — стеновые часы в моменте: потолок вычислен при старте из
/// настроек, позднейшая смена настройки не двигает уже идущую сессию.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveDeep {
    pub pid: u32,
    pub started_unix: u64,
    pub cap_unix: u64,
    pub summary: String,
    pub model: String,
    /// True для локального разума: его нельзя убить извне (inference живёт
    /// в потоке дома), сторож ставит флаг кооперативной отмены вместо kill.
    pub local: bool,
}

pub fn read_active(base_dir: &Path) -> Option<ActiveDeep> {
    fs::read_to_string(active_path(base_dir))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

pub fn write_active(base_dir: &Path, active: &ActiveDeep) -> io::Result<()> {
    fs::create_dir_all(deep_dir(base_dir))?;
    let raw = serde_json::to_vec_pretty(active)?;
    write_atomic(&active_path(base_dir), &raw)
}

pub fn clear_active(base_dir: &Path) {
    match fs::remove_file(active_path(base_dir)) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => tracing::warn!(error = %err, "could not clear deep active marker"),
    }
}

/// Читает заявку существа, не потребляя. Err-текст — честная причина
/// невалидности: битая заявка тоже потребляется, но с отказом, а не с запуском.
pub fn peek_deep_request(mailbox_dir: &Path, lang: Lang) -> Option<Result<DeepRequest, String>> {
    let raw = fs::read_to_string(mailbox_dir.join(REQUEST_FILE)).ok()?;
    if raw.trim().is_empty() {
        return None;
    }
    Some(parse_request(&raw, lang))
}

/// Consume-once как у garden_action: rename-aside, чтобы замена, прилетевшая
/// в щель между чтением и удалением, не потерялась; крах после rename
/// восстанавливается из `.processing` на следующем тике.
pub fn take_deep_request(mailbox_dir: &Path, lang: Lang) -> Option<Result<DeepRequest, String>> {
    let request_path = mailbox_dir.join(REQUEST_FILE);
    let processing_path = mailbox_dir.join("deep_request.processing");
    if processing_path.exists() {
        let recovered = fs::read_to_string(&processing_path).ok();
        let _ = fs::remove_file(&processing_path);
        if let Some(raw) = recovered {
            return Some(parse_request(&raw, lang));
        }
    }
    fs::rename(&request_path, &processing_path).ok()?;
    let raw = fs::read_to_string(&processing_path).ok();
    let _ = fs::remove_file(&processing_path);
    raw.map(|text| parse_request(&text, lang))
}

/// Write a validated deep request atomically. The house re-validates what the
/// creature composed: a malformed order must fail here, never reach the
/// scheduler as a poisoned file.
pub fn write_deep_request(
    mailbox_dir: &Path,
    request: &DeepRequest,
    lang: Lang,
) -> Result<(), String> {
    request.validate(lang)?;
    let raw = serde_json::to_vec_pretty(request)
        .map_err(|err| format!("cannot serialize deep request: {err}"))?;
    write_atomic(&mailbox_dir.join(REQUEST_FILE), &raw)
        .map_err(|err| format!("cannot write deep request: {err}"))
}

fn parse_request(raw: &str, lang: Lang) -> Result<DeepRequest, String> {
    serde_json::from_str::<DeepRequest>(raw)
        .map_err(|err| match lang {
            Lang::Ru => format!("заявка не читается как json: {err}"),
            Lang::En => format!("request cannot be read as json: {err}"),
        })
        .and_then(|request| {
            request.validate(lang)?;
            Ok(request)
        })
}

/// Рамки бюджета — слепок настроек хозяина в момент проверки. Отдельная
/// структура, чтобы логика тестировалась без AppConfig.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeepBudget {
    pub enabled: bool,
    pub cap_minutes: u32,
    pub sessions_per_week: u32,
    pub gap_min_hours: u32,
    pub gap_max_hours: u32,
}

pub fn sessions_in_window(history: &DeepHistory, now: u64, window_secs: u64) -> usize {
    history
        .sessions
        .iter()
        .filter(|session| now.saturating_sub(session.started_unix) < window_secs)
        .count()
}

pub const WEEK_SECS: u64 = 7 * 24 * 3600;

/// Чистая проверка бюджета: Ok — окно открыто, Err — честная причина,
/// которая попадёт и в отказ существу, и в журнал хозяина.
pub fn budget_check(
    budget: DeepBudget,
    history: &DeepHistory,
    now: u64,
    lang: Lang,
) -> Result<(), String> {
    if !budget.enabled {
        return Err(match lang {
            Lang::Ru => "глубина выключена в настройках".to_string(),
            Lang::En => "deep sessions are disabled in settings".to_string(),
        });
    }
    if now < history.next_eligible_unix {
        let minutes = (history.next_eligible_unix - now).div_ceil(60);
        return Err(match lang {
            Lang::Ru => format!("разрыв между глубинами ещё не выдержан (~{minutes} мин)"),
            Lang::En => {
                format!("the cooldown between deep sessions has not elapsed yet (~{minutes} min)")
            }
        });
    }
    let in_window = sessions_in_window(history, now, WEEK_SECS);
    if in_window >= budget.sessions_per_week as usize {
        return Err(match lang {
            Lang::Ru => format!(
                "потолок недели исчерпан: {in_window} из {}",
                budget.sessions_per_week
            ),
            Lang::En => format!(
                "weekly deep-session limit exhausted: {in_window} of {}",
                budget.sessions_per_week
            ),
        });
    }
    Ok(())
}

/// Разрыв между сессиями бросается один раз на сессию — clock-nanos, как
/// вся остальная случайность дома, без rand-зависимости.
pub fn roll_cooldown_unix(ended_unix: u64, min_hours: u32, max_hours: u32) -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let min = min_hours as u64;
    let spread = (max_hours as u64).saturating_sub(min);
    let hours = if spread == 0 {
        min
    } else {
        min + ((nanos ^ ended_unix) % (spread + 1))
    };
    ended_unix + hours * 3600
}

/// Чекпоинт нити — файл состояния-продолжения в workdir глубины. Паттерн
/// един для всех потребителей: скан обломков, освобождение от потолка
/// записей, тесты. `checkpoint.md` — безымянная нить (ранняя дисциплина),
/// `checkpoint-<slug>.md` — именованная; архивные `checkpoint-archive-*`
/// сознательно НЕ чекпоинты: закрытая нить не участвует в карте открытых
/// и не освобождается от потолка — иначе архив стал бы лазейкой.
pub fn is_checkpoint_file(name: &str) -> bool {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    if name == "checkpoint.md" {
        return true;
    }
    if let Some(slug) = name
        .strip_prefix("checkpoint-")
        .and_then(|stem| stem.strip_suffix(".md"))
    {
        return !slug.is_empty() && !slug.starts_with("archive-");
    }
    false
}

/// Люфт окна сессии: запись последних секунд может лечь после ended_unix
/// (стена убила процесс на полуслове flush), а проводимость локального
/// разума — кооперативная: финальная запись идёт уже после флага отмены.
const WINDOW_SLACK_SECS: u64 = 120;

/// Обломок одной нити: файл, который оборванная сессия писала внутри своего
/// окна жизни. minutes_into_session — минута записи от старта сессии, ключ
/// честной свежести: файл, записанный на 31-й минуте из 37 прожитых, почти
/// дожил до конца; на 3-й — давно мёртв.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointDebris {
    pub file_name: String,
    pub modified_unix: u64,
    pub minutes_into_session: u64,
    pub excerpt: String,
}

/// Правда дома о прерванной глубине: что оборвалось, какие нити оставило
/// и насколько им можно верить. Собирается сканом workdir в момент запуска
/// следующей глубины — никакой персистентности сверх history: обломки
/// эфемерны, ритуал архива существа может убрать их в любую минуту.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterruptedDebris {
    pub summary: String,
    pub duration_minutes: u64,
    pub outcome: DeepOutcome,
    pub checkpoints: Vec<CheckpointDebris>,
    /// Чекпоинты workdir старше самой оборванной сессии — обломки более
    /// ранних нитей. В excerpt не попадают, но их число честно называется:
    /// карта открытых нитей шире одной оборванной.
    pub stale_checkpoint_count: usize,
    /// Хвост progress.md — единственная нитьблизкая правда, когда сессия
    /// не писала чекпоинтов вовсе. None, когда чекпоинты есть.
    pub progress_tail: Option<String>,
}

const EXCERPT_CAP_CHARS: usize = 900;
const PROGRESS_TAIL_CAP_CHARS: usize = 600;
const MAX_CHECKPOINT_FILES: usize = 3;

fn tail_excerpt(raw: &str, cap_chars: usize) -> String {
    if raw.chars().count() <= cap_chars {
        return raw.trim().to_string();
    }
    let skip = raw.chars().count() - cap_chars;
    let tail: String = raw.chars().skip(skip).collect();
    // Срез по границе строки: полуслово в начале хвоста — мусор для читателя.
    match tail.find('\n') {
        Some(pos) => tail[pos + 1..].trim().to_string(),
        None => tail.trim().to_string(),
    }
}

fn file_mtime_unix(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|age| age.as_secs())
}

/// Скан обломков прерванной глубины. None, когда инъецировать нечего:
/// последняя РЕАЛЬНАЯ сессия (прожившая хоть секунду — нулевые failed
/// запуска прозрачны, они ничего не могли оставить) завершилась не обрывом.
/// Все IO-ошибки молча деградируют: инъекция не имеет права ломать запуск.
pub fn scan_interrupted_debris(base_dir: &Path) -> Option<InterruptedDebris> {
    let history = load_history(base_dir);
    let session = history
        .sessions
        .iter()
        .rev()
        .find(|session| session.duration_secs > 0)?;
    if !matches!(session.outcome, DeepOutcome::Timeout | DeepOutcome::Failed) {
        return None;
    }
    let workdir = work_dir(base_dir);
    let window_start = session.started_unix;
    let window_end = session.ended_unix.saturating_add(WINDOW_SLACK_SECS);
    let mut live: Vec<(String, u64)> = Vec::new();
    let mut stale_count = 0usize;
    if let Ok(entries) = fs::read_dir(&workdir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_checkpoint_file(&name) {
                continue;
            }
            let Some(mtime) = file_mtime_unix(&entry.path()) else {
                continue;
            };
            if (window_start..=window_end).contains(&mtime) {
                live.push((name, mtime));
            } else if mtime < window_start {
                stale_count += 1;
            }
        }
    }
    live.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    live.truncate(MAX_CHECKPOINT_FILES);
    let checkpoints = live
        .into_iter()
        .map(|(name, mtime)| {
            let excerpt = fs::read_to_string(workdir.join(&name))
                .map(|raw| tail_excerpt(&raw, EXCERPT_CAP_CHARS))
                .unwrap_or_default();
            CheckpointDebris {
                file_name: name,
                modified_unix: mtime,
                minutes_into_session: mtime.saturating_sub(session.started_unix) / 60,
                excerpt,
            }
        })
        .collect::<Vec<_>>();
    let progress_tail = if checkpoints.is_empty() {
        fs::read_to_string(workdir.join("progress.md"))
            .ok()
            .filter(|raw| !raw.trim().is_empty())
            .map(|raw| tail_excerpt(&raw, PROGRESS_TAIL_CAP_CHARS))
    } else {
        None
    };
    Some(InterruptedDebris {
        summary: session.summary.clone(),
        duration_minutes: session.duration_secs / 60,
        outcome: session.outcome,
        checkpoints,
        stale_checkpoint_count: stale_count,
        progress_tail,
    })
}

/// Есть ли живые чекпоинты окна сессии — облегчённый скан для finalize:
/// ответ на него решает, короткий ли разрыв у продолжения. Льгота привязана
/// к дисциплине, а не к обрыву: стена без чекпоинтов даёт обычный ролл.
pub fn has_live_checkpoints(base_dir: &Path, started_unix: u64, ended_unix: u64) -> bool {
    let window_end = ended_unix.saturating_add(WINDOW_SLACK_SECS);
    let Ok(entries) = fs::read_dir(work_dir(base_dir)) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_string();
        if !is_checkpoint_file(&name) {
            return false;
        }
        file_mtime_unix(&entry.path())
            .is_some_and(|mtime| (started_unix..=window_end).contains(&mtime))
    })
}

/// Короткий разрыв продолжения — арифметика одна, но слово честное:
/// это не ролл разрыва, а расписание нити, которую можно подхватить.
pub fn continuation_cooldown_unix(ended_unix: u64, continuation_hours: u32) -> u64 {
    ended_unix + continuation_hours as u64 * 3600
}

impl DeepHistory {
    pub fn record_session(&mut self, record: DeepSessionRecord) {
        self.sessions.push(record);
        // История — учёт, не лог: старые записи за пределами месяца можно
        // срезать, статистика хозяина считает по неделе и по сумме минут.
        const KEEP_SECS: u64 = 31 * 24 * 3600;
        let now = crate::now_unix();
        if self.sessions.len() > 200 {
            self.sessions
                .retain(|s| now.saturating_sub(s.started_unix) < KEEP_SECS);
        }
        if self.rejections.len() > 50 {
            let drop = self.rejections.len() - 50;
            self.rejections.drain(..drop);
        }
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
        std::env::temp_dir().join(format!("avatar-deep-{tag}-{stamp}"))
    }

    fn valid_request() -> DeepRequest {
        DeepRequest {
            summary: "исследовать мурмурацию скворцов".to_string(),
            plan: "прочитать три источника, собрать модель, записать выводы".to_string(),
            estimate_minutes: Some(45),
            created_unix: 1000,
        }
    }

    fn budget() -> DeepBudget {
        DeepBudget {
            enabled: true,
            cap_minutes: 60,
            sessions_per_week: 2,
            gap_min_hours: 24,
            gap_max_hours: 72,
        }
    }

    #[test]
    fn request_validation_accepts_honest_request() {
        assert!(valid_request().validate(Lang::Ru).is_ok());
    }

    #[test]
    fn request_validation_rejects_empty_summary_and_overflow() {
        let mut request = valid_request();
        request.summary = "  ".to_string();
        assert!(request.validate(Lang::Ru).is_err());
        let mut request = valid_request();
        request.summary = "x".repeat(SUMMARY_CAP + 1);
        assert!(request.validate(Lang::Ru).is_err());
        let mut request = valid_request();
        request.plan = "x".repeat(PLAN_CAP + 1);
        assert!(request.validate(Lang::Ru).is_err());
        let mut request = valid_request();
        request.estimate_minutes = Some(2);
        assert!(request.validate(Lang::Ru).is_err());
        request.estimate_minutes = Some(1000);
        assert!(request.validate(Lang::Ru).is_err());
        request.estimate_minutes = None;
        assert!(request.validate(Lang::Ru).is_ok());
    }

    #[test]
    fn validation_and_budget_errors_keep_russian_bytes_and_have_english_twins() {
        let mut request = valid_request();
        request.summary = " ".to_string();
        assert_eq!(
            request.validate(Lang::Ru).unwrap_err(),
            "заявка без цели (summary пуст)"
        );
        assert_eq!(
            request.validate(Lang::En).unwrap_err(),
            "request without a goal (summary is empty)"
        );

        let mut disabled = budget();
        disabled.enabled = false;
        assert_eq!(
            budget_check(disabled, &DeepHistory::default(), 1000, Lang::Ru).unwrap_err(),
            "глубина выключена в настройках"
        );
        assert_eq!(
            budget_check(disabled, &DeepHistory::default(), 1000, Lang::En).unwrap_err(),
            "deep sessions are disabled in settings"
        );

        let history = DeepHistory {
            next_eligible_unix: 1060,
            ..Default::default()
        };
        let english = budget_check(budget(), &history, 1000, Lang::En).unwrap_err();
        assert_eq!(
            english,
            "the cooldown between deep sessions has not elapsed yet (~1 min)"
        );
        assert!(
            !english
                .chars()
                .any(|ch| matches!(ch, 'А'..='я' | 'Ё' | 'ё')),
            "English creature-facing error must not leak Cyrillic: {english}"
        );
    }

    #[test]
    fn request_roundtrip_through_file_and_consume_once() {
        let root = temp_root("consume");
        let mailbox = root.join("mailbox");
        fs::create_dir_all(&mailbox).expect("mailbox");
        let json = serde_json::to_string(&valid_request()).expect("json");
        fs::write(mailbox.join(REQUEST_FILE), &json).expect("write");
        // Peek does not consume.
        assert!(peek_deep_request(&mailbox, Lang::Ru).is_some());
        assert!(mailbox.join(REQUEST_FILE).exists());
        let taken = take_deep_request(&mailbox, Lang::Ru)
            .expect("taken")
            .expect("valid");
        assert_eq!(taken.summary, valid_request().summary);
        assert!(
            !mailbox.join(REQUEST_FILE).exists(),
            "consumed request is gone"
        );
        assert!(
            take_deep_request(&mailbox, Lang::Ru).is_none(),
            "consume-once: second take finds nothing"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn written_request_roundtrips_through_validation() {
        let root = temp_root("write-roundtrip");
        let mailbox = root.join("mailbox");
        fs::create_dir_all(&mailbox).unwrap();
        let request = DeepRequest {
            summary: "изучить сад".to_string(),
            plan: "прочитать заметки и записать вывод".to_string(),
            estimate_minutes: Some(30),
            created_unix: 100,
        };
        write_deep_request(&mailbox, &request, Lang::Ru).unwrap();
        let read = peek_deep_request(&mailbox, Lang::Ru).unwrap().unwrap();
        assert_eq!(read, request);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn consume_recovers_processing_after_crash() {
        let root = temp_root("crash");
        let mailbox = root.join("mailbox");
        fs::create_dir_all(&mailbox).expect("mailbox");
        let json = serde_json::to_string(&valid_request()).expect("json");
        // Simulate the crash-after-rename state: request already aside.
        fs::write(mailbox.join("deep_request.processing"), &json).expect("write");
        let taken = take_deep_request(&mailbox, Lang::Ru)
            .expect("recovered")
            .expect("valid");
        assert_eq!(taken.summary, valid_request().summary);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_request_is_consumed_as_error_not_left_forever() {
        let root = temp_root("invalid");
        let mailbox = root.join("mailbox");
        fs::create_dir_all(&mailbox).expect("mailbox");
        fs::write(mailbox.join(REQUEST_FILE), "{\"summary\":\"\"}").expect("write");
        let taken = take_deep_request(&mailbox, Lang::Ru).expect("taken");
        assert!(taken.is_err(), "invalid request surfaces as error");
        assert!(!mailbox.join(REQUEST_FILE).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn budget_check_blocks_when_disabled() {
        let mut b = budget();
        b.enabled = false;
        let err = budget_check(b, &DeepHistory::default(), 1000, Lang::Ru).unwrap_err();
        assert!(err.contains("выключена"), "reason: {err}");
    }

    #[test]
    fn budget_check_enforces_weekly_ceiling() {
        let now = 1_000_000u64;
        let mut history = DeepHistory::default();
        for offset in [1000u64, 2000] {
            history.sessions.push(DeepSessionRecord {
                started_unix: now - offset,
                ended_unix: now - offset + 60,
                duration_secs: 60,
                outcome: DeepOutcome::Completed,
                summary: "x".to_string(),
                model: "m".to_string(),
            });
        }
        let err = budget_check(budget(), &history, now, Lang::Ru).unwrap_err();
        assert!(err.contains("потолок недели"), "reason: {err}");
        // An old session outside the rolling week does not count.
        history.sessions[0].started_unix = now - WEEK_SECS - 100;
        history.sessions[0].ended_unix = now - WEEK_SECS;
        assert!(budget_check(budget(), &history, now, Lang::Ru).is_ok());
    }

    #[test]
    fn budget_check_enforces_cooldown() {
        let now = 1_000_000u64;
        let history = DeepHistory {
            next_eligible_unix: now + 3600,
            ..Default::default()
        };
        let err = budget_check(budget(), &history, now, Lang::Ru).unwrap_err();
        assert!(err.contains("разрыв"), "reason: {err}");
        assert!(err.contains("60 мин"), "minutes are honest: {err}");
        assert!(!err.contains("0ч"), "hour rounding must not lie: {err}");
        assert!(budget_check(budget(), &history, now + 3601, Lang::Ru).is_ok());
    }

    #[test]
    fn cooldown_rolls_inside_owner_range() {
        for ended in [1000u64, 50_000, 999_999] {
            let next = roll_cooldown_unix(ended, 24, 72);
            let gap_hours = (next - ended) / 3600;
            assert!((24..=72).contains(&gap_hours), "gap {gap_hours}h in range");
        }
        let degenerate = roll_cooldown_unix(1000, 48, 48);
        assert_eq!(degenerate, 1000 + 48 * 3600, "min==max is exact");
        let inverted = roll_cooldown_unix(1000, 72, 24);
        assert_eq!(inverted, 1000 + 72 * 3600, "inverted range degrades to min");
    }

    #[test]
    fn history_persists_and_reads_back() {
        let root = temp_root("history");
        fs::create_dir_all(&root).expect("root");
        let mut history = DeepHistory {
            next_eligible_unix: 42,
            ..Default::default()
        };
        history.record_session(DeepSessionRecord {
            started_unix: 1,
            ended_unix: 2,
            duration_secs: 1,
            outcome: DeepOutcome::Timeout,
            summary: "проверка".to_string(),
            model: "swe".to_string(),
        });
        history.rejections.push(DeepRejection {
            unix: 3,
            reason: "потолок".to_string(),
            summary: "ещё заявка".to_string(),
        });
        save_history(&root, &history).expect("save");
        let loaded = load_history(&root);
        assert_eq!(loaded.next_eligible_unix, 42);
        assert_eq!(loaded.sessions.len(), 1);
        assert_eq!(loaded.sessions[0].outcome, DeepOutcome::Timeout);
        assert_eq!(loaded.rejections.len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn active_marker_roundtrip_and_clear() {
        let root = temp_root("active");
        fs::create_dir_all(&root).expect("root");
        let active = ActiveDeep {
            pid: 4242,
            started_unix: 10,
            cap_unix: 3610,
            summary: "копаю".to_string(),
            model: "swe-2-1-max".to_string(),
            local: false,
        };
        write_active(&root, &active).expect("write");
        let read = read_active(&root).expect("read");
        assert_eq!(read.pid, 4242);
        assert_eq!(read.cap_unix, 3610);
        assert!(!read.local);
        clear_active(&root);
        assert!(read_active(&root).is_none());
        // Clearing twice is not an error — finalization is idempotent.
        clear_active(&root);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn work_dir_is_inside_deep_but_outside_bookkeeping() {
        let base = Path::new("C:/base");
        let work = work_dir(base);
        assert!(work.ends_with("work"));
        // Бухгалтерия обязана лежать вне workdir глубины: иначе существо
        // переписывало бы собственный бюджет изнутри сессии.
        assert!(!history_path(base).starts_with(&work));
        assert!(!active_path(base).starts_with(&work));
    }

    #[test]
    fn grace_scales_with_cap_inside_clamps() {
        assert_eq!(grace_minutes(5), 5, "tiny caps hit the floor");
        assert_eq!(grace_minutes(30), 7, "the murve case: 30 → quarter");
        assert_eq!(grace_minutes(60), 15);
        assert_eq!(grace_minutes(240), 20, "huge caps hit the ceiling");
    }

    #[test]
    fn hard_wall_recovers_cap_exactly_from_the_snapshot() {
        let active = ActiveDeep {
            pid: 1,
            started_unix: 1000,
            cap_unix: 1000 + 30 * 60,
            summary: String::new(),
            model: String::new(),
            local: false,
        };
        // 30-minute cap → 7-minute grace → wall at started + 37 minutes.
        assert_eq!(hard_wall_unix(&active), 1000 + 37 * 60);
    }

    fn checkpoint_test_house(
        tag: &str,
        outcome: DeepOutcome,
        started_unix: u64,
        ended_unix: u64,
    ) -> PathBuf {
        let root = temp_root(tag);
        let workdir = work_dir(&root);
        fs::create_dir_all(&workdir).expect("workdir");
        let mut history = DeepHistory::default();
        history.record_session(DeepSessionRecord {
            started_unix,
            ended_unix,
            duration_secs: ended_unix - started_unix,
            outcome,
            summary: "нить эксперимента".to_string(),
            model: "test-mind".to_string(),
        });
        save_history(&root, &history).expect("history");
        root
    }

    fn write_checkpoint_at(root: &Path, name: &str, content: &str, mtime_unix: u64) {
        let path = work_dir(root).join(name);
        fs::write(&path, content).expect("checkpoint write");
        let stamp = filetime::FileTime::from_unix_time(mtime_unix as i64, 0);
        filetime::set_file_mtime(&path, stamp).expect("mtime");
    }

    #[test]
    fn checkpoint_file_pattern_accepts_threads_and_rejects_archives() {
        assert!(is_checkpoint_file("checkpoint.md"), "bare threadless file");
        assert!(is_checkpoint_file("checkpoint-senex.md"));
        assert!(is_checkpoint_file("checkpoint-murve-self-inclusion.md"));
        assert!(
            is_checkpoint_file("C:/deep/work/checkpoint-torn.md"),
            "path prefixes do not confuse the pattern"
        );
        assert!(
            !is_checkpoint_file("checkpoint-archive-senex.md"),
            "archive is closed"
        );
        assert!(
            !is_checkpoint_file("checkpoint-.md"),
            "empty slug is not a thread"
        );
        assert!(!is_checkpoint_file("progress.md"));
        assert!(!is_checkpoint_file("deep_final.md"));
        assert!(!is_checkpoint_file("checkpoint-senex.txt"), "not markdown");
    }

    #[test]
    fn scan_finds_live_checkpoints_of_timed_out_session() {
        let root = checkpoint_test_house("scan-live", DeepOutcome::Timeout, 10_000, 12_220);
        write_checkpoint_at(
            &root,
            "checkpoint-senex.md",
            "# Done\nшаг 1\n# Next\nзапустить серию",
            12_000,
        );
        let debris = scan_interrupted_debris(&root).expect("debris");
        assert_eq!(debris.summary, "нить эксперимента");
        assert_eq!(debris.duration_minutes, 37);
        assert_eq!(debris.outcome, DeepOutcome::Timeout);
        assert_eq!(debris.checkpoints.len(), 1);
        let checkpoint = &debris.checkpoints[0];
        assert_eq!(checkpoint.file_name, "checkpoint-senex.md");
        assert_eq!(checkpoint.minutes_into_session, 33, "(12000-10000)/60");
        assert!(checkpoint.excerpt.contains("запустить серию"));
        assert!(
            debris.progress_tail.is_none(),
            "checkpoints present — no progress fallback"
        );
        assert_eq!(debris.stale_checkpoint_count, 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_is_silent_after_completed_and_killed() {
        for outcome in [DeepOutcome::Completed, DeepOutcome::Killed] {
            let root = checkpoint_test_house("scan-silent", outcome, 10_000, 12_000);
            write_checkpoint_at(&root, "checkpoint-senex.md", "# Done\nесть", 11_000);
            assert!(
                scan_interrupted_debris(&root).is_none(),
                "{outcome:?} never injects — completed means closed, killed means the owner said no"
            );
            let _ = fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn scan_falls_back_to_progress_tail_without_checkpoints() {
        let root = checkpoint_test_house("scan-progress", DeepOutcome::Timeout, 10_000, 12_000);
        fs::write(
            work_dir(&root).join("progress.md"),
            "10:15 начал серию\n10:58 расширяю до 24 seeds",
        )
        .expect("progress");
        let debris = scan_interrupted_debris(&root).expect("debris");
        assert!(debris.checkpoints.is_empty());
        let tail = debris.progress_tail.expect("progress tail");
        assert!(tail.contains("расширяю до 24 seeds"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_counts_stale_threads_without_excerpting_them() {
        let root = checkpoint_test_house("scan-stale", DeepOutcome::Timeout, 10_000, 12_000);
        write_checkpoint_at(&root, "checkpoint-murve.md", "# Done\nстарая нить", 5_000);
        write_checkpoint_at(&root, "checkpoint-senex.md", "# Done\nтекущая нить", 11_900);
        let debris = scan_interrupted_debris(&root).expect("debris");
        assert_eq!(
            debris.checkpoints.len(),
            1,
            "only in-window files are excerpted"
        );
        assert_eq!(debris.checkpoints[0].file_name, "checkpoint-senex.md");
        assert_eq!(
            debris.stale_checkpoint_count, 1,
            "the murve file is honestly counted"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_ignores_archives_and_keeps_three_freshest() {
        let root = checkpoint_test_house("scan-archive", DeepOutcome::Timeout, 10_000, 12_000);
        write_checkpoint_at(
            &root,
            "checkpoint-archive-old.md",
            "# Done\nзакрыто",
            11_000,
        );
        for (index, mtime) in [(1u32, 10_100u64), (2, 10_200), (3, 10_300), (4, 10_400)] {
            write_checkpoint_at(
                &root,
                &format!("checkpoint-thread{index}.md"),
                &format!("# Done\nнить {index}"),
                mtime,
            );
        }
        let debris = scan_interrupted_debris(&root).expect("debris");
        assert_eq!(debris.checkpoints.len(), 3, "cap of freshest files");
        assert!(
            debris
                .checkpoints
                .iter()
                .all(|cp| cp.file_name != "checkpoint-archive-old.md"),
            "archives never inject"
        );
        assert!(
            debris
                .checkpoints
                .iter()
                .all(|cp| cp.file_name != "checkpoint-thread1.md"),
            "the oldest of four drops out"
        );
        assert_eq!(
            debris.stale_checkpoint_count, 0,
            "archive is not a stale open thread either"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_skips_zero_duration_launch_failures() {
        let root = temp_root("scan-zero");
        fs::create_dir_all(work_dir(&root)).expect("workdir");
        let mut history = DeepHistory::default();
        history.record_session(DeepSessionRecord {
            started_unix: 10_000,
            ended_unix: 12_000,
            duration_secs: 2000,
            outcome: DeepOutcome::Timeout,
            summary: "настоящая нить".to_string(),
            model: "test".to_string(),
        });
        history.record_session(DeepSessionRecord {
            started_unix: 13_000,
            ended_unix: 13_000,
            duration_secs: 0,
            outcome: DeepOutcome::Failed,
            summary: "не смогла начаться".to_string(),
            model: "test".to_string(),
        });
        save_history(&root, &history).expect("history");
        write_checkpoint_at(&root, "checkpoint-senex.md", "# Done\nнить", 11_000);
        let debris = scan_interrupted_debris(&root).expect("debris of the real session");
        assert_eq!(debris.summary, "настоящая нить");
        assert_eq!(debris.checkpoints.len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_window_slack_covers_last_second_writes() {
        let root = checkpoint_test_house("scan-slack", DeepOutcome::Timeout, 10_000, 12_000);
        write_checkpoint_at(
            &root,
            "checkpoint-senex.md",
            "# Done\nпоследний flush",
            12_090,
        );
        let debris = scan_interrupted_debris(&root).expect("debris");
        assert_eq!(debris.checkpoints.len(), 1, "slack rescues the final flush");
        write_checkpoint_at(
            &root,
            "checkpoint-late.md",
            "# Done\nслишком поздно",
            12_210,
        );
        let debris = scan_interrupted_debris(&root).expect("debris");
        assert_eq!(
            debris.checkpoints.len(),
            1,
            "beyond slack is not this session's work"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn excerpt_is_capped_and_cut_at_line_boundary() {
        let root = checkpoint_test_house("scan-cap", DeepOutcome::Timeout, 10_000, 12_000);
        let long = (0..40)
            .map(|line| format!("строка номер {line} с содержимым и смыслом\n"))
            .collect::<String>();
        write_checkpoint_at(&root, "checkpoint-big.md", &long, 11_000);
        let debris = scan_interrupted_debris(&root).expect("debris");
        let excerpt = &debris.checkpoints[0].excerpt;
        assert!(
            excerpt.chars().count() <= 900,
            "cap holds: {}",
            excerpt.chars().count()
        );
        assert!(
            excerpt.starts_with("строка номер"),
            "starts at a line boundary"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn live_checkpoints_answer_decides_the_short_cooldown() {
        let root = temp_root("live-scan");
        fs::create_dir_all(work_dir(&root)).expect("workdir");
        assert!(
            !has_live_checkpoints(&root, 10_000, 12_000),
            "empty workdir — no continuation privilege"
        );
        write_checkpoint_at(&root, "checkpoint-senex.md", "# Done\nнить", 11_000);
        assert!(
            has_live_checkpoints(&root, 10_000, 12_000),
            "in-window file is alive"
        );
        assert!(
            !has_live_checkpoints(&root, 11_500, 12_000),
            "the same file predates a later session — not hers"
        );
        write_checkpoint_at(&root, "checkpoint-archive-x.md", "закрыто", 11_500);
        assert!(
            !has_live_checkpoints(&root, 11_500, 12_000),
            "an archive inside the window still does not count — closed threads buy nothing"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn continuation_cooldown_is_plain_hours_after_end() {
        assert_eq!(continuation_cooldown_unix(12_000, 3), 12_000 + 3 * 3600);
        assert_eq!(continuation_cooldown_unix(12_000, 1), 12_000 + 3600);
    }
}
