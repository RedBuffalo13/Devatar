//! Image generation for the agent loop: the mind orders a `draw`, Rust runs
//! the real diffusion through a managed sd-server (stable-diffusion.cpp).
//! The model never claims a picture exists — Rust either saves real PNG bytes
//! or reports the failure honestly.

use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DEFAULT_MODEL: &str = "F:/LMS/models/second-state/stable-diffusion-v1-5/stable-diffusion-v1-5-pruned-emaonly-Q4_0.gguf";

fn probe_port(port: u16) -> bool {
    ureq::get(format!("http://127.0.0.1:{port}/v1/models"))
        .call()
        .is_ok()
}

/// Image-generation knobs the house reads from config once per wake. Drawn
/// into draw.rs so every generation path honours the same switches.
#[derive(Clone, Debug, Default)]
pub struct DrawSettings {
    pub enabled: bool,
    pub use_gpu: bool,
    pub model_path: Option<String>,
    /// "WxH" canvas for generation — None falls back to 512x512 at the
    /// request site so a default-constructed settings never emits garbage.
    pub image_size: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SdBackend {
    Cpu,
    Vulkan,
    Cuda,
}

impl SdBackend {
    pub fn name(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Vulkan => "vulkan",
            Self::Cuda => "cuda",
        }
    }
}

fn sd_runtime_root() -> Option<PathBuf> {
    let base = std::env::var("APPDATA").ok()?;
    Some(PathBuf::from(base).join("devatar").join("sd-runtime"))
}

fn backend_exe(root: &std::path::Path, backend: SdBackend) -> Option<PathBuf> {
    let exe = root.join(backend.name()).join("sd-server.exe");
    exe.exists().then_some(exe)
}

/// Which sd.cpp backends are installed. The legacy flat layout
/// (sd-runtime/sd-server.exe, pre-backend-split) counts as vulkan — that is
/// what the ses10 spike downloaded.
pub fn installed_backends() -> Vec<SdBackend> {
    let mut out = Vec::new();
    let Some(root) = sd_runtime_root() else {
        return out;
    };
    for backend in [SdBackend::Cpu, SdBackend::Vulkan, SdBackend::Cuda] {
        if backend_exe(&root, backend).is_some() {
            out.push(backend);
        }
    }
    if !out.contains(&SdBackend::Vulkan) && root.join("sd-server.exe").exists() {
        out.push(SdBackend::Vulkan);
    }
    out
}

/// Resolve the exe for a draw: GPU on → cuda > vulkan > cpu; GPU off → cpu only
/// (vulkan/cuda builds cannot honour a cpu-only request).
fn runtime_exe(use_gpu: bool) -> Option<(PathBuf, SdBackend)> {
    let root = sd_runtime_root()?;
    let order: &[SdBackend] = if use_gpu {
        &[SdBackend::Cuda, SdBackend::Vulkan, SdBackend::Cpu]
    } else {
        &[SdBackend::Cpu]
    };
    for backend in order {
        if let Some(exe) = backend_exe(&root, *backend) {
            return Some((exe, *backend));
        }
    }
    if use_gpu {
        let legacy = root.join("sd-server.exe");
        if legacy.exists() {
            return Some((legacy, SdBackend::Vulkan));
        }
    }
    None
}

/// Model resolution chain: config sd_model_path > env DEVATAR_SD_MODEL > pinned default.
/// The full resolution chain as displayable value — the settings UI shows
/// exactly what the draw path would use.
pub fn resolve_model_path(settings: &DrawSettings) -> String {
    model_path(settings)
}

fn model_path(settings: &DrawSettings) -> String {
    if let Some(path) = settings
        .model_path
        .as_deref()
        .filter(|p| !p.trim().is_empty())
    {
        return path.to_string();
    }
    std::env::var("DEVATAR_SD_MODEL")
        .ok()
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_MODEL.to_string())
}

/// Managed diffusion server. The old design spawned detached and forgot the
/// child handle: a fixed port, no way to stop the right process, gigabytes of
/// VRAM held forever, and a model/GPU change silently ignored because the
/// probe only asked "is ANY server answering". The managed server instead:
/// owns its child handle (kill-on-close job underneath), picks a dynamic
/// port, restarts when the config key changes, and unloads after 15 idle
/// minutes — a pet that drew one picture at noon must not hold the GPU at
/// midnight.
pub struct SdServer {
    child: Option<Child>,
    active_key: Option<String>,
    port: u16,
    last_used_unix: u64,
}

impl Default for SdServer {
    fn default() -> Self {
        Self::new()
    }
}

impl SdServer {
    pub const fn new() -> Self {
        Self {
            child: None,
            active_key: None,
            port: 0,
            last_used_unix: 0,
        }
    }

    /// Everything that legitimately requires a respawn, in one comparable
    /// string: backend build, model file, and the gpu switch that picks
    /// which backend family is even eligible.
    fn config_key(settings: &DrawSettings, backend: SdBackend) -> String {
        format!(
            "{}|{}|gpu={}",
            backend.name(),
            model_path(settings),
            settings.use_gpu
        )
    }

    fn child_alive(&mut self) -> bool {
        match self.child.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.active_key = None;
    }

    fn touch(&mut self) {
        self.last_used_unix = avatar_core::now_unix();
    }

    fn ensure_running(
        &mut self,
        settings: &DrawSettings,
        lang: avatar_core::config::Lang,
    ) -> Result<(), String> {
        let (exe, backend) = runtime_exe(settings.use_gpu).ok_or_else(|| {
            if settings.use_gpu {
                "sd runtime not installed".to_string()
            } else {
                match lang {
                    avatar_core::config::Lang::Ru => {
                        "sd cpu runtime not installed (GPU отключён в настройках)".to_string()
                    }
                    avatar_core::config::Lang::En => {
                        "sd cpu runtime not installed (GPU disabled in settings)".to_string()
                    }
                }
            }
        })?;
        let key = Self::config_key(settings, backend);
        if self.active_key.as_deref() == Some(key.as_str())
            && self.child_alive()
            && probe_port(self.port)
        {
            self.touch();
            return Ok(());
        }
        self.stop();

        let port = crate::server::allocate_port().map_err(|err| format!("no free port: {err}"))?;
        tracing::info!(exe = %exe.display(), backend = backend.name(), port, "spawning sd-server");
        let child: Child = avatar_core::proc::silent(&mut Command::new(&exe))
            .arg("--listen-port")
            .arg(port.to_string())
            .arg("-m")
            .arg(model_path(settings))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("cannot spawn sd-server: {err}"))?;
        crate::server::assign_kill_on_close(&child);
        self.child = Some(child);
        self.active_key = Some(key);
        self.port = port;

        // Cold start includes one-time shader compilation (~2 min worst
        // case) — the draw order honestly waits, but a dying child fails
        // fast instead of burning the whole timeout.
        let deadline = Instant::now() + Duration::from_secs(180);
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_secs(2));
            if probe_port(port) {
                self.touch();
                return Ok(());
            }
            if let Some(child) = self.child.as_mut()
                && let Ok(Some(status)) = child.try_wait()
            {
                self.stop();
                return Err(format!("sd-server exited during startup: {status}"));
            }
        }
        self.stop();
        Err("sd-server did not come up in time".to_string())
    }
}

impl Drop for SdServer {
    fn drop(&mut self) {
        self.stop();
    }
}

static SD_SERVER: std::sync::Mutex<SdServer> = std::sync::Mutex::new(SdServer::new());

/// Stop the managed server if it runs. Best-effort: absence is not an
/// error, and foreign sd-server processes are not touched — the old
/// taskkill-by-image-name version shot first and asked nothing.
pub fn kill_sd_server() {
    if let Ok(mut server) = SD_SERVER.lock() {
        server.stop();
    }
}

/// Idle housekeeping for the scheduler's heartbeat: a diffusion server that
/// nobody used for max_idle_secs gives its VRAM back. Drawing is a rare
/// treat, not a residency permit.
pub fn unload_if_idle(max_idle_secs: u64) {
    let Ok(mut server) = SD_SERVER.lock() else {
        return;
    };
    if server.child.is_some()
        && avatar_core::now_unix().saturating_sub(server.last_used_unix) > max_idle_secs
    {
        tracing::info!("sd-server idle too long — unloading from memory");
        server.stop();
    }
}

/// Generate one image. Returns PNG bytes or an honest error.
pub fn generate_image(
    prompt: &str,
    settings: &DrawSettings,
    lang: avatar_core::config::Lang,
) -> Result<Vec<u8>, String> {
    if !settings.enabled {
        return Err(match lang {
            avatar_core::config::Lang::Ru => {
                "генерация изображений отключена в настройках".to_string()
            }
            avatar_core::config::Lang::En => "image generation is disabled in settings".to_string(),
        });
    }
    let port = {
        let mut server = SD_SERVER
            .lock()
            .map_err(|_| "sd server lock poisoned".to_string())?;
        server.ensure_running(settings, lang)?;
        server.touch();
        server.port
    };
    let payload = json!({
        "prompt": prompt,
        "size": settings.image_size.as_deref().unwrap_or("512x512"),
        "n": 1,
    });
    let url = format!("http://127.0.0.1:{port}/v1/images/generations");
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(240)))
        .build();
    let agent: ureq::Agent = config.into();
    let mut response = agent
        .post(&url)
        .send_json(&payload)
        .map_err(|err| format!("generation request failed: {err}"))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| format!("cannot read generation response: {err}"))?;
    let parsed: Value =
        serde_json::from_str(&body).map_err(|err| format!("bad generation json: {err}"))?;
    let b64 = parsed
        .pointer("/data/0/b64_json")
        .and_then(Value::as_str)
        .ok_or_else(|| "response has no image data".to_string())?;
    decode_base64(b64).ok_or_else(|| "image data is not valid base64".to_string())
}

/// Minimal correct base64 decoder — avoids a dependency for one decode path.
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(ch: u8) -> Option<u8> {
        match ch {
            b'A'..=b'Z' => Some(ch - b'A'),
            b'a'..=b'z' => Some(ch - b'a' + 26),
            b'0'..=b'9' => Some(ch - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 2 {
            break;
        }
        let pad = chunk.iter().filter(|&&c| c == b'=').count();
        let mut acc: u32 = 0;
        for (i, &c) in chunk.iter().enumerate() {
            let v = if c == b'=' { 0 } else { val(c)? };
            acc |= (v as u32) << (18 - 6 * i);
        }
        out.push((acc >> 16) as u8);
        if pad < 2 && chunk.len() > 2 {
            out.push((acc >> 8) as u8);
        }
        if pad < 1 && chunk.len() > 3 {
            out.push(acc as u8);
        }
    }
    Some(out)
}

// ---------- sd.cpp runtime acquisition (phase D: settings-driven downloads) ----------

use avatar_core::download::{
    DownloadOptions, DownloadProgress, download_with_progress, extract_zip,
};
use std::io;
use std::sync::Mutex;

pub const SD_PINNED_TAG: &str = "master-1195-f036d77";
pub const SD_MODEL_URL: &str = "https://huggingface.co/second-state/stable-diffusion-v1-5-GGUF/resolve/main/stable-diffusion-v1-5-pruned-emaonly-Q4_0.gguf";
pub const SD_MODEL_FILE: &str = "stable-diffusion-v1-5-pruned-emaonly-Q4_0.gguf";
pub const SD_MODEL_SIZE_MB: u64 = 1430;

impl SdBackend {
    pub fn all() -> &'static [SdBackend] {
        &[SdBackend::Cpu, SdBackend::Vulkan, SdBackend::Cuda]
    }

    /// Release artifacts per backend. sha256 pinned after first measured download
    /// (upstream publishes no checksums) — same discipline as the llama runtimes.
    pub fn artifacts(self) -> &'static [(&'static str, Option<&'static str>)] {
        match self {
            Self::Cpu => &[("sd-master-f036d77-bin-win-cpu-x64.zip", None)],
            Self::Vulkan => &[("sd-master-f036d77-bin-win-vulkan-x64.zip", None)],
            Self::Cuda => &[
                ("sd-master-f036d77-bin-win-cuda12-x64.zip", None),
                ("cudart-sd-bin-win-cu12-x64.zip", None),
            ],
        }
    }

    pub fn download_size_mb(self) -> u64 {
        match self {
            Self::Cpu => 20,
            Self::Vulkan => 31,
            Self::Cuda => 947,
        }
    }
}

static SD_RUNTIME_LOCK: Mutex<()> = Mutex::new(());

/// Download + extract one sd.cpp backend into `sd-runtime/<backend>/` through
/// the shared pipeline. Already-installed backends return immediately.
pub fn ensure_sd_runtime_progress(
    base_dir: &std::path::Path,
    backend: SdBackend,
    options: DownloadOptions<'_>,
    progress: &mut dyn FnMut(DownloadProgress),
) -> io::Result<PathBuf> {
    let root = base_dir.join("sd-runtime");
    let target_dir = root.join(backend.name());
    let exe = target_dir.join("sd-server.exe");
    if exe.exists() {
        return Ok(exe);
    }
    let _guard = SD_RUNTIME_LOCK
        .lock()
        .map_err(|_| io::Error::other("sd runtime download lock poisoned"))?;
    if exe.exists() {
        return Ok(exe);
    }
    fs::create_dir_all(&target_dir)?;
    for (artifact, expected_sha) in backend.artifacts() {
        let url = format!(
            "https://github.com/leejet/stable-diffusion.cpp/releases/download/{SD_PINNED_TAG}/{artifact}"
        );
        let zip_path = root.join(format!("download-{artifact}"));
        tracing::info!(url, "downloading sd.cpp runtime");
        download_with_progress(
            &url,
            &zip_path,
            DownloadOptions {
                expected_sha256: *expected_sha,
                cancel: options.cancel,
            },
            progress,
        )?;
    }
    for (artifact, _) in backend.artifacts() {
        let zip_path = root.join(format!("download-{artifact}"));
        progress(DownloadProgress {
            stage: avatar_core::download::DownloadStage::Extracting,
            bytes: 0,
            total: None,
            speed_mb_s: 0.0,
        });
        extract_zip(&zip_path, &target_dir)?;
        let _ = fs::remove_file(&zip_path);
    }
    if !exe.exists() {
        return Err(io::Error::other(format!(
            "sd-server.exe missing after extract in {}",
            target_dir.display()
        )));
    }
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip() {
        assert_eq!(decode_base64("aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(decode_base64("aGVsbG8"), Some(b"hello".to_vec()));
        assert_eq!(decode_base64("QQ=="), Some(b"A".to_vec()));
        assert!(decode_base64("iVBORw0KGgo=").is_some());
    }

    #[test]
    fn config_key_tracks_every_respawn_worthy_knob() {
        let base = DrawSettings {
            enabled: true,
            use_gpu: true,
            model_path: Some("C:/models/a.gguf".to_string()),
            image_size: None,
        };
        let key = SdServer::config_key(&base, SdBackend::Vulkan);
        // same input → same key (no respawn)
        assert_eq!(key, SdServer::config_key(&base, SdBackend::Vulkan));
        // backend differs → respawn
        assert_ne!(key, SdServer::config_key(&base, SdBackend::Cpu));
        // model path differs → respawn
        let other_model = DrawSettings {
            model_path: Some("C:/models/b.gguf".to_string()),
            ..base.clone()
        };
        assert_ne!(key, SdServer::config_key(&other_model, SdBackend::Vulkan));
        // gpu switch differs → respawn
        let cpu_only = DrawSettings {
            use_gpu: false,
            ..base.clone()
        };
        assert_ne!(key, SdServer::config_key(&cpu_only, SdBackend::Vulkan));
    }
}
