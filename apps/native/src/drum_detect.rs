//! The drum hit detection window (MAP.md W4-2, Tauri `DrumDetectWindow` and `lib/drum.js`): pick
//! the song or a drum stem, the lanes kicks and snares go to and how picky detection is, review the
//! detected hits (each checked or not, where it lands), listen from one, and Apply the checked ones.
//! Every step is the backend's own call (`start_drum_detection`, `set_drum_options`,
//! `listen_drum_detection`, `apply_drum_detection`), as the Tauri drum window answers.

use dawsu_application::{
    Application, Drum, DrumDetectState, DrumRow, DrumSource, GRIDS, MAX_OBJECT_MS, ObjectKind, RowLands, presentation,
    vst3::Vst3PluginInfo,
};
use eframe::egui::{self, RichText};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Dedicated mirror track name for detected drum hits routed to VST3 (Tauri `DRUM_MAP_TRACK_NAME`).
pub const DRUM_MAP_TRACK_NAME: &str = "Drum Map (VST3)";
/// Note length for routed drum hits in milliseconds (Tauri `DRUM_NOTE_MS`).
pub const DRUM_NOTE_MS: u64 = 150;

/// Confidence bar fill fraction (`0.0..=1.0`), guarding against non-finite values.
pub fn confidence_fraction(strength: f64) -> f32 {
    if !strength.is_finite() {
        return 0.0;
    }
    (strength as f32).clamp(0.0, 1.0)
}

/// Confidence readout formatted as an integer percentage (`"21%"`, `"100%"`).
pub fn confidence_percent_text(strength: f64) -> String {
    format!("{}%", (confidence_fraction(strength) * 100.0).round() as u32)
}

/// Persisted Drum Map VST3 routing toggle and chosen instrument (shared with Preferences).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DrumVst3Config {
    pub enabled: bool,
    pub plugin_id: String,
    pub plugin_name: String,
    pub plugin_path: String,
}

fn drum_vst3_file() -> PathBuf {
    dawsu_application::data_folder().join("drum-vst3.json")
}

/// Reads the persisted Drum Map VST3 config from `path`, defaulting cleanly on missing or invalid JSON.
pub fn read_drum_vst3_at(path: &Path) -> DrumVst3Config {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<DrumVst3Config>(&raw).ok())
        .unwrap_or_default()
}

/// Writes the Drum Map VST3 config atomically to `path` via `safe_write`.
pub fn write_drum_vst3_at(path: &Path, config: &DrumVst3Config) -> DrumVst3Config {
    if let Ok(bytes) = serde_json::to_vec_pretty(config) {
        let _ = dawsu_foundation::safe_write::write_new(path, &bytes);
    }
    config.clone()
}

pub(crate) fn read_drum_vst3() -> DrumVst3Config {
    read_drum_vst3_at(&drum_vst3_file())
}

pub(crate) fn write_drum_vst3(config: &DrumVst3Config) -> DrumVst3Config {
    write_drum_vst3_at(&drum_vst3_file(), config)
}

/// A scanned VST3 instrument entry shown in the Drum Detect picker (Tauri `vst3InstrumentOptions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vst3Choice {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub path: String,
}

/// Filters scanned VST3 plug-ins to instruments only, sorted by name (Tauri `vst3InstrumentOptions`).
pub fn vst3_instrument_options(plugins: &[Vst3PluginInfo]) -> Vec<Vst3Choice> {
    let mut out: Vec<Vst3Choice> = plugins
        .iter()
        .filter(|p| p.is_instrument)
        .filter_map(|p| {
            let path = p.path.to_string_lossy().into_owned();
            let id = if !p.uid.is_empty() {
                p.uid.clone()
            } else if !path.is_empty() {
                path.clone()
            } else {
                p.name.clone()
            };
            if id.is_empty() {
                return None;
            }
            let name = if p.name.is_empty() { "VST3 Instrument".into() } else { p.name.clone() };
            Some(Vst3Choice { id, name, vendor: p.vendor.clone(), path })
        })
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Display text for a VST3 instrument choice (`"Name · Vendor"` or `"Name"`).
pub fn vst3_choice_label(choice: &Vst3Choice) -> String {
    if choice.vendor.is_empty() {
        choice.name.clone()
    } else {
        format!("{} · {}", choice.name, choice.vendor)
    }
}

/// Status line after a VST3 instrument scan in the Drum Detect sidebar.
pub fn vst3_scan_status(count: usize) -> String {
    if count == 0 {
        "No VST3 instruments found.".into()
    } else {
        format!("Found {count} VST3 {}.", if count == 1 { "instrument" } else { "instruments" })
    }
}

/// Status line after routing detected drum hits to the VST3 drum mirror track.
pub fn vst3_routed_status(count: usize) -> String {
    format!("Routed {count} drum {} to {DRUM_MAP_TRACK_NAME}.", if count == 1 { "hit" } else { "hits" })
}

/// Converts a detection strength (`0.0..=1.0`) or osu! volume (`0..=100`) to MIDI velocity (`1..=127`).
pub fn volume_to_velocity(value: f64) -> u8 {
    if !value.is_finite() {
        return 100;
    }
    let scaled = if value <= 1.0 { value * 127.0 } else { (value / 100.0) * 127.0 };
    scaled.round().clamp(1.0, 127.0) as u8
}

/// A deduplicated MIDI drum note generated from a checked detection row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrumMidiNote {
    pub start_ms: u64,
    pub pitch: u8,
    pub velocity: u8,
}

/// Builds deduplicated, sorted GM drum MIDI notes from checked review rows (Tauri `detectedRowsToDrumNotes`).
pub fn detected_rows_to_drum_notes(rows: &[Row], overrides: &HashMap<String, bool>) -> Vec<DrumMidiNote> {
    let mut notes = Vec::new();
    let mut seen = HashSet::new();
    for row in rows {
        if !is_checked(row, overrides) {
            continue;
        }
        let start_ms = if row.time.is_finite() { row.time.round().max(0.0) as u64 } else { 0 };
        let pitch = if row.kick { 36 } else { 38 };
        if !seen.insert((start_ms, pitch)) {
            continue;
        }
        notes.push(DrumMidiNote { start_ms, pitch, velocity: volume_to_velocity(row.strength) });
    }
    notes.sort_by_key(|n| (n.start_ms, n.pitch));
    notes
}

/// Builds the `keysounds_action` payload that atomically syncs `Drum Map (VST3)` (Tauri `syncDrumVst3Track`).
pub fn sync_drum_track_payload(config: &DrumVst3Config, notes: &[DrumMidiNote]) -> serde_json::Value {
    let items: Vec<serde_json::Value> = notes
        .iter()
        .map(|n| {
            serde_json::json!({
                "startMs": n.start_ms,
                "endMs": n.start_ms + DRUM_NOTE_MS,
                "pitch": n.pitch,
                "velocity": n.velocity,
            })
        })
        .collect();
    let mut payload = serde_json::json!({
        "kind": "sync_drum_track",
        "trackName": DRUM_MAP_TRACK_NAME,
        "notes": items,
    });
    if !config.plugin_path.is_empty() {
        payload["pluginPath"] = serde_json::Value::String(config.plugin_path.clone());
        if !config.plugin_id.is_empty() {
            payload["pluginUid"] = serde_json::Value::String(config.plugin_id.clone());
        }
        payload["pluginName"] = serde_json::Value::String(if config.plugin_name.is_empty() { "VST3 Instrument".into() } else { config.plugin_name.clone() });
    }
    payload
}

/// Where a hit lands, as the window names it (Tauri `lands`).
pub fn lands_key(lands: RowLands) -> &'static str {
    match lands {
        RowLands::Object(ObjectKind::Circle) => "circle",
        RowLands::Object(ObjectKind::SliderHead) => "sliderHead",
        RowLands::Object(ObjectKind::SliderRepeat) => "sliderRepeat",
        RowLands::Object(ObjectKind::SliderEnd) => "sliderEnd",
        RowLands::Object(ObjectKind::SpinnerEnd) => "spinnerEnd",
        RowLands::Grid => "grid",
        RowLands::Flagged => "flagged",
        RowLands::Duplicate => "duplicate",
        RowLands::NoLane => "noLane",
    }
}

/// `landsText`.
pub fn lands_text(lands: &str) -> &str {
    match lands {
        "circle" => "Circle",
        "sliderHead" => "Slider head",
        "sliderRepeat" => "Slider repeat",
        "sliderEnd" => "Slider end",
        "spinnerEnd" => "Spinner end",
        "grid" => "Grid line",
        "flagged" => "Too far from the grid",
        "duplicate" => "Already there",
        "noLane" => "No lane picked",
        other => other,
    }
}

/// A review row as the window holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub kick: bool,
    pub time: f64,
    pub strength: f64,
    pub lands: &'static str,
}

impl Row {
    fn of(row: &DrumRow) -> Self {
        Row { id: row.id.clone(), kick: row.drum == Drum::Kick, time: row.time, strength: row.strength, lands: lands_key(row.lands) }
    }
    fn on_object(&self) -> bool {
        matches!(self.lands, "circle" | "sliderHead" | "sliderRepeat" | "sliderEnd" | "spinnerEnd")
    }
    /// `canCheck`: a hit already there, or one whose drum has no lane, can't be added.
    pub fn can_check(&self) -> bool {
        self.lands != "duplicate" && self.lands != "noLane"
    }
}

/// `isChecked`: the mapper's own tick, else the default (on an object or a grid line).
pub fn is_checked(row: &Row, overrides: &HashMap<String, bool>) -> bool {
    row.can_check() && overrides.get(&row.id).copied().unwrap_or(row.on_object() || row.lands == "grid")
}

/// `ticked`: the ids of the checked hits.
pub fn ticked(rows: &[Row], overrides: &HashMap<String, bool>) -> Vec<String> {
    rows.iter().filter(|r| is_checked(r, overrides)).map(|r| r.id.clone()).collect()
}

/// `checkLine`: "3 of 4 hits checked".
pub fn check_line(rows: &[Row], overrides: &HashMap<String, bool>) -> String {
    let total = rows.iter().filter(|r| r.can_check()).count();
    format!("{} of {total} {} checked", ticked(rows, overrides).len(), if total == 1 { "hit" } else { "hits" })
}

/// `keepTicks`: after a re-plan, the ticks of the hits the new review still has.
pub fn keep_ticks(overrides: &HashMap<String, bool>, rows: &[Row]) -> HashMap<String, bool> {
    overrides.iter().filter(|(id, _)| rows.iter().any(|r| &r.id == *id)).map(|(k, v)| (k.clone(), *v)).collect()
}

/// `timeText`: mm:ss.mmm.
pub fn time_text(ms: f64) -> String {
    let whole = ms.floor().max(0.0) as u64;
    format!("{:02}:{:02}.{:03}", whole / 60000, (whole / 1000) % 60, whole % 1000)
}

/// `laneLabel`: a lane as its header reads, its name and number; hidden lanes have no number.
pub fn lane_label(name: &str, number: Option<usize>, hidden: bool) -> String {
    match number {
        Some(n) => format!("{name} {n}"),
        None => format!("{name}{}", if hidden { " (hidden)" } else { "" }),
    }
}

/// `progressText`.
pub fn progress_text(done: usize, total: usize) -> String {
    format!("Detecting drum hits… {}%", done * 100 / total.max(1))
}

/// `listenFrom`: a second before the picked hit.
pub fn listen_from(rows: &[Row], picked: Option<&str>) -> f64 {
    rows.iter().find(|r| Some(r.id.as_str()) == picked).map_or(0.0, |r| (r.time - 1000.0).max(0.0))
}

/// `stripMarks`: each hit's place across the song, its drum and whether it is checked.
pub fn strip_marks(rows: &[Row], overrides: &HashMap<String, bool>, duration: f64) -> Vec<(f64, bool, bool)> {
    if duration <= 0.0 {
        return Vec::new();
    }
    rows.iter().map(|r| (r.time / duration, r.kick, is_checked(r, overrides))).collect()
}

/// Fixed review-table column widths (px) so header and rows align cleanly with no overlap.
const COL_TICK: f32 = 22.0;
const COL_TIME: f32 = 88.0;
const COL_SOUND: f32 = 76.0;
const COL_CONF: f32 = 180.0;
const COL_GAP: f32 = 10.0;

/// The window's own state beside the backend's view.
#[derive(Default)]
pub struct DrumWindow {
    pub open: bool,
    for_map: Option<PathBuf>,
    overrides: HashMap<String, bool>,
    picked: Option<String>,
    /// The review the rows belong to.
    review: Option<u64>,
    started: Vec<String>,
    stem: Option<PathBuf>,
    use_stem: bool,
    /// The sensitivity being dragged; sent on release, as the Tauri slider's change is.
    sensitivity: Option<u8>,
    /// Persisted Drum Map VST3 toggle & selected instrument, reloaded when the window opens.
    vst3_loaded: bool,
    vst3: DrumVst3Config,
    vst3_plugins: Vec<Vst3Choice>,
    vst3_scanning: bool,
    vst3_status: String,
    vst3_sync_after_scan: bool,
}

fn report(app: &mut Application, result: Result<(), String>) {
    if let Err(error) = result {
        app.set_error(Some(error));
    }
}

fn start_vst3_scan(app: &mut Application, state: &mut DrumWindow) {
    if state.vst3_scanning {
        return;
    }
    app.spawn_vst3_scan(false);
    state.vst3_scanning = true;
    state.vst3_status = "Scanning VST3 instruments…".into();
}

fn sync_detected_to_vst3(app: &mut Application, state: &mut DrumWindow, rows: &[Row]) {
    if !state.vst3.enabled {
        return;
    }
    let notes = detected_rows_to_drum_notes(rows, &state.overrides);
    let payload = sync_drum_track_payload(&state.vst3, &notes);
    match app.keysounds_action(&payload) {
        Ok(_) => state.vst3_status = vst3_routed_status(notes.len()),
        Err(error) => state.vst3_status = error,
    }
}

/// Clears transient VST3 scan/sync session flags when the Drum Detect window closes.
fn reset_vst3_session(state: &mut DrumWindow) {
    state.vst3_loaded = false;
    state.vst3_scanning = false;
    state.vst3_sync_after_scan = false;
    if state.vst3_status == "Scanning VST3 instruments…" {
        state.vst3_status.clear();
    }
}

/// Polls the background VST3 scan. Returns `true` when scan just finished and found instruments.
fn poll_vst3_scan(app: &mut Application, state: &mut DrumWindow) -> bool {
    let Some(result) = app.poll_vst3_scan() else {
        return false;
    };
    state.vst3_scanning = false;
    match result {
        Ok(report) => {
            state.vst3_plugins = vst3_instrument_options(&report.plugins);
            if state.vst3.enabled
                && state.vst3.plugin_id.is_empty()
                && let Some(first) = state.vst3_plugins.first()
            {
                state.vst3.plugin_id = first.id.clone();
                state.vst3.plugin_name = first.name.clone();
                state.vst3.plugin_path = first.path.clone();
                write_drum_vst3(&state.vst3);
            }
            state.vst3_status = vst3_scan_status(state.vst3_plugins.len());
            !state.vst3_plugins.is_empty()
        }
        Err(error) => {
            state.vst3_status = error.to_string();
            false
        }
    }
}

pub fn window(ctx: &egui::Context, app: &mut Application, state: &mut DrumWindow) {
    if !state.open {
        reset_vst3_session(state);
        return;
    }
    if !state.vst3_loaded {
        state.vst3_loaded = true;
        state.vst3 = read_drum_vst3();
        if !state.vst3_scanning {
            if let Some(Ok(cached)) = app.poll_vst3_scan() {
                state.vst3_plugins = vst3_instrument_options(&cached.plugins);
            }
            if state.vst3.enabled && state.vst3_plugins.is_empty() {
                start_vst3_scan(app, state);
            }
        }
    }
    let mut scan_just_finished = false;
    let mut scan_completed = false;
    if state.vst3_scanning {
        scan_just_finished = poll_vst3_scan(app, state);
        if !state.vst3_scanning {
            scan_completed = true;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
    let p = &crate::theme::palette();
    let map = app.document().map(|d| d.path.clone());
    let view = app.drum_detection();
    // Another map starts over: its source, its ticks.
    if state.for_map != map {
        state.for_map = map.clone();
        state.overrides.clear();
        state.picked = None;
        state.started.clear();
        state.review = None;
        state.vst3_sync_after_scan = false;
        if state.vst3_status != "Scanning VST3 instruments…" {
            state.vst3_status.clear();
        }
        state.use_stem = matches!(view.source, Some(DrumSource::Stem(_))) || !view.has_song;
        state.stem = match &view.source {
            Some(DrumSource::Stem(path)) => Some(path.clone()),
            _ => None,
        };
    }
    // `autoStart`: the song as soon as the window opens, a stem once a file is picked; once each.
    if matches!(view.state, DrumDetectState::Idle) && !app.is_busy() && map.is_some() {
        let key = if state.use_stem { state.stem.as_ref().map(|s| s.to_string_lossy().into_owned()) } else { view.has_song.then(|| "song".to_string()) };
        if let Some(key) = key.filter(|k| !state.started.contains(k)) {
            state.started.push(key);
            let source = if state.use_stem { DrumSource::Stem(state.stem.clone().unwrap_or_default()) } else { DrumSource::Song };
            let result = app.start_drum_detection(source);
            report(app, result);
        }
    }
    let rows: Vec<Row> = match &view.state {
        DrumDetectState::Ready { rows, review, .. } => {
            let rows: Vec<Row> = rows.iter().map(Row::of).collect();
            if state.review != Some(*review) {
                state.review = Some(*review);
                state.overrides = keep_ticks(&state.overrides, &rows);
            }
            rows
        }
        _ => Vec::new(),
    };
    let ready = matches!(view.state, DrumDetectState::Ready { .. });
    if scan_completed {
        let should_sync = std::mem::take(&mut state.vst3_sync_after_scan);
        if scan_just_finished && should_sync && state.vst3.enabled && ready {
            sync_detected_to_vst3(app, state, &rows);
        }
    }
    let numbers: HashMap<_, _> = presentation::header_numbers(app).into_iter().map(|(lane, n)| (lane.clone(), n)).collect();
    let title = format!("Detect drum hits{}", app.document().map(|d| format!(" · {}", d.title)).unwrap_or_default());
    let mut open = state.open;
    let mut options = view.options.clone();
    let mut new_options = None;
    let mut ask = None::<&str>;
    let mut vst3_toggled = None::<bool>;
    let mut vst3_picked = None::<Option<Vst3Choice>>;
    let mut vst3_scan_clicked = false;
    let mut spec = crate::chrome::ModalSpec::new("drum-detect", &title, 960.0);
    spec.max_height = 640.0;
    spec.body_margin = egui::Margin::same(0);
    let checked_count = ticked(&rows, &state.overrides).len();
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let body_h = (ui.ctx().content_rect().height() - 180.0).clamp(380.0, 580.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                // Left 300 px #151517 sidebar (1 px right #2b2b30).
                let side_resp = egui::Frame::new()
                    .fill(p.panel)
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt("drum-detect-side").max_height(body_h - 24.0).auto_shrink([false, false]).show(ui, |ui| {
                        ui.vertical(|ui| {
                        ui.set_width(272.0);
                        ui.set_min_height(body_h - 24.0);
                        ui.spacing_mut().item_spacing.y = 8.0;
                        let sec_head = |ui: &mut egui::Ui, label: &str| {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
                            ui.painter().text(egui::pos2(r.left(), r.center().y), egui::Align2::LEFT_CENTER, label, crate::theme::semibold(12.0), p.text);
                            ui.painter().line_segment([egui::pos2(r.left(), r.bottom() - 0.5), egui::pos2(r.right(), r.bottom() - 0.5)], egui::Stroke::new(1.0, p.border));
                        };
                        sec_head(ui, "Source");
                        crate::chrome::segmented_tabs(ui, &mut state.use_stem, &[(false, "Song", view.has_song), (true, "Drum stem", true)]);
                        if state.use_stem {
                            egui::Frame::new().fill(p.control).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let file_label = state.stem.as_ref().and_then(|s| s.file_name()).map_or("No file yet".into(), |n| n.to_string_lossy().into_owned());
                                    ui.add(egui::Label::new(RichText::new(file_label).size(12.0).color(p.secondary)).truncate());
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.small_button(if state.stem.is_some() { "Change" } else { "Pick…" }).clicked()
                                            && let Some(file) = rfd::FileDialog::new().set_title("Pick a drum stem").add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file()
                                        {
                                            state.stem = Some(file);
                                        }
                                    });
                                });
                            });
                            ui.horizontal(|ui| {
                                ui.label("Stem offset");
                                if ui.add(egui::DragValue::new(&mut options.stem_offset).speed(1.0).suffix(" ms")).changed() {
                                    new_options = Some(options.clone());
                                }
                            });
                        }
                        sec_head(ui, "Lanes");
                        for (drum, label) in [(Drum::Kick, "Kicks go to"), (Drum::Snare, "Snares go to")] {
                            let current = if drum == Drum::Kick { options.kick.clone() } else { options.snare.clone() };
                            let shown = current.as_ref().and_then(|c| view.lanes.iter().find(|l| &l.0 == c)).map_or("No lane".to_string(), |(lane, name, hidden)| lane_label(name, numbers.get(lane).copied(), *hidden));
                            ui.label(RichText::new(label).size(11.5).color(p.muted));
                            egui::ComboBox::from_id_salt(("drum-lane", label)).selected_text(shown).width(268.0).show_ui(ui, |ui| {
                                let mut pick = |ui: &mut egui::Ui, lane: Option<&dawsu_foundation::SampleIdentity>, text: String| {
                                    if ui.selectable_label(current.as_ref() == lane, text).clicked() {
                                        let mut next = options.clone();
                                        if drum == Drum::Kick { next.kick = lane.cloned() } else { next.snare = lane.cloned() }
                                        new_options = Some(next);
                                    }
                                };
                                pick(ui, None, "No lane".into());
                                for (lane, name, hidden) in &view.lanes {
                                    pick(ui, Some(lane), lane_label(name, numbers.get(lane).copied(), *hidden));
                                }
                            });
                        }
                        sec_head(ui, "Detection");
                        ui.horizontal(|ui| {
                            ui.label("Sensitivity");
                            let mut s = state.sensitivity.unwrap_or(options.sensitivity);
                            let slider = ui.add(egui::Slider::new(&mut s, 0..=100));
                            if slider.changed() {
                                state.sensitivity = Some(s);
                            }
                            if (slider.drag_stopped() || (slider.changed() && !slider.dragged())) && s != view.options.sensitivity {
                                let mut next = options.clone();
                                next.sensitivity = s;
                                new_options = Some(next);
                                state.sensitivity = None;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Object within");
                            let mut ms = options.object_ms;
                            if ui.add(egui::DragValue::new(&mut ms).range(0.0..=MAX_OBJECT_MS).suffix(" ms")).changed() {
                                let mut next = options.clone();
                                next.object_ms = ms;
                                new_options = Some(next);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Grid");
                            let shown = options.grid.map_or(format!("Editor's (1/{})", view.editor_grid), |g| format!("1/{g}"));
                            egui::ComboBox::from_id_salt("drum-grid").selected_text(shown).width(160.0).show_ui(ui, |ui| {
                                for grid in std::iter::once(None).chain(GRIDS.iter().copied().map(Some)) {
                                    let text = grid.map_or(format!("Editor's (1/{})", view.editor_grid), |g| format!("1/{g}"));
                                    if ui.selectable_label(options.grid == grid, text).clicked() {
                                        let mut next = options.clone();
                                        next.grid = grid;
                                        new_options = Some(next);
                                    }
                                }
                            });
                        });
                        sec_head(ui, "VST3 Drum Sounds");
                        let mut use_vst3 = state.vst3.enabled;
                        if ui.checkbox(&mut use_vst3, "Use VST3 sounds for drum map").changed() {
                            vst3_toggled = Some(use_vst3);
                        }
                        ui.horizontal(|ui| {
                            let selected_label = if !state.vst3.plugin_id.is_empty() {
                                state
                                    .vst3_plugins
                                    .iter()
                                    .find(|c| c.id == state.vst3.plugin_id)
                                    .map(vst3_choice_label)
                                    .unwrap_or_else(|| if state.vst3.plugin_name.is_empty() { "Select VST3 instrument…".into() } else { state.vst3.plugin_name.clone() })
                            } else if !state.vst3_plugins.is_empty() {
                                "Select VST3 instrument…".into()
                            } else {
                                "No VST3 instruments".into()
                            };
                            ui.add_enabled_ui(state.vst3.enabled && !state.vst3_scanning, |ui| {
                                egui::ComboBox::from_id_salt("drum-detect-vst3").selected_text(selected_label).width(196.0).show_ui(ui, |ui| {
                                    let empty_label = if state.vst3_plugins.is_empty() { "No VST3 instruments" } else { "Select VST3 instrument…" };
                                    if ui.selectable_label(state.vst3.plugin_id.is_empty(), empty_label).clicked() {
                                        vst3_picked = Some(None);
                                    }
                                    if !state.vst3.plugin_id.is_empty()
                                        && !state.vst3.plugin_name.is_empty()
                                        && !state.vst3_plugins.iter().any(|c| c.id == state.vst3.plugin_id)
                                    {
                                        let _ = ui.selectable_label(true, &state.vst3.plugin_name);
                                    }
                                    for choice in &state.vst3_plugins {
                                        if ui.selectable_label(state.vst3.plugin_id == choice.id, vst3_choice_label(choice)).clicked() {
                                            vst3_picked = Some(Some(choice.clone()));
                                        }
                                    }
                                });
                            });
                            if ui.add_enabled(!state.vst3_scanning, egui::Button::new(if state.vst3_scanning { "Scanning…" } else { "Scan" })).clicked() {
                                vst3_scan_clicked = true;
                            }
                        });
                        if !state.vst3_status.is_empty() {
                            ui.label(RichText::new(&state.vst3_status).size(11.0).color(p.muted));
                        }
                        if let Some(error) = &view.error {
                            ui.label(RichText::new(error).small().color(p.error));
                        }
                        });
                        });
                    });
                let sr = side_resp.response.rect;
                ui.painter().line_segment([egui::pos2(sr.right() - 0.5, sr.top()), egui::pos2(sr.right() - 0.5, sr.bottom())], egui::Stroke::new(1.0, p.border));

                // Right flex #0e0e10 review pane + 110 px #121718 top waveform strip + 32 px hit rows.
                egui::Frame::new().fill(p.canvas).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                    ui.vertical(|ui| {
                    let pane_w = ui.available_width().max(320.0);
                    ui.set_width(pane_w);
                    ui.set_min_height(body_h - 24.0);
                    ui.spacing_mut().item_spacing.y = 8.0;

                    match &view.state {
                        DrumDetectState::Idle => {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("Ready to detect kick and snare hits.").color(p.secondary));
                                ui.add_space(8.0);
                                if crate::chrome::primary_button(ui, "Detect", true).clicked() {
                                    state.started.clear();
                                }
                            });
                        }
                        DrumDetectState::Running { done, total } => {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(progress_text(*done, *total)).color(p.accent));
                            });
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                        }
                        DrumDetectState::Ready { counts, unhides, .. } => {
                            // 110 px #121718 strip: Snare at 32% (#e28dd1), Kick at 68% (#f1ad67).
                            let duration = app.duration_ms();
                            let (strip, _) = ui.allocate_exact_size(egui::vec2(pane_w, 110.0), egui::Sense::hover());
                            let sp = ui.painter_at(strip);
                            sp.rect(strip, 6.0, egui::Color32::from_rgb(0x12, 0x17, 0x18), egui::Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                            let snare_y = strip.top() + strip.height() * 0.32;
                            let kick_y = strip.top() + strip.height() * 0.68;
                            sp.hline(strip.x_range(), snare_y, egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(0xe2, 0x8d, 0xd1, 45)));
                            sp.hline(strip.x_range(), kick_y, egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(0xf1, 0xad, 0x67, 45)));
                            sp.text(egui::pos2(strip.left() + 8.0, snare_y - 12.0), egui::Align2::LEFT_CENTER, "Snare", crate::theme::semibold(10.0), p.clap);
                            sp.text(egui::pos2(strip.left() + 8.0, kick_y - 12.0), egui::Align2::LEFT_CENTER, "Kick", crate::theme::semibold(10.0), p.kick);
                            for (x, kick, on) in strip_marks(&rows, &state.overrides, duration) {
                                let at = egui::pos2(strip.left() + 6.0 + x as f32 * (strip.width() - 12.0), if kick { kick_y } else { snare_y });
                                let colour = if on { if kick { p.kick } else { p.clap } } else { p.disabled };
                                sp.add(egui::Shape::convex_polygon(vec![at + egui::vec2(0.0, -4.0), at + egui::vec2(4.0, 0.0), at + egui::vec2(0.0, 4.0), at + egui::vec2(-4.0, 0.0)], colour, egui::Stroke::NONE));
                            }
                            if duration > 0.0
                                && let Some(picked_row) = rows.iter().find(|r| state.picked.as_deref() == Some(r.id.as_str()))
                            {
                                let px = strip.left() + 6.0 + (picked_row.time / duration).clamp(0.0, 1.0) as f32 * (strip.width() - 12.0);
                                sp.vline(px, strip.y_range(), egui::Stroke::new(1.0, p.accent));
                            }
                            // Summary bar.
                            ui.horizontal(|ui| {
                                ui.set_height(24.0);
                                ui.label(RichText::new(check_line(&rows, &state.overrides)).size(12.0).family(crate::theme::semi_family()));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(RichText::new(format!("{} hits · {} on objects · {} loose · {} flagged", counts.added, counts.on_objects, counts.loose, counts.flagged)).size(11.0).color(p.muted));
                                });
                            });
                            if !unhides.is_empty() {
                                ui.label(RichText::new(format!("Shows hidden lanes: {}", unhides.join(", "))).small().color(p.warning));
                            }
                            // Crisp table header row aligned with the review rows below.
                            let head_resp = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = COL_GAP;
                                    ui.allocate_exact_size(egui::vec2(COL_TICK, 18.0), egui::Sense::hover());
                                    ui.allocate_ui_with_layout(egui::vec2(COL_TIME, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        ui.label(RichText::new("Time").size(11.5).family(crate::theme::semi_family()).color(p.muted));
                                    });
                                    ui.allocate_ui_with_layout(egui::vec2(COL_SOUND, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        ui.label(RichText::new("Sound").size(11.5).family(crate::theme::semi_family()).color(p.muted));
                                    });
                                    ui.allocate_ui_with_layout(egui::vec2(COL_CONF, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        ui.label(RichText::new("Confidence").size(11.5).family(crate::theme::semi_family()).color(p.muted))
                                            .on_hover_text("Relative to the strongest hit");
                                    });
                                    ui.label(RichText::new("Lands on").size(11.5).family(crate::theme::semi_family()).color(p.muted));
                                });
                            });
                            let hr = head_resp.response.rect;
                            ui.painter().line_segment([egui::pos2(hr.left(), hr.bottom() - 0.5), egui::pos2(hr.right(), hr.bottom() - 0.5)], egui::Stroke::new(1.0, p.border));
                            egui::ScrollArea::vertical().id_salt("drum-detect-rows").max_height((body_h - 238.0).max(140.0)).auto_shrink([false, true]).show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                if rows.is_empty() {
                                    ui.add_space(12.0);
                                    ui.label(RichText::new("No drum hits found. Try a higher sensitivity.").color(p.muted));
                                }
                                for row in &rows {
                                    let mut on = is_checked(row, &state.overrides);
                                    let picked = state.picked.as_deref() == Some(row.id.as_str());
                                    let row_bg = if picked { p.control } else { p.panel };
                                    egui::Frame::new().fill(row_bg).corner_radius(4).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.set_min_height(24.0);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = COL_GAP;
                                            let mut row_clicked = false;
                                            // [ ] checkbox column
                                            ui.allocate_ui_with_layout(egui::vec2(COL_TICK, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                                if ui.add_enabled(row.can_check(), egui::Checkbox::without_text(&mut on)).changed() {
                                                    state.overrides.insert(row.id.clone(), on);
                                                }
                                            });
                                            // Time column (fixed width, monospace)
                                            ui.allocate_ui_with_layout(egui::vec2(COL_TIME, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                                let mut time_rt = RichText::new(time_text(row.time)).size(11.5).monospace().color(if on { p.text } else { p.muted });
                                                if on {
                                                    time_rt = time_rt.strong();
                                                }
                                                if ui.add(egui::Label::new(time_rt).sense(egui::Sense::click())).clicked() {
                                                    row_clicked = true;
                                                }
                                            });
                                            // Sound column (8x8 diamond + Kick/Snare)
                                            ui.allocate_ui_with_layout(egui::vec2(COL_SOUND, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                let (dr, dresp) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::click());
                                                let dc = dr.center();
                                                let base = if row.kick { p.kick } else { p.clap };
                                                let dcol = if on { base } else { base.linear_multiply(0.5) };
                                                ui.painter().add(egui::Shape::convex_polygon(vec![dc + egui::vec2(0.0, -4.0), dc + egui::vec2(4.0, 0.0), dc + egui::vec2(0.0, 4.0), dc + egui::vec2(-4.0, 0.0)], dcol, egui::Stroke::NONE));
                                                let sound_rt = RichText::new(if row.kick { "Kick" } else { "Snare" }).size(12.0).family(crate::theme::semi_family()).color(if on { p.text } else { p.muted });
                                                if dresp.clicked() || ui.add(egui::Label::new(sound_rt).sense(egui::Sense::click())).clicked() {
                                                    row_clicked = true;
                                                }
                                            });
                                            // Confidence column (visual progress bar + right-aligned percentage)
                                            ui.allocate_ui_with_layout(egui::vec2(COL_CONF, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing.x = 8.0;
                                                let (bar_rect, bar_resp) = ui.allocate_exact_size(egui::vec2(120.0, 14.0), egui::Sense::click());
                                                let track = egui::Rect::from_center_size(bar_rect.center(), egui::vec2(120.0, 5.0));
                                                ui.painter().rect_filled(track, 2.5, p.border);
                                                let frac = confidence_fraction(row.strength);
                                                if frac > 0.0 {
                                                    let fill = egui::Rect::from_min_size(track.min, egui::vec2((track.width() * frac).max(2.0), track.height()));
                                                    ui.painter().rect_filled(fill, 2.5, if on { p.accent } else { p.disabled });
                                                }
                                                ui.allocate_ui_with_layout(egui::vec2(42.0, 22.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    let pct_rt = RichText::new(confidence_percent_text(row.strength)).size(11.5).monospace().color(if on { p.secondary } else { p.muted });
                                                    if bar_resp.clicked() || ui.add(egui::Label::new(pct_rt).sense(egui::Sense::click())).clicked() {
                                                        row_clicked = true;
                                                    }
                                                });
                                            });
                                            // Lands on column (remaining width)
                                            let lands_color = match row.lands {
                                                "flagged" => p.warning,
                                                "duplicate" | "noLane" => p.disabled,
                                                _ => p.secondary,
                                            };
                                            let lands_w = ui.available_width().max(60.0);
                                            ui.allocate_ui_with_layout(egui::vec2(lands_w, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                                if ui.add(egui::Label::new(RichText::new(lands_text(row.lands)).size(11.5).color(lands_color)).truncate().sense(egui::Sense::click())).clicked() {
                                                    row_clicked = true;
                                                }
                                            });
                                            if row_clicked {
                                                state.picked = Some(row.id.clone());
                                            }
                                        });
                                    });
                                }
                            });
                        }
                    }
                    });
                });
            });
        });
        let mut close_now = false;
        m.footer(|ui| {
            if view.listening {
                if crate::chrome::secondary_button(ui, "Stop", true).clicked() {
                    ask = Some("stop");
                }
            } else if crate::chrome::secondary_button(ui, "▶ Listen", ready && !app.is_busy()).on_hover_text("Plays from a second before the picked hit").clicked() {
                ask = Some("listen");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let apply_label = if checked_count > 0 { format!("Apply {checked_count} hits") } else { "Apply".into() };
                if crate::chrome::primary_button(ui, &apply_label, ready && checked_count > 0 && !app.is_busy()).clicked() {
                    ask = Some("apply");
                }
                if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });
    state.open = open;
    if !state.open {
        reset_vst3_session(state);
    }
    if vst3_scan_clicked {
        start_vst3_scan(app, state);
    }
    if let Some(enabled) = vst3_toggled {
        state.vst3.enabled = enabled;
        write_drum_vst3(&state.vst3);
        if enabled {
            if state.vst3_plugins.is_empty() {
                state.vst3_sync_after_scan = ready;
                start_vst3_scan(app, state);
            } else if ready {
                sync_detected_to_vst3(app, state, &rows);
            }
        } else {
            state.vst3_status.clear();
            state.vst3_sync_after_scan = false;
        }
    }
    if let Some(choice) = vst3_picked {
        match choice {
            Some(c) => {
                state.vst3.plugin_id = c.id;
                state.vst3.plugin_name = c.name;
                state.vst3.plugin_path = c.path;
            }
            None => {
                state.vst3.plugin_id.clear();
                state.vst3.plugin_name.clear();
                state.vst3.plugin_path.clear();
            }
        }
        write_drum_vst3(&state.vst3);
        if state.vst3.enabled && ready {
            sync_detected_to_vst3(app, state, &rows);
        }
    }
    // `reviewRequest`: one lane for both drums is refused and nothing is sent.
    if let Some(next) = new_options {
        if next.kick.is_some() && next.kick == next.snare {
            app.set_error(Some("Pick different lanes for kicks and snares.".into()));
        } else {
            let result = app.set_drum_options(next);
            report(app, result);
        }
    }
    let ids = ticked(&rows, &state.overrides);
    match ask {
        Some("listen") => {
            let from = listen_from(&rows, state.picked.as_deref());
            let result = app.listen_drum_detection(from, &ids);
            report(app, result);
        }
        Some("stop") => app.stop_drum_listen(),
        Some("apply") => {
            if let Some(review) = state.review {
                let result = app.apply_drum_detection(review, &ids);
                let ok = result.is_ok();
                report(app, result);
                if ok && state.vst3.enabled {
                    sync_detected_to_vst3(app, state, &rows);
                }
            }
        }
        _ => {}
    }
    if !state.open && view.listening {
        app.stop_drum_listen();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Recorded from the original (lib/drum.js) run in Node, 2026-11-30.
    fn cases() -> Value {
        serde_json::from_str(include_str!("cases/drum-detect.json")).unwrap()
    }

    fn leak(s: &str) -> &'static str {
        Box::leak(s.to_string().into_boxed_str())
    }

    fn rows(c: &Value) -> Vec<Row> {
        c["rows"].as_array().unwrap().iter().map(|r| Row { id: r["id"].as_str().unwrap().into(), kick: r["drum"] == "kick", time: r["time"].as_f64().unwrap(), strength: r["strength"].as_f64().unwrap(), lands: leak(r["lands"].as_str().unwrap()) }).collect()
    }

    fn overrides(v: &Value) -> HashMap<String, bool> {
        v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_bool().unwrap())).collect()
    }

    #[test]
    fn the_review_helpers_match_the_js() {
        let c = cases();
        let all = rows(&c);
        for x in c["lands"].as_array().unwrap() {
            assert_eq!(lands_text(x[0].as_str().unwrap()), x[1].as_str().unwrap());
        }
        for x in c["checks"].as_array().unwrap() {
            let o = overrides(&x[0]);
            let checked: Vec<bool> = all.iter().map(|r| is_checked(r, &o)).collect();
            let want: Vec<bool> = x[1].as_array().unwrap().iter().map(|b| b.as_bool().unwrap()).collect();
            assert_eq!(checked, want, "{x}");
            let ids: Vec<String> = x[2].as_array().unwrap().iter().map(|i| i.as_str().unwrap().to_string()).collect();
            assert_eq!(ticked(&all, &o), ids);
            assert_eq!(check_line(&all, &o), x[3].as_str().unwrap());
            assert_eq!(keep_ticks(&o, &all[..3]), overrides(&x[4]), "{x}");
        }
        for x in c["lines"].as_array().unwrap() {
            let picked: Vec<Row> = x[0].as_array().unwrap().iter().map(|id| all.iter().find(|r| r.id == id.as_str().unwrap()).unwrap().clone()).collect();
            assert_eq!(check_line(&picked, &HashMap::new()), x[1].as_str().unwrap());
        }
        for x in c["times"].as_array().unwrap() {
            assert_eq!(time_text(x[0].as_f64().unwrap()), x[1].as_str().unwrap());
        }
        for x in c["labels"].as_array().unwrap() {
            let l = &x[0];
            assert_eq!(lane_label(l["name"].as_str().unwrap(), l["number"].as_u64().map(|n| n as usize), l["hidden"].as_bool().unwrap_or(false)), x[1].as_str().unwrap());
        }
        for x in c["progress"].as_array().unwrap() {
            assert_eq!(progress_text(x[0].as_u64().unwrap() as usize, x[1].as_u64().unwrap() as usize), x[2].as_str().unwrap());
        }
        for x in c["listens"].as_array().unwrap() {
            assert_eq!(listen_from(&all, x[0].as_str()), x[1].as_f64().unwrap());
        }
        for x in c["strips"].as_array().unwrap() {
            let got = strip_marks(&all, &overrides(&x[1]), x[0].as_f64().unwrap());
            let want: Vec<(f64, bool, bool)> = x[2].as_array().unwrap().iter().map(|m| (m["x"].as_f64().unwrap(), m["drum"] == "kick", m["on"].as_bool().unwrap())).collect();
            assert_eq!(got, want, "{x}");
        }
    }

    #[test]
    fn confidence_helpers_clamp_and_format() {
        assert_eq!(confidence_fraction(0.21), 0.21_f32);
        assert_eq!(confidence_fraction(-0.5), 0.0);
        assert_eq!(confidence_fraction(1.8), 1.0);
        assert_eq!(confidence_fraction(f64::NAN), 0.0);
        assert_eq!(confidence_fraction(f64::INFINITY), 0.0);
        assert_eq!(confidence_percent_text(0.214), "21%");
        assert_eq!(confidence_percent_text(0.996), "100%");
        assert_eq!(confidence_percent_text(0.0), "0%");
        assert_eq!(confidence_percent_text(f64::NAN), "0%");
    }

    #[test]
    fn vst3_options_filter_instruments_and_sort_by_name() {
        let plugins = vec![
            Vst3PluginInfo { path: PathBuf::from("/p/reverb.vst3"), uid: "fx-1".into(), name: "Valhalla".into(), vendor: "Valhalla".into(), is_instrument: false, is_effect: true },
            Vst3PluginInfo { path: PathBuf::from("/p/sd3.vst3"), uid: "uid-sd3".into(), name: "Superior Drummer 3".into(), vendor: "Toontrack".into(), is_instrument: true, is_effect: false },
            Vst3PluginInfo { path: PathBuf::from("/p/addictive.vst3"), uid: "".into(), name: "addictive drums".into(), vendor: "".into(), is_instrument: true, is_effect: false },
            Vst3PluginInfo { path: PathBuf::from(""), uid: "".into(), name: "".into(), vendor: "".into(), is_instrument: true, is_effect: false },
        ];
        let opts = vst3_instrument_options(&plugins);
        assert_eq!(opts.len(), 2);
        assert_eq!(opts[0].name, "addictive drums");
        assert_eq!(opts[0].id, "/p/addictive.vst3");
        assert_eq!(vst3_choice_label(&opts[0]), "addictive drums");
        assert_eq!(opts[1].name, "Superior Drummer 3");
        assert_eq!(opts[1].id, "uid-sd3");
        assert_eq!(vst3_choice_label(&opts[1]), "Superior Drummer 3 · Toontrack");
        assert_eq!(vst3_scan_status(0), "No VST3 instruments found.");
        assert_eq!(vst3_scan_status(1), "Found 1 VST3 instrument.");
        assert_eq!(vst3_scan_status(2), "Found 2 VST3 instruments.");
        assert_eq!(vst3_routed_status(1), "Routed 1 drum hit to Drum Map (VST3).");
        assert_eq!(vst3_routed_status(4), "Routed 4 drum hits to Drum Map (VST3).");
    }

    #[test]
    fn detected_rows_build_deduped_sorted_drum_notes_and_payload() {
        let rows = vec![
            Row { id: "b".into(), kick: false, time: 2525.4, strength: 0.5, lands: "circle" },
            Row { id: "a".into(), kick: true, time: 1000.2, strength: 1.0, lands: "grid" },
            Row { id: "dup-same-ms".into(), kick: true, time: 1000.4, strength: 0.2, lands: "circle" },
            Row { id: "unchecked".into(), kick: false, time: 3000.0, strength: 0.9, lands: "flagged" },
            Row { id: "blocked".into(), kick: true, time: 4000.0, strength: 0.9, lands: "duplicate" },
        ];
        let notes = detected_rows_to_drum_notes(&rows, &HashMap::new());
        assert_eq!(notes, vec![
            DrumMidiNote { start_ms: 1000, pitch: 36, velocity: 127 },
            DrumMidiNote { start_ms: 2525, pitch: 38, velocity: 64 },
        ]);
        let cfg = DrumVst3Config { enabled: true, plugin_id: "uid-1".into(), plugin_name: "GGD".into(), plugin_path: "/vst/ggd.vst3".into() };
        let payload = sync_drum_track_payload(&cfg, &notes);
        assert_eq!(payload["kind"], "sync_drum_track");
        assert_eq!(payload["trackName"], DRUM_MAP_TRACK_NAME);
        assert_eq!(payload["pluginPath"], "/vst/ggd.vst3");
        assert_eq!(payload["pluginUid"], "uid-1");
        assert_eq!(payload["pluginName"], "GGD");
        assert_eq!(payload["notes"].as_array().unwrap().len(), 2);
        assert_eq!(payload["notes"][0]["endMs"], 1150);
    }

    #[test]
    fn drum_vst3_config_roundtrips_and_handles_missing_file() {
        let scratch = dawsu_test_support::Scratch::new("native-drum-vst3-cfg");
        let file = scratch.path("drum-vst3.json");
        assert_eq!(read_drum_vst3_at(&file), DrumVst3Config::default());
        let cfg = DrumVst3Config { enabled: true, plugin_id: "uid-k".into(), plugin_name: "Kit".into(), plugin_path: "/kit.vst3".into() };
        write_drum_vst3_at(&file, &cfg);
        assert_eq!(read_drum_vst3_at(&file), cfg);
        std::fs::write(&file, b"{not valid json").unwrap();
        assert_eq!(read_drum_vst3_at(&file), DrumVst3Config::default());
    }

    #[test]
    fn drum_detect_vst3_scan_runs_non_blocking_via_application() {
        let scratch = dawsu_test_support::Scratch::new("native-drum-detect-vst3-scan");
        let empty = scratch.path("vst3-empty");
        std::fs::create_dir_all(&empty).unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.set_drum_vst_search_dirs(vec![empty]);
        let mut state = DrumWindow::default();
        start_vst3_scan(&mut app, &mut state);
        assert!(state.vst3_scanning);
        assert_eq!(state.vst3_status, "Scanning VST3 instruments…");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut found_any = false;
        while state.vst3_scanning {
            app.poll();
            found_any = poll_vst3_scan(&mut app, &mut state);
            assert!(std::time::Instant::now() < deadline, "background scan should settle");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!found_any, "empty VST3 scan must return false so auto-sync does not run");
        assert_eq!(state.vst3_status, "No VST3 instruments found.");
        assert!(state.vst3_plugins.is_empty());

        // Closing while scanning must clear vst3_scanning so reopening cannot permanently wedge.
        state.vst3_loaded = true;
        state.vst3_scanning = true;
        state.vst3_sync_after_scan = true;
        state.vst3_status = "Scanning VST3 instruments…".into();
        reset_vst3_session(&mut state);
        assert!(!state.vst3_loaded);
        assert!(!state.vst3_scanning);
        assert!(!state.vst3_sync_after_scan);
        assert!(state.vst3_status.is_empty());
    }
}
