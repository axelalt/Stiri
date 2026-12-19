use crate::feed::{time_ago, Article, FetchResult, FeedSource};
use chrono::{DateTime, Datelike, Local, Utc};
use eframe::egui;
use egui::{Color32, RichText};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

type TextMsg = (String, Result<String, String>);
type TransMsg = (String, String, Option<String>, Option<String>);
type TextTransMsg = (String, Result<(String, String), String>, Option<String>);

pub const CATEGORIES: &[(&str, &str)] = &[
    ("all", "Toate"),
    ("national", "Naționale"),
    ("international", "Internaționale"),
    ("local", "Locale · Banat"),
    ("it", "IT"),
    ("ai", "AI"),
    ("linux", "Linux & Mesh"),
    ("foto", "Foto"),
    ("sport", "Sport"),
    ("fun", "Divertisment"),
];

fn norm(s: &str) -> String {
    s.to_lowercase()
        .replace('ș', "s")
        .replace('ț', "t")
        .replace('ă', "a")
        .replace('â', "i")
        .replace('î', "i")
}

fn article_in_category(a: &Article, cat: &str, id_of: &HashMap<String, String>) -> bool {
    let id = id_of.get(&a.source).map(|s| s.as_str()).unwrap_or("");
    let hay = norm(&format!("{} {}", a.title, a.summary));
    let hay_raw = format!("{} {}", a.title, a.summary);
    let has_kw = |hay: &str, kw: &str| -> bool {
        let single = kw.split_whitespace().count() == 1;
        if !single {
            return hay.contains(kw);
        }
        hay.match_indices(kw).any(|(i, _)| {
            let before_ok = hay[..i]
                .chars()
                .next_back()
                .map_or(true, |c| !c.is_alphanumeric());
            before_ok
        })
    };
    let has = |words: &[&str]| words.iter().any(|w| has_kw(&hay, w));
    let has_ai_upper = hay_raw
        .split(|c: char| {
            c.is_whitespace() || "(,.:;\"„”'-)".contains(c)
        })
        .any(|w| w == "AI" || w == "A.I." || w == "Ai.");

    match cat {
        "all" => true,
        "national" => {
            matches!(id, "mediafax" | "digi24" | "g4media" | "hotnews" | "protv" | "adevarul")
        }
        "international" => matches!(id, "dw" | "bbc" | "guardian" | "npr"),
        "local" => {
            matches!(id, "tion" | "timponline" | "opiniatimisoarei" | "ziuadevest")
                || has(&[
                    "timisoara", "timis", "banat", "lugoj", "resita", "caransebes",
                    "banatul", "recas", "gatoya", "mehala", "fabric timisoara",
                ])
        }
        "it" => {
            matches!(
                id,
                "hn" | "arstechnica" | "theverge" | "wired" | "engadget" | "mashable"
            )
                || has(&[
                    "tehnologie", "software", "cyber", "cibersecuritate", "internet",
                    "smartphone", "telefon mobil", "gadget", "laptop", "semiconductor",
                    "cip", "procesor", "processor", "5g", "6g", "apple", "google",
                    "microsoft", "samsung", "nvidia", "amd", "aplicatie", "aplicatia",
                    "aplicatii", "brows", "chrome", "windows", "android", "ios",
                    "privacy", "confidentialitate", "hack", "digital",
                ])
        }
        "ai" => {
            matches!(id, "thedecoder" | "marktechpost")
                || has_ai_upper
                || has(&[
                    "inteligenta artificiala", "a.i.", "chatgpt", "openai", "gemini",
                    "llm", "artificial intelligence", "machine learning", "deep learning",
                    "chatbot", "anthropic", "copilot", "model de limbaj", "neural",
                    "retea neuronala", "agentic", "midjourney", "sora",
                ])
                || (matches!(id, "hn" | "arstechnica" | "theverge") && has(&["ai"]))
        }
        "linux" => {
            matches!(id, "omgubuntu" | "9to5linux" | "itsfoss" | "distrowatch")
                || has(&[
                    "linux", "meshcore", "meshtastic", "lorawan", "kernel", "ubuntu",
                    "fedora", "debian", "arch linux", "gnome", "kde", "open source",
                    "open-source", "opensource", "gnu/", "distro", "flatpak", "wayland",
                    "mesh network", "ham radio", "radio amator", "retelistica",
                    "comanda linux",
                ])
        }
        "foto" => {
            matches!(id, "petapixel" | "fstoppers" | "diyphoto")
                || has(&[
                    "foto", "fotografie", "fotograf", "photography", "photo",
                    "dslr", "mirrorless", "lens", "canon", "nikon", "sony a7", "dji",
                ])
        }
        "sport" => {
            matches!(id, "digisport" | "prosport" | "bbcsport" | "skysports")
                || has(&[
            "sport", "meci", "championship", "fotbal", "tenis", "handbal", "rugby",
            "olimpic", "liga", "gol", "golul", "derby", "antrenor", "stadion",
            "superliga", "turneu", "campionat", "formula 1", "f1", "steaua",
            "dinamo", "premier league",
            ])
        }
        "fun" => {
            matches!(id, "variety" | "rollingstone" | "kotaku" | "pitchfork" | "pcgamer")
                || has(&[
            "film", "serial", "muzica", "album", "concert", "festival", "spectacol",
            "teatru", "vedeta", "showbiz", "cinema", "netflix", "disney", "grammy",
            "eurovision", "box office", "streaming", "jocuri", "gaming",
            "playstation", "xbox", "nintendo", "umor",
            ])
        }
        _ => true,
    }
}

enum WorkerMsg {
    FetchDone(FetchResult),
}

#[derive(Clone, Copy)]
struct Theme {
    dark: bool,
    bg: Color32,
    card: Color32,
    card_hover: Color32,
    faint: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    border: Color32,
    ok: Color32,
    warn: Color32,
}

impl Theme {
    fn light() -> Self {
        Self {
            dark: false,
            bg: Color32::from_rgb(0xF6, 0xF8, 0xFA),
            card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            card_hover: Color32::from_rgb(0xF4, 0xF7, 0xFC),
            faint: Color32::from_rgb(0xF1, 0xF4, 0xF8),
            text: Color32::from_rgb(0x1A, 0x20, 0x2C),
            muted: Color32::from_rgb(0x64, 0x70, 0x83),
            accent: Color32::from_rgb(0x25, 0x63, 0xEB),
            border: Color32::from_rgb(0xE8, 0xEC, 0xF1),
            ok: Color32::from_rgb(0x16, 0xA3, 0x4A),
            warn: Color32::from_rgb(0xD9, 0x77, 0x06),
        }
    }

    fn dark() -> Self {
        Self {
            dark: true,
            bg: Color32::from_rgb(0x0F, 0x14, 0x1B),
            card: Color32::from_rgb(0x17, 0x1E, 0x28),
            card_hover: Color32::from_rgb(0x1E, 0x28, 0x36),
            faint: Color32::from_rgb(0x1B, 0x23, 0x30),
            text: Color32::from_rgb(0xE6, 0xEA, 0xF2),
            muted: Color32::from_rgb(0x8A, 0x97, 0xA8),
            accent: Color32::from_rgb(0x60, 0xA5, 0xFA),
            border: Color32::from_rgb(0x24, 0x2F, 0x3E),
            ok: Color32::from_rgb(0x34, 0xD3, 0x99),
            warn: Color32::from_rgb(0xFB, 0xBF, 0x24),
        }
    }

    fn summary_bg(&self, choice: SummaryBackground) -> Color32 {
        match choice {
            SummaryBackground::Default => Color32::TRANSPARENT,
            SummaryBackground::Gray => self.faint,
            SummaryBackground::Blue => {
                if self.dark {
                    Color32::from_rgb(0x17, 0x2A, 0x45)
                } else {
                    Color32::from_rgb(0xE8, 0xF1, 0xFF)
                }
            }
            SummaryBackground::Green => {
                if self.dark {
                    Color32::from_rgb(0x17, 0x35, 0x2A)
                } else {
                    Color32::from_rgb(0xE9, 0xF7, 0xEF)
                }
            }
            SummaryBackground::Purple => {
                if self.dark {
                    Color32::from_rgb(0x2B, 0x22, 0x45)
                } else {
                    Color32::from_rgb(0xF2, 0xED, 0xFF)
                }
            }
            SummaryBackground::PastelPink => {
                if self.dark {
                    Color32::from_rgb(0x4A, 0x29, 0x35)
                } else {
                    Color32::from_rgb(0xFC, 0xE4, 0xEC)
                }
            }
            SummaryBackground::PastelBlue => {
                if self.dark {
                    Color32::from_rgb(0x23, 0x3B, 0x53)
                } else {
                    Color32::from_rgb(0xE3, 0xF2, 0xFD)
                }
            }
            SummaryBackground::PastelGreen => {
                if self.dark {
                    Color32::from_rgb(0x23, 0x3D, 0x2C)
                } else {
                    Color32::from_rgb(0xE8, 0xF5, 0xE9)
                }
            }
            SummaryBackground::PastelPurple => {
                if self.dark {
                    Color32::from_rgb(0x38, 0x2D, 0x4A)
                } else {
                    Color32::from_rgb(0xF3, 0xE5, 0xF5)
                }
            }
            SummaryBackground::Butter => {
                if self.dark {
                    Color32::from_rgb(0x4A, 0x40, 0x1F)
                } else {
                    Color32::from_rgb(0xFF, 0xF9, 0xC4)
                }
            }
        }
    }

    fn page_bg(&self, choice: SummaryBackground) -> Color32 {
        match choice {
            SummaryBackground::Default => self.bg,
            _ => self.summary_bg(choice),
        }
    }

    fn surface_bg(&self, choice: SummaryBackground) -> Color32 {
        match choice {
            SummaryBackground::Default => self.card,
            _ => self.summary_bg(choice),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SummaryBackground {
    #[default]
    Default,
    Gray,
    Blue,
    Green,
    Purple,
    PastelPink,
    PastelBlue,
    PastelGreen,
    PastelPurple,
    Butter,
}

impl SummaryBackground {
    const ALL: [Self; 10] = [
        Self::Default,
        Self::Gray,
        Self::Blue,
        Self::Green,
        Self::Purple,
        Self::PastelPink,
        Self::PastelBlue,
        Self::PastelGreen,
        Self::PastelPurple,
        Self::Butter,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Default => "Implicit",
            Self::Gray => "Gri",
            Self::Blue => "Albastru",
            Self::Green => "Verde",
            Self::Purple => "Mov",
            Self::PastelPink => "Roz pastel",
            Self::PastelBlue => "Albastru pastel",
            Self::PastelGreen => "Verde pastel",
            Self::PastelPurple => "Mov pastel",
            Self::Butter => "Unt",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FontChoice {
    #[default]
    Default,
    Inter,
    #[serde(alias = "comic_neue")]
    ComicRelief,
    Roboto,
    Merriweather,
    RobotoMono,
}

impl FontChoice {
    const ALL: [Self; 6] = [
        Self::Default,
        Self::Inter,
        Self::ComicRelief,
        Self::Roboto,
        Self::Merriweather,
        Self::RobotoMono,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Default => "Implicit",
            Self::Inter => "Inter",
            Self::ComicRelief => "Comic Relief",
            Self::Roboto => "Roboto",
            Self::Merriweather => "Merriweather",
            Self::RobotoMono => "Roboto Mono",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
struct Config {
    sources: Vec<FeedSource>,
    #[serde(default)]
    dark_mode: bool,
    #[serde(default)]
    font_scale: f32,
    #[serde(default)]
    summary_background: SummaryBackground,
    #[serde(default)]
    font: FontChoice,
    #[serde(default)]
    read_links: Vec<String>,
    #[serde(default)]
    auto_translate: bool,
    #[serde(default = "default_true")]
    sidebar_open: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
struct Cache {
    articles: Vec<Article>,
    saved_at: DateTime<Utc>,
}

pub struct NewsApp {
    sources: Arc<Mutex<Vec<FeedSource>>>,
    articles: Vec<Article>,
    counts: HashMap<String, usize>,
    status: String,
    status_ok: bool,
    last_update: Option<DateTime<Local>>,
    loading: bool,
    selected: Option<String>,
    search: String,
    new_name: String,
    new_url: String,
    add_open: bool,
    rx: Receiver<WorkerMsg>,
    refresh: Arc<(Mutex<bool>, Condvar)>,
    closing: Arc<AtomicBool>,
    config_path: Option<std::path::PathBuf>,
    cache_path: Option<std::path::PathBuf>,
    theme: Theme,
    font_scale: f32,
    summary_background: SummaryBackground,
    font: FontChoice,
    detail: Option<Article>,
    read: HashSet<String>,
    text_tx: Sender<TextMsg>,
    text_rx: Receiver<TextMsg>,
    article_texts: HashMap<String, String>,
    text_pending: HashSet<String>,
    trans_tx: Sender<TransMsg>,
    trans_rx: Receiver<TransMsg>,
    translations: HashMap<String, (String, String)>,
    langs: HashMap<String, String>,
    text_trans_tx: Sender<TextTransMsg>,
    text_trans_rx: Receiver<TextTransMsg>,
    text_translations: HashMap<String, String>,
    text_trans_failed: HashSet<String>,
    text_trans_requested: HashSet<String>,
    trans_busy: bool,
    text_trans_busy: bool,
    trans_started: Option<std::time::Instant>,
    last_trans_error: Option<String>,
    text_trans_started: Option<std::time::Instant>,
    auto_translate: bool,
    show_original: bool,
    category: &'static str,
    cat_counts: HashMap<String, usize>,
    sidebar_open: bool,
}

fn config_dir() -> Option<std::path::PathBuf> {
    let dir = dirs::config_dir()?.join("newsreader");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

impl NewsApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (config_path, cache_path) = match config_dir() {
            Some(dir) => (Some(dir.join("config.json")), Some(dir.join("cache.json"))),
            None => (None, None),
        };

        let saved_cfg: Option<Config> = config_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|d| serde_json::from_str(&d).ok());

        let sources = builtin_merge(saved_cfg.as_ref().map(|c| &c.sources));
        let cached = load_cache(&cache_path);
        let (articles, last_update) = match &cached {
            Some(c) if Utc::now() - c.saved_at < chrono::Duration::hours(12) => {
                (c.articles.clone(), Some(c.saved_at.with_timezone(&Local)))
            }
            _ => (Vec::new(), None),
        };
        save_config(&config_path, &sources, saved_cfg.as_ref());

        let theme = match saved_cfg.as_ref().map(|c| c.dark_mode) {
            Some(true) => Theme::dark(),
            _ => Theme::light(),
        };
        let font_scale = saved_cfg
            .as_ref()
            .map(|c| c.font_scale)
            .filter(|s| *s >= 0.7 && *s <= 1.8)
            .unwrap_or(1.0);
        let summary_background = saved_cfg
            .as_ref()
            .map(|c| c.summary_background)
            .unwrap_or_default();
        let font = saved_cfg.as_ref().map(|c| c.font).unwrap_or_default();
        let sidebar_open = saved_cfg.as_ref().map(|c| c.sidebar_open).unwrap_or(true);
        let read: HashSet<String> = saved_cfg
            .as_ref()
            .map(|c| c.read_links.iter().cloned().collect())
            .unwrap_or_default();

        let theme_ok = theme;
        configure_fonts(&cc.egui_ctx, font);
        configure_style(&cc.egui_ctx, &theme_ok, summary_background);
        cc.egui_ctx.set_zoom_factor(font_scale);

        let sources = Arc::new(Mutex::new(sources));
        let refresh = Arc::new((Mutex::new(false), Condvar::new()));
        let closing = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel::<WorkerMsg>();
        let (text_tx, text_rx) = channel::<TextMsg>();
        let (trans_tx, trans_rx) = channel::<TransMsg>();
        let (text_trans_tx, text_trans_rx) = channel::<TextTransMsg>();
        let auto_translate = saved_cfg.as_ref().map(|c| c.auto_translate).unwrap_or(false)
            || std::env::var("NEWSREADER_AUTOTRANSLATE").as_deref() == Ok("1");

        spawn_worker(
            cc.egui_ctx.clone(),
            Arc::clone(&sources),
            Arc::clone(&refresh),
            Arc::clone(&closing),
            tx,
        );

        let counts = count_by_source(&articles);
        let cat_counts = {
            let id_of: HashMap<String, String> =
                sources.lock().unwrap().iter().map(|s| (s.name.clone(), s.id.clone())).collect();
            let mut m: HashMap<String, usize> = HashMap::new();
            for (cid, _) in CATEGORIES {
                let n = articles.iter().filter(|a| article_in_category(a, cid, &id_of)).count();
                m.insert(cid.to_string(), n);
            }
            m
        };
        Self {
            sources,
            articles,
            counts,
            status: if cached.is_some() {
                "Știri încărcate din cache; actualizez…".to_string()
            } else {
                "Se încarcă știrile…".to_string()
            },
            status_ok: true,
            last_update,
            loading: true,
            selected: None,
            search: String::new(),
            new_name: String::new(),
            new_url: String::new(),
            add_open: false,
            rx,
            refresh,
            closing,
            config_path,
            cache_path,
            theme: theme_ok,
            font_scale,
            summary_background,
            font,
            detail: None,
            read,
            text_tx,
            text_rx,
            article_texts: HashMap::new(),
            text_pending: HashSet::new(),
            trans_tx,
            trans_rx,
            translations: HashMap::new(),
            langs: HashMap::new(),
            text_trans_tx,
            text_trans_rx,
            text_translations: HashMap::new(),
            text_trans_failed: HashSet::new(),
            text_trans_requested: HashSet::new(),
            trans_busy: false,
            text_trans_busy: false,
            trans_started: None,
            text_trans_started: None,
            last_trans_error: None,
            auto_translate,
            show_original: false,
            category: "all",
            cat_counts,
            sidebar_open,
        }
    }

    fn persist_config(&self) {
        let guard = self.sources.lock().unwrap();
        save_config(&self.config_path, &guard, Some(&self.cfg_extra()));
    }

    fn cfg_extra(&self) -> Config {
        Config {
            sources: Vec::new(),
            dark_mode: self.theme.dark,
            font_scale: self.font_scale,
            summary_background: self.summary_background,
            font: self.font,
            read_links: self.read.iter().cloned().collect(),
            auto_translate: self.auto_translate,
            sidebar_open: self.sidebar_open,
        }
    }

    fn set_translate(&mut self, on: bool) {
        self.auto_translate = on;
        if !on {
            self.translations.clear();
            self.text_translations.clear();
            self.langs.clear();
            self.text_trans_failed.clear();
            self.text_trans_requested.clear();
        }
        self.persist_config();
    }

    fn set_theme(&mut self, ctx: &egui::Context, dark: bool) {
        self.theme = if dark { Theme::dark() } else { Theme::light() };
        configure_style(ctx, &self.theme, self.summary_background);
        self.persist_config();
    }

    fn set_font_scale(&mut self, ctx: &egui::Context, scale: f32) {
        self.font_scale = scale.clamp(0.8, 1.6);
        ctx.set_zoom_factor(self.font_scale);
        self.persist_config();
    }

    fn set_summary_background(&mut self, ctx: &egui::Context, background: SummaryBackground) {
        self.summary_background = background;
        configure_style(ctx, &self.theme, background);
        self.persist_config();
    }

    fn set_font(&mut self, ctx: &egui::Context, font: FontChoice) {
        self.font = font;
        configure_fonts(ctx, font);
        self.persist_config();
    }

    fn open_detail(&mut self, ctx: &egui::Context, article: Article) {
        self.show_original = false;
        if !article.link.is_empty() {
            self.read.insert(article.link.clone());
            self.persist_config();
            if !self.article_texts.contains_key(&article.link)
                && self.text_pending.insert(article.link.clone())
            {
                let link = article.link.clone();
                let tx = self.text_tx.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let res = crate::feed::fetch_article_text(&link);
                    let _ = tx.send((link, res));
                    ctx.request_repaint();
                });
            }
        }
        self.detail = Some(article);
    }

    fn mark_all_read(&mut self) {
        for a in &self.articles {
            if !a.link.is_empty() {
                self.read.insert(a.link.clone());
            }
        }
        self.persist_config();
    }

    fn save_cache(&self) {
        if let Some(path) = &self.cache_path {
            let cache = Cache {
                articles: self.articles.clone(),
                saved_at: Utc::now(),
            };
            if let Ok(json) = serde_json::to_string(&cache) {
                let _ = std::fs::write(path, json);
            }
        }
    }

    fn visible_articles(&self) -> Vec<&Article> {
        let query = self.search.to_lowercase();
        let id_of: HashMap<String, String> = self
            .sources
            .lock()
            .unwrap()
            .iter()
            .map(|s| (s.name.clone(), s.id.clone()))
            .collect();
        self.articles
            .iter()
            .filter(|a| {
                if self.category != "all" && !article_in_category(a, self.category, &id_of) {
                    return false;
                }
                if let Some(src) = &self.selected {
                    if &a.source != src {
                        return false;
                    }
                }
                if query.is_empty() {
                    true
                } else {
                    a.title.to_lowercase().contains(&query)
                        || a.summary.to_lowercase().contains(&query)
                        || self
                            .translations
                            .get(&a.link)
                            .map(|(t, s)| {
                                t.to_lowercase().contains(&query)
                                    || s.to_lowercase().contains(&query)
                            })
                            .unwrap_or(false)
                }
            })
            .collect()
    }
}

impl eframe::App for NewsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::FetchDone(result) => {
                    if result.ok_sources > 0 || result.failed_sources == 0 {
                        if !result.articles.is_empty() {
                            self.articles = result.articles;
                            self.counts = count_by_source(&self.articles);
                            let id_of: HashMap<String, String> = self
                                .sources
                                .lock()
                                .unwrap()
                                .iter()
                                .map(|s| (s.name.clone(), s.id.clone()))
                                .collect();
                            for (cid, _) in CATEGORIES {
                                let n = self
                                    .articles
                                    .iter()
                                    .filter(|a| article_in_category(a, cid, &id_of))
                                    .count();
                                self.cat_counts.insert(cid.to_string(), n);
                            }
                            self.last_update = Some(Local::now());
                            self.save_cache();
                        }
                        self.status = if result.failed_sources == 0 {
                            format!("Toate cele {} surse au răspuns", result.ok_sources)
                        } else {
                            format!(
                                "{} surse OK, {} cu probleme{}",
                                result.ok_sources,
                                result.failed_sources,
                                result
                                    .error
                                    .as_ref()
                                    .map(|e| format!(" ({e})"))
                                    .unwrap_or_default()
                            )
                        };
                        self.status_ok = result.failed_sources == 0;
                        self.loading = false;
                    }
                }
            }
        }

        while let Ok((link, res)) = self.text_rx.try_recv() {
            self.text_pending.remove(&link);
            if let Ok(text) = res {
                self.article_texts.insert(link, text);
            }
        }

        while let Ok((link, detected, title_t, summary_t)) = self.trans_rx.try_recv() {
            self.trans_busy = false;
            self.trans_started = None;
            if let Some(msg) = detected.strip_prefix("err:") {
                self.langs.insert(link, "err".to_string());
                self.last_trans_error = Some(msg.to_string());
                continue;
            }
            if detected.is_empty() {
                continue;
            }
            self.last_trans_error = None;
            self.langs.insert(link.clone(), detected);
            if let (Some(t), Some(s)) = (title_t, summary_t) {
                self.translations.insert(link, (t, s));
            }
        }

        while let Ok((link, res, title_t)) = self.text_trans_rx.try_recv() {
            self.text_trans_busy = false;
            self.text_trans_started = None;
            if let Err(e) = &res {
                if std::env::var("NEWSREADER_DEBUG").as_deref() == Ok("1") {
                    eprintln!("[texttrans] FAILED: {e}");
                }
            }
            match res {
                Ok((text, lang)) => {
                    if lang == "ro" {
                        self.langs.insert(link.clone(), "ro".to_string());
                    } else if !text.is_empty() {
                        self.text_translations.insert(link.clone(), text);
                        if let Some(t) = title_t {
                            self.translations
                                .entry(link.clone())
                                .or_insert_with(|| (t, String::new()));
                        }
                    }
                }
                Err(e) => {
                    self.last_trans_error = Some(e.clone());
                    self.text_trans_failed.insert(link);
                }
            }
        }

        let list_timed_out = self
            .trans_started
            .map(|t| t.elapsed() > std::time::Duration::from_secs(90))
            .unwrap_or(false);
        if self.auto_translate && (!self.trans_busy || list_timed_out) {
            let ro_names: HashSet<String> = {
                let guard = self.sources.lock().unwrap();
                guard
                    .iter()
                    .filter(|s| {
                        matches!(
                            s.id.as_str(),
                            "mediafax" | "digi24" | "g4media" | "hotnews" | "tion"
                                | "protv" | "adevarul" | "digisport" | "prosport"
                                | "timponline" | "opiniatimisoarei" | "ziuadevest"
                        )
                    })
                    .map(|s| s.name.clone())
                    .collect()
            };
            let candidate = self
                .articles
                .iter()
                .take(300)
                .filter(|a| !a.link.is_empty() && !ro_names.contains(&a.source))
                .filter(|a| !self.translations.contains_key(&a.link))
                .filter(|a| {
                    match self.langs.get(&a.link) {
                        Some(l) => l != "ro" && l != "err",
                        None => true,
                    }
                })
                .take(40)
                .next()
                .cloned();
            if let Some(a) = candidate {
                if std::env::var("NEWSREADER_DEBUG").as_deref() == Ok("1") {
                    eprintln!("[trans] spawning for: {}", &a.title);
                }
                self.trans_busy = true;
                self.trans_started = Some(std::time::Instant::now());
                let link = a.link.clone();
                let title = a.title.clone();
                let summary = a.summary.clone();
                let tx = self.trans_tx.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let mut title_t = None;
                    let mut summary_t = None;
                    let detected = match crate::feed::translate_text(&title, "ro") {
                        Ok((t, lang)) => {
                            title_t = Some(t);
                            lang
                        }
                        Err(e) => {
                            if std::env::var("NEWSREADER_DEBUG").as_deref() == Ok("1") {
                                eprintln!("[trans] title FAILED: {e}");
                            }
                            format!("err:{e}")
                        }
                    };
                    if title_t.is_some() && !summary.is_empty() {
                        if let Ok((s, _)) = crate::feed::translate_text(&summary, "ro") {
                            summary_t = Some(s);
                        }
                    }
                    if std::env::var("NEWSREADER_DEBUG").as_deref() == Ok("1") {
                        eprintln!("[trans] link={link} detected={detected} title_ok={} summary_ok={}", title_t.is_some(), summary_t.is_some());
                    }
                    let _ = tx.send((link, detected, title_t, summary_t));
                    ctx.request_repaint();
                });
            }
        }

        let link_of = self.detail.as_ref().map(|d| d.link.clone()).unwrap_or_default();
        let trans_timed_out = self
            .text_trans_started
            .map(|t| t.elapsed() > std::time::Duration::from_secs(90))
            .unwrap_or(false);
        if (self.auto_translate || self.text_trans_requested.contains(&link_of))
            && (!self.text_trans_busy || trans_timed_out)
        {
            if let Some(a) = self.detail.clone() {
                if !a.link.is_empty()
                    && self.article_texts.contains_key(&a.link)
                    && !self.text_translations.contains_key(&a.link)
                    && !self.text_trans_failed.contains(&a.link)
                {
                    let lang_ok = match self.langs.get(&a.link) {
                        Some(l) => l != "ro" && l != "err",
                        None => true,
                    };
                    if lang_ok {
                        self.text_trans_busy = true;
                        self.text_trans_started = Some(std::time::Instant::now());
                        let link = a.link.clone();
                        let text = self.article_texts[&a.link].clone();
                        let tx = self.text_trans_tx.clone();
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            let res = crate::feed::translate_long(&text, "ro");
                            let title_t = res
                                .as_ref()
                                .ok()
                                .and_then(|_| crate::feed::translate_text(&a.title, "ro").ok())
                                .map(|(t, _)| t);
                            let _ = tx.send((link, res, title_t));
                            ctx.request_repaint();
                        });
                    }
                }
            }
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.detail.is_some() {
            self.detail = None;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::R)) {
            self.request_refresh();
        }

        if self.sidebar_open {
            self.render_sidebar(ctx);
        }
        self.render_main(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.closing.store(true, Ordering::SeqCst);
        let (lock, cvar) = &*self.refresh;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }
}

impl NewsApp {
    fn request_refresh(&mut self) {
        self.loading = true;
        let (lock, cvar) = &*self.refresh;
        let mut flag = lock.lock().unwrap();
        *flag = true;
        cvar.notify_one();
    }

    fn render_sidebar(&mut self, ctx: &egui::Context) {
        let surface_bg = self.theme.surface_bg(self.summary_background);
        egui::SidePanel::left("nav")
            .exact_width(236.0)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(surface_bg).inner_margin(egui::Margin::symmetric(12, 14)))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Știri").size(22.0).strong().color(self.theme.accent));
                        if ui
                            .small_button("«")
                            .on_hover_text("Ascunde lista de surse")
                            .clicked()
                        {
                            self.sidebar_open = false;
                            self.persist_config();
                        }
                    });
                    ui.label(RichText::new("surse verificate, fără paywall").size(11.0).color(self.theme.muted));
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);

                    egui::TopBottomPanel::bottom("nav_footer")
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 6)))
                        .show_inside(ui, |ui| {
                            ui.separator();
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let dot = if self.status_ok { self.theme.ok } else { self.theme.warn };
                                let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                                ui.painter().circle_filled(r.center(), 4.0, dot);
                                ui.label(RichText::new(&self.status).size(11.0).color(self.theme.muted));
                            });
                            if let Some(err) = &self.last_trans_error {
                                ui.label(
                                    RichText::new(format!("Traducere: {err}"))
                                        .size(11.0)
                                        .color(self.theme.warn),
                                );
                            }
                            let updated = match self.last_update {
                                Some(t) => format!("Actualizat: {}", t.format("%H:%M, %d.%m")),
                                None => "Niciun update încă".to_string(),
                            };
                            ui.label(RichText::new(updated).size(11.0).color(self.theme.muted));
                            ui.label(
                                RichText::new(concat!(
                                    "auto-refresh la fiecare oră · v",
                                    env!("CARGO_PKG_VERSION")
                                ))
                                .size(11.0)
                                .color(self.theme.muted),
                            );
                            let refresh_label =
                                if self.loading { "Se actualizează…" } else { "⟳ Actualizează acum" };
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(refresh_label).color(Color32::WHITE).strong(),
                                    )
                                    .fill(self.theme.accent)
                                    .min_size(egui::vec2(ui.available_width(), 32.0)),
                                )
                                .clicked()
                            {
                                self.request_refresh();
                            }
                        });

                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show_inside(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .auto_shrink(false)
                                .show(ui, |ui| {
                    let all_selected = self.selected.is_none();
                    ui.horizontal(|ui| {
                        if self.source_row(ui, "Toate sursele", all_selected, self.articles.len(), None) {
                            self.selected = None;
                        }
                    });
                    ui.add_space(4.0);

                    let sources = self.sources.lock().unwrap().clone();
                    for src in &sources {
                        let count = self.counts.get(&src.name).copied().unwrap_or(0);
                        let is_sel = self.selected.as_deref() == Some(src.name.as_str());

                        ui.horizontal(|ui| {
                            let mut checked = src.enabled;
                            if ui.add(egui::Checkbox::without_text(&mut checked)).changed()
                                && checked != src.enabled
                            {
                                let mut guard = self.sources.lock().unwrap();
                                if let Some(s) = guard.iter_mut().find(|s| s.id == src.id) {
                                    s.enabled = checked;
                                }
                                self.persist_config();
                            }
                            if self.source_row(ui, &src.name, is_sel, count, None) {
                                self.selected = Some(src.name.clone());
                                self.category = "all";
                            }
                            if !src.builtin() && ui.small_button("×").clicked() {
                                let mut guard = self.sources.lock().unwrap();
                                guard.retain(|s| s.id != src.id);
                                self.persist_config();
                            }
                        });
                    }

                    ui.add_space(6.0);
                    egui::CollapsingHeader::new(
                        RichText::new("＋ Adaugă sursă RSS").size(13.0).color(self.theme.accent),
                    )
                    .default_open(self.add_open)
                    .show(ui, |ui| {
                        ui.add_space(2.0);
                        ui.add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(&mut self.new_name).hint_text("Nume"),
                        );
                        ui.add_space(4.0);
                        ui.add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(&mut self.new_url).hint_text("https://…/feed"),
                        );
                        ui.add_space(4.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Adaugă").color(Color32::WHITE))
                                    .fill(self.theme.accent),
                            )
                            .clicked()
                        {
                            let name = self.new_name.trim().to_string();
                            let url = self.new_url.trim().to_string();
                            if !name.is_empty() && url.starts_with("http") {
                                let id = format!("custom-{}", chrono::Utc::now().timestamp_millis());
                                let mut guard = self.sources.lock().unwrap();
                                guard.push(FeedSource { id, name, url, enabled: true });
                                self.persist_config();
                                self.new_name.clear();
                                self.new_url.clear();
                                drop(guard);
                                self.request_refresh();
                            }
                        }
                    });

                    if ui
                        .add(egui::Button::new(RichText::new("Marchează tot ca citit").size(12.0)))
                        .clicked()
                    {
                        self.mark_all_read();
                    }
                            });
                        });

                });
            });
    }

    fn render_main(&mut self, ctx: &egui::Context) {
        let page_bg = self.theme.page_bg(self.summary_background);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(page_bg).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                if self.detail.is_some() {
                    self.render_detail(ui);
                    return;
                }
                if let Some(a) = self.render_list(ui) {
                    self.open_detail(ctx, a);
                }
            });
    }

    fn appearance_controls(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Fundal pagină").size(12.0).strong().color(theme.muted));
            let mut background = self.summary_background;
            egui::ComboBox::from_id_salt("summary-background")
                .selected_text(background.label())
                .show_ui(ui, |ui| {
                    for choice in SummaryBackground::ALL {
                        ui.selectable_value(&mut background, choice, choice.label());
                    }
                });
            if background != self.summary_background {
                self.set_summary_background(ui.ctx(), background);
            }

            ui.label(RichText::new("Font").size(12.0).strong().color(theme.muted));
            let mut font = self.font;
            egui::ComboBox::from_id_salt("app-font")
                .selected_text(font.label())
                .show_ui(ui, |ui| {
                    for choice in FontChoice::ALL {
                        ui.selectable_value(&mut font, choice, choice.label());
                    }
                });
            if font != self.font {
                self.set_font(ui.ctx(), font);
            }
        });
    }

    fn render_list(&mut self, ui: &mut egui::Ui) -> Option<Article> {
        let theme = self.theme;
        ui.horizontal(|ui| {
            let mut controls_width = 190.0;
            if !self.sidebar_open {
                if ui
                    .button("☰")
                    .on_hover_text("Arată lista de surse")
                    .clicked()
                {
                    self.sidebar_open = true;
                    self.persist_config();
                }
                controls_width += 30.0;
            }
            let search_width = (ui.available_width() - controls_width).max(200.0);
            ui.add_sized(
                [search_width, 30.0],
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("🔍  Caută în titluri și descrieri…"),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(RichText::new("A−").size(13.0))
                    .on_hover_text("Micșorează fontul")
                    .clicked()
                {
                    self.set_font_scale(ui.ctx(), self.font_scale - 0.1);
                }
                if ui
                    .button(RichText::new("A+").size(13.0))
                    .on_hover_text("Mărește fontul")
                    .clicked()
                {
                    self.set_font_scale(ui.ctx(), self.font_scale + 0.1);
                }
                if ui
                    .button(if theme.dark { "☀" } else { "🌙" })
                    .on_hover_text(if theme.dark { "Temă luminoasă" } else { "Temă întunecată" })
                    .clicked()
                {
                    let dark = !theme.dark;
                    self.set_theme(ui.ctx(), dark);
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("🌐 RO")
                                .size(13.0)
                                .strong()
                                .color(if self.auto_translate {
                                    Color32::WHITE
                                } else {
                                    theme.text
                                }),
                        )
                        .fill(if self.auto_translate {
                            theme.accent
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(egui::Stroke::new(1.0_f32, theme.accent)),
                    )
                    .on_hover_text("Traducere automată în română pentru sursele străine")
                    .clicked()
                {
                    self.set_translate(!self.auto_translate);
                }
            });
        });
        self.appearance_controls(ui);
        ui.add_space(8.0);

        ui.horizontal(|ui| {
        egui::ScrollArea::horizontal()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
                for (cid, label) in CATEGORIES {
                    let sel = self.category == *cid;
                    let count = self.cat_counts.get(*cid).copied().unwrap_or(0);
                    let text = if *cid == "all" {
                        label.to_string()
                    } else {
                        format!("{label} · {count}")
                    };
                    let rt = RichText::new(text)
                        .size(13.0)
                        .strong()
                        .color(if sel { Color32::WHITE } else { theme.text });
                    let fill = if sel {
                        theme.accent
                    } else {
                        theme.surface_bg(self.summary_background)
                    };
                    if ui
                        .add(
                            egui::Button::new(rt)
                                .fill(fill)
                                .stroke(egui::Stroke::new(1.0_f32, if sel { theme.accent } else { theme.border })),
                        )
                        .clicked()
                    {
                        self.category = cid;
                        self.selected = None;
                    }
                }
            });
        });
        ui.add_space(8.0);

        let items = self.visible_articles();
        if items.is_empty() && self.loading {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Se descarcă știrile…").size(16.0).color(theme.muted));
            });
            return None;
        }
        if items.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Nicio știre nu se potrivește.").size(16.0).color(theme.muted));
                ui.label(
                    RichText::new("Încearcă alt filtru sau apasă „Actualizează acum”.")
                        .size(13.0)
                        .color(theme.muted),
                );
            });
            return None;
        }

        let mut clicked: Option<Article> = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 4.0);
                let mut last_day = String::new();
                for article in items {
                    let day = day_label(article.published);
                    if day != last_day {
                        ui.add_space(8.0);
                        ui.label(RichText::new(&day).size(13.0).strong().color(theme.muted));
                        ui.add_space(2.0);
                        last_day = day;
                    }
                    let is_read = !article.link.is_empty() && self.read.contains(&article.link);
                    let (title_disp, summary_disp, translated) =
                        match self.translations.get(&article.link) {
                            Some((t, s)) if !t.is_empty() => {
                                let s = if s.is_empty() {
                                    article.summary.clone()
                                } else {
                                    s.clone()
                                };
                                (t.clone(), s, true)
                            }
                            _ => (
                                article.title.clone(),
                                article.summary.clone(),
                                false,
                            ),
                        };
                    let options = ArticleCardOptions {
                        summary_background: self.summary_background,
                        read: is_read,
                        translated,
                    };
                    if article_card(ui, article, &title_disp, &summary_disp, &theme, options) {
                        clicked = Some(article.clone());
                    }
                }
                ui.add_space(16.0);
            });

        clicked
    }

    fn render_detail(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let Some(a) = self.detail.clone() else { return };
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.set_max_width(760.0);
                if ui.button("← Înapoi  (Esc)").clicked() {
                    self.detail = None;
                    return;
                }
                ui.add_space(10.0);
                self.appearance_controls(ui);
                ui.add_space(8.0);
                let title_disp = self
                    .translations
                    .get(&a.link)
                    .filter(|(t, _)| !t.is_empty())
                    .map(|(t, _)| t.clone())
                    .unwrap_or_else(|| a.title.clone());
                ui.add(
                    egui::Label::new(RichText::new(&title_disp).size(21.0).strong().color(theme.text))
                        .wrap(),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&a.source).size(13.0).strong().color(theme.accent));
                    let ago = time_ago(a.published);
                    if !ago.is_empty() {
                        ui.label(RichText::new(format!("• {ago}")).size(13.0).color(theme.muted));
                    }
                    if self.translations.contains_key(&a.link) {
                        ui.label(RichText::new("• tradus automat").size(12.0).color(theme.muted));
                    }
                });
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                let summary_disp = self
                    .translations
                    .get(&a.link)
                    .map(|(_, summary)| summary.clone())
                    .filter(|summary| !summary.is_empty())
                    .unwrap_or_else(|| a.summary.clone());
                if !summary_disp.is_empty() {
                    ui.label(RichText::new("Rezumat").size(13.0).strong().color(theme.muted));
                    ui.add_space(4.0);
                    summary_block(
                        ui,
                        &theme,
                        self.summary_background,
                        &summary_disp,
                        16.0,
                        theme.text,
                    );
                    ui.add_space(12.0);
                }

                let orig = self.article_texts.get(&a.link).cloned();
                let trans = self.text_translations.get(&a.link).cloned();
                let fetch_failed = self.text_trans_failed.contains(&a.link);

                if let (Some(_), Some(_)) = (&orig, &trans) {
                    if ui
                        .add(
                            egui::Button::new(RichText::new(if self.show_original {
                                "Arată traducerea"
                            } else {
                                "Arată originalul"
                            })
                            .size(12.0)),
                        )
                        .clicked()
                    {
                        self.show_original = !self.show_original;
                    }
                    ui.add_space(6.0);
                } else if !a.link.is_empty()
                    && orig.is_some()
                    && !self.auto_translate
                    && !self.text_translations.contains_key(&a.link)
                    && !self.text_trans_failed.contains(&a.link)
                {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("🌐 Traducerea în română").size(12.0),
                            ),
                        )
                        .clicked()
                    {
                        self.text_trans_requested.insert(a.link.clone());
                    }
                    ui.add_space(6.0);
                }

                let body: Option<String> = if self.show_original {
                    orig.clone()
                } else {
                    trans.clone().or_else(|| orig.clone())
                };

                match body {
                    Some(text) => {
                        let translating = (self.auto_translate
                            || self.text_trans_requested.contains(&a.link))
                            && trans.is_none()
                            && !self.show_original
                            && !fetch_failed
                            && !a.link.is_empty()
                            && match self.langs.get(&a.link) {
                                Some(l) => l != "ro" && l != "err",
                                None => true,
                            };
                        if translating {
                            ui.label(
                                RichText::new("Traducerea se încarcă… poți citi originalul până atunci.")
                                    .size(12.5)
                                    .color(theme.muted),
                            );
                            ui.add_space(4.0);
                        }
                        for para in text.split("\n\n") {
                            let para = para.trim();
                            if para.is_empty() {
                                continue;
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(para).size(16.0).color(theme.text),
                                )
                                .wrap(),
                            );
                            ui.add_space(8.0);
                        }
                    }
                    None if fetch_failed || a.link.is_empty() => {
                        if a.summary.is_empty() {
                            ui.label(
                                RichText::new(
                                    "Această sursă nu oferă un rezumat, iar textul complet nu a putut fi preluat.",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                        } else {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(
                                    "Textul complet nu a putut fi preluat automat — deschide articolul în browser.",
                                )
                                .size(13.0)
                                .color(theme.muted),
                            );
                        }
                    }
                    None => {
                        ui.label(
                            RichText::new("Se încarcă textul complet al articolului…")
                                .size(15.0)
                                .color(theme.muted),
                        );
                        ui.add_space(8.0);
                    }
                }

                ui.add_space(16.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("↗  Deschide articolul complet în browser")
                                .color(Color32::WHITE)
                                .strong(),
                        )
                        .fill(theme.accent)
                        .min_size(egui::vec2(320.0, 34.0)),
                    )
                    .clicked()
                {
                    open_in_browser(if a.link.is_empty() { &a.title } else { &a.link });
                }
            });
    }

    fn source_row(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        count: usize,
        _id: Option<&str>,
    ) -> bool {
        let theme = self.theme;
        let text = RichText::new(name).size(14.0);
        let text = if selected {
            text.strong().color(theme.accent)
        } else {
            text.color(theme.text)
        };
        let count_w = 34.0;
        let row_w = (ui.available_width() - count_w).max(90.0);
        let btn = ui.add_sized(
            [row_w, 26.0],
            egui::Button::new(text)
                .truncate()
                .fill(if selected {
                    theme.accent.gamma_multiply(0.15)
                } else {
                    Color32::TRANSPARENT
                }),
        );
        ui.label(RichText::new(count.to_string()).size(12.0).color(theme.muted));
        btn.clicked()
    }
}

fn day_label(published: Option<DateTime<Utc>>) -> String {
    match published {
        None => "Fără dată".to_string(),
        Some(dt) => {
            let d = dt.with_timezone(&Local).date_naive();
            let today = Local::now().date_naive();
            if d == today {
                "Astăzi".to_string()
            } else if d == today - chrono::Duration::days(1) {
                "Ieri".to_string()
            } else if d.year() == today.year() {
                d.format("%d %B").to_string()
            } else {
                d.format("%d.%m.%Y").to_string()
            }
        }
    }
}

fn summary_block(
    ui: &mut egui::Ui,
    theme: &Theme,
    background: SummaryBackground,
    text: &str,
    size: f32,
    color: Color32,
) {
    egui::Frame::NONE
        .fill(theme.summary_bg(background))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).size(size).color(color)).wrap());
        });
}

struct ArticleCardOptions {
    summary_background: SummaryBackground,
    read: bool,
    translated: bool,
}

fn article_card(
    ui: &mut egui::Ui,
    article: &Article,
    title_disp: &str,
    summary_disp: &str,
    theme: &Theme,
    options: ArticleCardOptions,
) -> bool {
    let title_color = if options.read {
        theme.muted
    } else {
        theme.text
    };
    let frame = egui::Frame::NONE
        .fill(theme.surface_bg(options.summary_background))
        .corner_radius(egui::CornerRadius::same(10))
        .stroke(egui::Stroke::new(1.0_f32, theme.border))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .outer_margin(egui::Margin::symmetric(0, 3));

    let response = frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if !options.read {
                        let (_r, _resp) =
                            ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                        ui.painter().circle_filled(_r.center(), 3.0, theme.accent);
                        ui.add_space(2.0);
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(title_disp).size(16.5).strong().color(title_color),
                        )
                        .wrap(),
                    );
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&article.source).size(12.0).strong().color(theme.accent));
                    let ago = time_ago(article.published);
                    if !ago.is_empty() {
                        ui.label(RichText::new(format!("• {ago}")).size(12.0).color(theme.muted));
                    }
                    if options.translated {
                        ui.label(RichText::new("• tradus automat").size(11.0).color(theme.muted));
                    }
                });
                if !summary_disp.is_empty() {
                    ui.add_space(2.0);
                    let mut preview = summary_disp.to_string();
                    if preview.chars().count() > 320 {
                        let cut: String = preview.chars().take(320).collect();
                        preview = format!("{cut}…");
                    }
                    let color = if options.summary_background == SummaryBackground::Default {
                        theme.muted
                    } else {
                        theme.text
                    };
                    summary_block(
                        ui,
                        theme,
                        options.summary_background,
                        &preview,
                        13.5,
                        color,
                    );
                }
            });
        })
        .response;

    let id = egui::Id::new(("card", &article.source, &article.title));
    let response = ui
        .interact(response.rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);

    response.clicked()
}

fn open_in_browser(url: &str) {
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

fn builtin_merge(saved: Option<&Vec<FeedSource>>) -> Vec<FeedSource> {
    let mut merged: Vec<FeedSource> = saved.cloned().unwrap_or_default();
    for builtin in crate::feed::builtin_sources() {
        if let Some(existing) = merged.iter_mut().find(|s| s.id == builtin.id) {
            existing.name = builtin.name.clone();
            existing.url = builtin.url.clone();
        } else if !merged.iter().any(|s| s.id == builtin.id) {
            let mut b = builtin;
            b.enabled = b.id != "guardian" && b.id != "npr";
            merged.push(b);
        }
    }
    merged
}

fn save_config(path: &Option<std::path::PathBuf>, sources: &[FeedSource], extra: Option<&Config>) {
    if let Some(path) = path {
        let mut cfg = extra.cloned().unwrap_or_default();
        cfg.sources = sources.to_vec();
        if let Ok(json) = serde_json::to_string_pretty(&cfg) {
            let _ = std::fs::write(path, json);
        }
    }
}

fn load_cache(path: &Option<std::path::PathBuf>) -> Option<Cache> {
    let path = path.as_ref()?;
    let data = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&data).ok()
}

fn count_by_source(articles: &[Article]) -> HashMap<String, usize> {
    let mut map: HashMap<String, usize> = HashMap::new();
    for a in articles {
        *map.entry(a.source.clone()).or_insert(0) += 1;
    }
    map
}

fn configure_fonts(ctx: &egui::Context, choice: FontChoice) {
    let mut fonts = egui::FontDefinitions::default();
    let files: &[(&str, &'static [u8])] = match choice {
        FontChoice::Default => &[],
        FontChoice::Inter => &[
            (
                "inter-latin",
                include_bytes!("../assets/fonts/inter-latin.ttf"),
            ),
            (
                "inter-latin-ext",
                include_bytes!("../assets/fonts/inter-latin-ext.ttf"),
            ),
        ],
        FontChoice::ComicRelief => &[(
            "comic-relief",
            include_bytes!("../assets/fonts/comic-relief.ttf"),
        )],
        FontChoice::Roboto => &[
            (
                "roboto-latin",
                include_bytes!("../assets/fonts/roboto-latin.ttf"),
            ),
            (
                "roboto-latin-ext",
                include_bytes!("../assets/fonts/roboto-latin-ext.ttf"),
            ),
        ],
        FontChoice::Merriweather => &[
            (
                "merriweather-latin",
                include_bytes!("../assets/fonts/merriweather-latin.ttf"),
            ),
            (
                "merriweather-latin-ext",
                include_bytes!("../assets/fonts/merriweather-latin-ext.ttf"),
            ),
        ],
        FontChoice::RobotoMono => &[
            (
                "roboto-mono-latin",
                include_bytes!("../assets/fonts/roboto-mono-latin.ttf"),
            ),
            (
                "roboto-mono-latin-ext",
                include_bytes!("../assets/fonts/roboto-mono-latin-ext.ttf"),
            ),
        ],
    };

    for &(name, data) in files {
        fonts.font_data.insert(
            name.to_owned(),
            Arc::new(egui::FontData::from_static(data)),
        );
    }

    let proportional = fonts
        .families
        .get_mut(&egui::FontFamily::Proportional)
        .expect("proportional font family");
    for &(name, _) in files.iter().rev() {
        proportional.insert(0, name.to_owned());
    }

    if choice == FontChoice::RobotoMono {
        let monospace = fonts
            .families
            .get_mut(&egui::FontFamily::Monospace)
            .expect("monospace font family");
        for &(name, _) in files.iter().rev() {
            monospace.insert(0, name.to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

fn configure_style(ctx: &egui::Context, theme: &Theme, choice: SummaryBackground) {
    let surface = theme.surface_bg(choice);
    let custom_background = choice != SummaryBackground::Default;
    let mut vis = if theme.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    vis.panel_fill = surface;
    vis.window_fill = surface;
    vis.extreme_bg_color = if custom_background { surface } else { theme.faint };
    vis.faint_bg_color = if custom_background { surface } else { theme.faint };
    vis.override_text_color = Some(theme.text);
    vis.selection.bg_fill = theme.accent.gamma_multiply(0.25);
    vis.selection.stroke = egui::Stroke::new(1.0_f32, theme.accent);
    vis.widgets.noninteractive.bg_fill = surface;
    vis.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, theme.text);
    vis.widgets.inactive.bg_fill = if custom_background { surface } else { theme.faint };
    vis.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, theme.text);
    vis.widgets.hovered.bg_fill = if custom_background { surface } else { theme.card_hover };
    vis.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, theme.accent);
    vis.widgets.active.bg_fill = theme.accent.gamma_multiply(0.25);
    vis.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, theme.accent);
    for w in [
        &mut vis.widgets.inactive,
        &mut vis.widgets.hovered,
        &mut vis.widgets.active,
    ] {
        w.corner_radius = egui::CornerRadius::same(8);
    }
    let mut style = (*ctx.style()).clone();
    style.visuals = vis;
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.scroll.bar_width = 10.0;
    ctx.set_style(style);
}

fn spawn_worker(
    ctx: egui::Context,
    sources: Arc<Mutex<Vec<FeedSource>>>,
    refresh: Arc<(Mutex<bool>, Condvar)>,
    closing: Arc<AtomicBool>,
    tx: Sender<WorkerMsg>,
) {
    std::thread::Builder::new()
        .name("fetcher".into())
        .spawn(move || loop {
            if closing.load(Ordering::SeqCst) {
                return;
            }
            let list = sources.lock().unwrap().clone();
            let result = crate::feed::fetch_all(&list);
            let _ = tx.send(WorkerMsg::FetchDone(result));
            ctx.request_repaint();

            let (lock, cvar) = &*refresh;
            let mut guard = lock.lock().unwrap();
            loop {
                if closing.load(Ordering::SeqCst) {
                    return;
                }
                if *guard {
                    *guard = false;
                    break;
                }
                let (next, timed_out) = cvar
                    .wait_timeout(guard, Duration::from_secs(3600))
                    .unwrap();
                guard = next;
                if timed_out.timed_out() {
                    break;
                }
            }
            drop(guard);
        })
        .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_uses_default_appearance() {
        let config: Config = serde_json::from_str(r#"{"sources":[]}"#).unwrap();
        assert_eq!(config.summary_background, SummaryBackground::Default);
        assert_eq!(config.font, FontChoice::Default);
    }

    #[test]
    fn summary_background_has_light_and_dark_variants() {
        let light = Theme::light();
        let dark = Theme::dark();
        assert_eq!(
            light.summary_bg(SummaryBackground::Default),
            Color32::TRANSPARENT
        );
        assert_eq!(light.summary_bg(SummaryBackground::Gray), light.faint);
        assert_eq!(light.page_bg(SummaryBackground::Default), light.bg);
        assert_eq!(light.surface_bg(SummaryBackground::Default), light.card);
        for choice in SummaryBackground::ALL {
            if choice == SummaryBackground::Default {
                continue;
            }
            assert_ne!(light.summary_bg(choice), Color32::TRANSPARENT);
            assert_ne!(dark.summary_bg(choice), Color32::TRANSPARENT);
            assert_eq!(light.page_bg(choice), light.summary_bg(choice));
            assert_eq!(light.surface_bg(choice), light.summary_bg(choice));
            assert_ne!(light.summary_bg(choice), dark.summary_bg(choice));
        }
    }

    #[test]
    fn comic_neue_config_migrates_to_comic_relief() {
        let config: Config =
            serde_json::from_str(r#"{"sources":[],"font":"comic_neue"}"#).unwrap();
        assert_eq!(config.font, FontChoice::ComicRelief);
    }

    fn collect_fills(shape: &egui::Shape, fills: &mut Vec<Color32>) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_fills(shape, fills);
                }
            }
            egui::Shape::Rect(rect) => fills.push(rect.fill),
            egui::Shape::Path(path) => fills.push(path.fill),
            egui::Shape::Circle(circle) => fills.push(circle.fill),
            egui::Shape::Ellipse(ellipse) => fills.push(ellipse.fill),
            _ => {}
        }
    }

    #[test]
    fn custom_cards_have_no_white_background() {
        let article = Article {
            title: "Titlu".to_string(),
            link: String::new(),
            summary: "Rezumat".to_string(),
            source: "Sursă".to_string(),
            published: None,
        };
        for theme in [Theme::light(), Theme::dark()] {
            for choice in SummaryBackground::ALL {
                if choice == SummaryBackground::Default {
                    continue;
                }
                let ctx = egui::Context::default();
                configure_style(&ctx, &theme, choice);
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let _ = article_card(
                            ui,
                            &article,
                            "Titlu",
                            "Rezumat",
                            &theme,
                            ArticleCardOptions {
                                summary_background: choice,
                                read: false,
                                translated: false,
                            },
                        );
                    });
                });
                let expected = theme.summary_bg(choice);
                let mut fills = Vec::new();
                for shape in &output.shapes {
                    collect_fills(&shape.shape, &mut fills);
                }
                assert!(!fills.contains(&Color32::WHITE), "fundal alb pentru {choice:?}");
                assert!(fills.contains(&expected), "culoare lipsă pentru {choice:?}");
            }
        }
    }

    #[test]
    fn custom_background_applies_to_style_surfaces() {
        for theme in [Theme::light(), Theme::dark()] {
            for choice in SummaryBackground::ALL {
                if choice == SummaryBackground::Default {
                    continue;
                }
                let ctx = egui::Context::default();
                configure_style(&ctx, &theme, choice);
                let expected = theme.summary_bg(choice);
                let style = ctx.style();
                assert_eq!(style.visuals.panel_fill, expected);
                assert_eq!(style.visuals.window_fill, expected);
                assert_eq!(style.visuals.extreme_bg_color, expected);
                assert_eq!(style.visuals.faint_bg_color, expected);
                assert_eq!(style.visuals.widgets.noninteractive.bg_fill, expected);
                assert_eq!(style.visuals.widgets.inactive.bg_fill, expected);
                assert_eq!(style.visuals.widgets.hovered.bg_fill, expected);
            }
        }
    }

    #[test]
    fn custom_font_choices_load() {
        for choice in FontChoice::ALL {
            let ctx = egui::Context::default();
            configure_fonts(&ctx, choice);
        }
    }
}
