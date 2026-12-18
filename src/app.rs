use crate::feed::{time_ago, Article, FetchResult, FeedSource};
use chrono::{DateTime, Local, Utc};
use eframe::egui;
use egui::{Color32, RichText};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const ACCENT: Color32 = Color32::from_rgb(0x25, 0x63, 0xEB);
const BG: Color32 = Color32::from_rgb(0xF6, 0xF8, 0xFA);
const CARD: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const CARD_HOVER: Color32 = Color32::from_rgb(0xF4, 0xF7, 0xFC);
const TEXT: Color32 = Color32::from_rgb(0x1A, 0x20, 0x2C);
const MUTED: Color32 = Color32::from_rgb(0x64, 0x70, 0x83);
const OK_GREEN: Color32 = Color32::from_rgb(0x16, 0xA3, 0x4A);
const WARN_ORANGE: Color32 = Color32::from_rgb(0xD9, 0x77, 0x06);

enum WorkerMsg {
    FetchDone(FetchResult),
}

#[derive(Serialize, Deserialize, Default)]
struct Config {
    sources: Vec<FeedSource>,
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
}

fn config_dir() -> Option<std::path::PathBuf> {
    let dir = dirs::config_dir()?.join("newsreader");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

impl NewsApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_style(&cc.egui_ctx);

        let (config_path, cache_path) = match config_dir() {
            Some(dir) => (Some(dir.join("config.json")), Some(dir.join("cache.json"))),
            None => (None, None),
        };

        let sources = builtin_merge(&config_path);
        let cached = load_cache(&cache_path);
        let (articles, last_update) = match &cached {
            Some(c) if Utc::now() - c.saved_at < chrono::Duration::hours(12) => {
                (c.articles.clone(), Some(c.saved_at.with_timezone(&Local)))
            }
            _ => (Vec::new(), None),
        };
        save_config(&config_path, &sources);

        let sources = Arc::new(Mutex::new(sources));
        let refresh = Arc::new((Mutex::new(false), Condvar::new()));
        let closing = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel::<WorkerMsg>();

        spawn_worker(
            cc.egui_ctx.clone(),
            Arc::clone(&sources),
            Arc::clone(&refresh),
            Arc::clone(&closing),
            tx,
        );

        let counts = count_by_source(&articles);
        Self {
            sources,
            articles,
            counts,
            status: if cached.is_some() {
                "Stiri incarcate din cache; actualizez...".to_string()
            } else {
                "Se incarca stirile...".to_string()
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
        }
    }

    fn request_refresh(&mut self) {
        self.loading = true;
        let (lock, cvar) = &*self.refresh;
        let mut flag = lock.lock().unwrap();
        *flag = true;
        cvar.notify_one();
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
        self.articles
            .iter()
            .filter(|a| {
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
                            self.last_update = Some(Local::now());
                            self.save_cache();
                        }
                        self.status = if result.failed_sources == 0 {
                            format!("Toate cele {} surse au raspuns", result.ok_sources)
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

        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::R)) {
            self.request_refresh();
        }

        egui::SidePanel::left("nav")
            .exact_width(236.0)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(CARD).inner_margin(egui::Margin::symmetric(12, 14)))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Știri")
                            .size(22.0)
                            .strong()
                            .color(ACCENT),
                    );
                    ui.label(RichText::new("surse verificate, fără paywall").size(11.0).color(MUTED));
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);

                    let all_selected = self.selected.is_none();
                    if source_row(ui, "Toate sursele", all_selected, self.articles.len(), None) {
                        self.selected = None;
                    }
                    ui.add_space(4.0);

                    let sources = self.sources.lock().unwrap().clone();
                    for src in &sources {
                        let count = self.counts.get(&src.id).copied().unwrap_or(0);
                        let is_sel = self.selected.as_deref() == Some(src.id.as_str());

                        ui.horizontal(|ui| {
                            let mut checked = src.enabled;
                            if ui
                                .add(egui::Checkbox::without_text(&mut checked))
                                .changed()
                                && checked != src.enabled
                            {
                                let mut guard = self.sources.lock().unwrap();
                                if let Some(s) = guard.iter_mut().find(|s| s.id == src.id) {
                                    s.enabled = checked;
                                }
                                save_config(&self.config_path, &guard);
                            }
                            if source_row(ui, &src.name, is_sel, count, None) {
                                self.selected = Some(src.id.clone());
                            }
                            if !src.builtin() && ui.small_button("×").clicked() {
                                let mut guard = self.sources.lock().unwrap();
                                guard.retain(|s| s.id != src.id);
                                save_config(&self.config_path, &guard);
                            }
                        });
                    }

                    ui.add_space(6.0);
                    egui::CollapsingHeader::new(RichText::new("＋ Adaugă sursă RSS").size(13.0).color(ACCENT))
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
                                egui::TextEdit::singleline(&mut self.new_url).hint_text("https://.../feed"),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(egui::Button::new(RichText::new("Adaugă").color(Color32::WHITE)).fill(ACCENT))
                                    .clicked()
                                {
                                    let name = self.new_name.trim().to_string();
                                    let url = self.new_url.trim().to_string();
                                    if !name.is_empty() && url.starts_with("http") {
                                        let id = format!("custom-{}", chrono::Utc::now().timestamp_millis());
                                        let mut guard = self.sources.lock().unwrap();
                                        guard.push(FeedSource {
                                            id,
                                            name,
                                            url,
                                            enabled: true,
                                        });
                                        save_config(&self.config_path, &guard);
                                        self.new_name.clear();
                                        self.new_url.clear();
                                        drop(guard);
                                        self.request_refresh();
                                    }
                                }
                            });
                        });

                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(6.0);
                        let refresh_label = if self.loading { "Se actualizează…" } else { "⟳ Actualizează acum" };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(refresh_label).color(Color32::WHITE).strong())
                                    .fill(ACCENT)
                                    .min_size(egui::vec2(ui.available_width(), 32.0)),
                            )
                            .clicked()
                        {
                            self.request_refresh();
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("auto-refresh la fiecare oră").size(11.0).color(MUTED));
                        let updated = match self.last_update {
                            Some(t) => format!("Actualizat: {}", t.format("%H:%M, %d.%m")),
                            None => "Niciun update încă".to_string(),
                        };
                        ui.label(RichText::new(updated).size(11.0).color(MUTED));
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let search_width = (ui.available_width() - 220.0).max(260.0);
                        ui.add_sized(
                            [search_width, 30.0],
                            egui::TextEdit::singleline(&mut self.search)
                                .hint_text("🔍  Caută în titluri și descrieri…"),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let dot_color = if self.status_ok { OK_GREEN } else { WARN_ORANGE };
                            let (_rect, _resp) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(_rect.center(), 4.0, dot_color);
                            ui.label(RichText::new(&self.status).size(12.0).color(MUTED));
                        });
                    });
                    ui.add_space(10.0);

                    let items = self.visible_articles();
                    if items.is_empty() && self.loading {
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("Se descarcă știrile…").size(16.0).color(MUTED));
                        });
                        return;
                    }
                    if items.is_empty() {
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("Nicio știre nu se potrivește.").size(16.0).color(MUTED));
                            ui.label(RichText::new("Încearcă alt filtru sau apasă „Actualizează acum”.").size(13.0).color(MUTED));
                        });
                        return;
                    }

                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0.0, 4.0);
                            for article in items {
                                article_card(ui, article);
                            }
                            ui.add_space(16.0);
                        });
                });
            });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.closing.store(true, Ordering::SeqCst);
        let (lock, cvar) = &*self.refresh;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }
}

fn article_card(ui: &mut egui::Ui, article: &Article) {
    let frame = egui::Frame::NONE
        .fill(CARD)
        .corner_radius(egui::CornerRadius::same(10))
        .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0xE8, 0xEC, 0xF1)))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .outer_margin(egui::Margin::symmetric(0, 3));

    let response = frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.label(RichText::new(&article.title).size(16.5).strong().color(TEXT));
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&article.source).size(12.0).strong().color(ACCENT));
                    let ago = time_ago(article.published);
                    if !ago.is_empty() {
                        ui.label(RichText::new(format!("• {ago}")).size(12.0).color(MUTED));
                    }
                });
                if !article.summary.is_empty() {
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&article.summary).size(13.5).color(MUTED),
                        )
                        .truncate(),
                    );
                }
            });
        })
        .response;

    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        if article.link.is_empty() {
            open_in_browser(&article.title);
        } else {
            open_in_browser(&article.link);
        }
    }
}

fn source_row(
    ui: &mut egui::Ui,
    name: &str,
    selected: bool,
    count: usize,
    _id: Option<&str>,
) -> bool {
    let text = RichText::new(name).size(14.0);
    let text = if selected { text.strong().color(ACCENT) } else { text.color(TEXT) };
    let btn = ui.add(
        egui::Button::new(text)
            .fill(if selected {
                Color32::from_rgb(0xE8, 0xEF, 0xFD)
            } else {
                Color32::TRANSPARENT
            })
            .min_size(egui::vec2(ui.available_width().min(140.0), 26.0)),
    );
    if ui.is_rect_visible(btn.rect) {
        ui.painter().text(
            btn.rect.right_center() - egui::vec2(8.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            count.to_string(),
            egui::FontId::proportional(12.0),
            MUTED,
        );
    }
    btn.clicked()
}

fn open_in_browser(url: &str) {
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

fn builtin_merge(config_path: &Option<std::path::PathBuf>) -> Vec<FeedSource> {
    let mut merged = Vec::new();
    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Some(path) = config_path {
        if let Ok(data) = std::fs::read_to_string(path) {
            if let Ok(cfg) = serde_json::from_str::<Config>(&data) {
                for src in cfg.sources {
                    seen_ids.insert(src.id.clone());
                    merged.push(src);
                }
            }
        }
    }
    for mut builtin in crate::feed::builtin_sources() {
        if let Some(existing) = merged.iter_mut().find(|s| s.id == builtin.id) {
            existing.name = builtin.name.clone();
            existing.url = builtin.url.clone();
        } else {
            if seen_ids.contains(&builtin.id) {
                continue;
            }
            builtin.enabled = builtin.id != "guardian" && builtin.id != "npr";
            merged.push(builtin);
        }
    }
    merged
}

fn save_config(path: &Option<std::path::PathBuf>, sources: &[FeedSource]) {
    if let Some(path) = path {
        let cfg = Config {
            sources: sources.to_vec(),
        };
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

fn configure_style(ctx: &egui::Context) {
    let mut vis = egui::Visuals::light();
    vis.panel_fill = CARD;
    vis.window_fill = CARD;
    vis.extreme_bg_color = Color32::from_rgb(0xF1, 0xF4, 0xF8);
    vis.faint_bg_color = Color32::from_rgb(0xF1, 0xF4, 0xF8);
    vis.override_text_color = Some(TEXT);
    vis.selection.bg_fill = ACCENT.gamma_multiply(0.25);
    vis.selection.stroke = egui::Stroke::new(1.0_f32, ACCENT);
    vis.widgets.noninteractive.bg_fill = CARD;
    vis.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, TEXT);
    vis.widgets.inactive.bg_fill = Color32::from_rgb(0xF0, 0xF3, 0xF7);
    vis.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, TEXT);
    vis.widgets.hovered.bg_fill = CARD_HOVER;
    vis.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, ACCENT);
    vis.widgets.active.bg_fill = Color32::from_rgb(0xE0, 0xE9, 0xFC);
    vis.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, ACCENT);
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
