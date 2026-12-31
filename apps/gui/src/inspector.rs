//! The Inspector: the selection, the lane, the difficulty's coverage and actions, the bookmarks and
//! the history.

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

mod dialogs;

/// What the Inspector asks `main.rs` to run or open (Tauri `InspectorDifficulty` buttons).
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Generate,
    SwitchDifficulty(std::path::PathBuf),
    NewDifficulty,
    Copy,
    MergeSettings,
    TrackColor { keys: Vec<String>, label: String, current: Option<String>, at: egui::Pos2 },
    AssignDrumSlot { row_index: usize, set: dawsu_foundation::SampleSet, sound: dawsu_foundation::Hitsound, index: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BookmarkRow {
    pub time: f64,
    pub label: String,
    pub clock: String,
    pub current: bool,
}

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

#[path = "new_difficulty.rs"]
mod new_difficulty;
use new_difficulty::NewDifficultyModal;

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
    let dropped = state.dock.take_dropped();
    for (which, at) in state.dock.floating_left() {
        let window = egui::Window::new(which.title());
        // egui remembers where the window was before, so a new drop has to move it.
        let window = if dropped == Some(which) { window.current_pos(at) } else { window };
        window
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

pub fn button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    crate::controls::add_enabled(ui, enabled, egui::Button::new(RichText::new(text).size(12.0)).corner_radius(RADIUS_SMALL).min_size(egui::vec2(0.0, 26.0)))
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
                    let Some(row) = lanes.rows.iter().find(|r| r.names(active)) else {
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
                            keys: row.own_colour_keys(),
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
                        let active_stem = scene.lanes.get(row.scene_row).map(crate::drum_setup::drum_setup_slots::scene_slot_stem);
                        let slot_label = active_stem.as_deref().map_or("Unassigned".to_owned(), crate::drum_setup::drum_setup_slots::stem_label);
                        field_row(ui, "osu! slot", 32.0, |ui| {
                            let btn = ui
                                .add(
                                    egui::Button::new((
                                        RichText::new(&slot_label).size(11.0).color(p.text),
                                        crate::controls::arrow(crate::controls::Way::Down, p.text),
                                    ))
                                    .fill(p.control)
                                    .stroke(egui::Stroke::new(1.0, p.border))
                                    .corner_radius(egui::CornerRadius::same(RADIUS_SMALL)),
                                )
                                .on_hover_text("Change this drum lane's osu! hitsound slot directly");
                            crate::controls::named_list(ui, &btn, &slot_label);
                            egui::Popup::menu(&btn).show(|ui| {
                                let mut used_slots = std::collections::HashMap::new();
                                for other in drum_rows {
                                    if other.drum_row_index == Some(row_index) {
                                        continue;
                                    }
                                    if let Some(other_scene_row) = other.row
                                        && let Some(other_lane) = scene.lanes.get(other_scene_row)
                                    {
                                        let stem = crate::drum_setup::drum_setup_slots::scene_slot_stem(other_lane);
                                        let owner = other.name.clone().unwrap_or_else(|| other_lane.name.clone());
                                        used_slots.entry(stem).or_insert(owner);
                                    }
                                }
                                if let Some((set, sound, index)) = crate::drum_setup::drum_setup_slots::osu_slot_grid(
                                    ui,
                                    ("inspector-slot", row_index),
                                    active_stem.as_deref(),
                                    &used_slots,
                                    0,
                                    None,
                                ) {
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
                                keys: row.own_colour_keys(),
                                label: row.name.clone(),
                                current: row.colour.clone(),
                                at: pill_resp.rect.left_bottom(),
                            });
                        }
                    });
                    let busy = app.is_busy() || app.is_stroke_open();
                    let lane = app.document().and_then(|d| d.composer.lanes.get(active).cloned());
                    let missing = lane.as_ref().is_some_and(|id| {
                        let custom = match id {
                            dawsu_foundation::SampleIdentity::File(_) => true,
                            dawsu_foundation::SampleIdentity::Standard { index, .. } => index.get() > 1,
                        };
                        custom
                            && app
                                .document()
                                .and_then(|doc| doc.composer.hitsounds().lane(id))
                                .is_some_and(|l| matches!(l.source, dawsu_hitsounding::LaneSource::Skin))
                    });
                    let relink = missing && button(ui, !busy && row.can_replace, "Relink missing sample…").clicked();
                    if button(ui, !busy && lane.is_some(), "Edit sample…").clicked()
                        && let Err(err) = app.open_sample_editor_for_lane(active)
                    {
                        app.set_error(Some(err));
                    }
                    if (button(ui, !busy && row.can_replace && lane.is_some(), "Replace sample…").clicked() || relink)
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

/// `text` with the key the command has now, as in "Next bookmark (])".
fn key_tip(app: &Application, text: &str, command: &str) -> String {
    let key = app.keymap().keys_of(command).first().map(ToString::to_string);
    crate::status::tool_title(text, key.as_deref())
}

/// Right Zone `Bookmarks` tab body: add-at-playhead header, full-height scrollable bookmark list, and actions.
pub fn show_bookmarks_body(ui: &mut egui::Ui, app: &mut Application, state: &mut Inspector) {
    let p = crate::theme::palette();
    let locked = app.is_busy() || app.is_stroke_open();
    let path = app.document().map(|d| d.path.clone());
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
            if add_btn.on_hover_text(key_tip(app, "Add bookmark at the playhead", "addBookmark")).clicked() && ready {
                add_clicked = true;
            }
        });
    });
    ui.add_space(4.0);

    let footer_h = 74.0;
    let list_h = (ui.available_height() - footer_h).max(80.0);
    if rows.is_empty() {
        ui.allocate_ui(egui::vec2(ui.available_width(), list_h), |ui| {
            let text = format!("Press {} to mark the playhead.", key_tip(app, "+ Add", "addBookmark"));
            ui.label(RichText::new(text).size(12.0).color(p.muted));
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
                let dot_colour = if row.current { p.accent_text_on(p.selected) } else { p.secondary };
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
        if button(ui, nav_enabled, "Previous").on_hover_text(key_tip(app, "Previous bookmark", "previousBookmark")).clicked() {
            app.command("previousBookmark");
        }
        if button(ui, nav_enabled, "Next").on_hover_text(key_tip(app, "Next bookmark", "nextBookmark")).clicked() {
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
            let response = crate::controls::add_enabled(ui, !keys, egui::Button::selectable(row.current, text)).on_hover_text(&row.label);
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
#[path = "../../../tests/apps/gui/unit/inspector.rs"]
pub(crate) mod tests;
