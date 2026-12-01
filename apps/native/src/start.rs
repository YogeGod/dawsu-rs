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
    let fixed = crate::node_graph::fixed;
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
    /// Cached mapset background thumbnails keyed by folder (decoded lazily, max 2 per frame).
    thumbs: std::collections::HashMap<String, Option<egui::TextureHandle>>,
}

struct Disk {
    at: f64,
    recovery: Result<Vec<dawsu_application::RecoveryOffer>, String>,
    /// Each recent map, whether it is a hitsound difficulty, and whether it is missing.
    recent: Vec<(PathBuf, bool, bool)>,
}

impl Default for Start {
    fn default() -> Self {
        Start { home: false, dismissed: false, practice_tried: false, query: String::new(), hide_offline: false, sort: SortMode::Artist, mode: None, converts: true, group: GroupMode::None, wanted_group: String::new(), collection: String::new(), stars: (0.0, STARS_MAX), stars_held: None, selected: None, reference: None, intake: None, cache: None, pending: None, asked: None, result: None, disk: None, thumbs: std::collections::HashMap::new() }
    }
}

fn load_thumb(ctx: &egui::Context, folder: &str, sample_osu: &str) -> Option<egui::TextureHandle> {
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
    let small = decoded.thumbnail(160, 90).to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    let img = egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw());
    Some(ctx.load_texture(format!("bg-{folder}"), img, egui::TextureOptions::LINEAR))
}

/// What the start screen asks of the app beyond the backend calls it makes itself.
pub enum Ask {
    Preferences(&'static str),
}

fn tile(ui: &mut egui::Ui, title: &str, detail: &str, enabled: bool) -> bool {
    let p = &crate::theme::palette();
    let text = format!("{title}\n{detail}");
    let button = egui::Button::new(RichText::new(text).color(p.text)).min_size(egui::vec2(330.0, 54.0)).wrap();
    ui.add_enabled(enabled, button).clicked()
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
    if start.disk.as_ref().is_none_or(|d| now - d.at > 2.0 || d.recent.len() != recent_now.len() || d.recent.iter().zip(&recent_now).any(|(a, b)| a.0 != *b)) {
        let recent = recent_now.into_iter().map(|path| {
            let hs = dawsu_application::view::recent_osu_meta(&path).1;
            let missing = !path.is_file();
            (path, hs, missing)
        }).collect();
        let recovery = if app.document().is_none() { app.recovery_offers() } else { Ok(Vec::new()) };
        start.disk = Some(Disk { at: now, recovery, recent });
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
    let mut ask = None;
    let mut action: Option<&'static str> = None;
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.set_max_width(1040.0);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Open a map to start hitsounding").size(22.0).strong());
                    ui.label(RichText::new("Every sample in the mapset becomes a lane you draw hits on, over the song.").color(p.secondary));
                });
                if start.home && app.document().is_some() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(!busy, egui::Button::new(RichText::new("Resume editing").strong())).clicked() {
                            start.home = false;
                        }
                    });
                }
            });
            ui.add_space(12.0);
            egui::Grid::new("start-tiles").num_columns(3).spacing([8.0, 8.0]).show(ui, |ui| {
                for (i, (id, title, detail)) in [
                    ("open", "Open map…", "An .osu difficulty or .osz mapset"),
                    ("createHsDiff", "Create Hitsound diff…", "Start a blank [Hitsounds] diff for a mapset"),
                    ("openFromOsu", "Open from osu!", "Open the map active in osu! editor"),
                    ("importOsz", "Import .osz…", "Unpack a mapset and open it"),
                    ("folders", "Folders…", "Songs folder and hitsound library"),
                    ("tryPractice", "Try practice mapset", "Safe temporary 2-diff sandbox — won't touch your maps"),
                ]
                .into_iter()
                .enumerate()
                {
                    if tile(ui, title, detail, !busy) {
                        action = Some(id);
                    }
                    if i % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
            // Ready: the setup steps, until they are all done or dismissed.
            let prefs = app.preferences();
            let songs_folder = prefs.songs_folder.display().to_string();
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
                ui.add_space(12.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Ready").strong());
                        ui.label(RichText::new(format!("{done} of {} ready", steps.len())).small().color(p.secondary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Dismiss").clicked() {
                                start.dismissed = true;
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        for step in &steps {
                            let label = format!("{} {}  {}", if step.done { "✔" } else { "○" }, step.label, step.state);
                            let enabled = !busy && !(step.id == "first-map" && step.done);
                            if ui.add_enabled(enabled, egui::Button::selectable(step.done, label)).on_hover_text(&step.detail).clicked() {
                                action = Some(step.action);
                            }
                        }
                    });
                });
            }
            // Recovery copies left by a crash.
            let mut reread = false;
            if app.document().is_none()
                && let Some(disk) = &start.disk
            {
                match &disk.recovery {
                    Ok(offers) if !offers.is_empty() => {
                        ui.add_space(12.0);
                        ui.label(RichText::new("Recovery copies").strong());
                        for offer in offers {
                            ui.horizontal(|ui| {
                                ui.label(format!("{} [{}]", offer.mapset, offer.difficulty));
                                ui.label(RichText::new(created_text(offer.created_ms)).small().color(p.secondary));
                                if ui.add_enabled(!busy, egui::Button::new("Restore")).clicked() {
                                    reread = true;
                                    if let Err(error) = app.restore_recovery(&offer.id) {
                                        app.set_error(Some(error));
                                    }
                                }
                                if ui.add_enabled(!busy, egui::Button::new("Discard")).on_hover_text("Moves this copy to the recovery archive folder").clicked() {
                                    reread = true;
                                    if let Err(error) = app.discard_recovery(&offer.id) {
                                        app.set_error(Some(error));
                                    }
                                }
                            });
                        }
                    }
                    Err(error) => {
                        ui.label(RichText::new("Recovery copies").strong());
                        ui.label(error);
                    }
                    _ => {}
                }
            }
            if reread {
                start.disk = None;
            }
            if !songs_folder.trim().is_empty() {
                songs(ui, app, start, Path::new(&songs_folder));
            }
            let items = start.disk.as_ref().map(|d| d.recent.clone()).unwrap_or_default();
            recent(ui, app, &items, busy);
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
        let mut close = false;
        egui::Modal::new(egui::Id::unique("start-intake")).show(ui.ctx(), |ui| {
            ui.set_max_width(560.0);
            ui.horizontal(|ui| {
                ui.heading(mapset_heading(&set.artist, &set.title, &set.folder));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| close = ui.button("Close").clicked());
            });
            pick = mapset_panel(ui, &set, &mut start.reference, busy);
        });
        if close {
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
    // Days since 1970 to a civil date (UTC; the native app has no time zone lookup).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02} {:02}:{:02} UTC", rest / 3600, rest % 3600 / 60)
}

fn songs(ui: &mut egui::Ui, app: &mut Application, start: &mut Start, folder: &Path) {
    let p = &crate::theme::palette();
    let busy = app.is_busy();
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
    ui.horizontal(|ui| {
        ui.label(RichText::new("Songs folder").strong());
        if let Some(result) = &start.result
            && result.total_mapsets > 0
        {
            ui.label(RichText::new(songs_count_label(result.total_mapsets, result.online_mapsets, start.hide_offline)).small().color(p.secondary));
        }
        ui.add_enabled(!busy, egui::Checkbox::new(&mut start.hide_offline, "Hide offline maps")).on_hover_text("Hide mapsets that were never submitted to osu!: test maps and maps that only exist on this computer");
        refresh = ui.add_enabled(!busy && start.pending.is_none(), egui::Button::new(if start.pending.is_some() { "Indexing…" } else { "Refresh" })).clicked();
    });
    let wanted = start.pending.as_ref().map(|p| &p.1).or(start.asked.as_ref()) != Some(&key);
    if wanted || refresh {
        let cache = start.cache.get_or_insert_with(|| SongsIndexCache::new(dawsu_application::data_folder())).clone();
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
    ui.add_enabled(!busy, egui::TextEdit::singleline(&mut start.query).hint_text("Search, or filter like osu!: stars>5 bpm>180 length<3:00 mapper=name").desired_width(f32::INFINITY));
    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Mode");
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
            ui.label("Stars");
            let (mut min, mut max) = start.stars_held.unwrap_or(start.stars);
            let low = ui.add(egui::Slider::new(&mut min, 0.0..=10.0).step_by(0.1).show_value(false));
            let high = ui.add(egui::Slider::new(&mut max, 0.0..=STARS_MAX).step_by(0.1).show_value(false));
            ui.label(stars_range_label(min, max));
            if low.changed() || high.changed() {
                start.stars_held = Some((min, max));
            }
            // The search runs once the slider is let go.
            if low.drag_stopped() || high.drag_stopped() || ((low.changed() || high.changed()) && !low.dragged() && !high.dragged()) {
                start.stars = (min, max);
                start.stars_held = None;
            }
            ui.label("Sort by");
            let sort = SORTS.iter().find(|s| s.0 == start.sort).map_or("", |s| s.1);
            egui::ComboBox::from_id_salt("start-sort").selected_text(sort).show_ui(ui, |ui| {
                for (value, label) in SORTS {
                    ui.selectable_value(&mut start.sort, value, label);
                }
            });
            ui.label("Group by");
            let group = GROUPS.iter().find(|g| g.0 == start.group).map_or("", |g| g.1);
            egui::ComboBox::from_id_salt("start-group").selected_text(group).show_ui(ui, |ui| {
                for (value, label) in GROUPS {
                    ui.selectable_value(&mut start.group, value, label);
                }
            });
            ui.label("Collection");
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
    let mut ask: Option<Pick> = None;
    // With groups, each header opens its group; the cards are the open group's.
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
        let mut decoded_this_frame = 0usize;
        for set in &result.matches {
            let first = set.diffs.iter().find(|d| d.matched).or_else(|| set.diffs.first()).map_or("", |d| d.path.as_str());
            let card = format!("{}|{first}", set.folder);
            let selected = start.selected.as_deref() == Some(card.as_str());
            if !start.thumbs.contains_key(&set.folder) && decoded_this_frame < 2 {
                decoded_this_frame += 1;
                let tex = load_thumb(ui.ctx(), &set.folder, first);
                start.thumbs.insert(set.folder.clone(), tex);
                if decoded_this_frame == 2 {
                    ui.ctx().request_repaint();
                }
            }
            let thumb_id = start.thumbs.get(&set.folder).and_then(|t| t.as_ref()).map(|t| t.id());
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if let Some(id) = thumb_id {
                        ui.add(egui::Image::new((id, egui::vec2(72.0, 40.0))).corner_radius(4.0));
                    }
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            let heading = RichText::new(mapset_heading(&set.artist, &set.title, &set.folder)).strong();
                            if ui.add(egui::Button::selectable(selected, heading)).on_hover_text("Show the mapset's difficulties and how to start").clicked() {
                                start.selected = if selected { None } else { Some(card.clone()) };
                                start.reference = None;
                            }
                            if !set.creator.is_empty() {
                                ui.label(RichText::new(format!("mapped by {}", set.creator)).small().color(p.secondary));
                            }
                        });
                        if selected {
                            if let Some(pick) = mapset_panel(ui, set, &mut start.reference, busy) {
                                ask = Some(pick);
                            }
                            return;
                        }
                        let (shown, hidden) = card_diffs(&set.diffs, |d| d.matched, 6);
                        ui.horizontal_wrapped(|ui| {
                            for diff in shown {
                                let mut text = diff.version.clone();
                                if is_hitsound_version(&diff.version) {
                                    text.push_str(" · HS");
                                }
                                if let Some(mode) = mode_label(diff.mode) {
                                    text.push_str(&format!(" · {mode}"));
                                }
                                if diff.stars > 0.0 {
                                    text.push_str(&format!(" · {}★", crate::node_graph::fixed(diff.stars, 2)));
                                }
                                if ui.add_enabled(!busy, egui::Button::new(text)).on_hover_text(&diff.path).clicked() {
                                    ask = Some(Pick::Open(PathBuf::from(&diff.path)));
                                }
                            }
                            if hidden > 0 {
                                ui.label(RichText::new(format!("+{hidden} more")).small().color(p.secondary));
                            }
                        });
                    });
                });
            });
        }
    }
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

fn recent(ui: &mut egui::Ui, app: &mut Application, items: &[(PathBuf, bool, bool)], busy: bool) {
    let p = &crate::theme::palette();
    if items.is_empty() {
        return;
    }
    ui.add_space(16.0);
    ui.label(RichText::new("Recent").strong());
    ui.horizontal_wrapped(|ui| {
        for (path, hs, missing) in items {
            let (name, difficulty) = recent_map_name(&path.to_string_lossy());
            let label = format!("{name} {difficulty}{}", if *hs { "  HS" } else { "" });
            let missing = *missing;
            if ui.add_enabled(!busy && !missing, egui::Button::new(label)).on_hover_text(path.display().to_string()).clicked() {
                app.request_open(path.clone());
            }
            if missing
                && ui.add_enabled(!busy, egui::Button::new(RichText::new("Locate…").small().color(p.secondary))).on_hover_text("This map moved: find its new folder").clicked()
                && let Some(folder) = rfd::FileDialog::new().set_title("Find the moved mapset folder").pick_folder()
            {
                match app.relink_moved_mapset(path, Some(&folder)) {
                    Ok(relinked) => app.request_open(PathBuf::from(relinked.new_path)),
                    Err(error) => app.set_error(Some(error)),
                }
            }
        }
    });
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
}
