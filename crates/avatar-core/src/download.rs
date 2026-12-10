use sha2::Digest;
use sha2::Sha256;
use std::fs;
use std::io;
use std::io::Read;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadStage {
    Downloading,
    Verifying,
    Extracting,
    Complete,
}

#[derive(Clone, Copy, Debug)]
pub struct DownloadProgress {
    pub stage: DownloadStage,
    pub bytes: u64,
    pub total: Option<u64>,
    pub speed_mb_s: f64,
}

impl DownloadProgress {
    pub fn percent(&self) -> Option<f64> {
        self.total
            .filter(|total| *total > 0)
            .map(|total| self.bytes as f64 / total as f64 * 100.0)
    }
}

#[derive(Default)]
pub struct DownloadOptions<'a> {
    pub expected_sha256: Option<&'a str>,
    pub cancel: Option<&'a AtomicBool>,
}

fn cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::SeqCst))
}

fn interrupted() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "download cancelled")
}

/// Streaming SHA256 check — large runtime zips must not be read into memory.
pub fn verify_sha256(path: &Path, expected_sha: &str) -> io::Result<()> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual = hex_encode(&hasher.finalize());
    if actual != expected_sha {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("checksum mismatch: expected {expected_sha}, got {actual}"),
        ));
    }
    Ok(())
}

pub fn file_matches_sha(path: &Path, expected_sha: &str) -> bool {
    path.is_file() && verify_sha256(path, expected_sha).is_ok()
}

/// Download `url` to `dest` with progress callbacks, cancellation and optional
/// SHA256 pinning. Writes go to `<dest>.part` first and rename atomically at
/// the end, so a partial download never masquerades as the real artifact.
/// When the destination already exists and matches the pinned checksum the
/// download is skipped entirely — a re-run after a failed extraction costs no
/// bandwidth.
pub fn download_with_progress(
    url: &str,
    dest: &Path,
    options: DownloadOptions<'_>,
    progress: &mut dyn FnMut(DownloadProgress),
) -> io::Result<()> {
    if let Some(sha) = options.expected_sha256
        && file_matches_sha(dest, sha)
    {
        progress(DownloadProgress {
            stage: DownloadStage::Complete,
            bytes: 0,
            total: None,
            speed_mb_s: 0.0,
        });
        return Ok(());
    }
    if cancelled(options.cancel) {
        return Err(interrupted());
    }

    let part_path = dest.with_extension(format!(
        "{}.part",
        dest.extension().and_then(|ext| ext.to_str()).unwrap_or("")
    ));
    let _ = fs::remove_file(&part_path);

    // Bounded waits: the default agent has no connect/body timeouts, so a
    // stalled CDN connection once pinned a settings download forever.
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_body(Some(Duration::from_secs(60)))
        .build();
    let agent: ureq::Agent = config.into();
    let response = agent
        .get(url)
        .call()
        .map_err(|err| io::Error::other(format!("download failed: {err}")))?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| raw.parse::<u64>().ok());
    let mut reader = response.into_body().into_reader();

    let mut file = fs::File::create(&part_path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 65536];
    let mut bytes_done = 0u64;
    let started = Instant::now();
    let mut last_emit = started - Duration::from_millis(200);
    let mut emit_bytes = 0u64;
    let mut emit_at = started;

    loop {
        if cancelled(options.cancel) {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err(interrupted());
        }
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])?;
        bytes_done += read as u64;
        let now = Instant::now();
        if now.duration_since(last_emit) >= Duration::from_millis(100) {
            let window = now.duration_since(emit_at).as_secs_f64();
            let speed = if window > 0.0 {
                (bytes_done - emit_bytes) as f64 / window / 1_048_576.0
            } else {
                0.0
            };
            progress(DownloadProgress {
                stage: DownloadStage::Downloading,
                bytes: bytes_done,
                total,
                speed_mb_s: speed,
            });
            last_emit = now;
            emit_at = now;
            emit_bytes = bytes_done;
        }
    }
    file.flush()?;
    drop(file);

    if let Some(sha) = options.expected_sha256 {
        progress(DownloadProgress {
            stage: DownloadStage::Verifying,
            bytes: bytes_done,
            total,
            speed_mb_s: 0.0,
        });
        let actual = hex_encode(&hasher.finalize());
        if actual != sha {
            let _ = fs::remove_file(&part_path);
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("checksum mismatch: expected {sha}, got {actual}"),
            ));
        }
    }

    // Windows rename fails when the destination exists — and the fallback
    // then byte-copied potentially gigabytes. The payload is already fully
    // hash-verified at this point, so replacing the stale destination first
    // is both safe and instant.
    if dest.exists() {
        fs::remove_file(dest)?;
    }
    fs::rename(&part_path, dest)
        .or_else(|_| fs::copy(&part_path, dest).and_then(|_| fs::remove_file(&part_path)))?;
    progress(DownloadProgress {
        stage: DownloadStage::Complete,
        bytes: bytes_done,
        total,
        speed_mb_s: 0.0,
    });
    Ok(())
}

/// Zip extraction with crash-safety: unpack into a sibling temp directory
/// first, then merge files over the target. A failed extraction leaves the
/// target untouched instead of a half-unpacked runtime that the `exe exists`
/// check would mistake for installed. Uses the Windows-bundled bsdtar.
pub fn extract_zip(zip_path: &Path, target_dir: &Path) -> io::Result<()> {
    let temp = target_dir.parent().unwrap_or(target_dir).join(format!(
        "{}.extracting",
        target_dir
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "out".to_string())
    ));
    if temp.exists() {
        fs::remove_dir_all(&temp)?;
    }
    fs::create_dir_all(&temp)?;
    let result = run_tar(zip_path, &temp).and_then(|_| {
        fs::create_dir_all(target_dir)?;
        move_merge(&temp, target_dir)
    });
    let _ = fs::remove_dir_all(&temp);
    result
}

fn run_tar(zip_path: &Path, target_dir: &Path) -> io::Result<()> {
    let tar = std::env::var("SystemRoot")
        .map(|root| format!(r"{root}\System32\tar.exe"))
        .unwrap_or_else(|_| "tar".to_string());
    let output = crate::proc::silent(&mut std::process::Command::new(tar))
        .arg("-xf")
        .arg(zip_path)
        .arg("-C")
        .arg(target_dir)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "zip extraction failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(())
}

fn move_merge(src: &Path, dst: &Path) -> io::Result<()> {
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.metadata()?.is_dir() {
            fs::create_dir_all(&target)?;
            move_merge(&entry.path(), &target)?;
        } else {
            if target.exists() {
                fs::remove_file(&target)?;
            }
            if fs::rename(entry.path(), &target).is_err() {
                fs::copy(entry.path(), &target)?;
                fs::remove_file(entry.path())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;
    use std::io::BufReader;
    use std::net::TcpListener;
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::thread;

    /// Minimal one-shot HTTP server: serves `body` in small chunks with a
    /// delay so cancellation windows exist. Returns the base URL and a hit
    /// counter.
    fn mock_server(body: Vec<u8>, chunk_delay_ms: u64) -> (String, Arc<std::sync::Mutex<u32>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let hits = Arc::new(std::sync::Mutex::new(0u32));
        let thread_hits = hits.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                *thread_hits.lock().expect("hits") += 1;
                let body = body.clone();
                thread::spawn(move || serve(stream, body, chunk_delay_ms));
            }
        });
        (format!("http://127.0.0.1:{port}/file.bin"), hits)
    }

    fn serve(stream: TcpStream, body: Vec<u8>, chunk_delay_ms: u64) {
        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) if line.trim().is_empty() => break,
                Ok(_) => {}
            }
        }
        let mut stream = stream;
        let header = format!(
            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        if stream.write_all(header.as_bytes()).is_err() {
            return;
        }
        for chunk in body.chunks(8192) {
            if stream.write_all(chunk).is_err() {
                return;
            }
            let _ = stream.flush();
            if chunk_delay_ms > 0 {
                thread::sleep(Duration::from_millis(chunk_delay_ms));
            }
        }
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        // Nanos in the name: pids get recycled on Windows, and debris from a
        // killed earlier run in a reused pid-dir poisoned assertions — the
        // flake this guards against only shows under parallel test load.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("dl-test-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("dir");
        dir
    }

    #[test]
    fn happy_path_downloads_with_progress_and_sha() {
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let sha = hex_encode(&Sha256::digest(&body));
        let (url, hits) = mock_server(body.clone(), 0);
        let dir = temp_dir("happy");
        let dest = dir.join("file.bin");
        let mut events = Vec::new();
        download_with_progress(
            &url,
            &dest,
            DownloadOptions {
                expected_sha256: Some(&sha),
                cancel: None,
            },
            &mut |progress| events.push((progress.stage, progress.bytes)),
        )
        .expect("download must succeed");
        assert_eq!(fs::read(&dest).expect("dest"), body);
        assert!(
            events
                .iter()
                .any(|(stage, _)| *stage == DownloadStage::Downloading)
        );
        assert_eq!(
            events.last().map(|(stage, _)| *stage),
            Some(DownloadStage::Complete)
        );
        assert!(!dir.join("file.bin.part").exists());
        assert_eq!(*hits.lock().expect("hits"), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha_mismatch_removes_file_and_errors() {
        let body = b"real bytes".to_vec();
        let (url, _) = mock_server(body, 0);
        let dir = temp_dir("mismatch");
        let dest = dir.join("file.bin");
        let result = download_with_progress(
            &url,
            &dest,
            DownloadOptions {
                expected_sha256: Some(
                    "0000000000000000000000000000000000000000000000000000000000000000",
                ),
                cancel: None,
            },
            &mut |_| {},
        );
        assert!(result.is_err());
        assert!(!dest.exists());
        assert!(!dir.join("file.bin.part").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_interrupts_without_dest() {
        let body = vec![7u8; 2_000_000];
        let (url, _) = mock_server(body, 3);
        let dir = temp_dir("cancel");
        let dest = dir.join("file.bin");
        let cancel = AtomicBool::new(false);
        let flag = &cancel;
        let mut calls = 0;
        let result = download_with_progress(
            &url,
            &dest,
            DownloadOptions {
                expected_sha256: None,
                cancel: Some(flag),
            },
            &mut |_| {
                calls += 1;
                if calls == 1 {
                    flag.store(true, Ordering::SeqCst);
                }
            },
        );
        assert!(result.is_err());
        assert_eq!(
            result.err().map(|err| err.kind()),
            Some(io::ErrorKind::Interrupted)
        );
        assert!(!dest.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_zip_merges_over_existing_files() {
        let dir = temp_dir("extract");
        let seed = dir.join("seed");
        fs::create_dir_all(&seed).expect("seed dir");
        fs::write(seed.join("a.txt"), b"new").expect("write a");
        fs::write(seed.join("b.txt"), b"bee").expect("write b");
        let zip = dir.join("test.zip");
        let tar = std::env::var("SystemRoot")
            .map(|root| format!(r"{root}\System32\tar.exe"))
            .unwrap_or_else(|_| "tar".to_string());
        let status = crate::proc::silent(&mut std::process::Command::new(tar))
            .arg("-cf")
            .arg(&zip)
            .arg("-C")
            .arg(&seed)
            .arg("a.txt")
            .arg("b.txt")
            .output()
            .expect("tar create");
        assert!(status.status.success());
        let target = dir.join("target");
        fs::create_dir_all(&target).expect("target dir");
        fs::write(target.join("a.txt"), b"old").expect("stale a");
        extract_zip(&zip, &target).expect("extract");
        assert_eq!(fs::read(target.join("a.txt")).expect("a"), b"new");
        assert_eq!(fs::read(target.join("b.txt")).expect("b"), b"bee");
        assert!(!dir.join("target.extracting").exists(), "temp cleaned");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pinned_dest_is_reused_without_network() {
        let body = b"cached payload".to_vec();
        let sha = hex_encode(&Sha256::digest(&body));
        let (url, hits) = mock_server(body.clone(), 0);
        let dir = temp_dir("reuse");
        let dest = dir.join("file.bin");
        fs::write(&dest, &body).expect("seed");
        download_with_progress(
            &url,
            &dest,
            DownloadOptions {
                expected_sha256: Some(&sha),
                cancel: None,
            },
            &mut |_| {},
        )
        .expect("reuse must succeed");
        assert_eq!(*hits.lock().expect("hits"), 0, "no network hit expected");
        let _ = fs::remove_dir_all(&dir);
    }
}
