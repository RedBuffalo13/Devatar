use std::collections::HashSet;
use std::fs;
use std::path::Path;

pub struct ScannedModel {
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
}

const SCAN_MAX_DEPTH: u32 = 4;
const SCAN_CAP: usize = 200;

/// Canonical path string for storage and comparison: Windows accepts both
/// slash directions, so raw string equality misses duplicates. Canonicalizing
/// the scan root once makes every path under it uniform; the `\\?\` verbatim
/// prefix is stripped because some consumers (llama-server) dislike it.
pub fn normalize_path_string(path: &Path) -> String {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = canonical.to_string_lossy().to_string();
    text.strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or(text)
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    normalize_path_string(a) == normalize_path_string(b)
}

/// Reads the model's trained maximum context length from GGUF metadata —
/// the `<arch>.context_length` key every llama.cpp-loadable model carries.
/// The parser walks the header only: magic, counts, then key-value pairs
/// with proper per-type skipping; tensors are never touched. None means
/// unparseable or key absent — callers fall back to their default, never
/// trust a guessed number.
#[allow(unused_assignments)] // macro-expanded cursor writes read as dead in some expansions
pub fn gguf_context_length(path: &Path) -> Option<u32> {
    use std::io::Read as _;
    let mut file = fs::File::open(path).ok()?;
    let mut head = Vec::new();
    file.by_ref()
        .take(8 * 1024 * 1024)
        .read_to_end(&mut head)
        .ok()?;
    let buf = head.as_slice();
    let mut pos: usize = 0;
    // Little-endian readers over a manual cursor — closures over a Cursor
    // would hold its borrow across the whole loop.
    macro_rules! take {
        ($n:expr) => {{
            let n: usize = $n;
            let slice = buf.get(pos..pos.checked_add(n)?)?;
            pos += n;
            slice
        }};
    }
    macro_rules! u32le {
        () => {{
            let b = take!(4);
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        }};
    }
    macro_rules! u64le {
        () => {{
            let b = take!(8);
            u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
        }};
    }
    macro_rules! skip {
        ($n:expr) => {{
            let n: u64 = $n;
            let n = usize::try_from(n).ok()?;
            pos = pos.checked_add(n)?;
            if pos > buf.len() {
                return None;
            }
        }};
    }
    if take!(4) != b"GGUF" {
        return None;
    }
    let _version = u32le!();
    let _tensor_count = u64le!();
    let kv_count = u64le!();
    if kv_count > 10_000 {
        return None;
    }
    let scalar_size = |t: u32| -> Option<u64> {
        Some(match t {
            0 | 1 | 7 => 1,
            2 | 3 => 2,
            4..=6 => 4,
            10..=12 => 8,
            _ => return None,
        })
    };
    for _ in 0..kv_count {
        let key_len = u64le!();
        if key_len > 256 {
            return None;
        }
        let key = take!(key_len as usize);
        let is_context_length = key.ends_with(b".context_length");
        let value_type = u32le!();
        match value_type {
            8 => {
                let len = u64le!();
                if len > 1_000_000 {
                    return None;
                }
                skip!(len);
            }
            9 => {
                let elem_type = u32le!();
                let count = u64le!();
                if count > 1_000_000 {
                    return None;
                }
                if elem_type == 8 {
                    for _ in 0..count {
                        let len = u64le!();
                        skip!(len);
                    }
                } else {
                    skip!(scalar_size(elem_type)?.saturating_mul(count));
                }
            }
            t => {
                let size = scalar_size(t)?;
                if is_context_length && size == 4 {
                    // Early return is deliberate: tokenizer arrays further
                    // down the metadata easily outgrow any head buffer, and
                    // the architecture keys always sit in the first entries.
                    return Some(u32le!()).filter(|v| *v >= 256);
                }
                if is_context_length && size == 8 {
                    let wide = u64le!();
                    return u32::try_from(wide).ok().filter(|v| *v >= 256);
                }
                skip!(size);
            }
        }
    }
    None
}

/// Recursive `*.gguf` discovery for the model-library scan. Depth-limited and
/// capped — a library folder is a few hundred gigabytes of models at most,
/// never the whole disk.
pub fn scan_gguf_tree(root: &Path) -> Vec<ScannedModel> {
    let mut found = Vec::new();
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    if root.is_dir() {
        scan_dir(&root, 0, &mut found);
    }
    for model in &mut found {
        if let Some(stripped) = model.path.strip_prefix(r"\\?\") {
            model.path = stripped.to_string();
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

fn scan_dir(dir: &Path, depth: u32, found: &mut Vec<ScannedModel>) {
    if depth > SCAN_MAX_DEPTH || found.len() >= SCAN_CAP {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if found.len() >= SCAN_CAP {
            return;
        }
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            scan_dir(&path, depth + 1, found);
        } else if meta.is_file()
            && path
                .extension()
                .map(|ext| ext.eq_ignore_ascii_case("gguf"))
                .unwrap_or(false)
        {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("model.gguf")
                .to_string();
            // mmproj-*.gguf are vision-projector sidecars, not servable models.
            if file_name.to_ascii_lowercase().starts_with("mmproj") {
                continue;
            }
            found.push(ScannedModel {
                path: path.to_string_lossy().to_string(),
                file_name,
                size_bytes: meta.len(),
            });
        }
    }
}

/// File stems become library entry names: anything outside ascii alnum /
/// `-_.` collapses to a dash, edge dashes trimmed.
pub fn sanitize_model_stem(stem: &str) -> String {
    let cleaned: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    cleaned.trim_matches('-').to_string()
}

/// Unique library entry name derived from the seed: `name`, `name-2`, …
pub fn unique_model_name(seed: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(seed) {
        return seed.to_string();
    }
    let mut counter = 2u32;
    loop {
        let candidate = format!("{seed}-{counter}");
        if !taken.contains(&candidate) {
            return candidate;
        }
        counter += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gguf_context_length_reads_header_key() {
        let dir = std::env::temp_dir().join(format!("gguf-test-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("m.gguf");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"GGUF");
        bytes.extend_from_slice(&3u32.to_le_bytes()); // version
        bytes.extend_from_slice(&0u64.to_le_bytes()); // tensors
        bytes.extend_from_slice(&2u64.to_le_bytes()); // kv count
        // entry 1: irrelevant string key
        let key1 = b"general.name";
        bytes.extend_from_slice(&(key1.len() as u64).to_le_bytes());
        bytes.extend_from_slice(key1);
        bytes.extend_from_slice(&8u32.to_le_bytes()); // string type
        bytes.extend_from_slice(&4u64.to_le_bytes());
        bytes.extend_from_slice(b"test");
        // entry 2: arch context length
        let key2 = b"gemma3.context_length";
        bytes.extend_from_slice(&(key2.len() as u64).to_le_bytes());
        bytes.extend_from_slice(key2);
        bytes.extend_from_slice(&4u32.to_le_bytes()); // uint32 type
        bytes.extend_from_slice(&131072u32.to_le_bytes());
        fs::write(&file, &bytes).expect("write");
        assert_eq!(gguf_context_length(&file), Some(131072));
        fs::write(&file, b"not a gguf").expect("write garbage");
        assert_eq!(gguf_context_length(&file), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_finds_gguf_within_depth() {
        let root = std::env::temp_dir().join(format!("scan-test-{}", std::process::id()));
        let nested = root.join("publisher").join("model");
        fs::create_dir_all(&nested).expect("mkdir");
        fs::write(nested.join("a.gguf"), b"x").expect("write");
        fs::write(nested.join("b.txt"), b"x").expect("write");
        fs::write(nested.join("mmproj-a-f16.gguf"), b"x").expect("write");
        fs::write(root.join("top.gguf"), b"x").expect("write");
        let deep = root.join("d1").join("d2").join("d3").join("d4").join("d5");
        fs::create_dir_all(&deep).expect("mkdir deep");
        fs::write(deep.join("too-deep.gguf"), b"x").expect("write deep");
        let found = scan_gguf_tree(&root);
        let names: Vec<&str> = found.iter().map(|m| m.file_name.as_str()).collect();
        assert!(names.contains(&"a.gguf"));
        assert!(names.contains(&"top.gguf"));
        assert!(!names.contains(&"b.txt"));
        assert!(
            !names.contains(&"mmproj-a-f16.gguf"),
            "mmproj sidecars excluded"
        );
        assert!(!names.contains(&"too-deep.gguf"), "depth cap at 4");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_missing_root_is_empty() {
        assert!(scan_gguf_tree(Path::new("C:/definitely-missing-dir")).is_empty());
    }

    #[test]
    fn stem_sanitization() {
        assert_eq!(
            sanitize_model_stem("gemma-3-1b-it-Q4_K_M"),
            "gemma-3-1b-it-Q4_K_M"
        );
        assert_eq!(sanitize_model_stem("my model (1)"), "my-model--1");
        assert_eq!(sanitize_model_stem("--odd--"), "odd");
    }

    #[test]
    fn unique_name_sequence() {
        let mut taken = HashSet::new();
        taken.insert("gemma".to_string());
        taken.insert("gemma-2".to_string());
        assert_eq!(unique_model_name("gemma", &taken), "gemma-3");
        assert_eq!(unique_model_name("other", &taken), "other");
    }

    #[test]
    fn same_path_matches_across_slash_styles() {
        let dir = std::env::temp_dir().join(format!("samepath-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("m.gguf");
        fs::write(&file, b"x").expect("write");
        let forward = file.to_string_lossy().replace('\\', "/");
        assert!(same_path(&file, Path::new(&forward)));
        assert!(!same_path(&file, &dir.join("other.gguf")));
        let _ = fs::remove_dir_all(&dir);
    }
}
