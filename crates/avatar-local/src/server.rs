use avatar_core::download::{
    DownloadOptions, DownloadProgress, download_with_progress, extract_zip,
};
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::Child;
use std::process::Command;
use std::process::Stdio;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use std::time::Instant;

/// Bind the child to a kill-on-close job object: the job handle is intentionally
/// leaked, so Windows destroys it when THIS process exits — even on crash or
/// forced kill — terminating the child server with us.
#[cfg(windows)]
pub(crate) fn assign_kill_on_close(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    unsafe {
        let job: HANDLE = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job == 0 {
            tracing::warn!("could not create kill-on-close job object");
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            size,
        ) == 0
        {
            tracing::warn!("could not configure kill-on-close job");
            return;
        }
        if AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE) == 0 {
            tracing::warn!("could not assign embedded server to job");
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn assign_kill_on_close(_child: &Child) {}

pub const PINNED_TAG: &str = "b12577";
pub const CPU_SHA256: &str = "fdcffb0b08e282dd37b47a54bec6b8865e28cbf76a7f281a672cb3325de93004";
pub const VULKAN_SHA256: &str = "de656b8dad65cf8c0bee7dba760d750a2aae4c27b1789bec6651d0054e68d733";
pub const CUDA_SHA256: &str = "87168bf49e67d46fda8d807dffb2db3dbc08f1a5433578222338697f9e893138";
pub const CUDART_SHA256: &str = "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6";
pub const SERVER_HOST: &str = "127.0.0.1";

/// CUDA runtime 12.4 runs on any driver reporting CUDA Version >= 12.4
/// (NVIDIA drivers are backward-compatible with older CUDA toolkits).
pub const CUDA_REQUIRED_MAJOR: u32 = 12;
pub const CUDA_REQUIRED_MINOR: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Cpu,
    Vulkan,
    Cuda,
}

impl Backend {
    /// Zip artifacts to download and extract into the backend directory, in
    /// order. CUDA ships as a pair: the build itself plus the cudart DLLs
    /// unpacking on top of it.
    pub fn artifacts(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Backend::Cpu => &[("llama-b12577-bin-win-cpu-x64.zip", CPU_SHA256)],
            Backend::Vulkan => &[("llama-b12577-bin-win-vulkan-x64.zip", VULKAN_SHA256)],
            Backend::Cuda => &[
                ("llama-b12577-bin-win-cuda-12.4-x64.zip", CUDA_SHA256),
                ("cudart-llama-bin-win-cuda-12.4-x64.zip", CUDART_SHA256),
            ],
        }
    }

    pub fn dir_name(self) -> &'static str {
        match self {
            Backend::Cpu => "cpu",
            Backend::Vulkan => "vulkan",
            Backend::Cuda => "cuda",
        }
    }

    pub fn all() -> [Backend; 3] {
        [Backend::Cuda, Backend::Vulkan, Backend::Cpu]
    }

    pub fn from_name(name: &str) -> Option<Backend> {
        match name {
            "cpu" => Some(Backend::Cpu),
            "vulkan" => Some(Backend::Vulkan),
            "cuda" => Some(Backend::Cuda),
            _ => None,
        }
    }
}

pub fn detect_backend(preference: &str, runtime_base: &Path) -> Backend {
    match preference {
        "cpu" => return Backend::Cpu,
        "vulkan" => return Backend::Vulkan,
        "cuda" => return Backend::Cuda,
        _ => {}
    }
    // Auto mode never starts a 700 MiB CUDA download on its own: the cuda
    // backend is only picked when the user already fetched it in settings
    // and the driver can carry it. Otherwise vulkan is the GPU default.
    if server_exe(runtime_base, Backend::Cuda).exists()
        && nvidia_cuda_version().is_some_and(|version| {
            cuda_version_at_least(&version, CUDA_REQUIRED_MAJOR, CUDA_REQUIRED_MINOR)
        })
    {
        return Backend::Cuda;
    }
    if vulkan_runtime_present() {
        Backend::Vulkan
    } else {
        Backend::Cpu
    }
}

fn vulkan_runtime_present() -> bool {
    let Ok(windir) = std::env::var("SystemRoot") else {
        return false;
    };
    Path::new(&windir)
        .join("System32")
        .join("vulkan-1.dll")
        .exists()
}

pub struct GpuInfo {
    pub gpu_name: Option<String>,
    pub cuda_version: Option<String>,
    pub vulkan: bool,
}

pub fn detect_gpu_info() -> GpuInfo {
    GpuInfo {
        gpu_name: nvidia_gpu_name(),
        cuda_version: nvidia_cuda_version(),
        vulkan: vulkan_runtime_present(),
    }
}

/// nvidia-smi is a console binary; suppress the console window it would
/// otherwise flash when probed from the GUI widget.
fn nvidia_smi(args: &[&str]) -> Option<String> {
    let mut command = Command::new("nvidia-smi");
    command.args(args);
    avatar_core::proc::silent(&mut command);
    let output = command
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn nvidia_gpu_name() -> Option<String> {
    let output = nvidia_smi(&["--query-gpu=name", "--format=csv,noheader"])?;
    output
        .lines()
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
}

/// The plain `nvidia-smi` header carries `CUDA Version: X.Y` — the maximum
/// CUDA toolkit version the installed driver supports.
fn nvidia_cuda_version() -> Option<String> {
    let output = nvidia_smi(&[])?;
    let marker = "CUDA Version:";
    let start = output.find(marker)? + marker.len();
    let version: String = output[start..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if version.is_empty() {
        None
    } else {
        Some(version)
    }
}

pub fn cuda_version_at_least(version: &str, major: u32, minor: u32) -> bool {
    let mut parts = version.split('.');
    let Some(maj) = parts.next().and_then(|p| p.parse::<u32>().ok()) else {
        return false;
    };
    let min = parts
        .next()
        .and_then(|p| p.parse::<u32>().ok())
        .unwrap_or(0);
    (maj, min) >= (major, minor)
}

pub fn server_exe(runtime_base: &Path, backend: Backend) -> PathBuf {
    runtime_base
        .join("runtime")
        .join(backend.dir_name())
        .join("llama-server.exe")
}

/// Runtime acquisition is serialized process-wide: a wake auto-download and a
/// settings-window download of the same backend must never write the same
/// staging zip concurrently.
static RUNTIME_LOCK: Mutex<()> = Mutex::new(());

pub fn ensure_runtime(runtime_base: &Path, backend: Backend) -> io::Result<PathBuf> {
    ensure_runtime_progress(
        runtime_base,
        backend,
        DownloadOptions::default(),
        &mut |_| {},
    )
}

pub fn ensure_runtime_progress(
    runtime_base: &Path,
    backend: Backend,
    options: DownloadOptions<'_>,
    progress: &mut dyn FnMut(DownloadProgress),
) -> io::Result<PathBuf> {
    let exe = server_exe(runtime_base, backend);
    if exe.exists() {
        return Ok(exe);
    }
    let _guard = RUNTIME_LOCK
        .lock()
        .map_err(|_| io::Error::other("runtime download lock poisoned"))?;
    if exe.exists() {
        return Ok(exe);
    }
    let target_dir = runtime_base.join("runtime").join(backend.dir_name());
    fs::create_dir_all(&target_dir)?;
    // Download every artifact first, extract after: a failure anywhere before
    // completion keeps the verified staging zips, and the next run skips
    // re-downloading them (a cuda pair is ~700 MiB).
    for (artifact, expected_sha) in backend.artifacts() {
        let url = format!(
            "https://github.com/ggml-org/llama.cpp/releases/download/{PINNED_TAG}/{artifact}"
        );
        let zip_path = runtime_base
            .join("runtime")
            .join(format!("download-{artifact}"));
        tracing::info!(url, "downloading llama.cpp runtime");
        download_with_progress(
            &url,
            &zip_path,
            DownloadOptions {
                expected_sha256: Some(expected_sha),
                cancel: options.cancel,
            },
            progress,
        )?;
    }
    for (artifact, _) in backend.artifacts() {
        let zip_path = runtime_base
            .join("runtime")
            .join(format!("download-{artifact}"));
        progress(DownloadProgress {
            stage: avatar_core::download::DownloadStage::Extracting,
            bytes: 0,
            total: None,
            speed_mb_s: 0.0,
        });
        extract_zip(&zip_path, &target_dir)?;
    }
    for (artifact, _) in backend.artifacts() {
        let zip_path = runtime_base
            .join("runtime")
            .join(format!("download-{artifact}"));
        let _ = fs::remove_file(&zip_path);
    }
    if !exe.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "llama-server.exe not found after extract in {}",
                target_dir.display()
            ),
        ));
    }
    Ok(exe)
}

pub struct EmbeddedServer {
    child: Option<Child>,
    active_model: Option<PathBuf>,
    active_ctx_size: u32,
    consecutive_failures: u32,
    port: u16,
}

impl Default for EmbeddedServer {
    fn default() -> Self {
        Self::new()
    }
}

/// A fixed port made the pet fragile twice over: any other program squatting
/// on 12429 broke the brain, and the readiness probe could mistake THAT
/// program for our server. Allocate a free port per spawn instead — the
/// kernel guarantees it free at bind time, and the tiny race before the
/// child rebinds it is covered by the /v1/models identity check.
pub(crate) fn allocate_port() -> io::Result<u16> {
    let listener = std::net::TcpListener::bind((SERVER_HOST, 0))?;
    listener.local_addr().map(|addr| addr.port())
}

impl EmbeddedServer {
    pub fn new() -> Self {
        Self {
            child: None,
            active_model: None,
            active_ctx_size: 0,
            consecutive_failures: 0,
            port: 0,
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{SERVER_HOST}:{}", self.port)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The crash-loop guard exists for ONE brain on ONE backend; when the
    /// owner changes either, the slate is clean — otherwise a model that
    /// never even ran stays banned behind another model's failures.
    pub fn reset_failures(&mut self) {
        self.consecutive_failures = 0;
    }

    pub fn is_serving(&mut self, model: &Path, ctx_size: u32) -> bool {
        if self.active_model.as_deref() != Some(model) || self.active_ctx_size != ctx_size {
            return false;
        }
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
        self.active_model = None;
        self.active_ctx_size = 0;
    }

    /// Spawn phase of the embedded server lifecycle. Returns true when the
    /// server already serves this model (no wait needed); false when a fresh
    /// child was spawned — the caller MUST then warm-wait WITHOUT holding the
    /// server mutex and finalize with finish_spawn.
    /// Vision companion detection: llama.cpp ships multimodal projectors as
    /// separate `mmproj-*.gguf` files next to the model. The creature's eyes
    /// exist exactly when the owner downloaded one — detection by presence,
    /// never by assumption. The projector is tied to the model file, so the
    /// serving identity (model, ctx) already covers it.
    pub fn find_mmproj(model: &Path) -> Option<std::path::PathBuf> {
        let dir = model.parent()?;
        let read = fs::read_dir(dir).ok()?;
        let mut matches: Vec<std::path::PathBuf> = read
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .map(|name| {
                        let name = name.to_string_lossy().to_lowercase();
                        name.starts_with("mmproj") && name.ends_with(".gguf")
                    })
                    .unwrap_or(false)
            })
            .collect();
        matches.sort();
        matches.into_iter().next()
    }

    pub fn ensure_running(
        &mut self,
        exe: &Path,
        model: &Path,
        backend: Backend,
        log_path: &Path,
        ctx_size: u32,
    ) -> io::Result<bool> {
        if self.is_serving(model, ctx_size) {
            return Ok(true);
        }
        if self.consecutive_failures >= 3 {
            return Err(io::Error::other(
                "embedded server crash-loop: 3 failures in a row, giving up",
            ));
        }
        self.stop();

        let port = allocate_port()?;
        let log_file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)?;
        let log_err = log_file.try_clone()?;

        let mut command = Command::new(exe);
        avatar_core::proc::silent(&mut command);
        command
            .arg("--model")
            .arg(model)
            .arg("--host")
            .arg(SERVER_HOST)
            .arg("--port")
            .arg(port.to_string())
            .arg("--ctx-size")
            .arg(ctx_size.to_string())
            // One wake at a time is the only client this server ever has:
            // without -np 1 llama.cpp reserves KV cache for 4 parallel slots
            // and quarters the context each of them gets — pure VRAM waste.
            .arg("--parallel")
            .arg("1")
            .arg("--reasoning")
            .arg("off")
            .arg("--reasoning-format")
            .arg("none");
        // Eyes are part of the brain when the projector file exists: one
        // flag at spawn, and every later `look` order is just a chat call.
        if let Some(mmproj) = Self::find_mmproj(model) {
            command.arg("--mmproj").arg(&mmproj);
            tracing::info!(mmproj = %mmproj.display(), "vision projector attached");
        }
        command
            .stdout(Stdio::from(log_file))
            .stderr(Stdio::from(log_err));
        if matches!(backend, Backend::Vulkan | Backend::Cuda) {
            command.arg("-ngl").arg("99");
        }

        let child = command.spawn().map_err(|err| {
            self.consecutive_failures += 1;
            io::Error::other(format!("embedded server spawn failed: {err}"))
        })?;
        assign_kill_on_close(&child);
        tracing::info!(pid = child.id(), model = %model.display(), port, "embedded server spawned");
        self.port = port;
        self.child = Some(child);
        self.active_model = Some(model.to_path_buf());
        self.active_ctx_size = ctx_size;
        Ok(false)
    }

    /// Finalize after a lock-free warmup wait: success resets the failure
    /// counter, failure stops the server so the next wake retries cleanly.
    pub fn finish_spawn(&mut self, ready: bool) -> io::Result<()> {
        if ready {
            if let Some(child) = self.child.as_mut()
                && let Ok(Some(status)) = child.try_wait()
            {
                self.consecutive_failures += 1;
                self.stop();
                return Err(io::Error::other(format!(
                    "embedded server exited during warmup: {status}"
                )));
            }
            self.consecutive_failures = 0;
            Ok(())
        } else {
            self.consecutive_failures += 1;
            self.stop();
            Err(io::Error::other(
                "embedded server did not become ready in 240s",
            ))
        }
    }

    /// Pure HTTP readiness poll — no child access, so callers run it WITHOUT
    /// holding the server mutex. A crashed child simply never answers; the
    /// finalize step reports that honestly. The probe validates IDENTITY,
    /// not just aliveness: the answer must be a /v1/models listing with at
    /// least one model, so a foreign HTTP server squatting on the port can
    /// never pass for the brain.
    pub fn wait_http_ready(port: u16, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let url = format!("http://{SERVER_HOST}:{port}/v1/models");
        while Instant::now() < deadline {
            if let Ok(mut response) = ureq::get(&url).call()
                && let Ok(body) = response.body_mut().read_to_string()
                && serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|json| json.get("data")?.as_array().map(|a| !a.is_empty()))
                    .unwrap_or(false)
            {
                return true;
            }
            thread::sleep(Duration::from_millis(500));
        }
        false
    }
}

impl Drop for EmbeddedServer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_preference_forces_backend() {
        let base = Path::new("C:/nonexistent-runtime");
        assert_eq!(detect_backend("cpu", base), Backend::Cpu);
        assert_eq!(detect_backend("vulkan", base), Backend::Vulkan);
        assert_eq!(detect_backend("cuda", base), Backend::Cuda);
    }

    #[test]
    fn auto_without_cuda_runtime_is_not_cuda() {
        let base = Path::new("C:/nonexistent-runtime");
        let detected = detect_backend("auto", base);
        assert!(matches!(detected, Backend::Vulkan | Backend::Cpu));
    }

    #[test]
    fn artifacts_carry_pinned_tag() {
        for backend in Backend::all() {
            for (artifact, sha) in backend.artifacts() {
                assert!(artifact.contains(PINNED_TAG) || artifact.starts_with("cudart-"));
                assert!(artifact.ends_with(".zip"));
                assert_eq!(sha.len(), 64);
            }
        }
    }

    #[test]
    fn cuda_is_a_two_zip_pair() {
        let artifacts = Backend::Cuda.artifacts();
        assert_eq!(artifacts.len(), 2);
        assert!(artifacts[0].0.contains("cuda-12.4"));
        assert!(artifacts[1].0.starts_with("cudart-"));
        assert!(artifacts[1].0.contains("cuda-12.4"));
    }

    #[test]
    fn cuda_version_comparison() {
        assert!(cuda_version_at_least("12.4", 12, 4));
        assert!(cuda_version_at_least("13.0", 12, 4));
        assert!(cuda_version_at_least("12.5", 12, 4));
        assert!(!cuda_version_at_least("12.3", 12, 4));
        assert!(!cuda_version_at_least("11.8", 12, 4));
        assert!(!cuda_version_at_least("garbage", 12, 4));
    }

    #[test]
    fn server_exe_path_layout() {
        let base = Path::new("C:/base");
        let exe = server_exe(base, Backend::Vulkan);
        assert!(exe.ends_with("llama-server.exe"));
        assert!(exe.to_string_lossy().contains("vulkan"));
        let cuda_exe = server_exe(base, Backend::Cuda);
        assert!(cuda_exe.to_string_lossy().contains("cuda"));
    }
}
