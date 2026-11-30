//! The start screen (MAP.md W4-4, Tauri `StartScreen.svelte` and `lib/startScreen.js`): shown
//! while no difficulty is open, or from File › Start screen. The ways to open a map, the setup
//! checklist, recovery copies, the Songs folder search and the recent maps.
//!
//! Not here: mapset backgrounds and the mapset panel (`MapsetIntakeCard`; a card's difficulties
//! open straight from it), the Songs groups, collections, star range and converts filters, and
//! dropping files on the window.

use dawsu_application::Application;
use dawsu_application::desktop_services::SongsIndexCache;
use dawsu_application::songs_filter::{SongsFilterOptions, SortMode};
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

const SORTS: [(SortMode, &str); 9] = [
    (SortMode::Artist, "Artist"),
    (SortMode::Author, "Author"),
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
    cache: Option<SongsIndexCache>,
    /// The search running, and the query it was asked for.
    pending: Option<(mpsc::Receiver<SongsSearchResult>, String)>,
    asked: Option<String>,
    result: Option<SongsSearchResult>,
    /// What the screen read from disk, and when: read again every 2 s, not every frame.
    disk: Option<Disk>,
}

struct Disk {
    at: f64,
    recovery: Result<Vec<dawsu_application::RecoveryOffer>, String>,
    /// Each recent map, whether it is a hitsound difficulty, and whether it is missing.
    recent: Vec<(PathBuf, bool, bool)>,
}

impl Default for Start {
    fn default() -> Self {
        Start { home: false, dismissed: false, practice_tried: false, query: String::new(), hide_offline: false, sort: SortMode::Artist, mode: None, cache: None, pending: None, asked: None, result: None, disk: None }
    }
}

/// What the start screen asks of the app beyond the backend calls it makes itself.
pub enum Ask {
    Preferences(&'static str),
}

fn tile(ui: &mut egui::Ui, title: &str, detail: &str, enabled: bool) -> bool {
    let p = &crate::theme::DARK;
    let text = format!("{title}\n{detail}");
    let button = egui::Button::new(RichText::new(text).color(p.text)).min_size(egui::vec2(330.0, 54.0)).wrap();
    ui.add_enabled(enabled, button).clicked()
}

fn songs_search_key(start: &Start, folder: &Path, query: &str) -> String {
    format!("{}|{query}|{}|{:?}|{:?}", folder.display(), start.hide_offline, start.sort, start.mode)
}

/// Draws the start screen into `ui`. Returns what the app should open beside it.
pub fn show(ui: &mut egui::Ui, app: &mut Application, start: &mut Start) -> Option<Ask> {
    let p = &crate::theme::DARK;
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
        Some("createHsDiff") => {
            if let Some(path) = rfd::FileDialog::new().set_title("Pick a difficulty of the mapset").add_filter("osu! difficulty", &["osu"]).pick_file() {
                match app.create_hitsound_diff(&path, true, None) {
                    Ok(created) => {
                        app.request_open(created);
                        start.home = false;
                    }
                    Err(error) => app.set_error(Some(format!("Could not create Hitsound diff: {error}"))),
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
    ask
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
    let p = &crate::theme::DARK;
    ui.add_space(16.0);
    let query = start.query.trim().to_string();
    let key = songs_search_key(start, folder, &query);
    // A finished search, then a new one when the query or a filter changed.
    if let Some((rx, asked)) = &start.pending
        && let Ok(result) = rx.try_recv()
    {
        start.asked = Some(asked.clone());
        start.result = Some(result);
        start.pending = None;
    }
    let wanted = start.pending.as_ref().map(|p| &p.1).or(start.asked.as_ref()) != Some(&key);
    if wanted {
        let cache = start.cache.get_or_insert_with(|| SongsIndexCache::new(dawsu_application::data_folder())).clone();
        let filters = SongsFilterOptions { sort: start.sort, mode: start.mode, online_only: start.hide_offline, ..SongsFilterOptions::default() };
        let (tx, rx) = mpsc::channel();
        let (dir, text) = (folder.to_path_buf(), query.clone());
        std::thread::spawn(move || {
            let _ = tx.send(cache.search(&dir, &text, 50, false, &filters));
        });
        start.pending = Some((rx, key));
    }
    if start.pending.is_some() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Songs folder").strong());
        if let Some(result) = &start.result {
            ui.label(RichText::new(songs_count_label(result.total_mapsets, result.online_mapsets, start.hide_offline)).small().color(p.secondary));
        }
        if start.pending.is_some() {
            ui.spinner();
        }
    });
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut start.query).hint_text("Search artist, title, creator, tags…").desired_width(320.0));
        ui.checkbox(&mut start.hide_offline, "Hide offline maps");
        let sort = SORTS.iter().find(|s| s.0 == start.sort).map_or("", |s| s.1);
        egui::ComboBox::from_id_salt("start-sort").selected_text(format!("Sort: {sort}")).show_ui(ui, |ui| {
            for (value, label) in SORTS {
                ui.selectable_value(&mut start.sort, value, label);
            }
        });
        let mode = MODES.iter().find(|m| m.0 == start.mode).map_or("", |m| m.1);
        egui::ComboBox::from_id_salt("start-mode").selected_text(mode).show_ui(ui, |ui| {
            for (value, label) in MODES {
                ui.selectable_value(&mut start.mode, value, label);
            }
        });
    });
    let Some(result) = &start.result else { return };
    if result.matches.is_empty() {
        ui.label(RichText::new(if query.is_empty() { "No mapsets found in the Songs folder." } else { "No mapsets match." }).color(p.secondary));
    }
    let mut open = None;
    for set in &result.matches {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(mapset_heading(&set.artist, &set.title, &set.folder)).strong());
                if !set.creator.is_empty() {
                    ui.label(RichText::new(format!("mapped by {}", set.creator)).small().color(p.secondary));
                }
            });
            let (shown, hidden) = card_diffs(&set.diffs, |d| d.matched, 6);
            ui.horizontal_wrapped(|ui| {
                for diff in shown {
                    let mut text = diff.version.clone();
                    if is_hitsound_version(&diff.version) {
                        text.push_str(" · HS");
                    }
                    if diff.stars > 0.0 {
                        text.push_str(&format!(" · {}★", crate::node_graph::fixed(diff.stars, 2)));
                    }
                    if ui.button(text).on_hover_text(&diff.path).clicked() {
                        open = Some(PathBuf::from(&diff.path));
                    }
                }
                if hidden > 0 {
                    ui.label(RichText::new(format!("+{hidden} more")).small().color(p.secondary));
                }
            });
        });
    }
    if let Some(path) = open {
        app.request_open(path);
        start.home = false;
    }
}

fn recent(ui: &mut egui::Ui, app: &mut Application, items: &[(PathBuf, bool, bool)], busy: bool) {
    let p = &crate::theme::DARK;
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
}
