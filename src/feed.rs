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
        mk("protv", "Știrile ProTV", "https://stirileprotv.ro/rss", true),
        mk("adevarul", "Adevărul", "https://www.adevarul.ro/rss", true),
        mk("tion", "Tion (Timiș)", "https://tion.ro/feed", true),
        mk("timponline", "TimpOnline", "https://timponline.ro/feed/", true),
        mk("opiniatimisoarei", "Opinia Timișoarei", "https://opiniatimisoarei.ro/feed/", true),
        mk("ziuadevest", "Ziua de Vest", "https://www.ziuadevest.ro/feed/", true),
        mk("dw", "Deutsche Welle", "https://rss.dw.com/rdf/rss-en-all", true),
        mk("bbc", "BBC News", "https://feeds.bbci.co.uk/news/rss.xml", true),
        mk("guardian", "The Guardian", "https://www.theguardian.com/world/rss", false),
        mk("npr", "NPR", "https://feeds.npr.org/1001/rss.xml", false),
        mk("hn", "Hacker News", "https://hnrss.org/frontpage", true),
        mk("arstechnica", "Ars Technica", "https://feeds.arstechnica.com/arstechnica/index", true),
        mk("theverge", "The Verge", "https://www.theverge.com/rss/index.xml", true),
        mk("wired", "Wired", "https://www.wired.com/feed/rss", true),
        mk("engadget", "Engadget", "https://www.engadget.com/rss.xml", true),
        mk("mashable", "Mashable Tech", "https://mashable.com/feeds/rss/tech/", true),
        mk("thedecoder", "The Decoder", "https://the-decoder.com/feed/", true),
        mk("marktechpost", "MarkTechPost", "https://www.marktechpost.com/feed/", true),
        mk("omgubuntu", "OMG! Ubuntu", "https://www.omgubuntu.co.uk/feed", true),
        mk("9to5linux", "9to5Linux", "https://9to5linux.com/feed", true),
        mk("itsfoss", "It's FOSS", "https://itsfoss.com/rss/", true),
        mk("distrowatch", "DistroWatch", "https://distrowatch.com/news/dw.xml", true),
        mk("petapixel", "PetaPixel", "https://petapixel.com/feed/", true),
        mk("fstoppers", "Fstoppers", "https://www.fstoppers.com/feed", true),
        mk("diyphoto", "DIY Photography", "https://www.diyphotography.net/feed/", true),
        mk("digisport", "Digi Sport", "https://www.digisport.ro/rss", true),
        mk("prosport", "ProSport", "https://www.prosport.ro/rss", true),
        mk("bbcsport", "BBC Sport", "https://feeds.bbci.co.uk/sport/rss.xml", true),
        mk("skysports", "Sky Sports", "https://www.skysports.com/rss/12040", true),
        mk("variety", "Variety", "https://variety.com/feed/", true),
        mk("rollingstone", "Rolling Stone", "https://www.rollingstone.com/feed/", true),
        mk("kotaku", "Kotaku", "https://kotaku.com/rss", true),
        mk("pitchfork", "Pitchfork", "https://pitchfork.com/rss/news/", true),
        mk("pcgamer", "PC Gamer", "https://www.pcgamer.com/rss/", true),
    ]
}

pub struct FetchResult {
    pub articles: Vec<Article>,
    pub ok_sources: usize,
    pub failed_sources: usize,
    pub error: Option<String>,
}

pub fn http_client() -> reqwest::blocking::Client {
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
    builder.build().unwrap_or_default()
}

pub fn fetch_all(sources: &[FeedSource]) -> FetchResult {
    let enabled: Vec<&FeedSource> = sources.iter().filter(|s| s.enabled).collect();
    let client = http_client();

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

#[cfg(test)]
mod diag_tests {
    use super::*;
    #[test]
    #[ignore]
    fn empty_summary_stats() {
        let res = fetch_all(&builtin_sources());
        let mut by_src: std::collections::HashMap<String, (usize, usize)> = Default::default();
        for a in &res.articles {
            let e = by_src.entry(a.source.clone()).or_insert((0, 0));
            e.1 += 1;
            if a.summary.trim().is_empty() { e.0 += 1; }
        }
        for (src, (empty, total)) in &by_src {
            println!("{src}: {empty}/{total} fara rezumat");
        }
    }
}

pub fn fetch_article_text(url: &str) -> Result<String, String> {
    if !url.starts_with("http") {
        return Err("link invalid".to_string());
    }
    let client = http_client();
    let resp = client
        .get(url)
        .header("Accept", "text/html,application/xhtml+xml")
        .send()
        .map_err(|e| format!("cerere esuata: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let html = resp.text().map_err(|e| format!("citire esuata: {e}"))?;
    let text = extract_article_text(&html);
    if text.chars().count() < 200 {
        return Err("text insuficient gasit in pagina".to_string());
    }
    Ok(text.chars().take(20000).collect())
}

fn remove_blocks(html: &mut String, tag: &str) {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    loop {
        let lower = html.to_lowercase();
        let Some(start) = lower.find(&open) else { break };
        let Some(rel_end) = lower[start..].find(&close) else {
            html.truncate(start);
            break;
        };
        let end = start + rel_end + close.len();
        html.replace_range(start..end, " ");
    }
}

pub fn extract_article_text(html: &str) -> String {
    let mut work = html.to_string();

    loop {
        let Some(start) = work.find("<!--") else { break };
        let Some(end_rel) = work[start..].find("-->") else { break };
        let end = start + end_rel + 3;
        work.replace_range(start..end, " ");
    }
    for tag in [
        "script", "style", "noscript", "svg", "nav", "header", "footer", "aside", "form", "iframe", "button", "select", "figure", "figcaption",
    ] {
        remove_blocks(&mut work, tag);
    }

    let lower_all = work.to_lowercase();
    let region_start = lower_all.find("<article").map(|i| {
        let gt = lower_all[i..].find('>').map(|g| i + g + 1).unwrap_or(i);
        gt
    });
    let region_end = region_start
        .and_then(|s| lower_all[s..].find("</article>").map(|e| s + e));
    let region: &str = match (region_start, region_end) {
        (Some(s), Some(e)) if e > s => &work[s..e],
        _ => &work,
    };

    let lower = region.to_lowercase();
    let mut cursor = 0usize;
    let mut paras: Vec<String> = Vec::new();
    while let Some(rel) = lower[cursor..].find("<p") {
        let tag_start = cursor + rel;
        let after = tag_start + 2;
        let Some(next) = region[after..].chars().next() else { break };
        if !(next == '>' || next == ' ' || next == '\n' || next == '\t' || next == '\r' || next == '/') {
            cursor = after;
            continue;
        }
        let Some(gt_rel) = lower[after..].find('>') else { break };
        let content_start = after + gt_rel + 1;
        let Some(end_rel) = lower[content_start..].find("</p") else { break };
        let content_end = content_start + end_rel;
        let text = clean_text(&region[content_start..content_end]);
        cursor = content_end + 3;
        if text.chars().count() >= 60 && !paras.last().map(|p: &String| p == &text).unwrap_or(false) {
            paras.push(text);
        }
    }
    paras.join("\n\n")
}

#[cfg(test)]
mod extract_tests {
    use super::*;
    #[test]
    fn extracts_article_text() {
        let html = r#"<html><head><style>.x{color:red}</style><script>var a=1;</script></head>
        <body><nav>Meniu cu linkuri Meniu cu linkuri</nav>
        <article>
        <p>Acesta este un paragraf suficient de lung pentru a fi considerat continut real al articolului citit de utilizator.</p>
        <p>Al doilea paragraf la fel de lung, ca sa testam extractorul de text al aplicatiei noastre de stiri desktop.</p>
        </article><footer>Copyright 2026 Toate drepturile rezervate</footer></body></html>"#;
        let t = extract_article_text(html);
        assert!(t.contains("paragraf suficient de lung"));
        assert!(t.contains("al doilea paragraf".to_lowercase().as_str()) || t.contains("Al doilea paragraf"));
        assert!(!t.contains("var a=1"));
        assert!(!t.contains("Meniu"));
        assert!(!t.contains("Copyright"));
    }
}

fn parse_gtx(v: &serde_json::Value) -> Option<(String, String)> {
    let mut out = String::new();
    if let Some(arr) = v.get(0).and_then(|x| x.as_array()) {
        for seg in arr {
            if let Some(t) = seg.get(0).and_then(|s| s.as_str()) {
                out.push_str(t);
            }
        }
    }
    let detected = v.get(2).and_then(|x| x.as_str()).unwrap_or("").to_string();
    if out.trim().is_empty() {
        None
    } else {
        Some((out, detected))
    }
}

fn parse_chrome_ex(v: &serde_json::Value) -> Option<(String, String)> {
    let first = v.get(0)?;
    if let Some(arr) = first.as_array() {
        let text = arr.first().and_then(|x| x.as_str())?;
        let lang = arr.get(1).and_then(|x| x.as_str()).unwrap_or("").to_string();
        Some((text.to_string(), lang))
    } else {
        let text = first.as_str()?;
        Some((text.to_string(), String::new()))
    }
}

fn translate_via(
    url: &str,
    text: &str,
    target: &str,
    extra: &[(&str, &str)],
    parser: fn(&serde_json::Value) -> Option<(String, String)>,
) -> Result<(String, String), String> {
    let client = http_client();
    let mut req = client.get(url).query(&[("sl", "auto"), ("tl", target)]);
    for (k, v) in extra {
        req = req.query(&[(*k, *v)]);
    }
    let resp = req
        .query(&[("q", text)])
        .send()
        .map_err(|e| format!("cerere esuata: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let v: serde_json::Value = resp.json().map_err(|e| format!("raspuns invalid: {e}"))?;
    parser(&v).ok_or_else(|| "traducere goala".to_string())
}

pub fn translate_text(text: &str, target: &str) -> Result<(String, String), String> {
    if text.trim().is_empty() {
        return Err("text gol".to_string());
    }

    let first = translate_via(
        "https://translate.googleapis.com/translate_a/single",
        text,
        target,
        &[("client", "gtx"), ("dt", "t")],
        parse_gtx,
    );
    if let Ok(r) = first {
        return Ok(r);
    }

    translate_via(
        "https://clients5.google.com/translate_a/t",
        text,
        target,
        &[("client", "dict-chrome-ex")],
        parse_chrome_ex,
    )
}

pub fn translate_long(text: &str, target: &str) -> Result<(String, String), String> {
    let mut batches: Vec<String> = Vec::new();
    let mut cur = String::new();
    for para in text.split("\n\n") {
        if !cur.is_empty() && cur.chars().count() + para.chars().count() + 2 > 3500 {
            batches.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push_str("\n\n");
        }
        cur.push_str(para);
    }
    if !cur.is_empty() {
        batches.push(cur);
    }
    let mut detected = String::new();
    let mut out = String::new();
    for b in &batches {
        let (t, lang) = translate_text(b, target)?;
        if detected.is_empty() {
            detected = lang;
        }
        if detected == target {
            return Ok((text.to_string(), detected));
        }
        out.push_str(&t);
        if !out.ends_with('\n') {
            out.push_str("\n\n");
        }
    }
    Ok((out, detected))
}

#[cfg(test)]
mod trans_tests {
    use super::*;
    #[test]
    #[ignore]
    fn translates_to_romanian() {
        let (t, lang) = translate_text("The government approved a new law yesterday evening.", "ro").unwrap();
        println!("lang={lang} text={t}");
        assert_eq!(lang, "en");
        assert!(t.to_lowercase().contains("guvernul"));
        let long = (1..=8).map(|i| format!("Paragraph number {i} contains some meaningful English text about European politics and economy.")).collect::<Vec<_>>().join("\n\n");
        let (tl, l2) = translate_long(&long, "ro").unwrap();
        println!("long lang={l2} chars={}", tl.chars().count());
        assert_eq!(l2, "en");
        assert!(tl.to_lowercase().contains("paragraf"));
    }
}
