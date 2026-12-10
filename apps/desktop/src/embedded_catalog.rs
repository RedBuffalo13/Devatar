use avatar_core::download::file_matches_sha;
use avatar_core::models::{same_path, scan_gguf_tree};
use std::path::{Path, PathBuf};

pub struct EmbeddedModelSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub file_name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size_bytes: u64,
    pub homepage: &'static str,
    pub description: &'static str,
}

impl EmbeddedModelSpec {
    pub fn size_mb(&self) -> u64 {
        self.size_bytes.div_ceil(1_048_576)
    }
}

pub static EMBEDDED_MODEL_CATALOG: &[EmbeddedModelSpec] = &[
    EmbeddedModelSpec {
        key: "gemma-1b",
        label: "Gemma 3 1B",
        file_name: "gemma-3-1b-it-Q4_K_M.gguf",
        url: "https://huggingface.co/ggml-org/gemma-3-1b-it-GGUF/resolve/main/gemma-3-1b-it-Q4_K_M.gguf",
        sha256: "8ccc5cd1f1b3602548715ae25a66ed73fd5dc68a210412eea643eb20eb75a135",
        size_bytes: 806_058_240,
        homepage: "https://huggingface.co/ggml-org/gemma-3-1b-it-GGUF",
        description: "рекомендуемая стартовая — честно лёгкая, идёт даже на слабом CPU без GPU",
    },
    EmbeddedModelSpec {
        key: "gemma-e4b",
        label: "Gemma 3n E4B",
        file_name: "google_gemma-3n-E4B-it-Q4_K_M.gguf",
        url: "https://huggingface.co/bartowski/google_gemma-3n-E4B-it-GGUF/resolve/main/google_gemma-3n-E4B-it-Q4_K_M.gguf",
        sha256: "70b4129714d30cfd7d36ff449257a2633485693ea6f5da9c2057f20fb7cbe1f8",
        size_bytes: 4_237_064_064,
        homepage: "https://huggingface.co/bartowski/google_gemma-3n-E4B-it-GGUF",
        description: "заметно сильнее, но тяжёлая — около 4 ГБ и больше RAM/VRAM",
    },
];

pub fn spec_by_key(key: &str) -> Option<&'static EmbeddedModelSpec> {
    EMBEDDED_MODEL_CATALOG.iter().find(|spec| spec.key == key)
}

fn push_unique(paths: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !paths.iter().any(|existing| same_path(existing, &candidate)) {
        paths.push(candidate);
    }
}

pub fn is_catalog_file_name(path: &Path, spec: &EmbeddedModelSpec) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(spec.file_name))
}

/// Candidate locations for a catalog model. The pinned destination is always
/// first; registered library entries come next, and `include_tree_scan` adds
/// publisher-style nested copies. Scanning is optional because the settings
/// status probe must stay cheap, while the explicit download/adopt action may
/// afford a library walk before spending gigabytes of bandwidth.
pub fn catalog_copy_candidates(
    spec: &EmbeddedModelSpec,
    models_dir: &Path,
    library_paths: &[String],
    include_tree_scan: bool,
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    push_unique(&mut candidates, models_dir.join(spec.file_name));
    for raw in library_paths {
        let path = PathBuf::from(raw);
        if is_catalog_file_name(&path, spec) {
            push_unique(&mut candidates, path);
        }
    }
    if include_tree_scan {
        for scanned in scan_gguf_tree(models_dir) {
            if scanned.file_name.eq_ignore_ascii_case(spec.file_name) {
                push_unique(&mut candidates, PathBuf::from(scanned.path));
            }
        }
    }
    candidates
}

pub fn path_has_expected_size(path: &Path, spec: &EmbeddedModelSpec) -> bool {
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.len() == spec.size_bytes)
        .unwrap_or(false)
}

/// Cheap presence probe for UI status. Exact byte size avoids re-hashing a
/// 4 GiB model every time the settings window refreshes; the mutating paths
/// below still verify SHA256 before adoption or registration.
pub fn sized_catalog_copy(
    spec: &EmbeddedModelSpec,
    models_dir: &Path,
    library_paths: &[String],
) -> Option<PathBuf> {
    catalog_copy_candidates(spec, models_dir, library_paths, false)
        .into_iter()
        .find(|path| path_has_expected_size(path, spec))
}

/// Full integrity probe for adoption: an exact-size candidate must also match
/// the pinned SHA256. This scans the model tree so a copy already downloaded
/// into a publisher-style nested folder is adopted instead of duplicated.
pub fn verified_catalog_copy(
    spec: &EmbeddedModelSpec,
    models_dir: &Path,
    library_paths: &[String],
) -> Option<PathBuf> {
    catalog_copy_candidates(spec, models_dir, library_paths, true)
        .into_iter()
        .find(|path| path_has_expected_size(path, spec) && file_matches_sha(path, spec.sha256))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "devatar-catalog-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn catalog_contract_matches_owner_decision() {
        assert_eq!(EMBEDDED_MODEL_CATALOG.len(), 2);
        let one_b = spec_by_key("gemma-1b").expect("1b spec");
        assert_eq!(one_b.file_name, "gemma-3-1b-it-Q4_K_M.gguf");
        assert_eq!(one_b.size_bytes, 806_058_240);
        assert_eq!(one_b.size_mb(), 769);
        let e4b = spec_by_key("gemma-e4b").expect("e4b spec");
        assert_eq!(e4b.file_name, "google_gemma-3n-E4B-it-Q4_K_M.gguf");
        assert_eq!(
            e4b.url,
            "https://huggingface.co/bartowski/google_gemma-3n-E4B-it-GGUF/resolve/main/google_gemma-3n-E4B-it-Q4_K_M.gguf"
        );
        assert_eq!(
            e4b.sha256,
            "70b4129714d30cfd7d36ff449257a2633485693ea6f5da9c2057f20fb7cbe1f8"
        );
        assert_eq!(e4b.size_bytes, 4_237_064_064);
        assert_eq!(e4b.size_mb(), 4041);
        assert!(spec_by_key("unknown").is_none());
        let mut keys = std::collections::HashSet::new();
        let mut files = std::collections::HashSet::new();
        for spec in EMBEDDED_MODEL_CATALOG {
            assert!(keys.insert(spec.key), "duplicate key {}", spec.key);
            assert!(
                files.insert(spec.file_name),
                "duplicate file {}",
                spec.file_name
            );
        }
    }

    #[test]
    fn candidates_cover_registered_and_nested_scanned_copies_once() {
        let spec = spec_by_key("gemma-1b").expect("spec");
        let root = temp_root("candidates");
        let nested_dir = root.join("publisher").join("model");
        fs::create_dir_all(&nested_dir).expect("mkdir");
        let pinned = root.join(spec.file_name);
        let nested = nested_dir.join(spec.file_name);
        fs::write(&pinned, b"x").expect("write pinned");
        fs::write(&nested, b"x").expect("write nested");
        let library = vec![
            pinned.to_string_lossy().to_string(),
            nested.to_string_lossy().to_string(),
        ];
        let candidates = catalog_copy_candidates(spec, &root, &library, true);
        let pinned_count = candidates
            .iter()
            .filter(|path| same_path(path, &pinned))
            .count();
        let nested_count = candidates
            .iter()
            .filter(|path| same_path(path, &nested))
            .count();
        assert_eq!(pinned_count, 1, "pinned destination deduped");
        assert_eq!(nested_count, 1, "nested scanned copy deduped");
        assert!(!path_has_expected_size(&pinned, spec));
        assert!(verified_catalog_copy(spec, &root, &library).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn shallow_candidates_do_not_scan_tree_but_keep_registered_nested_copy() {
        let spec = spec_by_key("gemma-1b").expect("spec");
        let root = temp_root("shallow");
        let nested_dir = root.join("nested");
        fs::create_dir_all(&nested_dir).expect("mkdir");
        let nested = nested_dir.join(spec.file_name);
        fs::write(&nested, b"x").expect("write nested");
        let candidates = catalog_copy_candidates(spec, &root, &[], false);
        assert!(!candidates.iter().any(|path| same_path(path, &nested)));
        let library = vec![nested.to_string_lossy().to_string()];
        let candidates = catalog_copy_candidates(spec, &root, &library, false);
        assert!(candidates.iter().any(|path| same_path(path, &nested)));
        let _ = fs::remove_dir_all(&root);
    }
}
