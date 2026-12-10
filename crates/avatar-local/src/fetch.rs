//! Direct page fetching for the local brain's `read` tool.
//!
//! Small local models hallucinate URLs and quote pages they never saw. The
//! only cure is real evidence: when the creature asks to read a page, we
//! download it ourselves, strip it to plain text, and feed the actual
//! content back. The fetch is deliberately tiny and safe: one GET, a size
//! cap, HTML reduced to text, and a strict address policy so the pet cannot
//! be turned into a scanner of the home network.

use std::io::Read;
use std::time::Duration;

/// Hard cap on the downloaded body — large enough for articles, small
/// enough to keep memory and latency sane.
pub const MAX_BODY_BYTES: u64 = 512 * 1024;

const USER_AGENT: &str = concat!(
    "Devatar/",
    env!("CARGO_PKG_VERSION"),
    " (+desktop-pet; direct fetch)"
);

pub struct PageText {
    pub url: String,
    pub title: String,
    pub text: String,
}

// ---------------------------------------------------------------------------
// Address policy
// ---------------------------------------------------------------------------

/// Extract host and port from a validated absolute URL, understanding the
/// `[v6]` bracket form that a naive `split(':')` mangles into a bypass.
fn host_port_of(url: &str) -> Option<(String, u16)> {
    let scheme_end = url.find("://")?;
    let scheme = &url[..scheme_end];
    let default_port: u16 = if scheme.eq_ignore_ascii_case("https") {
        443
    } else {
        80
    };
    let after = &url[scheme_end + 3..];
    let authority = after.split(['/', '?', '#']).next()?;
    // userinfo is rejected upstream, but strip it defensively anyway
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if let Some(rest) = authority.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = rest[..end].to_string();
        let port = rest[end + 1..]
            .strip_prefix(':')
            .and_then(|p| p.parse().ok())
            .unwrap_or(default_port);
        Some((host, port))
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((h, p)) => (h, p.parse().unwrap_or(default_port)),
            None => (authority, default_port),
        };
        Some((host.to_string(), port))
    }
}

fn ipv6_is_local(v6: &std::net::Ipv6Addr) -> bool {
    if v6.is_loopback() || v6.is_unspecified() {
        return true;
    }
    let segments = v6.segments();
    // fc00::/7 unique-local, fe80::/10 link-local
    if (segments[0] & 0xfe00) == 0xfc00 || (segments[0] & 0xffc0) == 0xfe80 {
        return true;
    }
    // ::ffff:a.b.c.d — IPv4-mapped addresses inherit the v4 verdict,
    // otherwise ::ffff:127.0.0.1 would waltz past the v4 loopback check.
    if let Some(v4) = v6.to_ipv4_mapped() {
        return ip_is_local(std::net::IpAddr::V4(v4));
    }
    false
}

fn ip_is_local(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let octets = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_documentation()
                // 100.64.0.0/10 carrier-grade NAT — is_shared is unstable
                || (octets[0] == 100 && (64..=127).contains(&octets[1]))
        }
        std::net::IpAddr::V6(v6) => ipv6_is_local(&v6),
    }
}

/// Validate the literal address part of a URL: scheme, host shape, and —
/// when the host is already an IP literal — the local-network blocklist.
/// DNS names cannot be judged here; the resolver check runs at fetch time.
pub fn url_allowed(url: &str) -> Result<String, String> {
    let url = url.trim();
    let lower = url.to_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("only http/https pages can be read".to_string());
    }
    if url.len() > 2000 {
        return Err("url too long".to_string());
    }
    if url.chars().any(|c| c.is_control() || c == ' ' || c == '@') {
        return Err("url contains forbidden characters".to_string());
    }
    let (host, _) = host_port_of(url).ok_or_else(|| "cannot parse host".to_string())?;
    if host.is_empty()
        || host.eq_ignore_ascii_case("localhost")
        || host.ends_with(".localhost")
        || host.to_lowercase().ends_with(".local")
        || host.to_lowercase().ends_with(".internal")
    {
        return Err("this address is not reachable for me".to_string());
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>()
        && ip_is_local(ip)
    {
        return Err("this address points inside the home network — I do not go there".to_string());
    }
    Ok(url.to_string())
}

/// DNS rebinding guard: a pretty domain name can resolve to 192.168.0.1.
/// Runs immediately before the actual request; the literal-IP case was
/// already judged by url_allowed.
fn guard_resolved_host(url: &str) -> Result<(), String> {
    let Some((host, port)) = host_port_of(url) else {
        return Err("cannot parse host".to_string());
    };
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Ok(());
    }
    use std::net::ToSocketAddrs;
    let addrs: Vec<_> = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|err| format!("cannot resolve host: {err}"))?
        .collect();
    if addrs.is_empty() {
        return Err("host resolves to nothing".to_string());
    }
    if addrs.iter().any(|addr| ip_is_local(addr.ip())) {
        return Err(
            "this address resolves inside the home network — I do not go there".to_string(),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Encodings
// ---------------------------------------------------------------------------

/// Byte 0x80..=0xBF of windows-1251 — the upper half still alive on old
/// Cyrillic pages whose charset header rusted away years ago.
fn cp1251_high(byte: u8) -> char {
    match byte {
        0x80 => 'Ђ',
        0x81 => 'Ѓ',
        0x82 => '‚',
        0x83 => 'ѓ',
        0x84 => '„',
        0x85 => '…',
        0x86 => '†',
        0x87 => '‡',
        0x88 => '€',
        0x89 => '‰',
        0x8A => 'Љ',
        0x8B => '‹',
        0x8C => 'Њ',
        0x8D => 'Ќ',
        0x8E => 'Ћ',
        0x8F => 'Џ',
        0x90 => 'ђ',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '•',
        0x96 => '–',
        0x97 => '—',
        0x98 => '\u{FFFD}',
        0x99 => '™',
        0x9A => 'љ',
        0x9B => '›',
        0x9C => 'њ',
        0x9D => 'ќ',
        0x9E => 'ћ',
        0x9F => 'џ',
        0xA0 => '\u{A0}',
        0xA1 => 'Ў',
        0xA2 => 'ў',
        0xA3 => 'Ј',
        0xA4 => '¤',
        0xA5 => 'Ґ',
        0xA6 => '¦',
        0xA7 => '§',
        0xA8 => 'Ё',
        0xA9 => '©',
        0xAA => 'Є',
        0xAB => '«',
        0xAC => '¬',
        0xAD => '\u{AD}',
        0xAE => '®',
        0xAF => 'Ї',
        0xB0 => '°',
        0xB1 => '±',
        0xB2 => 'І',
        0xB3 => 'і',
        0xB4 => 'ґ',
        0xB5 => 'µ',
        0xB6 => '¶',
        0xB7 => '·',
        0xB8 => 'ё',
        0xB9 => '№',
        0xBA => 'є',
        0xBB => '»',
        0xBC => 'ј',
        0xBD => 'Ѕ',
        0xBE => 'ѕ',
        0xBF => 'ї',
        _ => '\u{FFFD}',
    }
}

pub fn decode_cp1251(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x00..=0x7F => b as char,
            0xC0..=0xDF => char::from_u32(0x0410 + u32::from(b) - 0xC0).unwrap_or('\u{FFFD}'),
            0xE0..=0xFF => char::from_u32(0x0430 + u32::from(b) - 0xE0).unwrap_or('\u{FFFD}'),
            _ => cp1251_high(b),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// HTML reduction — byte-level ASCII scanning.
//
// The previous implementation ran `rest.to_lowercase()` per removed block:
// quadratic on big pages AND unsound, because Unicode lowercase mappings can
// change byte length, so positions found in the lowered copy do not exist in
// the original — a panic in waiting. ASCII needles in valid UTF-8 can only
// match at ASCII bytes, which are always char boundaries, so byte-scanning
// the original string is both linear and slice-safe.
// ---------------------------------------------------------------------------

fn find_ascii_ci(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    let hay = haystack.as_bytes();
    let ned = needle.as_bytes();
    if ned.is_empty() || from >= hay.len() || ned.len() > hay.len() {
        return None;
    }
    let mut i = from;
    while i + ned.len() <= hay.len() {
        if hay[i..i + ned.len()].eq_ignore_ascii_case(ned) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Cut every `<tag …>…</tag>` block out of the document in one linear pass.
/// An unclosed trailing block drops the rest of the document — deliberate:
/// a broken script tail is never article content.
fn remove_blocks(html: &str, tag: &str) -> String {
    let open_needle = format!("<{tag}");
    let close_needle = format!("</{tag}>");
    if find_ascii_ci(html, &open_needle, 0).is_none() {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0usize;
    while let Some(open) = find_ascii_ci(html, &open_needle, cursor) {
        out.push_str(&html[cursor..open]);
        let search_from = open + open_needle.len();
        let Some(close) = find_ascii_ci(html, &close_needle, search_from) else {
            break;
        };
        cursor = close + close_needle.len();
    }
    if cursor <= html.len() && find_ascii_ci(html, &open_needle, cursor).is_none() && cursor > 0 {
        // Loop ended either by exhausting opens (push remainder) or by an
        // unclosed block (drop remainder). Distinguish: an open beyond the
        // cursor means unclosed-block termination.
        out.push_str(&html[cursor..]);
    }
    out
}

fn extract_title(html: &str) -> String {
    let Some(open) = find_ascii_ci(html, "<title", 0) else {
        return String::new();
    };
    let Some(gt) = html[open..].find('>') else {
        return String::new();
    };
    let start = open + gt + 1;
    let Some(close) = find_ascii_ci(html, "</title", start) else {
        return String::new();
    };
    decode_entities(html[start..close].trim())
        .chars()
        .take(140)
        .collect()
}

fn prefer_content_region(html: &str) -> &str {
    for tag in ["article", "main"] {
        let open_needle = format!("<{tag}");
        let close_needle = format!("</{tag}>");
        if let Some(open) = find_ascii_ci(html, &open_needle, 0)
            && let Some(close) = find_ascii_ci(html, &close_needle, open)
        {
            return &html[open..close + close_needle.len()];
        }
    }
    html
}

/// Decode the handful of entities that dominate real pages. Full HTML
/// entity tables are out of scope; unknown entities stay literal.
pub fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let Some(end) = after.find(';') else {
            out.push('&');
            rest = after;
            continue;
        };
        if end > 10 {
            out.push('&');
            rest = after;
            continue;
        }
        let entity = &after[..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "#39" => Some('\''),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "laquo" => Some('«'),
            "raquo" => Some('»'),
            "hellip" => Some('…'),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        match decoded {
            Some(ch) => out.push(ch),
            None => {
                out.push('&');
                out.push_str(entity);
                out.push(';');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut depth = 0u32;
    for ch in html.chars() {
        match ch {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn normalize_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank_run = 0u32;
    for line in text.lines() {
        let collapsed: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            blank_run = 0;
            out.push_str(&collapsed);
            out.push('\n');
        }
    }
    out.trim().to_string()
}

/// Reduce raw HTML to the plain text a small model can actually use.
pub fn extract_text(html: &str) -> String {
    let region = prefer_content_region(html);
    let mut cleaned = region.to_string();
    for tag in [
        "script", "style", "noscript", "template", "svg", "form", "header", "nav", "footer",
        "aside",
    ] {
        cleaned = remove_blocks(&cleaned, tag);
    }
    let title = extract_title(region);
    let stripped = strip_tags(&cleaned);
    let decoded = decode_entities(&stripped);
    let normalized = normalize_whitespace(&decoded);
    if title.is_empty() {
        normalized
    } else {
        format!("# {title}\n\n{normalized}")
    }
}

// ---------------------------------------------------------------------------
// Fetch
// ---------------------------------------------------------------------------

/// Resolve a possibly-relative redirect Location against the page URL.
/// Covers the three shapes real servers emit: absolute, protocol-relative,
/// and root-relative. Exotic relative paths fall back to root-relative
/// treatment of the last segment — good enough for a fetch tool, and every
/// outcome is re-validated before use anyway.
fn resolve_redirect(current: &str, location: &str) -> Result<String, String> {
    let location = location.trim();
    if location.to_lowercase().starts_with("http") {
        return Ok(location.to_string());
    }
    let scheme_end = current
        .find("://")
        .ok_or_else(|| "redirect base is not absolute".to_string())?;
    let scheme = &current[..scheme_end];
    if let Some(rest) = location.strip_prefix("//") {
        return Ok(format!("{scheme}://{rest}"));
    }
    let after = &current[scheme_end + 3..];
    let authority = after.split(['/', '?', '#']).next().unwrap_or("");
    if let Some(path) = location.strip_prefix('/') {
        let _ = path;
        return Ok(format!("{scheme}://{authority}{location}"));
    }
    // bare relative: replace the last path segment of the current url
    let base_end = current.rfind('/').map(|p| p + 1).unwrap_or(current.len());
    if base_end <= scheme_end + 3 {
        return Ok(format!("{scheme}://{authority}/{location}"));
    }
    Ok(format!("{}{}", &current[..base_end], location))
}

/// Fetch a page and return plain text, capped at max_chars characters.
/// Redirects are followed manually — at most three hops, every target
/// re-validated through the same SSRF policy, because llama.cpp's default
/// auto-follow would happily 302 the pet into the router's admin page.
pub fn fetch_page_text(
    url: &str,
    max_chars: usize,
    lang: avatar_core::config::Lang,
) -> Result<PageText, String> {
    let mut current = url_allowed(url)?;
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(0)
        .build();
    let agent: ureq::Agent = config.into();

    let mut hops = 0u32;
    let mut response = loop {
        guard_resolved_host(&current)?;
        let response = agent
            .get(&current)
            .header("User-Agent", USER_AGENT)
            .header("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.5")
            .call()
            .map_err(|err| format!("page request failed: {err}"))?;
        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            if hops >= 3 {
                return Err("too many redirects".to_string());
            }
            let location = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| "redirect without a location".to_string())?
                .to_string();
            let next = resolve_redirect(&current, &location)?;
            current = url_allowed(&next)?;
            hops += 1;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(format!("page answered with status {status}"));
        }
        break response;
    };

    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    // Bytes first: deciding the encoding requires looking at raw content,
    // and a forced UTF-8 read corrupts cp1251 beyond recognition.
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_BODY_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("cannot read page body: {err}"))?;

    let cp1251 = content_type.contains("windows-1251")
        || content_type.contains("cp1251")
        || bytes.len() > 16 && {
            // Meta charset lives in the document head; it is pure ASCII, so
            // even a lossy preview finds it regardless of the real encoding.
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]).to_lowercase();
            head.contains("charset=windows-1251")
                || head.contains("charset=\"windows-1251\"")
                || head.contains("charset=cp1251")
        };
    let raw = if cp1251 {
        decode_cp1251(&bytes)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };

    let mut text = extract_text(&raw);
    if text.chars().count() > max_chars {
        text = text.chars().take(max_chars).collect();
        text.push_str(match lang {
            avatar_core::config::Lang::Ru => "\n\n[... страница обрезана, показано начало ...]",
            avatar_core::config::Lang::En => "\n\n[... page truncated, showing the beginning ...]",
        });
    }
    let title = text
        .lines()
        .next()
        .map(|line| line.trim_start_matches("# ").trim().to_string())
        .unwrap_or_default();
    Ok(PageText {
        url: current,
        title,
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_http_schemes() {
        assert!(url_allowed("file:///etc/passwd").is_err());
        assert!(url_allowed("ftp://example.com/x").is_err());
        assert!(url_allowed("javascript:alert(1)").is_err());
    }

    #[test]
    fn rejects_local_addresses() {
        assert!(url_allowed("http://localhost/x").is_err());
        assert!(url_allowed("http://127.0.0.1/x").is_err());
        assert!(url_allowed("http://192.168.1.1/").is_err());
        assert!(url_allowed("http://10.0.0.5/").is_err());
        assert!(url_allowed("http://169.254.1.1/").is_err());
        assert!(url_allowed("http://router.local/").is_err());
    }

    #[test]
    fn rejects_ipv6_and_mapped_loopbacks() {
        // Naive split(':') parsing saw "//[" as the host and let these
        // through — the exact hole the bracket parser closes.
        assert!(url_allowed("http://[::1]/x").is_err());
        assert!(url_allowed("http://[::]/x").is_err());
        assert!(url_allowed("http://[fe80::1]/x").is_err());
        assert!(url_allowed("http://[fc00::1]/x").is_err());
        assert!(url_allowed("http://[fd12::1]/x").is_err());
        assert!(url_allowed("http://[::ffff:127.0.0.1]/x").is_err());
        assert!(url_allowed("http://[::ffff:192.168.0.1]/x").is_err());
        assert!(url_allowed("http://[::ffff:8.8.8.8]/x").is_ok());
    }

    #[test]
    fn rejects_carrier_grade_and_unspecified() {
        assert!(url_allowed("http://0.0.0.0/").is_err());
        assert!(url_allowed("http://100.64.0.1/").is_err());
        assert!(url_allowed("http://255.255.255.255/").is_err());
        assert!(url_allowed("http://8.8.8.8/").is_ok());
    }

    #[test]
    fn accepts_normal_pages() {
        assert!(url_allowed("https://habr.com/ru/articles/123/").is_ok());
        assert!(url_allowed("http://example.com").is_ok());
        assert!(url_allowed("https://ru.wikipedia.org/wiki/Кот").is_ok());
    }

    #[test]
    fn strips_scripts_and_keeps_text() {
        let html = "<html><head><title>Test</title><script>evil()</script></head>\
                    <body><article><p>Hello world</p><script>more()</script></article></body></html>";
        let text = extract_text(html);
        assert!(text.contains("Hello world"));
        assert!(!text.contains("evil"));
        assert!(!text.contains("more"));
    }

    #[test]
    fn strips_chrome_chrome_chrome() {
        // Header/nav/footer/aside wrap every article on the modern web in
        // menus and cookie bars that cost real context tokens.
        let html = "<body><header><ul><li>menu item</li></ul></header>\
                    <nav>navigation junk</nav>\
                    <article><p>real content here</p></article>\
                    <aside>sidebar junk</aside><footer>footer junk</footer></body>";
        let text = extract_text(html);
        assert!(text.contains("real content here"));
        assert!(!text.contains("menu item"));
        assert!(!text.contains("navigation junk"));
        assert!(!text.contains("sidebar junk"));
        assert!(!text.contains("footer junk"));
    }

    #[test]
    fn case_insensitive_tag_scanning() {
        // Uppercase tags appear in the wild; the byte-level scanner must
        // catch them without any lowercase copy of the document.
        let html = "<BODY><ARTICLE><P>loud content</P><SCRIPT>loudEvil()</SCRIPT></ARTICLE></BODY>";
        let text = extract_text(html);
        assert!(text.contains("loud content"));
        assert!(!text.contains("loudEvil"));
    }

    #[test]
    fn unicode_heavy_pages_do_not_panic() {
        // Cyrillic text around tags — the exact shape that panicked the
        // lowercase-copy implementation (İ-style length shifts aside, any
        // multibyte content made positions unreliable in principle).
        let html =
            "<article><p>Привет, мир! Это кириллица — тест.</p><script>х()</script></article>";
        let text = extract_text(html);
        assert!(text.contains("Привет, мир!"));
        assert!(!text.contains('х'));
    }

    #[test]
    fn decodes_entities() {
        assert_eq!(decode_entities("a &amp; b &lt;c&gt;"), "a & b <c>");
        assert_eq!(decode_entities("&laquo;quote&raquo;"), "«quote»");
        assert_eq!(decode_entities("x&#8212;y"), "x—y");
        assert_eq!(decode_entities("x&#x2014;y"), "x—y");
    }

    #[test]
    fn cp1251_decodes_cyrillic() {
        // "Привет" in windows-1251 bytes.
        let bytes: &[u8] = &[0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2];
        assert_eq!(decode_cp1251(bytes), "Привет");
        // 0xC0..0xFF cover the whole alphabet; spot-check the ends.
        assert_eq!(decode_cp1251(&[0xC0]), "А");
        assert_eq!(decode_cp1251(&[0xFF]), "я");
        assert_eq!(decode_cp1251(&[0xA8, 0xB8]), "Ёё");
    }

    #[test]
    fn redirect_resolution_shapes() {
        assert_eq!(
            resolve_redirect("https://a.com/x/y", "https://b.com/z").unwrap(),
            "https://b.com/z"
        );
        assert_eq!(
            resolve_redirect("https://a.com/x/y", "//b.com/z").unwrap(),
            "https://b.com/z"
        );
        assert_eq!(
            resolve_redirect("https://a.com/x/y", "/z").unwrap(),
            "https://a.com/z"
        );
        assert_eq!(
            resolve_redirect("https://a.com/x/y", "z").unwrap(),
            "https://a.com/x/z"
        );
    }
}
