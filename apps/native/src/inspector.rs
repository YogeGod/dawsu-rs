//! The Inspector (MAP.md W2-2): the selection (start, volume, sample set, additions, audition,
//! change volume, actions, rhythm gallery, slider body sounds), the difficulty's coverage and
//! actions, and the bookmarks. Every change goes through the same `Application` calls the Tauri
//! Inspector's actions make.

use crate::dock::{Dock, Section};
use crate::inspector_chrome::{SectionHeaderSpec, cubase_section};
use crate::inspector_selection::SelectionState;
#[cfg(test)]
pub use crate::inspector_selection::{
    ChangeVolumeState, SliderBodyDraft, VolumeChangeMode, VolumeScopeMode, parse_clock,
    parse_move_start, sample_set_label, selected_sounds, selected_volume_range, whistle_set_label,
};
use crate::timeline::Lanes;
use crate::transport::clock;
use dawsu_application::{Application, ExportSettings, view::SceneSnapshot};
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};

/// What the Inspector asks `main.rs` to run or open (Tauri `InspectorDifficulty` buttons).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Generate,
    NewDifficulty,
    Copy,
    MergeSettings,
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

/// What the Inspector holds between frames: drafts, bookmark selection, and its own dialogs.
#[derive(Default)]
pub struct Inspector {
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

/// The Left Inspector's sections (`Selection` and `Sample & Routing`); in Keysounds mode
/// `Keysounds` takes Selection's place.
pub fn show_left(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, lanes: &Lanes, state: &mut Inspector, keys: bool) -> Option<Ask> {
    let Some(scene) = scene else {
        ui.label(RichText::new("Open a difficulty to start").weak());
        return None;
    };
    let path = app.document().map(|d| d.path.clone());

    state.dock.begin_frame();
    for which in state.dock.docked_left() {
        section(ui, app, scene, lanes, &mut state.selection, state.drums, &mut state.colour_unsaved, keys, &path, which, Some(&mut state.dock));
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
                section(ui, app, scene, lanes, &mut state.selection, state.drums, &mut state.colour_unsaved, keys, &path, which, None);
            });
    }
    None
}

/// Collapsible Inspector section header delegating to [`cubase_section`] so `roll::inspector`
/// inherits the Cubase elevated header style with zero churn.
pub fn collapsing(ui: &mut egui::Ui, title: &str, default_open: bool, add: impl FnOnce(&mut egui::Ui)) {
    cubase_section(
        ui,
        SectionHeaderSpec {
            id: title,
            title,
            a11y_label: (title == "Keysounds").then_some("Keysounds section"),
            icon: None,
            default_open,
            dock: None,
        },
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

/// One Left Inspector section (`Selection` or `Sample & Routing`).
#[expect(clippy::too_many_arguments, reason = "borrowed Inspector state split cleanly for Dock drag")]
fn section(
    ui: &mut egui::Ui,
    app: &mut Application,
    scene: &SceneSnapshot,
    lanes: &Lanes,
    selection: &mut SelectionState,
    drums: bool,
    colour_unsaved: &mut bool,
    keys: bool,
    path: &Option<PathBuf>,
    which: Section,
    dock: Option<&mut Dock>,
) {
    match which {
        Section::Selection => {
            if !keys {
                crate::inspector_selection::show(ui, app, scene, lanes, selection, drums, path, dock);
            }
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
                    summary(ui, RichText::new(folder.map_or(row.name.clone(), |f| format!("{} · {f}", row.name))).size(12.0).family(crate::theme::semi_family()).color(p.text));
                    if let Some(file) = scene.lanes.get(row.scene_row).and_then(|l| l.sample.clone()) {
                        summary(ui, RichText::new(file).size(12.0).color(p.muted));
                    }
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
                            if swatches(ui, app, &row.colour_key, row.colour.as_deref(), colour_unsaved) {
                                ui.close();
                            }
                        });
                    });
                    let busy = app.is_busy() || app.is_stroke_open();
                    let lane = app.document().and_then(|d| d.composer.lanes.get(row.scene_row).cloned());
                    if button(ui, !busy && row.can_replace && lane.is_some(), "Replace sample…").clicked()
                        && let (Some(lane), Some(map)) = (lane, path.clone())
                        && let Some(file) = rfd::FileDialog::new().add_filter("Sample", &["wav", "ogg", "mp3"]).pick_file()
                        && let Err(error) = app.replace_lane_sample(&map, &lane, &file)
                    {
                        app.set_error(Some(error));
                    }
                },
            );
        }
        Section::Difficulty | Section::Bookmarks | Section::History => {}
    }
}

/// Right Zone `Difficulty` tab body: problem strip, coverage review, diff actions, and difficulty list.
pub fn show_difficulty_body(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Inspector, keys: bool) -> Option<Ask> {
    let Some(scene) = scene else {
        ui.label(RichText::new("Open a difficulty to start").weak());
        return None;
    };
    let busy = app.is_busy() || app.is_stroke_open();
    let path = app.document().map(|d| d.path.clone());
    let mut asked = None;
    egui::ScrollArea::vertical().id_salt("right-zone-difficulty").auto_shrink([false, false]).show(ui, |ui| {
        if let Some(time) = crate::problems::show_strip(ui, &crate::problems::strip_data(app, scene, &state.objects, state.view.0, state.view.1)) {
            app.seek(time);
        }
        crate::coverage::show(ui, app, scene, &mut state.coverage_filter);
        ui.add_space(6.0);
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
        ui.add_space(6.0);
        for difficulty in &scene.difficulties {
            let name = difficulty.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let current = path.as_deref() == Some(difficulty.as_path());
            if ui.selectable_label(current, name).clicked() && !current {
                app.request_open(difficulty.clone());
            }
        }
    });
    asked
}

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
            ui.label(RichText::new("No bookmarks. Add one at the playhead with + Add.").size(12.0).color(p.muted));
        });
    } else {
        egui::ScrollArea::vertical().id_salt("right-zone-bookmarks").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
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
    use dawsu_application::selection::SliderBodySelection;
    use dawsu_foundation::SampleSet;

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
