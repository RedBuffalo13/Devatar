use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

pub type RawAppearance = (Option<String>, Option<String>);

pub const MAX_VERSIONS: usize = 10;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Canonical display modes that may carry their own svg body variant.
/// Order matters: it is the priority the house uses when suggesting which
/// missing variant the artist should draw next.
pub const MODE_NAMES: [&str; 4] = ["sleeping", "idle", "thinking", "result"];

pub fn mode_variant_name(mode: &str) -> String {
    format!("creature-{mode}.svg")
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppearancePayload {
    pub css: Option<String>,
    pub svg: Option<String>,
    pub source: String,
    pub version_count: usize,
    #[serde(default)]
    pub mode_svgs: std::collections::HashMap<String, String>,
}

/// Sanitized mode-variant bodies living next to creature.svg in the current
/// appearance dir. Missing or rejected files are simply absent — the widget
/// falls back to the base body for those modes.
pub fn load_mode_variants(dir: &Path) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for mode in MODE_NAMES {
        if let Some(raw) = read_file(dir, &mode_variant_name(mode))
            && let Some(clean) = sanitize_svg(&raw)
        {
            out.insert(mode.to_string(), clean);
        }
    }
    out
}

/// Whether the current appearance dir carries a real base skin. Without one
/// the stepwise contract must not fire at all: variants are decorations over
/// a base, and a variant-only dir renders as the fallback skin forever.
pub fn has_base_appearance(base: &Path) -> bool {
    let dir = current_dir(base);
    dir.join("creature.svg").exists() || dir.join("creature.css").exists()
}

/// Which mode variants are still missing — the stepwise redraw contract:
/// one mode per artist pass, in this priority order.
pub fn missing_modes(base: &Path) -> Vec<&'static str> {
    let dir = current_dir(base);
    MODE_NAMES
        .into_iter()
        .filter(|mode| !dir.join(mode_variant_name(mode)).exists())
        .collect()
}

/// Atomically publish one mode-variant body. The variant is a sibling of
/// creature.svg; the base appearance is untouched.
pub fn write_mode_variant(base: &Path, mode: &str, svg: &str) -> Result<(), String> {
    if !MODE_NAMES.contains(&mode) {
        return Err(format!("unknown display mode: {mode}"));
    }
    let dir = current_dir(base);
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let name = mode_variant_name(mode);
    crate::atomic::write_atomic(&dir.join(&name), svg.as_bytes()).map_err(|err| err.to_string())
}

/// Плод — тоже облик существа, только не тела, а его урожая: вид плодов,
/// которые дом вешает на растение за результаты. Живёт рядом с телом в
/// current, потому что разделяет его судьбу: версионируется внешне,
/// санитизируется при записи и при чтении.
pub fn fruit_path(base: &Path) -> PathBuf {
    current_dir(base).join("fruit.svg")
}

pub fn write_fruit(base: &Path, svg: &str) -> Result<(), String> {
    let dir = current_dir(base);
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    crate::atomic::write_atomic(&fruit_path(base), svg.as_bytes()).map_err(|err| err.to_string())
}

/// Читает плод для композиции растения. Повторная санитизация при чтении —
/// тот же принцип, что у вариантов режимов: файл мог быть подменён вне
/// канала художника, а он попадает внутрь house-owned plant.svg.
pub fn load_fruit(base: &Path) -> Option<String> {
    let raw = read_file(&current_dir(base), "fruit.svg")?;
    sanitize_svg(&raw)
}

fn forbidden_patterns() -> [&'static str; 6] {
    [
        "javascript:",
        "@import",
        "<script",
        "url(http",
        "url('http",
        "url(\"http",
    ]
}

pub fn sanitize_css(raw: &str) -> Option<String> {
    let lowered = raw.to_lowercase();
    for pattern in forbidden_patterns() {
        if lowered.contains(pattern) {
            return None;
        }
    }
    if raw.len() as u64 > MAX_FILE_BYTES {
        return None;
    }
    Some(raw.to_string())
}

pub fn sanitize_svg(raw: &str) -> Option<String> {
    let lowered = raw.to_lowercase();
    // xmlns namespaces are identifiers, not fetches — strip the two standard
    // ones before scanning for real external references.
    let scrubbed = lowered
        .replace("http://www.w3.org/2000/svg", "")
        .replace("http://www.w3.org/1999/xlink", "");
    if lowered.contains("<script") || lowered.contains("javascript:") || scrubbed.contains("http") {
        return None;
    }
    if !lowered.contains("<svg") || !lowered.contains("</svg>") || raw.len() as u64 > MAX_FILE_BYTES
    {
        return None;
    }
    if degenerate_svg(&lowered) {
        return None;
    }
    Some(raw.to_string())
}

/// Quality gate, not safety: weak small models sometimes emit a black mess of
/// duplicated blobs that passes every security check yet is visual garbage —
/// and it once became the creature's skin. Two signatures, both conservative
/// to keep legitimate art (silhouettes, starfields, gradient work) passing:
/// an identical element repeated 3+ times draws the exact same pixels over
/// and over — zero information, loop-output signature; and 4+ solid-filled
/// shapes sharing a single fill color is a featureless mass — real creatures
/// vary fills or use gradients, a monochrome pile never carries a design.
fn degenerate_svg(lowered: &str) -> bool {
    let mut elements: Vec<String> = Vec::new();
    for tag in [
        "<circle",
        "<ellipse",
        "<rect",
        "<path",
        "<polygon",
        "<polyline",
    ] {
        let mut rest = lowered;
        while let Some(pos) = rest.find(tag) {
            let after = &rest[pos..];
            let end = after.find('>').map(|index| index + 1).unwrap_or(0);
            if end == 0 {
                break;
            }
            let chunk: String = after[..end].split_whitespace().collect();
            elements.push(chunk);
            rest = &after[end..];
        }
    }
    let mut counts = std::collections::HashMap::new();
    for element in &elements {
        let count = counts.entry(element).or_insert(0usize);
        *count += 1;
        if *count >= 3 {
            return true;
        }
    }
    let mut solid_fills = std::collections::HashSet::new();
    let mut solid_shapes = 0usize;
    for element in &elements {
        let Some(fill_pos) = element.find("fill=\"").or_else(|| element.find("fill='")) else {
            continue;
        };
        let value_start = fill_pos + 6;
        let value: String = element[value_start..]
            .chars()
            .take_while(|ch| *ch != '"' && *ch != '\'')
            .collect();
        if value.is_empty() || value == "none" || value.starts_with("url(") {
            continue;
        }
        solid_shapes += 1;
        solid_fills.insert(value);
    }
    solid_shapes >= 4 && solid_fills.len() == 1
}

pub fn current_dir(base: &Path) -> PathBuf {
    base.join("appearance").join("current")
}

pub fn versions_dir(base: &Path) -> PathBuf {
    base.join("appearance").join("versions")
}

fn read_file(dir: &Path, name: &str) -> Option<String> {
    let path = dir.join(name);
    let meta = fs::metadata(&path).ok()?;
    if meta.len() > MAX_FILE_BYTES {
        return None;
    }
    fs::read_to_string(&path).ok()
}

/// Load the raw current appearance, unsanitized content but size-capped.
pub fn load_raw_current(base: &Path) -> Option<RawAppearance> {
    let dir = current_dir(base);
    let css = read_file(&dir, "creature.css");
    let svg = read_file(&dir, "creature.svg");
    if css.is_none() && svg.is_none() {
        return None;
    }
    Some((css, svg))
}

pub fn list_versions(base: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(versions_dir(base)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    names.sort_by_key(|name| name.parse::<u64>().unwrap_or(0));
    names
}

/// Snapshot the given raw appearance into versions/<stamp>; rotate to MAX_VERSIONS.
pub fn snapshot_version(base: &Path, stamp: u64, css: &Option<String>, svg: &Option<String>) {
    if css.is_none() && svg.is_none() {
        return;
    }
    let target = versions_dir(base).join(stamp.to_string());
    if fs::create_dir_all(&target).is_err() {
        return;
    }
    if let Some(css) = css {
        let _ = fs::write(target.join("creature.css"), css);
    }
    if let Some(svg) = svg {
        let _ = fs::write(target.join("creature.svg"), svg);
    }
    let versions = list_versions(base);
    if versions.len() > MAX_VERSIONS {
        for old in versions.iter().take(versions.len() - MAX_VERSIONS) {
            let _ = fs::remove_dir_all(versions_dir(base).join(old));
        }
    }
}

fn load_version(base: &Path, stamp: &str) -> Option<RawAppearance> {
    let dir = versions_dir(base).join(stamp);
    let css = read_file(&dir, "creature.css");
    let svg = read_file(&dir, "creature.svg");
    if css.is_none() && svg.is_none() {
        return None;
    }
    Some((css, svg))
}

fn sanitize_pair(css: Option<String>, svg: Option<String>) -> (Option<String>, Option<String>) {
    let css = css.and_then(|raw| sanitize_css(&raw));
    let svg = svg.and_then(|raw| sanitize_svg(&raw));
    (css, svg)
}

/// Fallback chain: current → newest valid version → none (kernel shows).
pub fn load_appearance(base: &Path) -> (AppearancePayload, Option<RawAppearance>) {
    let versions = list_versions(base);
    let version_count = versions.len();
    if let Some(raw) = load_raw_current(base) {
        let (css, svg) = sanitize_pair(raw.0.clone(), raw.1.clone());
        if css.is_some() || svg.is_some() {
            return (
                AppearancePayload {
                    css,
                    svg,
                    source: "current".to_string(),
                    version_count,
                    mode_svgs: load_mode_variants(&current_dir(base)),
                },
                Some(raw),
            );
        }
    }
    for stamp in versions.iter().rev() {
        if let Some(raw) = load_version(base, stamp) {
            let (css, svg) = sanitize_pair(raw.0, raw.1);
            if css.is_some() || svg.is_some() {
                return (
                    AppearancePayload {
                        css,
                        svg,
                        source: format!("version:{stamp}"),
                        version_count,
                        mode_svgs: load_mode_variants(&current_dir(base)),
                    },
                    None,
                );
            }
        }
    }
    (
        AppearancePayload {
            css: None,
            svg: None,
            source: "kernel".to_string(),
            version_count,
            mode_svgs: std::collections::HashMap::new(),
        },
        None,
    )
}

/// Atomically publish a new current appearance authored by a brain.
/// Files go to temp names first, then rename over the live ones.
pub fn write_current(
    base: &Path,
    css: Option<&str>,
    svg: Option<&str>,
    author: &str,
    unix: u64,
) -> Result<(), String> {
    let dir = current_dir(base);
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let manifest = serde_json::json!({
        "author": author,
        "created_unix": unix,
        "title": "self-portrait",
    })
    .to_string();
    // write_atomic centralizes the unique temp name + rename dance — the
    // hand-rolled ".tmp" names here collided across concurrent redraw passes.
    let write_one = |name: &str, content: &str| -> Result<(), String> {
        crate::atomic::write_atomic(&dir.join(name), content.as_bytes())
            .map_err(|err| err.to_string())
    };
    write_one("skin.json", &manifest)?;
    if let Some(css) = css {
        write_one("creature.css", css)?;
    } else {
        let stale = dir.join("creature.css");
        if stale.exists() {
            fs::remove_file(stale).map_err(|err| err.to_string())?;
        }
    }
    if let Some(svg) = svg {
        write_one("creature.svg", svg)?;
    } else {
        let stale = dir.join("creature.svg");
        if stale.exists() {
            fs::remove_file(stale).map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

/// Reset the appearance to the kernel default: the current dir is emptied
/// (base body, css and every mode variant), so the fallback chain shows the
/// kernel creature. The versions archive is untouched — revert still works.
pub fn reset_appearance_to_kernel(base: &Path) -> Result<(), String> {
    let dir = current_dir(base);
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(&dir).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        if entry.path().is_file() {
            fs::remove_file(entry.path()).map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

pub fn revert_appearance(base: &Path) -> Result<(), String> {
    let versions = list_versions(base);
    let Some(latest) = versions.last() else {
        return Err("нет сохранённых версий облика".to_string());
    };
    let source = versions_dir(base).join(latest);
    let target = current_dir(base);
    fs::create_dir_all(&target).map_err(|err| err.to_string())?;
    for name in ["creature.css", "creature.svg"] {
        let from = source.join(name);
        let to = target.join(name);
        if from.exists() {
            fs::copy(&from, &to).map_err(|err| err.to_string())?;
        } else if to.exists() {
            let _ = fs::remove_file(&to);
        }
    }
    let _ = fs::remove_dir_all(&source);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizer_rejects_external_and_script() {
        assert!(sanitize_css(".ring { background: red; }").is_some());
        assert!(sanitize_css("a { background: url(http://evil) }").is_none());
        assert!(sanitize_css("@import 'x.css';").is_none());
        assert!(sanitize_css("div { behavior: url(#x) }").is_some());
        assert!(sanitize_svg("<svg><rect width='5'/></svg>").is_some());
        assert!(sanitize_svg("<svg xmlns=\"http://www.w3.org/2000/svg\"><rect/></svg>").is_some());
        assert!(sanitize_svg("<svg><image href=\"http://evil/x.png\"/></svg>").is_none());
        assert!(sanitize_svg("<svg><script>1</script></svg>").is_none());
        assert!(sanitize_svg("not svg at all").is_none());
        assert!(sanitize_svg("<svg><rect width='5'/>").is_none());
    }

    #[test]
    fn degenerate_rejects_black_mess_signatures() {
        // The incident specimen: many same-fill circles — near-duplicates at
        // shifted positions read as one featureless dark mass.
        let mess = format!(
            "<svg>{}</svg>",
            (0..6)
                .map(|i| format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"30\" fill=\"#111111\"/>",
                    40 + i * 7,
                    50 + i * 5
                ))
                .collect::<Vec<_>>()
                .join("")
        );
        assert!(sanitize_svg(&mess).is_none(), "monochrome mass must die");
        // Loop-output signature: the identical element copy-pasted 3+ times.
        let dupes = "<svg><circle cx=\"50\" cy=\"50\" r=\"20\" fill=\"#abc\"/><circle cx=\"50\" cy=\"50\" r=\"20\" fill=\"#abc\"/><circle cx=\"50\" cy=\"50\" r=\"20\" fill=\"#abc\"/></svg>";
        assert!(sanitize_svg(dupes).is_none(), "exact dupes must die");
    }

    #[test]
    fn degenerate_passes_legitimate_art() {
        // Starfield: same-fill stars at distinct positions plus varied creature
        // fills — the signature real skins carry.
        let stars = "<svg><circle cx=\"10\" cy=\"20\" r=\"1\" fill=\"#dcecff\"/><circle cx=\"80\" cy=\"30\" r=\"1.5\" fill=\"#dcecff\"/><circle cx=\"40\" cy=\"90\" r=\"1.2\" fill=\"#dcecff\"/><circle cx=\"150\" cy=\"60\" r=\"1\" fill=\"#dcecff\"/><ellipse cx=\"100\" cy=\"100\" rx=\"40\" ry=\"50\" fill=\"#8a6fae\"/><circle cx=\"90\" cy=\"95\" r=\"6\" fill=\"#ffffff\"/></svg>";
        assert!(sanitize_svg(stars).is_some(), "starfields are art");
        // Gradient-heavy creatures barely use solid fills.
        let gradient = "<svg><circle cx=\"50\" cy=\"50\" r=\"40\" fill=\"url(#g)\"/><circle cx=\"30\" cy=\"30\" r=\"20\" fill=\"url(#g)\"/><circle cx=\"70\" cy=\"30\" r=\"20\" fill=\"url(#g)\"/><circle cx=\"50\" cy=\"70\" r=\"20\" fill=\"url(#g)\"/></svg>";
        assert!(sanitize_svg(gradient).is_some(), "gradient work passes");
        // A silhouette in two tones is a design, not a mess.
        let cat = "<svg><circle cx=\"50\" cy=\"60\" r=\"30\" fill=\"#222\"/><polygon points=\"30,40 40,20 45,42\" fill=\"#222\"/><polygon points=\"70,40 60,20 55,42\" fill=\"#222\"/><circle cx=\"42\" cy=\"55\" r=\"4\" fill=\"#7fdf8e\"/><circle cx=\"58\" cy=\"55\" r=\"4\" fill=\"#7fdf8e\"/></svg>";
        assert!(sanitize_svg(cat).is_some(), "two-tone silhouette passes");
    }

    #[test]
    fn fallback_to_kernel_when_empty() {
        let dir = std::env::temp_dir().join(format!("appr-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("dir");
        let (payload, _) = load_appearance(&dir);
        assert_eq!(payload.source, "kernel");
        assert!(payload.css.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn versions_rotate_and_revert() {
        let dir = std::env::temp_dir().join(format!("appr-v-{}", std::process::id()));
        let base = dir.as_path();
        for index in 0..12u64 {
            snapshot_version(base, index, &Some(format!(".x{index}")), &None);
        }
        let versions = list_versions(base);
        assert_eq!(versions.len(), MAX_VERSIONS);
        assert!(revert_appearance(base).is_ok());
        let current = read_file(&current_dir(base), "creature.css");
        assert_eq!(current, Some(".x11".to_string()));
        assert_eq!(list_versions(base).len(), MAX_VERSIONS - 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_current_removes_stale_omitted_parts() {
        let dir = std::env::temp_dir().join(format!("appr-w-{}", std::process::id()));
        let base = dir.as_path();
        write_current(
            base,
            Some(".first { color: red; }"),
            Some("<svg><rect width='4'/></svg>"),
            "test",
            1,
        )
        .expect("first write");
        assert!(current_dir(base).join("creature.css").exists());
        assert!(current_dir(base).join("creature.svg").exists());
        write_current(base, Some(".second { color: blue; }"), None, "test", 2)
            .expect("second write");
        assert!(current_dir(base).join("creature.css").exists());
        assert!(!current_dir(base).join("creature.svg").exists());
        write_current(base, None, Some("<svg><circle r='4'/></svg>"), "test", 3)
            .expect("third write");
        assert!(!current_dir(base).join("creature.css").exists());
        assert!(current_dir(base).join("creature.svg").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
