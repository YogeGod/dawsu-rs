//! The Inspector (MAP.md W2-2): the selection (start, volume, sample set, additions, audition,
//! change volume, actions, slider body sounds), the difficulty's coverage and
//! actions, and the bookmarks. Every change goes through the same `Application` calls the Tauri
//! Inspector's actions make.

use crate::dock::{Dock, Section};
pub use crate::inspector_chrome::InspectorMode;
use crate::inspector_chrome::{SectionHeaderSpec, cubase_section};
use crate::inspector_selection::SelectionState;
#[cfg(test)]
pub use crate::inspector_selection::{
    ChangeVolumeState, VolumeChangeMode, VolumeScopeMode, parse_clock, parse_move_start, selected_sounds, selected_volume_range,
};
use crate::transport::clock;
use crate::{theme::RADIUS_SMALL, timeline::Lanes};
use dawsu_application::{Application, ExportSettings, view::SceneSnapshot};
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};

/// What the Inspector asks `main.rs` to run or open (Tauri `InspectorDifficulty` buttons).
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Generate,
    NewDifficulty,
    Copy,
    MergeSettings,
    TrackColor { keys: Vec<String>, label: String, current: Option<String>, at: egui::Pos2 },
    AssignDrumSlot { row_index: usize, set: dawsu_foundation::SampleSet, sound: dawsu_foundation::Hitsound, index: u32 },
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
        .map(|(time, label)| BookmarkRow { time: *time, label: label.clone().unwrap_or_default(), clock: clock(*time), current: picked == Some(*time) })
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
    /// Why the last Add or Rename failed; the dialog stays open with the label kept.
    error: Option<String>,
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

/// What the Inspector holds between frames: drafts, bookmark selection, and its own dialogs.
#[derive(Default)]
pub struct Inspector {
    pub(crate) checks: dawsu_application::rc_audit::Checks,
    pub(crate) selection: SelectionState,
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
    /// Cached unmuted empty slider-end count for the Difficulty tab action (O(1) per frame).
    slider_mute_cache: crate::inspector_playback_summary::SliderMuteCache,
    /// The objects' times and the timeline's start and width (ms), for the problem strip.
    pub objects: Vec<f64>,
    /// Strict per-mode state (`Hitsounds | Drums | Keysounds`) so cards never leak across modes.
    pub mode: InspectorMode,
    pub view: (f64, f64),
    /// Currently selected slider bodies (from `Slider sounds` drawer, Song bar, or timeline hits).
    pub selected_slider_bodies: Vec<usize>,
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
        self.merge_modal = Some(MergeSettingsModal { map: doc.path.clone(), value, priority_index: 0, status: String::new(), status_is_error: false });
    }

    fn open_bookmark_modal(&mut self, path: PathBuf, time: f64, editing: bool, label: String) {
        self.bookmark_modal = Some(BookmarkModal { path, time, editing, label, focus_needed: true, error: None });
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
                if let Some(error) = &modal.error {
                    ui.label(RichText::new(error).color(crate::theme::palette().error));
                }
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::primary_button(ui, action_label, !busy).on_disabled_hover_text("Wait for the current task to finish").clicked() {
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
                let label = modal.label.clone();
                let result = if modal.editing { app.rename_bookmark(modal.time, label) } else { app.add_bookmark_at(modal.time, Some(label)) };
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
                    Err(error) => {
                        modal.error = Some(error);
                        modal.focus_needed = true;
                        self.bookmark_modal = Some(modal);
                    }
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
                    let tip = if busy { "Wait for the current task to finish" } else { "Enter a difficulty name" };
                    if crate::chrome::primary_button(ui, "Review output", can_submit).on_disabled_hover_text(tip).clicked() {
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
                ui.label(
                    RichText::new("Priority chooses the output sample slot. A merge rule can override the priority for its combination.")
                        .size(12.0)
                        .color(p.secondary),
                );
                let len = modal.value.priorities.len();
                if len > 0 {
                    modal.priority_index = modal.priority_index.min(len - 1);
                }
                ui.horizontal(|ui| {
                    let selected_text =
                        modal.value.priorities.get(modal.priority_index).map_or_else(String::new, |slot| format!("{}. {slot}", modal.priority_index + 1));
                    egui::ComboBox::from_id_salt("merge-slot-priority").width(220.0).selected_text(selected_text).show_ui(ui, |ui| {
                        for (i, slot) in modal.value.priorities.iter().enumerate() {
                            ui.selectable_value(&mut modal.priority_index, i, format!("{}. {slot}", i + 1));
                        }
                    });
                    let can_up = !busy && modal.priority_index > 0;
                    let can_down = !busy && modal.priority_index + 1 < len;
                    if button(ui, can_up, "Move up")
                        .on_disabled_hover_text(if busy { "Wait for the current task to finish" } else { "Already highest priority" })
                        .clicked()
                        && let Some(next) = move_priority(&mut modal.value.priorities, modal.priority_index, -1)
                    {
                        modal.priority_index = next;
                    }
                    if button(ui, can_down, "Move down")
                        .on_disabled_hover_text(if busy { "Wait for the current task to finish" } else { "Already lowest priority" })
                        .clicked()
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
                ui.horizontal(|ui| {
                    if crate::chrome::secondary_button(ui, "Load preset…", !busy).on_disabled_hover_text("Wait for the current task to finish").clicked() {
                        load = true;
                    }
                    if crate::chrome::secondary_button(ui, "Save preset…", !busy).on_disabled_hover_text("Wait for the current task to finish").clicked() {
                        save = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::chrome::primary_button(ui, "Apply", !busy).on_disabled_hover_text("Wait for the current task to finish").clicked() {
                            apply = true;
                        }
                        if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                            cancel = true;
                        }
                    });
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
    let Some(mut path) =
        rfd::FileDialog::new().set_title("Save merge preset").add_filter("Merge preset", &["json"]).set_file_name("hitsound-merge.json").save_file()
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

impl Inspector {
    /// Consumes any pending Previous/Next bookmark jump step so the highlighted row stays synced
    /// even when the Right Zone is currently showing another tab.
    pub fn sync_bookmark_step(&mut self, app: &mut Application, path: Option<&Path>) {
        if let (Some(step_time), Some(doc_path)) = (app.take_bookmark_step(), path) {
            self.bookmark_pick = Some((doc_path.to_path_buf(), step_time));
        }
    }

    /// Saves a live lane-colour drag once the pointer is released, even if Left Inspector folded.
    pub fn flush_unsaved_colour(&mut self, app: &mut Application, ctx: &egui::Context) {
        if self.colour_unsaved && !ctx.input(|i| i.pointer.any_down()) {
            self.colour_unsaved = false;
            if let Err(error) = app.save_session() {
                app.set_error(Some(error));
            }
        }
    }
}

/// The Left Inspector's Hitsounds/Drums sections (`Selection` and `Sample & Routing`).
/// Keysounds mode renders its own Inspector exclusively and never calls into these cards.
pub fn show_left(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, lanes: &Lanes, state: &mut Inspector) -> Option<Ask> {
    if state.mode.is_keysounds() {
        return None;
    }
    let Some(scene) = scene else {
        ui.label(RichText::new("Open a difficulty to start").weak());
        return None;
    };
    let path = app.document().map(|d| d.path.clone());
    let drums = state.mode.is_drums();

    let mut asked = None;
    state.dock.begin_frame();
    for which in state.dock.docked_left() {
        asked =
            asked.take().or(section(ui, app, scene, lanes, &mut state.selection, &state.selected_slider_bodies, drums, &path, which, Some(&mut state.dock)));
    }
    state.dock.follow(ui);
    for (which, at) in state.dock.floating_left() {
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
                asked = asked.take().or(section(ui, app, scene, lanes, &mut state.selection, &state.selected_slider_bodies, drums, &path, which, None));
            });
    }
    asked
}

/// Collapsible Inspector section header delegating to [`cubase_section`] so `roll::inspector`
/// inherits the Cubase elevated header style with zero churn.
pub fn collapsing(ui: &mut egui::Ui, title: &str, default_open: bool, add: impl FnOnce(&mut egui::Ui)) {
    cubase_section(
        ui,
        SectionHeaderSpec { id: title, title, a11y_label: (title == "Keysounds").then_some("Keysounds section"), icon: None, default_open, dock: None },
        None,
        add,
    );
}

/// Legacy no-op retained so `roll::inspector` stays untouched (dock drags now initiate from
/// Cubase section headers directly with no `⠿` glyph overpaint).
pub fn static_grip(_ui: &egui::Ui, _top: f32) {}

/// A line of Inspector text (Tauri `.insp-summary`): inset 12 px from the rows' edge.
pub fn summary(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 0, top: 0, bottom: 0 }).show(ui, |ui| ui.label(text));
}

/// One of Tauri's Inspector rows (`.insp-row`): elevated card fill with crisp border, small corners,
/// a 12 px label at the left and the control at the right.
pub fn field_row(ui: &mut egui::Ui, label: &str, height: f32, control: impl FnOnce(&mut egui::Ui)) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(p.inspector_card_bg())
        .stroke(egui::Stroke::new(1.0, p.inspector_card_border()))
        .corner_radius(RADIUS_SMALL)
        .inner_margin(egui::Margin::symmetric(12, 0))
        .show(ui, |ui| {
            ui.set_height(height);
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(label).size(12.0).color(p.secondary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
            });
        });
}

/// A 26 px Inspector button (Tauri's control-coloured buttons).
pub fn button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(12.0)).fill(crate::theme::palette().control).corner_radius(RADIUS_SMALL).min_size(egui::vec2(0.0, 26.0)),
    )
}

/// One Left Inspector section (`Selection` or `Sample & Routing`).
#[expect(clippy::too_many_arguments, reason = "borrowed Inspector state split cleanly for Dock drag")]
fn section(
    ui: &mut egui::Ui,
    app: &mut Application,
    scene: &SceneSnapshot,
    lanes: &Lanes,
    selection: &mut SelectionState,
    selected_slider_bodies: &[usize],
    drums: bool,
    path: &Option<PathBuf>,
    which: Section,
    dock: Option<&mut Dock>,
) -> Option<Ask> {
    let mut asked = None;
    match which {
        Section::Selection => {
            crate::inspector_selection::show(ui, app, scene, lanes, selection, selected_slider_bodies, drums, path, dock);
        }
        Section::Lane => {
            cubase_section(
                ui,
                SectionHeaderSpec {
                    id: "sample-routing",
                    title: "Sample & Routing",
                    a11y_label: None,
                    icon: Some("AudioWaveform"),
                    default_open: false,
                    dock: dock.is_some().then_some(Section::Lane),
                },
                dock,
                |ui| {
                    let active = app.active_lane();
                    let Some(row) = lanes.rows.iter().find(|r| r.members.contains(&active)) else {
                        summary(ui, RichText::new("Click a lane's name to pick it").weak());
                        return;
                    };
                    let p = crate::theme::palette();
                    let folder = row.group.map(crate::lanes::folder_name);
                    let title_text = folder.map_or(row.name.clone(), |f| format!("{} · {f}", row.name));
                    let title_resp = ui
                        .add(
                            egui::Label::new(RichText::new(&title_text).size(12.0).family(crate::theme::semi_family()).color(p.text))
                                .truncate()
                                .sense(egui::Sense::click()),
                        )
                        .on_hover_text(format!("{title_text}\nAlt-click to choose track color"));
                    if title_resp.clicked() && ui.input(|i| i.modifiers.alt) {
                        asked = Some(Ask::TrackColor {
                            keys: row.member_colour_keys.clone(),
                            label: row.name.clone(),
                            current: row.colour.clone(),
                            at: title_resp.rect.left_bottom(),
                        });
                    }
                    if let Some(file) = scene.lanes.get(row.scene_row).and_then(|l| l.sample.clone()) {
                        egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 0, top: 0, bottom: 0 }).show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(&file).size(12.0).color(p.muted)).truncate()).on_hover_text(&file);
                        });
                    }
                    if drums
                        && let Some(drum_rows) = scene.drum_rows.as_ref()
                        && let Some(drum_row) = drum_rows.iter().find(|r| r.row == Some(row.scene_row) || r.rows.contains(&row.scene_row))
                        && let Some(row_index) = drum_row.drum_row_index
                    {
                        let active_stem = scene.lanes.get(row.scene_row).and_then(|l| crate::drum_setup::drum_setup_slots::lane_slot_stem(&l.source_key));
                        let slot_label = active_stem.as_deref().unwrap_or("Unassigned");
                        field_row(ui, "osu! slot", 32.0, |ui| {
                            let btn = ui
                                .add(
                                    egui::Button::new(RichText::new(format!("{slot_label} ▾")).size(11.0).color(p.text))
                                        .fill(p.control)
                                        .stroke(egui::Stroke::new(1.0, p.border))
                                        .corner_radius(egui::CornerRadius::same(RADIUS_SMALL)),
                                )
                                .on_hover_text("Change this drum lane's osu! hitsound slot directly");
                            egui::Popup::menu(&btn).show(|ui| {
                                let mut used_slots = std::collections::HashMap::new();
                                for other in drum_rows {
                                    if other.drum_row_index == Some(row_index) {
                                        continue;
                                    }
                                    if let Some(other_scene_row) = other.row
                                        && let Some(other_lane) = scene.lanes.get(other_scene_row)
                                        && let Some(stem) = crate::drum_setup::drum_setup_slots::lane_slot_stem(&other_lane.source_key)
                                    {
                                        let owner = other.name.clone().unwrap_or_else(|| other_lane.name.clone());
                                        used_slots.entry(stem).or_insert(owner);
                                    }
                                }
                                if let Some((set, sound, index)) =
                                    crate::drum_setup::drum_setup_slots::osu_slot_grid(ui, ("inspector-slot", row_index), active_stem.as_deref(), &used_slots)
                                {
                                    asked = Some(Ask::AssignDrumSlot { row_index, set, sound, index });
                                    ui.close();
                                }
                            });
                        });
                    }
                    field_row(ui, "Lane color", 32.0, |ui| {
                        let pill_resp = crate::color_popover::inspector_track_color_pill(ui, row.colour.as_deref(), &row.name)
                            .on_hover_text("Click or Alt-click to choose track color");
                        if pill_resp.clicked() {
                            asked = Some(Ask::TrackColor {
                                keys: row.member_colour_keys.clone(),
                                label: row.name.clone(),
                                current: row.colour.clone(),
                                at: pill_resp.rect.left_bottom(),
                            });
                        }
                    });
                    let busy = app.is_busy() || app.is_stroke_open();
                    let lane = app.document().and_then(|d| d.composer.lanes.get(active).cloned());
                    if button(ui, !busy && lane.is_some(), "Edit sample…").clicked()
                        && let Err(err) = app.open_sample_editor_for_lane(active)
                    {
                        app.set_error(Some(err));
                    }
                    if button(ui, !busy && row.can_replace && lane.is_some(), "Replace sample…").clicked()
                        && let (Some(lane), Some(map)) = (lane, path.clone())
                    {
                        let files = crate::inspector_track_header::pick_sample_files();
                        if !files.is_empty() {
                            crate::inspector_track_header::apply_picked_sample_files(app, &map, Some(&lane), &files);
                        }
                    }
                },
            );
        }
        Section::Difficulty | Section::Bookmarks | Section::History => {}
    }
    asked
}

#[path = "difficulty_checks.rs"]
mod difficulty_checks;
#[path = "inspector_difficulty.rs"]
mod inspector_difficulty;
pub use inspector_difficulty::show_difficulty_body;

/// Right Zone `Bookmarks` tab body: add-at-playhead header, full-height scrollable bookmark list, and actions.
pub fn show_bookmarks_body(ui: &mut egui::Ui, app: &mut Application, state: &mut Inspector, keys: bool) {
    let p = crate::theme::palette();
    let busy = app.is_busy() || app.is_stroke_open();
    let path = app.document().map(|d| d.path.clone());
    let locked = busy || keys;
    let ready = !locked && path.is_some();
    let bookmarks: Vec<(f64, Option<String>)> =
        app.document().map(|d| d.bookmarks().iter().map(|b| (b.time.ms(), b.label.clone())).collect()).unwrap_or_default();
    let picked_time = resolve_bookmark_pick(path.as_deref(), state.bookmark_pick.as_ref(), &bookmarks);
    if picked_time.is_none() {
        state.bookmark_pick = None;
    }
    let rows = bookmark_rows(&bookmarks, picked_time);

    if keys {
        ui.label(RichText::new("Switch to Hitsounds or Drums to edit bookmarks.").size(11.0).color(p.muted));
        ui.add_space(4.0);
    }
    let mut add_clicked = false;
    ui.horizontal(|ui| {
        let count_text = match rows.len() {
            0 => "No bookmarks".to_string(),
            1 => "1 bookmark".to_string(),
            n => format!("{n} bookmarks"),
        };
        ui.label(RichText::new(count_text).size(12.0).color(p.secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let add_btn = button(ui, ready, "+ Add");
            add_btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ready, "Add bookmark"));
            if add_btn.on_hover_text("Add bookmark at the playhead (Ctrl+B)").clicked() && ready {
                add_clicked = true;
            }
        });
    });
    ui.add_space(4.0);

    let footer_h = 74.0;
    let list_h = (ui.available_height() - footer_h).max(80.0);
    if rows.is_empty() {
        ui.allocate_ui(egui::vec2(ui.available_width(), list_h), |ui| {
            ui.label(RichText::new("Press + Add (Ctrl+B) to mark the playhead.").size(12.0).color(p.muted));
        });
    } else {
        egui::ScrollArea::vertical().id_salt("right-zone-bookmarks").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
            for row in &rows {
                let (rect, mut resp) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), if locked { egui::Sense::hover() } else { egui::Sense::click() });
                if row.current {
                    ui.painter().rect_filled(rect, RADIUS_SMALL, p.selected);
                } else if !locked && resp.hovered() {
                    ui.painter().rect_filled(rect, RADIUS_SMALL, p.hover);
                }
                let dot_colour = if row.current { p.accent } else { p.secondary };
                ui.painter().circle_filled(egui::pos2(rect.left() + 10.0, rect.center().y), 3.0, dot_colour);
                let time_galley = ui.painter().layout_no_wrap(row.clock.clone(), egui::FontId::monospace(11.5), if row.current { p.text } else { p.secondary });
                let time_x = rect.right() - 8.0 - time_galley.size().x;
                ui.painter().galley(
                    egui::pos2(time_x, rect.center().y - time_galley.size().y * 0.5),
                    time_galley,
                    if row.current { p.text } else { p.secondary },
                );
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
    let nav_enabled = ready && !rows.is_empty();
    ui.horizontal(|ui| {
        if button(ui, nav_enabled, "Previous").on_hover_text("Previous bookmark (Ctrl+←)").clicked() {
            app.command("previousBookmark");
        }
        if button(ui, nav_enabled, "Next").on_hover_text("Next bookmark (Ctrl+→)").clicked() {
            app.command("nextBookmark");
        }
    });
    if add_clicked && let Some(doc_path) = path {
        state.open_bookmark_modal(doc_path, app.position_ms(), false, String::new());
    }
}

/// Right Zone `History` tab body: full-height edit history newest-first with click-to-jump.
pub fn show_history_body(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Inspector, keys: bool) {
    let Some(scene) = scene else {
        ui.label(RichText::new("Open a difficulty to start").weak());
        return;
    };
    let p = crate::theme::palette();
    if keys {
        ui.label(RichText::new("Hitsounds history — switch to Hitsounds or Drums to jump.").size(11.0).color(p.muted));
        ui.add_space(4.0);
    }
    let steps: Vec<String> = std::iter::once("Opened difficulty".to_string()).chain(scene.history.iter().cloned()).collect();
    let rows = history_rows(&steps, scene.history_position);
    egui::ScrollArea::vertical().id_salt("right-zone-history").auto_shrink([false, false]).show(ui, |ui| {
        for row in rows {
            let text = if row.undone { RichText::new(&row.label).weak().italics() } else { RichText::new(&row.label) };
            let response = ui.add_enabled(!keys, egui::Button::selectable(row.current, text)).on_hover_text(&row.label);
            if row.current && state.history_seen != Some(scene.history_position) {
                response.scroll_to_me(None);
                state.history_seen = Some(scene.history_position);
            }
            if response.clicked() {
                app.go_to_history(row.position);
            }
        }
    });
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
    steps
        .iter()
        .enumerate()
        .rev()
        .map(|(index, label)| HistoryRow { label: label.clone(), position: index, current: index == position, undone: index > position })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            history_rows(&steps, 1),
            vec![row("Move 4 hits", 2, false, true), row("Draw hit", 1, true, false), row("Opened difficulty", 0, false, false)]
        );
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
            member_colour_keys: Vec::new(),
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
            hit_colors: vec![None; volumes.len()],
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
            folder_colours: Default::default(),
            overview: Vec::new(),
        };
        // The muted hit (None) counts for no volume; the unselected 100% and 40% stay out.
        assert_eq!(selected_volume_range(&lanes), Some((60, 80)));
        assert_eq!(selected_sounds(&lanes), "Clap (Soft) +1");
        let none = Lanes {
            rows: vec![row("Clap", "Soft", &[Some(60)], &[false])],
            header: Vec::new(),
            hidden_skin: 0,
            folder_colours: Default::default(),
            overview: Vec::new(),
        };
        assert_eq!(selected_volume_range(&none), None);
        assert_eq!(selected_sounds(&none), "");
        // A drum row has no set.
        let drum = Lanes {
            rows: vec![row("Snare 2", "", &[Some(100)], &[true])],
            header: Vec::new(),
            hidden_skin: 0,
            folder_colours: Default::default(),
            overview: Vec::new(),
        };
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
    fn bookmark_rows_and_pick_resolution_match_tauri() {
        let marks = vec![(1000.0, Some("Intro".into())), (2500.0, None)];
        let rows = bookmark_rows(&marks, Some(2500.0));
        assert_eq!(
            rows,
            vec![
                BookmarkRow { time: 1000.0, label: "Intro".into(), clock: "00:01.000".into(), current: false },
                BookmarkRow { time: 2500.0, label: String::new(), clock: "00:02.500".into(), current: true },
            ]
        );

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

    /// R-UX-COPY-POLISH-2: a failed Add or Rename keeps the bookmark dialog open with the typed
    /// label and says why (it used to close and lose the label).
    #[test]
    fn a_failed_bookmark_add_keeps_the_dialog_and_the_label() {
        use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
        use egui_kittest::kittest::Queryable;
        let scratch = dawsu_test_support::Scratch::new("kittest-bookmark-add-error");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source.clone());
        let path = harness.state().app.document().expect("map open").path.clone();
        // Past the song's end, so `add_bookmark_at` refuses it.
        harness.state_mut().inspector.open_bookmark_modal(path.clone(), 1.0e9, false, String::new());
        harness.run_steps(2);
        harness.state_mut().inspector.bookmark_modal.as_mut().expect("dialog open").label = "Kiai start".into();
        harness.run_steps(1);
        harness.get_by_label("Add").click();
        harness.run_steps(3);
        let modal = harness.state().inspector.bookmark_modal.as_ref().expect("the dialog stays open after a failed Add");
        assert_eq!(modal.label, "Kiai start", "the typed label is kept");
        assert_eq!(modal.error.as_deref(), Some("Invalid bookmark time"));
        assert!(harness.query_by_label("Invalid bookmark time").is_some(), "the dialog shows why");

        // Rename of a bookmark that is gone fails the same way.
        harness.state_mut().inspector.bookmark_modal = None;
        harness.state_mut().inspector.open_bookmark_modal(path, 1234.0, true, "Drop".into());
        harness.run_steps(2);
        harness.get_by_label("Rename").click();
        harness.run_steps(3);
        let modal = harness.state().inspector.bookmark_modal.as_ref().expect("the dialog stays open after a failed Rename");
        assert_eq!((modal.label.as_str(), modal.error.as_deref()), ("Drop", Some("The bookmark is no longer present")));
    }
}
