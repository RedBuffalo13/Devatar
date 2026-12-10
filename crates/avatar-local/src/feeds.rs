//! `feed_read` — structured reading without HTML scraping: RSS/Atom feeds
//! plus the clean JSON APIs of Wikipedia, arXiv, GitHub and Hacker News.
//!
//! Free search on a small model dies in markup noise: a search-result page
//! is 95% chrome. Feeds and APIs return the payload directly, so the whole
//! tool budget goes to content the creature can actually reason about.

use crate::fetch::{decode_entities, url_allowed};

const MAX_ITEMS: usize = 5;
const MAX_OUTPUT: usize = 2400;

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .user_agent("devatar/0.1 (companion widget)")
        .build();
    ureq::Agent::new_with_config(config)
}

fn http_get(url: &str, lang: avatar_core::config::Lang) -> Result<String, String> {
    let mut response = agent().get(url).call().map_err(|err| match lang {
        avatar_core::config::Lang::Ru => format!("запрос не удался: {err}"),
        avatar_core::config::Lang::En => format!("request failed: {err}"),
    })?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| match lang {
            avatar_core::config::Lang::Ru => format!("не смог прочитать ответ: {err}"),
            avatar_core::config::Lang::En => format!("could not read the response: {err}"),
        })?;
    Ok(body)
}

fn http_get_json(url: &str, lang: avatar_core::config::Lang) -> Result<serde_json::Value, String> {
    let body = http_get(url, lang)?;
    serde_json::from_str(&body).map_err(|err| match lang {
        avatar_core::config::Lang::Ru => format!("ответ не JSON: {err}"),
        avatar_core::config::Lang::En => format!("response is not JSON: {err}"),
    })
}

/// Pull the text of the first `tag` inside `xml` (byte scan, ASCII-case-insensitive).
fn tag_text(xml: &str, tag: &str) -> String {
    let lower = xml.to_lowercase();
    let open = format!("<{tag}");
    let Some(mut start) = lower.find(&open) else {
        return String::new();
    };
    // Skip to the end of the opening tag (attributes possible); for <link>
    // in Atom the URL lives in the href attribute, handled by the caller.
    let Some(gt) = lower[start..].find('>') else {
        return String::new();
    };
    start += gt + 1;
    let close = format!("</{tag}>");
    let Some(end) = lower[start..].find(&close) else {
        return String::new();
    };
    let raw = &xml[start..start + end];
    let raw = raw
        .trim()
        .trim_start_matches("<![cdata[")
        .trim_end_matches("]]>")
        .trim();
    // Strip any inner markup — descriptions carry full HTML.
    let mut out = String::with_capacity(raw.len());
    let mut inside = false;
    for ch in raw.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    decode_entities(out.trim())
}

/// Atom links are `<link href="..."/>`; RSS links are `<link>text</link>`.
fn link_of(item: &str) -> String {
    let lower = item.to_lowercase();
    if let Some(pos) = lower.find("<link") {
        let rest = &item[pos..];
        if let Some(href_pos) = rest.to_lowercase().find("href=\"") {
            let after = &rest[href_pos + 6..];
            if let Some(end) = after.find('"') {
                return after[..end].trim().to_string();
            }
        }
    }
    tag_text(item, "link")
}

struct FeedItem {
    title: String,
    link: String,
    summary: String,
    date: String,
}

/// Minimal RSS/Atom scanner — byte-level, case-insensitive, CDATA-aware.
/// Good enough for well-formed feeds; garbage in simply yields fewer items.
fn parse_feed(xml: &str, limit: usize) -> Vec<FeedItem> {
    let lower = xml.to_lowercase();
    let unit = if lower.contains("<entry") {
        "entry"
    } else {
        "item"
    };
    let open = format!("<{unit}");
    let close = format!("</{unit}>");
    let mut items = Vec::new();
    let mut cursor = 0usize;
    while items.len() < limit {
        let Some(pos) = lower[cursor..].find(&open) else {
            break;
        };
        let start = cursor + pos;
        let Some(end) = lower[start..].find(&close) else {
            break;
        };
        let body = &xml[start..start + end];
        cursor = start + end + close.len();
        let title = tag_text(body, "title");
        if title.is_empty() {
            continue;
        }
        let summary_raw = {
            let s = tag_text(body, "description");
            if s.is_empty() {
                tag_text(body, "summary")
            } else {
                s
            }
        };
        let summary: String = summary_raw.chars().take(220).collect();
        let date = {
            let d = tag_text(body, "pubdate");
            if d.is_empty() {
                let d = tag_text(body, "published");
                if d.is_empty() {
                    tag_text(body, "updated")
                } else {
                    d
                }
            } else {
                d
            }
        };
        items.push(FeedItem {
            title,
            link: link_of(body),
            summary,
            date,
        });
    }
    items
}

fn render_items(items: &[FeedItem], header: &str) -> String {
    let mut out = format!("{header}\n\n");
    for (idx, item) in items.iter().enumerate() {
        let date = if item.date.is_empty() {
            String::new()
        } else {
            format!(" ({})", item.date.chars().take(16).collect::<String>())
        };
        out.push_str(&format!("{}. {}{}\n", idx + 1, item.title, date));
        if !item.link.is_empty() {
            out.push_str(&format!("   {}\n", item.link));
        }
        if !item.summary.is_empty() {
            out.push_str(&format!("   {}\n", item.summary));
        }
        out.push('\n');
    }
    out.chars().take(MAX_OUTPUT).collect()
}

fn wikipedia(query: &str, lang: avatar_core::config::Lang) -> Result<String, String> {
    let encoded = query.replace(' ', "%20");
    let host = match lang {
        avatar_core::config::Lang::Ru => "ru.wikipedia.org",
        avatar_core::config::Lang::En => "en.wikipedia.org",
    };
    let search = http_get_json(
        &format!("https://{host}/w/api.php?action=opensearch&search={encoded}&limit=3&format=json"),
        lang,
    )?;
    let titles = search
        .get(1)
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let Some(first) = titles.first().and_then(|t| t.as_str()) else {
        return Ok(match lang {
            avatar_core::config::Lang::Ru => format!("Википедия: по «{query}» ничего не нашлось."),
            avatar_core::config::Lang::En => format!("Wikipedia: nothing found for «{query}»."),
        });
    };
    let title_enc = first.replace(' ', "_");
    let summary = http_get_json(
        &format!("https://{host}/api/rest_v1/page/summary/{title_enc}"),
        lang,
    )?;
    let extract = summary
        .get("extract")
        .and_then(|e| e.as_str())
        .unwrap_or("");
    let url = summary
        .get("content_urls")
        .and_then(|c| c.get("desktop"))
        .and_then(|d| d.get("page"))
        .and_then(|p| p.as_str())
        .unwrap_or("");
    let extract: String = extract.chars().take(1200).collect();
    Ok(match lang {
        avatar_core::config::Lang::Ru => format!("Википедия — {first}\n{url}\n\n{extract}"),
        avatar_core::config::Lang::En => format!("Wikipedia — {first}\n{url}\n\n{extract}"),
    })
}

fn hackernews(query: Option<&str>, lang: avatar_core::config::Lang) -> Result<String, String> {
    let url = match query {
        Some(q) if !q.is_empty() => format!(
            "https://hn.algolia.com/api/v1/search?query={}&tags=story&hitsPerPage={MAX_ITEMS}",
            q.replace(' ', "%20")
        ),
        _ => {
            format!("https://hn.algolia.com/api/v1/search?tags=front_page&hitsPerPage={MAX_ITEMS}")
        }
    };
    let json = http_get_json(&url, lang)?;
    let hits = json
        .get("hits")
        .and_then(|h| h.as_array())
        .cloned()
        .unwrap_or_default();
    let mut items = Vec::new();
    for hit in hits.iter().take(MAX_ITEMS) {
        let title = hit
            .get("title")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
        if title.is_empty() {
            continue;
        }
        items.push(FeedItem {
            title,
            link: hit
                .get("url")
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string(),
            summary: format!(
                "points: {}",
                hit.get("points").and_then(|p| p.as_i64()).unwrap_or(0)
            ),
            date: hit
                .get("created_at")
                .and_then(|d| d.as_str())
                .unwrap_or("")
                .to_string(),
        });
    }
    if items.is_empty() {
        return Ok(match lang {
            avatar_core::config::Lang::Ru => "Hacker News: ничего не нашлось.".to_string(),
            avatar_core::config::Lang::En => "Hacker News: nothing found.".to_string(),
        });
    }
    Ok(render_items(&items, "Hacker News"))
}

fn github(query: &str, lang: avatar_core::config::Lang) -> Result<String, String> {
    let json = http_get_json(
        &format!(
            "https://api.github.com/search/repositories?q={}&per_page={MAX_ITEMS}",
            query.replace(' ', "%20")
        ),
        lang,
    )?;
    let repos = json
        .get("items")
        .and_then(|i| i.as_array())
        .cloned()
        .unwrap_or_default();
    let mut items = Vec::new();
    for repo in repos.iter().take(MAX_ITEMS) {
        let name = repo
            .get("full_name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        items.push(FeedItem {
            title: format!(
                "{} ★{}",
                name,
                repo.get("stargazers_count")
                    .and_then(|s| s.as_i64())
                    .unwrap_or(0)
            ),
            link: repo
                .get("html_url")
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string(),
            summary: repo
                .get("description")
                .and_then(|d| d.as_str())
                .unwrap_or("")
                .chars()
                .take(220)
                .collect(),
            date: String::new(),
        });
    }
    if items.is_empty() {
        return Ok(match lang {
            avatar_core::config::Lang::Ru => format!("GitHub: по «{query}» ничего не нашлось."),
            avatar_core::config::Lang::En => format!("GitHub: nothing found for «{query}»."),
        });
    }
    Ok(render_items(&items, &format!("GitHub — {query}")))
}

fn arxiv(query: &str, lang: avatar_core::config::Lang) -> Result<String, String> {
    let xml = http_get(
        &format!(
            "https://export.arxiv.org/api/query?search_query=all:{}&max_results={MAX_ITEMS}",
            query.replace(' ', "%20")
        ),
        lang,
    )?;
    let items = parse_feed(&xml, MAX_ITEMS);
    if items.is_empty() {
        return Ok(match lang {
            avatar_core::config::Lang::Ru => format!("arXiv: по «{query}» ничего не нашлось."),
            avatar_core::config::Lang::En => format!("arXiv: nothing found for «{query}»."),
        });
    }
    Ok(render_items(&items, &format!("arXiv — {query}")))
}

/// The tool entry point. Input forms:
/// `wiki:запрос`, `arxiv:запрос`, `gh:запрос`, `hn` / `hn:запрос`,
/// или прямой URL RSS/Atom-фида.
pub fn feed_read_feedback(input: &str, lang: avatar_core::config::Lang) -> String {
    let input = input.trim();
    if input.is_empty() {
        return match lang {
            avatar_core::config::Lang::Ru => {
                "feed_read: пустой запрос — укажи wiki:/arxiv:/gh:/hn: или URL фида.".to_string()
            }
            avatar_core::config::Lang::En => {
                "feed_read: empty query — use wiki:/arxiv:/gh:/hn: or a feed URL.".to_string()
            }
        };
    }
    let result = if let Some(q) = input.strip_prefix("wiki:") {
        wikipedia(q.trim(), lang)
    } else if let Some(q) = input.strip_prefix("arxiv:") {
        arxiv(q.trim(), lang)
    } else if let Some(q) = input.strip_prefix("gh:") {
        github(q.trim(), lang)
    } else if input == "hn" {
        hackernews(None, lang)
    } else if let Some(q) = input.strip_prefix("hn:") {
        hackernews(Some(q.trim()), lang)
    } else if input.starts_with("http://") || input.starts_with("https://") {
        match url_allowed(input) {
            Ok(url) => http_get(&url, lang).map(|xml| {
                let items = parse_feed(&xml, MAX_ITEMS);
                if items.is_empty() {
                    match lang {
                        avatar_core::config::Lang::Ru => {
                            "Фид прочитан, но записей в нём не нашлось — возможно, это не RSS/Atom."
                                .to_string()
                        }
                        avatar_core::config::Lang::En => {
                            "Feed read, but no entries found — perhaps it is not RSS/Atom."
                                .to_string()
                        }
                    }
                } else {
                    render_items(
                        &items,
                        match lang {
                            avatar_core::config::Lang::Ru => "Фид",
                            avatar_core::config::Lang::En => "Feed",
                        },
                    )
                }
            }),
            Err(reason) => Err(reason),
        }
    } else {
        return match lang {
            avatar_core::config::Lang::Ru => {
                "feed_read: запрос должен начинаться с wiki:, arxiv:, gh:, hn: или быть URL фида."
                    .to_string()
            }
            avatar_core::config::Lang::En => {
                "feed_read: the query must start with wiki:, arxiv:, gh:, hn: or be a feed URL."
                    .to_string()
            }
        };
    };
    match result {
        Ok(text) => match lang {
            avatar_core::config::Lang::Ru => format!("РЕЗУЛЬТАТ FEED_READ:\n{text}"),
            avatar_core::config::Lang::En => format!("FEED_READ RESULT:\n{text}"),
        },
        Err(err) => match lang {
            avatar_core::config::Lang::Ru => {
                format!("feed_read не удался: {err}. Ответь ему без него.")
            }
            avatar_core::config::Lang::En => {
                format!("feed_read failed: {err}. Answer without it.")
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rss_items_parse() {
        let xml = r#"<?xml version="1.0"?>
<rss version="2.0"><channel>
<item><title>Первый</title><link>https://a.example/1</link><description><![CDATA[<p>текст <b>один</b></p>]]></description><pubDate>Sun, 06 Dec 2026</pubDate></item>
<item><title>Второй</title><link>https://a.example/2</link><description>два</description></item>
</channel></rss>"#;
        let items = parse_feed(xml, 5);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Первый");
        assert_eq!(items[0].link, "https://a.example/1");
        assert!(items[0].summary.contains("текст один"));
        assert_eq!(items[1].title, "Второй");
    }

    #[test]
    fn atom_entries_parse_with_href_links() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom">
<entry><title>Препринт</title><link href="https://arxiv.org/abs/1"/><summary>о квантах</summary><published>2026-12-01</published></entry>
</feed>"#;
        let items = parse_feed(xml, 5);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].link, "https://arxiv.org/abs/1");
        assert_eq!(items[0].summary, "о квантах");
    }

    #[test]
    fn input_validation() {
        assert!(feed_read_feedback("", avatar_core::config::Lang::Ru).contains("пустой"));
        assert!(
            feed_read_feedback("просто текст", avatar_core::config::Lang::Ru).contains("wiki:")
        );
    }
}
