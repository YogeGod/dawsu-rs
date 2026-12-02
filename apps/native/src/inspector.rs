//! The Inspector (MAP.md W2-2): the selection (start, volume, sample set, additions, audition,
//! change volume, actions, rhythm gallery, slider body sounds), the difficulty's coverage and
//! actions, and the bookmarks. Every change goes through the same `Application` calls the Tauri
//! Inspector's actions make.

use crate::dock::Section;
use crate::timeline::Lanes;
use crate::transport::clock;
use dawsu_application::{
    Application, ExportSettings, SelectionVolumeScope, TimelineEdit,
    selection::SliderBodySelection,
    view::SceneSnapshot,
};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// What the Inspector asks `main.rs` to run or open (Tauri `InspectorDifficulty` buttons).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Generate,
    NewDifficulty,
    Copy,
    MergeSettings,
}

/// How the Selection's "Change volume" block applies its amount (Tauri `InspectorSelection`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VolumeChangeMode {
    #[default]
    Absolute,
    Relative,
}

impl VolumeChangeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Absolute => "Set all",
            Self::Relative => "Relative",
        }
    }

    /// Tauri `startingAmount`: Set all starts at 100%, Relative at 0%.
    pub fn starting_amount(self) -> i32 {
        match self {
            Self::Absolute => 100,
            Self::Relative => 0,
        }
    }

    /// Tauri `volumeLabel`: "Set to" for Set all, "Change by" for Relative.
    pub fn amount_label(self) -> &'static str {
        match self {
            Self::Absolute => "Set to",
            Self::Relative => "Change by",
        }
    }

    pub fn range(self) -> std::ops::RangeInclusive<i32> {
        match self {
            Self::Absolute => 0..=100,
            Self::Relative => -100..=100,
        }
    }

    pub fn clamp_amount(self, value: i32) -> i32 {
        let range = self.range();
        value.clamp(*range.start(), *range.end())
    }
}

/// Which hits/lanes the Selection's volume controls apply to (`SelectionVolumeScope`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VolumeScopeMode {
    #[default]
    SelectedHits,
    AllLanes,
    SelectedLanes,
}

impl VolumeScopeMode {
    pub const ALL: [Self; 3] = [Self::SelectedHits, Self::AllLanes, Self::SelectedLanes];

    pub fn from_backend(raw: &str) -> Self {
        match raw {
            "all" => Self::AllLanes,
            "selected" => Self::SelectedLanes,
            _ => Self::SelectedHits,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SelectedHits => "Selected hits",
            Self::AllLanes => "All lanes",
            Self::SelectedLanes => "Selected lanes",
        }
    }

    /// Tauri `volumeScopeHint`: the explanatory line under Change volume.
    pub fn hint(self, has_selected_lanes: bool) -> &'static str {
        match self {
            Self::SelectedHits => "Changes only the selected hits.",
            Self::AllLanes => "Changes all sounds at the selected times.",
            Self::SelectedLanes if has_selected_lanes => "Changes selected lanes at the selected times.",
            Self::SelectedLanes => "Select lanes to change their volume.",
        }
    }
}

/// State for the Selection's "Change volume" block.
struct ChangeVolumeState {
    mode: VolumeChangeMode,
    amount: i32,
}

impl Default for ChangeVolumeState {
    fn default() -> Self {
        Self { mode: VolumeChangeMode::Absolute, amount: VolumeChangeMode::Absolute.starting_amount() }
    }
}

/// Draft fields for the Slider body sounds form, re-seeded only when the difficulty or body changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SliderBodyDraft {
    pub set: Option<SampleSet>,
    pub whistle: bool,
    pub whistle_set: Option<SampleSet>,
    pub volume: i32,
}

impl SliderBodyDraft {
    pub fn from_selection(body: &SliderBodySelection) -> Self {
        Self {
            set: body.set.and_then(sample_set_from_str),
            whistle: body.whistle,
            whistle_set: sample_set_from_str(body.whistle_set),
            volume: body.volume,
        }
    }
}

/// Parses `"normal"`, `"soft"`, `"drum"` to `SampleSet` (returns `None` for `"auto"` or empty).
pub fn sample_set_from_str(name: &str) -> Option<SampleSet> {
    match name {
        "normal" => Some(SampleSet::Normal),
        "soft" => Some(SampleSet::Soft),
        "drum" => Some(SampleSet::Drum),
        _ => None,
    }
}

pub fn sample_set_label(set: Option<SampleSet>) -> &'static str {
    match set {
        Some(SampleSet::Normal) => "Normal",
        Some(SampleSet::Soft) => "Soft",
        Some(SampleSet::Drum) => "Drum",
        None => "Current sample",
    }
}

pub fn whistle_set_label(set: Option<SampleSet>) -> &'static str {
    match set {
        Some(SampleSet::Normal) => "Normal",
        Some(SampleSet::Soft) => "Soft",
        Some(SampleSet::Drum) => "Drum",
        None => "Auto",
    }
}

/// Tauri `parseClock`: reads an osu! editor timestamp (`01:45.263` or `01:45:263`) or plain milliseconds.
pub fn parse_clock(text: &str) -> Option<f64> {
    let value = text.trim();
    if value.is_empty() {
        return None;
    }
    let head = value.split(char::is_whitespace).next().unwrap_or("");
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some((minutes, rest)) = head.split_once(':') {
        let (seconds, mark, part) = match rest.find(['.', ':']) {
            Some(at) => (&rest[..at], Some(rest.as_bytes()[at]), Some(&rest[at + 1..])),
            None => (rest, None, None),
        };
        let ok_part = part.is_none_or(|m| digits(m) && m.len() <= 3);
        if !digits(minutes) || !digits(seconds) || seconds.len() > 2 || !ok_part {
            return None;
        }
        let minutes: f64 = minutes.parse().ok()?;
        let seconds: f64 = seconds.parse().ok()?;
        let millis = match (mark, part) {
            (Some(b'.'), Some(p)) => format!("{p:0<3}").parse::<f64>().ok()?,
            (Some(b':'), Some(p)) => p.parse::<f64>().ok()?,
            _ => 0.0,
        };
        let ms = minutes * 60_000.0 + seconds * 1_000.0 + millis;
        return ms.is_finite().then_some(ms);
    }
    let (whole, fraction) = value.split_once('.').map_or((value, None), |(w, f)| (w, Some(f)));
    if !digits(whole) || fraction.is_some_and(|f| !digits(f)) {
        return None;
    }
    value.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Tauri `moveStart`: returns `Some(ms)` only when `typed` parses and differs from the shown clock.
pub fn parse_move_start(typed: &str, current_start_ms: f64) -> Option<f64> {
    if typed.trim() == clock(current_start_ms) {
        return None;
    }
    parse_clock(typed)
}

/// One bookmark row (`bookmarkRows` in Tauri `lib/inspector.js`).
#[derive(Clone, Debug, PartialEq)]
pub struct BookmarkRow {
    pub time: f64,
    pub label: String,
    pub clock: String,
    pub current: bool,
}

/// Builds the Bookmarks list rows with their formatted clock and active selection flag.
pub fn bookmark_rows(marks: &[(f64, Option<String>)], picked: Option<f64>) -> Vec<BookmarkRow> {
    marks
        .iter()
        .map(|(time, label)| BookmarkRow {
            time: *time,
            label: label.clone().unwrap_or_default(),
            clock: clock(*time),
            current: picked == Some(*time),
        })
        .collect()
}

/// Keeps the picked bookmark only while the same difficulty is open and the bookmark still exists.
pub fn resolve_bookmark_pick(current_path: Option<&Path>, pick: Option<&(PathBuf, f64)>, marks: &[(f64, Option<String>)]) -> Option<f64> {
    let (pick_path, pick_time) = pick?;
    if current_path != Some(pick_path.as_path()) {
        return None;
    }
    marks.iter().any(|(time, _)| *time == *pick_time).then_some(*pick_time)
}

/// Moves `priorities[index]` up (`-1`) or down (`+1`) in place; returns the new index if moved.
pub fn move_priority(priorities: &mut [String], index: usize, delta: isize) -> Option<usize> {
    let target = index.checked_add_signed(delta)?;
    if index >= priorities.len() || target >= priorities.len() || target == index {
        return None;
    }
    priorities.swap(index, target);
    Some(target)
}

struct BookmarkModal {
    path: PathBuf,
    time: f64,
    editing: bool,
    label: String,
    focus_needed: bool,
}

struct NewDifficultyModal {
    path: PathBuf,
    name: String,
    focus_needed: bool,
}

struct MergeSettingsModal {
    map: PathBuf,
    value: ExportSettings,
    priority_index: usize,
    status: String,
    status_is_error: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SliderKey {
    count: usize,
    start_bits: u64,
    range: (i32, i32),
}

/// What the Inspector holds between frames: drafts, bookmark selection, and its own dialogs.
#[derive(Default)]
pub struct Inspector {
    start: Option<String>,
    start_key: Option<(Option<PathBuf>, u64)>,
    /// Live drag value for the Selection volume slider, discarded if selection changes externally.
    slider_draft: Option<i32>,
    slider_key: Option<SliderKey>,
    change_volume: ChangeVolumeState,
    slider_body_key: Option<(Option<PathBuf>, SliderBodySelection)>,
    slider_body: Option<SliderBodyDraft>,
    /// Selected bookmark `(difficulty path, time ms)` for Go to, Rename…, and Remove.
    bookmark_pick: Option<(PathBuf, f64)>,
    bookmark_modal: Option<BookmarkModal>,
    new_diff_modal: Option<NewDifficultyModal>,
    merge_modal: Option<MergeSettingsModal>,
    /// A custom lane colour was dragged: the layout is saved once the pointer is released.
    colour_unsaved: bool,
    /// The Coverage review's filter, which N and Shift+N step through too.
    pub coverage_filter: crate::coverage::Filter,
    /// The History position last scrolled into view.
    history_seen: Option<usize>,
    /// The sections' order and the floating ones.
    dock: crate::dock::Dock,
    /// The objects' times and the timeline's start and width (ms), for the problem strip.
    pub objects: Vec<f64>,
    /// Whether Drums mode is on: the Volume row then also gives the drum VST3's MIDI velocity.
    pub drums: bool,
    pub view: (f64, f64),
}

impl Inspector {
    /// True while one of the Inspector's own modals (Bookmark, New difficulty, Merge settings) is open.
    pub fn modal(&self) -> bool {
        self.bookmark_modal.is_some() || self.new_diff_modal.is_some() || self.merge_modal.is_some()
    }

    /// Opens the "New difficulty" modal (Tauri `openNewDifficulty`), matching `Map > New hitsound difficulty…`.
    pub fn open_new_difficulty(&mut self, app: &Application) {
        if app.is_busy() {
            return;
        }
        let Some(path) = app.document().map(|d| d.path.clone()) else { return };
        self.new_diff_modal = Some(NewDifficultyModal { path, name: String::new(), focus_needed: true });
    }

    /// Opens the "Merge settings" modal (Tauri `openMergeSettings`), seeded from the open difficulty's settings.
    pub fn open_merge_settings(&mut self, app: &Application) {
        if app.is_busy() {
            return;
        }
        let Some(doc) = app.document() else { return };
        let value = doc.export_settings().cloned().unwrap_or_default();
        self.merge_modal = Some(MergeSettingsModal {
            map: doc.path.clone(),
            value,
            priority_index: 0,
            status: String::new(),
            status_is_error: false,
        });
    }

    fn open_bookmark_modal(&mut self, path: PathBuf, time: f64, editing: bool, label: String) {
        self.bookmark_modal = Some(BookmarkModal { path, time, editing, label, focus_needed: true });
    }

    /// Draws the Inspector's own modals (Add/Rename bookmark, New difficulty, Merge settings).
    pub fn dialogs(&mut self, ctx: &egui::Context, app: &mut Application) {
        self.show_bookmark_modal(ctx, app);
        self.show_new_difficulty_modal(ctx, app);
        self.show_merge_settings_modal(ctx, app);
    }

    fn show_bookmark_modal(&mut self, ctx: &egui::Context, app: &mut Application) {
        if let Some(modal) = self.bookmark_modal.as_ref()
            && app.document().map(|d| &d.path) != Some(&modal.path)
        {
            self.bookmark_modal = None;
        }
        let Some(mut modal) = self.bookmark_modal.take() else { return };
        let title = if modal.editing { "Rename bookmark" } else { "Add bookmark" };
        let action_label = if modal.editing { "Rename" } else { "Add" };
        let busy = app.is_busy() || app.is_stroke_open();
        let mut open = true;
        let (mut submit, mut cancel) = (false, false);
        let spec = crate::chrome::ModalSpec::new("inspector-bookmark", title, 380.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.label(RichText::new(clock(modal.time)).monospace().color(crate::theme::palette().secondary));
                ui.horizontal(|ui| {
                    ui.label("Label");
                    let resp = ui.add(egui::TextEdit::singleline(&mut modal.label).desired_width(ui.available_width()).hint_text("Optional bookmark label"));
                    if modal.focus_needed {
                        resp.request_focus();
                        modal.focus_needed = false;
                    }
                    if !busy && resp.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                        submit = true;
                    }
                });
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::primary_button(ui, action_label, !busy).clicked() {
                        submit = true;
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if submit {
            if app.document().is_some_and(|d| d.path == modal.path) {
                let result = if modal.editing {
                    app.rename_bookmark(modal.time, modal.label)
                } else {
                    app.add_bookmark_at(modal.time, Some(modal.label))
                };
                match result {
                    Ok(()) => {
                        let picked = app
                            .document()
                            .and_then(|d| {
                                d.bookmarks()
                                    .iter()
                                    .min_by(|a, b| (a.time.ms() - modal.time).abs().total_cmp(&(b.time.ms() - modal.time).abs()))
                                    .map(|b| b.time.ms())
                            })
                            .unwrap_or(modal.time);
                        self.bookmark_pick = Some((modal.path, picked));
                    }
                    Err(error) => app.set_error(Some(error)),
                }
            }
        } else if open && !cancel {
            self.bookmark_modal = Some(modal);
        }
    }

    fn show_new_difficulty_modal(&mut self, ctx: &egui::Context, app: &mut Application) {
        if let Some(modal) = self.new_diff_modal.as_ref()
            && app.document().map(|d| &d.path) != Some(&modal.path)
        {
            self.new_diff_modal = None;
        }
        let Some(mut modal) = self.new_diff_modal.take() else { return };
        let busy = app.is_busy();
        let can_submit = !busy && !modal.name.trim().is_empty();
        let mut open = true;
        let (mut submit, mut cancel) = (false, false);
        let spec = crate::chrome::ModalSpec::new("inspector-new-diff", "New difficulty", 380.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    let resp = ui.add(egui::TextEdit::singleline(&mut modal.name).desired_width(ui.available_width()).hint_text("Difficulty name"));
                    if modal.focus_needed {
                        resp.request_focus();
                        modal.focus_needed = false;
                    }
                    if can_submit && resp.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                        submit = true;
                    }
                });
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::primary_button(ui, "Review output", can_submit).clicked() {
                        submit = true;
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if submit {
            let trimmed = modal.name.trim().to_string();
            if !trimmed.is_empty() && app.document().is_some_and(|d| d.path == modal.path) {
                app.new_diff(trimmed);
            }
        } else if open && !cancel {
            self.new_diff_modal = Some(modal);
        }
    }

    fn show_merge_settings_modal(&mut self, ctx: &egui::Context, app: &mut Application) {
        if app.document().is_none() {
            self.merge_modal = None;
        }
        let Some(mut modal) = self.merge_modal.take() else { return };
        let busy = app.is_busy();
        let p = crate::theme::palette();
        let mut open = true;
        let (mut apply, mut cancel, mut load, mut save) = (false, false, false, false);
        let spec = crate::chrome::ModalSpec::new("inspector-merge-settings", "Merge settings", 480.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                if crate::chrome::switch_row(ui, &mut modal.value.pair_samples, "Pair samples by hitsound role", !busy).changed() {
                    modal.priority_index = 0;
                }
                ui.label(RichText::new("Priority chooses the output sample slot. A merge rule can override the priority for its combination.").size(12.0).color(p.secondary));
                let len = modal.value.priorities.len();
                if len > 0 {
                    modal.priority_index = modal.priority_index.min(len - 1);
                }
                ui.horizontal(|ui| {
                    let selected_text = modal.value.priorities.get(modal.priority_index).map_or_else(String::new, |slot| format!("{}. {slot}", modal.priority_index + 1));
                    egui::ComboBox::from_id_salt("merge-slot-priority").width(220.0).selected_text(selected_text).show_ui(ui, |ui| {
                        for (i, slot) in modal.value.priorities.iter().enumerate() {
                            ui.selectable_value(&mut modal.priority_index, i, format!("{}. {slot}", i + 1));
                        }
                    });
                    let can_up = !busy && modal.priority_index > 0;
                    let can_down = !busy && modal.priority_index + 1 < len;
                    if button(ui, can_up, "Move up").clicked()
                        && let Some(next) = move_priority(&mut modal.value.priorities, modal.priority_index, -1)
                    {
                        modal.priority_index = next;
                    }
                    if button(ui, can_down, "Move down").clicked()
                        && let Some(next) = move_priority(&mut modal.value.priorities, modal.priority_index, 1)
                    {
                        modal.priority_index = next;
                    }
                });
                if !modal.status.is_empty() {
                    let color = if modal.status_is_error { p.error } else { p.secondary };
                    ui.label(RichText::new(&modal.status).size(12.0).color(color));
                }
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::primary_button(ui, "Apply", !busy).clicked() {
                        apply = true;
                    }
                    if crate::chrome::secondary_button(ui, "Save preset…", !busy).clicked() {
                        save = true;
                    }
                    if crate::chrome::secondary_button(ui, "Load preset…", !busy).clicked() {
                        load = true;
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if load {
            match pick_merge_preset_file() {
                Ok(Some(loaded)) => {
                    let rules = loaded.rules.len();
                    modal.value = loaded;
                    modal.priority_index = 0;
                    modal.status = format!("Loaded {rules} combination rules.");
                    modal.status_is_error = false;
                }
                Ok(None) => {}
                Err(error) => {
                    modal.status = error;
                    modal.status_is_error = true;
                }
            }
        }
        if save {
            match save_merge_preset_file(&modal.value) {
                Ok(true) => {
                    modal.status = "Preset saved.".into();
                    modal.status_is_error = false;
                }
                Ok(false) => {}
                Err(error) => {
                    modal.status = error;
                    modal.status_is_error = true;
                }
            }
        }
        if apply {
            if !app.document().is_some_and(|d| d.path == modal.map) {
                app.set_error(Some("The open difficulty changed. Reopen Merge settings to try again.".into()));
            } else if let Err(error) = app.set_export_settings(modal.value) {
                app.set_error(Some(error));
            }
        } else if open && !cancel {
            self.merge_modal = Some(modal);
        }
    }
}

fn pick_merge_preset_file() -> Result<Option<ExportSettings>, String> {
    rfd::FileDialog::new()
        .set_title("Load merge preset")
        .add_filter("Merge preset", &["json"])
        .pick_file()
        .map(|path| ExportSettings::read_file(&path))
        .transpose()
}

fn save_merge_preset_file(value: &ExportSettings) -> Result<bool, String> {
    use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome};
    let bytes = value.checked_bytes()?;
    let Some(mut path) = rfd::FileDialog::new()
        .set_title("Save merge preset")
        .add_filter("Merge preset", &["json"])
        .set_file_name("hitsound-merge.json")
        .save_file()
    else {
        return Ok(false);
    };
    if path.extension().is_none() {
        path.set_extension("json");
    }
    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) {
        return Err("Choose a .json file for the merge preset.".into());
    }
    match std::fs::read(&path) {
        Ok(expected) => {
            let backups = BackupPolicy::new(dawsu_application::data_folder().join("backups"), 5);
            match safe_write::replace(&path, &expected, &bytes, &backups).map_err(|error| error.to_string())? {
                WriteOutcome::Saved { .. } => {}
                WriteOutcome::ChangedOnDisk => return Err("The preset file changed while saving. Choose a new file or try again.".into()),
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            safe_write::create(&path, &bytes).map_err(|error| error.to_string())?;
        }
        Err(error) => return Err(error.to_string()),
    }
    Ok(true)
}

/// The lane colour picker (Tauri's swatches): the palette, a custom colour and Clear colour. A custom
/// colour applies live and is saved later (`unsaved`); true once a swatch or Clear is picked.
pub fn swatches(ui: &mut egui::Ui, app: &mut Application, colour_key: &str, colour: Option<&str>, unsaved: &mut bool) -> bool {
    let shown = colour.map_or_else(crate::colour::lane_grey, str::to_string);
    let mut done = false;
    egui::Grid::new(("lane-swatches", colour_key)).spacing(egui::vec2(2.0, 2.0)).min_col_width(14.0).show(ui, |ui| {
        for (i, hex) in crate::colour::palette().into_iter().enumerate() {
            let (cell, response) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::click());
            ui.painter().rect_filled(cell, 2.0, crate::colour::colour32(&hex, 255));
            if colour == Some(hex.as_str()) {
                ui.painter().rect_stroke(cell, 2.0, egui::Stroke::new(1.5, egui::Color32::WHITE), egui::StrokeKind::Inside);
            }
            if response.on_hover_text(&hex).clicked() {
                set_lane_colour(app, colour_key, Some(hex), true);
                *unsaved = false;
                done = true;
            }
            if i % 18 == 17 {
                ui.end_row();
            }
        }
    });
    ui.horizontal(|ui| {
        let mut rgb = crate::colour::colour32(&shown, 255);
        if ui.color_edit_button_srgba(&mut rgb).changed() {
            set_lane_colour(app, colour_key, Some(format!("#{:02x}{:02x}{:02x}", rgb.r(), rgb.g(), rgb.b())), false);
            *unsaved = true;
        }
        ui.label("Custom colour");
    });
    if colour.is_some() && ui.button("Clear colour").clicked() {
        set_lane_colour(app, colour_key, None, true);
        *unsaved = false;
        done = true;
    }
    done
}

/// Gives the lane with layout key `colour_key` a colour (or none) and, with `persist`, saves the
/// layout with the session, as the Tauri lane colour dialog does (`set_lane_layout`, `save_session`).
pub fn set_lane_colour(app: &mut Application, colour_key: &str, colour: Option<String>, persist: bool) {
    if colour_key.is_empty() {
        return;
    }
    let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
    match colour {
        Some(colour) => layout.lane_colours.insert(colour_key.to_string(), colour),
        None => layout.lane_colours.remove(colour_key),
    };
    if let Err(error) = app.set_lane_layout(layout).and_then(|()| if persist { app.save_session() } else { Ok(()) }) {
        app.set_error(Some(error));
    }
}

/// The volume range of the selected hits ("60–80%", or "80%" when they agree), from the lanes.
pub fn selected_volume_range(lanes: &Lanes) -> Option<(i32, i32)> {
    let volumes = lanes.rows.iter().flat_map(|row| row.volumes.iter().zip(&row.selected).filter(|(_, s)| **s).filter_map(|(v, _)| *v));
    volumes.fold(None, |range, v| Some(range.map_or((v, v), |(lo, hi): (i32, i32)| (lo.min(v), hi.max(v)))))
}

/// The selected lanes' names ("Clap (Soft)", "Normal (Soft) +1"), as the Tauri summary shows them.
pub fn selected_sounds(lanes: &Lanes) -> String {
    let names: Vec<String> = lanes
        .rows
        .iter()
        .filter(|row| row.selected.iter().any(|s| *s))
        // Drum rows have no set: the drum's name alone.
        .map(|row| match row.set.split(" · ").next().unwrap_or(&row.set) {
            "" => row.name.clone(),
            set => format!("{} ({set})", row.name),
        })
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first, rest @ ..] => format!("{first} +{}", rest.len()),
    }
}

/// Resolves the scene rows currently selected (or active) into `SampleIdentity` slots for
/// `SelectionVolumeScope::SelectedLanes`.
fn selected_lane_identities(app: &Application, lanes: &Lanes) -> BTreeSet<SampleIdentity> {
    let Some(doc) = app.document() else { return BTreeSet::new() };
    let hits = doc.composer.hitsounds();
    let rows = crate::timeline::volume_rows(lanes, app.active_lane());
    rows.into_iter()
        .filter_map(|row| doc.composer.lanes.get(row))
        .map(|lane| hits.lane_slot(lane).unwrap_or(lane).clone())
        .collect()
}

fn apply_volume_scope(app: &mut Application, lanes: &Lanes, mode: VolumeScopeMode) {
    let scope = match mode {
        VolumeScopeMode::SelectedHits => SelectionVolumeScope::SelectedHits,
        VolumeScopeMode::AllLanes => SelectionVolumeScope::AllLanes,
        VolumeScopeMode::SelectedLanes => SelectionVolumeScope::SelectedLanes(selected_lane_identities(app, lanes)),
    };
    if let Err(error) = app.set_selection_volume_scope(scope) {
        app.set_error(Some(error));
    }
}

fn commit_volume_slider(app: &mut Application, lanes: &Lanes, scope: VolumeScopeMode, lo: i32, hi: i32, target: i32) {
    if scope == VolumeScopeMode::SelectedLanes {
        apply_volume_scope(app, lanes, scope);
    }
    if lo != hi {
        let delta = target - volume_slider_value(lo, hi);
        if delta != 0 {
            app.selection_volume(delta, true);
        }
    } else {
        app.selection_volume(target, false);
    }
}

/// The Inspector's sections; in Keysounds mode the Keysounds section takes Selection's place.
pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, lanes: &Lanes, state: &mut Inspector, keys: bool) -> Option<Ask> {
    if state.colour_unsaved && !ui.input(|i| i.pointer.any_down()) {
        state.colour_unsaved = false;
        if let Err(error) = app.save_session() {
            app.set_error(Some(error));
        }
    }
    let Some(scene) = scene else {
        ui.label(RichText::new("Open a difficulty to start").weak());
        return None;
    };
    let path = app.document().map(|d| d.path.clone());
    // Previous / Next bookmark steps name the landed bookmark once; keep the row highlight in sync.
    if let (Some(step_time), Some(doc_path)) = (app.take_bookmark_step(), path.clone()) {
        state.bookmark_pick = Some((doc_path, step_time));
    }

    // The sections in the mapper's order, each with its grip; floating ones in their own windows
    // (Tauri `inspectorDock.js`).
    let mut asked = None;
    state.dock.begin_frame();
    for which in state.dock.docked() {
        let top = ui.cursor().top();
        asked = asked.or(section(ui, app, scene, lanes, state, keys, &path, which));
        let bottom = ui.cursor().top();
        if bottom > top {
            state.dock.grip(ui, which, top, bottom);
        }
    }
    state.dock.follow(ui);
    for (which, at) in state.dock.floating() {
        egui::Window::new(which.title())
            .id(ui.scope_id().with(("floating-section", which.id())))
            .default_pos(at)
            .collapsible(false)
            .title_bar(false)
            .resizable(false)
            .default_width(260.0)
            .show(ui.ctx(), |ui| {
                if ui.small_button("Dock").on_hover_text("Put this section back in the Inspector").clicked() {
                    state.dock.dock_back(which);
                }
                asked = asked.or(section(ui, app, scene, lanes, state, keys, &path, which));
            });
    }
    asked
}

/// A section as Tauri's Inspector draws it (`.insp-head`): a 28 px head with the chevron and the
/// title in 12 px (the dock grip sits before it), then the body while open.
pub fn collapsing(ui: &mut egui::Ui, title: &str, default_open: bool, add: impl FnOnce(&mut egui::Ui)) {
    collapsing_with_plus(ui, title, default_open, None, add);
}

/// Same as `collapsing`, with an optional trailing `+` icon button on the right of the header
/// (used by Bookmarks for "Add bookmark at the playhead"). Returns true when `+` is clicked.
fn collapsing_with_plus(
    ui: &mut egui::Ui,
    title: &str,
    default_open: bool,
    plus: Option<(bool, &str)>,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    let p = crate::theme::palette();
    let id = ui.make_persistent_id(("inspector-section", title));
    let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(id, default_open));
    let (full_rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
    let toggle_rect = if plus.is_some() {
        egui::Rect::from_min_max(full_rect.min, egui::pos2((full_rect.right() - 26.0).max(full_rect.left()), full_rect.bottom()))
    } else {
        full_rect
    };
    let response = ui.interact(toggle_rect, id.with("toggle"), egui::Sense::click());
    if let Some(t) = crate::chrome::icon(ui.ctx(), if open { "ChevronDown" } else { "ChevronRight" }) {
        let r = egui::Rect::from_center_size(egui::pos2(full_rect.left() + 22.0, full_rect.center().y), egui::vec2(12.0, 12.0));
        ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), p.secondary);
    }
    ui.painter().text(egui::pos2(full_rect.left() + 34.0, full_rect.center().y), egui::Align2::LEFT_CENTER, title, crate::theme::semibold(12.0), p.text);
    if response.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_persisted(id, open));
    }
    let mut plus_clicked = false;
    if let Some((enabled, tooltip)) = plus {
        let btn_rect = egui::Rect::from_center_size(egui::pos2(full_rect.right() - 13.0, full_rect.center().y), egui::vec2(22.0, 22.0));
        let btn_resp = ui.interact(btn_rect, id.with("plus"), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
        if enabled && btn_resp.hovered() {
            ui.painter().rect_filled(btn_rect, 4.0, p.hover);
        }
        let tint = if enabled { p.text } else { p.disabled };
        if let Some(t) = crate::chrome::icon(ui.ctx(), "Plus") {
            let icon_rect = egui::Rect::from_center_size(btn_rect.center(), egui::vec2(12.0, 12.0));
            ui.painter().image(t.id(), icon_rect, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), tint);
        } else {
            ui.painter().text(btn_rect.center(), egui::Align2::CENTER_CENTER, "+", crate::theme::semibold(13.0), tint);
        }
        if btn_resp.on_hover_text(tooltip).clicked() && enabled {
            plus_clicked = true;
        }
    }
    // The body flush with the head, as Tauri's rows and buttons are; text lines take `summary`'s inset.
    if open {
        add(ui);
    }
    // Tauri's rule between sections.
    ui.add_space(5.0);
    let (line, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(line, 0.0, p.border);
    ui.add_space(2.0);
    plus_clicked
}

/// Draws the matching `⠿` grip icon at the left of a fixed Inspector section header (`Map preview`,
/// `Keysounds`) so every section aligns with the docked sections' drag grips (`dock.rs`).
pub fn static_grip(ui: &egui::Ui, top: f32) {
    let grip = egui::Rect::from_min_size(egui::pos2(ui.max_rect().left(), top + 5.0), egui::vec2(14.0, 18.0));
    ui.painter().text(grip.center(), egui::Align2::CENTER_CENTER, "⠿", egui::FontId::proportional(12.0), ui.visuals().weak_text_color());
}

/// A line of Inspector text (Tauri `.insp-summary`): inset 12 px from the rows' edge.
pub fn summary(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 0, top: 0, bottom: 0 }).show(ui, |ui| ui.label(text));
}

/// One of Tauri's Inspector rows (`.insp-row`): the chrome colour, 4 px corners, a 12 px label at
/// the left and the control at the right.
pub fn field_row(ui: &mut egui::Ui, label: &str, height: f32, control: impl FnOnce(&mut egui::Ui)) {
    let p = crate::theme::palette();
    egui::Frame::new().fill(p.chrome).corner_radius(4).inner_margin(egui::Margin::symmetric(12, 0)).show(ui, |ui| {
        ui.set_height(height);
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new(label).size(12.0).color(p.secondary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
        });
    });
}

/// A 26 px Inspector button (Tauri's control-coloured buttons).
pub fn button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).size(12.0)).fill(crate::theme::palette().control).corner_radius(4).min_size(egui::vec2(0.0, 26.0)))
}

/// One Inspector section.
#[expect(clippy::too_many_arguments, reason = "the Inspector's state, each owned elsewhere")]
fn section(ui: &mut egui::Ui, app: &mut Application, scene: &SceneSnapshot, lanes: &Lanes, state: &mut Inspector, keys: bool, path: &Option<std::path::PathBuf>, which: Section) -> Option<Ask> {
    let mut asked = None;
    let busy = app.is_busy() || app.is_stroke_open();
    match which {
    Section::Selection => if !keys {
    collapsing(ui, "Selection", true, |ui| {
        let p = crate::theme::palette();
        let selection = scene.selection.as_ref().filter(|s| s.count > 0);
        if let Some(selection) = selection {
            let sounds = selected_sounds(lanes);
            let plural = if selection.count == 1 { "" } else { "s" };
            summary(ui, format!("{} hit{plural} selected{}", selection.count, if sounds.is_empty() { String::new() } else { format!(" · {sounds}") }));

            // Start: type a time and click Move or press Enter (Tauri `moveStart`).
            let start_key = (path.clone(), selection.start.to_bits());
            if state.start_key.as_ref() != Some(&start_key) {
                state.start_key = Some(start_key);
                state.start = Some(clock(selection.start));
            }
            ui.horizontal(|ui| {
                let start_lbl = ui.label(RichText::new("Start").size(12.0).color(p.secondary));
                let text = state.start.get_or_insert_with(|| clock(selection.start));
                let edit = ui
                    .add_enabled(!busy, egui::TextEdit::singleline(text).desired_width(88.0).font(egui::TextStyle::Monospace).hint_text("00:00.000"))
                    .labelled_by(start_lbl.id)
                    .on_hover_text("Start, as 01:45.263 or in milliseconds");
                let enter = !busy && edit.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                let escape = edit.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                let move_clicked = button(ui, !busy, "Move").clicked();
                if enter || move_clicked {
                    if let (Some(ms), Some(doc_path)) = (parse_move_start(text, selection.start), path.clone()) {
                        app.apply_timeline_edit(&doc_path, TimelineEdit::MoveSelectionStart(ms));
                    }
                    state.start = Some(clock(selection.start));
                    state.start_key = None;
                } else if escape {
                    state.start = Some(clock(selection.start));
                }
            });

            let scope_mode = VolumeScopeMode::from_backend(app.selection_volume_scope_str());

            // Volume: readout, live slider (5–100%) and Audition button.
            if let Some((lo, hi)) = selected_volume_range(lanes) {
                let key = SliderKey { count: selection.count, start_bits: selection.start.to_bits(), range: (lo, hi) };
                if state.slider_key != Some(key) {
                    state.slider_key = Some(key);
                    state.slider_draft = None;
                }
                let shown = if lo == hi { format!("{lo}%") } else { format!("{lo}–{hi}%") };
                let slider_val = state.slider_draft.unwrap_or_else(|| volume_slider_value(lo, hi));
                field_row(ui, "Volume", 28.0, |ui| {
                    if state.drums {
                        let velocity = osu_volume_to_midi_velocity(slider_val);
                        ui.monospace(format!("{shown} · Vel {velocity} ({})", velocity_tier(velocity)));
                    } else {
                        ui.monospace(shown);
                    }
                });
                ui.horizontal(|ui| {
                    let mut volume = slider_val;
                    let slider = ui.add_enabled(!busy, egui::Slider::new(&mut volume, 5..=100).suffix("%"));
                    if slider.dragged() {
                        state.slider_draft = Some(volume);
                    }
                    if slider.drag_stopped() {
                        let target = state.slider_draft.take().unwrap_or(volume);
                        commit_volume_slider(app, lanes, scope_mode, lo, hi, target);
                    } else if slider.changed() && !slider.dragged() {
                        state.slider_draft = None;
                        commit_volume_slider(app, lanes, scope_mode, lo, hi, volume);
                    }
                    if button(ui, !busy, "▶").on_hover_text("Audition selected hits").clicked() {
                        app.audition_selection();
                    }
                });
            }

            // Sample set and additions, lit when every selected hit has them.
            ui.horizontal(|ui| {
                for (pill, set) in sample_set_pills(selection.sample_set, selection.has_custom_file).into_iter().zip([SampleSet::Soft, SampleSet::Normal, SampleSet::Drum]) {
                    let text = if pill.mixed { format!("{}*", pill.label) } else { pill.label.to_string() };
                    if ui.add_enabled(!busy && !pill.disabled, egui::Button::selectable(pill.active, text)).on_hover_text(&pill.title).on_disabled_hover_text(&pill.title).clicked() {
                        app.set_selection_sample_set(set);
                    }
                }
            });
            if let Some(additions) = &selection.additions {
                ui.horizontal(|ui| {
                    for (label, title, state_str, sound) in [
                        ("W", "Whistle", additions.whistle, Hitsound::Whistle),
                        ("F", "Finish", additions.finish, Hitsound::Finish),
                        ("C", "Clap", additions.clap, Hitsound::Clap),
                    ] {
                        let text = if state_str == "mixed" { format!("{label}*") } else { label.to_string() };
                        if ui.add_enabled(!busy, egui::Button::selectable(state_str == "on", text)).on_hover_text(title).clicked() {
                            app.toggle_selection_addition(sound);
                        }
                    }
                });
            }
            summary(ui, RichText::new(format!("On object: {}", selection.object)).size(12.0).color(p.secondary));

            // Change volume block (Tauri `InspectorSelection.svelte`): mode, amount, scope, Apply/−5/+5, hint.
            ui.add_space(4.0);
            summary(ui, RichText::new("Change volume").size(12.0).family(crate::theme::semi_family()).color(p.secondary));
            let mut mode = state.change_volume.mode;
            field_row(ui, "Change", 28.0, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    egui::ComboBox::from_id_salt("insp-volume-mode").width(106.0).selected_text(mode.label()).show_ui(ui, |ui| {
                        ui.selectable_value(&mut mode, VolumeChangeMode::Absolute, VolumeChangeMode::Absolute.label());
                        ui.selectable_value(&mut mode, VolumeChangeMode::Relative, VolumeChangeMode::Relative.label());
                    });
                });
            });
            if mode != state.change_volume.mode {
                state.change_volume.mode = mode;
                state.change_volume.amount = mode.starting_amount();
            }
            let amount_range = state.change_volume.mode.range();
            let mut amount = state.change_volume.amount;
            field_row(ui, state.change_volume.mode.amount_label(), 28.0, |ui| {
                ui.label(RichText::new("%").size(11.0));
                if ui.add_enabled(!busy, egui::DragValue::new(&mut amount).range(amount_range)).changed() {
                    state.change_volume.amount = state.change_volume.mode.clamp_amount(amount);
                }
            });
            let mut picked_scope = scope_mode;
            field_row(ui, "Applies to", 28.0, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    egui::ComboBox::from_id_salt("insp-volume-scope").width(114.0).selected_text(picked_scope.label()).show_ui(ui, |ui| {
                        for choice in VolumeScopeMode::ALL {
                            ui.selectable_value(&mut picked_scope, choice, choice.label());
                        }
                    });
                });
            });
            if picked_scope != scope_mode {
                apply_volume_scope(app, lanes, picked_scope);
            }
            let active_scope = VolumeScopeMode::from_backend(app.selection_volume_scope_str());
            let has_selected_lanes = !selected_lane_identities(app, lanes).is_empty();
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if button(ui, !busy, "Apply").clicked() {
                    if active_scope == VolumeScopeMode::SelectedLanes {
                        apply_volume_scope(app, lanes, active_scope);
                    }
                    let val = state.change_volume.mode.clamp_amount(state.change_volume.amount);
                    app.selection_volume(val, state.change_volume.mode == VolumeChangeMode::Relative);
                }
                if button(ui, !busy, "−5").clicked() {
                    if active_scope == VolumeScopeMode::SelectedLanes {
                        apply_volume_scope(app, lanes, active_scope);
                    }
                    app.selection_volume(-5, true);
                }
                if button(ui, !busy, "+5").clicked() {
                    if active_scope == VolumeScopeMode::SelectedLanes {
                        apply_volume_scope(app, lanes, active_scope);
                    }
                    app.selection_volume(5, true);
                }
            });
            summary(ui, RichText::new(active_scope.hint(has_selected_lanes)).size(11.0).color(p.muted));

            // Selection action buttons: Quantize…, Repeat…, Duplicate, Delete.
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if button(ui, !busy, "Quantize…").clicked() {
                    app.command("quantizeDialog");
                }
                if button(ui, !busy, "Repeat…").clicked() {
                    app.command("repeat");
                }
                if button(ui, !busy, "Duplicate").clicked() {
                    app.command("duplicate");
                }
                if button(ui, !busy, "Delete").clicked() {
                    app.command("delete");
                }
            });

            // The rhythm gallery (Tauri `rhythmGallery.js`): stamp the selection at a musical step.
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Rhythm gallery").small().weak());
                // Custom… runs Pattern stamp…, whose dialog asks for the repeats and step.
                if ui.add_enabled(!busy, egui::Button::new("Custom…").small()).on_hover_text("Pattern stamp…").clicked() {
                    app.command("patternStamp");
                }
            });
            ui.horizontal_wrapped(|ui| {
                for preset in rhythm_presets(active_bar_ms(scene.pattern_stamp_step, None, None), 4.0) {
                    if ui.add_enabled(!busy, egui::Button::new(preset.label)).on_hover_text(preset.title).clicked() {
                        app.pattern_stamp(dawsu_application::PatternStampOptions { repeat_count: preset.count, step_ms: preset.step_ms, snap_to_objects: true, quantize_volumes: false, ..Default::default() });
                    }
                }
            });
        } else {
            state.start = None;
            state.start_key = None;
            state.slider_draft = None;
            state.slider_key = None;
            ui.add_space(2.0);
            summary(ui, RichText::new("Nothing selected").size(12.0).color(p.secondary));
        }

        // Always accessible below selection controls (matching `InspectorSelection.svelte`).
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if button(ui, !busy && scene.range.is_some(), "Edit range…").on_disabled_hover_text("Mark a range with the Range tool first").clicked() {
                app.command("editRange");
            }
            if button(ui, !busy, "Scale by volume…").clicked() {
                app.command("scaleByVolume");
            }
        });

        // Slider body sounds form, shown when a single slider's hit points are selected.
        if let Some(body) = selection.and_then(|s| s.slider_body.as_ref()) {
            let body_key = (path.clone(), body.clone());
            if state.slider_body_key.as_ref() != Some(&body_key) {
                state.slider_body_key = Some(body_key);
                state.slider_body = Some(SliderBodyDraft::from_selection(body));
            }
            if let Some(draft) = state.slider_body.as_mut() {
                ui.add_space(4.0);
                summary(ui, RichText::new("Slider body sounds").size(12.0).family(crate::theme::semi_family()).color(p.secondary));
                field_row(ui, "Slide & tick set", 28.0, |ui| {
                    ui.add_enabled_ui(!busy && body.set.is_some(), |ui| {
                        egui::ComboBox::from_id_salt("insp-body-set").width(96.0).selected_text(sample_set_label(draft.set)).show_ui(ui, |ui| {
                            for set in [SampleSet::Normal, SampleSet::Soft, SampleSet::Drum] {
                                ui.selectable_value(&mut draft.set, Some(set), sample_set_label(Some(set)));
                            }
                        });
                    });
                });
                let mut whistle_clicked = false;
                field_row(ui, "Whistle on slide", 28.0, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        whistle_clicked = crate::chrome::switch(ui, draft.whistle).clicked();
                    });
                });
                if whistle_clicked {
                    draft.whistle = !draft.whistle;
                }
                field_row(ui, "Whistle set", 28.0, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        egui::ComboBox::from_id_salt("insp-body-whistle-set").width(96.0).selected_text(whistle_set_label(draft.whistle_set)).show_ui(ui, |ui| {
                            for choice in [None, Some(SampleSet::Normal), Some(SampleSet::Soft), Some(SampleSet::Drum)] {
                                ui.selectable_value(&mut draft.whistle_set, choice, whistle_set_label(choice));
                            }
                        });
                    });
                });
                field_row(ui, "Body volume", 28.0, |ui| {
                    ui.label(RichText::new("%").size(11.0));
                    ui.add_enabled(!busy, egui::DragValue::new(&mut draft.volume).range(5..=100));
                });
                ui.add_space(2.0);
                if button(ui, !busy, "Apply").clicked()
                    && let Err(error) = app.edit_slider_body(body.index, draft.set, Some(draft.whistle_set), draft.whistle, draft.volume)
                {
                    app.set_error(Some(error));
                }
            }
        } else {
            state.slider_body_key = None;
            state.slider_body = None;
        }

        ui.add_space(2.0);
        let mut insert = scene.insert_volume;
        field_row(ui, "Insert volume", 30.0, |ui| {
            ui.label(RichText::new("%").size(11.0));
            if ui.add(egui::DragValue::new(&mut insert).range(5..=100)).changed() {
                app.set_insert_volume(insert);
            }
        });
        for (id, label) in [("protect", "Protect normals"), ("audition", "Audition")] {
            let on = crate::menus::toggle(app, id).unwrap_or(false);
            let mut clicked = false;
            field_row(ui, label, 28.0, |ui| clicked = crate::chrome::switch(ui, on).clicked());
            if clicked {
                crate::menus::set_toggle(app, id, !on);
            }
        }
    });

    },
    Section::Lane => {
    collapsing(ui, "Lane", true, |ui| {
        // The active lane (click a lane's name to change it): its name, mute, solo, audition and
        // its sample, which a file from disk can replace.
        let active = app.active_lane();
        let Some(row) = lanes.rows.iter().find(|r| r.scene_row == active) else {
            summary(ui, RichText::new("Click a lane's name to pick it").weak());
            return;
        };
        let p = crate::theme::palette();
        let folder = row.group.map(crate::lanes::folder_name);
        ui.add_space(4.0);
        summary(ui, RichText::new(folder.map_or(row.name.clone(), |f| format!("{} · {f}", row.name))).size(12.0).family(crate::theme::semi_family()).color(p.text));
        if let Some(file) = scene.lanes.get(active).and_then(|l| l.sample.clone()) {
            summary(ui, RichText::new(file).size(12.0).color(p.muted));
        }
        ui.add_space(4.0);
        // Lane colour as Tauri's row: a round swatch and the colour's name; a click opens the
        // swatches, a custom colour, or clears it.
        let shown = row.colour.clone().unwrap_or_else(crate::colour::lane_grey);
        field_row(ui, "Lane colour", 32.0, |ui| {
            let name = row.colour.as_deref().map_or("None", crate::colour::tint_name);
            let g = ui.painter().layout_no_wrap(name.to_string(), egui::FontId::proportional(12.0), p.text);
            let (rect, response) = ui.allocate_exact_size(egui::vec2(g.size().x + 36.0, 26.0), egui::Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(rect, 4.0, p.hover);
            }
            ui.painter().circle_filled(egui::pos2(rect.left() + 15.0, rect.center().y), 9.0, crate::colour::colour32(&shown, 255));
            ui.painter().galley(egui::pos2(rect.left() + 30.0, rect.center().y - g.size().y / 2.0), g, p.text);
            egui::Popup::menu(&response).show(|ui| {
                if swatches(ui, app, &row.colour_key, row.colour.as_deref(), &mut state.colour_unsaved) {
                    ui.close();
                }
            });
        });
        ui.add_space(4.0);
        let lane = app.document().and_then(|d| d.composer.lanes.get(active).cloned());
        if button(ui, true, "Replace sample…").clicked()
            && let (Some(lane), Some(map)) = (lane, path.clone())
            && let Some(file) = rfd::FileDialog::new().add_filter("Sample", &["wav", "ogg", "mp3"]).pick_file()
            && let Err(error) = app.replace_lane_sample(&map, &lane, &file)
        {
            app.set_error(Some(error));
        }
    });
    }
    Section::Difficulty => {
    collapsing(ui, "Difficulty", true, |ui| {
        // The problem strip (Tauri `ProblemMap`): a click on a mark goes to its time.
        if let Some(time) = crate::problems::show_strip(ui, &crate::problems::strip_data(app, scene, &state.objects, state.view.0, state.view.1)) {
            app.seek(time);
        }
        crate::coverage::show(ui, app, scene, &mut state.coverage_filter);
        // Tauri `InspectorDifficulty.svelte`: Generate…, New…, Copy…, Merge settings….
        ui.add_space(4.0);
        let ready = !busy && !keys;
        ui.horizontal_wrapped(|ui| {
            if button(ui, ready, "Generate…").clicked() {
                asked = Some(Ask::Generate);
            }
            if button(ui, ready, "New…").clicked() {
                asked = Some(Ask::NewDifficulty);
            }
            if button(ui, ready, "Copy…").clicked() {
                asked = Some(Ask::Copy);
            }
            if button(ui, ready, "Merge settings…").clicked() {
                asked = Some(Ask::MergeSettings);
            }
        });
        ui.add_space(4.0);
        for difficulty in &scene.difficulties {
            let name = difficulty.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let current = path.as_deref() == Some(difficulty.as_path());
            if ui.selectable_label(current, name).clicked() && !current {
                app.request_open(difficulty.clone());
            }
        }
    });
    }
    Section::Bookmarks => {
    let locked = busy || keys;
    let ready = !locked && path.is_some();
    let add_clicked = collapsing_with_plus(ui, "Bookmarks", true, Some((ready, "Add bookmark at the playhead (Ctrl+B)")), |ui| {
        let p = crate::theme::palette();
        let bookmarks: Vec<(f64, Option<String>)> =
            app.document().map(|d| d.bookmarks().iter().map(|b| (b.time.ms(), b.label.clone())).collect()).unwrap_or_default();
        let picked_time = resolve_bookmark_pick(path.as_deref(), state.bookmark_pick.as_ref(), &bookmarks);
        if picked_time.is_none() {
            state.bookmark_pick = None;
        }
        let rows = bookmark_rows(&bookmarks, picked_time);
        if rows.is_empty() {
            summary(ui, RichText::new("No bookmarks. Add one at the playhead with +.").size(12.0).color(p.secondary));
        } else {
            egui::ScrollArea::vertical().id_salt("bookmarks").max_height(160.0).show(ui, |ui| {
                for row in &rows {
                    let (rect, mut resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), if locked { egui::Sense::hover() } else { egui::Sense::click() });
                    if row.current {
                        ui.painter().rect_filled(rect, 4.0, p.selected);
                    } else if !locked && resp.hovered() {
                        ui.painter().rect_filled(rect, 4.0, p.hover);
                    }
                    let dot_colour = if row.current { p.accent } else { p.secondary };
                    ui.painter().circle_filled(egui::pos2(rect.left() + 10.0, rect.center().y), 3.0, dot_colour);
                    let time_galley = ui.painter().layout_no_wrap(row.clock.clone(), egui::FontId::monospace(11.5), if row.current { p.text } else { p.secondary });
                    let time_x = rect.right() - 8.0 - time_galley.size().x;
                    ui.painter().galley(egui::pos2(time_x, rect.center().y - time_galley.size().y * 0.5), time_galley, if row.current { p.text } else { p.secondary });
                    if !row.label.is_empty() {
                        let label_budget = (time_x - (rect.left() + 20.0) - 8.0).max(16.0);
                        let mut job = egui::text::LayoutJob::simple_singleline(row.label.clone(), egui::FontId::proportional(12.0), p.text);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(label_budget);
                        let label_galley = ui.fonts_mut(|f| f.layout_job(job));
                        let truncated = label_galley.rows.first().is_some_and(|r| r.glyphs.len() < row.label.chars().count());
                        ui.painter().galley(egui::pos2(rect.left() + 20.0, rect.center().y - label_galley.size().y * 0.5), label_galley, p.text);
                        if truncated {
                            resp = resp.on_hover_text(&row.label);
                        }
                    }
                    if !locked && let Some(doc_path) = path.clone() {
                        if resp.double_clicked() {
                            state.bookmark_pick = Some((doc_path.clone(), row.time));
                            state.open_bookmark_modal(doc_path, row.time, true, row.label.clone());
                        } else if resp.clicked() {
                            state.bookmark_pick = Some((doc_path, row.time));
                            app.jump_to_bookmark(row.time);
                        }
                    }
                }
            });
        }
        let picked_row = rows.iter().find(|r| r.current);
        let picked_enabled = !locked && picked_row.is_some();
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if button(ui, picked_enabled, "Go to").clicked()
                && let Some(row) = picked_row
            {
                app.jump_to_bookmark(row.time);
            }
            if button(ui, picked_enabled, "Rename…").clicked()
                && let (Some(row), Some(doc_path)) = (picked_row, path.clone())
            {
                state.open_bookmark_modal(doc_path, row.time, true, row.label.clone());
            }
            if button(ui, picked_enabled, "Remove").clicked()
                && let Some(row) = picked_row
            {
                if let Err(error) = app.remove_bookmark(row.time) {
                    app.set_error(Some(error));
                } else {
                    state.bookmark_pick = None;
                }
            }
        });
        ui.horizontal(|ui| {
            if button(ui, ready, "Previous").on_hover_text("Previous bookmark (Ctrl+←)").clicked() {
                app.command("previousBookmark");
            }
            if button(ui, ready, "Next").on_hover_text("Next bookmark (Ctrl+→)").clicked() {
                app.command("nextBookmark");
            }
        });
    });
    if add_clicked && let Some(doc_path) = path.clone() {
        state.open_bookmark_modal(doc_path, app.position_ms(), false, String::new());
    }
    }
    Section::History => {
    // History (Tauri `InspectorHistory`): every step, newest first; a click goes back or forward to
    // it. These are hitsound edits, so Keysounds mode cannot pick one (Undo follows the roll there).
    collapsing(ui, "History", false, |ui| {
        let steps: Vec<String> = std::iter::once("Opened difficulty".to_string()).chain(scene.history.iter().cloned()).collect();
        let rows = history_rows(&steps, scene.history_position);
        egui::ScrollArea::vertical().id_salt("history").max_height(180.0).show(ui, |ui| {
            for row in rows {
                let text = if row.undone { RichText::new(&row.label).weak().italics() } else { RichText::new(&row.label) };
                let response = ui.add_enabled(!keys, egui::Button::selectable(row.current, text)).on_hover_text(&row.label);
                // The current step stays in view after an undo, a redo or a new step.
                if row.current && state.history_seen != Some(scene.history_position) {
                    response.scroll_to_me(None);
                    state.history_seen = Some(scene.history_position);
                }
                if response.clicked() {
                    app.go_to_history(row.position);
                }
            }
        });
    });
    }
    }
    asked
}

/// `osuVolumeToMidiVelocity`: a hit volume (5–100 %) as the drum VST3's MIDI velocity (1–127),
/// through the backend's own `gain_to_midi_velocity`.
pub fn osu_volume_to_midi_velocity(volume: i32) -> u8 {
    dawsu_application::drum_vst::gain_to_midi_velocity(volume as f32 / 100.0)
}

/// `velocityTier`: Ghost up to 71, Mid up to 104, Hard above.
pub fn velocity_tier(velocity: u8) -> &'static str {
    match velocity {
        ..=71 => "ghost",
        72..=104 => "mid",
        _ => "hard",
    }
}

/// `parseVolumeDisplay`'s value: one volume as it is (5 to 100), a range at its middle.
pub fn volume_slider_value(lo: i32, hi: i32) -> i32 {
    if lo == hi { lo.clamp(5, 100) } else { (f64::from(lo + hi) / 2.0 + 0.5).floor() as i32 }
}

/// One sample-set pill (`sampleSetPills`).
#[derive(Clone, Debug, PartialEq)]
pub struct SetPill {
    pub label: &'static str,
    pub active: bool,
    /// The selection mixes sample sets.
    pub mixed: bool,
    /// Custom sample files only: they keep their own filenames, so no set applies.
    pub disabled: bool,
    pub title: String,
}

/// `sampleSetPills`: Soft, Normal and Drum for the selection's set (`"mixed"` when it mixes them).
pub fn sample_set_pills(set: Option<&str>, has_custom_file: bool) -> Vec<SetPill> {
    let custom_only = has_custom_file && set.is_none();
    [("soft", "Soft"), ("normal", "Normal"), ("drum", "Drum")]
        .into_iter()
        .map(|(id, label)| SetPill {
            label,
            active: set == Some(id),
            mixed: set == Some("mixed"),
            disabled: custom_only,
            title: if custom_only { "Custom sample files keep their own filenames".into() } else { format!("Set sample set to {label}") },
        })
        .collect()
}

/// `activeBarMs`: the pattern stamp's step while its edit is open, else the bar from the beat length
/// and meter, else 2000 ms. (Tauri's scene sends no beat length, so outside the stamp edit the
/// gallery uses 2000 ms; native passes none too, to match.)
pub fn active_bar_ms(stamp_step: Option<f64>, beat_ms: Option<f64>, meter: Option<f64>) -> f64 {
    if let Some(step) = stamp_step.filter(|s| s.is_finite() && *s > 0.0) {
        return step;
    }
    match beat_ms.filter(|b| b.is_finite() && *b > 0.0) {
        Some(beat) => beat * meter.filter(|m| *m != 0.0 && m.is_finite()).unwrap_or(4.0),
        None => 2000.0,
    }
}

/// One rhythm gallery chip.
#[derive(Clone, Debug, PartialEq)]
pub struct RhythmPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub step_ms: f64,
    pub count: usize,
    pub title: &'static str,
}

/// `rhythmPresets`: half-bar, bar, beat, offbeat, 1/4 roll and two bars, from the bar length.
pub fn rhythm_presets(bar_ms: f64, beats_per_bar: f64) -> Vec<RhythmPreset> {
    let bar = if bar_ms.is_finite() && bar_ms > 0.0 { bar_ms } else { 2000.0 };
    let meter = if beats_per_bar.is_finite() && beats_per_bar >= 1.0 { beats_per_bar } else { 4.0 };
    let beat = bar / meter;
    let round = |v: f64| ((v * 1000.0 + 0.5).floor() / 1000.0).max(1.0);
    vec![
        RhythmPreset { id: "half-bar", label: "1 & 3", step_ms: round(bar / 2.0), count: 4, title: "Stamp every half-bar (beats 1 & 3 or 2 & 4), 4 times" },
        RhythmPreset { id: "bar", label: "Bar", step_ms: round(bar), count: 4, title: "Stamp once per bar, 4 times" },
        RhythmPreset { id: "beat", label: "1/1", step_ms: round(beat), count: 8, title: "Stamp every beat (1/1), 8 times" },
        RhythmPreset { id: "offbeat", label: "1/2", step_ms: round(beat / 2.0), count: 8, title: "Stamp every half-beat (1/2), 8 times" },
        RhythmPreset { id: "roll", label: "1/4", step_ms: round(beat / 4.0), count: 8, title: "Stamp every quarter-beat (1/4 roll), 8 times" },
        RhythmPreset { id: "two-bars", label: "2 bars", step_ms: round(bar * 2.0), count: 4, title: "Stamp once every 2 bars, 4 times" },
    ]
}

/// One History row (`historyRows`).
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryRow {
    pub label: String,
    pub position: usize,
    pub current: bool,
    /// After the current step: undone, and Redo brings it back.
    pub undone: bool,
}

/// `historyRows`: the steps newest first; steps after the current one are undone.
pub fn history_rows(steps: &[String], position: usize) -> Vec<HistoryRow> {
    steps.iter().enumerate().rev().map(|(index, label)| HistoryRow { label: label.clone(), position: index, current: index == position, undone: index > position }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's rhythm-gallery cases.
    #[test]
    fn the_rhythm_gallery_reads_as_tauri_s() {
        assert_eq!(active_bar_ms(Some(1500.0), None, None), 1500.0);
        assert_eq!(active_bar_ms(None, Some(400.0), Some(3.0)), 1200.0);
        assert_eq!(active_bar_ms(None, None, None), 2000.0);
        let steps: Vec<(&str, f64, usize)> = rhythm_presets(2000.0, 4.0).iter().map(|p| (p.id, p.step_ms, p.count)).collect();
        assert_eq!(steps, vec![("half-bar", 1000.0, 4), ("bar", 2000.0, 4), ("beat", 500.0, 8), ("offbeat", 250.0, 8), ("roll", 125.0, 8), ("two-bars", 4000.0, 4)]);
        assert_eq!(rhythm_presets(1846.153846, 4.0)[4].step_ms, 115.385);
    }

    /// Tauri's inspector-v2 cases: a mixed volume sits at its middle; custom-file-only selections
    /// cannot take a sample set; a mixed set marks every pill.
    #[test]
    fn mixed_volumes_and_sets_read_as_tauri_s() {
        assert_eq!((volume_slider_value(80, 80), volume_slider_value(60, 80), volume_slider_value(61, 80)), (80, 70, 71));
        let standard = sample_set_pills(Some("soft"), false);
        assert!(standard[0].active && standard.iter().all(|p| !p.disabled && !p.mixed));
        let custom = sample_set_pills(None, true);
        assert!(custom.iter().all(|p| p.disabled) && custom[0].title.contains("Custom sample files"));
        assert!(sample_set_pills(Some("mixed"), false).iter().all(|p| p.mixed && !p.active));
    }

    /// Tauri's inspector-bookmarks test: newest first, the current step marked, later ones undone.
    #[test]
    fn history_rows_list_the_newest_step_first() {
        let steps: Vec<String> = ["Opened difficulty", "Draw hit", "Move 4 hits"].map(String::from).to_vec();
        let row = |label: &str, position, current, undone| HistoryRow { label: label.into(), position, current, undone };
        assert_eq!(history_rows(&steps, 1), vec![row("Move 4 hits", 2, false, true), row("Draw hit", 1, true, false), row("Opened difficulty", 0, false, false)]);
        assert!(history_rows(&[], 0).is_empty());
    }
    use crate::timeline::Row;

    fn row(name: &str, set: &str, volumes: &[Option<i32>], selected: &[bool]) -> Row {
        Row {
            scene_row: 0,
            key: String::new(),
            members: vec![0],
            keys: Vec::new(),
            colour_key: String::new(),
            colour: None,
            name: name.into(),
            caption: None,
            set: set.into(),
            icon: crate::lanes::LaneIcon::File,
            group: None,
            muted: false,
            solo: false,
            family: None,
            family_head: false,
            layer: false,
            can_add_layer: false,
            remove: None,
            can_replace: false,
            default_name: String::new(),
            hit_count: 0,
            source_key: String::new(),
            vst: None,
            gains: Vec::new(),
            on_object: Vec::new(),
            hits_ms: vec![0.0; volumes.len()],
            volumes: volumes.to_vec(),
            selected: selected.to_vec(),
        }
    }

    #[test]
    fn the_summary_reads_the_selected_hits() {
        let lanes = Lanes {
            rows: vec![
                row("Clap", "Soft", &[Some(60), Some(80), Some(100)], &[true, true, false]),
                row("Normal", "Soft · skin", &[Some(40)], &[false]),
                row("Whistle", "Drum", &[None, Some(70)], &[true, true]),
            ],
            header: Vec::new(),
            hidden_skin: 0,
            overview: Vec::new(),
        };
        // The muted hit (None) counts for no volume; the unselected 100% and 40% stay out.
        assert_eq!(selected_volume_range(&lanes), Some((60, 80)));
        assert_eq!(selected_sounds(&lanes), "Clap (Soft) +1");
        let none = Lanes { rows: vec![row("Clap", "Soft", &[Some(60)], &[false])], header: Vec::new(), hidden_skin: 0, overview: Vec::new() };
        assert_eq!(selected_volume_range(&none), None);
        assert_eq!(selected_sounds(&none), "");
        // A drum row has no set.
        let drum = Lanes { rows: vec![row("Snare 2", "", &[Some(100)], &[true])], header: Vec::new(), hidden_skin: 0, overview: Vec::new() };
        assert_eq!(selected_sounds(&drum), "Snare 2");
    }

    /// Tauri's velocity-lane test: the readout's velocity and its tier.
    #[test]
    fn the_drum_velocity_reads_as_tauri_s() {
        assert_eq!([0, 50, 80, 100].map(osu_volume_to_midi_velocity), [1, 64, 102, 127]);
        assert_eq!([50, 71, 72, 104, 105].map(velocity_tier), ["ghost", "ghost", "mid", "mid", "hard"]);
    }

    #[test]
    fn change_volume_mode_defaults_labels_and_clamps_match_tauri() {
        assert_eq!(VolumeChangeMode::Absolute.label(), "Set all");
        assert_eq!(VolumeChangeMode::Relative.label(), "Relative");
        assert_eq!(VolumeChangeMode::Absolute.starting_amount(), 100);
        assert_eq!(VolumeChangeMode::Relative.starting_amount(), 0);
        assert_eq!(VolumeChangeMode::Absolute.amount_label(), "Set to");
        assert_eq!(VolumeChangeMode::Relative.amount_label(), "Change by");
        assert_eq!(VolumeChangeMode::Absolute.clamp_amount(-10), 0);
        assert_eq!(VolumeChangeMode::Absolute.clamp_amount(150), 100);
        assert_eq!(VolumeChangeMode::Relative.clamp_amount(-150), -100);
        assert_eq!(VolumeChangeMode::Relative.clamp_amount(120), 100);
        let default_state = ChangeVolumeState::default();
        assert_eq!(default_state.mode, VolumeChangeMode::Absolute);
        assert_eq!(default_state.amount, 100);
    }

    #[test]
    fn volume_scope_mode_maps_backend_strings_and_hints() {
        assert_eq!(VolumeScopeMode::from_backend("hits"), VolumeScopeMode::SelectedHits);
        assert_eq!(VolumeScopeMode::from_backend("all"), VolumeScopeMode::AllLanes);
        assert_eq!(VolumeScopeMode::from_backend("selected"), VolumeScopeMode::SelectedLanes);
        assert_eq!(VolumeScopeMode::from_backend("unknown"), VolumeScopeMode::SelectedHits);
        assert_eq!(VolumeScopeMode::SelectedHits.hint(false), "Changes only the selected hits.");
        assert_eq!(VolumeScopeMode::AllLanes.hint(false), "Changes all sounds at the selected times.");
        assert_eq!(VolumeScopeMode::SelectedLanes.hint(true), "Changes selected lanes at the selected times.");
        assert_eq!(VolumeScopeMode::SelectedLanes.hint(false), "Select lanes to change their volume.");
    }

    #[test]
    fn parse_move_start_skips_unchanged_clock_and_parses_new_time() {
        // Unchanged rounded clock string returns None so hits are not needlessly rounded.
        assert_eq!(parse_move_start("00:01.250", 1250.4), None);
        assert_eq!(parse_move_start("  00:01.250  ", 1250.0), None);
        assert_eq!(parse_move_start("00:02.500", 1250.0), Some(2500.0));
        assert_eq!(parse_move_start("01:45:7 (1,2) -", 1250.0), Some(105_007.0));
        assert_eq!(parse_move_start("01:45.7", 1250.0), Some(105_700.0));
        assert_eq!(parse_move_start("3000", 1250.0), Some(3000.0));
        assert_eq!(parse_move_start("3000.5", 1250.0), Some(3000.5));
        assert_eq!(parse_move_start("not a time", 1250.0), None);
    }

    #[test]
    fn slider_body_draft_maps_sets_and_labels() {
        let body = SliderBodySelection {
            index: 2,
            set: Some("soft"),
            start: 1000.0,
            volume: 75,
            whistle: true,
            whistle_set: "drum",
        };
        let draft = SliderBodyDraft::from_selection(&body);
        assert_eq!(draft, SliderBodyDraft { set: Some(SampleSet::Soft), whistle: true, whistle_set: Some(SampleSet::Drum), volume: 75 });
        assert_eq!(sample_set_label(None), "Current sample");
        assert_eq!(sample_set_label(Some(SampleSet::Normal)), "Normal");
        assert_eq!(whistle_set_label(None), "Auto");
        assert_eq!(whistle_set_label(Some(SampleSet::Drum)), "Drum");

        let custom_body = SliderBodySelection { index: 0, set: None, start: 0.0, volume: 100, whistle: false, whistle_set: "auto" };
        let custom = SliderBodyDraft::from_selection(&custom_body);
        assert_eq!((custom.set, custom.whistle_set), (None, None));
    }

    #[test]
    fn bookmark_rows_and_pick_resolution_match_tauri() {
        let marks = vec![(1000.0, Some("Intro".into())), (2500.0, None)];
        let rows = bookmark_rows(&marks, Some(2500.0));
        assert_eq!(rows, vec![
            BookmarkRow { time: 1000.0, label: "Intro".into(), clock: "00:01.000".into(), current: false },
            BookmarkRow { time: 2500.0, label: String::new(), clock: "00:02.500".into(), current: true },
        ]);

        let a = PathBuf::from("a.osu");
        let b = PathBuf::from("b.osu");
        assert_eq!(resolve_bookmark_pick(Some(&a), Some(&(a.clone(), 1000.0)), &marks), Some(1000.0));
        assert_eq!(resolve_bookmark_pick(Some(&b), Some(&(a.clone(), 1000.0)), &marks), None);
        assert_eq!(resolve_bookmark_pick(Some(&a), Some(&(a.clone(), 9999.0)), &marks), None);
    }

    #[test]
    fn merge_priority_reordering_respects_bounds() {
        let mut slots = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(move_priority(&mut slots, 0, -1), None);
        assert_eq!(move_priority(&mut slots, 2, 1), None);
        assert_eq!(move_priority(&mut slots, 1, -1), Some(0));
        assert_eq!(slots, vec!["b", "a", "c"]);
        assert_eq!(move_priority(&mut slots, 0, 1), Some(1));
        assert_eq!(slots, vec!["a", "b", "c"]);
    }

    #[test]
    fn parse_clock_rejects_overflowing_minutes() {
        let huge = format!("{}:00", "9".repeat(400));
        assert_eq!(parse_clock(&huge), None);
        assert_eq!(parse_move_start(&huge, 1000.0), None);
    }
}
