//! The start screen (MAP.md W4-4, Tauri `StartScreen.svelte` and `lib/startScreen.js`): shown
//! while no difficulty is open, or from File › Start screen. The ways to open a map, the setup
//! checklist, recovery copies, the Songs folder search and the recent maps.
//!
//! Not here: mapset backgrounds and the mapset panel (`MapsetIntakeCard`; a card's difficulties
//! open straight from it), the Songs groups, collections, star range and converts filters, and
//! dropping files on the window.

use dawsu_application::Application;
use dawsu_application::desktop_services::SongsIndexCache;
use dawsu_application::songs_filter::{GroupMode, SongsFilterOptions, SortMode};
use dawsu_application::songs_index::SongsSearchResult;
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// `recentMapName`: "Artist - Title (Creator) [Difficulty].osu" gives the map and "[Difficulty]";
/// any other name shows whole.
pub fn recent_map_name(path: &str) -> (String, String) {
    let base = path.rsplit(['\\', '/']).next().unwrap_or("");
    let lower = base.to_ascii_lowercase();
    let file = if lower.ends_with(".osu") || lower.ends_with(".osz") { &base[..base.len() - 4] } else { base };
    // /^(.+?)\s*\([^()]*\)\s*(\[[^\]]*\])$/: the difficulty is the last [..] that has no ']' inside,
    // after a (creator) with no parentheses inside.
    if let Some(open) = file.rfind('[').filter(|_| file.ends_with(']'))
        && !file[open + 1..file.len() - 1].contains(']')
    {
        let difficulty = &file[open..];
        let before = file[..open].trim_end();
        if before.ends_with(')')
            && let Some(paren) = before.rfind('(')
            && !before[paren + 1..before.len() - 1].contains(['(', ')'])
        {
            let name = before[..paren].trim_end();
            if !name.is_empty() {
                return (name.to_string(), difficulty.to_string());
            }
        }
    }
    (file.to_string(), String::new())
}

/// `isHitsoundVersion`: a difficulty named for hitsounds ("Hitsounds", "HS", "Insane HS").
pub fn is_hitsound_version(version: &str) -> bool {
    let v = version.trim().to_lowercase();
    !v.is_empty() && (v.contains("hitsound") || v == "hs" || v.ends_with(" hs") || v.contains("[hs]"))
}

/// One setup checklist step: id, label, done, state, detail, the action it runs.
pub struct Step {
    pub id: &'static str,
    pub label: &'static str,
    pub done: bool,
    pub state: String,
    pub detail: String,
    pub action: &'static str,
}

/// What the checklist reads.
pub struct Setup<'a> {
    pub output_device: &'a str,
    pub songs_folder: &'a str,
    pub key_preset: &'a str,
    pub first_launch: bool,
    pub recent: usize,
    pub has_document: bool,
    pub practice_tried: bool,
}

/// `setupChecklistState`: the four steps, and whether the list shows (not dismissed, not all done).
pub fn setup_checklist(setup: &Setup<'_>, dismissed: bool) -> (bool, usize, Vec<Step>) {
    let device = setup.output_device.trim();
    let audio = !device.is_empty() && device.to_lowercase() != "audio unavailable";
    let songs = !setup.songs_folder.trim().is_empty();
    let keys = !setup.key_preset.is_empty() && !setup.first_launch;
    let first = setup.recent > 0 || setup.has_document || setup.practice_tried;
    let steps = vec![
        Step { id: "audio", label: "Audio", done: audio, state: (if audio { "Ready" } else { "Set output" }).into(), detail: if audio { format!("Output: {}", setup.output_device) } else { "Choose an audio output device".into() }, action: "audio" },
        Step { id: "songs-folder", label: "Songs folder", done: songs, state: (if songs { "Set" } else { "Choose" }).into(), detail: if songs { format!("Songs: {}", setup.songs_folder) } else { "Point to your osu! Songs folder".into() }, action: "folders" },
        Step { id: "shortcut-style", label: "Shortcuts", done: keys, state: if keys { setup.key_preset.to_string() } else { "Choose".into() }, detail: if keys { format!("Preset: {}", setup.key_preset) } else { "Pick osu! or DAW-like keys".into() }, action: "shortcuts" },
        Step { id: "first-map", label: "First map", done: first, state: (if first { "Ready" } else { "Try practice" }).into(), detail: (if first { "Map opened" } else { "Open a map or try the bundled practice mapset" }).into(), action: "tryPractice" },
    ];
    let done = steps.iter().filter(|s| s.done).count();
    (!dismissed && done < steps.len(), done, steps)
}

/// A count with thousands grouped by commas. shortcut: Tauri groups by the system locale ('.' on
/// some); add a locale lookup when one is in the dependencies.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `mapsetHeading`: "Artist - Title", else whichever there is, else the folder.
pub fn mapset_heading(artist: &str, title: &str, folder: &str) -> String {
    match (artist.trim(), title.trim()) {
        ("", "") => folder.to_string(),
        (a, "") => a.to_string(),
        ("", t) => t.to_string(),
        (a, t) => format!("{a} - {t}"),
    }
}

/// `songsCountLabel`.
pub fn songs_count_label(total: usize, online: usize, hide_offline: bool) -> String {
    let all = format!("{} mapsets", grouped(total));
    if hide_offline { format!("{} online of {all}", grouped(online)) } else { all }
}

/// `cardDiffs`: the difficulties a card shows (those passing the filters, at most `limit`) and how
/// many more there are.
pub fn card_diffs<T>(diffs: &[T], matched: impl Fn(&T) -> bool, limit: usize) -> (Vec<&T>, usize) {
    let all: Vec<&T> = diffs.iter().filter(|d| matched(d)).collect();
    let hidden = all.len().saturating_sub(limit);
    (all.into_iter().take(limit).collect(), hidden)
}

/// The star slider's top stop: "no limit" (10.1, as in osu!lazer).
pub const STARS_MAX: f64 = 10.1;

/// `starValue`: a star bound clamped to the slider and rounded to tenths.
pub fn star_value(v: f64) -> f64 {
    ((v.clamp(0.0, STARS_MAX) * 10.0) + 0.5).floor() / 10.0
}

/// The star bounds as `normalizeSongsFilters` keeps them: tenths, and the defaults when they
/// cross or touch.
pub fn star_bounds(min: f64, max: f64) -> (f64, f64) {
    let (min, max) = (star_value(min), star_value(max));
    if ((max - min) * 10.0 + 0.5).floor() < 1.0 { (0.0, STARS_MAX) } else { (min, max) }
}

/// `starsRangeLabel`.
pub fn stars_range_label(min: f64, max: f64) -> String {
    let fixed = crate::colour::fixed;
    format!("{} to {}", fixed(min, 1), if max >= STARS_MAX { "no limit".to_string() } else { fixed(max, 1) })
}

/// `activeSongsFilters`: the filters that narrow the list, in words.
pub fn active_songs_filters(mode: Option<u8>, min: f64, max: f64, collection: &str, my_maps: bool) -> Vec<String> {
    let (min, max) = star_bounds(min, max);
    let mut names = Vec::new();
    if let Some(label) = MODES.iter().find(|m| m.0 == mode && mode.is_some()).map(|m| m.1) {
        names.push(label.to_string());
    }
    if min > 0.0 || max < STARS_MAX {
        names.push(format!("stars {}", stars_range_label(min, max)));
    }
    if !collection.is_empty() {
        names.push(format!("collection \"{collection}\""));
    }
    if my_maps {
        names.push("My maps".into());
    }
    names
}

/// `skippedKeywordsNote`: search keywords osu!stable cannot back, as one sentence.
pub fn skipped_keywords_note(skipped: &[String]) -> String {
    let why = |k: &str| match k {
        "ranked" => Some("ranked dates"),
        "created" | "submitted" => Some("submitted dates"),
        "divisor" => Some("the beat divisor"),
        _ => None,
    };
    let mut keys: Vec<&str> = Vec::new();
    for k in skipped.iter().map(String::as_str).filter(|k| why(k).is_some()) {
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    if keys.is_empty() {
        return String::new();
    }
    let mut what: Vec<&str> = Vec::new();
    for w in keys.iter().filter_map(|k| why(k)) {
        if !what.contains(&w) {
            what.push(w);
        }
    }
    format!("Skipped {}: osu!stable does not store {}.", keys.iter().map(|k| format!("{k}=")).collect::<Vec<_>>().join(", "), what.join(" or "))
}

const GROUPS: [(GroupMode, &str); 14] = [
    (GroupMode::None, "No groups"),
    (GroupMode::Artist, "Artist"),
    (GroupMode::Author, "Mapper"),
    (GroupMode::Bpm, "BPM"),
    (GroupMode::Collections, "Collections"),
    (GroupMode::DateAdded, "Date added"),
    (GroupMode::Difficulty, "Difficulty"),
    (GroupMode::LastPlayed, "Last played"),
    (GroupMode::Length, "Length"),
    (GroupMode::MyMaps, "My maps"),
    (GroupMode::RankAchieved, "Rank achieved"),
    (GroupMode::RankedStatus, "Ranked status"),
    (GroupMode::Source, "Source"),
    (GroupMode::Title, "Title"),
];

const SORTS: [(SortMode, &str); 9] = [
    (SortMode::Artist, "Artist"),
    (SortMode::Author, "Mapper"),
    (SortMode::Bpm, "BPM"),
    (SortMode::DateAdded, "Date added"),
    (SortMode::Difficulty, "Difficulty"),
    (SortMode::LastPlayed, "Last played"),
    (SortMode::Length, "Length"),
    (SortMode::Source, "Source"),
    (SortMode::Title, "Title"),
];
const MODES: [(Option<u8>, &str); 5] = [(None, "All modes"), (Some(0), "osu!"), (Some(1), "osu!taiko"), (Some(2), "osu!catch"), (Some(3), "osu!mania")];

/// The start screen's own state.
pub struct Start {
    /// File › Start screen was picked while a difficulty is open (Resume editing goes back).
    pub home: bool,
    dismissed: bool,
    practice_tried: bool,
    query: String,
    hide_offline: bool,
    sort: SortMode,
    mode: Option<u8>,
    converts: bool,
    group: GroupMode,
    /// The group header last clicked (sent with the search; the result says which one opened).
    wanted_group: String,
    collection: String,
    /// The star bounds the search uses, and the ones a held slider shows.
    stars: (f64, f64),
    stars_held: Option<(f64, f64)>,
    /// The card whose mapset panel is open (its folder and first difficulty).
    selected: Option<String>,
    /// The panel's timing reference for a new [Hitsounds] difficulty.
    reference: Option<String>,
    /// Create Hitsound diff…'s mapset, shown in its panel as a dialog (Tauri's intake card).
    intake: Option<dawsu_application::songs_index::SongMapsetEntry>,
    cache: Option<SongsIndexCache>,
    /// The search running, and the query it was asked for.
    pending: Option<(mpsc::Receiver<SongsSearchResult>, String)>,
    asked: Option<String>,
    result: Option<SongsSearchResult>,
    /// What the screen read from disk, and when: read again every 2 s, not every frame.
    disk: Option<Disk>,
    /// The recent maps being checked on a worker (R-UX-UITHREAD-2: never a .osu read in the frame).
    recent_job: Option<mpsc::Receiver<Vec<(PathBuf, bool, bool)>>>,
    /// LRU-capped (128) mapset background thumbnails decoded on a background worker thread.
    thumbs: std::collections::HashMap<String, (u64, Option<egui::TextureHandle>)>,
    thumb_tick: u64,
    thumbs_in_flight: std::collections::HashSet<String>,
    thumb_tx: Option<mpsc::Sender<(String, String)>>,
    thumb_rx: Option<mpsc::Receiver<DecodedThumb>>,
}

const MAX_THUMBS: usize = 128;
const MAX_THUMBS_IN_FLIGHT: usize = 32;

struct DecodedThumb {
    folder: String,
    image: Option<(usize, usize, Vec<u8>)>,
}

struct Disk {
    at: f64,
    recovery: Result<Vec<dawsu_application::RecoveryOffer>, String>,
    /// Each recent map, whether it is a hitsound difficulty, and whether it is missing.
    recent: Vec<(PathBuf, bool, bool)>,
}

impl Default for Start {
    fn default() -> Self {
        Start {
            home: false,
            dismissed: false,
            practice_tried: false,
            query: String::new(),
            hide_offline: false,
            sort: SortMode::Artist,
            mode: None,
            converts: true,
            group: GroupMode::None,
            wanted_group: String::new(),
            collection: String::new(),
            stars: (0.0, STARS_MAX),
            stars_held: None,
            selected: None,
            reference: None,
            intake: None,
            cache: None,
            pending: None,
            asked: None,
            result: None,
            disk: None,
            recent_job: None,
            thumbs: std::collections::HashMap::new(),
            thumb_tick: 0,
            thumbs_in_flight: std::collections::HashSet::new(),
            thumb_tx: None,
            thumb_rx: None,
        }
    }
}

impl Start {
    /// Drops cached GPU thumbnail textures and shuts down the background decoder worker.
    pub fn clear_thumbs(&mut self) {
        self.thumbs.clear();
        self.thumbs_in_flight.clear();
        self.thumb_tx = None;
        self.thumb_rx = None;
    }

    /// The Songs index cache the Songs list filled, or `None` when the Start screen never searched
    /// (the Mapset overview's star ratings; reads only, never builds or scans).
    pub(crate) fn songs_cache(&self) -> Option<SongsIndexCache> {
        self.cache.clone()
    }

    pub fn has_thumbs(&self) -> bool {
        !self.thumbs.is_empty() || !self.thumbs_in_flight.is_empty() || self.thumb_tx.is_some()
    }

    fn poll_thumbs(&mut self, ctx: &egui::Context) {
        let mut uploaded = 0usize;
        let mut disconnected = false;
        if let Some(rx) = &self.thumb_rx {
            while uploaded < 4 {
                match rx.try_recv() {
                    Ok(decoded) => {
                        self.thumbs_in_flight.remove(&decoded.folder);
                        let tex = decoded.image.map(|(w, h, rgba)| {
                            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                            ctx.load_texture(format!("bg-{}", decoded.folder), img, egui::TextureOptions::LINEAR)
                        });
                        self.thumb_tick = self.thumb_tick.wrapping_add(1);
                        self.thumbs.insert(decoded.folder, (self.thumb_tick, tex));
                        while self.thumbs.len() > MAX_THUMBS {
                            if let Some(oldest) = self.thumbs.iter().min_by_key(|(_, (tick, _))| *tick).map(|(k, _)| k.clone()) {
                                self.thumbs.remove(&oldest);
                            } else {
                                break;
                            }
                        }
                        uploaded += 1;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if disconnected {
            self.thumb_tx = None;
            self.thumb_rx = None;
            self.thumbs_in_flight.clear();
        }
        if uploaded > 0 || !self.thumbs_in_flight.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    fn get_or_request_thumb(&mut self, folder: &str, sample_osu: &str) -> Option<(egui::TextureId, [usize; 2])> {
        if let Some((tick, handle)) = self.thumbs.get_mut(folder) {
            self.thumb_tick = self.thumb_tick.wrapping_add(1);
            *tick = self.thumb_tick;
            return handle.as_ref().map(|t| (t.id(), t.size()));
        }
        if sample_osu.is_empty() || self.thumbs_in_flight.contains(folder) || self.thumbs_in_flight.len() >= MAX_THUMBS_IN_FLIGHT {
            return None;
        }
        if self.thumb_tx.is_none() {
            let (req_tx, req_rx) = mpsc::channel::<(String, String)>();
            let (res_tx, res_rx) = mpsc::channel::<DecodedThumb>();
            std::thread::spawn(move || {
                while let Ok((folder, sample_osu)) = req_rx.recv() {
                    let image = decode_thumb_rgba(&sample_osu);
                    if res_tx.send(DecodedThumb { folder, image }).is_err() {
                        break;
                    }
                }
            });
            self.thumb_tx = Some(req_tx);
            self.thumb_rx = Some(res_rx);
        }
        if let Some(tx) = &self.thumb_tx
            && tx.send((folder.to_string(), sample_osu.to_string())).is_ok()
        {
            self.thumbs_in_flight.insert(folder.to_string());
        }
        None
    }
}

fn decode_thumb_rgba(sample_osu: &str) -> Option<(usize, usize, Vec<u8>)> {
    if sample_osu.is_empty() {
        return None;
    }
    let bg = dawsu_application::view::resolve_mapset_background_path(std::path::Path::new(sample_osu))?;
    let meta = std::fs::metadata(&bg).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 12 * 1024 * 1024 {
        return None;
    }
    let bytes = std::fs::read(&bg).ok()?;
    let decoded = image::load_from_memory(&bytes).ok()?;
    let small = decoded.thumbnail(320, 180).to_rgba8();
    Some((small.width() as usize, small.height() as usize, small.into_raw()))
}

/// What the start screen asks of the app beyond the backend calls it makes itself.
pub enum Ask {
    Preferences(&'static str),
}

enum ActionIcon {
    Bundled(&'static str),
    Link,
}

fn paint_link_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let s = egui::Stroke::new(1.8, color);
    let c = rect.center();
    let r = rect.height() * 0.22;
    let lx = c.x - rect.width() * 0.19;
    let rx = c.x + rect.width() * 0.19;
    // Left half-capsule (open on right) + right half-capsule (open on left) + center bridge.
    let mut left_pts = Vec::with_capacity(9);
    let mut right_pts = Vec::with_capacity(9);
    for i in 0..=8 {
        let a = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 8.0);
        left_pts.push(egui::pos2(lx + a.cos() * r, c.y + a.sin() * r));
        let b = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 8.0);
        right_pts.push(egui::pos2(rx + b.cos() * r, c.y + b.sin() * r));
    }
    left_pts.insert(0, egui::pos2(lx + r * 0.65, c.y + r));
    left_pts.push(egui::pos2(lx + r * 0.65, c.y - r));
    right_pts.insert(0, egui::pos2(rx - r * 0.65, c.y - r));
    right_pts.push(egui::pos2(rx - r * 0.65, c.y + r));
    painter.add(egui::Shape::line(left_pts, s));
    painter.add(egui::Shape::line(right_pts, s));
    painter.line_segment([egui::pos2(lx + r * 0.35, c.y), egui::pos2(rx - r * 0.35, c.y)], s);
}

fn action_card_height(ui: &egui::Ui, width: f32, title: &str, detail: &str) -> f32 {
    let p = crate::theme::palette();
    let text_w = (width - 11.0 * 2.0 - 20.0 - 10.0).max(60.0);
    let title_g = ui.painter().layout(title.to_string(), crate::theme::semibold(13.0), p.text, text_w);
    let detail_g = ui.painter().layout(detail.to_string(), egui::FontId::proportional(12.0), p.secondary, text_w);
    (title_g.size().y + 4.0 + detail_g.size().y + 20.0).max(64.0)
}

fn action_card(ui: &mut egui::Ui, width: f32, min_height: f32, icon: ActionIcon, title: &str, detail: &str, enabled: bool) -> bool {
    let p = crate::theme::palette();
    let pad_x = 11.0;
    let pad_y = 10.0;
    let icon_sz = 20.0;
    let icon_gap = 10.0;
    let text_w = (width - pad_x * 2.0 - icon_sz - icon_gap).max(60.0);
    let title_color = if enabled { p.text } else { p.disabled };
    let detail_color = if enabled { p.secondary } else { p.disabled };
    let title_g = ui.painter().layout(title.to_string(), crate::theme::semibold(13.0), title_color, text_w);
    let detail_g = ui.painter().layout(detail.to_string(), egui::FontId::proportional(12.0), detail_color, text_w);
    let content_h = title_g.size().y + 4.0 + detail_g.size().y;
    let height = (content_h + pad_y * 2.0).max(min_height);
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);
    let hovered = enabled && response.hovered();
    let fill = if hovered { p.chrome } else { p.panel };
    let stroke = egui::Stroke::new(1.0, if hovered { p.accent } else { p.border });
    let painter = ui.painter();
    painter.rect(rect, egui::CornerRadius::same(8), fill, stroke, egui::StrokeKind::Inside);
    let icon_rect = egui::Rect::from_min_size(egui::pos2(rect.left() + pad_x, rect.center().y - icon_sz * 0.5), egui::Vec2::splat(icon_sz));
    let icon_tint = if enabled { p.accent } else { p.disabled };
    match icon {
        ActionIcon::Bundled(name) => {
            if let Some(tex) = crate::chrome::icon(ui.ctx(), name) {
                painter.image(tex.id(), icon_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), icon_tint);
            }
        }
        ActionIcon::Link => paint_link_icon(painter, icon_rect, icon_tint),
    }
    let tx = icon_rect.right() + icon_gap;
    let ty = rect.center().y - content_h * 0.5;
    painter.galley(egui::pos2(tx, ty), title_g.clone(), title_color);
    painter.galley(egui::pos2(tx, ty + title_g.size().y + 4.0), detail_g, detail_color);
    enabled && response.clicked()
}

fn checklist_pill(ui: &mut egui::Ui, width: f32, step: &Step, enabled: bool) -> bool {
    let p = crate::theme::palette();
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), sense);
    let hovered = enabled && response.hovered();
    let fill = if hovered { p.hover } else { p.chrome };
    let border = if hovered { p.accent } else { p.border };
    let painter = ui.painter();
    painter.rect(rect, egui::CornerRadius::same(6), fill, egui::Stroke::new(1.0, border), egui::StrokeKind::Inside);
    let c = egui::pos2(rect.left() + 9.0 + 7.0, rect.center().y);
    if step.done {
        painter.circle_filled(c, 7.0, p.accent);
        painter.add(egui::Shape::line(
            vec![egui::pos2(c.x - 3.2, c.y + 0.1), egui::pos2(c.x - 0.8, c.y + 2.6), egui::pos2(c.x + 3.4, c.y - 2.3)],
            egui::Stroke::new(1.6, egui::Color32::from_rgb(0x11, 0x11, 0x11)),
        ));
    } else {
        painter.circle_stroke(c, 6.25, egui::Stroke::new(1.5, p.border));
    }
    let label_color = if step.done { p.muted } else { p.text };
    let state_color = if step.done { p.muted } else { p.accent };
    let label_g = painter.layout_no_wrap(step.label.to_string(), crate::theme::semibold(12.0), label_color);
    let state_g = painter.layout_no_wrap(step.state.clone(), crate::theme::medium(11.0), state_color);
    let lx = c.x + 7.0 + 7.0;
    let sx = (rect.right() - 9.0 - state_g.size().x).max(lx + 4.0);
    let clip_label = egui::Rect::from_min_max(egui::pos2(lx, rect.top()), egui::pos2((sx - 6.0).max(lx), rect.bottom()));
    painter.with_clip_rect(clip_label).galley(egui::pos2(lx, rect.center().y - label_g.size().y * 0.5), label_g, label_color);
    painter.galley(egui::pos2(sx, rect.center().y - state_g.size().y * 0.5), state_g, state_color);
    let resp = response.on_hover_text(&step.detail);
    enabled && resp.clicked()
}

fn draw_hs_badge(painter: &egui::Painter, left: f32, center_y: f32) -> f32 {
    let p = crate::theme::palette();
    let ink = egui::Color32::from_rgb(0x11, 0x11, 0x11);
    let g = painter.layout_no_wrap("HS".into(), crate::theme::semibold(9.0), ink);
    let w = g.size().x + 10.0;
    let r = egui::Rect::from_min_size(egui::pos2(left, center_y - 7.5), egui::vec2(w, 15.0));
    painter.rect_filled(r, egui::CornerRadius::same(8), p.accent);
    painter.galley(egui::pos2(r.center().x - g.size().x * 0.5, r.center().y - g.size().y * 0.5), g, ink);
    w
}

fn songs_search_key(start: &Start, folder: &Path, query: &str) -> String {
    format!(
        "{}|{query}|{}|{:?}|{:?}|{}|{:?}|{}|{}|{:?}",
        folder.display(),
        start.hide_offline,
        start.sort,
        start.mode,
        start.converts,
        start.group,
        start.wanted_group,
        start.collection,
        start.stars
    )
}

/// `songsFilterRequest`: the search's filters; a star slider at its end sends no bound.
fn filter_request(start: &Start) -> SongsFilterOptions {
    let (min, max) = star_bounds(start.stars.0, start.stars.1);
    SongsFilterOptions {
        sort: start.sort,
        group: start.group,
        open_group: Some(start.wanted_group.clone()).filter(|g| start.group != GroupMode::None && !g.is_empty()),
        mode: start.mode,
        converts: start.converts,
        collection: Some(start.collection.clone()).filter(|c| !c.is_empty()),
        stars_min: (min > 0.0).then_some(min),
        stars_max: (max < STARS_MAX).then_some(max),
        online_only: start.hide_offline,
    }
}

/// Draws the start screen into `ui`. Returns what the app should open beside it.
pub fn show(ui: &mut egui::Ui, app: &mut Application, start: &mut Start) -> Option<Ask> {
    let p = &crate::theme::palette();
    let busy = app.is_busy();
    let now = ui.input(|i| i.time);
    let recent_now = app.preferences().recent.clone();
    if let Some(answer) = start.recent_job.as_ref().map(|rx| rx.try_recv()).filter(|r| !matches!(r, Err(mpsc::TryRecvError::Empty))) {
        start.recent_job = None;
        if let (Ok(rows), Some(d)) = (answer, start.disk.as_mut()) { d.recent = rows; }
    }
    if start.disk.as_ref().is_none_or(|d| now - d.at > 2.0 || d.recent.len() != recent_now.len() || d.recent.iter().zip(&recent_now).any(|(a, b)| a.0 != *b)) {
        // The last known flags until the worker answers: the UI thread never reads a .osu.
        let known = start.disk.take().map(|d| d.recent).unwrap_or_default();
        let recent = recent_now.iter().map(|p| known.iter().find(|r| r.0 == *p).cloned().unwrap_or((p.clone(), false, false))).collect();
        if start.recent_job.is_none() {
            let ((tx, rx), ctx) = (mpsc::channel(), ui.ctx().clone());
            std::thread::spawn(move || {
                let rows: Vec<_> = recent_now.into_iter().map(|p| {
                    let missing = !p.is_file();
                    let hs = !missing && dawsu_application::desktop_services::is_osu_hs_diff(&p);
                    (p, hs, missing)
                }).collect();
                let _ = tx.send(rows);
                ctx.request_repaint();
            });
            start.recent_job = Some(rx);
        }
        let recovery = if app.document().is_none() { app.recovery_offers() } else { Ok(Vec::new()) };
        start.disk = Some(Disk { at: now, recovery, recent });
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
    let mut ask = None;
    let mut action: Option<&'static str> = None;
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.add_space(24.0);
        let pad_x = 24.0;
        let col_w = (ui.available_width() - pad_x * 2.0).clamp(320.0, 1040.0);
        let side_pad = ((ui.available_width() - col_w) * 0.5).max(pad_x);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(side_pad);
            ui.allocate_ui_with_layout(egui::vec2(col_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(col_w);
                ui.spacing_mut().item_spacing.y = 0.0;

                // Hero header (.home-hero): 40x40 d! logo + 20 px title + 13 px subtitle + Resume editing.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if let Some(tex) = crate::chrome::app_icon(ui.ctx()) {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                        ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    } else {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                        ui.painter().rect(rect, egui::CornerRadius::same(8), p.chrome, egui::Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "d!", crate::theme::semibold(20.0), p.accent);
                    }
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new("Open a map to start hitsounding").size(20.0).family(crate::theme::semi_family()).color(p.text));
                        ui.label(RichText::new("Every sample in the mapset becomes a lane you draw hits on, over the song.").size(13.0).color(p.muted));
                    });
                    if start.home && app.document().is_some() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let font = crate::theme::semibold(13.0);
                            let g = ui.painter().layout_no_wrap("Resume editing".into(), font, p.accent_ink);
                            let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 32.0, 32.0), if !busy { egui::Sense::click() } else { egui::Sense::hover() });
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !busy, "Resume editing"));
                            let fill = if busy { p.control } else if resp.hovered() { p.focus } else { p.accent };
                            ui.painter().rect_filled(rect, egui::CornerRadius::same(6), fill);
                            ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, if busy { p.disabled } else { p.accent_ink });
                            if !busy && resp.clicked() {
                                start.home = false;
                            }
                        });
                    }
                });

                // 6 Action cards (.home-actions): 3 equal columns (2 < 900, 1 < 540), 8 px gap.
                ui.add_space(20.0);
                let cols = if col_w >= 900.0 { 3 } else if col_w >= 540.0 { 2 } else { 1 };
                let card_gap = 8.0;
                let card_w = ((col_w - card_gap * (cols - 1) as f32) / cols as f32).floor();
                let actions = [
                    ("open", ActionIcon::Bundled("FolderOpen"), "Open map…", "An .osu difficulty or .osz mapset"),
                    ("createHsDiff", ActionIcon::Bundled("Plus"), "Create Hitsound diff…", "Start a blank [Hitsounds] diff for a mapset"),
                    ("openFromOsu", ActionIcon::Link, "Open from osu!", "Open the map active in osu! editor"),
                    ("importOsz", ActionIcon::Bundled("PackageOpen"), "Import .osz…", "Unpack a mapset and open it"),
                    ("folders", ActionIcon::Bundled("Folder"), "Folders…", "Songs folder and hitsound library"),
                    ("tryPractice", ActionIcon::Bundled("Play"), "Try practice mapset", "Safe temporary 2-diff sandbox — won't touch your maps"),
                ];
                let mut rows_iter = actions.into_iter();
                let mut row_idx = 0usize;
                loop {
                    let row_items: Vec<_> = rows_iter.by_ref().take(cols).collect();
                    if row_items.is_empty() {
                        break;
                    }
                    if row_idx > 0 {
                        ui.add_space(card_gap);
                    }
                    row_idx += 1;
                    let row_h = row_items
                        .iter()
                        .map(|(_, _, title, detail)| action_card_height(ui, card_w, title, detail))
                        .fold(64.0f32, f32::max);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = card_gap;
                        for (id, icon, title, detail) in row_items {
                            if action_card(ui, card_w, row_h, icon, title, detail, !busy) {
                                action = Some(id);
                            }
                        }
                    });
                }

                // Ready checklist card (.home-setup): until all done or dismissed.
                let prefs = app.preferences();
                let songs_folder = dawsu_foundation::display_path(&prefs.songs_folder);
                let setup = Setup {
                    output_device: app.device_name(),
                    songs_folder: &songs_folder,
                    key_preset: &prefs.key_preset,
                    first_launch: app.first_launch(),
                    recent: prefs.recent.len(),
                    has_document: app.document().is_some(),
                    practice_tried: start.practice_tried,
                };
                let (visible, done, steps) = setup_checklist(&setup, start.dismissed);
                if visible {
                    ui.add_space(16.0);
                    egui::Frame::new()
                        .fill(p.panel)
                        .stroke(egui::Stroke::new(1.0, p.border))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            let inner_w = (col_w - 24.0).max(200.0);
                            ui.set_width(inner_w);
                            ui.spacing_mut().item_spacing.y = 8.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.label(RichText::new("Ready").size(12.5).family(crate::theme::semi_family()).color(p.text));
                                egui::Frame::new()
                                    .fill(p.chrome)
                                    .stroke(egui::Stroke::new(1.0, p.border))
                                    .corner_radius(12)
                                    .inner_margin(egui::Margin::symmetric(7, 1))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(format!("{done} of {} ready", steps.len())).size(11.5).color(p.muted));
                                    });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let g = ui.painter().layout_no_wrap("Dismiss".into(), egui::FontId::proportional(11.5), p.muted);
                                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 16.0, 22.0), egui::Sense::click());
                                    if resp.hovered() {
                                        ui.painter().rect_filled(rect, egui::CornerRadius::same(4), p.hover);
                                    }
                                    let ink = if resp.hovered() { p.text } else { p.muted };
                                    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
                                    if resp.clicked() {
                                        start.dismissed = true;
                                    }
                                });
                            });
                            let step_cols = if inner_w >= 820.0 { 4 } else { 2 };
                            let step_gap = 6.0;
                            let pill_w = (inner_w - step_gap * (step_cols - 1) as f32) / step_cols as f32;
                            for chunk in steps.chunks(step_cols) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = step_gap;
                                    for step in chunk {
                                        let enabled = !busy && !(step.id == "first-map" && step.done);
                                        if checklist_pill(ui, pill_w, step, enabled) {
                                            action = Some(step.action);
                                        }
                                    }
                                });
                            }
                        });
                }

                // Dropzone bar (.home-drop): 1 px dashed border, icon + muted hint text.
                ui.add_space(16.0);
                {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(col_w, 40.0), egui::Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(rect, egui::CornerRadius::same(8), p.panel);
                    crate::chrome::dashed_rect(painter, rect, egui::Stroke::new(1.0, p.border), 5.0, 4.0);
                    let hint = "Or drop an .osu, .osz, or mapset folder anywhere in this window";
                    let g = painter.layout_no_wrap(hint.into(), egui::FontId::proportional(12.0), p.muted);
                    let icon_w = 16.0;
                    let gap = 10.0;
                    let total_w = icon_w + gap + g.size().x;
                    let x0 = rect.center().x - total_w * 0.5;
                    if let Some(tex) = crate::chrome::icon(ui.ctx(), "FilePlus") {
                        let ir = egui::Rect::from_min_size(egui::pos2(x0, rect.center().y - icon_w * 0.5), egui::Vec2::splat(icon_w));
                        painter.image(tex.id(), ir, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), p.muted);
                    }
                    painter.galley(egui::pos2(x0 + icon_w + gap, rect.center().y - g.size().y * 0.5), g, p.muted);
                }

                // Recovery copies left by a crash.
                let mut reread = false;
                if app.document().is_none()
                    && let Some(disk) = &start.disk
                {
                    match &disk.recovery {
                        Ok(offers) if !offers.is_empty() => {
                            ui.add_space(16.0);
                            egui::Frame::new()
                                .fill(p.panel)
                                .stroke(egui::Stroke::new(1.0, p.border))
                                .corner_radius(8)
                                .inner_margin(egui::Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.set_width((col_w - 28.0).max(200.0));
                                    ui.spacing_mut().item_spacing.y = 8.0;
                                    ui.label(RichText::new("Recovery copies").size(13.0).family(crate::theme::semi_family()).color(p.text));
                                    for offer in offers {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(format!("{} [{}]", offer.mapset, offer.difficulty)).size(12.5).color(p.text));
                                            ui.label(RichText::new(created_text(offer.created_ms)).size(11.5).color(p.muted));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.add_enabled(!busy, egui::Button::new("Discard")).on_hover_text("Moves this copy to the recovery archive folder").clicked() {
                                                    reread = true;
                                                    if let Err(error) = app.discard_recovery(&offer.id) {
                                                        app.set_error(Some(error));
                                                    }
                                                }
                                                if ui.add_enabled(!busy, egui::Button::new("Restore")).clicked() {
                                                    reread = true;
                                                    if let Err(error) = app.restore_recovery(&offer.id) {
                                                        app.set_error(Some(error));
                                                    }
                                                }
                                            });
                                        });
                                    }
                                });
                        }
                        Err(error) => {
                            ui.add_space(16.0);
                            ui.label(RichText::new("Recovery copies").family(crate::theme::semi_family()));
                            ui.label(RichText::new(error).color(p.error));
                        }
                        _ => {}
                    }
                }
                if reread {
                    start.disk.iter_mut().for_each(|d| d.at = f64::NEG_INFINITY); // read again, keep the HS flags
                }
                if !songs_folder.trim().is_empty() {
                    songs(ui, app, start, Path::new(&songs_folder), col_w);
                }
                let items = start.disk.as_ref().map(|d| d.recent.clone()).unwrap_or_default();
                recent(ui, app, &mut start.home, &items, busy, col_w);
                ui.add_space(32.0);
            });
        });
    });
    match action {
        Some("open") => {
            if let Some(path) = rfd::FileDialog::new().add_filter("osu! difficulty or mapset", &["osu", "osz"]).pick_file() {
                app.request_open(path);
                start.home = false;
            }
        }
        // Tauri's `pickAndCreateHitsoundDiff`: a difficulty of the mapset, then the mapset's panel
        // (continue its [Hitsounds] difficulty, or start one from a timing reference).
        Some("createHsDiff") => {
            if let Some(path) = rfd::FileDialog::new().set_title("Pick a difficulty of the mapset").add_filter("osu! difficulty", &["osu"]).pick_file() {
                use dawsu_application::desktop_services::{MapsetInspectResult, inspect_mapset_folder};
                match path.parent().map(inspect_mapset_folder) {
                    Some(Ok(MapsetInspectResult::Open { path })) => {
                        app.request_open(path);
                        start.home = false;
                    }
                    Some(Ok(MapsetInspectResult::Choose { folder, artist, title, creator, difficulties })) => {
                        use dawsu_application::songs_index::{SongDiffEntry, SongMapsetEntry};
                        let diffs = difficulties.into_iter().map(|d| SongDiffEntry { version: d.version, path: d.path.to_string_lossy().into_owned(), mode: d.mode, stars: 0.0, matched: true }).collect();
                        start.reference = None;
                        start.intake = Some(SongMapsetEntry { set_id: 0, artist, title, creator, tags: String::new(), folder: folder.to_string_lossy().into_owned(), diffs, ranked: false });
                    }
                    Some(Err(error)) => app.set_error(Some(error)),
                    None => {}
                }
            }
        }
        Some("openFromOsu") => {
            let songs = Some(app.preferences().songs_folder.clone()).filter(|s| !s.as_os_str().is_empty());
            match dawsu_application::osu_link::find_open_osu_map(songs.as_deref()) {
                Ok(path) => {
                    app.request_open(path);
                    start.home = false;
                }
                Err(error) => app.set_status(format!("Open from osu!: {error}")),
            }
        }
        Some("importOsz") => {
            if let Some(path) = rfd::FileDialog::new().set_title("Import an .osz").add_filter("osu! beatmap archive", &["osz"]).pick_file() {
                app.request_open(path);
                start.home = false;
            }
        }
        Some("folders") => ask = Some(Ask::Preferences("folders")),
        Some("audio") => ask = Some(Ask::Preferences("audio")),
        Some("shortcuts") => ask = Some(Ask::Preferences("shortcuts")),
        Some("tryPractice") => {
            start.practice_tried = true;
            app.request_open_practice_mapset();
            start.home = false;
        }
        _ => {}
    }
    if let Some(set) = start.intake.clone() {
        let mut pick = None;
        let mut open = true;
        let heading = mapset_heading(&set.artist, &set.title, &set.folder);
        let spec = crate::chrome::ModalSpec::new("start-intake", &heading, 560.0);
        crate::chrome::modal_frame(ui.ctx(), spec, &mut open, |m| {
            m.body(|ui| {
                pick = mapset_panel(ui, &set, &mut start.reference, busy);
            });
            let mut close_now = false;
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                        close_now = true;
                    }
                });
            });
            if close_now {
                m.close();
            }
        });
        if !open {
            start.intake = None;
        }
        if let Some(pick) = pick {
            start.intake = None;
            open_pick(app, start, pick);
        }
    }
    ask
}

/// Opens or creates what a mapset panel picked.
fn open_pick(app: &mut Application, start: &mut Start, pick: Pick) {
    match pick {
        Pick::Open(path) => {
            app.request_open(path);
            start.home = false;
        }
        Pick::Create(reference, starter) => match app.create_hitsound_diff(&reference, false, Some(starter)) {
            Ok(created) => {
                app.request_open(created);
                start.home = false;
            }
            Err(error) => app.set_error(Some(format!("Could not create Hitsound diff: {error}"))),
        },
    }
}

/// A recovery copy's time, as the system's local clock reads it (Tauri `toLocaleString`).
fn created_text(created_ms: u64) -> String {
    let secs = created_ms / 1000;
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (year, month, day) = crate::crash::civil_from_days(days as i64);
    format!("{year}-{month:02}-{day:02} {:02}:{:02} UTC", rest / 3600, rest % 3600 / 60)
}

fn songs(ui: &mut egui::Ui, app: &mut Application, start: &mut Start, folder: &Path, col_w: f32) {
    let p = crate::theme::palette();
    let busy = app.is_busy();
    start.poll_thumbs(ui.ctx());
    ui.add_space(16.0);
    let query = start.query.trim().to_string();
    let key = songs_search_key(start, folder, &query);
    // A finished search, then a new one when the query or a filter changed (or Refresh).
    if let Some((rx, asked)) = &start.pending
        && let Ok(result) = rx.try_recv()
    {
        start.asked = Some(asked.clone());
        start.result = Some(result);
        start.pending = None;
    }
    let mut refresh = false;
    let mut ask: Option<Pick> = None;
    egui::Frame::new()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            let inner_w = (col_w - 28.0).max(200.0);
            ui.set_width(inner_w);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(RichText::new("Songs folder").size(14.0).family(crate::theme::semi_family()).color(p.text));
                if let Some(result) = &start.result
                    && result.total_mapsets > 0
                {
                    egui::Frame::new()
                        .fill(p.chrome)
                        .stroke(egui::Stroke::new(1.0, p.border))
                        .corner_radius(12)
                        .inner_margin(egui::Margin::symmetric(7, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new(songs_count_label(result.total_mapsets, result.online_mapsets, start.hide_offline)).size(11.5).color(p.muted));
                        });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    refresh = ui.add_enabled(!busy && start.pending.is_none(), egui::Button::new(if start.pending.is_some() { "Indexing…" } else { "Refresh" }).min_size(egui::vec2(0.0, 26.0))).clicked();
                    ui.add_enabled(!busy, egui::Checkbox::new(&mut start.hide_offline, "Hide offline maps")).on_hover_text("Hide mapsets that were never submitted to osu!: test maps and maps that only exist on this computer");
                });
            });
            let wanted = start.pending.as_ref().map(|p| &p.1).or(start.asked.as_ref()) != Some(&key);
            if wanted || refresh {
                if refresh {
                    start.clear_thumbs();
                }
                let cache = start.cache.get_or_insert_with(|| SongsIndexCache::new(app.data_root().to_path_buf())).clone();
                let filters = filter_request(start);
                let (tx, rx) = mpsc::channel();
                let (dir, text) = (folder.to_path_buf(), query.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(cache.search(&dir, &text, 50, refresh, &filters));
                });
                start.pending = Some((rx, key));
            }
            if start.pending.is_some() {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            // 32 px search box on #0e0e10 with 1 px #2b2b30 border.
            egui::Frame::new()
                .fill(p.canvas)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(6)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width((inner_w - 22.0).max(120.0));
                    ui.add_enabled(
                        !busy,
                        egui::TextEdit::singleline(&mut start.query)
                            .frame(egui::Frame::NONE)
                            .font(egui::FontId::proportional(13.0))
                            .hint_text("Search, or filter like osu!: stars>5 bpm>180 length<3:00 mapper=name")
                            .desired_width(f32::INFINITY),
                    );
                });
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Mode").size(12.0).color(p.muted));
                    let mode = MODES.iter().find(|m| m.0 == start.mode).map_or("", |m| m.1);
                    egui::ComboBox::from_id_salt("start-mode").selected_text(mode).show_ui(ui, |ui| {
                        for (value, label) in MODES {
                            ui.selectable_value(&mut start.mode, value, label);
                        }
                    });
                    let converts = ui.add_enabled(start.mode.is_some(), egui::Checkbox::new(&mut start.converts, "Show converted maps"));
                    if start.mode.is_none() {
                        converts.on_disabled_hover_text("Pick a mode first");
                    } else {
                        converts.on_hover_text("Also list osu! maps converted to this mode");
                    }
                    ui.label(RichText::new("Stars").size(12.0).color(p.muted));
                    let (mut min, mut max) = start.stars_held.unwrap_or(start.stars);
                    let low = ui.add(egui::Slider::new(&mut min, 0.0..=10.0).step_by(0.1).show_value(false));
                    let high = ui.add(egui::Slider::new(&mut max, 0.0..=STARS_MAX).step_by(0.1).show_value(false));
                    ui.label(RichText::new(stars_range_label(min, max)).size(12.0).color(p.secondary));
                    if low.changed() || high.changed() {
                        start.stars_held = Some((min, max));
                    }
                    // The search runs once the slider is let go.
                    if low.drag_stopped() || high.drag_stopped() || ((low.changed() || high.changed()) && !low.dragged() && !high.dragged()) {
                        start.stars = (min, max);
                        start.stars_held = None;
                    }
                    ui.label(RichText::new("Sort by").size(12.0).color(p.muted));
                    let sort = SORTS.iter().find(|s| s.0 == start.sort).map_or("", |s| s.1);
                    egui::ComboBox::from_id_salt("start-sort").selected_text(sort).show_ui(ui, |ui| {
                        for (value, label) in SORTS {
                            ui.selectable_value(&mut start.sort, value, label);
                        }
                    });
                    ui.label(RichText::new("Group by").size(12.0).color(p.muted));
                    let group = GROUPS.iter().find(|g| g.0 == start.group).map_or("", |g| g.1);
                    egui::ComboBox::from_id_salt("start-group").selected_text(group).show_ui(ui, |ui| {
                        for (value, label) in GROUPS {
                            ui.selectable_value(&mut start.group, value, label);
                        }
                    });
                    ui.label(RichText::new("Collection").size(12.0).color(p.muted));
                    let collections = start.result.as_ref().map(|r| r.collections.clone()).unwrap_or_default();
                    let shown = if start.collection.is_empty() {
                        "All mapsets".to_string()
                    } else if collections.iter().any(|c| c.name == start.collection) {
                        start.collection.clone()
                    } else {
                        format!("{} (not found)", start.collection)
                    };
                    egui::ComboBox::from_id_salt("start-collection").selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut start.collection, String::new(), "All mapsets");
                        for c in &collections {
                            ui.selectable_value(&mut start.collection, c.name.clone(), format!("{} ({})", c.name, c.count));
                        }
                    });
                });
            });
            let Some(result) = start.result.clone() else { return };
            let note = skipped_keywords_note(&result.skipped);
            if !note.is_empty() {
                ui.label(RichText::new(note).small().color(p.secondary));
            }
            let names = active_songs_filters(start.mode, start.stars.0, start.stars.1, &start.collection, start.group == GroupMode::MyMaps);
            if result.matches.is_empty() && result.groups.is_empty() {
                let text = if !query.is_empty() {
                    "No matching mapsets".to_string()
                } else if !names.is_empty() {
                    format!("No mapsets match these filters: {}.", names.join(", "))
                } else if start.hide_offline {
                    "No online mapsets found. Turn off Hide offline maps to see every mapset.".into()
                } else {
                    "No mapsets found in Songs folder".into()
                };
                ui.label(RichText::new(text).color(p.secondary));
                if !names.is_empty() && ui.add_enabled(!busy, egui::Button::new("Clear filters")).clicked() {
                    start.mode = None;
                    start.converts = true;
                    start.collection.clear();
                    start.stars = (0.0, STARS_MAX);
                    start.group = GroupMode::None;
                    start.sort = SortMode::Artist;
                }
                return;
            }
            // Scrollable card grid (max-height 440 px, responsive >= 230 px columns, 10 px gap).
            let grid_w = (inner_w - 10.0).max(230.0);
            let card_gap = 10.0;
            let cols = ((grid_w + card_gap) / 240.0).floor().max(1.0) as usize;
            let card_w = ((grid_w - card_gap * (cols - 1) as f32) / cols as f32).floor();
            let draw_row = |ui: &mut egui::Ui, row: &[dawsu_application::songs_index::SongMapsetEntry], start: &mut Start, ask: &mut Option<Pick>| {
                let mut selected_in_row: Option<&dawsu_application::songs_index::SongMapsetEntry> = None;
                let row_visible = ui.is_rect_visible(egui::Rect::from_min_size(ui.cursor().min, egui::vec2(grid_w, 122.0)));
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = card_gap;
                    for set in row {
                        let first = set.diffs.iter().find(|d| d.matched).or_else(|| set.diffs.first()).map_or("", |d| d.path.as_str());
                        let card = format!("{}|{first}", set.folder);
                        let selected = start.selected.as_deref() == Some(card.as_str());
                        if selected {
                            selected_in_row = Some(set);
                        }
                        let thumb = if row_visible { start.get_or_request_thumb(&set.folder, first) } else { None };
                        let bg_idx = ui.painter().add(egui::Shape::Noop);
                        let resp = ui.allocate_ui_with_layout(egui::vec2(card_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(card_w);
                            ui.set_min_height(112.0);
                            egui::Frame::NONE
                                .inner_margin(egui::Margin { left: 12, right: 12, top: 14, bottom: 11 })
                                .show(ui, |ui| {
                                    ui.set_width((card_w - 24.0).max(80.0));
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    let heading_text = mapset_heading(&set.artist, &set.title, &set.folder);
                                    let h_resp = ui.add(
                                        egui::Label::new(RichText::new(heading_text).size(13.0).family(crate::theme::semi_family()).color(p.text))
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                    ).on_hover_text("Show the mapset's difficulties and how to start");
                                    if h_resp.clicked() {
                                        start.selected = if selected { None } else { Some(card.clone()) };
                                        start.reference = None;
                                    }
                                    if !set.creator.is_empty() {
                                        ui.add(egui::Label::new(RichText::new(format!("mapped by {}", set.creator)).size(11.5).color(p.secondary)).truncate());
                                    }
                                    ui.add_space(4.0);
                                    let (shown, hidden) = card_diffs(&set.diffs, |d| d.matched, 6);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
                                        for diff in shown {
                                            let is_hs = is_hitsound_version(&diff.version);
                                            let mut text = diff.version.clone();
                                            if let Some(mode) = mode_label(diff.mode) {
                                                text.push_str(&format!(" · {mode}"));
                                            }
                                            if diff.stars > 0.0 {
                                                text.push_str(&format!(" · {}★", crate::colour::fixed(diff.stars, 2)));
                                            }
                                            let g = ui.painter().layout_no_wrap(text, egui::FontId::proportional(11.5), p.text);
                                            let hs_w = if is_hs { 28.0 } else { 0.0 };
                                            let pill_w = (g.size().x + 16.0 + hs_w).min((card_w - 26.0).max(60.0));
                                            let (pr, pr_resp) = ui.allocate_exact_size(egui::vec2(pill_w, 23.0), if !busy { egui::Sense::click() } else { egui::Sense::hover() });
                                            let pill_fill = egui::Color32::from_rgba_unmultiplied(16, 16, 20, 199);
                                            let pill_stroke = if !busy && pr_resp.hovered() {
                                                egui::Stroke::new(1.0, p.accent)
                                            } else {
                                                egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 36))
                                            };
                                            ui.painter().rect(pr, egui::CornerRadius::same(12), pill_fill, pill_stroke, egui::StrokeKind::Inside);
                                            let text_clip = egui::Rect::from_min_max(egui::pos2(pr.left() + 8.0, pr.top()), egui::pos2((pr.right() - 8.0 - hs_w).max(pr.left() + 8.0), pr.bottom()));
                                            ui.painter().with_clip_rect(text_clip).galley(egui::pos2(pr.left() + 8.0, pr.center().y - g.size().y * 0.5), g, p.text);
                                            if is_hs {
                                                draw_hs_badge(ui.painter(), pr.right() - 26.0, pr.center().y);
                                            }
                                            if !busy && pr_resp.on_hover_text(&diff.path).clicked() {
                                                *ask = Some(Pick::Open(PathBuf::from(&diff.path)));
                                            }
                                        }
                                        if hidden > 0 {
                                            ui.label(RichText::new(format!("+{hidden} more")).size(11.0).color(p.muted));
                                        }
                                    });
                                });
                        });
                        let card_rect = egui::Rect::from_min_size(resp.response.rect.min, egui::vec2(card_w, resp.response.rect.height().max(112.0)));
                        let hovered = ui.rect_contains_pointer(card_rect);
                        // Draw background image + smooth bottom-weighted dark scrim behind card content.
                        let border_col = if selected { p.accent } else if hovered { p.muted } else { p.border };
                        let mut bg_shapes = Vec::new();
                        bg_shapes.push(egui::Shape::rect_filled(card_rect, egui::CornerRadius::same(10), p.chrome));
                        if let Some((id, [tw, th])) = thumb
                            && tw > 0
                            && th > 0
                        {
                            let card_aspect = card_rect.width() / card_rect.height().max(1.0);
                            let img_aspect = tw as f32 / th as f32;
                            let uv = if img_aspect > card_aspect {
                                let keep = card_aspect / img_aspect;
                                let pad = (1.0 - keep) * 0.5;
                                egui::Rect::from_min_max(egui::pos2(pad, 0.0), egui::pos2(1.0 - pad, 1.0))
                            } else {
                                let keep = img_aspect / card_aspect;
                                let pad = (1.0 - keep) * 0.5;
                                egui::Rect::from_min_max(egui::pos2(0.0, pad), egui::pos2(1.0, 1.0 - pad))
                            };
                            let mut img_mesh = egui::Mesh::with_texture(id);
                            img_mesh.add_rect_with_uv(card_rect.shrink(1.0), uv, egui::Color32::WHITE);
                            bg_shapes.push(egui::Shape::mesh(img_mesh));
                        }
                        let inner = card_rect.shrink(1.0);
                        let mid_y = inner.top() + inner.height() * 0.52;
                        let c0 = egui::Color32::from_rgba_unmultiplied(10, 10, 13, 56);
                        let c1 = egui::Color32::from_rgba_unmultiplied(10, 10, 13, 158);
                        let c2 = egui::Color32::from_rgba_unmultiplied(10, 10, 13, 230);
                        let mut scrim = egui::Mesh::default();
                        let v = |x, y, color| egui::epaint::Vertex { pos: egui::pos2(x, y), uv: egui::epaint::WHITE_UV, color };
                        scrim.vertices = vec![
                            v(inner.left(), inner.top(), c0),
                            v(inner.right(), inner.top(), c0),
                            v(inner.left(), mid_y, c1),
                            v(inner.right(), mid_y, c1),
                            v(inner.left(), inner.bottom(), c2),
                            v(inner.right(), inner.bottom(), c2),
                        ];
                        scrim.indices = vec![0, 1, 2, 1, 3, 2, 2, 3, 4, 3, 5, 4];
                        bg_shapes.push(egui::Shape::mesh(scrim));
                        ui.painter().set(bg_idx, egui::Shape::Vec(bg_shapes));
                        ui.painter().rect_stroke(card_rect, egui::CornerRadius::same(10), egui::Stroke::new(1.0, border_col), egui::StrokeKind::Inside);
                    }
                });
                if let Some(set) = selected_in_row {
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(p.chrome)
                        .stroke(egui::Stroke::new(1.0, p.accent))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width((grid_w - 28.0).max(160.0));
                            if let Some(pick) = mapset_panel(ui, set, &mut start.reference, busy) {
                                *ask = Some(pick);
                            }
                        });
                }
                ui.add_space(card_gap);
            };
            let scroll = egui::ScrollArea::vertical().id_salt("start-songs-cards").max_height(440.0).auto_shrink([false, true]);
            if result.groups.is_empty() && start.selected.is_none() {
                let total_rows = result.matches.len().div_ceil(cols);
                scroll.show_rows(ui, 122.0, total_rows, |ui, row_range| {
                    for row_idx in row_range {
                        let start_idx = row_idx * cols;
                        let end_idx = (start_idx + cols).min(result.matches.len());
                        draw_row(ui, &result.matches[start_idx..end_idx], start, &mut ask);
                    }
                });
            } else {
                scroll.show(ui, |ui| {
                    let groups: Vec<Option<&dawsu_application::songs_filter::GroupSummary>> = if result.groups.is_empty() { vec![None] } else { result.groups.iter().map(Some).collect() };
                    for group in groups {
                        if let Some(g) = group {
                            let open = result.open_group.as_deref() == Some(g.title.as_str());
                            let label = format!("{} {}  {} {}", if open { "▾" } else { "▸" }, g.title, grouped(g.count), if g.count == 1 { "card" } else { "cards" });
                            if ui.add_enabled(!busy, egui::Button::selectable(open, label)).clicked() {
                                start.wanted_group = g.title.clone();
                            }
                            if !open {
                                continue;
                            }
                        }
                        for row in result.matches.chunks(cols) {
                            draw_row(ui, row, start, &mut ask);
                        }
                    }
                });
            }
        });
    if let Some(pick) = ask {
        open_pick(app, start, pick);
    }
}

fn mode_label(mode: u8) -> Option<&'static str> {
    match mode {
        1 => Some("taiko"),
        2 => Some("catch"),
        3 => Some("mania"),
        _ => None,
    }
}

/// What the mapset panel picked.
enum Pick {
    Open(PathBuf),
    /// A new [Hitsounds] difficulty timed from this difficulty, with these starter lanes.
    Create(PathBuf, dawsu_application::HsStarterMode),
}

/// The mapset panel (`MapsetIntakeCard`): continue its [Hitsounds] difficulty or start one from a
/// timing reference, or open any osu!standard difficulty.
fn mapset_panel(ui: &mut egui::Ui, set: &dawsu_application::songs_index::SongMapsetEntry, reference: &mut Option<String>, busy: bool) -> Option<Pick> {
    use dawsu_application::HsStarterMode as M;
    let p = &crate::theme::palette();
    let mut pick = None;
    // The difficulties in name order, as the panel lists them.
    let mut diffs: Vec<_> = set.diffs.iter().collect();
    diffs.sort_by(|a, b| a.version.to_lowercase().cmp(&b.version.to_lowercase()).then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase())));
    if diffs.is_empty() {
        ui.label(RichText::new("No readable .osu difficulties found in this folder.").color(p.error));
        return None;
    }
    let standard: Vec<_> = diffs.iter().copied().filter(|d| d.mode == 0).collect();
    let standard_plain: Vec<_> = standard.iter().copied().filter(|d| !is_hitsound_version(&d.version)).collect();
    let candidates = if standard_plain.is_empty() { &standard } else { &standard_plain };
    if reference.as_ref().is_none_or(|r| !candidates.iter().any(|d| &d.path == r)) {
        *reference = candidates.first().map(|d| d.path.clone());
    }
    let hs = diffs.iter().find(|d| is_hitsound_version(&d.version));
    let mut create = |ui: &mut egui::Ui, reference: &mut Option<String>| {
        if standard.is_empty() {
            ui.label(RichText::new("No osu!standard difficulty found to copy timing from.").small().color(p.secondary));
            return;
        }
        if standard_plain.len() > 1 {
            ui.horizontal(|ui| {
                ui.label("Timing reference");
                let shown = standard_plain.iter().find(|d| Some(&d.path) == reference.as_ref()).map_or(String::new(), |d| d.version.clone());
                egui::ComboBox::from_id_salt(("start-ref", &set.folder)).selected_text(shown).show_ui(ui, |ui| {
                    for d in &standard_plain {
                        if ui.selectable_label(Some(&d.path) == reference.as_ref(), &d.version).clicked() {
                            *reference = Some(d.path.clone());
                        }
                    }
                });
            });
        }
        let enabled = !busy && reference.is_some();
        if ui.add_enabled(enabled, egui::Button::new("Custom samples only\nStarts with 0 lanes. Add your own .wav files or drop them onto the timeline.").wrap()).clicked() {
            pick = reference.clone().map(|r| Pick::Create(PathBuf::from(r), M::CustomOnly));
        }
        if ui.add_enabled(enabled, egui::Button::new("12 osu! default lanes\nStarts with osu!'s 12 default skin sounds in Drum Map order.").wrap()).clicked() {
            pick = reference.clone().map(|r| Pick::Create(PathBuf::from(r), M::Default12));
        }
        if ui.add_enabled(enabled, egui::Button::new("Drum VST3 kit\nBlank [Hitsounds] diff ready for a drum plugin like GGD P5. Auto-builds the full kit map.").wrap()).clicked() {
            pick = reference.clone().map(|r| Pick::Create(PathBuf::from(r), M::Vst3Kit));
        }
    };
    if let Some(hs) = hs {
        let cont = ui.add_enabled(!busy, egui::Button::new(RichText::new(format!("Continue [{}] →", hs.version)).strong())).clicked();
        egui::CollapsingHeader::new("Create another hitsound diff…").id_salt(("start-more", &set.folder)).show(ui, |ui| create(ui, reference));
        if cont {
            pick = Some(Pick::Open(PathBuf::from(&hs.path)));
        }
    } else {
        ui.label(RichText::new("Start a dedicated [Hitsounds] diff").small().strong());
        create(ui, reference);
    }
    ui.label(RichText::new("Or edit a difficulty directly").small().strong());
    ui.horizontal_wrapped(|ui| {
        for d in &diffs {
            let supported = d.mode == 0;
            let mut text = d.version.clone();
            if is_hitsound_version(&d.version) {
                text.push_str(" · HS");
            }
            if let Some(mode) = mode_label(d.mode).filter(|_| !supported) {
                text.push_str(&format!(" · {mode}"));
            }
            let hover = if supported { d.path.clone() } else { format!("{} mode is not supported", mode_label(d.mode).unwrap_or("Unsupported")) };
            if ui.add_enabled(!busy && supported, egui::Button::new(text)).on_hover_text(&hover).on_disabled_hover_text(&hover).clicked() {
                pick = Some(Pick::Open(PathBuf::from(&d.path)));
            }
        }
    });
    ui.label(RichText::new("Auto-backup stays on: your original mapset is snapshotted before any write.").small().color(p.secondary));
    pick
}

fn recent(ui: &mut egui::Ui, app: &mut Application, start_home: &mut bool, items: &[(PathBuf, bool, bool)], busy: bool, col_w: f32) {
    let p = crate::theme::palette();
    if items.is_empty() {
        return;
    }
    const FAMILY_TINTS: [egui::Color32; 5] = [
        egui::Color32::from_rgb(0xe2, 0x8d, 0xd1),
        egui::Color32::from_rgb(0x62, 0xd6, 0xcf),
        egui::Color32::from_rgb(0x9c, 0x9c, 0xfc),
        egui::Color32::from_rgb(0xf1, 0xad, 0x67),
        egui::Color32::from_rgb(0xa7, 0xd6, 0x7d),
    ];
    ui.add_space(16.0);
    ui.label(RichText::new("Recent").size(14.0).family(crate::theme::semi_family()).color(p.text));
    ui.add_space(10.0);
    let gap = 8.0;
    let cols = ((col_w + gap) / 268.0).floor().max(1.0) as usize;
    let cell_w = ((col_w - gap * (cols - 1) as f32) / cols as f32).floor();
    for (row_idx, chunk) in items.chunks(cols).enumerate() {
        if row_idx > 0 {
            ui.add_space(gap);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (i, (path, hs, missing)) in chunk.iter().enumerate() {
                let idx = row_idx * cols + i;
                let (name, difficulty) = recent_map_name(&path.to_string_lossy());
                let missing = *missing;
                let locate_w = if missing { 62.0 } else { 0.0 };
                let locate_gap = if missing { 6.0 } else { 0.0 };
                let chip_w = (cell_w - locate_w - locate_gap).max(120.0);
                let enabled = !busy && !missing;
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(chip_w, 40.0), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
                let hovered = enabled && resp.hovered();
                let fill = if hovered { p.chrome } else { p.panel };
                let stroke = egui::Stroke::new(1.0, if hovered { p.muted } else { p.border });
                let painter = ui.painter();
                painter.rect(rect, egui::CornerRadius::same(6), fill, stroke, egui::StrokeKind::Inside);
                let mut x = rect.left() + 12.0;
                let icon_sz = 14.0;
                if let Some(tex) = crate::chrome::icon(ui.ctx(), "AudioWaveform") {
                    let ir = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - icon_sz * 0.5), egui::Vec2::splat(icon_sz));
                    let tint = if missing { p.disabled } else { FAMILY_TINTS[idx % FAMILY_TINTS.len()] };
                    painter.image(tex.id(), ir, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
                }
                x += icon_sz + 8.0;
                let hs_space = if *hs { 32.0 } else { 0.0 };
                let max_x = (rect.right() - 10.0 - hs_space).max(x);
                let clip = egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(max_x, rect.bottom()));
                let name_color = if missing { p.muted } else { p.text };
                let name_g = painter.layout_no_wrap(name, crate::theme::semibold(12.5), name_color);
                painter.with_clip_rect(clip).galley(egui::pos2(x, rect.center().y - name_g.size().y * 0.5), name_g.clone(), name_color);
                let dx = x + name_g.size().x + 6.0;
                if !difficulty.is_empty() && dx < max_x {
                    let diff_g = painter.layout_no_wrap(difficulty, egui::FontId::proportional(12.0), p.muted);
                    painter.with_clip_rect(clip).galley(egui::pos2(dx, rect.center().y - diff_g.size().y * 0.5), diff_g, p.muted);
                }
                if *hs {
                    draw_hs_badge(painter, rect.right() - 34.0, rect.center().y);
                }
                if enabled && resp.on_hover_text(dawsu_foundation::display_path(path)).clicked() {
                    app.request_open(path.clone());
                    *start_home = false;
                }
                if missing {
                    ui.add_space(locate_gap - gap);
                    let (lr, lresp) = ui.allocate_exact_size(egui::vec2(locate_w, 40.0), if !busy { egui::Sense::click() } else { egui::Sense::hover() });
                    let lhov = !busy && lresp.hovered();
                    let lfill = if lhov { p.hover } else { p.control };
                    let lstroke = egui::Stroke::new(1.0, if lhov { p.muted } else { p.border });
                    ui.painter().rect(lr, egui::CornerRadius::same(6), lfill, lstroke, egui::StrokeKind::Inside);
                    let link = if lhov { p.text } else { p.muted };
                    let lg = ui.painter().layout_no_wrap("Locate…".into(), egui::FontId::proportional(11.0), link);
                    ui.painter().galley(egui::pos2(lr.center().x - lg.size().x * 0.5, lr.center().y - lg.size().y * 0.5), lg, link);
                    if !busy
                        && lresp.on_hover_text("This map moved: find its new folder").clicked()
                        && let Some(folder) = rfd::FileDialog::new().set_title("Find the moved mapset folder").pick_folder()
                    {
                        match app.relink_moved_mapset(path, Some(&folder)) {
                            Ok(relinked) => {
                                app.request_open(PathBuf::from(relinked.new_path));
                                *start_home = false;
                            }
                            Err(error) => app.set_error(Some(error)),
                        }
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn the_start_screen_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/start.json")).unwrap();
        for x in c["recent"].as_array().unwrap() {
            let (name, diff) = recent_map_name(x[0].as_str().unwrap());
            assert_eq!((name.as_str(), diff.as_str()), (x[1][0].as_str().unwrap(), x[1][1].as_str().unwrap()), "{x}");
        }
        for x in c["hs"].as_array().unwrap() {
            assert_eq!(is_hitsound_version(x[0].as_str().unwrap_or("")), x[1].as_bool().unwrap(), "{x}");
        }
        for x in c["checklist"].as_array().unwrap() {
            let setup = Setup {
                output_device: x[0].as_str().unwrap(),
                songs_folder: x[1].as_str().unwrap(),
                key_preset: x[2].as_str().unwrap(),
                first_launch: x[3].as_bool().unwrap(),
                recent: x[4].as_u64().unwrap() as usize,
                has_document: x[5].as_bool().unwrap(),
                practice_tried: x[6].as_bool().unwrap(),
            };
            let (visible, done, steps) = setup_checklist(&setup, x[7].as_bool().unwrap());
            let want = &x[8];
            assert_eq!((visible, done as u64), (want["visible"].as_bool().unwrap(), want["completedCount"].as_u64().unwrap()), "{x}");
            for (step, w) in steps.iter().zip(want["steps"].as_array().unwrap()) {
                assert_eq!((step.id, step.label, step.done, step.state.as_str(), step.detail.as_str(), step.action), (w["id"].as_str().unwrap(), w["label"].as_str().unwrap(), w["done"].as_bool().unwrap(), w["stateLabel"].as_str().unwrap(), w["detail"].as_str().unwrap(), w["action"].as_str().unwrap()), "{x}");
            }
        }
        for x in c["counts"].as_array().unwrap() {
            assert_eq!(songs_count_label(x[0].as_u64().unwrap() as usize, x[1].as_u64().unwrap() as usize, x[2].as_bool().unwrap()), x[3].as_str().unwrap(), "{x}");
        }
        for x in c["diffs"].as_array().unwrap() {
            let diffs = x[0].as_array().unwrap();
            let (shown, hidden) = card_diffs(diffs, |d| d["matched"].as_bool() != Some(false), 6);
            let shown: Vec<&str> = shown.iter().map(|d| d["path"].as_str().unwrap()).collect();
            let want: Vec<&str> = x[1]["shown"].as_array().unwrap().iter().map(|d| d["path"].as_str().unwrap()).collect();
            assert_eq!((shown, hidden as u64), (want, x[1]["hidden"].as_u64().unwrap()), "{x}");
        }
        assert_eq!(created_text(1_764_460_800_000), "2025-11-30 00:00 UTC");
        assert_eq!(mapset_heading(" A ", "T", "f"), "A - T");
        assert_eq!(mapset_heading("", " ", "123 folder"), "123 folder");
        assert_eq!(mapset_heading("A", "", "f"), "A");
    }

    #[test]
    fn the_songs_filter_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/start-filters.json")).unwrap();
        for x in c["filters"].as_array().unwrap() {
            let f = &x[0];
            let (min, max) = (f["starsMin"].as_f64().unwrap(), f["starsMax"].as_f64().unwrap());
            assert_eq!(stars_range_label(min, max), x[1].as_str().unwrap(), "{x}");
            let mode = f["mode"].as_str().unwrap().parse::<u8>().ok();
            let names = active_songs_filters(mode, min, max, f["collection"].as_str().unwrap(), f["group"] == "myMaps");
            let want: Vec<&str> = x[2].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect();
            assert_eq!(names, want, "{x}");
        }
        for x in c["skipped"].as_array().unwrap() {
            let keys: Vec<String> = x[0].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect();
            assert_eq!(skipped_keywords_note(&keys), x[1].as_str().unwrap(), "{x}");
        }
    }

    /// R-UX-UITHREAD-2 (M2): the start screen never reads a recent .osu on the UI thread. The
    /// frame that asks for the check shows the row unresolved; a worker fills it in later.
    #[test]
    fn recent_maps_are_read_on_a_worker_not_in_the_frame() {
        let scratch = dawsu_test_support::Scratch::new("native-start-recent-worker");
        let map = scratch.path("Artist - Title (Me) [Hitsounds].osu");
        std::fs::write(&map, "osu file format v14\n\n[Metadata]\nVersion:Hitsounds\n\n[HitObjects]\n").unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.update_preferences(|p| p.recent = vec![map.clone()]);
        let mut start = Start::default();
        let ctx = egui::Context::default();
        let frame = |start: &mut Start, app: &mut Application| {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                show(ui, app, start);
            }).textures_delta.clear();
        };
        frame(&mut start, &mut app);
        let rows = &start.disk.as_ref().expect("the first frame keeps the recent rows").recent;
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].1, "the first frame must not read the .osu itself");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !start.disk.as_ref().is_some_and(|d| d.recent.first().is_some_and(|r| r.1)) {
            assert!(std::time::Instant::now() < deadline, "the worker never marked the hitsound difficulty");
            std::thread::sleep(std::time::Duration::from_millis(10));
            frame(&mut start, &mut app);
        }
        assert_eq!(start.disk.as_ref().unwrap().recent, vec![(map, true, false)]);
    }
}
