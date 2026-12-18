use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Article {
    pub title: String,
    pub link: String,
    pub summary: String,
    pub source: String,
    pub published: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FeedSource {
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
}

impl FeedSource {
    pub fn builtin(&self) -> bool {
        !self.id.starts_with("custom-")
    }
}

pub fn builtin_sources() -> Vec<FeedSource> {
    let mk = |id: &str, name: &str, url: &str, enabled: bool| FeedSource {
        id: id.to_string(),
        name: name.to_string(),
        url: url.to_string(),
        enabled,
    };
    vec![
        mk("mediafax", "Mediafax", "https://www.mediafax.ro/feed", true),
        mk("digi24", "Digi24", "https://www.digi24.ro/rss", true),
        mk("g4media", "G4Media", "https://www.g4media.ro/feed", true),
        mk("hotnews", "HotNews", "https://hotnews.ro/feed", true),
        mk("dw", "Deutsche Welle", "https://rss.dw.com/rdf/rss-en-all", true),
        mk("bbc", "BBC News", "https://feeds.bbci.co.uk/news/rss.xml", true),
        mk("guardian", "The Guardian", "https://www.theguardian.com/world/rss", false),
        mk("npr", "NPR", "https://feeds.npr.org/1001/rss.xml", false),
    ]
}

pub struct FetchResult {
    pub articles: Vec<Article>,
    pub ok_sources: usize,
    pub failed_sources: usize,
    pub error: Option<String>,
}

pub fn fetch_all(sources: &[FeedSource]) -> FetchResult {
    let enabled: Vec<&FeedSource> = sources.iter().filter(|s| s.enabled).collect();
    let mut builder = reqwest::blocking::Client::builder()
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) NewsReader/1.0")
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::limited(10));
    if let Ok(ca_path) = std::env::var("SSL_CERT_FILE") {
        if let Ok(pem) = std::fs::read(&ca_path) {
            if let Ok(cert) = reqwest::Certificate::from_pem(&pem) {
                builder = builder.add_root_certificate(cert);
            }
        }
    }
    let client = builder.build();

    let client = match client {
        Ok(c) => c,
        Err(e) => {
            return FetchResult {
                articles: Vec::new(),
                ok_sources: 0,
                failed_sources: enabled.len(),
                error: Some(format!("Nu pot initializa clientul HTTP: {e}")),
            }
        }
    };

    let mut handles = Vec::new();
    for src in &enabled {
        let client = client.clone();
        let url = src.url.clone();
        let name = src.name.clone();
        handles.push(std::thread::spawn(move || {
            let result = fetch_one(&client, &url, &name);
            (name, result)
        }));
    }

    let mut articles = Vec::new();
    let mut ok = 0usize;
    let mut failed = 0usize;
    let mut first_error = None;
    for h in handles {
        let joined = h.join();
        let (name, result): (String, Result<Vec<Article>, String>) = match joined {
            Ok(v) => v,
            Err(_) => {
                failed += 1;
                continue;
            }
        };
        match result {
            Ok(mut items) => {
                ok += 1;
                articles.append(&mut items);
            }
            Err(e) => {
                failed += 1;
                if first_error.is_none() {
                    first_error = Some(format!("{name}: {e}"));
                }
            }
        }
    }

    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    articles.retain(|a| {
        let key = if a.link.is_empty() {
            a.title.to_lowercase()
        } else {
            a.link.split('?').next().unwrap_or(&a.link).to_string()
        };
        seen.insert(key)
    });
    articles.sort_by(|a, b| b.published.cmp(&a.published));
    articles.truncate(400);

    FetchResult {
        articles,
        ok_sources: ok,
        failed_sources: failed,
        error: first_error,
    }
}

fn fetch_one(client: &reqwest::blocking::Client, url: &str, name: &str) -> Result<Vec<Article>, String> {
    let resp = client
        .get(url)
        .header("Accept", "application/rss+xml, application/xml, text/xml, */*")
        .send()
        .map_err(|e| format!("cerere esuata: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    let body = resp.text().map_err(|e| format!("citire esuata: {e}"))?;
    let items = parse_feed(&body, name);
    if items.is_empty() {
        return Err("feed gol sau format necunoscut".to_string());
    }
    Ok(items)
}

fn local_name(name: &[u8]) -> String {
    let s = std::str::from_utf8(name).unwrap_or("");
    match s.split_once(':') {
        Some((_, rest)) => rest.to_ascii_lowercase(),
        None => s.to_ascii_lowercase(),
    }
}

fn parse_feed(xml: &str, source: &str) -> Vec<Article> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut items = Vec::new();
    let mut in_item = false;
    let mut current_tag = String::new();
    let mut buf = String::new();
    let empty = Article {
        title: String::new(),
        link: String::new(),
        summary: String::new(),
        source: source.to_string(),
        published: None,
    };
    let mut cur = empty.clone();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = local_name(e.name().as_ref());
                match tag.as_str() {
                    "item" | "entry" => {
                        in_item = true;
                        cur = empty.clone();
                    }
                    _ if in_item => {
                        current_tag = tag.clone();
                        buf.clear();
                        if tag == "link" {
                            for a in e.attributes().flatten() {
                                if local_name(a.key.as_ref()) == "href" {
                                    if let Ok(v) = a.unescape_value() {
                                        cur.link = v.trim().to_string();
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let tag = local_name(e.name().as_ref());
                if in_item && tag == "link" {
                    for a in e.attributes().flatten() {
                        if local_name(a.key.as_ref()) == "href" {
                            if let Ok(v) = a.unescape_value() {
                                cur.link = v.trim().to_string();
                            }
                        }
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if in_item && !current_tag.is_empty() {
                    match t.unescape() {
                        Ok(s) => buf.push_str(&s),
                        Err(_) => buf.push_str(&std::str::from_utf8(t.as_ref()).unwrap_or("")),
                    }
                }
            }
            Ok(Event::CData(t)) => {
                if in_item && !current_tag.is_empty() {
                    buf.push_str(&std::str::from_utf8(t.as_ref()).unwrap_or(""));
                }
            }
            Ok(Event::End(e)) => {
                let tag = local_name(e.name().as_ref());
                if in_item {
                    match tag.as_str() {
                        "title" => cur.title = clean_text(&buf),
                        "link" => {
                            if cur.link.is_empty() {
                                cur.link = buf.trim().to_string();
                            }
                        }
                        "description" | "summary" | "content" => {
                            if cur.summary.is_empty() {
                                cur.summary = clean_text(&buf);
                            }
                        }
                        "pubdate" | "published" | "updated" | "date" => {
                            cur.published = parse_date(buf.trim());
                        }
                        "item" | "entry" => {
                            if !cur.title.is_empty() {
                                items.push(cur.clone());
                            }
                            in_item = false;
                        }
                        _ => {}
                    }
                    current_tag.clear();
                    buf.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    items
}

fn clean_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut inside_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            c if !inside_tag => out.push(c),
            _ => {}
        }
    }
    let out = decode_entities(&out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_entities(s: &str) -> String {
    let replacements: &[(&str, &str)] = &[
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&nbsp;", " "),
        ("&bdquo;", "\u{201E}"),
        ("&rdquo;", "\u{201D}"),
        ("&mdash;", "\u{2014}"),
        ("&ndash;", "\u{2013}"),
        ("&hellip;", "\u{2026}"),
    ];
    let mut out = s.to_string();
    if out.contains("&#") {
        while let Some(pos) = out.find("&#") {
            let Some(semi) = out[pos..].find(';') else { break };
            let code = &out[pos + 2..pos + semi];
            let ch = if let Some(hex) = code.strip_prefix('x').or_else(|| code.strip_prefix('X')) {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else {
                code.parse::<u32>().ok().and_then(char::from_u32)
            };
            match ch {
                Some(c) => out.replace_range(pos..pos + semi + 1, &c.to_string()),
                None => out.replace_range(pos..pos + semi + 1, ""),
            }
        }
    }
    for (from, to) in replacements {
        out = out.replace(from, to);
    }
    out
}

fn parse_date(s: &str) -> Option<DateTime<Utc>> {
    if let Ok(dt) = DateTime::parse_from_rfc2822(s) {
        return Some(dt.into());
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.into());
    }
    for fmt in ["%a, %d %b %Y %H:%M:%S %Z", "%Y-%m-%dT%H:%M:%S%.fZ", "%d %b %Y %H:%M:%S %z"] {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, fmt) {
            return Some(DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc));
        }
        if let Ok(dt) = DateTime::parse_from_str(s, fmt) {
            return Some(dt.into());
        }
    }
    None
}

pub fn time_ago(published: Option<DateTime<Utc>>) -> String {
    match published {
        Some(dt) => {
            let secs = (Utc::now() - dt).num_seconds().max(0);
            let mins = secs / 60;
            if mins < 1 {
                "acum".to_string()
            } else if mins < 60 {
                format!("acum {mins} min")
            } else {
                let hours = mins / 60;
                if hours < 24 {
                    format!("acum {hours} h")
                } else {
                    let days = hours / 24;
                    if days == 1 {
                        "ieri".to_string()
                    } else if days < 7 {
                        format!("acum {days} zile")
                    } else {
                        dt.with_timezone(&Local).format("%d.%m.%Y %H:%M").to_string()
                    }
                }
            }
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss() {
        let xml = r#"<?xml version="1.0"?><rss version="2.0"><channel>
        <item><title>Știre &amp; test</title><link>https://ex.ro/a?utm=1</link>
        <description>&lt;p&gt;Text &bdquo;diacritice&#536;&#539;&lt;/p&gt;</description>
        <pubDate>Tue, 16 Dec 2025 10:00:00 +0200</pubDate></item>
        </channel></rss>"#;
        let items = parse_feed(xml, "Test");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Știre & test");
        assert!(items[0].link.starts_with("https://ex.ro/a"));
        assert!(items[0].summary.contains("Ș") && items[0].summary.contains("ț"));
        assert!(items[0].published.is_some());
    }

    #[test]
    fn parses_atom() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom">
        <entry><title>Titlu atom</title>
        <link href="https://ex.org/x"/>
        <summary>Sumar scurt</summary>
        <updated>2025-12-16T10:00:00Z</updated></entry></feed>"#;
        let items = parse_feed(xml, "Atom");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].link, "https://ex.org/x");
        assert_eq!(items[0].summary, "Sumar scurt");
        assert!(items[0].published.is_some());
    }

    #[test]
    fn clean_strips_html() {
        assert_eq!(clean_text("<b>Unu</b> doi &amp; trei"), "Unu doi & trei");
    }
}

#[cfg(test)]
mod net_tests {
    use super::*;
    #[test]
    #[ignore]
    fn fetches_all_builtins() {
        let res = fetch_all(&builtin_sources());
        println!("ok={} failed={} total={} err={:?}", res.ok_sources, res.failed_sources, res.articles.len(), res.error);
        for a in res.articles.iter().take(5) {
            println!("  [{}] {}", a.source, a.title);
        }
        assert!(res.ok_sources >= 6, "prea putine surse au raspuns");
        assert!(res.articles.len() >= 40, "prea putine stiri");
    }
}
