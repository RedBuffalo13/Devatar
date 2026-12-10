use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

pub fn duckduckgo_search(query: &str, limit: usize) -> Result<Vec<SearchResult>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("empty search query".to_string());
    }
    let encoded = percent_encode_query(trimmed);
    let url = format!("https://html.duckduckgo.com/html/?q={encoded}");
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .build();
    let agent: ureq::Agent = config.into();
    let mut response = agent
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|err| format!("search request failed: {err}"))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| format!("cannot read search response: {err}"))?;
    let results = parse_results(&body, limit);
    if results.is_empty() {
        return Err("search returned no parsed results".to_string());
    }
    Ok(results)
}

/// Bing's organic results use the same scrape shape as DuckDuckGo's once did,
/// and — unlike DuckDuckGo, which now answers every datacenter request with a
/// 202 anomaly/challenge page — Bing serves real results to this user agent.
pub fn bing_search(query: &str, limit: usize) -> Result<Vec<SearchResult>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("empty search query".to_string());
    }
    let encoded = percent_encode_query(trimmed);
    // The market follows the query's alphabet: a Russian question answered
    // from en-US sources is the classic small-model failure — it reads
    // whatever the first page says, and the first page is in the wrong language.
    let mkt = if trimmed
        .chars()
        .any(|ch| ('\u{0400}'..='\u{04FF}').contains(&ch))
    {
        "ru-RU"
    } else {
        "en-US"
    };
    let url = format!("https://www.bing.com/search?q={encoded}&count=20&mkt={mkt}");
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .build();
    let agent: ureq::Agent = config.into();
    let mut response = agent
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .header("Accept-Language", "ru,en;q=0.8")
        .call()
        .map_err(|err| format!("bing request failed: {err}"))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| format!("cannot read bing response: {err}"))?;
    let results = parse_bing_results(&body, limit);
    if results.is_empty() {
        return Err("bing returned no parsed results".to_string());
    }
    Ok(results)
}

/// Web search with engine fallback: Bing first (works today), DuckDuckGo
/// second (in case the anomaly block is lifted or does not apply to the
/// user's network).
pub fn web_search(query: &str, limit: usize) -> Result<Vec<SearchResult>, String> {
    match bing_search(query, limit) {
        Ok(results) => Ok(results),
        Err(bing_err) => match duckduckgo_search(query, limit) {
            Ok(results) => Ok(results),
            Err(ddg_err) => Err(format!("bing: {bing_err}; duckduckgo: {ddg_err}")),
        },
    }
}

fn percent_encode_query(query: &str) -> String {
    let mut out = String::new();
    for byte in query.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else if byte == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        if bytes[index] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[index]);
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn decode_numeric_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("&#") {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos + 2..];
        let hex = tail.starts_with('x') || tail.starts_with('X');
        let digits_start = if hex { 1 } else { 0 };
        let end = tail[digits_start..]
            .find(|c: char| !(c.is_ascii_digit() || hex && c.is_ascii_hexdigit()))
            .unwrap_or(tail.len() - digits_start)
            + digits_start;
        let digits = &tail[digits_start..end];
        let after = &tail[end..];
        if !digits.is_empty() && after.starts_with(';') {
            let value = if hex {
                u32::from_str_radix(digits, 16).ok()
            } else {
                digits.parse::<u32>().ok()
            };
            if let Some(ch) = value.and_then(char::from_u32) {
                out.push(ch);
                rest = &after[1..];
                continue;
            }
        }
        out.push_str("&#");
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn decode_entities(input: &str) -> String {
    let input = decode_numeric_entities(input);
    let mut out = input.replace("&amp;", "&");
    for (entity, value) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&#x27;", "'"),
        ("&#39;", "'"),
        ("&#x2F;", "/"),
        ("&nbsp;", " "),
    ] {
        out = out.replace(entity, value);
    }
    out
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut inside = false;
    for ch in html.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    decode_entities(out.trim())
}

/// Extract the real target URL from a DuckDuckGo redirect href
/// (`//duckduckgo.com/l/?uddg=<percent-encoded>&rut=...`) or return direct hrefs.
fn extract_target_url(href: &str) -> Option<String> {
    let decoded_href = decode_entities(href);
    if let Some(pos) = decoded_href.find("uddg=") {
        let tail = &decoded_href[pos + "uddg=".len()..];
        let end = tail.find('&').unwrap_or(tail.len());
        let target = percent_decode(&tail[..end]);
        if target.starts_with("http") {
            return Some(target);
        }
        return None;
    }
    if decoded_href.starts_with("http") {
        return Some(decoded_href);
    }
    None
}

fn extract_links(html: &str, class: &str) -> Vec<(String, String)> {
    let needle = format!("class=\"{class}\"");
    let mut links = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        let Some(href_pos) = after.find("href=\"") else {
            rest = after;
            continue;
        };
        let href_tail = &after[href_pos + "href=\"".len()..];
        let Some(href_end) = href_tail.find('"') else {
            rest = after;
            continue;
        };
        let href = href_tail[..href_end].to_string();
        let after_href = &href_tail[href_end..];
        let Some(open_end) = after_href.find('>') else {
            rest = after;
            continue;
        };
        let body_start = &after_href[open_end + 1..];
        let Some(close) = body_start.find("</a>") else {
            rest = after;
            continue;
        };
        let body = body_start[..close].to_string();
        links.push((href, body));
        rest = &body_start[close + 4..];
    }
    links
}

pub fn parse_results(html: &str, limit: usize) -> Vec<SearchResult> {
    let titles = extract_links(html, "result__a");
    let snippets = extract_links(html, "result__snippet");
    let mut results = Vec::new();
    for (index, (href, title_html)) in titles.iter().enumerate() {
        if results.len() >= limit {
            break;
        }
        let Some(url) = extract_target_url(href) else {
            continue;
        };
        let title = strip_tags(title_html);
        if title.is_empty() {
            continue;
        }
        let snippet = snippets
            .get(index)
            .map(|(_, body)| strip_tags(body))
            .unwrap_or_default();
        results.push(SearchResult {
            title,
            url,
            snippet,
        });
    }
    results
}

/// Bing wraps every organic target in a redirect
/// (`https://www.bing.com/ck/a?...&u=a1<base64url-of-real-url>&...`).
/// The `a1` prefix is constant noise; the rest is unpadded url-safe base64.
fn decode_bing_redirect(href: &str) -> Option<String> {
    use base64::Engine;
    let decoded_href = decode_entities(href);
    if let Some(pos) = decoded_href.find("u=a1") {
        let tail = &decoded_href[pos + "u=a1".len()..];
        let end = tail.find('&').unwrap_or(tail.len());
        let payload = &tail[..end];
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(payload)
            .ok()?;
        let url = String::from_utf8_lossy(&bytes).to_string();
        if url.starts_with("http") {
            return Some(url);
        }
        return None;
    }
    if decoded_href.starts_with("http") && !decoded_href.contains("bing.com") {
        return Some(decoded_href);
    }
    None
}

/// `str::floor_char_boundary` is still unstable — the fixed 20000-byte block
/// cap below can land mid-codepoint on Cyrillic snippets and panic the slice.
fn floor_char_boundary(s: &str, mut pos: usize) -> usize {
    while pos > 0 && !s.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

/// Parse Bing organic results: each is a `<li class="b_algo">` block with the
/// title link in `<h2><a href=…>title</a></h2>` and the snippet in the first
/// `<p>` of the caption. Advertisement/answer blocks use other classes and
/// are ignored by construction.
pub fn parse_bing_results(html: &str, limit: usize) -> Vec<SearchResult> {
    let mut results = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find("<li class=\"b_algo\"") {
        if results.len() >= limit {
            break;
        }
        rest = &rest[pos + 1..];
        // the block ends at the next result or far enough ahead — h2+p live
        // within the first chunk, and slicing per-block keeps indexes local
        let block_end = rest
            .find("<li class=\"b_algo\"")
            .unwrap_or_else(|| floor_char_boundary(rest, rest.len().min(20000)));
        let block = &rest[..block_end.min(rest.len())];
        let Some(h2) = block.find("<h2>") else {
            continue;
        };
        let after_h2 = &block[h2..];
        let Some(href_pos) = after_h2.find("href=\"") else {
            continue;
        };
        let href_tail = &after_h2[href_pos + "href=\"".len()..];
        let Some(href_end) = href_tail.find('"') else {
            continue;
        };
        let Some(url) = decode_bing_redirect(&href_tail[..href_end]) else {
            continue;
        };
        let after_href = &href_tail[href_end..];
        let Some(open_end) = after_href.find('>') else {
            continue;
        };
        let body_start = &after_href[open_end + 1..];
        let Some(close) = body_start.find("</a>") else {
            continue;
        };
        let title = strip_tags(&body_start[..close]);
        if title.is_empty() {
            continue;
        }
        let caption = &block[block.len().min(h2)..];
        let snippet = match caption.find("<p") {
            Some(p_pos) => {
                let p_tail = &caption[p_pos..];
                match (p_tail.find('>'), p_tail.find("</p>")) {
                    (Some(gt), Some(end)) if gt < end => strip_tags(&p_tail[gt + 1..end]),
                    _ => String::new(),
                }
            }
            None => String::new(),
        };
        results.push(SearchResult {
            title,
            url,
            snippet,
        });
        rest = &rest[block_end.min(rest.len()).max(1)..];
    }
    results
}

pub fn results_to_markdown(
    query: &str,
    results: &[SearchResult],
    lang: avatar_core::config::Lang,
) -> String {
    let header = match lang {
        avatar_core::config::Lang::Ru => "# Поиск:",
        avatar_core::config::Lang::En => "# Search:",
    };
    let mut out = format!("{} {}\n\n", header, query.trim());
    for (index, result) in results.iter().enumerate() {
        out.push_str(&format!(
            "{}. [{}]({})\n",
            index + 1,
            result.title,
            result.url
        ));
        if !result.snippet.is_empty() {
            out.push_str(&format!("   {}\n", result.snippet));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/ddg_results.html");
    const BING_FIXTURE: &str = include_str!("../tests/fixtures/bing_results.html");

    #[test]
    fn fixture_parses_real_bing_results() {
        let results = parse_bing_results(BING_FIXTURE, 10);
        assert!(
            results.len() >= 3,
            "expected several results, got {}: {:?}",
            results.len(),
            results.iter().map(|r| &r.title).collect::<Vec<_>>()
        );
        let first = &results[0];
        assert!(
            first.title.to_lowercase().contains("rust"),
            "title: {}",
            first.title
        );
        assert_eq!(first.url, "https://rust-lang.org/");
        assert!(
            !first.snippet.is_empty(),
            "snippet empty for {}",
            first.title
        );
        for result in &results {
            assert!(result.url.starts_with("http"), "bad url: {}", result.url);
            assert!(
                !result.url.contains("bing.com/ck/"),
                "redirect not decoded: {}",
                result.url
            );
        }
    }

    #[test]
    fn numeric_entities_decode() {
        assert_eq!(
            decode_numeric_entities("Unterk&#252;nfte &#x2013; ok"),
            "Unterkünfte – ok"
        );
        assert_eq!(decode_numeric_entities("a&#xZZ;b &#;"), "a&#xZZ;b &#;");
    }

    #[test]
    fn bing_redirect_decodes_base64_target() {
        let href = "https://www.bing.com/ck/a?!&amp;p=1&amp;u=a1aHR0cHM6Ly9leGFtcGxlLmNvbS9wYXRo&amp;ntb=1";
        assert_eq!(
            decode_bing_redirect(href).as_deref(),
            Some("https://example.com/path")
        );
    }

    #[test]
    fn fixture_parses_real_duckduckgo_results() {
        let results = parse_results(FIXTURE, 10);
        assert!(
            results.len() >= 8,
            "expected ~10 results, got {}",
            results.len()
        );
        let first = &results[0];
        assert!(
            first.title.contains("rust-agent-framework"),
            "title: {}",
            first.title
        );
        assert_eq!(
            first.url,
            "https://github.com/Rust-Framework/rust-agent-framework"
        );
        assert!(!first.snippet.is_empty());
        for result in &results {
            assert!(result.url.starts_with("http"), "bad url: {}", result.url);
            assert!(
                !result.url.contains("uddg"),
                "redirect leak: {}",
                result.url
            );
            assert!(!result.title.contains('<'), "tag leak in title");
            assert!(!result.snippet.contains('<'), "tag leak in snippet");
        }
    }

    #[test]
    fn percent_roundtrip() {
        assert_eq!(
            percent_decode("https%3A%2F%2Fexample.com%2Fa%2Db"),
            "https://example.com/a-b"
        );
        assert_eq!(percent_decode("a+b"), "a b");
        assert_eq!(
            percent_encode_query("привет мир"),
            "%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82+%D0%BC%D0%B8%D1%80"
        );
    }

    #[test]
    fn entities_decoded() {
        assert_eq!(
            decode_entities("a &amp; b &lt;ok&gt; &#x27;"),
            "a & b <ok> '"
        );
    }

    #[test]
    fn strip_tags_removes_bold() {
        assert_eq!(strip_tags("A <b>Rust</b> framework"), "A Rust framework");
    }

    #[test]
    fn markdown_contains_links_and_snippets() {
        let results = parse_results(FIXTURE, 3);
        let md = results_to_markdown("rust agents", &results, avatar_core::config::Lang::Ru);
        assert!(md.starts_with("# Поиск: rust agents"));
        assert!(md.contains("](https://github.com/"));
        assert!(md.contains("1. "));
    }

    #[test]
    fn direct_href_accepted() {
        assert_eq!(
            extract_target_url("https://example.com/x"),
            Some("https://example.com/x".to_string())
        );
        assert!(extract_target_url("/relative/path").is_none());
    }
}
