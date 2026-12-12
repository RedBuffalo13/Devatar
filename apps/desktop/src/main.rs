#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod embedded_catalog;

use avatar_core::appearance::{self, AppearancePayload};
use avatar_core::download::{
    DownloadOptions, DownloadProgress, DownloadStage, download_with_progress,
};
use avatar_core::models::{sanitize_model_stem, scan_gguf_tree, unique_model_name};
use avatar_core::{
    AgentBubble, AppConfig, ArtifactMeta, AvatarMood, AvatarState, EmbeddedModelEntry, Mailbox,
    Signal, base_dir, config_path, embedded_model_name, load_config, load_state, local_model_name,
    mailbox_dir, normalize_model_id, now_unix, save_config, save_state, state_path,
    validate_gpu_backend, validate_model_id, validate_selected_model,
};
use avatar_devin::{DevinCli, ModelInfo, WakeRequest, launch_wake, lock_active};
use avatar_local::LmStudioClient;
use avatar_local::server::{
    Backend, EmbeddedServer, detect_backend, detect_gpu_info, ensure_runtime,
    ensure_runtime_progress, server_exe,
};
use embedded_catalog::{
    EMBEDDED_MODEL_CATALOG, EmbeddedModelSpec, is_catalog_file_name, path_has_expected_size,
    sized_catalog_copy, spec_by_key, verified_catalog_copy,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};

type AppearanceMemory = Option<(String, Option<String>, Option<String>)>;

struct RuntimeState {
    base_dir: PathBuf,
    mailbox: Mailbox,
    config: Mutex<AppConfig>,
    avatar: Mutex<AvatarState>,
    cli: Option<DevinCli>,
    cli_error: Option<String>,
    models_cache: Mutex<Option<Vec<ModelInfo>>>,
    wake_mutex: Mutex<()>,
    local_wake_running: AtomicBool,
    /// Consecutive wake failures — the scheduler's backoff input. Written by
    /// wake threads on completion, reset on success or fresh user mail.
    wake_failures: std::sync::atomic::AtomicU32,
    /// True while a cloud short-form wake owns the session lock. Local wakes
    /// track their own thread and deep sessions their active marker — this
    /// flag is the only way the house notices the cloud correspondence
    /// ending, which is when memory snapshots and strike resets belong.
    cloud_wake_in_flight: AtomicBool,
    last_wake_failure_unix: std::sync::atomic::AtomicU64,
    embedded_server: Mutex<EmbeddedServer>,
    /// Serializes the whole spawn+warmup sequence: ensure_running runs under
    /// its own short mutex but the lock-free warm wait in between means a
    /// second caller could probe-not-serving and kill the first caller's
    /// half-loaded server. One warmer at a time; the rest find it serving.
    embedded_warm: Mutex<()>,
    last_appearance: Mutex<AppearanceMemory>,
    /// Stat-level cache for the appearance payload: the widget polls the
    /// snapshot every 2 s, and reading creature.css+svg+mode variants off
    /// disk every poll was the dominant disk IO of the idle widget. The key
    /// is (mtime, len) of every input file — content is re-read only when
    /// the filesystem itself says something changed.
    appearance_cache: Mutex<Option<(u64, AppearancePayload)>>,
    downloads: Mutex<HashMap<String, DownloadEntry>>,
    /// Cooperative cancellation of a LOCAL deep session: inference lives in
    /// the house's own thread and cannot be killed from outside — the wall
    /// clock and the owner's stop-crank both raise this flag and the loop
    /// exits at its next iteration boundary.
    deep_cancel: AtomicBool,
    /// Distinguishes the owner's stop-crank from wall-clock timeout when the
    /// cooperative local-deep thread writes the single final history record.
    deep_cancel_owner: AtomicBool,
    /// Live sim children by sim name: while the house lives, the handle gives
    /// honest exit codes through try_wait. Sims started before a restart have
    /// no handle here — the supervisor falls back to pid liveness and marks
    /// their end honestly unknown. (ses46 sim-runner)
    sim_children: Mutex<HashMap<String, std::process::Child>>,
    /// One diffusion job at a time: generation can hold the GPU for minutes,
    /// so the scheduler only detects requests and a worker thread executes them.
    draw_worker_running: AtomicBool,
    /// The Tauri handle lands here once at setup: notifications are house
    /// events fired from scheduler/deep threads that predate any window.
    app_handle: Mutex<Option<AppHandle>>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadSnapshot {
    id: String,
    label: String,
    state: String,
    stage: String,
    bytes: u64,
    total: Option<u64>,
    percent: Option<f64>,
    speed_mb_s: f64,
    error: Option<String>,
}

struct DownloadEntry {
    cancel: Arc<AtomicBool>,
    snap: DownloadSnapshot,
}

enum WakeAttempt {
    Started(u32),
    AlreadyRunning,
    NoCli,
    NoModel,
    Failed(String),
}

/// Routing for the creature's everyday brain. The cloud arm exists only for
/// an explicit, valid bare CLI model id: empty or corrupted selections are a
/// configuration fact (`NoModel`), never an implicit promotion of the cloud
/// into the main mind. Prefixed local/embedded ids keep their own routes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectedModelRoute<'a> {
    Local(&'a str),
    Embedded(&'a str),
    Cloud(&'a str),
    NoModel,
}

fn route_selected_model(model: Option<&str>) -> SelectedModelRoute<'_> {
    let Some(model) = model.map(str::trim).filter(|model| !model.is_empty()) else {
        return SelectedModelRoute::NoModel;
    };
    if model.starts_with(avatar_core::LOCAL_MODEL_PREFIX) {
        return if validate_selected_model(model) {
            local_model_name(model)
                .map(SelectedModelRoute::Local)
                .unwrap_or(SelectedModelRoute::NoModel)
        } else {
            SelectedModelRoute::NoModel
        };
    }
    if model.starts_with("embedded:") {
        return embedded_model_name(model)
            .map(SelectedModelRoute::Embedded)
            .unwrap_or(SelectedModelRoute::NoModel);
    }
    if validate_model_id(model) {
        SelectedModelRoute::Cloud(model)
    } else {
        SelectedModelRoute::NoModel
    }
}

/// Context size for the embedded server: the owner's override or the proven
/// 6144 default, clamped to the model's GGUF-reported trained maximum when
/// the header parses. The trained length is a hard ceiling — llama.cpp will
/// happily allocate past it and silently degrade attention instead.
fn resolve_embedded_ctx_size(state: &Arc<RuntimeState>, model_path: &std::path::Path) -> u32 {
    let configured = state
        .config
        .lock()
        .ok()
        .and_then(|config| config.embedded_ctx_size);
    let base = configured.unwrap_or(6144).max(512);
    match avatar_core::models::gguf_context_length(model_path) {
        Some(max) => base.min(max),
        None => base,
    }
}

/// Builds the cloud wake request with the same context the local pipeline
/// gets: owner-configured directories, the free-will addition, and honest
/// wake facts. The renderer decides which framing applies — the random
// marker and the becoming state are recorded here as raw facts because the
/// render consumes the trigger marker.
fn cloud_wake_request(state: &Arc<RuntimeState>, model: Option<String>) -> WakeRequest {
    let (pet_name, owner_name, sandbox, freewill, deep_enabled, notes_dir, show_enabled) = state
        .config
        .lock()
        .map(|config| {
            (
                config.pet_name.clone(),
                config.owner_name.clone(),
                config.sandbox_dir.clone(),
                config.freewill_prompt.clone(),
                config.deep_enabled,
                config.notes_dir.clone(),
                config.show_bridge_enabled,
            )
        })
        .unwrap_or_default();
    let resume = state
        .avatar
        .lock()
        .map(|avatar| avatar.wakes_launched > 0)
        .unwrap_or(false);
    let interests = state.mailbox.path("memory").join("interests.md");
    let is_first_boot = std::fs::read_to_string(&interests)
        .unwrap_or_default()
        .trim()
        .is_empty();
    WakeRequest {
        mailbox_dir: state.mailbox.dir().to_path_buf(),
        workdir: state.base_dir.clone(),
        model,
        resume,
        pet_name,
        owner_name,
        language: incarnation_language(state),
        artifacts_dir: state.mailbox.artifacts_dir(),
        sandbox_dir: sandbox
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| state.base_dir.join("sandbox")),
        freewill_prompt: freewill,
        is_random_wake: state.mailbox.path("random_trigger").exists(),
        is_first_boot,
        deep_enabled,
        show_enabled,
        notes_dir: notes_dir
            .filter(|dir| !dir.trim().is_empty())
            .map(std::path::PathBuf::from),
    }
}

fn try_launch_wake(state: &Arc<RuntimeState>) -> WakeAttempt {
    let Ok(_guard) = state.wake_mutex.lock() else {
        return WakeAttempt::Failed("wake lock poisoned".to_string());
    };
    // The charter seeds here, at the first wake of the house — never at app
    // boot: only now is the incarnation language honestly known (the wizard
    // has finished), and the seed must speak it. ensure_charter never
    // overwrites an existing file.
    avatar_core::charter::ensure_charter(
        state.mailbox.dir(),
        avatar_core::config::Lang::parse(&incarnation_language(state)),
    );
    if lock_active(&state.mailbox) || state.local_wake_running.load(Ordering::SeqCst) {
        return WakeAttempt::AlreadyRunning;
    }
    if state.mailbox.lock_pid().is_some()
        && let Err(err) = state.mailbox.clear_lock()
    {
        tracing::warn!(error = %err, "could not clear stale wake lock");
    }
    let model = state
        .config
        .lock()
        .ok()
        .and_then(|config| config.selected_model.clone());

    let cloud_model = match route_selected_model(model.as_deref()) {
        SelectedModelRoute::Local(local_name) => return launch_local_wake(state, local_name),
        SelectedModelRoute::Embedded(embedded_name) => {
            return launch_embedded_wake(state, embedded_name);
        }
        SelectedModelRoute::Cloud(cloud_model) => cloud_model,
        SelectedModelRoute::NoModel => return WakeAttempt::NoModel,
    };

    let Some(cli) = state.cli.as_ref() else {
        return WakeAttempt::NoCli;
    };
    let request = cloud_wake_request(state, Some(cloud_model.to_string()));
    match launch_wake(cli, &request) {
        Ok(launch) => {
            tracing::info!(pid = launch.pid, "devin wake launched");
            state.cloud_wake_in_flight.store(true, Ordering::SeqCst);
            let now = now_unix();
            if let Ok(mut avatar) = state.avatar.lock() {
                avatar.on_wake_started(now);
                if let Err(err) = save_state(&state_path(), &avatar) {
                    tracing::warn!(error = %err, "could not save avatar state after wake");
                }
            }
            WakeAttempt::Started(launch.pid)
        }
        Err(err) => {
            tracing::error!(error = %err, "devin wake failed to launch");
            WakeAttempt::Failed(err)
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UiSnapshot {
    bubble: Option<AgentBubble>,
    status: String,
    mood: AvatarMood,
    free_will_enabled: bool,
    exec_enabled: bool,
    show_bridge_enabled: bool,
    notifications_enabled: bool,
    mcp_embedded_enabled: bool,
    mcp_servers: Vec<avatar_core::config::McpServerEntry>,
    project_roots: Vec<String>,
    selected_model: Option<String>,
    wake_running: bool,
    cli_ready: bool,
    cli_error: Option<String>,
    cli_version: Option<String>,
    energy: u8,
    bond: u8,
    curiosity: u8,
    gpu_enabled: bool,
    appearance: AppearancePayload,
    artifacts: Vec<ArtifactMeta>,
    wake_phase: Option<String>,
    local_brain: bool,
    brain_sources: avatar_core::BrainSources,
    lmstudio_url: String,
    display_mode: String,
    gpu_backend: String,
    first_run_completed: bool,
    freewill_prompt: Option<String>,
    pet_name: String,
    owner_name: String,
    artifacts_dir: String,
    sandbox_dir: String,
    notes_dir: Option<String>,
    active_reminder: Option<String>,
    models_dir: Option<String>,
    cloud_handoff: Option<CloudHandoffSnapshot>,
    cloud_model: Option<String>,
    embedded_ctx_size: Option<u32>,
    sd_image_size: Option<String>,
    deep: DeepSnapshot,
    language: String,
    /// The language the current creature incarnation actually speaks —
    /// stamped at the first wake of this life, empty before it. Surfaced so
    /// the settings can say honestly: the creature keeps its tongue until a
    /// rebirth, whatever the UI language is.
    incarnation_language: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CloudHandoffSnapshot {
    summary: String,
    created_unix: u64,
}

/// The local creature's honest "this is beyond me" offer, left as a marker
/// file by the wake. Surfaced only — never auto-executed: the handoff is the
/// owner's click, never the house's decision.
fn read_cloud_handoff(mailbox: &Mailbox) -> Option<CloudHandoffSnapshot> {
    let raw = std::fs::read_to_string(mailbox.path("cloud_handoff.json")).ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let summary = parsed["summary"].as_str()?.trim().to_string();
    if summary.is_empty() {
        return None;
    }
    Some(CloudHandoffSnapshot {
        summary,
        created_unix: parsed["created_unix"].as_u64().unwrap_or(0),
    })
}

/// True when at least one artifact is newer than the last time the user
/// opened the artifact viewer. The marker lives in the mailbox root as a
/// plain unix timestamp; a missing marker means everything is unread.
/// Takes the already-listed artifacts: the snapshot path lists them exactly
/// once per poll — the directory scan used to run twice per tick.
fn artifacts_unread(mailbox: &Mailbox, artifacts: &[ArtifactMeta]) -> bool {
    let seen = std::fs::read_to_string(mailbox.path("artifact_seen.txt"))
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .unwrap_or(0);
    artifacts
        .iter()
        .any(|artifact| artifact.created_unix > seen)
}

#[tauri::command]
fn mark_artifacts_seen(state: State<'_, Arc<RuntimeState>>) -> Result<(), String> {
    std::fs::write(
        state.mailbox.path("artifact_seen.txt"),
        now_unix().to_string(),
    )
    .map_err(|err| err.to_string())
}

/// Canonical display mode — one of sleeping / idle / thinking / result.
/// The fine-grained AvatarMood still colors the skin; this is the animation
/// state machine: thinking wins over everything, unread results win over
/// calm states, sleep only when nothing is happening at all.
fn display_mode_of(mood: AvatarMood, wake_running: bool, has_unread: bool) -> &'static str {
    if wake_running {
        return "thinking";
    }
    if has_unread {
        return "result";
    }
    match mood {
        AvatarMood::Sleeping => "sleeping",
        _ => "idle",
    }
}

fn lock<'a, T>(mutex: &'a Mutex<T>) -> Result<MutexGuard<'a, T>, String> {
    mutex
        .lock()
        .map_err(|_| "runtime state lock poisoned".to_string())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttachmentIn {
    name: String,
    data_base64: String,
}

#[tauri::command]
fn send_message(
    state: State<'_, Arc<RuntimeState>>,
    message: String,
    attachment: Option<AttachmentIn>,
) -> Result<(), String> {
    use base64::Engine;
    let decoded = match attachment {
        Some(input) => {
            if input.data_base64.len() > 12 * 1024 * 1024 {
                return Err("attachment exceeds 8 MiB".to_string());
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(input.data_base64.as_bytes())
                .map_err(|err| format!("attachment is not valid base64: {err}"))?;
            Some((input.name, bytes))
        }
        None => None,
    };
    state
        .mailbox
        .append_message_with_attachment(
            &message,
            decoded
                .as_ref()
                .map(|(name, bytes)| (name.as_str(), bytes.as_slice())),
        )
        .map_err(|err| err.to_string())?;
    let now = now_unix();
    let mut avatar = lock(&state.avatar)?;
    avatar.on_user_message(now);
    if let Err(err) = save_state(&state_path(), &avatar) {
        tracing::warn!(error = %err, "could not save avatar state after user message");
    }
    drop(avatar);
    match try_launch_wake(&state) {
        WakeAttempt::Started(pid) => tracing::info!(pid, "send triggered immediate wake"),
        WakeAttempt::AlreadyRunning => tracing::info!("wake already running; message queued"),
        WakeAttempt::NoCli => tracing::warn!("message queued but Devin CLI unavailable"),
        WakeAttempt::NoModel => tracing::warn!("message queued but no valid brain is selected"),
        WakeAttempt::Failed(err) => tracing::error!(error = %err, "immediate wake failed"),
    }
    Ok(())
}

#[tauri::command(async)]
fn get_snapshot(state: State<'_, Arc<RuntimeState>>) -> Result<UiSnapshot, String> {
    let config = lock(&state.config)?.clone();
    let avatar = lock(&state.avatar)?.clone();
    let wake_running =
        lock_active(&state.mailbox) || state.local_wake_running.load(Ordering::SeqCst);
    // The cloud CLI is only relevant when the selected brain actually uses
    // it: embedded:/local: users must never see a false "ошибка cli" mood or
    // banner just because Devin CLI is not installed on the machine. An empty
    // or corrupted selection is shown honestly as "no brain" instead of being
    // interpreted as a cloud choice.
    let route = route_selected_model(config.selected_model.as_deref());
    let local_brain = matches!(
        route,
        SelectedModelRoute::Local(_) | SelectedModelRoute::Embedded(_)
    );
    let no_model = matches!(route, SelectedModelRoute::NoModel);
    let cli_relevant =
        matches!(route, SelectedModelRoute::Cloud(_)) && config.brain_sources.devin_cli;
    let status = if no_model {
        "разум не выбран".to_string()
    } else if state.cli.is_some() || !cli_relevant {
        state
            .mailbox
            .status(avatar_core::config::Lang::parse(&incarnation_language(
                &state,
            )))
    } else {
        "ошибка cli".to_string()
    };
    let appearance = refresh_appearance(&state);
    let mood = avatar.mood(&status, config.free_will_enabled, wake_running);
    let cli_ready = state.cli.is_some() && avatar_devin::authenticated();
    // The handoff offer is meaningful only in one configuration: the creature
    // thinking locally AND a working cloud CLI to hand off to. A cloud-brain
    // user never sees it — there is nothing to hand off to itself.
    let cloud_handoff = if cli_ready && config.brain_sources.devin_cli && local_brain {
        read_cloud_handoff(&state.mailbox)
    } else {
        None
    };
    let artifacts = state.mailbox.list_artifacts();
    let deep = deep_snapshot(&state, &config);
    Ok(UiSnapshot {
        bubble: state.mailbox.response(),
        mood,
        status,
        free_will_enabled: config.free_will_enabled,
        exec_enabled: config.exec_enabled,
        show_bridge_enabled: config.show_bridge_enabled,
        notifications_enabled: config.notifications_enabled,
        mcp_embedded_enabled: config.mcp_embedded_enabled,
        mcp_servers: config.mcp_servers.clone(),
        project_roots: config.project_roots.clone(),
        selected_model: config.selected_model,
        wake_running,
        cli_ready,
        cli_error: if cli_relevant {
            state.cli_error.clone()
        } else {
            None
        },
        local_brain,
        cli_version: state
            .cli
            .as_ref()
            .and_then(|cli| cli.version().map(str::to_string)),
        energy: avatar.energy,
        bond: avatar.bond,
        curiosity: avatar.curiosity,
        gpu_enabled: config.gpu_backend != "cpu",
        brain_sources: config.brain_sources.clone(),
        lmstudio_url: config.lmstudio_url.clone(),
        display_mode: display_mode_of(
            mood,
            wake_running,
            artifacts_unread(&state.mailbox, &artifacts),
        )
        .to_string(),
        gpu_backend: config.gpu_backend.clone(),
        first_run_completed: config.first_run_completed,
        freewill_prompt: config.freewill_prompt.clone(),
        pet_name: config.pet_name.clone(),
        owner_name: config.owner_name.clone(),
        active_reminder: std::fs::read_to_string(state.mailbox.path("active_reminder.txt"))
            .ok()
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty()),
        artifacts_dir: state.mailbox.artifacts_dir().display().to_string(),
        sandbox_dir: config
            .sandbox_dir
            .clone()
            .unwrap_or_else(|| state.base_dir.join("sandbox").display().to_string()),
        notes_dir: config.notes_dir.clone(),
        models_dir: config.models_dir.clone(),
        cloud_handoff,
        cloud_model: config.cloud_model.clone(),
        embedded_ctx_size: config.embedded_ctx_size,
        sd_image_size: config.sd_image_size.clone(),
        deep,
        language: config.language.clone(),
        // Read-only view of the stamp: merely opening the settings must not
        // birth one — stamping is the wake's business, never the UI's.
        incarnation_language: state
            .avatar
            .lock()
            .map(|avatar| avatar.incarnation_language.clone())
            .unwrap_or_default(),
        appearance,
        artifacts,
        wake_phase: if wake_running {
            std::fs::read_to_string(state.mailbox.path("wake_phase.txt"))
                .ok()
                .map(|phase| phase.trim().to_string())
                .filter(|phase| !phase.is_empty())
        } else {
            None
        },
    })
}

#[tauri::command]
fn read_plant_svg(state: State<'_, Arc<RuntimeState>>) -> Result<String, String> {
    std::fs::read_to_string(state.mailbox.path("plant.svg"))
        .map_err(|err| format!("plant svg unavailable: {err}"))
}

#[tauri::command]
fn dismiss_reminder(state: State<'_, Arc<RuntimeState>>) -> Result<(), String> {
    let path = state.mailbox.path("active_reminder.txt");
    if path.exists() {
        std::fs::remove_file(&path).map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Byte-capped prefix of a UTF-8 string that never splits a codepoint —
/// the mailbox letter budget is in bytes, `.chars().take()` is in scalar
/// values, and confusing the two either panics or silently overspends.
fn utf8_prefix(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[tauri::command(async)]
fn dismiss_cloud_handoff(state: State<'_, Arc<RuntimeState>>) -> Result<(), String> {
    let path = state.mailbox.path("cloud_handoff.json");
    if path.exists() {
        std::fs::remove_file(&path).map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// The read receipt is the honest proxy a transparent widget can offer: we
/// cannot know the owner's eyes, but an interaction after a fresh bubble is a
/// fact. One file, overwritten — the wake consumes whatever it finds, so a
/// receipt never outlives the seeing it reports.
#[tauri::command]
fn mark_bubble_seen(state: State<'_, Arc<RuntimeState>>) -> Result<(), String> {
    let stamp = avatar_local::iso_utc_now(now_unix());
    avatar_core::atomic::write_atomic(&state.mailbox.path("read_receipt.txt"), stamp.as_bytes())
        .map_err(|err| err.to_string())
}

/// One-shot cloud handoff, strictly by the owner's click. The marker's
/// preserved letters become a task letter in the mailbox, and exactly one
/// cloud wake launches for it — the user's `selected_model` is never
/// touched, so the creature stays on the brain the owner chose for it.
#[tauri::command(async)]
fn handoff_to_cloud(state: State<'_, Arc<RuntimeState>>) -> Result<(), String> {
    let marker_path = state.mailbox.path("cloud_handoff.json");
    let raw = std::fs::read_to_string(&marker_path)
        .map_err(|_| "предложение передачи уже неактуально".to_string())?;
    let parsed: serde_json::Value =
        serde_json::from_str(&raw).map_err(|err| format!("маркер передачи повреждён: {err}"))?;
    let summary = parsed["summary"].as_str().unwrap_or("").trim().to_string();
    let mail = parsed["mail"].as_str().unwrap_or("").trim().to_string();

    let Ok(_guard) = state.wake_mutex.lock() else {
        return Err("wake lock poisoned".to_string());
    };
    if lock_active(&state.mailbox) || state.local_wake_running.load(Ordering::SeqCst) {
        return Err("существо уже проснулось — дождись конца пробуждения".to_string());
    }
    let Some(cli) = state.cli.as_ref() else {
        return Err("Devin CLI недоступен на этой машине".to_string());
    };

    // append_message rejects anything over 4000 bytes and Cyrillic costs two
    // bytes per character — the letter is composed inside a byte budget:
    // the owner's mail is the task itself and wins the most room, the
    // creature's summary is context and yields.
    let handoff_lang = avatar_core::config::Lang::parse(&incarnation_language(state.inner()));
    let mut task = String::from(match handoff_lang {
        avatar_core::config::Lang::Ru => {
            "[передача в облако] Домашний разум честно признал: задача выше его сил."
        }
        avatar_core::config::Lang::En => {
            "[cloud handoff] The home mind honestly admitted: the task is beyond its strength."
        }
    });
    if !mail.is_empty() {
        task.push_str(match handoff_lang {
            avatar_core::config::Lang::Ru => "\nЕго письма:\n",
            avatar_core::config::Lang::En => "\nIts letters:\n",
        });
        task.push_str(utf8_prefix(&mail, 2400));
    }
    if !summary.is_empty() {
        task.push_str(match handoff_lang {
            avatar_core::config::Lang::Ru => "\nЧто успел понять домашний разум:\n",
            avatar_core::config::Lang::En => "\nWhat the home mind had figured out:\n",
        });
        task.push_str(utf8_prefix(&summary, 1000));
    }
    let task = task.trim().to_string();
    state
        .mailbox
        .append_message(&task)
        .map_err(|err| err.to_string())?;

    let cloud_model = state
        .config
        .lock()
        .ok()
        .and_then(|config| config.cloud_model.clone());
    let request = cloud_wake_request(state.inner(), cloud_model);
    match launch_wake(cli, &request) {
        Ok(launch) => {
            tracing::info!(pid = launch.pid, "cloud handoff wake launched");
            state
                .inner()
                .cloud_wake_in_flight
                .store(true, Ordering::SeqCst);
            let _ = std::fs::remove_file(&marker_path);
            let now = now_unix();
            if let Ok(mut avatar) = state.avatar.lock() {
                avatar.on_wake_started(now);
                if let Err(err) = save_state(&state_path(), &avatar) {
                    tracing::warn!(error = %err, "could not save avatar state after handoff");
                }
            }
            Ok(())
        }
        Err(err) => {
            // The task letter must not stay behind to confuse the LOCAL
            // creature's next wake — roll the append back, the offer itself
            // stays so the owner can retry the click.
            let _ = state.mailbox.consume_mail(&task);
            Err(err)
        }
    }
}

#[tauri::command]
async fn open_artifact_window(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("artifact") {
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }
    let window =
        WebviewWindowBuilder::new(&app, "artifact", WebviewUrl::App("artifact.html".into()))
            .title("Devatar — результат")
            .inner_size(680.0, 560.0)
            .min_inner_size(460.0, 320.0)
            .decorations(false)
            .transparent(true)
            .center()
            .build()
            .map_err(|err| format!("cannot create artifact window: {err}"))?;
    let _ = window.set_focus();
    Ok(())
}

#[tauri::command(async)]
async fn open_deep_progress_window(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("deep-progress") {
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(
        &app,
        "deep-progress",
        WebviewUrl::App("deep-progress.html".into()),
    )
    .title("Devatar — глубина")
    .inner_size(620.0, 520.0)
    .min_inner_size(420.0, 300.0)
    .decorations(false)
    .transparent(true)
    .center()
    .build()
    .map_err(|err| format!("cannot create deep progress window: {err}"))?;
    let _ = window.set_focus();
    Ok(())
}

/// Live deep progress is the creature-maintained markdown tail, never ATIF:
/// ATIF is an execution transcript, progress.md is the honest in-session
/// narrative the owner can actually watch.
#[tauri::command(async)]
fn read_deep_progress(state: State<'_, Arc<RuntimeState>>) -> Result<String, String> {
    let path = avatar_core::deep::work_dir(&state.base_dir).join("progress.md");
    let text = std::fs::read_to_string(&path)
        .map_err(|_| "progress.md пока нет — существо ещё не записало ход работы".to_string())?;
    const CAP: usize = 6000;
    if text.len() <= CAP {
        return Ok(text);
    }
    let mut start = text.len() - CAP;
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    Ok(format!("[...начало обрезано домом...]\n{}", &text[start..]))
}

#[tauri::command(async)]
fn list_artifact_files(state: State<'_, Arc<RuntimeState>>) -> Vec<ArtifactMeta> {
    state.mailbox.list_artifacts()
}

#[tauri::command(async)]
fn read_artifact(state: State<'_, Arc<RuntimeState>>, name: String) -> Result<String, String> {
    state
        .mailbox
        .read_artifact(&name)
        .map_err(|err| format!("cannot read artifact: {err}"))
}

#[tauri::command(async)]
fn read_artifact_binary(
    state: State<'_, Arc<RuntimeState>>,
    name: String,
) -> Result<String, String> {
    use base64::Engine;
    let bytes = state
        .mailbox
        .read_artifact_bytes(&name)
        .map_err(|err| format!("cannot read artifact: {err}"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn artifact_path_checked(state: &RuntimeState, name: &str) -> Result<std::path::PathBuf, String> {
    if !state
        .mailbox
        .list_artifacts()
        .iter()
        .any(|a| a.name == name)
    {
        return Err("no such artifact".to_string());
    }
    // The showcase may live outside the mailbox (user-configured artifacts_dir)
    // — path("artifacts") would point Explorer at an empty default folder.
    Ok(state.mailbox.artifacts_dir().join(name))
}

#[tauri::command]
fn delete_artifact(state: State<'_, Arc<RuntimeState>>, name: String) -> Result<(), String> {
    artifact_path_checked(&state, &name)?;
    state
        .mailbox
        .delete_artifact(&name)
        .map_err(|err| format!("cannot delete artifact: {err}"))
}

/// Transparent windows on Windows are hidden, never destroyed: destroying
/// them leaves compositor ghosts, and recreating them renders nothing.
/// The close button of every child window routes here.
#[tauri::command]
fn close_child_window(window: tauri::WebviewWindow) -> Result<(), String> {
    window
        .hide()
        .map_err(|err| format!("cannot hide window: {err}"))
}

/// Temporary diagnostics for the chrome-collapse oscillation: the widget
/// reports every expand/collapse/blur/focus with its cause so the real
//  expander can be identified from evidence instead of guessing.
#[tauri::command]
fn ui_debug_log(state: State<'_, Arc<RuntimeState>>, line: String) -> Result<(), String> {
    use std::io::Write;
    // Debug logging is opt-in: without DEVATAR_UI_DEBUG=1 the file is not
    // even touched — an always-on append log in the idle widget was slow
    // disk growth nobody ever read.
    if std::env::var("DEVATAR_UI_DEBUG").ok().as_deref() != Some("1") {
        return Ok(());
    }
    let trimmed: String = line.chars().take(300).collect();
    let path = state.mailbox.path("ui-debug.log");
    // Bounded growth: past 64 KiB the log rolls over to a single .old
    // generation instead of appending forever.
    const CAP: u64 = 64 * 1024;
    if std::fs::metadata(&path)
        .map(|meta| meta.len() >= CAP)
        .unwrap_or(false)
    {
        let old = state.mailbox.path("ui-debug.old.log");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&path, &old);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{} {trimmed}", now_unix());
    }
    Ok(())
}

fn create_settings_window(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("settings") {
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }
    let window =
        WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
            .title("Devatar — настройки")
            .inner_size(640.0, 560.0)
            .min_inner_size(520.0, 420.0)
            .decorations(false)
            .transparent(true)
            .center()
            .build()
            .map_err(|err| format!("cannot create settings window: {err}"))?;
    let _ = window.set_focus();
    Ok(())
}

#[tauri::command]
async fn open_settings_window(app: AppHandle) -> Result<(), String> {
    create_settings_window(&app)
}

#[tauri::command]
fn artifact_full_path(state: State<'_, Arc<RuntimeState>>, name: String) -> Result<String, String> {
    Ok(artifact_path_checked(&state, &name)?
        .to_string_lossy()
        .to_string())
}

#[tauri::command]
fn open_artifact_in_explorer(
    state: State<'_, Arc<RuntimeState>>,
    name: String,
) -> Result<(), String> {
    let path = artifact_path_checked(&state, &name)?;
    std::process::Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn()
        .map_err(|err| format!("cannot open explorer: {err}"))?;
    Ok(())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("only http/https links can be opened".to_string());
    }
    open::that_detached(&url).map_err(|err| format!("cannot open link: {err}"))
}

#[tauri::command(async)]
fn list_models(
    state: State<'_, Arc<RuntimeState>>,
    refresh: Option<bool>,
) -> Result<Vec<ModelInfo>, String> {
    if !refresh.unwrap_or(false)
        && let Some(models) = lock(&state.models_cache)?.clone()
    {
        return Ok(models);
    }
    // Fault isolation: every brain source degrades independently. Embedded
    // models from the config must reach the dropdown even when the Devin CLI
    // is missing, unauthenticated, or errors out — a dead CLI never empties
    // the whole list. Each source is gated by its brain_sources flag.
    let sources = lock(&state.config)
        .map(|config| {
            (
                config.brain_sources.clone(),
                config.lmstudio_url.clone(),
                config.embedded_models.clone(),
            )
        })
        .unwrap_or_default();
    let (flags, lm_url, embedded_entries) = sources;
    let mut models = Vec::new();
    if flags.embedded {
        for entry in &embedded_entries {
            models.push(ModelInfo {
                id: format!("embedded:{}", entry.name),
                label: entry.name.clone(),
                family: "Встроенные".to_string(),
                cost_summary: None,
                cost_label: "free".to_string(),
                is_free: true,
                is_beta: false,
            });
        }
    }
    if flags.devin_cli
        && let Some(cli) = state.cli.as_ref()
    {
        match avatar_devin::list_models(cli) {
            Ok(mut cli_models) => models.append(&mut cli_models),
            Err(err) => tracing::warn!(error = %err, "devin cli model listing failed"),
        }
    }
    if flags.lmstudio {
        let client = LmStudioClient::new(&lm_url);
        if let Ok(local_ids) = client.list_models() {
            for id in local_ids {
                models.push(ModelInfo {
                    id: format!("local:{id}"),
                    label: id.rsplit('/').next().unwrap_or(&id).to_string(),
                    family: "LM Studio".to_string(),
                    cost_summary: None,
                    cost_label: "free".to_string(),
                    is_free: true,
                    is_beta: false,
                });
            }
        }
    }
    *lock(&state.models_cache)? = Some(models.clone());
    Ok(models)
}

#[tauri::command]
fn set_model(state: State<'_, Arc<RuntimeState>>, model: Option<String>) -> Result<(), String> {
    let normalized = match model {
        Some(raw) if !raw.trim().is_empty() => {
            Some(normalize_model_id(Some(raw)).ok_or_else(|| "invalid model id".to_string())?)
        }
        _ => None,
    };
    let mut config = lock(&state.config)?;
    let changed = config.selected_model != normalized;
    config.selected_model = normalized;
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    drop(config);
    if changed && let Ok(mut server) = state.embedded_server.lock() {
        // Another brain must not inherit the crash-loop strikes of the
        // previous one — a model that never ran would stay banned forever.
        server.reset_failures();
    }
    // A freshly chosen embedded brain warms now, not on the first wake —
    // the owner picking a model is the clearest signal it will be used soon.
    warm_servers(state.inner());
    Ok(())
}

#[tauri::command]
fn set_free_will(state: State<'_, Arc<RuntimeState>>, enabled: bool) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    config.free_will_enabled = enabled;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[tauri::command]
fn set_exec_enabled(state: State<'_, Arc<RuntimeState>>, enabled: bool) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    config.exec_enabled = enabled;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[tauri::command]
fn set_show_bridge_enabled(
    state: State<'_, Arc<RuntimeState>>,
    enabled: bool,
) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    config.show_bridge_enabled = enabled;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[tauri::command]
fn set_notifications_enabled(
    state: State<'_, Arc<RuntimeState>>,
    enabled: bool,
) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    config.notifications_enabled = enabled;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[tauri::command]
fn set_mcp_embedded_enabled(
    state: State<'_, Arc<RuntimeState>>,
    enabled: bool,
) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    config.mcp_embedded_enabled = enabled;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

/// Owner-facing validation of one MCP server entry. The settings editor is
/// the only place where a mistyped name can be stopped honestly: a raw name
/// that flattens empty (Cyrillic-only) or overlong never spawns a single
/// tool, and two entries sharing one flattened namespace silently shadow
/// each other's tools at merge time. The viability probe goes through
/// `flat_server_tool` itself so the 48-char grammar budget stays owned by
/// mcp.rs rather than being re-encoded here.
fn validate_mcp_server_entry(
    replacing: Option<&str>,
    name: &str,
    command: &str,
    args: &[String],
    enabled: bool,
    tool_allowlist: &[String],
    existing: &[avatar_core::config::McpServerEntry],
) -> Result<avatar_core::config::McpServerEntry, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("имя сервера пустое".to_string());
    }
    let Some(flat) = avatar_local::mcp::flat_server_name(name) else {
        return Err(format!(
            "имя «{name}» не даёт ни одной латинской буквы или цифры — в grammar такой сервер схлопнется в пустой префикс"
        ));
    };
    if avatar_local::mcp::flat_server_tool(name, "x").is_none() {
        return Err(format!(
            "имя «{name}» слишком длинное: нормализованное «{flat}» не оставляет места именам инструментов в бюджете 48 символов grammar"
        ));
    }
    let command = command.trim();
    if command.is_empty() {
        return Err("команда сервера пустая".to_string());
    }
    for sibling in existing {
        if Some(sibling.name.as_str()) == replacing {
            continue;
        }
        if avatar_local::mcp::flat_server_name(&sibling.name).as_deref() == Some(flat.as_str()) {
            return Err(format!(
                "имя «{name}» делит namespace с «{}» — инструменты одного сервера затеняли бы другой",
                sibling.name
            ));
        }
    }
    let clean_list = |items: &[String]| -> Vec<String> {
        items
            .iter()
            .map(|item| item.trim())
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect()
    };
    Ok(avatar_core::config::McpServerEntry {
        name: name.to_string(),
        command: command.to_string(),
        args: clean_list(args),
        enabled,
        tool_allowlist: clean_list(tool_allowlist),
    })
}

#[tauri::command]
fn upsert_mcp_server(
    state: State<'_, Arc<RuntimeState>>,
    original_name: Option<String>,
    name: String,
    command: String,
    args: Vec<String>,
    enabled: bool,
    tool_allowlist: Vec<String>,
) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    let entry = validate_mcp_server_entry(
        original_name.as_deref(),
        &name,
        &command,
        &args,
        enabled,
        &tool_allowlist,
        &config.mcp_servers,
    )?;
    match original_name.as_deref() {
        Some(original) => {
            let position = config
                .mcp_servers
                .iter()
                .position(|server| server.name == original)
                .ok_or_else(|| {
                    format!("сервер «{original}» не найден — конфиг мог измениться внешне")
                })?;
            config.mcp_servers[position] = entry;
        }
        None => config.mcp_servers.push(entry),
    }
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[tauri::command]
fn remove_mcp_server(state: State<'_, Arc<RuntimeState>>, name: String) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    let before = config.mcp_servers.len();
    config.mcp_servers.retain(|server| server.name != name);
    if config.mcp_servers.len() == before {
        return Err(format!("сервер «{name}» не найден"));
    }
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

/// Comparison key for a project root: Windows paths are case-insensitive
/// and owners type slashes both ways, so dedupe compares the lowered,
/// separator-normalized spelling — while the config keeps the owner's
/// original spelling for display.
fn project_root_key(path: &str) -> String {
    path.trim()
        .trim_end_matches(['/', '\\'])
        .replace('/', "\\")
        .to_lowercase()
}

fn validate_project_root(path: &str, existing: &[String]) -> Result<String, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("путь корня пуст".to_string());
    }
    let key = project_root_key(trimmed);
    if existing.iter().any(|root| project_root_key(root) == key) {
        return Err(format!("корень «{trimmed}» уже в списке"));
    }
    let candidate = std::path::Path::new(trimmed);
    if !candidate.exists() {
        return Err(format!("путь «{trimmed}» не существует"));
    }
    if !candidate.is_dir() {
        return Err(format!(
            "«{trimmed}» — файл, а корень проекта должен быть папкой"
        ));
    }
    Ok(trimmed.to_string())
}

#[tauri::command]
fn add_project_root(state: State<'_, Arc<RuntimeState>>, path: String) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    let clean = validate_project_root(&path, &config.project_roots)?;
    config.project_roots.push(clean);
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[tauri::command]
fn remove_project_root(state: State<'_, Arc<RuntimeState>>, path: String) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    let key = project_root_key(&path);
    let before = config.project_roots.len();
    config
        .project_roots
        .retain(|root| project_root_key(root) != key);
    if config.project_roots.len() == before {
        return Err(format!("корень «{}» не найден", path.trim()));
    }
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[tauri::command]
fn pick_project_root() -> Option<String> {
    rfd::FileDialog::new()
        .set_title("Корень проекта — что глубина может читать")
        .pick_folder()
        .map(|path| path.to_string_lossy().to_string())
}

#[tauri::command]
fn set_brain_source(
    state: State<'_, Arc<RuntimeState>>,
    source: String,
    enabled: bool,
) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    match source.as_str() {
        "devin_cli" => config.brain_sources.devin_cli = enabled,
        "lmstudio" => config.brain_sources.lmstudio = enabled,
        "embedded" => config.brain_sources.embedded = enabled,
        _ => return Err(format!("unknown brain source: {source}")),
    }
    // The models cache is source-dependent — a flag change must invalidate it.
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    drop(config);
    if let Ok(mut cache) = lock(&state.models_cache) {
        *cache = None;
    }
    Ok(())
}

#[tauri::command]
fn set_lmstudio_url(state: State<'_, Arc<RuntimeState>>, url: String) -> Result<(), String> {
    let trimmed = url.trim().trim_end_matches('/').to_string();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("адрес должен начинаться с http:// или https://".to_string());
    }
    let mut config = lock(&state.config)?;
    config.lmstudio_url = trimmed;
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    if let Ok(mut cache) = lock(&state.models_cache) {
        *cache = None;
    }
    Ok(())
}

#[tauri::command(async)]
fn pick_embedded_model(state: State<'_, Arc<RuntimeState>>) -> Result<Option<String>, String> {
    let picked = rfd::FileDialog::new()
        .add_filter("GGUF model", &["gguf"])
        .set_title("Выбери файл модели GGUF")
        .pick_file();
    let Some(path) = picked else {
        return Ok(None);
    };
    let is_gguf = path
        .extension()
        .map(|ext| ext.eq_ignore_ascii_case("gguf"))
        .unwrap_or(false);
    if !is_gguf {
        return Err("выбран не .gguf файл".to_string());
    }
    let stem = sanitize_model_stem(
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("model"),
    );
    if stem.is_empty() {
        return Err("нечитаемое имя файла".to_string());
    }
    let mut config = lock(&state.config)?;
    let taken: HashSet<String> = config
        .embedded_models
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    let final_name = unique_model_name(&stem, &taken);
    config.embedded_models.push(EmbeddedModelEntry {
        name: final_name.clone(),
        path: path.to_string_lossy().to_string(),
    });
    config.selected_model = Some(format!("embedded:{final_name}"));
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    *lock(&state.models_cache)? = None;
    Ok(Some(format!("embedded:{final_name}")))
}

/// Backend preference is the 4-state string auto/cuda/vulkan/cpu — cpu means
/// "GPU off", auto resolves cuda (when downloaded and driver-capable) then
/// vulkan then cpu. Changing it restarts the embedded server so the next
/// wake runs on the new backend.
#[tauri::command]
fn set_gpu_backend(state: State<'_, Arc<RuntimeState>>, value: String) -> Result<(), String> {
    let trimmed = value.trim().to_string();
    if !validate_gpu_backend(&trimmed) {
        return Err(format!("неизвестный бэкенд: {trimmed}"));
    }
    let mut config = lock(&state.config)?;
    if config.gpu_backend == trimmed {
        return Ok(());
    }
    config.gpu_backend = trimmed;
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    drop(config);
    let mut server = state
        .embedded_server
        .lock()
        .map_err(|_| "embedded server lock poisoned".to_string())?;
    server.stop();
    // New backend, clean slate: the crash-loop guard must not carry strikes
    // the old backend earned onto a runtime that never ran yet.
    server.reset_failures();
    Ok(())
}

/// Download manager: every megaplan download (llama runtimes, cudart, models)
/// runs on its own thread through the avatar-core download pipeline, reports
/// progress as `download-progress` Tauri events, and is cancellable through
/// its entry's atomic flag. The entry map doubles as the resync source when
/// the settings window reopens mid-download.
fn spawn_download<F>(
    app: AppHandle,
    state: &Arc<RuntimeState>,
    id: &str,
    label: &str,
    work: F,
) -> Result<(), String>
where
    F: FnOnce(&AtomicBool, &mut dyn FnMut(DownloadProgress)) -> std::io::Result<()>
        + Send
        + 'static,
{
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut downloads = lock(&state.downloads)?;
        if matches!(
            downloads.get(id).map(|entry| entry.snap.state.as_str()),
            Some("running")
        ) {
            return Err(format!("загрузка уже идёт: {label}"));
        }
        downloads.insert(
            id.to_string(),
            DownloadEntry {
                cancel: cancel.clone(),
                snap: DownloadSnapshot {
                    id: id.to_string(),
                    label: label.to_string(),
                    state: "running".to_string(),
                    stage: "downloading".to_string(),
                    bytes: 0,
                    total: None,
                    percent: None,
                    speed_mb_s: 0.0,
                    error: None,
                },
            },
        );
    }
    let thread_state = state.clone();
    let thread_app = app.clone();
    let thread_id = id.to_string();
    std::thread::spawn(move || {
        let cancel_ref: &AtomicBool = &cancel;
        let mut progress_fn = |progress: DownloadProgress| {
            if let Ok(mut downloads) = thread_state.downloads.lock()
                && let Some(entry) = downloads.get_mut(&thread_id)
            {
                entry.snap.stage = match progress.stage {
                    DownloadStage::Downloading => "downloading",
                    DownloadStage::Verifying => "verifying",
                    DownloadStage::Extracting => "extracting",
                    DownloadStage::Complete => "complete",
                }
                .to_string();
                if progress.bytes > 0 {
                    entry.snap.bytes = progress.bytes;
                }
                if progress.total.is_some() {
                    entry.snap.total = progress.total;
                }
                entry.snap.percent = progress.percent();
                entry.snap.speed_mb_s = progress.speed_mb_s;
                let _ = thread_app.emit("download-progress", &entry.snap);
            }
        };
        let result = work(cancel_ref, &mut progress_fn);
        if let Ok(mut downloads) = thread_state.downloads.lock()
            && let Some(entry) = downloads.get_mut(&thread_id)
        {
            match result {
                Ok(()) => {
                    entry.snap.state = "done".to_string();
                    entry.snap.stage = "complete".to_string();
                    entry.snap.percent = Some(100.0);
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {
                    entry.snap.state = "cancelled".to_string();
                }
                Err(err) => {
                    entry.snap.state = "failed".to_string();
                    entry.snap.error = Some(err.to_string());
                }
            }
            let _ = thread_app.emit("download-progress", &entry.snap);
        }
    });
    Ok(())
}

#[tauri::command(async)]
fn list_downloads(state: State<'_, Arc<RuntimeState>>) -> Result<Vec<DownloadSnapshot>, String> {
    let downloads = lock(&state.downloads)?;
    Ok(downloads.values().map(|entry| entry.snap.clone()).collect())
}

#[tauri::command(async)]
fn cancel_download(state: State<'_, Arc<RuntimeState>>, id: String) -> Result<(), String> {
    let downloads = lock(&state.downloads)?;
    let Some(entry) = downloads.get(&id) else {
        return Err(format!("нет активной загрузки: {id}"));
    };
    entry.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct GpuCaps {
    gpu_name: Option<String>,
    cuda_version: Option<String>,
    vulkan: bool,
    cuda_ok: bool,
}

#[tauri::command(async)]
fn detect_gpu_capabilities() -> GpuCaps {
    // nvidia-smi cold-start costs seconds (NVML driver init) and the result
    // cannot change while the app runs — probe once, serve from cache after.
    static CACHE: Mutex<Option<GpuCaps>> = Mutex::new(None);
    if let Some(cached) = CACHE.lock().unwrap().as_ref() {
        return cached.clone();
    }
    let info = detect_gpu_info();
    let cuda_ok = info.cuda_version.as_deref().is_some_and(|version| {
        avatar_local::server::cuda_version_at_least(
            version,
            avatar_local::server::CUDA_REQUIRED_MAJOR,
            avatar_local::server::CUDA_REQUIRED_MINOR,
        )
    });
    let caps = GpuCaps {
        gpu_name: info.gpu_name,
        cuda_version: info.cuda_version,
        vulkan: info.vulkan,
        cuda_ok,
    };
    *CACHE.lock().unwrap() = Some(caps.clone());
    caps
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackendStatus {
    backend: String,
    installed: bool,
    download_size_mb: u64,
}

fn backend_size_mb(backend: Backend) -> u64 {
    // Sizes of the pinned b12577 artifacts, for honest UI labels.
    match backend {
        Backend::Cpu => 24,
        Backend::Vulkan => 37,
        Backend::Cuda => 341 + 373,
    }
}

// ---------- phase D: image settings (sd.cpp runtime + model) ----------

use avatar_local::draw::{SD_MODEL_FILE, SD_MODEL_URL, SdBackend};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SdBackendStatus {
    backend: String,
    installed: bool,
    download_size_mb: u64,
    recommended: bool,
}

#[tauri::command(async)]
fn sd_runtime_status(_state: State<'_, Arc<RuntimeState>>) -> Vec<SdBackendStatus> {
    let installed = avatar_local::draw::installed_backends();
    let vulkan_installed = installed.contains(&SdBackend::Vulkan);
    SdBackend::all()
        .iter()
        .map(|backend| SdBackendStatus {
            backend: backend.name().to_string(),
            installed: installed.contains(backend),
            download_size_mb: backend.download_size_mb(),
            // Vulkan covers NVIDIA at 31 MiB; cuda is a ~950 MiB optional heavyweight.
            recommended: matches!(backend, SdBackend::Vulkan) && !vulkan_installed,
        })
        .collect()
}

#[tauri::command(async)]
fn start_sd_runtime_download(
    app: AppHandle,
    state: State<'_, Arc<RuntimeState>>,
    backend: String,
) -> Result<(), String> {
    let backend = match backend.as_str() {
        "cpu" => SdBackend::Cpu,
        "vulkan" => SdBackend::Vulkan,
        "cuda" => SdBackend::Cuda,
        other => return Err(format!("неизвестный sd-бэкенд: {other}")),
    };
    if avatar_local::draw::installed_backends().contains(&backend) {
        return Err(format!("sd-бэкенд {} уже установлен", backend.name()));
    }
    let base = state.base_dir.clone();
    let label = format!("sd.cpp {}", backend.name());
    spawn_download(
        app,
        &state,
        &format!("sd-runtime-{}", backend.name()),
        &label,
        move |cancel, progress| {
            avatar_local::draw::ensure_sd_runtime_progress(
                &base,
                backend,
                DownloadOptions {
                    expected_sha256: None,
                    cancel: Some(cancel),
                },
                progress,
            )
            .map(|_| ())
        },
    )
}

#[tauri::command(async)]
fn start_sd_model_download(
    app: AppHandle,
    state: State<'_, Arc<RuntimeState>>,
) -> Result<(), String> {
    let models_dir = {
        let config = lock(&state.config)?;
        models_root(&config, &state.base_dir)
    };
    let dest = models_dir.join(SD_MODEL_FILE);
    if dest.exists() {
        return Err("модель уже скачана".to_string());
    }
    // The library scan is deeper than the pinned destination: the same gguf
    // may already sit in a publisher-style subfolder (LM Studio layout), and
    // downloading a second 1.5 GB copy over it is pure waste. Adopt instead.
    if let Some(existing) = avatar_core::models::scan_gguf_tree(&models_dir)
        .into_iter()
        .find(|model| model.file_name == SD_MODEL_FILE)
    {
        let mut config = lock(&state.config)?;
        config.sd_model_path = Some(existing.path);
        save_config(&config_path(), &config).map_err(|err| err.to_string())?;
        return Err(
            "такая модель уже есть в библиотеке — она выбрана активной, скачивание не нужно"
                .to_string(),
        );
    }
    let thread_state = state.inner().clone();
    spawn_download(
        app,
        &state,
        "sd-model",
        "SD1.5 Q4_0",
        move |cancel, progress| {
            download_with_progress(
                SD_MODEL_URL,
                &dest,
                DownloadOptions {
                    expected_sha256: None,
                    cancel: Some(cancel),
                },
                progress,
            )?;
            // Downloaded model becomes the configured one — the draw path resolves
            // config sd_model_path first.
            if let Ok(mut config) = thread_state.config.lock() {
                config.sd_model_path = Some(dest.to_string_lossy().to_string());
                let _ = save_config(&config_path(), &config);
            }
            Ok(())
        },
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SdImageSettings {
    enabled: bool,
    use_gpu: bool,
    model_path: Option<String>,
    model_exists: bool,
}

#[tauri::command(async)]
fn sd_image_settings(state: State<'_, Arc<RuntimeState>>) -> Result<SdImageSettings, String> {
    let config = lock(&state.config)?;
    let resolved = Some(avatar_local::draw::resolve_model_path(
        &avatar_local::draw::DrawSettings {
            enabled: config.image_gen_enabled,
            use_gpu: config.sd_use_gpu,
            model_path: config.sd_model_path.clone(),
            image_size: config.sd_image_size.clone(),
        },
    ));
    let exists = resolved
        .as_deref()
        .map(|p| std::path::Path::new(p).exists())
        .unwrap_or(false);
    Ok(SdImageSettings {
        enabled: config.image_gen_enabled,
        use_gpu: config.sd_use_gpu,
        model_path: resolved,
        model_exists: exists,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SdModelChoice {
    path: String,
    file_name: String,
    size_mb: u64,
    active: bool,
}

/// Filename heuristic telling diffusion ggufs apart from the LLM ggufs they
/// share the library folder with — gguf metadata parsing would be exact but
/// the namespaced filenames of diffusion models are a strong enough signal.
fn looks_like_diffusion_gguf(file_name: &str) -> bool {
    let lower = file_name.to_lowercase();
    lower.contains("stable-diffusion")
        || lower.contains("diffus")
        || lower.contains("sdxl")
        || lower.contains("flux")
        || lower.starts_with("sd1")
        || lower.starts_with("sd2")
        || lower.starts_with("sd3")
        || lower.starts_with("sd-")
}

#[tauri::command(async)]
fn scan_sd_models(state: State<'_, Arc<RuntimeState>>) -> Result<Vec<SdModelChoice>, String> {
    let (root, resolved) = {
        let config = lock(&state.config)?;
        let root = models_root(&config, &state.base_dir);
        let resolved = avatar_local::draw::resolve_model_path(&avatar_local::draw::DrawSettings {
            enabled: config.image_gen_enabled,
            use_gpu: config.sd_use_gpu,
            model_path: config.sd_model_path.clone(),
            image_size: config.sd_image_size.clone(),
        });
        (root, resolved)
    };
    let canonical_resolved = std::fs::canonicalize(&resolved)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| resolved.clone());
    let mut out: Vec<SdModelChoice> = avatar_core::models::scan_gguf_tree(&root)
        .into_iter()
        .filter(|model| looks_like_diffusion_gguf(&model.file_name))
        .map(|model| {
            let canonical = std::fs::canonicalize(&model.path)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| model.path.clone());
            SdModelChoice {
                active: canonical == canonical_resolved,
                file_name: model.file_name,
                size_mb: model.size_bytes / 1_048_576,
                path: model.path,
            }
        })
        .collect();
    // An active model living outside the scan root still shows in the list —
    // otherwise the owner sees foreign rows and not the one actually in use.
    if !out.iter().any(|choice| choice.active) && std::path::Path::new(&resolved).is_file() {
        let file_name = std::path::Path::new(&resolved)
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| resolved.clone());
        let size_mb = std::fs::metadata(&resolved)
            .map(|meta| meta.len() / 1_048_576)
            .unwrap_or(0);
        out.insert(
            0,
            SdModelChoice {
                path: resolved,
                file_name,
                size_mb,
                active: true,
            },
        );
    }
    Ok(out)
}

#[tauri::command]
fn set_image_gen_enabled(state: State<'_, Arc<RuntimeState>>, enabled: bool) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    let changed = config.image_gen_enabled != enabled;
    config.image_gen_enabled = enabled;
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    // Disabled diffusion has no business holding VRAM; re-enabled diffusion
    // restarts lazily on the next draw anyway.
    if changed {
        avatar_local::draw::kill_sd_server();
    }
    Ok(())
}

#[tauri::command]
fn set_sd_use_gpu(state: State<'_, Arc<RuntimeState>>, use_gpu: bool) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    let changed = config.sd_use_gpu != use_gpu;
    config.sd_use_gpu = use_gpu;
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    // The running server was built for the old switch — drop it now instead
    // of letting the config-key restart wait for the next draw while the
    // wrong-backend server keeps the memory.
    if changed {
        avatar_local::draw::kill_sd_server();
    }
    Ok(())
}

#[tauri::command]
fn set_sd_model_path(state: State<'_, Arc<RuntimeState>>, path: String) -> Result<(), String> {
    let trimmed = path.trim().to_string();
    let mut config = lock(&state.config)?;
    let old = config.sd_model_path.clone();
    if trimmed.is_empty() {
        config.sd_model_path = None;
    } else {
        if !std::path::Path::new(&trimmed).is_file() {
            return Err("файл не существует".to_string());
        }
        config.sd_model_path = Some(trimmed);
    }
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    if config.sd_model_path != old {
        avatar_local::draw::kill_sd_server();
    }
    Ok(())
}

#[tauri::command(async)]
fn runtime_status(state: State<'_, Arc<RuntimeState>>) -> Vec<BackendStatus> {
    Backend::all()
        .iter()
        .map(|backend| BackendStatus {
            backend: backend.dir_name().to_string(),
            installed: server_exe(&state.base_dir, *backend).exists(),
            download_size_mb: backend_size_mb(*backend),
        })
        .collect()
}

#[tauri::command(async)]
fn start_runtime_download(
    app: AppHandle,
    state: State<'_, Arc<RuntimeState>>,
    backend: String,
) -> Result<(), String> {
    let Some(backend) = Backend::from_name(&backend) else {
        return Err(format!("неизвестный бэкенд: {backend}"));
    };
    if server_exe(&state.base_dir, backend).exists() {
        return Err(format!("бэкенд {} уже установлен", backend.dir_name()));
    }
    let runtime_base = state.base_dir.clone();
    let label = format!("llama.cpp {}", backend.dir_name());
    spawn_download(
        app,
        &state,
        &format!("runtime-{}", backend.dir_name()),
        &label,
        move |cancel, progress| {
            ensure_runtime_progress(
                &runtime_base,
                backend,
                DownloadOptions {
                    expected_sha256: None,
                    cancel: Some(cancel),
                },
                progress,
            )
            .map(|_| ())
        },
    )
}

fn models_root(config: &AppConfig, base: &std::path::Path) -> PathBuf {
    config
        .models_dir
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| base.join("models"))
}

#[tauri::command(async)]
fn start_embedded_model_download(
    app: AppHandle,
    state: State<'_, Arc<RuntimeState>>,
    key: String,
) -> Result<String, String> {
    let Some(spec) = spec_by_key(&key) else {
        return Err(format!("неизвестная embedded-модель: {key}"));
    };
    let (models_dir, library_paths) = {
        let config = lock(&state.config)?;
        let paths = config
            .embedded_models
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>();
        (models_root(&config, &state.base_dir), paths)
    };
    if let Some(existing) = verified_catalog_copy(spec, &models_dir, &library_paths) {
        register_downloaded_model(&state, &existing).map_err(|err| err.to_string())?;
        return Ok("adopted".to_string());
    }
    let dest = models_dir.join(spec.file_name);
    let thread_state = state.inner().clone();
    let dest_in_work = dest.clone();
    spawn_download(
        app,
        &state,
        spec.key,
        spec.label,
        move |cancel, progress| {
            if let Some(parent) = dest_in_work.parent() {
                std::fs::create_dir_all(parent)?;
            }
            download_with_progress(
                spec.url,
                &dest_in_work,
                DownloadOptions {
                    expected_sha256: Some(spec.sha256),
                    cancel: Some(cancel),
                },
                progress,
            )?;
            register_downloaded_model(&thread_state, &dest_in_work)?;
            Ok(())
        },
    )?;
    Ok("started".to_string())
}

/// A freshly downloaded model joins the embedded library under a unique name;
/// when nothing is selected yet it becomes the active brain right away — the
/// first-run flow must not leave the user with a model that nothing uses.
fn register_downloaded_model(
    state: &Arc<RuntimeState>,
    path: &std::path::Path,
) -> std::io::Result<()> {
    let mut config = state
        .config
        .lock()
        .map_err(|_| std::io::Error::other("config lock poisoned"))?;
    let path_str = path.to_string_lossy().to_string();
    if config
        .embedded_models
        .iter()
        .any(|entry| avatar_core::models::same_path(std::path::Path::new(&entry.path), path))
    {
        return Ok(());
    }
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("model");
    let taken: HashSet<String> = config
        .embedded_models
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    let name = unique_model_name(&sanitize_model_stem(stem), &taken);
    config.embedded_models.push(EmbeddedModelEntry {
        name: name.clone(),
        path: path_str,
    });
    if config.selected_model.is_none() {
        config.selected_model = Some(format!("embedded:{name}"));
    }
    save_config(&config_path(), &config)?;
    drop(config);
    if let Ok(mut cache) = state.models_cache.lock() {
        *cache = None;
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EmbeddedModelStatus {
    key: String,
    label: String,
    file_name: String,
    homepage: String,
    description: String,
    size_mb: u64,
    downloaded: bool,
    in_library: bool,
    active: bool,
    model_id: Option<String>,
    path: Option<String>,
}

fn embedded_model_status(
    config: &AppConfig,
    base_dir: &std::path::Path,
    spec: &EmbeddedModelSpec,
) -> EmbeddedModelStatus {
    let models_dir = models_root(config, base_dir);
    let library_paths = config
        .embedded_models
        .iter()
        .map(|entry| entry.path.clone())
        .collect::<Vec<_>>();
    let present = sized_catalog_copy(spec, &models_dir, &library_paths);
    // The UI probe is deliberately size-based: hashing a 4 GiB E4B on every
    // settings refresh would stall the window for seconds. Adoption and
    // download completion remain SHA256-verified before registration.
    let mut first_match = None;
    let mut active_match = None;
    for entry in &config.embedded_models {
        let path = std::path::Path::new(&entry.path);
        if !(is_catalog_file_name(path, spec) && path_has_expected_size(path, spec)) {
            continue;
        }
        if first_match.is_none() {
            first_match = Some(entry);
        }
        let selected_name = config
            .selected_model
            .as_deref()
            .and_then(|selected| selected.strip_prefix("embedded:"));
        if selected_name == Some(entry.name.as_str()) {
            active_match = Some(entry);
        }
    }
    let entry = active_match.or(first_match);
    let model_id = entry.map(|entry| format!("embedded:{}", entry.name));
    let active = active_match.is_some();
    EmbeddedModelStatus {
        key: spec.key.to_string(),
        label: spec.label.to_string(),
        file_name: spec.file_name.to_string(),
        homepage: spec.homepage.to_string(),
        description: spec.description.to_string(),
        size_mb: spec.size_mb(),
        downloaded: present.is_some(),
        in_library: entry.is_some(),
        active,
        model_id,
        path: present.map(|path| path.to_string_lossy().to_string()),
    }
}

#[tauri::command(async)]
fn embedded_model_statuses(
    state: State<'_, Arc<RuntimeState>>,
) -> Result<Vec<EmbeddedModelStatus>, String> {
    let config = lock(&state.config)?;
    Ok(EMBEDDED_MODEL_CATALOG
        .iter()
        .map(|spec| embedded_model_status(&config, &state.base_dir, spec))
        .collect())
}

/// Generic folder picker — the caller decides what the path means.
#[tauri::command(async)]
fn pick_folder(title: String) -> Result<Option<String>, String> {
    let picked = rfd::FileDialog::new().set_title(&title).pick_folder();
    Ok(picked.map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command(async)]
fn pick_models_dir(state: State<'_, Arc<RuntimeState>>) -> Result<Option<String>, String> {
    let picked = rfd::FileDialog::new()
        .set_title("Выбери папку библиотеки моделей")
        .pick_folder();
    let Some(path) = picked else {
        return Ok(None);
    };
    let path_str = path.to_string_lossy().to_string();
    let mut config = lock(&state.config)?;
    config.models_dir = Some(path_str.clone());
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    Ok(Some(path_str))
}

#[tauri::command]
fn set_models_dir(state: State<'_, Arc<RuntimeState>>, path: String) -> Result<(), String> {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() {
        let mut config = lock(&state.config)?;
        config.models_dir = None;
        return save_config(&config_path(), &config).map_err(|err| err.to_string());
    }
    if !std::path::Path::new(&trimmed).is_dir() {
        return Err("папка не существует".to_string());
    }
    let mut config = lock(&state.config)?;
    config.models_dir = Some(trimmed);
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScannedEntry {
    path: String,
    file_name: String,
    size_mb: u64,
    already_added: bool,
}

#[tauri::command(async)]
fn scan_models_dir(state: State<'_, Arc<RuntimeState>>) -> Result<Vec<ScannedEntry>, String> {
    let config = lock(&state.config)?;
    let Some(dir) = config.models_dir.clone() else {
        return Err("папка моделей не настроена".to_string());
    };
    let existing: Vec<String> = config
        .embedded_models
        .iter()
        .map(|entry| entry.path.clone())
        .collect();
    drop(config);
    let found = scan_gguf_tree(std::path::Path::new(&dir));
    Ok(found
        .into_iter()
        .map(|model| ScannedEntry {
            already_added: existing.iter().any(|known| {
                avatar_core::models::same_path(
                    std::path::Path::new(known),
                    std::path::Path::new(&model.path),
                )
            }),
            size_mb: model.size_bytes / 1_048_576,
            file_name: model.file_name,
            path: model.path,
        })
        .collect())
}

#[tauri::command(async)]
fn add_embedded_models(
    state: State<'_, Arc<RuntimeState>>,
    paths: Vec<String>,
) -> Result<Vec<String>, String> {
    let mut config = lock(&state.config)?;
    let mut added = Vec::new();
    for raw in &paths {
        let path = std::path::Path::new(raw);
        if !path.is_file() {
            return Err(format!("файл не найден: {raw}"));
        }
        let is_gguf = path
            .extension()
            .map(|ext| ext.eq_ignore_ascii_case("gguf"))
            .unwrap_or(false);
        if !is_gguf {
            return Err(format!("не .gguf файл: {raw}"));
        }
    }
    for raw in &paths {
        if config.embedded_models.iter().any(|entry| {
            avatar_core::models::same_path(
                std::path::Path::new(&entry.path),
                std::path::Path::new(raw),
            )
        }) {
            continue;
        }
        let stem = std::path::Path::new(raw)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("model");
        let taken: HashSet<String> = config
            .embedded_models
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        let name = unique_model_name(&sanitize_model_stem(stem), &taken);
        if name.is_empty() {
            return Err("нечитаемое имя файла".to_string());
        }
        config.embedded_models.push(EmbeddedModelEntry {
            name: name.clone(),
            path: raw.clone(),
        });
        added.push(name);
    }
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    drop(config);
    if let Ok(mut cache) = state.models_cache.lock() {
        *cache = None;
    }
    Ok(added)
}

/// FNV-1a over bytes — cheap, deterministic, and unlike the old byte-sum it
/// actually notices reordered or swapped content (sum(x+y) == sum(y+x) was a
/// real collision class for skin edits that move blocks around).
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Cheap filesystem-level fingerprint of everything the appearance payload
/// is built from: current skin files, the per-mode svg variants, and the
/// versions directory itself (its mtime moves on snapshot rotation and on
/// revert). When this key stands, re-reading file contents is wasted IO.
fn appearance_stat_key(base_dir: &std::path::Path) -> u64 {
    let current = base_dir.join("appearance").join("current");
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut feed = |path: &std::path::Path, name: &str| {
        if let Ok(meta) = std::fs::metadata(path) {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_micros() as u64)
                .unwrap_or(0);
            let line = format!("{name}:{}:{mtime};", meta.len());
            for byte in line.as_bytes() {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
        }
    };
    feed(&current.join("creature.css"), "creature.css");
    feed(&current.join("creature.svg"), "creature.svg");
    feed(&current.join("skin.json"), "skin.json");
    if let Ok(read) = std::fs::read_dir(current.join("mode_svgs")) {
        let mut names: Vec<String> = read
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        for name in names {
            feed(
                &current.join("mode_svgs").join(&name),
                &format!("mode:{name}"),
            );
        }
    }
    feed(&base_dir.join("appearance").join("versions"), "versions/");
    hash
}

fn refresh_appearance(state: &Arc<RuntimeState>) -> AppearancePayload {
    let stat_key = appearance_stat_key(&state.base_dir);
    if let Ok(cache) = state.appearance_cache.lock()
        && let Some((key, ref payload)) = *cache
        && key == stat_key
    {
        return payload.clone();
    }
    let (payload, raw) = appearance::load_appearance(&state.base_dir);
    if payload.source == "current" {
        let sig_input = format!(
            "{}|{}",
            raw.as_ref()
                .and_then(|pair| pair.0.clone())
                .unwrap_or_default(),
            raw.as_ref()
                .and_then(|pair| pair.1.clone())
                .unwrap_or_default()
        );
        let sig = format!("{:x}", fnv1a64(sig_input.as_bytes()));
        if let Ok(mut last) = state.last_appearance.lock() {
            let previous = last.clone();
            match previous {
                Some((ref old_sig, ref old_css, ref old_svg)) if *old_sig != sig => {
                    appearance::snapshot_version(&state.base_dir, now_unix(), old_css, old_svg);
                    let new_pair = raw.map(|(css, svg)| (sig.clone(), css, svg));
                    *last = new_pair;
                }
                None => {
                    *last = raw.map(|(css, svg)| (sig.clone(), css, svg));
                }
                _ => {}
            }
        }
    }
    if let Ok(mut cache) = state.appearance_cache.lock() {
        *cache = Some((stat_key, payload.clone()));
    }
    payload
}

#[tauri::command(async)]
fn set_pet_name(
    app: AppHandle,
    state: State<'_, Arc<RuntimeState>>,
    name: String,
) -> Result<(), String> {
    let clean = name.trim().chars().take(40).collect::<String>();
    {
        let mut config = lock(&state.config)?;
        config.pet_name = clean.clone();
        save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    }
    let display = if clean.is_empty() {
        "Devatar".to_string()
    } else {
        clean
    };
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some(&display));
    }
    Ok(())
}

#[tauri::command]
fn set_owner_name(state: State<'_, Arc<RuntimeState>>, name: String) -> Result<(), String> {
    let clean = name.trim().chars().take(40).collect::<String>();
    // The owner word enters the correspondence-log label (`{owner} → devatar:`)
    // which parses on the first colon — a colon inside the word would corrupt
    // every future line, and "devatar" as the owner name would make creature
    // lines parse as owner lines. Both are refused rather than sanitized:
    // the owner should see the constraint, not discover a mangled word.
    if clean.contains(':') || clean.contains('\n') || clean.contains('\r') {
        return Err("обращение не может содержать двоеточие или перевод строки".to_string());
    }
    if clean.eq_ignore_ascii_case("devatar") {
        return Err("это имя нельзя — оно совпадает с подписью существа в переписке".to_string());
    }
    let mut config = lock(&state.config)?;
    config.owner_name = clean;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[tauri::command]
fn set_language(state: State<'_, Arc<RuntimeState>>, language: String) -> Result<(), String> {
    if !avatar_core::config::validate_language(&language) {
        return Err(format!("unsupported language: {language}"));
    }
    let mut config = lock(&state.config)?;
    config.language = language;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

/// Brain restart — a true rebirth of the free-will mind: the creature's
/// memory moves into a timestamped archive and the next wake starts with
/// zero memory: no journal, no curated notes, no interests — a new cycle of
/// existence. The servers keep running: a warm mind serves the reborn
/// creature in seconds, and VRAM is the owner's explicit choice of brain,
/// not a side effect to manage here. The archive keeps the old life
/// reversible, matching how the project treats appearances and artifacts.
/// Incoming mail (to_devin.txt) is NOT touched: unread letters are the
/// owner's channel, not the creature's memory.
#[tauri::command(async)]
fn restart_brain(state: State<'_, Arc<RuntimeState>>) -> Result<String, String> {
    // Archiving memory mid-wake would tear the ground under a running brain:
    // it holds paths into memory/ and writes its finale when we no longer
    // expect it. Better to refuse honestly than corrupt both copies.
    if lock_active(&state.mailbox) || state.local_wake_running.load(Ordering::SeqCst) {
        return Err(
            "питомец сейчас бодрствует — дождись конца пробуждения и повтори перерождение"
                .to_string(),
        );
    }
    let archive = state.mailbox.path("rebirths").join(now_unix().to_string());
    std::fs::create_dir_all(&archive).map_err(|err| err.to_string())?;
    let mut moved = Vec::new();
    for name in [
        "memory",
        "journal.md",
        "log.txt",
        "from_devin.txt",
        "status.txt",
        "wake_policy.txt",
        "random_wake.txt",
        "random_trigger",
        // ses29: перерождение — рождение и для растения. Сад с его монотонным
        // ростом архивируется вместе с памятью; планировщик посадит новый
        // росток ближайшим сердцебиением. Витрина НЕ трогается: труды — это
        // полка хозяина, а не память разума, и плоды нового растения честно
        // считаются от неё с первой минуты.
        "garden_state.json",
        "garden_metrics.txt",
        "garden.svg",
        "plant.svg",
        "garden_action.txt",
        "garden_action.processing",
        "garden_action_result.txt",
    ] {
        let source = state.mailbox.path(name);
        if source.exists() && std::fs::rename(&source, archive.join(name)).is_ok() {
            moved.push(name);
        }
    }
    // Сам сброс растения выполняет планировщик, а не эта команда: сад
    // шагает на всегда-живом сердцебиении, и прямая перезапись состояния
    // отсюда проигрывала бы гонку с тиком, который прочитал старый сад
    // за миг до архивации. Consume-once маркер — тот же контракт, что
    // у garden_action: планировщик один владеет записью garden_state.json.
    let _ = avatar_core::atomic::write_atomic(&state.mailbox.path("garden_reset"), b"rebirth");
    // Wake outputs live in base_dir/wakes (wake_output_path walks UP from the
    // mailbox) — mailbox.path("wakes") never existed, so rebirths silently
    // skipped archiving them.
    let wakes = state.base_dir.join("wakes");
    if wakes.exists() {
        let _ = std::fs::rename(&wakes, archive.join("wakes"));
    }
    // The reborn creature starts at zero: without this, a cloud brain would
    // RESUME the pre-rebirth session (resume = wakes_launched > 0) and the
    // promised blank slate would quietly continue the old life.
    if let Ok(mut avatar) = state.avatar.lock() {
        *avatar = AvatarState::default();
        if let Err(err) = save_state(&state_path(), &avatar) {
            tracing::warn!(error = %err, "could not reset avatar state on rebirth");
        }
    }
    // A rebirth IS a birth: without this the scheduler would recreate the
    // random timer 3-10 hours out and the reborn creature would sit inert for
    // hours — looking exactly as dead as a cold first run. Unlike the boot
    // wake this one is owner-triggered: the owner just pressed the button and
    // watches for life, so the grace is seconds, not minutes. (The scheduler
    // tick is 20s, so the effective delay is 30-50s.)
    let reborn_due = (now_unix() + 30).to_string();
    let _ = avatar_core::atomic::write_atomic(
        &state.mailbox.path("random_wake.txt"),
        reborn_due.as_bytes(),
    );
    Ok(format!(
        "память архивирована в rebirths ({} единиц) — перерождённый проснётся через ~полминуты",
        moved.len()
    ))
}

#[tauri::command(async)]
fn set_artifacts_dir(
    state: State<'_, Arc<RuntimeState>>,
    path: Option<String>,
) -> Result<(), String> {
    let cleaned = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    {
        let mut config = lock(&state.config)?;
        config.artifacts_dir = cleaned.clone();
        save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    }
    state
        .mailbox
        .set_artifacts_dir(cleaned.map(std::path::PathBuf::from));
    Ok(())
}

#[tauri::command(async)]
fn set_sandbox_dir(
    state: State<'_, Arc<RuntimeState>>,
    path: Option<String>,
) -> Result<(), String> {
    let cleaned = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    let mut config = lock(&state.config)?;
    config.sandbox_dir = cleaned;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

/// Owner-designated notes directory for the read-only `notes_search` tool.
/// Unlike the sandbox this folder must already exist — it is the owner's
/// own world, never created or written by the creature.
#[tauri::command(async)]
fn set_notes_dir(state: State<'_, Arc<RuntimeState>>, path: Option<String>) -> Result<(), String> {
    let cleaned = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    if let Some(dir) = &cleaned
        && !std::path::Path::new(dir).is_dir()
    {
        return Err("папка не существует — выбери существующую папку заметок".to_string());
    }
    let mut config = lock(&state.config)?;
    config.notes_dir = cleaned;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

/// Copy existing artifacts into the configured directory. Copy, not move:
/// the originals stay put, so a mistaken target never loses the showcase.
#[tauri::command(async)]
fn migrate_artifacts(state: State<'_, Arc<RuntimeState>>) -> Result<usize, String> {
    let target = state.mailbox.artifacts_dir();
    std::fs::create_dir_all(&target).map_err(|err| err.to_string())?;
    let source = state.mailbox.path("artifacts");
    if source == target || !source.exists() {
        return Ok(0);
    }
    let mut copied = 0usize;
    for entry in std::fs::read_dir(&source).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        let dest = target.join(entry.file_name());
        if entry.path().is_file() && !dest.exists() {
            std::fs::copy(entry.path(), &dest).map_err(|err| err.to_string())?;
            copied += 1;
        }
    }
    Ok(copied)
}

#[tauri::command(async)]
fn complete_first_run(state: State<'_, Arc<RuntimeState>>) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    config.first_run_completed = true;
    save_config(&config_path(), &config).map_err(|err| err.to_string())?;
    drop(config);
    // The wizard's "начать жизнь" is the birth itself — the brain warms now
    // so the becoming wake minutes later thinks in seconds, not after a cold load.
    warm_servers(state.inner());
    Ok(())
}

#[tauri::command(async)]
fn set_freewill_prompt(
    state: State<'_, Arc<RuntimeState>>,
    text: Option<String>,
) -> Result<(), String> {
    let cleaned = text
        .map(|t| t.trim().chars().take(4000).collect::<String>())
        .filter(|t| !t.is_empty());
    let mut config = lock(&state.config)?;
    config.freewill_prompt = cleaned;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

/// The handoff cloud brain is the owner's explicit choice, validated against
/// the CLI's id rules; empty selection falls back to the CLI default. Never
/// confused with selected_model — the creature's everyday brain is untouched.
#[tauri::command]
fn set_cloud_model(
    state: State<'_, Arc<RuntimeState>>,
    model: Option<String>,
) -> Result<(), String> {
    let cleaned = model
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty());
    if let Some(m) = cleaned.as_deref()
        && !validate_model_id(m)
    {
        return Err("недопустимый id модели".to_string());
    }
    let mut config = lock(&state.config)?;
    config.cloud_model = cleaned;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

/// Owner override for the embedded context window. Range-checked here,
/// model-clamped at launch — a value beyond the trained length is pointless
/// but harmless, the resolver cuts it down.
#[tauri::command]
fn set_embedded_ctx_size(
    state: State<'_, Arc<RuntimeState>>,
    value: Option<u32>,
) -> Result<(), String> {
    // Потолок анти-опечаточный, а не модельный: 131072 был ровно обученным
    // максимумом Gemma-4-E2B и отсекал любую будущую модель с бо́льшим
    // контекстом раньше, чем вступал честный clamp. Реальную границу знает
    // только GGUF активной модели — её применяет resolve_embedded_ctx_size
    // при спауне сервера, а не этот ввод.
    if let Some(v) = value
        && !(512..=1_048_576).contains(&v)
    {
        return Err("размер контекста — от 512 до 1048576".to_string());
    }
    let mut config = lock(&state.config)?;
    config.embedded_ctx_size = value;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

/// Owner override for the diffusion canvas. Both dimensions multiples of 8
/// inside 64..=2048 — sd.cpp aligns its latents to 8, and anything outside
/// the range is either noise or a guaranteed out-of-memory.
#[tauri::command]
fn set_sd_image_size(
    state: State<'_, Arc<RuntimeState>>,
    size: Option<String>,
) -> Result<(), String> {
    let cleaned = size
        .map(|v| v.trim().to_lowercase())
        .filter(|v| !v.is_empty());
    if let Some(v) = cleaned.as_deref() {
        let valid = v
            .split_once('x')
            .and_then(|(w, h)| w.parse::<u32>().ok().zip(h.parse::<u32>().ok()))
            .map(|(w, h)| {
                (64..=2048).contains(&w) && (64..=2048).contains(&h) && w % 8 == 0 && h % 8 == 0
            })
            .unwrap_or(false);
        if !valid {
            return Err("размер — как «512x512», стороны 64..2048, кратны 8".to_string());
        }
    }
    let mut config = lock(&state.config)?;
    config.sd_image_size = cleaned;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EmbeddedContextInfo {
    configured: Option<u32>,
    default_ctx: u32,
    effective: u32,
    detected_max: Option<u32>,
    model_name: Option<String>,
}

/// Detection report for the settings UI: what the active embedded model was
/// trained on (GGUF metadata), what the owner configured, what the server
/// will actually get. None everywhere detection is impossible — the UI
/// shows honest «не удалось определить» instead of a made-up number.
#[tauri::command]
fn embedded_context_info(
    state: State<'_, Arc<RuntimeState>>,
) -> Result<EmbeddedContextInfo, String> {
    let (configured, model_name) = {
        let config = lock(&state.config)?;
        (
            config.embedded_ctx_size,
            config
                .selected_model
                .as_deref()
                .and_then(embedded_model_name)
                .map(str::to_string),
        )
    };
    let entry = model_name.as_deref().and_then(|name| {
        lock(&state.config).ok().and_then(|config| {
            config
                .embedded_models
                .iter()
                .find(|entry| entry.name == name)
                .cloned()
        })
    });
    let detected_max = entry.as_ref().and_then(|entry| {
        avatar_core::models::gguf_context_length(std::path::Path::new(&entry.path))
    });
    let base = configured.unwrap_or(6144).max(512);
    let effective = match detected_max {
        Some(max) => base.min(max),
        None => base,
    };
    Ok(EmbeddedContextInfo {
        configured,
        default_ctx: 6144,
        effective,
        detected_max,
        model_name,
    })
}

#[tauri::command]
fn reset_appearance_default(state: State<'_, Arc<RuntimeState>>) -> Result<(), String> {
    appearance::reset_appearance_to_kernel(&state.base_dir)?;
    *lock(&state.last_appearance)? = None;
    Ok(())
}

#[tauri::command]
fn revert_appearance(state: State<'_, Arc<RuntimeState>>) -> Result<(), String> {
    appearance::revert_appearance(&state.base_dir)?;
    *lock(&state.last_appearance)? = None;
    Ok(())
}

#[tauri::command]
fn hide_window(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    window.hide().map_err(|err| err.to_string())
}

fn stop_embedded_server(app: &AppHandle) {
    if let Some(state) = app.try_state::<Arc<RuntimeState>>()
        && let Ok(mut server) = state.embedded_server.lock()
    {
        server.stop();
    }
}

/// Full teardown of every child server the house spawned. Tray quit and the
/// frontend quit command must both go through this — a path that forgets
/// kill_sd_server leaves a multi-GB diffusion server orphaned in VRAM.
fn shutdown_all(app: &AppHandle) {
    stop_embedded_server(app);
    avatar_local::draw::kill_sd_server();
}

#[tauri::command]
fn quit_application(app: AppHandle) {
    shutdown_all(&app);
    app.exit(0);
}

fn build_runtime() -> Result<Arc<RuntimeState>, String> {
    let base = base_dir();
    std::fs::create_dir_all(&base).map_err(|err| format!("cannot create runtime dir: {err}"))?;
    let mailbox =
        Mailbox::new(mailbox_dir()).map_err(|err| format!("cannot create mailbox: {err}"))?;
    // Configured artifact showcase overrides the mailbox default from the
    // very first read — no intermediate wrong location.
    let initial_config = load_config(&config_path());
    if let Some(dir) = initial_config.artifacts_dir.clone() {
        mailbox.set_artifacts_dir(Some(std::path::PathBuf::from(dir)));
    }
    let (cli, cli_error) = match avatar_devin::discover() {
        Ok(cli) => (Some(cli), None),
        Err(err) => (None, Some(err)),
    };
    Ok(Arc::new(RuntimeState {
        base_dir: base,
        mailbox,
        config: Mutex::new(initial_config),
        avatar: Mutex::new(load_state(&state_path())),
        cli,
        cli_error,
        models_cache: Mutex::new(None),
        wake_mutex: Mutex::new(()),
        local_wake_running: AtomicBool::new(false),
        wake_failures: std::sync::atomic::AtomicU32::new(0),
        cloud_wake_in_flight: AtomicBool::new(false),
        last_wake_failure_unix: std::sync::atomic::AtomicU64::new(0),
        embedded_server: Mutex::new(EmbeddedServer::new()),
        embedded_warm: Mutex::new(()),
        last_appearance: Mutex::new(None),
        appearance_cache: Mutex::new(None),
        downloads: Mutex::new(HashMap::new()),
        deep_cancel: AtomicBool::new(false),
        deep_cancel_owner: AtomicBool::new(false),
        sim_children: Mutex::new(HashMap::new()),
        draw_worker_running: AtomicBool::new(false),
        app_handle: Mutex::new(None),
    }))
}

/// Random wake — the free-will heartbeat. The timestamp file persists across
/// restarts, so the creature's next spontaneous episode survives reboots.
/// Interval: 3..10 hours, pseudo-random from clock nanos (no rand dep).
fn random_wake_check(mailbox: &Mailbox, now: u64) -> bool {
    let path = mailbox.path("random_wake.txt");
    let next = || {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64)
            .unwrap_or(0);
        // 3h base + 0..7h spread — the documented 3..10h interval; the code
        // used to compute 1..5h while the docstring promised 3..10h, firing
        // the free-will heart roughly twice as often as designed.
        now + 3 * 3600 + ((nanos ^ now) % (7 * 3600))
    };
    let raw = std::fs::read_to_string(&path).unwrap_or_default();
    let Ok(ts) = raw.trim().parse::<u64>() else {
        let _ = avatar_core::atomic::write_atomic(&path, next().to_string().as_bytes());
        return false;
    };
    if now < ts {
        return false;
    }
    // Due: reschedule first (a failed launch must not loop-fire), then mark
    // the episode as random for the wake prompt's framing.
    let _ = avatar_core::atomic::write_atomic(&path, next().to_string().as_bytes());
    let _ = avatar_core::atomic::write_atomic(&mailbox.path("random_trigger"), b"1");
    true
}

/// One-time migration for the ses28 law «витрина — только труд существа»:
/// the house no longer shelves garden frames at all, and the frames it
/// wrote in earlier sessions are house noise, not creature results. They
/// were ephemeral by their original design (every rotation deleted the
/// predecessors), so the migration simply finishes the rotation. Exact
/// slug match only — `<stamp>-garden-report.md` is a creature artifact
/// and is never touched.
fn remove_legacy_garden_frames(mailbox: &Mailbox) {
    let dir = mailbox.artifacts_dir();
    for meta in mailbox.list_artifacts() {
        let after_stamp = meta
            .name
            .split_once('-')
            .map(|(_, rest)| rest)
            .unwrap_or("");
        let is_garden_frame = after_stamp == "garden.svg"
            || (after_stamp.starts_with("garden-") && after_stamp.ends_with(".svg"));
        if is_garden_frame {
            let _ = std::fs::remove_file(dir.join(&meta.name));
        }
    }
}

/// Consume one queued garden action without a read/delete loss race. The
/// creature writes `garden_action.txt` atomically; the scheduler first renames
/// it aside, so a replacement landing during consumption survives for the
/// next tick. A crash after the rename is recovered from `.processing` once.
fn take_garden_action(mailbox: &Mailbox) -> Option<String> {
    let action_path = mailbox.path("garden_action.txt");
    let processing_path = mailbox.path("garden_action.processing");
    if let Ok(action) = std::fs::read_to_string(&processing_path) {
        let _ = std::fs::remove_file(&processing_path);
        return Some(action);
    }
    std::fs::rename(&action_path, &processing_path).ok()?;
    let action = std::fs::read_to_string(&processing_path).ok();
    let _ = std::fs::remove_file(&processing_path);
    action
}

// --- Длинная форма: сторож глубины -------------------------------------
//
// Глубина — единственная форма жизни, которую дом обязан уметь ОСТАНОВИТЬ:
// переписка умирает сама за минуты, глубина живёт часами и стоит денег.
// Поэтому здесь три независимых механизма: финализация по смерти pid,
// стеновые часы (cap_unix — слепок потолка в момент старта) и потребление
// заявок с проверкой бюджета. Всё на том же 20-секундном сердцебиении.

/// Kills the deep session process tree. Windows-first: taskkill /T walks the
/// child tree the CLI spawned; the unix fallback signals the direct pid —
/// honest degradation, not silence.
/// Sim supervisor heartbeat (ses46, phase 7): scan `sandbox/sims/*/`, reconcile
/// desired state with actual processes. The house never touches the sim's own
/// product (frames/, metrics.jsonl) — it spawns, watches, stops and reports
/// honestly in status.json. Spawn rule: a manifest with NO status file is a
/// launch order; a terminal status blocks relaunch until the creature deletes
/// status.json (the relaunch contract — the sandbox is the creature's own).
fn reconcile_sims(state: &Arc<RuntimeState>, now: u64) {
    let sandbox = state
        .config
        .lock()
        .ok()
        .and_then(|config| config.sandbox_dir.clone())
        .map(PathBuf::from)
        .unwrap_or_else(|| state.base_dir.join("sandbox"));
    let sims = avatar_core::sim::list_sim_dirs(&sandbox);
    // The concurrent cap counts states that claim to be running — a zombie
    // reaped later in this same pass can cost one heartbeat of capacity,
    // which is honest scheduling noise, not a lie told to the creature.
    let running_count = sims
        .iter()
        .filter(|(_, dir)| avatar_core::sim::read_status(dir).is_some_and(|s| s.is_alive_state()))
        .count();
    let mut spawned_this_pass = 0usize;
    for (name, dir) in sims {
        let status = avatar_core::sim::read_status(&dir);
        let stop_path = dir.join(avatar_core::sim::STOP_FILE);
        let stop_requested = stop_path.exists();
        match status {
            Some(current) if current.is_alive_state() => {
                if stop_requested {
                    kill_deep_tree(current.pid);
                    let _ = std::fs::remove_file(&stop_path);
                    if let Ok(mut children) = state.sim_children.lock() {
                        children.remove(&name);
                    }
                    let terminal = avatar_core::sim::SimStatus::terminal(
                        "stopped",
                        current.started_unix,
                        now,
                        "остановлена по маркеру sim.stop".to_string(),
                    );
                    let _ = avatar_core::sim::write_status(&dir, &terminal);
                    append_journal(state, &format!("симуляция «{name}» остановлена по заказу"));
                } else {
                    let mut exit_code: Option<Option<i32>> = None;
                    if let Ok(mut children) = state.sim_children.lock()
                        && let Some(child) = children.get_mut(&name)
                        && let Ok(Some(exit)) = child.try_wait()
                    {
                        exit_code = Some(exit.code());
                    }
                    if exit_code.is_none() && !avatar_devin::wake::pid_alive(current.pid) {
                        // No child handle (house restarted) and the pid is
                        // gone: the sim ended outside the house's watch and
                        // the exit code is honestly unknowable.
                        exit_code = Some(None);
                    }
                    if let Some(code) = exit_code {
                        if let Ok(mut children) = state.sim_children.lock() {
                            children.remove(&name);
                        }
                        let (state_word, detail) = match code {
                            Some(c) => (format!("exited:{c}"), String::new()),
                            None => (
                                "exited".to_string(),
                                "процесс завершился вне наблюдения дома — код выхода неизвестен"
                                    .to_string(),
                            ),
                        };
                        let terminal = avatar_core::sim::SimStatus::terminal(
                            &state_word,
                            current.started_unix,
                            now,
                            detail,
                        );
                        let _ = avatar_core::sim::write_status(&dir, &terminal);
                        append_journal(
                            state,
                            &format!("симуляция «{name}» завершилась ({state_word})"),
                        );
                    }
                }
            }
            Some(_) => {
                // Terminal state: a stray stop marker is meaningless litter —
                // consume it so a future relaunch does not inherit a stop.
                if stop_requested {
                    let _ = std::fs::remove_file(&stop_path);
                }
            }
            None => {
                let Some(manifest) = avatar_core::sim::read_manifest(&dir) else {
                    // A directory without a manifest is the creature still
                    // preparing — not the house's business yet.
                    continue;
                };
                if stop_requested {
                    // A stop that outran the first spawn is a cancellation of
                    // the order itself — swallowing the marker and spawning
                    // anyway would make the stop word meaningless.
                    let _ = std::fs::remove_file(&stop_path);
                    let cancelled = avatar_core::sim::SimStatus::terminal(
                        "stopped",
                        0,
                        now,
                        "заказ отменён до запуска".to_string(),
                    );
                    let _ = avatar_core::sim::write_status(&dir, &cancelled);
                    append_journal(state, &format!("симуляция «{name}» отменена до запуска"));
                    continue;
                }
                if let Err(err) = avatar_core::sim::validate_manifest(
                    &name,
                    &manifest,
                    avatar_core::config::Lang::parse(&incarnation_language(state)),
                ) {
                    let rejected = avatar_core::sim::SimStatus::terminal(
                        "rejected",
                        0,
                        now,
                        format!("заказ отклонён домом: {err}"),
                    );
                    let _ = avatar_core::sim::write_status(&dir, &rejected);
                    append_journal(state, &format!("симуляция «{name}» отклонена: {err}"));
                    continue;
                }
                if running_count + spawned_this_pass >= avatar_core::sim::MAX_CONCURRENT_SIMS {
                    let rejected = avatar_core::sim::SimStatus::terminal(
                        "rejected",
                        0,
                        now,
                        format!(
                            "потолок одновременных симуляций ({}) уже занят — останови одну или дождись её конца и закажи снова",
                            avatar_core::sim::MAX_CONCURRENT_SIMS
                        ),
                    );
                    let _ = avatar_core::sim::write_status(&dir, &rejected);
                    append_journal(
                        state,
                        &format!("симуляция «{name}» отклонена: потолок занят"),
                    );
                    continue;
                }
                let stdout_log = std::fs::File::create(dir.join("stdout.log"));
                let stderr_log = std::fs::File::create(dir.join("stderr.log"));
                let spawned = match (stdout_log, stderr_log) {
                    (Ok(out), Ok(err_log)) => {
                        let mut command = std::process::Command::new(&manifest.command);
                        command
                            .args(&manifest.args)
                            .current_dir(&dir)
                            .stdout(std::process::Stdio::from(out))
                            .stderr(std::process::Stdio::from(err_log))
                            .stdin(std::process::Stdio::null());
                        avatar_core::proc::silent(&mut command);
                        command.spawn()
                    }
                    _ => Err(std::io::Error::other("log files unavailable")),
                };
                match spawned {
                    Ok(child) => {
                        let pid = child.id();
                        if let Ok(mut children) = state.sim_children.lock() {
                            children.insert(name.clone(), child);
                        }
                        let running = avatar_core::sim::SimStatus::running(pid, now);
                        let _ = avatar_core::sim::write_status(&dir, &running);
                        spawned_this_pass += 1;
                        append_journal(
                            state,
                            &format!(
                                "симуляция «{name}» запущена: {} (pid {pid})",
                                manifest.command
                            ),
                        );
                    }
                    Err(err) => {
                        let rejected = avatar_core::sim::SimStatus::terminal(
                            "rejected",
                            0,
                            now,
                            format!("дом не смог запустить команду: {err}"),
                        );
                        let _ = avatar_core::sim::write_status(&dir, &rejected);
                        append_journal(state, &format!("симуляция «{name}» не запустилась: {err}"));
                    }
                }
            }
        }
    }
}

fn kill_deep_tree(pid: u32) {
    if cfg!(windows) {
        let mut command = std::process::Command::new("taskkill");
        avatar_core::proc::silent(&mut command);
        let _ = command
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    } else {
        let mut command = std::process::Command::new("kill");
        let _ = command
            .args(["-TERM", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

fn append_journal(state: &Arc<RuntimeState>, line: &str) {
    if let Ok(mut journal) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(state.mailbox.path("journal.md"))
    {
        use std::io::Write as _;
        let _ = writeln!(journal, "- {} — {line}", now_unix());
    }
}

/// A house event surfaces as a Windows toast only behind the owner's opt-in:
/// the widget is the default surface, the OS is licensed explicitly. Silent
/// no-op without the handle or the flag — a notification is garnish, never
/// worth a failure path of its own.
fn notify_owner(state: &Arc<RuntimeState>, title: &str, body: &str) {
    let enabled = state
        .config
        .lock()
        .map(|config| config.notifications_enabled)
        .unwrap_or(false);
    if !enabled {
        return;
    }
    let handle = state.app_handle.lock().ok().and_then(|slot| slot.clone());
    let Some(app) = handle else { return };
    use tauri_plugin_notification::NotificationExt;
    if let Err(err) = app.notification().builder().title(title).body(body).show() {
        tracing::warn!(error = %err, "toast notification failed");
    }
}

fn draw_bridge_failure(
    consumed: &avatar_core::draw_bridge::ConsumedDrawRequest,
    error: String,
    started_unix: u64,
) -> avatar_core::draw_bridge::DrawResult {
    let finished_unix = now_unix();
    let (prompt, created_unix) = match &consumed.request {
        Ok(request) => (request.prompt.clone(), request.created_unix),
        Err(_) => (String::new(), 0),
    };
    avatar_core::draw_bridge::DrawResult {
        outcome: avatar_core::draw_bridge::DrawOutcome::Failed,
        prompt,
        artifact: None,
        error: Some(error),
        created_unix,
        started_unix,
        finished_unix,
        duration_secs: finished_unix.saturating_sub(started_unix),
    }
}

fn matching_committed_draw_result(
    mailbox_dir: &std::path::Path,
    request: &avatar_core::draw_bridge::DrawRequest,
    lang: avatar_core::config::Lang,
) -> Option<avatar_core::draw_bridge::DrawResult> {
    avatar_core::draw_bridge::read_draw_result(mailbox_dir, lang)
        .and_then(Result::ok)
        .filter(|result| {
            result.created_unix == request.created_unix && result.prompt == request.prompt
        })
}

/// Execute one consumed cloud draw order. This is deliberately outside the
/// local ToolKind::draw loop: the cloud mind never learns host shell details,
/// it only learns the honest outcome through the mailbox result contract.
fn execute_draw_bridge_request(
    state: &Arc<RuntimeState>,
    consumed: avatar_core::draw_bridge::ConsumedDrawRequest,
) -> avatar_core::draw_bridge::DrawResult {
    let started_unix = now_unix();
    if consumed.interrupted {
        // If the house died in the tiny window after committing the result
        // but before committing its notification, reuse that matching result
        // instead of overwriting a completed order with a false failure.
        if let Ok(request) = &consumed.request
            && let Some(existing) = matching_committed_draw_result(
                state.mailbox.dir(),
                request,
                avatar_core::config::Lang::parse(&incarnation_language(state)),
            )
        {
            return existing;
        }
        return draw_bridge_failure(
            &consumed,
            "дом перезапустился во время исполнения заказа; чтобы не запустить дорогую генерацию дважды, заказ не выполнен — подай его заново".to_string(),
            started_unix,
        );
    }
    let request = match consumed.request.clone() {
        Ok(request) => request,
        Err(error) => return draw_bridge_failure(&consumed, error, started_unix),
    };
    let settings = draw_settings_from_config(state);
    let generated = avatar_local::draw::generate_image(
        &request.prompt,
        &settings,
        avatar_core::config::Lang::parse(&incarnation_language(state)),
    );
    let finished_unix = now_unix();
    let duration_secs = finished_unix.saturating_sub(started_unix);
    let failed = |error: String| avatar_core::draw_bridge::DrawResult {
        outcome: avatar_core::draw_bridge::DrawOutcome::Failed,
        prompt: request.prompt.clone(),
        artifact: None,
        error: Some(error),
        created_unix: request.created_unix,
        started_unix,
        finished_unix,
        duration_secs,
    };
    match generated {
        Err(error) => failed(error),
        Ok(png) => match state
            .mailbox
            .write_artifact_bytes("cloud-draw", "png", &png)
        {
            Ok(artifact) => avatar_core::draw_bridge::DrawResult {
                outcome: avatar_core::draw_bridge::DrawOutcome::Completed,
                prompt: request.prompt,
                artifact: Some(artifact),
                error: None,
                created_unix: request.created_unix,
                started_unix,
                finished_unix,
                duration_secs,
            },
            Err(err) => failed(format!(
                "картинка сгенерировалась, но не сохранилась на витрину: {err}"
            )),
        },
    }
}

fn spawn_draw_bridge_worker(
    state: &Arc<RuntimeState>,
    consumed: avatar_core::draw_bridge::ConsumedDrawRequest,
) {
    state.draw_worker_running.store(true, Ordering::SeqCst);
    let thread_state = Arc::clone(state);
    std::thread::spawn(move || {
        let started_unix = now_unix();
        let panic_input = consumed.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            execute_draw_bridge_request(&thread_state, consumed)
        }))
        .unwrap_or_else(|_| {
            draw_bridge_failure(
                &panic_input,
                "домовой исполнитель рисования упал с panic; генерация не подтверждена".to_string(),
                started_unix,
            )
        });
        let outcome = result.outcome;
        let artifact = result.artifact.clone();
        let error = result.error.clone();
        let finished_unix = result.finished_unix;
        if let Err(write_error) =
            avatar_core::draw_bridge::write_draw_result(thread_state.mailbox.dir(), &result)
        {
            append_journal(
                &thread_state,
                &format!("облачное рисование: результат не записался — {write_error}"),
            );
        }
        let trigger_write =
            avatar_core::draw_bridge::write_draw_trigger(thread_state.mailbox.dir(), finished_unix);
        if let Err(trigger_error) = &trigger_write {
            append_journal(
                &thread_state,
                &format!("облачное рисование: будильник результата не записался — {trigger_error}"),
            );
        }
        if trigger_write.is_ok() {
            // The outcome and its wake marker are durable now. Keeping the
            // processing marker longer would make the next boot mistake this
            // finished order for an interrupted one.
            avatar_core::draw_bridge::clear_draw_processing(thread_state.mailbox.dir());
        }
        match outcome {
            avatar_core::draw_bridge::DrawOutcome::Completed => {
                let name = artifact.unwrap_or_else(|| "без имени".to_string());
                append_journal(
                    &thread_state,
                    &format!("облачное рисование: сохранено «{name}»"),
                );
                notify_owner(
                    &thread_state,
                    "Devatar — картинка готова",
                    &format!("Рисование завершено: {name}"),
                );
            }
            avatar_core::draw_bridge::DrawOutcome::Failed => append_journal(
                &thread_state,
                &format!(
                    "облачное рисование не удалось: {}",
                    error.unwrap_or_else(|| "неизвестная ошибка".to_string())
                ),
            ),
        }
        thread_state
            .draw_worker_running
            .store(false, Ordering::SeqCst);
    });
}

/// Detect and consume at most one draw order per heartbeat. While a worker
/// runs or a finished result still waits for its notification wake, the next
/// request stays pending on disk instead of multiplying GPU jobs or
/// overwriting the unread result.
fn draw_bridge_tick(state: &Arc<RuntimeState>) {
    if state.draw_worker_running.load(Ordering::SeqCst) {
        return;
    }
    if avatar_core::draw_bridge::trigger_path(state.mailbox.dir()).exists() {
        // A crash after trigger creation could leave the in-flight marker
        // behind. The result is already waiting for its notification wake, so
        // the marker is residue, not a second order.
        avatar_core::draw_bridge::clear_draw_processing(state.mailbox.dir());
        return;
    }
    let Some(consumed) = avatar_core::draw_bridge::take_draw_request(
        state.mailbox.dir(),
        avatar_core::config::Lang::parse(&incarnation_language(state)),
    ) else {
        return;
    };
    spawn_draw_bridge_worker(state, consumed);
}

/// Compose orders render inline on the heartbeat: synthesis is sub-second
/// arithmetic, so unlike diffusion there is nothing to offload to a worker.
/// The consume-once / processing-provenance discipline is identical though —
/// an interrupted order is honestly rendered again, never silently doubled.
fn compose_bridge_tick(state: &Arc<RuntimeState>) {
    if avatar_core::compose_bridge::trigger_path(state.mailbox.dir()).exists() {
        // Result already waits for its notification wake — the marker is
        // residue of a crash after trigger creation, not a second order.
        avatar_core::compose_bridge::clear_compose_processing(state.mailbox.dir());
        return;
    }
    let Some(consumed) = avatar_core::compose_bridge::take_compose_request(
        state.mailbox.dir(),
        avatar_core::config::Lang::parse(&incarnation_language(state)),
    ) else {
        return;
    };
    let finished = now_unix();
    let result = match consumed.request {
        Ok(request) => match avatar_local::music::render_melody(
            &request.score,
            avatar_core::config::Lang::parse(&incarnation_language(state)),
        ) {
            Ok((wav, notes, duration_ms)) => {
                match state.mailbox.write_artifact_bytes("melody", "wav", &wav) {
                    Ok(name) => avatar_core::compose_bridge::ComposeResult {
                        outcome: avatar_core::compose_bridge::ComposeOutcome::Completed,
                        artifact: Some(name),
                        notes,
                        duration_ms,
                        error: None,
                        created_unix: request.created_unix,
                        finished_unix: finished,
                    },
                    Err(err) => avatar_core::compose_bridge::ComposeResult {
                        outcome: avatar_core::compose_bridge::ComposeOutcome::Failed,
                        artifact: None,
                        notes,
                        duration_ms,
                        error: Some(format!("мелодия сыграна, но витрина отказала: {err}")),
                        created_unix: request.created_unix,
                        finished_unix: finished,
                    },
                }
            }
            Err(err) => avatar_core::compose_bridge::ComposeResult {
                outcome: avatar_core::compose_bridge::ComposeOutcome::Failed,
                artifact: None,
                notes: 0,
                duration_ms: 0,
                error: Some(err),
                created_unix: request.created_unix,
                finished_unix: finished,
            },
        },
        Err(err) => avatar_core::compose_bridge::ComposeResult {
            outcome: avatar_core::compose_bridge::ComposeOutcome::Failed,
            artifact: None,
            notes: 0,
            duration_ms: 0,
            error: Some(err),
            created_unix: finished,
            finished_unix: finished,
        },
    };
    let outcome = result.outcome;
    if let Err(err) =
        avatar_core::compose_bridge::write_compose_result(state.mailbox.dir(), &result)
    {
        tracing::error!(error = %err, "compose result lost — clearing nothing");
        return;
    }
    if let Err(err) =
        avatar_core::compose_bridge::write_compose_trigger(state.mailbox.dir(), finished)
    {
        tracing::error!(error = %err, "compose trigger lost");
    }
    avatar_core::compose_bridge::clear_compose_processing(state.mailbox.dir());
    append_journal(
        state,
        &format!("заказ мелодии исполнен домом: {}", outcome.as_str()),
    );
    if outcome == avatar_core::compose_bridge::ComposeOutcome::Completed
        && let Some(name) = &result.artifact
    {
        notify_owner(
            state,
            "Devatar — мелодия готова",
            &format!("Сочинение завершено: {name}"),
        );
    }
    tracing::info!(outcome = outcome.as_str(), "compose order rendered");
}

/// The show bridge executes inline on the heartbeat — opening a viewer is
/// instant, so there is nothing to offload. Owner opt-in gates the whole
/// capability: without `show_bridge_enabled` the request file is not even
/// consumed, it sits unread exactly like an undocumented door.
fn show_bridge_tick(state: &Arc<RuntimeState>) {
    let enabled = state
        .config
        .lock()
        .map(|config| config.show_bridge_enabled)
        .unwrap_or(false);
    if !enabled {
        return;
    }
    let Some(order) = avatar_core::show_bridge::take_show_request(
        state.mailbox.dir(),
        avatar_core::config::Lang::parse(&incarnation_language(state)),
    ) else {
        return;
    };
    let text = match order {
        Ok(name) => {
            let exists = state
                .mailbox
                .list_artifacts()
                .iter()
                .any(|meta| meta.name == name);
            if !exists {
                format!(
                    "Артефакт «{}» не найден на витрине — назови точное имя из списка своих артефактов.",
                    name.chars().take(60).collect::<String>()
                )
            } else {
                let path = state.mailbox.artifacts_dir().join(&name);
                let opened = if cfg!(windows) {
                    let mut cmd = std::process::Command::new("cmd");
                    avatar_core::proc::silent(&mut cmd);
                    cmd.args(["/c", "start", "", &path.to_string_lossy()])
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                } else {
                    std::process::Command::new("xdg-open")
                        .arg(&path)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                };
                match opened {
                    Ok(_) => format!("«{name}» показан в его системном окне."),
                    Err(err) => format!("Дом не смог открыть окно: {err}"),
                }
            }
        }
        Err(err) => format!("Заказ показа отклонён домом: {err}"),
    };
    if let Err(err) = avatar_core::show_bridge::write_show_result(state.mailbox.dir(), &text) {
        tracing::error!(error = %err, "show result lost");
    }
    avatar_core::show_bridge::clear_show_processing(state.mailbox.dir());
    append_journal(state, &format!("заказ показа: {text}"));
    tracing::info!("show order executed");
}

/// A finished house bridge order (draw, compose) is a house-initiated wake
/// reason only when the current mind is actually the cloud mind that owns
/// this mailbox contract. If the owner switched to a local mind mid-order,
/// the artifact and result stay durable, but we do not teach the local
/// pipeline a cloud-only trigger.
fn house_notice_due(trigger_exists: bool, cli_ready: bool, selected_model: Option<&str>) -> bool {
    trigger_exists
        && cli_ready
        && matches!(
            route_selected_model(selected_model),
            SelectedModelRoute::Cloud(_)
        )
}

/// Finalizes the deep session exactly once: history record, cooldown roll,
/// active marker cleared, honest journal line. Idempotent by the marker —
/// whoever clears active.json owns the record.
fn finalize_deep(
    state: &Arc<RuntimeState>,
    active: &avatar_core::deep::ActiveDeep,
    outcome: avatar_core::deep::DeepOutcome,
    now: u64,
) {
    let mut history = avatar_core::deep::load_history(&state.base_dir);
    history.record_session(avatar_core::deep::DeepSessionRecord {
        started_unix: active.started_unix,
        ended_unix: now,
        duration_secs: now.saturating_sub(active.started_unix),
        outcome,
        summary: active.summary.clone(),
        model: active.model.clone(),
    });
    let (gap_min, gap_max, continuation_hours) = state
        .config
        .lock()
        .map(|config| {
            (
                config.deep_gap_min_hours,
                config.deep_gap_max_hours,
                config.deep_continuation_gap_hours,
            )
        })
        .unwrap_or((24, 72, 3));
    // The short cooldown is a reward for the DISCIPLINE, never for the
    // interrupt: only a session that actually wrote checkpoints inside its
    // lifetime leaves a continuable thread — a wall-hit without them rolls
    // the ordinary long gap. Killed is excluded upstream: the owner's hand
    // is a deliberate no, and continuation after it is not ours to offer.
    let short =
        matches!(
            outcome,
            avatar_core::deep::DeepOutcome::Timeout | avatar_core::deep::DeepOutcome::Failed
        ) && avatar_core::deep::has_live_checkpoints(&state.base_dir, active.started_unix, now);
    history.next_eligible_unix = if short {
        avatar_core::deep::continuation_cooldown_unix(now, continuation_hours)
    } else {
        avatar_core::deep::roll_cooldown_unix(now, gap_min, gap_max)
    };
    if let Err(err) = avatar_core::deep::save_history(&state.base_dir, &history) {
        tracing::warn!(error = %err, "could not save deep history");
    }
    avatar_core::deep::clear_active(&state.base_dir);
    let minutes = now.saturating_sub(active.started_unix) / 60;
    let word = match outcome {
        avatar_core::deep::DeepOutcome::Completed => "завершилась",
        avatar_core::deep::DeepOutcome::Timeout => "остановлена по стеновым часам",
        avatar_core::deep::DeepOutcome::Killed => "остановлена вручную",
        avatar_core::deep::DeepOutcome::Failed => "не завершилась итогом",
    };
    append_journal(
        state,
        &if short {
            format!(
                "глубина {word} за {minutes} мин: {} — чекпоинты живы, продолжение возможно через {continuation_hours} ч",
                active.summary
            )
        } else {
            format!("глубина {word} за {minutes} мин: {}", active.summary)
        },
    );
    tracing::info!(
        outcome = outcome.as_str(),
        minutes,
        "deep session finalized"
    );
    notify_owner(
        state,
        "Devatar — глубина",
        &format!("Сессия {word} за {minutes} мин"),
    );
}

/// Freshness test for the cloud deep genre artifact: the file must exist in
/// the session workdir and carry an mtime at or after the session start —
/// a stale final from an older depth must not complete this one.
fn cloud_deep_final_fresh(base_dir: &std::path::Path, started_unix: u64) -> bool {
    let path = avatar_core::deep::work_dir(base_dir).join("deep_final.md");
    let Ok(metadata) = std::fs::metadata(&path) else {
        return false;
    };
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .map(|dur| dur.as_secs())
        .unwrap_or(0);
    secs >= started_unix
}

enum LocalDeepMind {
    LmStudio(String),
    Embedded { name: String, path: PathBuf },
}

fn run_lmstudio_deep_pipeline(
    state: &Arc<RuntimeState>,
    model: &str,
    deep: &avatar_local::LocalDeepWake<'_>,
) -> Result<avatar_local::LocalDeepOutcome, String> {
    let lm_url = state
        .config
        .lock()
        .map(|config| config.lmstudio_url.clone())
        .unwrap_or_else(|_| "http://localhost:1234".to_string());
    let client = LmStudioClient::new(&lm_url);
    let draw_settings = draw_settings_from_config(state);
    let (pet_name, owner_name, _sandbox_dir, notes_dir, freewill) = wake_pet_context(state);
    let exec_enabled = state
        .config
        .lock()
        .map(|config| config.exec_enabled)
        .unwrap_or(false);
    let mcp_servers: Vec<avatar_core::config::McpServerEntry> = state
        .config
        .lock()
        .ok()
        .map(|config| {
            let enabled: Vec<avatar_core::config::McpServerEntry> = config
                .mcp_servers
                .iter()
                .filter(|server| server.enabled && !server.command.trim().is_empty())
                .cloned()
                .collect();
            // Manual config.json edits bypass the UI collision validation —
            // enforce the namespace uniqueness here too, first entry wins.
            let (kept, dropped) = avatar_local::mcp::unique_namespace_entries(&enabled);
            for name in dropped {
                tracing::warn!(server = %name, "mcp server dropped: flattened namespace collides with an earlier entry or cannot spell into the grammar");
            }
            kept
        })
        .unwrap_or_default();
    let workdir = avatar_core::deep::work_dir(&state.base_dir);
    std::fs::create_dir_all(&workdir).map_err(|err| format!("deep workdir unavailable: {err}"))?;
    let project_roots: Vec<std::path::PathBuf> = state
        .config
        .lock()
        .map(|config| {
            config
                .project_roots
                .iter()
                .map(std::path::PathBuf::from)
                .collect()
        })
        .unwrap_or_default();
    let pet = avatar_local::PetContext {
        pet_name: &pet_name,
        owner_name: &owner_name,
        sandbox_dir: &workdir,
        notes_dir: notes_dir.as_deref(),
        freewill_prompt: freewill.as_deref(),
        has_cloud_backup: state.cli.is_some(),
        allow_exec: exec_enabled,
        exec_timeout_secs: avatar_local::exec::DEEP_EXEC_TIMEOUT_SECS,

        allow_deep: false,
        allow_show: state
            .config
            .lock()
            .map(|config| config.show_bridge_enabled)
            .unwrap_or(false),
        // Vision in depth rides on the same proof as the short form: the
        // cached semantic probe decides, the house never assumes eyes.
        has_vision: client
            .detect_vision_capability(model, &state.mailbox.path("vision_cache.json")),
        allow_mcp: true,
        mcp_servers: &mcp_servers,
        project_roots: &project_roots,
        lang: avatar_core::config::Lang::parse(&incarnation_language(state)),
    };
    avatar_local::run_local_deep_wake(&client, &state.mailbox, model, &draw_settings, &pet, deep)
}

fn run_embedded_deep_pipeline(
    state: &Arc<RuntimeState>,
    model_path: &std::path::Path,
    model_name: &str,
    deep: &avatar_local::LocalDeepWake<'_>,
) -> Result<avatar_local::LocalDeepOutcome, String> {
    warm_embedded_server(state, model_path)?;
    let base_url = state
        .embedded_server
        .lock()
        .map(|server| server.base_url())
        .map_err(|_| "embedded server lock poisoned".to_string())?;
    let client = LmStudioClient::new(&base_url);
    let draw_settings = draw_settings_from_config(state);
    let (pet_name, owner_name, _sandbox_dir, notes_dir, freewill) = wake_pet_context(state);
    let workdir = avatar_core::deep::work_dir(&state.base_dir);
    std::fs::create_dir_all(&workdir).map_err(|err| format!("deep workdir unavailable: {err}"))?;
    let project_roots: Vec<std::path::PathBuf> = state
        .config
        .lock()
        .map(|config| {
            config
                .project_roots
                .iter()
                .map(std::path::PathBuf::from)
                .collect()
        })
        .unwrap_or_default();
    let pet = avatar_local::PetContext {
        pet_name: &pet_name,
        owner_name: &owner_name,
        sandbox_dir: &workdir,
        notes_dir: notes_dir.as_deref(),
        freewill_prompt: freewill.as_deref(),
        has_cloud_backup: state.cli.is_some(),
        // Embedded 2–4B minds never receive the arbitrary shell — the cost
        // of a garbage command is not comparable to the cost of garbage
        // text. They ride the always-on baseline floor instead: validated
        // work verbs, no composition, sandbox-confined paths.
        allow_exec: false,
        exec_timeout_secs: avatar_local::exec::DEEP_EXEC_TIMEOUT_SECS,

        allow_deep: false,
        allow_show: state
            .config
            .lock()
            .map(|config| config.show_bridge_enabled)
            .unwrap_or(false),
        // Same proof as the embedded short form: eyes exist only when the
        // mmproj projector sits next to the model — never assumed.
        has_vision: avatar_local::server::EmbeddedServer::find_mmproj(model_path).is_some(),
        allow_mcp: false,
        mcp_servers: &[],
        project_roots: &project_roots,
        lang: avatar_core::config::Lang::parse(&incarnation_language(state)),
    };
    avatar_local::run_local_deep_wake(
        &client,
        &state.mailbox,
        model_name,
        &draw_settings,
        &pet,
        deep,
    )
}

fn launch_local_deep_session(
    state: &Arc<RuntimeState>,
    mind: LocalDeepMind,
    model_label: &str,
    request: &avatar_core::deep::DeepRequest,
    cap_minutes: u32,
    now: u64,
    debris: Option<avatar_core::deep::InterruptedDebris>,
) -> bool {
    if matches!(&mind, LocalDeepMind::Embedded { path, .. } if !path.exists()) {
        reject_deep(
            state,
            Some(request),
            "embedded-модель потеряна с диска",
            now,
        );
        return false;
    }
    let workdir = avatar_core::deep::work_dir(&state.base_dir);
    if std::fs::create_dir_all(&workdir).is_err() {
        reject_deep(
            state,
            Some(request),
            "дом не смог открыть рабочую папку глубины",
            now,
        );
        return false;
    }
    let active = avatar_core::deep::ActiveDeep {
        pid: 0,
        started_unix: now,
        cap_unix: now + cap_minutes as u64 * 60,
        summary: request.summary.clone(),
        model: model_label.to_string(),
        local: true,
    };
    if avatar_core::deep::write_active(&state.base_dir, &active).is_err() {
        reject_deep(
            state,
            Some(request),
            "дом не смог записать маркер сессии",
            now,
        );
        return false;
    }
    state.deep_cancel.store(false, Ordering::SeqCst);
    state.deep_cancel_owner.store(false, Ordering::SeqCst);
    state.local_wake_running.store(true, Ordering::SeqCst);
    append_journal(state, &format!("глубина началась: {}", request.summary));
    if let Ok(mut avatar) = state.avatar.lock() {
        avatar.on_wake_started(now);
        let _ = save_state(&state_path(), &avatar);
    }
    let thread_state = state.clone();
    let request = request.clone();
    std::thread::spawn(move || {
        let deep = avatar_local::LocalDeepWake {
            summary: &request.summary,
            plan: &request.plan,
            cap_minutes,
            cancel_flag: Some(&thread_state.deep_cancel),
            continuation: debris.as_ref(),
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &mind {
            LocalDeepMind::LmStudio(model) => {
                run_lmstudio_deep_pipeline(&thread_state, model, &deep)
            }
            LocalDeepMind::Embedded { name, path } => {
                run_embedded_deep_pipeline(&thread_state, path, name, &deep)
            }
        }));
        let ended = now_unix();
        if let Some(active) = avatar_core::deep::read_active(&thread_state.base_dir) {
            let outcome = match &result {
                Ok(Ok(done)) if done.final_written => avatar_core::deep::DeepOutcome::Completed,
                _ if thread_state.deep_cancel.load(Ordering::SeqCst) => {
                    if thread_state.deep_cancel_owner.load(Ordering::SeqCst) {
                        avatar_core::deep::DeepOutcome::Killed
                    } else {
                        avatar_core::deep::DeepOutcome::Timeout
                    }
                }
                Ok(Ok(_)) => {
                    append_journal(
                        &thread_state,
                        "глубина завершилась без обязательного deep_final.md",
                    );
                    avatar_core::deep::DeepOutcome::Failed
                }
                Ok(Err(err)) => {
                    append_journal(&thread_state, &format!("глубина не завершилась: {err}"));
                    avatar_core::deep::DeepOutcome::Failed
                }
                Err(_) => {
                    append_journal(&thread_state, "глубина упала внутри локального потока");
                    avatar_core::deep::DeepOutcome::Failed
                }
            };
            finalize_deep(&thread_state, &active, outcome, ended);
        }
        thread_state
            .local_wake_running
            .store(false, Ordering::SeqCst);
    });
    true
}

/// One heartbeat of the deep watchdog. Returns true while a deep session is
/// alive — the caller uses it to hold correspondence back without touching
/// the wake lock semantics.
fn deep_tick(state: &Arc<RuntimeState>, now: u64) -> bool {
    // 1. Active session bookkeeping: dead pid means the session ended on its
    //    own; expired cap means the house must kill. Both finalize honestly.
    if let Some(active) = avatar_core::deep::read_active(&state.base_dir) {
        if active.local {
            // Local depth (phase 4) is cooperative: the inference lives in
            // the house's own thread, cancellation is an atomic flag the loop
            // checks. The wall clock sets the flag — the thread finishes its
            // current iteration and finalizes itself. The cap is advisory
            // (owner decision 2026-12-09): the flag rises only at the hard
            // wall — cap + grace — while the loop itself notifies the
            // creature once when the advisory cap is crossed.
            if now > avatar_core::deep::hard_wall_unix(&active) {
                state.deep_cancel.store(true, Ordering::SeqCst);
            }
            return true;
        }
        if !avatar_devin::wake::pid_alive(active.pid) {
            // Parity with the local genre conductor: a dead pid alone is not
            // completion. The session is Completed only when its mandatory
            // deep_final.md exists fresh in the session workdir — otherwise
            // the history must not lie about a depth that ended early.
            let outcome = if cloud_deep_final_fresh(&state.base_dir, active.started_unix) {
                avatar_core::deep::DeepOutcome::Completed
            } else {
                append_journal(state, "глубина завершилась без обязательного deep_final.md");
                avatar_core::deep::DeepOutcome::Failed
            };
            finalize_deep(state, &active, outcome, now);
        } else if now > avatar_core::deep::hard_wall_unix(&active) {
            // The advisory cap has already passed by the grace window — this
            // kill is the honest hard wall the prompt named upfront, not a
            // surprise: the creature had cap minutes of budget plus grace
            // minutes reserved for finishing its records.
            tracing::info!(
                pid = active.pid,
                "deep hard wall (cap + grace) expired — killing tree"
            );
            kill_deep_tree(active.pid);
            finalize_deep(state, &active, avatar_core::deep::DeepOutcome::Timeout, now);
        } else {
            return true;
        }
    }

    // 2. Consumption: the creature's request becomes a session only inside
    //    the owner's budget AND only while nothing else occupies the house.
    //    Letters outrank depth — a pending letter must wake the creature in
    //    the short form first; depth never jumps the queue.
    let Some(request) = avatar_core::deep::peek_deep_request(
        state.mailbox.dir(),
        avatar_core::config::Lang::parse(&incarnation_language(state)),
    ) else {
        return false;
    };
    let has_mail = !std::fs::read_to_string(state.mailbox.path("to_devin.txt"))
        .unwrap_or_default()
        .trim()
        .is_empty();
    let house_busy = lock_active(&state.mailbox) || state.local_wake_running.load(Ordering::SeqCst);
    if has_mail || house_busy {
        return false;
    }
    let Ok(_guard) = state.wake_mutex.lock() else {
        return false;
    };
    if lock_active(&state.mailbox) || state.local_wake_running.load(Ordering::SeqCst) {
        return false;
    }

    // Consume-once whatever the outcome: a request that cannot launch must
    // not re-fire every 20 seconds forever — it becomes a recorded rejection.
    let Some(taken) = avatar_core::deep::take_deep_request(
        state.mailbox.dir(),
        avatar_core::config::Lang::parse(&incarnation_language(state)),
    ) else {
        return false;
    };
    let request = match (taken, request) {
        (Ok(taken), _) => taken,
        (Err(err), _) => {
            reject_deep(state, None, &err, now);
            return false;
        }
    };
    let _ = request; // peek was only a probe; the taken one is authoritative

    let config = match state.config.lock() {
        Ok(config) => config.clone(),
        Err(_) => return false,
    };
    let budget = avatar_core::deep::DeepBudget {
        enabled: config.deep_enabled,
        cap_minutes: config.deep_session_cap_minutes,
        sessions_per_week: config.deep_sessions_per_week,
        gap_min_hours: config.deep_gap_min_hours,
        gap_max_hours: config.deep_gap_max_hours,
    };
    let history = avatar_core::deep::load_history(&state.base_dir);
    if let Err(reason) = avatar_core::deep::budget_check(
        budget,
        &history,
        now,
        avatar_core::config::Lang::parse(&incarnation_language(state)),
    ) {
        reject_deep(state, Some(&request), &reason, now);
        return false;
    }

    // The house's truth about an interrupted previous depth, assembled once
    // for whichever mind will run: the scan is outcome-honest on its own
    // (silent after completed/killed), so both genres receive the same data
    // and each renders it in its own prompting architecture.
    let debris = avatar_core::deep::scan_interrupted_debris(&state.base_dir);

    match route_selected_model(config.selected_model.as_deref()) {
        SelectedModelRoute::Cloud(cloud_model) => {
            let Some(cli) = state.cli.as_ref() else {
                reject_deep(state, Some(&request), "devin cli недоступен", now);
                return false;
            };
            let launch_request = avatar_devin::wake::DeepWakeRequest {
                continuation: debris.clone(),
                show_enabled: config.show_bridge_enabled,
                mailbox_dir: state.mailbox.dir().to_path_buf(),
                workdir: avatar_core::deep::work_dir(&state.base_dir),
                deep_dir: state.base_dir.join("deep"),
                model: Some(cloud_model.to_string()),
                pet_name: config.pet_name.clone(),
                owner_name: config.owner_name.clone(),
                language: incarnation_language(state),
                artifacts_dir: state.mailbox.artifacts_dir(),
                sandbox_dir: config
                    .sandbox_dir
                    .clone()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| state.base_dir.join("sandbox")),
                summary: request.summary.clone(),
                plan: request.plan.clone(),
                cap_minutes: config.deep_session_cap_minutes,
                project_roots: config
                    .project_roots
                    .iter()
                    .map(std::path::PathBuf::from)
                    .collect(),
            };
            match avatar_devin::wake::launch_deep_wake(cli, &launch_request) {
                Ok(launch) => {
                    let active = avatar_core::deep::ActiveDeep {
                        pid: launch.pid,
                        started_unix: now,
                        cap_unix: now + config.deep_session_cap_minutes as u64 * 60,
                        summary: request.summary.clone(),
                        model: cloud_model.to_string(),
                        local: false,
                    };
                    if let Err(err) = avatar_core::deep::write_active(&state.base_dir, &active) {
                        tracing::error!(error = %err, "deep launched but active marker failed — killing");
                        kill_deep_tree(launch.pid);
                        reject_deep(
                            state,
                            Some(&request),
                            "дом не смог записать маркер сессии",
                            now,
                        );
                        return false;
                    }
                    state.deep_cancel.store(false, Ordering::SeqCst);
                    append_journal(state, &format!("глубина началась: {}", request.summary));
                    if let Ok(mut avatar) = state.avatar.lock() {
                        avatar.on_wake_started(now);
                        let _ = save_state(&state_path(), &avatar);
                    }
                    tracing::info!(pid = launch.pid, "deep session launched");
                    true
                }
                Err(err) => {
                    let mut history = avatar_core::deep::load_history(&state.base_dir);
                    history.record_session(avatar_core::deep::DeepSessionRecord {
                        started_unix: now,
                        ended_unix: now,
                        duration_secs: 0,
                        outcome: avatar_core::deep::DeepOutcome::Failed,
                        summary: request.summary.clone(),
                        model: cloud_model.to_string(),
                    });
                    let _ = avatar_core::deep::save_history(&state.base_dir, &history);
                    append_journal(state, &format!("глубина не смогла начаться: {err}"));
                    tracing::error!(error = %err, "deep launch failed");
                    false
                }
            }
        }
        SelectedModelRoute::Local(local_model) => launch_local_deep_session(
            state,
            LocalDeepMind::LmStudio(local_model.to_string()),
            config.selected_model.as_deref().unwrap_or(local_model),
            &request,
            config.deep_session_cap_minutes,
            now,
            debris,
        ),
        SelectedModelRoute::Embedded(embedded_model) => {
            let entry = config
                .embedded_models
                .iter()
                .find(|entry| entry.name == embedded_model)
                .cloned();
            match entry {
                Some(entry) => launch_local_deep_session(
                    state,
                    LocalDeepMind::Embedded {
                        name: embedded_model.to_string(),
                        path: PathBuf::from(entry.path),
                    },
                    config.selected_model.as_deref().unwrap_or(embedded_model),
                    &request,
                    config.deep_session_cap_minutes,
                    now,
                    debris,
                ),
                None => {
                    reject_deep(
                        state,
                        Some(&request),
                        "embedded-модель не найдена в библиотеке",
                        now,
                    );
                    false
                }
            }
        }
        SelectedModelRoute::NoModel => {
            reject_deep(state, Some(&request), "разум для глубины не выбран", now);
            false
        }
    }
}

/// Records an honest rejection: the creature reads the fate of its request
/// in the history the next wake surfaces — the door answered, even with no.
fn reject_deep(
    state: &Arc<RuntimeState>,
    request: Option<&avatar_core::deep::DeepRequest>,
    reason: &str,
    now: u64,
) {
    let summary = request
        .map(|r| r.summary.clone())
        .unwrap_or_else(|| "(нечитаемая заявка)".to_string());
    let mut history = avatar_core::deep::load_history(&state.base_dir);
    history.rejections.push(avatar_core::deep::DeepRejection {
        unix: now,
        reason: reason.to_string(),
        summary: summary.clone(),
    });
    let _ = avatar_core::deep::save_history(&state.base_dir, &history);
    append_journal(
        state,
        &format!("заявка на глубину отклонена ({reason}): {summary}"),
    );
    tracing::info!(reason, "deep request rejected");
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeepSnapshot {
    enabled: bool,
    cap_minutes: u32,
    sessions_per_week: u32,
    gap_min_hours: u32,
    gap_max_hours: u32,
    continuation_gap_hours: u32,
    sessions_last_week: usize,
    minutes_last_week: u64,
    pending_summary: Option<String>,
    pending_age_secs: Option<u64>,
    active_summary: Option<String>,
    active_elapsed_secs: Option<u64>,
    active_cap_secs: Option<u64>,
}

fn deep_snapshot(state: &Arc<RuntimeState>, config: &AppConfig) -> DeepSnapshot {
    let now = now_unix();
    let pending = avatar_core::deep::peek_deep_request(
        state.mailbox.dir(),
        avatar_core::config::Lang::parse(&config.language),
    )
    .and_then(|r| r.ok());
    let active = avatar_core::deep::read_active(&state.base_dir);
    let history = avatar_core::deep::load_history(&state.base_dir);
    let week_sessions: Vec<_> = history
        .sessions
        .iter()
        .filter(|s| now.saturating_sub(s.started_unix) < avatar_core::deep::WEEK_SECS)
        .collect();
    DeepSnapshot {
        enabled: config.deep_enabled,
        cap_minutes: config.deep_session_cap_minutes,
        sessions_per_week: config.deep_sessions_per_week,
        gap_min_hours: config.deep_gap_min_hours,
        gap_max_hours: config.deep_gap_max_hours,
        continuation_gap_hours: config.deep_continuation_gap_hours,
        sessions_last_week: week_sessions.len(),
        minutes_last_week: week_sessions.iter().map(|s| s.duration_secs / 60).sum(),
        pending_summary: pending.as_ref().map(|r| r.summary.clone()),
        pending_age_secs: pending.as_ref().map(|r| now.saturating_sub(r.created_unix)),
        active_summary: active.as_ref().map(|a| a.summary.clone()),
        active_elapsed_secs: active.as_ref().map(|a| now.saturating_sub(a.started_unix)),
        active_cap_secs: active
            .as_ref()
            .map(|a| a.cap_unix.saturating_sub(a.started_unix)),
    }
}

#[tauri::command]
fn set_deep_enabled(state: State<'_, Arc<RuntimeState>>, value: bool) -> Result<(), String> {
    let mut config = lock(&state.config)?;
    config.deep_enabled = value;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[tauri::command]
fn set_deep_budget(
    state: State<'_, Arc<RuntimeState>>,
    cap_minutes: u32,
    sessions_per_week: u32,
    gap_min_hours: u32,
    gap_max_hours: u32,
    continuation_gap_hours: u32,
) -> Result<(), String> {
    // Anti-typo rails, not policy: the ranges exist so a misplaced digit does
    // not silently become a 4000-minute session or a zero-frequency door.
    if !avatar_core::config::DEEP_CAP_MINUTES_RANGE.contains(&cap_minutes) {
        return Err(format!(
            "потолок минут вне диапазона {}..={}",
            avatar_core::config::DEEP_CAP_MINUTES_RANGE.start(),
            avatar_core::config::DEEP_CAP_MINUTES_RANGE.end()
        ));
    }
    if !avatar_core::config::DEEP_SESSIONS_PER_WEEK_RANGE.contains(&sessions_per_week) {
        return Err("сессий в неделю вне диапазона 1..=14".to_string());
    }
    if !avatar_core::config::DEEP_GAP_HOURS_RANGE.contains(&gap_min_hours)
        || !avatar_core::config::DEEP_GAP_HOURS_RANGE.contains(&gap_max_hours)
    {
        return Err("разрыв в часах вне диапазона 1..=336".to_string());
    }
    if gap_min_hours > gap_max_hours {
        return Err("минимальный разрыв больше максимального".to_string());
    }
    if !avatar_core::config::DEEP_CONTINUATION_GAP_HOURS_RANGE.contains(&continuation_gap_hours) {
        return Err("разрыв продолжения вне диапазона 1..=24".to_string());
    }
    let mut config = lock(&state.config)?;
    config.deep_session_cap_minutes = cap_minutes;
    config.deep_sessions_per_week = sessions_per_week;
    config.deep_gap_min_hours = gap_min_hours;
    config.deep_continuation_gap_hours = continuation_gap_hours;
    config.deep_gap_max_hours = gap_max_hours;
    save_config(&config_path(), &config).map_err(|err| err.to_string())
}

#[tauri::command]
fn cancel_deep_request(state: State<'_, Arc<RuntimeState>>) -> Result<(), String> {
    let path = state.mailbox.path(avatar_core::deep::REQUEST_FILE);
    if !path.exists() {
        return Err("заявки нет".to_string());
    }
    std::fs::remove_file(&path).map_err(|err| format!("не удалось отменить заявку: {err}"))?;
    append_journal(
        &state,
        "заявка на глубину отменена вручную".to_string().as_str(),
    );
    Ok(())
}

#[tauri::command]
fn interrupt_deep_session(state: State<'_, Arc<RuntimeState>>) -> Result<(), String> {
    let now = now_unix();
    let Some(active) = avatar_core::deep::read_active(&state.base_dir) else {
        return Err("глубина не идёт".to_string());
    };
    if active.local {
        state.deep_cancel_owner.store(true, Ordering::SeqCst);
        state.deep_cancel.store(true, Ordering::SeqCst);
        append_journal(&state, "стоп-кран глубины повёрнут вручную");
        return Ok(());
    }
    kill_deep_tree(active.pid);
    finalize_deep(&state, &active, avatar_core::deep::DeepOutcome::Killed, now);
    Ok(())
}

fn spawn_scheduler(state: Arc<RuntimeState>) {
    std::thread::spawn(move || {
        // The charter is seeded lazily in the wake path, not here: on a
        // first boot the incarnation language is unknown until the wizard
        // completes, and the seed must be written in THAT language.
        // ensure_charter never overwrites — an existing charter is the
        // owner's law.
        {
            let boot_due = match (state.config.lock(), state.avatar.lock()) {
                (Ok(config), Ok(avatar)) => {
                    config.free_will_enabled
                        && now_unix().saturating_sub(avatar.last_wake_unix) > 3600
                }
                _ => false,
            };
            if boot_due {
                // Grace period: firing 20s after launch collides with the owner's
                // first interaction AND the cold CUDA warmup — the app looks dead
                // for minutes. Five minutes keep the "alive at boot" spirit while
                // the owner always gets a responsive pet first.
                let path = state.mailbox.path("random_wake.txt");
                let due = (now_unix() + 300).to_string();
                let _ = avatar_core::atomic::write_atomic(&path, due.as_bytes());
                tracing::info!("startup random wake scheduled — creature was asleep over an hour");
            }
        }
        // ses28 migration: garden frames never belonged on the creature's
        // results shelf — finish their rotation once at startup.
        remove_legacy_garden_frames(&state.mailbox);
        let mut last_launch = 0u64;
        let mut wake_just_finished = false;
        let mut last_rest_tick = now_unix();
        let mut last_plant_write = 0u64;
        loop {
            std::thread::sleep(Duration::from_secs(20));
            let now = now_unix();
            // Rest recovery: on_rest was dead code for the pet's whole life,
            // so energy only ever decreased — every creature eventually
            // flatlined at 0 and lost its Curious mood forever. The scheduler
            // is the one always-alive heartbeat; rest accrues here.
            let rest_elapsed = now.saturating_sub(last_rest_tick);
            if rest_elapsed >= 60
                && let Ok(mut avatar) = state.avatar.lock()
            {
                let before = (avatar.energy, avatar.bond);
                avatar.on_rest(rest_elapsed);
                last_rest_tick = now;
                if (avatar.energy, avatar.bond) != before
                    && let Err(err) = save_state(&state_path(), &avatar)
                {
                    tracing::warn!(error = %err, "could not save avatar state after rest");
                }
            }
            // VRAM housekeeping on the same heartbeat: a diffusion server
            // nobody used for 15 minutes gives its memory back.
            avatar_local::draw::unload_if_idle(900);

            // Simulations tick on the house heartbeat, never on the
            // creature's attention: spawn/reap/stop reconciliation is the
            // whole contract of the sim-runner (ses46, phase 7).
            reconcile_sims(&state, now);

            // The garden is the one piece of the creature's inner life that
            // never sleeps: stepped on the same always-alive heartbeat,
            // fed by the pet's own state — energy drives the foragers,
            // bond orders the flock. Metrics and the SVG snapshot are
            // rewritten in place; the creature reads them at free-time
            // wakes, nothing else ever writes them.
            {
                let (energy, bond) = state
                    .avatar
                    .lock()
                    .map(|a| (a.energy, a.bond))
                    .unwrap_or((50, 50));
                let garden_path = state.mailbox.path("garden_state.json");
                // Перерождение обнуляет растение здесь, в единственном
                // владельце записи сада: consume-once маркер вместо прямой
                // перезаписи из команды — иначе тик, прочитавший старый сад
                // за миг до архивации, воскрешал бы его обратно.
                let reset_marker = state.mailbox.path("garden_reset");
                let rebirth_reset =
                    reset_marker.exists() && std::fs::remove_file(&reset_marker).is_ok();
                let mut garden = if rebirth_reset {
                    avatar_core::garden::Garden::new(now_unix())
                } else {
                    std::fs::read_to_string(&garden_path)
                        .ok()
                        .and_then(|text| {
                            serde_json::from_str::<avatar_core::garden::Garden>(&text).ok()
                        })
                        .unwrap_or_else(|| avatar_core::garden::Garden::new(now_unix()))
                };
                // Creature play is a mailbox action consumed by the house on
                // exactly one tick. Rename-aside consumption avoids losing a
                // replacement action in the read/delete gap.
                if let Some(action) = take_garden_action(&state.mailbox) {
                    let garden_lang =
                        avatar_core::config::Lang::parse(&incarnation_language(&state));
                    let outcome = match garden.apply_action(&action, garden_lang) {
                        Ok(message) => message.to_string(),
                        Err(err) => match garden_lang {
                            avatar_core::config::Lang::Ru => {
                                format!("действие сада отклонено домом: {err}")
                            }
                            avatar_core::config::Lang::En => {
                                format!("garden action rejected by the house: {err}")
                            }
                        },
                    };
                    let _ = avatar_core::atomic::write_atomic(
                        &state.mailbox.path("garden_action_result.txt"),
                        format!("{}\n{}", action.trim(), outcome).as_bytes(),
                    );
                }
                garden.step(energy as f32 / 100.0, bond as f32 / 100.0);
                if let Ok(json) = serde_json::to_string(&garden) {
                    let _ = avatar_core::atomic::write_atomic(&garden_path, json.as_bytes());
                }
                // Плоды — это результаты существа: счёт читается из витрины
                // на том же сердцебиении и входит в метрики, чтобы существо
                // знало свой урожай числом, как и весь свой сад.
                let fruit_count = state
                    .mailbox
                    .list_artifacts()
                    .len()
                    .min(avatar_core::garden::MAX_FRUITS);
                let metrics = match avatar_core::config::Lang::parse(&incarnation_language(&state))
                {
                    avatar_core::config::Lang::Ru => format!(
                        "{}, плодов на растении: {fruit_count}",
                        garden.metrics_line(avatar_core::config::Lang::Ru)
                    ),
                    avatar_core::config::Lang::En => format!(
                        "{}, fruits on the plant: {fruit_count}",
                        garden.metrics_line(avatar_core::config::Lang::En)
                    ),
                };
                let _ = avatar_core::atomic::write_atomic(
                    &state.mailbox.path("garden_metrics.txt"),
                    metrics.as_bytes(),
                );
                let svg = garden.svg_snapshot();
                let _ = avatar_core::atomic::write_atomic(
                    &state.mailbox.path("garden.svg"),
                    svg.as_bytes(),
                );
                // The widget plant is a slow organism, not an animation
                // frame: rewriting its SVG once per minute is enough and
                // keeps the 20-second heartbeat from hammering the disk.
                // При перерождении росток высаживается тем же тиком, а не
                // спустя минуту пустого подоконника.
                if now.saturating_sub(last_plant_write) >= 60 || rebirth_reset {
                    // Вид плода принадлежит существу: его рисунок читается
                    // из облика и композитится домом в момент записи. Без
                    // рисунка — ягода дома, закон единый для обоих.
                    let fruit_art = state
                        .mailbox
                        .dir()
                        .parent()
                        .and_then(avatar_core::appearance::load_fruit)
                        .and_then(|svg| avatar_core::garden::prepare_fruit_art(&svg));
                    let plant = garden
                        .plant
                        .svg_render_fruits(fruit_count, fruit_art.as_ref());
                    let _ = avatar_core::atomic::write_atomic(
                        &state.mailbox.path("plant.svg"),
                        plant.as_bytes(),
                    );
                    last_plant_write = now;
                }
            }
            // Due reminders fire exactly once and independently of free will.
            // The durable surface is active_reminder.txt (the wake pipeline
            // may overwrite from_devin.txt mid-wake; the flag survives).
            let due = avatar_core::reminders::take_due(&state.mailbox.path("reminders.json"), now);
            if !due.is_empty() {
                let text = due
                    .iter()
                    .map(|r| r.text.clone())
                    .collect::<Vec<_>>()
                    .join("; ");
                let bubble = format!("⏰ Напоминание: {text}");
                let _ = avatar_core::atomic::write_atomic(
                    &state.mailbox.path("active_reminder.txt"),
                    text.as_bytes(),
                );
                let _ = avatar_core::atomic::write_atomic(
                    &state.mailbox.path("from_devin.txt"),
                    format!(
                        "{now}
{bubble}"
                    )
                    .as_bytes(),
                );
                let _ = avatar_core::atomic::write_atomic(
                    &state.mailbox.path("status.txt"),
                    "напоминание".as_bytes(),
                );
                if let Ok(mut journal) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(state.mailbox.path("journal.md"))
                {
                    use std::io::Write as _;
                    let _ = writeln!(journal, "- {now} — {bubble}");
                }
                tracing::info!(count = due.len(), "reminders fired");
                notify_owner(&state, "Devatar — напоминание", &text);
            }
            // The deep watchdog owns its slice of the heartbeat: finalize
            // finished sessions, enforce the wall clock, consume requests
            // inside the owner's budget. It runs while the deep lock is held
            // too — depth must not starve its own housekeeper.
            deep_tick(&state, now);
            // Cloud draw orders are independent of correspondence: detect
            // them even while a wake is running, but never on the heartbeat's
            // own stack — generation belongs in its worker thread.
            draw_bridge_tick(&state);
            // Compose orders render inline inside their own tick: synthesis
            // is sub-second arithmetic, so the heartbeat can afford it.
            compose_bridge_tick(&state);
            // Show orders are instant viewer opens — same heartbeat slice.
            show_bridge_tick(&state);
            if lock_active(&state.mailbox) || state.local_wake_running.load(Ordering::SeqCst) {
                wake_just_finished = true;
                continue;
            }

            // A cloud correspondence wake leaves no thread and no marker of
            // its own — the lock simply goes quiet. That transition is the
            // completion signal: strikes reset and the memory snapshot is
            // taken, same insurance discipline the local minds get inside
            // their own threads. Honest limit: a mid-session crash of the
            // CLI is indistinguishable from a finished session in print
            // mode, and a restart of the house loses the in-flight flag —
            // both are recorded as ordinary completions.
            if state.cloud_wake_in_flight.swap(false, Ordering::SeqCst) {
                note_wake_success(&state);
                tracing::info!("cloud wake completion observed — memory snapshot taken");
            }

            let (free_will_enabled, last_wake_unix, last_user_message_unix, selected_model) = {
                match (state.config.lock(), state.avatar.lock()) {
                    (Ok(config), Ok(avatar)) => (
                        config.free_will_enabled,
                        avatar.last_wake_unix,
                        avatar.last_user_message_unix,
                        config.selected_model.clone(),
                    ),
                    _ => continue,
                }
            };
            let signal = state.mailbox.signal(free_will_enabled, now, last_wake_unix);
            let random_due = free_will_enabled && random_wake_check(&state.mailbox, now);
            let draw_due = house_notice_due(
                avatar_core::draw_bridge::trigger_path(state.mailbox.dir()).exists(),
                state.cli.is_some(),
                selected_model.as_deref(),
            );
            let compose_due = house_notice_due(
                avatar_core::compose_bridge::trigger_path(state.mailbox.dir()).exists(),
                state.cli.is_some(),
                selected_model.as_deref(),
            );
            if matches!(signal, Signal::None) && !random_due && !draw_due && !compose_due {
                continue;
            }

            // Failure backoff ladder: 30s → 120s → 600s → paused. Without it
            // a deterministic failure (broken model file, dead server) turned
            // into an instant-refire loop that burned energy to zero. A fresh
            // letter from the owner clears the strikes — new engagement
            // deserves a prompt retry.
            let failures = state.wake_failures.load(Ordering::SeqCst);
            // A finished draw or melody is a one-shot house notification, not
            // an automatic retry loop: it must not be starved forever by
            // strikes earned before the order finished. The trigger file is
            // consumed only while rendering a real cloud prompt, so bypassing
            // backoff here cannot spin the launcher.
            if failures > 0 && !draw_due && !compose_due {
                let last_failure = state.last_wake_failure_unix.load(Ordering::SeqCst);
                if last_user_message_unix > last_failure {
                    state.wake_failures.store(0, Ordering::SeqCst);
                } else if failures >= 4 {
                    continue;
                } else {
                    let backoff = match failures {
                        1 => 30,
                        2 => 120,
                        _ => 600,
                    };
                    if now.saturating_sub(last_failure) < backoff {
                        continue;
                    }
                }
            }

            let required_interval = match signal {
                Signal::Doorbell if wake_just_finished || last_launch == 0 => 0,
                Signal::Doorbell => 150,
                Signal::Alarm => 300,
                Signal::None if draw_due => 0,
                Signal::None if random_due => 300,
                Signal::None => u64::MAX,
            };
            if now.saturating_sub(last_launch) < required_interval {
                continue;
            }
            wake_just_finished = false;
            match try_launch_wake(&state) {
                WakeAttempt::Started(_) | WakeAttempt::Failed(_) => {
                    last_launch = now;
                }
                WakeAttempt::AlreadyRunning | WakeAttempt::NoCli | WakeAttempt::NoModel => {}
            }
        }
    });
}

fn draw_settings_from_config(state: &Arc<RuntimeState>) -> avatar_local::draw::DrawSettings {
    state
        .config
        .lock()
        .map(|config| avatar_local::draw::DrawSettings {
            enabled: config.image_gen_enabled,
            use_gpu: config.sd_use_gpu,
            model_path: config.sd_model_path.clone(),
            image_size: config.sd_image_size.clone(),
        })
        .unwrap_or_default()
}

/// Pet identity + workshop/notes locations for the wake pipeline, resolved
/// in one config read. The sandbox default lives under the runtime base dir;
/// the notes directory has no default — it exists only when the owner
/// explicitly opted in.
/// The language this incarnation speaks — stamped once per life, never
/// re-decided inside it: the creature talks the way its history is written.
/// A language switch in settings reaches the creature only through rebirth,
/// because the rebirth reset wipes this stamp together with the life.
///
/// Stamping rules at the first wake of a life:
/// - existing memory and no stamp (pre-i18n upgrade, or a hand-copied
///   memory folder) → "ru" honestly: the history IS Russian regardless of
///   what the owner just picked for the UI;
/// - blank slate → the owner's current `config.language` choice.
fn incarnation_language(state: &Arc<RuntimeState>) -> String {
    let stamped = state
        .avatar
        .lock()
        .map(|avatar| avatar.incarnation_language.clone())
        .unwrap_or_default();
    if !stamped.is_empty() {
        return stamped;
    }
    let has_memory = state
        .mailbox
        .path("journal.md")
        .metadata()
        .map(|meta| meta.len() > 0)
        .unwrap_or(false)
        || std::fs::read_dir(state.mailbox.path("memory"))
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false);
    let lang = if has_memory {
        "ru".to_string()
    } else {
        state
            .config
            .lock()
            .map(|config| config.language.clone())
            .unwrap_or_else(|_| "ru".to_string())
    };
    let lang = if avatar_core::config::validate_language(&lang) {
        lang
    } else {
        "ru".to_string()
    };
    if let Ok(mut avatar) = state.avatar.lock() {
        avatar.incarnation_language = lang.clone();
        if let Err(err) = save_state(&state_path(), &avatar) {
            tracing::warn!(error = %err, "could not save incarnation language stamp");
        }
    }
    lang
}

fn wake_pet_context(
    state: &Arc<RuntimeState>,
) -> (
    String,
    String,
    std::path::PathBuf,
    Option<std::path::PathBuf>,
    Option<String>,
) {
    let (name, owner, sandbox, notes, freewill) = state
        .config
        .lock()
        .map(|config| {
            (
                config.pet_name.clone(),
                config.owner_name.clone(),
                config.sandbox_dir.clone(),
                config.notes_dir.clone(),
                config.freewill_prompt.clone(),
            )
        })
        .unwrap_or_default();
    let dir = sandbox
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| state.base_dir.join("sandbox"));
    // The owner-word must be speakable inside the creature's own sentences:
    // «your друг» in an English life is a broken hybrid. An untouched stock
    // default (empty, or the Russian «друг» the config was born with) follows
    // the incarnation language; a word the owner actually chose is never
    // rewritten — the same rule the wizard seeds by.
    let lang = avatar_core::config::Lang::parse(&incarnation_language(state));
    let owner = if owner.trim().is_empty() || owner.trim() == "друг" {
        lang.default_owner_name().to_string()
    } else {
        owner
    };
    (
        name,
        owner,
        dir,
        notes.map(std::path::PathBuf::from),
        freewill,
    )
}

/// A failed wake must be VISIBLE: silently swallowing the error left the
/// letter in the mailbox with nothing in the status, so the scheduler
/// re-fired instantly forever and burned energy to zero. Write honest
/// artifacts and count the strike — the scheduler reads it for backoff.
fn note_wake_failure(state: &Arc<RuntimeState>, error: &str) {
    state.wake_failures.fetch_add(1, Ordering::SeqCst);
    state
        .last_wake_failure_unix
        .store(now_unix(), Ordering::SeqCst);
    let short: String = error.chars().take(180).collect();
    let _ = avatar_core::atomic::write_atomic(
        &state.mailbox.path("status.txt"),
        "ошибка пробуждения".as_bytes(),
    );
    let stamp = avatar_local::iso_utc_now(now_unix());
    let bubble = format!(
        "{stamp}\nЯ не смог проснуться: {short}\nПисьма не потеряны — попробую ещё раз позже."
    );
    let _ =
        avatar_core::atomic::write_atomic(&state.mailbox.path("from_devin.txt"), bubble.as_bytes());
    if let Ok(mut journal) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(state.mailbox.path("journal.md"))
    {
        use std::io::Write as _;
        let _ = writeln!(journal, "- {stamp} — пробуждение сорвалось: {short}");
    }
}

fn note_wake_success(state: &Arc<RuntimeState>) {
    state.wake_failures.store(0, Ordering::SeqCst);
    snapshot_memory(&state.mailbox);
}

/// Rolling insurance against memory degeneration: every successful wake
/// leaves a copy of the memory files in memory/.snapshots/<unix>/, newest
/// twenty kept. The creature cannot rewrite what it cannot address — the
/// dot-prefixed directory is outside every grammar and tool path it owns.
/// A rollback is a plain file copy the owner can do by hand.
fn snapshot_memory(mailbox: &Mailbox) {
    let memory_dir = mailbox.path("memory");
    let names = [
        "me.md",
        "memory.md",
        "interests.md",
        "threads.md",
        "intentions.md",
    ];
    if !names.iter().any(|name| memory_dir.join(name).exists()) {
        return;
    }
    let snap_root = memory_dir.join(".snapshots");
    let snap_dir = snap_root.join(now_unix().to_string());
    if std::fs::create_dir_all(&snap_dir).is_err() {
        return;
    }
    for name in names {
        let source = memory_dir.join(name);
        if source.exists()
            && let Ok(bytes) = std::fs::read(&source)
        {
            let _ = std::fs::write(snap_dir.join(name), bytes);
        }
    }
    // Rotate: keep the newest twenty, drop the rest. Directory names are
    // unix timestamps, so lexicographic order is chronological for the
    // ten-digit era we live in.
    let mut snaps: Vec<_> = std::fs::read_dir(&snap_root)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.file_name())).collect())
        .unwrap_or_default();
    snaps.sort();
    let excess = snaps.len().saturating_sub(20);
    for name in snaps.into_iter().take(excess) {
        let _ = std::fs::remove_dir_all(snap_root.join(name));
    }
}

fn launch_local_wake(state: &Arc<RuntimeState>, model_name: &str) -> WakeAttempt {
    state.local_wake_running.store(true, Ordering::SeqCst);
    let now = now_unix();
    if let Ok(mut avatar) = state.avatar.lock() {
        avatar.on_wake_started(now);
        if let Err(err) = save_state(&state_path(), &avatar) {
            tracing::warn!(error = %err, "could not save avatar state after wake");
        }
    }
    let thread_state = state.clone();
    let model = model_name.to_string();
    std::thread::spawn(move || {
        let lm_url = thread_state
            .config
            .lock()
            .map(|config| config.lmstudio_url.clone())
            .unwrap_or_else(|_| "http://localhost:1234".to_string());
        let lm_client = LmStudioClient::new(&lm_url);
        let draw_settings = draw_settings_from_config(&thread_state);
        let (pet_name, owner_name, sandbox_dir, notes_dir, freewill) =
            wake_pet_context(&thread_state);
        let exec_enabled = thread_state
            .config
            .lock()
            .map(|config| config.exec_enabled)
            .unwrap_or(false);
        let mcp_servers: Vec<avatar_core::config::McpServerEntry> = thread_state
            .config
            .lock()
            .map(|config| {
                config
                    .mcp_servers
                    .iter()
                    .filter(|server| server.enabled && !server.command.trim().is_empty())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let project_roots: Vec<std::path::PathBuf> = thread_state
            .config
            .lock()
            .map(|config| {
                config
                    .project_roots
                    .iter()
                    .map(std::path::PathBuf::from)
                    .collect()
            })
            .unwrap_or_default();
        let pet = avatar_local::PetContext {
            pet_name: &pet_name,
            owner_name: &owner_name,
            sandbox_dir: &sandbox_dir,
            notes_dir: notes_dir.as_deref(),
            freewill_prompt: freewill.as_deref(),
            has_cloud_backup: thread_state.cli.is_some(),
            // LM Studio minds can be large — the owner's opt-in decides here.
            allow_exec: exec_enabled,
            exec_timeout_secs: avatar_local::exec::SHORT_EXEC_TIMEOUT_SECS,

            allow_deep: thread_state
                .config
                .lock()
                .map(|config| config.deep_enabled)
                .unwrap_or(false),
            allow_show: thread_state
                .config
                .lock()
                .map(|config| config.show_bridge_enabled)
                .unwrap_or(false),
            // Eyes are proven, not assumed: LM Studio metadata first, then a
            // real one-pixel inference probe; only semantic verdicts cache.
            has_vision: lm_client
                .detect_vision_capability(&model, &thread_state.mailbox.path("vision_cache.json")),
            allow_mcp: true,
            mcp_servers: &mcp_servers,
            project_roots: &project_roots,
            lang: avatar_core::config::Lang::parse(&incarnation_language(&thread_state)),
        };
        let outcome = avatar_local::run_local_wake(
            &lm_client,
            &thread_state.mailbox,
            &model,
            &draw_settings,
            &pet,
        );
        match outcome {
            Ok(done) => {
                note_wake_success(&thread_state);
                tracing::info!(status = %done.status, "local wake completed");
            }
            Err(err) => {
                tracing::error!(error = %err, "local wake failed");
                note_wake_failure(&thread_state, &err.to_string());
            }
        }
        thread_state
            .local_wake_running
            .store(false, Ordering::SeqCst);
    });
    WakeAttempt::Started(0)
}

fn launch_embedded_wake(state: &Arc<RuntimeState>, model_name: &str) -> WakeAttempt {
    let entry = state.config.lock().ok().and_then(|config| {
        config
            .embedded_models
            .iter()
            .find(|entry| entry.name == model_name)
            .cloned()
    });
    let Some(entry) = entry else {
        return WakeAttempt::Failed(format!("embedded model '{model_name}' not in library"));
    };
    let model_path = PathBuf::from(&entry.path);
    if !model_path.exists() {
        return WakeAttempt::Failed(format!("model file lost: {}", entry.path));
    }
    state.local_wake_running.store(true, Ordering::SeqCst);
    let now = now_unix();
    if let Ok(mut avatar) = state.avatar.lock() {
        avatar.on_wake_started(now);
        if let Err(err) = save_state(&state_path(), &avatar) {
            tracing::warn!(error = %err, "could not save avatar state after wake");
        }
    }
    let thread_state = state.clone();
    let model = model_name.to_string();
    std::thread::spawn(move || {
        let outcome = run_embedded_pipeline(&thread_state, &model_path, &model);
        match outcome {
            Ok(()) => note_wake_success(&thread_state),
            Err(err) => {
                tracing::error!(error = %err, "embedded wake failed");
                note_wake_failure(&thread_state, &err);
            }
        }
        thread_state
            .local_wake_running
            .store(false, Ordering::SeqCst);
    });
    WakeAttempt::Started(0)
}

/// Bring the embedded brain up and hold through the cold load. Shared by the
/// wake pipeline and the startup warmup: the whole sequence is serialized on
/// embedded_warm because the warm wait is deliberately lock-free per-server —
/// without it a concurrent caller would probe a half-loaded server as
/// not-serving and kill it mid-load.
fn warm_embedded_server(
    state: &Arc<RuntimeState>,
    model_path: &std::path::Path,
) -> Result<(), String> {
    let _warm = state
        .embedded_warm
        .lock()
        .map_err(|_| "embedded warm lock poisoned".to_string())?;
    let gpu_pref = state
        .config
        .lock()
        .map(|config| config.gpu_backend.clone())
        .unwrap_or_else(|_| "auto".to_string());
    let backend = detect_backend(&gpu_pref, &state.base_dir);
    let exe = ensure_runtime(&state.base_dir, backend)
        .map_err(|err| format!("runtime acquisition failed: {err}"))?;
    let log_path = state.base_dir.join("wakes").join("embedded-server.log");
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Spawn under the mutex (fast), warm-wait WITHOUT it (up to 240s of cuda
    // cold load must not freeze every other command touching the server),
    // then finalize under the mutex again.
    let (already_serving, port) = {
        let mut server = state
            .embedded_server
            .lock()
            .map_err(|_| "embedded server lock poisoned".to_string())?;
        let ctx_size = resolve_embedded_ctx_size(state, model_path);
        let serving = server
            .ensure_running(&exe, model_path, backend, &log_path, ctx_size)
            .map_err(|err| format!("embedded server failed: {err}"))?;
        (serving, server.port())
    };
    if !already_serving {
        let ready = avatar_local::server::EmbeddedServer::wait_http_ready(
            port,
            std::time::Duration::from_secs(240),
        );
        let mut server = state
            .embedded_server
            .lock()
            .map_err(|_| "embedded server lock poisoned".to_string())?;
        server
            .finish_spawn(ready)
            .map_err(|err| format!("embedded server failed: {err}"))?;
    }
    Ok(())
}

/// Warm the creature's brains in the background right when the app starts (or
/// when the brain choice changes): a pet whose mind is already hot answers in
/// seconds when the first wake fires, instead of looking dead through minutes
/// of cold model load — the exact first-impression failure the lazy start
/// produced. Both servers probe before spawning, so repeat calls are cheap
/// no-ops; failures only log, the wake path retries them lazily as before.
fn warm_servers(state: &Arc<RuntimeState>) {
    let embedded_target = state.config.lock().ok().and_then(|config| {
        let model = config.selected_model.clone()?;
        let name = embedded_model_name(&model)?;
        config
            .embedded_models
            .iter()
            .find(|entry| entry.name == name)
            .cloned()
    });
    if let Some(entry) = embedded_target {
        let model_path = PathBuf::from(&entry.path);
        if model_path.exists() {
            let thread_state = state.clone();
            std::thread::spawn(move || {
                if let Err(err) = warm_embedded_server(&thread_state, &model_path) {
                    tracing::warn!(error = %err, "embedded warmup failed");
                }
            });
        }
    }
    // No sd-server warmup here on purpose: diffusion is lazy now. A pet that
    // never draws must never pay gigabytes of VRAM for the mere possibility,
    // and under a cloud brain the local generator is usually irrelevant.
    // The first draw order starts the server and honestly waits for it.
}

fn run_embedded_pipeline(
    state: &Arc<RuntimeState>,
    model_path: &std::path::Path,
    model_name: &str,
) -> Result<(), String> {
    warm_embedded_server(state, model_path)?;
    let base_url = state
        .embedded_server
        .lock()
        .map(|server| server.base_url())
        .map_err(|_| "embedded server lock poisoned".to_string())?;
    let client = LmStudioClient::new(&base_url);
    let draw_settings = draw_settings_from_config(state);
    let (pet_name, owner_name, sandbox_dir, notes_dir, freewill) = wake_pet_context(state);
    let (mcp_embedded_enabled, mcp_servers) = state
        .config
        .lock()
        .map(|config| {
            let servers: Vec<avatar_core::config::McpServerEntry> = if config.mcp_embedded_enabled {
                config
                    .mcp_servers
                    .iter()
                    .filter(|server| server.enabled && !server.command.trim().is_empty())
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            (config.mcp_embedded_enabled, servers)
        })
        .unwrap_or((false, Vec::new()));
    let project_roots: Vec<std::path::PathBuf> = state
        .config
        .lock()
        .map(|config| {
            config
                .project_roots
                .iter()
                .map(std::path::PathBuf::from)
                .collect()
        })
        .unwrap_or_default();
    let pet = avatar_local::PetContext {
        pet_name: &pet_name,
        owner_name: &owner_name,
        sandbox_dir: &sandbox_dir,
        notes_dir: notes_dir.as_deref(),
        freewill_prompt: freewill.as_deref(),
        has_cloud_backup: state.cli.is_some(),
        // Embedded minds are the small ones by the law of the house: exec is
        // inexpressible for them no matter what the owner toggled — a 2-4B
        // brain with shell access is a hazard the grammar simply never names.
        allow_exec: false,
        exec_timeout_secs: avatar_local::exec::SHORT_EXEC_TIMEOUT_SECS,

        allow_deep: state
            .config
            .lock()
            .map(|config| config.deep_enabled)
            .unwrap_or(false),
        allow_show: state
            .config
            .lock()
            .map(|config| config.show_bridge_enabled)
            .unwrap_or(false),
        has_vision: avatar_local::server::EmbeddedServer::find_mmproj(model_path).is_some(),
        // Embedded MCP is owner opt-in: the protocol is technically the same
        // as LM Studio, but the safety evidence is model-size dependent and
        // therefore the door stays closed unless the owner explicitly opens it.
        allow_mcp: mcp_embedded_enabled,
        mcp_servers: &mcp_servers,
        project_roots: &project_roots,
        lang: avatar_core::config::Lang::parse(&incarnation_language(state)),
    };
    avatar_local::run_local_wake(&client, &state.mailbox, model_name, &draw_settings, &pet)
        .map_err(|err| err.to_string())?;
    tracing::info!(model = model_name, "embedded wake completed");
    Ok(())
}

fn dot(rgba: &mut [u8], size: usize, x: f32, y: f32, radius: f32, color: [u8; 4]) {
    for dy in -4..4 {
        for dx in -4..4 {
            let px = x + dx as f32;
            let py = y + dy as f32;
            if px < 0.0 || py < 0.0 {
                continue;
            }
            let distance2 = (px - x).powi(2) + (py - y).powi(2);
            if distance2 <= radius * radius {
                let ix = px.round() as usize;
                let iy = py.round() as usize;
                if ix < size && iy < size {
                    let offset = (iy * size + ix) * 4;
                    rgba[offset..offset + 4].copy_from_slice(&color);
                }
            }
        }
    }
}

fn creature_icon() -> tauri::image::Image<'static> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    let center = 15.5f32;
    for index in 0..16 {
        let angle = index as f32 / 16.0 * std::f32::consts::TAU;
        dot(
            &mut rgba,
            size,
            center + angle.cos() * 11.0,
            center + angle.sin() * 11.0,
            2.0,
            [120, 170, 230, 255],
        );
    }
    dot(
        &mut rgba,
        size,
        center - 4.5,
        center - 2.0,
        1.6,
        [255, 255, 255, 255],
    );
    dot(
        &mut rgba,
        size,
        center + 4.5,
        center - 2.0,
        1.6,
        [255, 255, 255, 255],
    );
    tauri::image::Image::new_owned(rgba, size as u32, size as u32)
}

fn setup_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let toggle = MenuItem::with_id(app, "toggle", "Показать / скрыть", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let menu = Menu::new(app)?;
    menu.append(&toggle)?;
    menu.append(&quit)?;

    TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .icon(creature_icon())
        .tooltip("Devatar")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "quit" => {
                shutdown_all(app.app_handle());
                app.exit(0);
            }
            "toggle" => {
                if let Some(window) = app.get_webview_window("main") {
                    if window.is_visible().unwrap_or(true) {
                        let _ = window.hide();
                    } else {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
            }
            _ => {}
        })
        .build(app)?;
    app.manage(menu);
    Ok(())
}

fn main() {
    tracing_subscriber::fmt().init();
    let runtime = match build_runtime() {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("Devatar cannot start: {err}");
            std::process::exit(1);
        }
    };
    let scheduler_runtime = runtime.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .manage(runtime)
        .invoke_handler(tauri::generate_handler![
            send_message,
            get_snapshot,
            list_models,
            set_model,
            set_free_will,
            set_exec_enabled,
            set_show_bridge_enabled,
            set_notifications_enabled,
            set_mcp_embedded_enabled,
            upsert_mcp_server,
            remove_mcp_server,
            add_project_root,
            remove_project_root,
            pick_project_root,
            pick_embedded_model,
            set_gpu_backend,
            revert_appearance,
            reset_appearance_default,
            complete_first_run,
            set_freewill_prompt,
            set_pet_name,
            set_owner_name,
            set_language,
            restart_brain,
            set_artifacts_dir,
            set_sandbox_dir,
            set_notes_dir,
            set_cloud_model,
            set_embedded_ctx_size,
            set_sd_image_size,
            embedded_context_info,
            handoff_to_cloud,
            dismiss_cloud_handoff,
            mark_bubble_seen,
            read_plant_svg,
            migrate_artifacts,
            hide_window,
            quit_application,
            open_artifact_window,
            open_deep_progress_window,
            read_deep_progress,
            list_artifact_files,
            read_artifact,
            read_artifact_binary,
            artifact_full_path,
            open_artifact_in_explorer,
            delete_artifact,
            open_settings_window,
            close_child_window,
            ui_debug_log,
            set_brain_source,
            set_lmstudio_url,
            mark_artifacts_seen,
            dismiss_reminder,
            cursor_position,
            drag_tick,
            open_external_url,
            detect_gpu_capabilities,
            runtime_status,
            start_runtime_download,
            start_embedded_model_download,
            embedded_model_statuses,
            cancel_download,
            list_downloads,
            pick_models_dir,
            pick_folder,
            set_models_dir,
            scan_models_dir,
            add_embedded_models,
            sd_runtime_status,
            start_sd_runtime_download,
            scan_sd_models,
            start_sd_model_download,
            sd_image_settings,
            set_image_gen_enabled,
            set_sd_use_gpu,
            set_sd_model_path,
            cancel_deep_request,
            interrupt_deep_session,
            set_deep_enabled,
            set_deep_budget,
        ])
        .setup(move |app| {
            setup_tray(app)?;
            if let Some(state) = app.try_state::<Arc<RuntimeState>>()
                && let Ok(mut slot) = state.app_handle.lock()
            {
                *slot = Some(app.handle().clone());
            }
            spawn_scheduler(scheduler_runtime);
            if let Some(state) = app.try_state::<Arc<RuntimeState>>() {
                warm_servers(state.inner());
            }
            let wizard_pending = app
                .try_state::<Arc<RuntimeState>>()
                .and_then(|state| state.config.lock().ok().map(|c| c.first_run_completed))
                == Some(false);
            if wizard_pending {
                let _ = create_settings_window(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Devatar");
}

/// Global cursor position in physical screen pixels — the creature's eyes
/// follow the cursor everywhere, even when it hovers other windows. The
/// widget window itself provides the OS-level query (GetCursorPos on
/// Windows), which works regardless of focus.
#[tauri::command]
fn cursor_position(app: AppHandle) -> Result<(f64, f64), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window missing".to_string())?;
    let pos = window
        .cursor_position()
        .map_err(|err| format!("cursor position unavailable: {err}"))?;
    Ok((pos.x, pos.y))
}

/// One tick of the manual window drag. Tauri's start_dragging (the
/// HTCAPTION trick) provably does not move this transparent always-on-top
/// window on Windows — the press reaches the page and the invoke fires, but
/// the window stays put even with real OS input. So the frontend anchors
/// the drag (cursor + window position at press time) and polls this command
/// while the button is held: it reads the true OS cursor — which keeps
/// tracking even outside the window, where mousemove events stop — and puts
/// the window at anchor + total cursor delta. Anchored, not incremental, so
/// no rounding error accumulates across ticks.
#[tauri::command]
fn drag_tick(
    app: AppHandle,
    anchor_cursor_x: f64,
    anchor_cursor_y: f64,
    anchor_window_x: i32,
    anchor_window_y: i32,
) -> Result<bool, String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window missing".to_string())?;
    let pos = window
        .cursor_position()
        .map_err(|err| format!("cursor position unavailable: {err}"))?;
    // The OS is the only truthful source for the button state: pointerup
    // outside the window may never reach the page, and without this check a
    // missed release glues the window to the cursor forever.
    let held = left_button_held();
    if held {
        let _ = window.set_position(tauri::PhysicalPosition::new(
            anchor_window_x + (pos.x - anchor_cursor_x).round() as i32,
            anchor_window_y + (pos.y - anchor_cursor_y).round() as i32,
        ));
    }
    Ok(held)
}

#[cfg(target_os = "windows")]
fn left_button_held() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16) & 0x8000 != 0 }
}

#[cfg(not(target_os = "windows"))]
fn left_button_held() -> bool {
    // No OS-level query wired up yet — the pointerup/pointercancel/blur
    // listeners in the frontend end the drag instead.
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_model_route_never_promotes_empty_or_broken_to_cloud() {
        for model in [
            None,
            Some(""),
            Some("   "),
            Some("bad model"),
            Some("../escape"),
            Some("local:"),
            Some("local:bad model"),
            Some("embedded:"),
            Some("embedded:bad name"),
        ] {
            assert_eq!(
                route_selected_model(model),
                SelectedModelRoute::NoModel,
                "broken selection must not become a cloud brain: {model:?}"
            );
        }
    }

    #[test]
    fn selected_model_route_accepts_only_explicit_cloud_ids_for_cloud() {
        assert_eq!(
            route_selected_model(Some("swe-2.1-max")),
            SelectedModelRoute::Cloud("swe-2.1-max")
        );
        assert_eq!(
            route_selected_model(Some("local:gemma-3-4b")),
            SelectedModelRoute::Local("gemma-3-4b")
        );
        assert_eq!(
            route_selected_model(Some("embedded:gemma-3-4b-q4")),
            SelectedModelRoute::Embedded("gemma-3-4b-q4")
        );
    }

    #[test]
    fn utf8_prefix_never_splits_cyrillic() {
        // Cyrillic is two bytes per char — a naive byte slice panics here,
        // and B-14 taught the project what that costs inside a wake.
        let text = "звёзды и туманности";
        for budget in 0..text.len() {
            let prefix = utf8_prefix(text, budget);
            assert!(prefix.len() <= budget);
            assert!(text.starts_with(prefix));
        }
        assert_eq!(utf8_prefix(text, 9999), text);
        assert_eq!(utf8_prefix("ascii", 3), "asc");
    }

    #[test]
    fn garden_action_consume_once_and_recovers_processing() {
        let root = std::env::temp_dir().join(format!("garden-action-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mailbox = Mailbox::new(root.clone()).expect("mailbox");
        std::fs::write(mailbox.path("garden_action.txt"), "water").expect("write action");
        assert_eq!(take_garden_action(&mailbox).as_deref(), Some("water"));
        assert_eq!(take_garden_action(&mailbox), None, "action must not replay");

        // Crash-after-rename recovery: the processing file is consumed first,
        // while a fresh queued action survives for the following tick.
        std::fs::write(mailbox.path("garden_action.processing"), "feed").expect("stale");
        std::fs::write(mailbox.path("garden_action.txt"), "disturb").expect("fresh");
        assert_eq!(take_garden_action(&mailbox).as_deref(), Some("feed"));
        assert_eq!(take_garden_action(&mailbox).as_deref(), Some("disturb"));
        assert_eq!(take_garden_action(&mailbox), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn draw_notice_requires_trigger_cli_and_cloud_route() {
        assert!(house_notice_due(true, true, Some("swe-2.1-max")));
        assert!(!house_notice_due(false, true, Some("swe-2.1-max")));
        assert!(!house_notice_due(true, false, Some("swe-2.1-max")));
        assert!(!house_notice_due(true, true, Some("local:gemma-3-4b")));
        assert!(!house_notice_due(
            true,
            true,
            Some("embedded:gemma-3-4b-q4")
        ));
        assert!(!house_notice_due(true, true, None));
    }

    #[test]
    fn draw_bridge_failure_preserves_request_identity() {
        let consumed = avatar_core::draw_bridge::ConsumedDrawRequest {
            request: Ok(avatar_core::draw_bridge::DrawRequest {
                prompt: "a small glowing culture".to_string(),
                created_unix: 777,
            }),
            interrupted: true,
        };
        let result = draw_bridge_failure(&consumed, "house restarted".to_string(), now_unix());
        assert_eq!(
            result.outcome,
            avatar_core::draw_bridge::DrawOutcome::Failed
        );
        assert_eq!(result.prompt, "a small glowing culture");
        assert_eq!(result.created_unix, 777);
        assert_eq!(result.error.as_deref(), Some("house restarted"));
        assert!(result.artifact.is_none());
    }

    #[test]
    fn matching_committed_draw_result_requires_same_order_identity() {
        let root = std::env::temp_dir().join(format!("draw-match-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("mailbox");
        let request = avatar_core::draw_bridge::DrawRequest {
            prompt: "a petri dish lantern".to_string(),
            created_unix: 900,
        };
        let result = avatar_core::draw_bridge::DrawResult {
            outcome: avatar_core::draw_bridge::DrawOutcome::Completed,
            prompt: request.prompt.clone(),
            artifact: Some("901-cloud-draw.png".to_string()),
            error: None,
            created_unix: request.created_unix,
            started_unix: 901,
            finished_unix: 930,
            duration_secs: 29,
        };
        avatar_core::draw_bridge::write_draw_result(&root, &result).expect("result");
        assert_eq!(
            matching_committed_draw_result(&root, &request, avatar_core::config::Lang::Ru),
            Some(result.clone())
        );
        let mut other = request.clone();
        other.created_unix = 901;
        assert_eq!(
            matching_committed_draw_result(&root, &other, avatar_core::config::Lang::Ru),
            None
        );
        let mut other = request;
        other.prompt = "another prompt".to_string();
        assert_eq!(
            matching_committed_draw_result(&root, &other, avatar_core::config::Lang::Ru),
            None
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cloud_handoff_roundtrip_reads_marker() {
        let root = std::env::temp_dir().join(format!("handoff-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mailbox = Mailbox::new(root.clone()).expect("mailbox");
        let payload = serde_json::json!({
            "summary": "не смог построить отчёт",
            "mail": "сделай отчёт",
            "created_unix": 123u64,
        });
        std::fs::write(mailbox.path("cloud_handoff.json"), payload.to_string()).expect("write");
        let snap = read_cloud_handoff(&mailbox).expect("marker must read");
        assert_eq!(snap.summary, "не смог построить отчёт");
        assert_eq!(snap.created_unix, 123);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cloud_handoff_missing_or_empty_is_none() {
        let root = std::env::temp_dir().join(format!("handoff-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mailbox = Mailbox::new(root.clone()).expect("mailbox");
        assert!(read_cloud_handoff(&mailbox).is_none());
        std::fs::write(
            mailbox.path("cloud_handoff.json"),
            serde_json::json!({"summary": "  ", "mail": "", "created_unix": 0}).to_string(),
        )
        .expect("write");
        assert!(read_cloud_handoff(&mailbox).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cloud_deep_final_freshness_follows_session_start() {
        let root = std::env::temp_dir().join(format!("deepfinal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = avatar_core::deep::work_dir(&root);
        std::fs::create_dir_all(&work).expect("workdir");

        // No file at all — never fresh.
        assert!(!cloud_deep_final_fresh(&root, 1000));

        // A final written before this session started must not complete it:
        // use an old start time in the future relative to the write, so the
        // mtime predates the session start.
        std::fs::write(work.join("deep_final.md"), "итог").expect("write");
        let now = now_unix();
        assert!(cloud_deep_final_fresh(&root, now.saturating_sub(10)));
        assert!(
            !cloud_deep_final_fresh(&root, now + 3600),
            "a final older than the session start is stale"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn mcp_entry(name: &str) -> avatar_core::config::McpServerEntry {
        avatar_core::config::McpServerEntry {
            name: name.to_string(),
            command: "server.exe".to_string(),
            args: Vec::new(),
            enabled: true,
            tool_allowlist: Vec::new(),
        }
    }

    fn validate_new(
        name: &str,
        command: &str,
        existing: &[avatar_core::config::McpServerEntry],
    ) -> Result<avatar_core::config::McpServerEntry, String> {
        validate_mcp_server_entry(None, name, command, &[], true, &[], existing)
    }

    #[test]
    fn mcp_validation_accepts_an_honest_entry() {
        let entry = validate_new("files", "npx", &[]).expect("valid entry");
        assert_eq!(entry.name, "files");
        assert_eq!(entry.command, "npx");
        assert!(entry.enabled);
    }

    #[test]
    fn mcp_validation_rejects_empty_name_and_command() {
        assert!(validate_new("   ", "npx", &[]).is_err());
        assert!(validate_new("files", "  ", &[]).is_err());
    }

    #[test]
    fn mcp_validation_rejects_names_without_grammar_spelling() {
        // Cyrillic-only flattens to a run of underscores trimmed to nothing —
        // such a server could never contribute a single tool.
        assert!(validate_new("сервер", "npx", &[]).is_err());
        assert!(validate_new("!!!", "npx", &[]).is_err());
        // Overlong: the 48-char budget must hold mcp_<server>_<tool>, and
        // a 44-char flattened server leaves no room for any tool at all.
        assert!(validate_new(&"a".repeat(44), "npx", &[]).is_err());
        assert!(validate_new(&"a".repeat(42), "npx", &[]).is_ok());
    }

    #[test]
    fn mcp_validation_rejects_namespace_collisions_not_just_duplicates() {
        let existing = vec![mcp_entry("My Files")];
        // Exact duplicate — caught by the same flattened comparison.
        assert!(validate_new("My Files", "npx", &existing).is_err());
        // Different raw spelling, same flattened namespace — the merge-time
        // shadowing the editor exists to prevent.
        assert!(validate_new("my-files", "npx", &existing).is_err());
        // A genuinely different namespace passes.
        assert!(validate_new("beta", "npx", &existing).is_ok());
    }

    #[test]
    fn mcp_validation_replacement_skips_only_itself() {
        let existing = vec![mcp_entry("alpha"), mcp_entry("beta")];
        // Editing alpha without renaming must not collide with itself.
        let kept =
            validate_mcp_server_entry(Some("alpha"), "alpha", "npx", &[], true, &[], &existing);
        assert!(kept.is_ok(), "self-replacement must pass: {kept:?}");
        // Renaming alpha onto beta's namespace is still a collision.
        let stolen =
            validate_mcp_server_entry(Some("alpha"), "beta", "npx", &[], true, &[], &existing);
        assert!(stolen.is_err());
    }

    #[test]
    fn mcp_validation_trims_and_drops_empty_list_items() {
        let entry = validate_mcp_server_entry(
            None,
            " files ",
            " npx ",
            &["--yes".to_string(), "  ".to_string(), "-y".to_string()],
            false,
            &[" read ".to_string(), String::new()],
            &[],
        )
        .expect("valid");
        assert_eq!(entry.name, "files");
        assert_eq!(entry.command, "npx");
        assert_eq!(entry.args, vec!["--yes".to_string(), "-y".to_string()]);
        assert_eq!(entry.tool_allowlist, vec!["read".to_string()]);
        assert!(!entry.enabled);
    }

    #[test]
    fn project_root_validation_requires_existing_directory() {
        let dir = std::env::temp_dir().join(format!("proot-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("file.txt");
        std::fs::write(&file, "x").unwrap();

        let dir_str = dir.to_string_lossy().to_string();
        assert_eq!(
            validate_project_root(&dir_str, &[]).expect("valid dir"),
            dir_str
        );
        assert!(validate_project_root("", &[]).is_err());
        assert!(validate_project_root("   ", &[]).is_err());
        assert!(
            validate_project_root(&file.to_string_lossy(), &[])
                .expect_err("file rejected")
                .contains("папкой")
        );
        assert!(
            validate_project_root("Z:\\no-such-path-here", &[])
                .expect_err("missing rejected")
                .contains("не существует")
        );

        // Dedupe is spelling-insensitive: trailing slashes, slash direction
        // and case all fold into one key, because Windows sees one folder.
        let existing = vec![dir_str.clone()];
        let slashed = format!("{dir_str}/");
        assert!(
            validate_project_root(&slashed, &existing)
                .expect_err("dup rejected")
                .contains("уже в списке")
        );
        let upper = dir_str.to_uppercase();
        assert!(validate_project_root(&upper, &existing).is_err());
        let key_a = project_root_key("F:\\Devatar\\");
        let key_b = project_root_key("f:/devatar");
        assert_eq!(key_a, key_b);

        // Removal matching uses the same key — a stored root is found
        // however the owner retypes it.
        assert_eq!(
            project_root_key("F:\\Devatar"),
            project_root_key("f:/DEVATAR/")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
