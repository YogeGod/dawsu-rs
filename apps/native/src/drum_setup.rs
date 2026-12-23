//! Cubase-style 2-pane Drum Map Setup modal (`W3-Q1` Option A): left Drum maps sidebar +
//! Output selector, delegating the right 11-column sound table to `crate::drum_setup_table`.

use crate::drum_setup_table::right_sound_table;
use crate::drums::{DrumUi, act, is_same_drum_vst, poll_scan, report};
use crate::theme::{RADIUS_PANEL, RADIUS_SMALL};
use dawsu_application::vst3::Vst3PickFor;
use dawsu_application::{
    Application,
    drum_view::{DrumMapAction, DrumView, DrumViewSnapshot},
    drum_view_presets::PresetAction,
    view::SceneSnapshot,
};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

// Declared here, not in lib.rs, so the Drum Map Setup files stay together (issue #129 S4).
#[path = "drum_defaults.rs"]
pub(crate) mod drum_defaults;
#[path = "drum_setup_keys.rs"]
pub(crate) mod drum_setup_keys;
#[path = "drum_setup_listen.rs"]
pub(crate) mod drum_setup_listen;
#[path = "drum_setup_presets.rs"]
pub(crate) mod drum_setup_presets;
#[path = "drum_setup_slots.rs"]
pub(crate) mod drum_setup_slots;

const PITCH_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// Short Yamaha/Cubase pitch label matching `drums::format_midi_note_label` (`C1` = 36, `C-2` = 0, `G8` = 127).
pub fn format_pitch_short(note: Option<u8>) -> String {
    match note.filter(|n| *n <= 127) {
        Some(n) => format!("{}{}", PITCH_NAMES[usize::from(n % 12)], i32::from(n / 12) - 2),
        None => "—".into(),
    }
}

/// Parses a MIDI note from either an integer (`"0"`..`"127"`) or Yamaha/Cubase pitch name
/// (`"C1"` = 36, `"F#1"` = 42, `"Db1"` = 37, `"C-2"` = 0, `"G8"` = 127).
pub fn parse_midi_note_input(text: &str) -> Option<u8> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(num) = trimmed.parse::<i32>() {
        return (0..=127).contains(&num).then_some(num as u8);
    }
    let bytes = trimmed.as_bytes();
    let base: i32 = match bytes.first()?.to_ascii_uppercase() {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return None,
    };
    let mut idx = 1;
    let accidental: i32 = match bytes.get(idx).copied() {
        Some(b'#') => {
            idx += 1;
            1
        }
        Some(b'b' | b'B') => {
            idx += 1;
            -1
        }
        _ => 0,
    };
    let octave: i32 = trimmed.get(idx..)?.parse().ok()?;
    let midi = (octave + 2) * 12 + base + accidental;
    (0..=127).contains(&midi).then_some(midi as u8)
}

/// Computes the insertion gap index (`0..=row_rects.len()`) for a pointer at `pointer_y`.
pub fn drop_gap_index(pointer_y: f32, row_rects: &[Rect]) -> usize {
    for (idx, rect) in row_rects.iter().enumerate() {
        if pointer_y < rect.center().y {
            return idx;
        }
    }
    row_rects.len()
}

/// Converts `(from_index, insertion_gap, row_count)` into the `to_index` expected by
/// `Vec::remove(from); Vec::insert(to_index, row)`.
pub fn compute_move_destination(from: usize, gap: usize, len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    let from = from.min(len - 1);
    let gap = gap.min(len);
    if gap <= from {
        gap
    } else if gap == from + 1 {
        from
    } else {
        (gap - 1).min(len - 1)
    }
}

/// Persistent UI state for the 2-pane Drum Map Setup modal.
#[derive(Default)]
pub struct SetupState {
    pub drag_from: Option<usize>,
    pub rename_row: Option<(usize, String)>,
    pub rename_just_started: bool,
    pub inote_edits: HashMap<usize, String>,
    pub onote_edits: HashMap<usize, String>,
    pub rev: u64,
    /// Last-painted row rects (in screen coordinates) for drop-line math and `egui_kittest`.
    pub row_rects: Vec<Rect>,
    /// Last-painted leading grip handle rects (in screen coordinates) for `egui_kittest`.
    pub grip_rects: Vec<Rect>,
    /// Last-painted color swatch rects (in screen coordinates) for hover/Ctrl+Alt+Scroll color cycling.
    pub color_rects: Vec<Rect>,
    /// Multi-selected row indices for group editing (`Click`, `Ctrl+Click`, `Shift+Click`).
    pub selected_rows: std::collections::BTreeSet<usize>,
    /// Anchor row index for `Shift+Click` range selection.
    pub selection_anchor: Option<usize>,
    /// The row the arrow keys are on: the other end of a `Shift` range from the anchor.
    pub cursor: Option<usize>,
    /// The row to scroll into view, after an arrow key.
    pub scroll_to: Option<usize>,
    /// The row whose osu! lane picker Enter opens.
    pub open_lane_picker: Option<usize>,
    /// Rows to delete once this frame's rows are drawn.
    pub pending_delete: Option<Vec<usize>>,
    /// "Show MIDI columns" (P2-02 S5): In note, Out note and Channel. Off by default, session only.
    pub show_midi_columns: bool,
    /// The "Sample presets" section (issue #129).
    pub presets: drum_setup_presets::PresetsUi,
    /// The "Drum sound defaults" window.
    pub defaults: drum_defaults::DefaultsUi,
    /// The custom drum map (id, name) the trash button asked to remove, waiting for "Yes, remove".
    pub confirm_remove: Option<(String, String)>,
    /// "Auto-detect now" (or turning "Auto-detect on open" on) waits for "Yes, replace rows".
    pub confirm_auto_detect: Option<crate::drum_setup_table::AutoDetectAsk>,
    /// A double-clicked sound opened in the Sample Editor: this window closes so it shows.
    pub close_for_editor: bool,
    /// The file Save writes in a test, in place of the native save dialog.
    #[cfg(test)]
    pub save_path_for_test: Option<std::path::PathBuf>,
}

impl SetupState {
    pub fn sync_revision(&mut self, rev: u64, row_count: usize) {
        if self.rev != rev {
            self.drag_from = None;
            self.inote_edits.clear();
            self.onote_edits.clear();
            self.rename_row = None;
            self.rename_just_started = false;
            self.confirm_remove = None;
            self.confirm_auto_detect = None;
            self.rev = rev;
        }
        self.selected_rows.retain(|&i| i < row_count);
        if self.selection_anchor.is_some_and(|a| a >= row_count) {
            self.selection_anchor = None;
        }
        self.cursor = self.cursor.filter(|&c| c < row_count);
    }
}

/// Computes `(modal_width, modal_max_height, body_height)` for the Drum Map Setup dialog.
pub(crate) fn setup_modal_dimensions(screen: egui::Vec2) -> (f32, f32, f32) {
    let width = 1200.0f32.min((screen.x - 32.0).max(620.0));
    let max_height = 920.0f32.min((screen.y - 36.0).max(400.0));
    let body_h = (max_height - 124.0).max(260.0);
    (width, max_height, body_h)
}

/// Computes the vertical scroll height for the left-pane `Drum maps` list (`body_h` = modal body height).
/// Reserve 320 px for controls at 720p and above. On shorter windows the outer pane
/// scrolls so the maps list can keep 240 px and the presets remain reachable.
pub(crate) fn maps_list_height(body_h: f32) -> f32 {
    let generous = (body_h * 0.58).round();
    generous.min(body_h - 320.0).max(240.0)
}

/// Renders the Cubase 2-pane Drum Map Setup modal when `state.setup` is true.
pub fn show_setup_window(
    ctx: &egui::Context,
    app: &mut Application,
    drums: &mut DrumView,
    view: Option<&DrumViewSnapshot>,
    scene: Option<&SceneSnapshot>,
    state: &mut DrumUi,
) {
    drum_setup_presets::poll_import(app, drums);
    if !state.setup {
        state.setup_ui.presets.reset();
        state.setup_ui.defaults.open = false;
        return;
    }
    if state.scanning {
        poll_scan(app, state);
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    // If opened from menu while in Hitsounds mode before Drums view was ever toggled, initialize.
    let owned_view = if view.is_none() {
        let Some(map) = app.document().map(|d| d.path.clone()) else {
            state.setup = false;
            return;
        };
        if let Err(err) = drums.ensure_initialized(app, &map) {
            app.set_error(Some(err));
            state.setup = false;
            return;
        }
        drums.build_view(app, false).map(|d| d.drum_view)
    } else {
        None
    };
    let Some(view) = view.or(owned_view.as_ref()) else {
        state.setup = false;
        return;
    };
    state.setup_ui.sync_revision(drums.revision(), view.rows.len());

    let screen = ctx.content_rect();
    let (width, max_height, body_h) = setup_modal_dimensions(screen.size());
    let mut open = true;
    // Escape or a click outside closes only a child dialog drawn on top of Drum Map Setup.
    let child_open = state.setup_ui.defaults.open || state.pack.is_some() || state.rebuild.is_open();
    drums.track_window_edits(app);
    // Nor behind a message the app shows over this window.
    let on_top = ctx.memory(|m| m.top_modal_layer()).is_none_or(|layer| layer.id == egui::Id::unique("drum-map-setup"));
    if !child_open && on_top {
        drum_setup_keys::handle(ctx, app, drums, view, &mut state.setup_ui);
    }
    let mut spec = crate::chrome::ModalSpec::new("drum-map-setup", "Drum Map Setup", width);
    spec.max_height = max_height;

    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                left_maps_pane(ui, app, drums, view, state, body_h);
                right_sound_table(ui, app, drums, view, scene, state, body_h);
            });
        });
        let mut close_now = false;
        m.footer(|ui| {
            output_selector(ui, app, state);
            ui.add_space(6.0);
            drum_defaults::open_button(ui, &mut state.setup_ui.defaults);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::primary_button(ui, "Done", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });
    drum_defaults::show(ctx, app, drums, &mut state.setup_ui.defaults);
    open |= child_open;
    if std::mem::take(&mut state.setup_ui.close_for_editor) {
        open = false;
    }
    if !open {
        state.setup_ui.drag_from = None;
        state.setup_ui.confirm_remove = None;
        state.setup_ui.confirm_auto_detect = None;
    }
    state.setup = open;
}

fn left_maps_pane(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, view: &DrumViewSnapshot, state: &mut DrumUi, height: f32) {
    let p = crate::theme::palette();
    let pane_w = 256.0;
    egui::Frame::new().fill(p.panel).stroke(Stroke::new(1.0, p.border)).corner_radius(RADIUS_PANEL).inner_margin(8).show(ui, |ui| {
        ui.set_width(pane_w - 16.0);
        ui.set_min_height((height - 16.0).max(220.0));
        // The whole pane scrolls, so the Sample presets name field and status line never fall
        // under the footer on a short window.
        egui::ScrollArea::vertical().id_salt("drum-setup-left-pane").max_height((height - 16.0).max(220.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new("Drum maps").size(12.5).color(p.secondary).strong());
                ui.add_space(2.0);

                let list_h = maps_list_height(height);
                egui::ScrollArea::vertical().id_salt("drum-setup-maps-list").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    let mut showed_builtin_divider = false;
                    let mut showed_pack_divider = false;
                    for item in &view.maps {
                        if item.pack && !showed_pack_divider {
                            if view.maps.iter().any(|m| !m.pack) {
                                ui.add_space(6.0);
                            }
                            ui.label(RichText::new("Pack drum maps").size(10.5).color(p.muted));
                            showed_pack_divider = true;
                        } else if item.builtin && !item.pack && !showed_builtin_divider && view.maps.iter().any(|m| !m.builtin) {
                            ui.add_space(4.0);
                            ui.label(RichText::new("Built-in presets").size(10.5).color(p.muted));
                            showed_builtin_divider = true;
                        }
                        let row_w = ui.available_width();
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(row_w, 26.0), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, item.active, &item.name));
                        let fill = if item.active {
                            Color32::from_rgba_unmultiplied(90, 200, 250, 26)
                        } else if resp.hovered() {
                            p.hover
                        } else {
                            Color32::TRANSPARENT
                        };
                        let stroke = if item.active { Stroke::new(1.0, p.accent) } else { Stroke::NONE };
                        ui.painter().rect(rect, CornerRadius::same(RADIUS_SMALL), fill, stroke, egui::StrokeKind::Inside);
                        let ink = if item.active { p.text } else { p.secondary };
                        let mut job = egui::text::LayoutJob::simple_singleline(
                            item.name.clone(),
                            if item.active { crate::theme::semibold(12.0) } else { FontId::proportional(12.0) },
                            ink,
                        );
                        let max_text_w = (row_w - 14.0).max(20.0);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(max_text_w);
                        let galley = ui.fonts_mut(|f| f.layout_job(job));
                        let truncated = galley.size().x >= (max_text_w - 2.0);
                        ui.painter().galley(Pos2::new(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5), galley, ink);
                        let resp = if truncated { resp.on_hover_text(&item.name) } else { resp };
                        if resp.clicked() && !item.active {
                            act(app, drums, DrumMapAction::SelectMap { id: item.id.clone() });
                        }
                    }
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if sidebar_btn(ui, "+ New Map", 116.0, true, false).clicked() {
                        act(app, drums, DrumMapAction::NewMap);
                    }
                    if sidebar_btn(ui, "Copy", 116.0, true, false).clicked() {
                        act(app, drums, DrumMapAction::CopyActiveMap);
                    }
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if sidebar_btn(ui, "Load", 96.0, true, false).clicked()
                        && let Some(map) = app.document().map(|d| d.path.clone())
                        && let Some(file) = rfd::FileDialog::new().set_title("Load drum map").add_filter("Drum maps", &["dawsudrum", "drm", "nka"]).pick_file()
                    {
                        // Read on the worker; `drum_setup_presets::poll_import` takes it in.
                        let result = drums.request_import(app, &map, &file, true);
                        report(app, result);
                    }
                    if sidebar_btn(ui, "Save", 96.0, true, false).clicked() {
                        let result = export_active(app, drums, &view.name, &mut state.setup_ui);
                        report(app, result);
                    }
                    let active_is_custom = view.maps.iter().any(|m| m.active && !m.builtin);
                    let rm = sidebar_btn(ui, "🗑", 32.0, active_is_custom, true);
                    rm.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, active_is_custom, "Remove drum map"));
                    if rm
                        .on_hover_text(if active_is_custom { "Remove selected custom drum map" } else { "Built-in and pack presets cannot be removed" })
                        .clicked()
                    {
                        // Removing deletes the map's file from disk: ask first (UX review H1).
                        let name = view.maps.iter().find(|m| m.active).map_or_else(|| view.name.clone(), |m| m.name.clone());
                        state.setup_ui.confirm_remove = Some((view.active_id.clone(), name));
                    }
                });
                confirm_remove(ui, app, drums, &mut state.setup_ui);
                drum_setup_presets::export_samples_picker(ui, app, drums, &mut state.setup_ui.presets);

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);
                drum_setup_presets::presets_section(ui, app, drums, &mut state.setup_ui.presets, &mut state.pack);
            });
        });
    });
}

/// "Remove \"name\"?" with Yes, remove and Cancel, while the trash button's question is open.
/// Removes the map that was asked about, even when another one is active by now.
fn confirm_remove(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, setup: &mut SetupState) {
    let Some((id, name)) = setup.confirm_remove.clone() else { return };
    let p = crate::theme::palette();
    ui.add_space(4.0);
    ui.label(RichText::new(format!("Remove \"{name}\"? Its file is deleted from disk.")).size(11.5).color(p.warning));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if sidebar_btn(ui, "Yes, remove", 84.0, true, true).clicked() {
            setup.confirm_remove = None;
            act(app, drums, DrumMapAction::RemoveMap { id });
        }
        if sidebar_btn(ui, "Cancel", 68.0, true, false).clicked() {
            setup.confirm_remove = None;
        }
    });
}

pub(crate) fn sidebar_btn(ui: &mut egui::Ui, label: &str, width: f32, enabled: bool, danger: bool) -> egui::Response {
    let p = crate::theme::palette();
    let ink = if !enabled {
        p.disabled
    } else if danger {
        p.error
    } else {
        p.text
    };
    let fill = if danger && enabled { Color32::from_rgba_unmultiplied(255, 69, 58, 28) } else { p.control };
    let stroke = if danger && enabled { Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 69, 58, 120)) } else { Stroke::new(1.0, p.border) };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).size(11.5).color(ink)).fill(fill).stroke(stroke).corner_radius(RADIUS_SMALL).min_size(egui::vec2(width, 25.0)),
    )
}

/// The `.vst3` file to read: the native file dialog, or the test's path. Inside a bundle folder
/// the user picks the file in `Contents\x86_64-win`; the reader maps it back to the bundle.
pub(crate) fn pick_vst3_file() -> Option<PathBuf> {
    #[cfg(test)]
    return VST3_PICK_FOR_TEST.with(|p| p.borrow_mut().take());
    #[cfg(not(test))]
    rfd::FileDialog::new().set_title("Choose a VST3 instrument").add_filter("VST3 plug-in", &["vst3"]).pick_file()
}

#[cfg(test)]
thread_local! {
    /// The file `pick_vst3_file` answers in a test.
    pub(crate) static VST3_PICK_FOR_TEST: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// The plug-in's name for "Reading …" lines: the file name without `.vst3`.
pub(crate) fn vst3_display_name(path: &Path) -> String {
    path.file_stem().map_or_else(|| "VST3".to_string(), |s| s.to_string_lossy().into_owned())
}

/// Takes a finished "Load VST3 file…" pick: the list learns the plug-in, and its first
/// instrument loads on the worker. The name of the plug-in still being read, if any.
fn take_drum_pick(ui: &egui::Ui, app: &mut Application, state: &mut DrumUi) -> Option<String> {
    if let Some(done) = app.poll_vst3_pick(Vst3PickFor::DrumKit) {
        if !state.scanning {
            poll_scan(app, state);
        }
        match done.first_instrument() {
            Ok(choice) => state.load.start(app, choice.path.clone(), Some(choice.uid.clone()), None),
            Err(error) => app.set_error(Some(format!("Load VST3 {}: {error}", vst3_display_name(&done.path)))),
        }
    }
    let reading = app.vst3_pick_running(Vst3PickFor::DrumKit).map(vst3_display_name)?;
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    Some(reading)
}

fn output_selector(ui: &mut egui::Ui, app: &mut Application, state: &mut DrumUi) {
    let p = crate::theme::palette();
    let reading = take_drum_pick(ui, app, state);
    let loading = app.is_drum_vst_loading();
    let live = app.drum_vst().map(|v| (v.plugin_name.clone(), v.plugin_uid.clone().unwrap_or_default(), v.plugin_path.clone(), v.is_enabled()));
    let active_label = if let Some(name) = &reading {
        format!("Reading {name}…")
    } else if loading {
        "Loading VST3…".to_string()
    } else if let Some((name, _, _, true)) = &live {
        name.clone()
    } else {
        crate::drums::LANE_SAMPLES.to_string()
    };
    ui.label(RichText::new("Output").size(11.5).color(p.muted));
    egui::ComboBox::from_id_salt("drum-setup-output").selected_text(active_label).width(164.0).truncate().show_ui(ui, |ui| {
        if !state.scanning {
            poll_scan(app, state);
        }
        let plugins = state.scanned_plugins().to_vec();
        let query = if plugins.is_empty() { String::new() } else { crate::list_filter::chip(ui, "drum-setup-output-filter", "Type to filter instruments…") };
        let bank_on = !loading && !live.as_ref().is_some_and(|l| l.3);
        let show_lane_samples = query.is_empty() || crate::drums::LANE_SAMPLES.to_lowercase().contains(&query.to_lowercase());
        if show_lane_samples && ui.selectable_label(bank_on, crate::drums::LANE_SAMPLES).clicked() && live.is_some() {
            app.set_drum_vst_enabled(false);
        }
        if !plugins.is_empty() {
            let matches = crate::list_filter::filter_indices(&plugins, &query, |c| c.name.clone());
            if !matches.is_empty() {
                ui.separator();
                ui.label(RichText::new("VST3 instruments").weak().small());
            } else if !show_lane_samples {
                crate::list_filter::empty_notice(ui, &query);
            }
            for idx in matches {
                let choice = &plugins[idx];
                let choice_path = choice.path.to_string_lossy();
                let on = live.as_ref().is_some_and(|l| l.3 && is_same_drum_vst(&l.1, &l.2, &choice.uid, &choice_path));
                if ui.selectable_label(on, &choice.name).clicked() {
                    let same = live.as_ref().is_some_and(|l| is_same_drum_vst(&l.1, &l.2, &choice.uid, &choice_path));
                    if same {
                        app.set_drum_vst_enabled(true);
                    } else {
                        // Non-blocking async load (M1: never block 60 Hz UI thread), the
                        // same load path as the instrument slot's; `drums::windows` reports it.
                        state.load.start(app, choice.path.clone(), Some(choice.uid.clone()), None);
                    }
                }
            }
        }
        ui.separator();
        if ui.add_enabled(!state.scanning, egui::Button::new(if state.scanning { "Scanning…" } else { "Scan VST3…" })).clicked() {
            app.spawn_vst3_scan(false);
            state.scanning = true;
        }
        // Reads only the chosen plug-in; the library scan above is not needed first.
        if ui.add_enabled(reading.is_none(), egui::Button::new("Load VST3 file…")).clicked()
            && let Some(path) = pick_vst3_file()
            && let Err(error) = app.spawn_vst3_pick(&path, Vst3PickFor::DrumKit)
        {
            app.set_error(Some(error));
        }
    });
}

/// The file Save writes: the native save dialog, or the test's path.
#[cfg_attr(not(test), allow(unused_variables))]
fn pick_save_path(setup: &mut SetupState, title: &str, suggested_name: &str) -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(path) = setup.save_path_for_test.take() {
        return Some(path);
    }
    rfd::FileDialog::new().set_title(title).set_file_name(format!("{suggested_name}.dawsudrum")).add_filter("dawsu! drum map", &["dawsudrum"]).save_file()
}

fn export_active(app: &mut Application, drums: &mut DrumView, suggested_name: &str, setup: &mut SetupState) -> Result<(), String> {
    let samples = setup.presets.export_samples.clone();
    if samples.is_some() && app.sample_preset_job_running() {
        return Err("Wait for the current sample preset job to finish.".into());
    }
    let title = if samples.is_some() { "Save drum map with samples" } else { "Save drum map" };
    let Some(path) = pick_save_path(setup, title, suggested_name) else {
        return Ok(());
    };
    if let Some(id) = samples {
        // Read, written and checked on the preset worker; the Sample presets status line shows
        // the outcome.
        drum_setup_presets::send(app, drums, &mut setup.presets, PresetAction::Export { id, path });
        return Ok(());
    }
    drums.export_active_to_path(app, Path::new(&path))?;
    crate::toasts::show(crate::toasts::Input {
        tone: "success",
        title: "Saved drum map".into(),
        body: dawsu_foundation::display_path(&path),
        ..Default::default()
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_parser_round_trips_all_128_yamaha_cubase_midi_notes() {
        for note in 0..=127u8 {
            let label = format_pitch_short(Some(note));
            assert_eq!(parse_midi_note_input(&label), Some(note), "note {note} -> {label}");
        }
        assert_eq!(format_pitch_short(Some(36)), "C1");
        assert_eq!(format_pitch_short(Some(60)), "C3");
        assert_eq!(format_pitch_short(Some(0)), "C-2");
        assert_eq!(format_pitch_short(Some(127)), "G8");
        assert_eq!(format_pitch_short(None), "—");
        assert_eq!(parse_midi_note_input("db1"), Some(37));
        assert_eq!(parse_midi_note_input("36"), Some(36));
        assert_eq!(parse_midi_note_input("128"), None);
        assert_eq!(parse_midi_note_input("-1"), None);
        assert_eq!(parse_midi_note_input("H3"), None);
    }

    #[test]
    fn drop_gap_and_move_destination_handle_up_down_and_boundaries() {
        let rects: Vec<Rect> = (0..4).map(|i| Rect::from_min_size(Pos2::new(0.0, i as f32 * 30.0), egui::vec2(400.0, 28.0))).collect();
        assert_eq!(drop_gap_index(5.0, &rects), 0);
        assert_eq!(drop_gap_index(20.0, &rects), 1);
        assert_eq!(drop_gap_index(70.0, &rects), 2);
        assert_eq!(drop_gap_index(115.0, &rects), 4);

        // Downward drags: gap after row 2 (gap = 3) moves row 0 -> index 2.
        assert_eq!(compute_move_destination(0, 0, 4), 0);
        assert_eq!(compute_move_destination(0, 1, 4), 0);
        assert_eq!(compute_move_destination(0, 2, 4), 1);
        assert_eq!(compute_move_destination(0, 3, 4), 2);
        assert_eq!(compute_move_destination(0, 4, 4), 3);
        // Upward drags: gap before row 1 (gap = 1) moves row 3 -> index 1.
        assert_eq!(compute_move_destination(3, 0, 4), 0);
        assert_eq!(compute_move_destination(3, 1, 4), 1);
        assert_eq!(compute_move_destination(3, 3, 4), 3);
        assert_eq!(compute_move_destination(3, 4, 4), 3);
    }

    /// A 16-bit mono WAV of `n` samples at `level`.
    fn wav(n: usize, level: i16) -> Vec<u8> {
        let data = (n * 2) as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&44_100u32.to_le_bytes());
        out.extend_from_slice(&88_200u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data.to_le_bytes());
        for _ in 0..n {
            out.extend_from_slice(&level.to_le_bytes());
        }
        out
    }

    /// Issue #129 (PL-I129): Drum Map Setup's Save carries the samples of the preset chosen in
    /// "Include samples from preset", through the preset worker; there is no separate button.
    #[test]
    fn kittest_drum_map_setup_save_includes_preset_samples() {
        use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map};
        use dawsu_hitsounding::drums::{DrumAudio, DrumMap, DrumRow, read_dawsudrum, write_dawsudrum};
        use dawsu_test_support::Scratch;
        use egui_kittest::kittest::Queryable;

        let scratch = Scratch::new("kittest-drum-map-save-with-samples");
        let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Save With Samples (Tests) [Test].osu");
        // One sample for each hit sound of each set, so the preset fits whatever rows the kit has.
        let mut rows = Vec::new();
        let mut audio = Vec::new();
        for (i, set) in ["normal", "soft", "drum"].into_iter().enumerate() {
            for (j, sound) in ["hitnormal", "hitwhistle", "hitfinish", "hitclap"].into_iter().enumerate() {
                let key = format!("Skin|{set}-{sound}");
                let n = (i * 4 + j) as u64;
                rows.push(DrumRow {
                    id: format!("e3000000-0000-4000-8000-{n:012x}"),
                    name: format!("{set} {sound}"),
                    lane: None,
                    slot: Some(key.clone()),
                    midi_note: None,
                    choke_group: None,
                    input_note: None,
                    midi_channel: None,
                    strength: None,
                    input_velocity: None,
                    snap_divisor: None,
                    muted: false,
                    piece: None,
                    kind: dawsu_hitsounding::drums::DrumKind::Other,
                    color: None,
                });
                audio.push(DrumAudio { lane: key.clone(), slot: key, bytes: wav(64 + n as usize, 1000 + n as i16) });
            }
        }
        let id = "e4000000-0000-4000-8000-000000000001";
        let preset = DrumMap { id: id.into(), name: "Export kit".into(), rows, audio };
        let dir = scratch.path("data").join("drum-maps").join("sample-presets");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{id}.dawsudrum")), write_dawsudrum(&preset).unwrap()).unwrap();

        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, map_path);
        harness.state_mut().drum_ui.setup = true;
        harness.run_steps(3);
        // The preset list is read on the worker when the window opens.
        for _ in 0..400 {
            harness.run_steps(1);
            let state = harness.state();
            if !state.app.sample_preset_job_running() && !state.app.sample_presets().is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(harness.query_by_label("Save map with these samples…").is_none(), "no separate button");
        harness.get_by_value("No samples").click();
        harness.run_steps(2);
        harness.get_by_label("Export kit").click();
        harness.run_steps(2);

        let out = scratch.path("Exported.dawsudrum");
        harness.state_mut().drum_ui.setup_ui.save_path_for_test = Some(out.clone());
        // The title bar has a Save too; Drum Map Setup's window is drawn after it.
        harness.query_all_by_label("Save").last().expect("Drum Map Setup's Save").click();
        harness.run_steps(1);
        for _ in 0..400 {
            harness.run_steps(1);
            let state = harness.state();
            if !state.app.sample_preset_job_running() && state.drum_ui.setup_ui.presets.status.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        harness.run_steps(2);
        let status = harness.state().drum_ui.setup_ui.presets.status.clone();
        let status = status.expect("Save reports").expect("Save succeeds");
        assert!(status.starts_with("Saved drum map "), "{status}");
        let saved = read_dawsudrum(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert!(!saved.audio.is_empty(), "the saved drum map carries the preset's samples");
        assert!(harness.state().app.error().is_none());
    }

    /// UX review L5: a typed note that does not parse is named, not dropped without a word.
    #[test]
    fn a_note_that_does_not_parse_says_why() {
        use crate::drum_setup_table::note_input_error;
        assert_eq!(note_input_error("C1"), None);
        assert_eq!(note_input_error(" 36 "), None);
        assert_eq!(note_input_error(""), None);
        assert_eq!(note_input_error("—"), None);
        assert_eq!(note_input_error("H3").as_deref(), Some("\"H3\" is not a MIDI note. Type 0 to 127, or a note name such as C1 or F#1."));
        assert!(note_input_error("128").is_some());
    }

    type Harness = egui_kittest::Harness<'static, crate::Native>;

    /// UX review L5: Rename is on the instrument name's right-click menu too.
    #[test]
    fn kittest_rename_from_the_right_click_menu() {
        use dawsu_test_support::Scratch;
        use egui_kittest::kittest::Queryable;

        let scratch = Scratch::new("kittest-drum-map-rename-menu");
        let mut harness = open_setup(&scratch, "dawsu! - Rename Menu (Tests) [Test].osu");
        let row = harness.state().drum_view.as_ref().unwrap().rows[0].clone();
        harness.query_all_by_label(&row.name).last().expect("the row's name").click_secondary();
        harness.run_steps(2);
        harness.get_by_label("Rename").click();
        harness.run_steps(2);
        let renaming = harness.state().drum_ui.setup_ui.rename_row.clone();
        assert_eq!(renaming.map(|(index, _)| index), Some(row.index), "Rename opens the name field");
    }

    /// Opens a copied map with Drum Map Setup open and its first jobs settled.
    fn open_setup(scratch: &dawsu_test_support::Scratch, file_name: &str) -> Harness {
        use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
        let map_path = copy_fixture_map(scratch, "synthetic/custom-samples-and-edges.osu", file_name);
        let mut harness = build_harness(scratch);
        open_copied_map(&mut harness, map_path);
        harness.state_mut().drum_ui.setup = true;
        harness.run_steps(3);
        settle_jobs(&mut harness, "after opening Drum Map Setup");
        harness
    }

    fn custom_map_count(harness: &Harness) -> usize {
        harness.state().drum_view.as_ref().unwrap().maps.iter().filter(|m| !m.builtin).count()
    }

    /// UX review H1: the trash button deletes the map's file from disk, so it asks first; Cancel
    /// keeps the map and "Yes, remove" removes it.
    #[test]
    fn kittest_removing_a_custom_drum_map_asks_first() {
        use crate::smoke_tests::settle_jobs;
        use dawsu_test_support::Scratch;
        use egui_kittest::kittest::Queryable;

        let scratch = Scratch::new("kittest-drum-map-remove-asks");
        let mut harness = open_setup(&scratch, "dawsu! - Remove Asks (Tests) [Test].osu");
        harness.get_by_label("+ New Map").click();
        harness.run_steps(3);
        assert_eq!(custom_map_count(&harness), 1);

        settle_jobs(&mut harness, "before Remove drum map");
        harness.get_by_label("Remove drum map").click();
        harness.run_steps(3);
        assert_eq!(custom_map_count(&harness), 1, "one click on the trash button removes nothing");
        assert!(harness.query_by_label("Yes, remove").is_some(), "the trash button asks first");

        harness.query_all_by_label("Cancel").last().expect("the question's Cancel").click();
        harness.run_steps(3);
        assert_eq!(custom_map_count(&harness), 1, "Cancel keeps the map");
        assert!(harness.query_by_label("Yes, remove").is_none());

        harness.get_by_label("Remove drum map").click();
        harness.run_steps(3);
        settle_jobs(&mut harness, "before Yes, remove");
        harness.get_by_label("Yes, remove").click();
        harness.run_steps(3);
        assert_eq!(custom_map_count(&harness), 0, "Yes, remove removes the map");
        assert!(harness.state().app.error().is_none());
    }

    /// UX review M3: "Auto-detect now" and switching "Auto-detect on open" on replace the drum rows
    /// and drop this difficulty's row edits, so both ask first.
    #[test]
    fn kittest_auto_detect_asks_before_replacing_rows() {
        use crate::smoke_tests::settle_jobs;
        use dawsu_test_support::Scratch;
        use egui_kittest::kittest::Queryable;

        let scratch = Scratch::new("kittest-drum-map-auto-detect-asks");
        let mut harness = open_setup(&scratch, "dawsu! - Auto Detect Asks (Tests) [Test].osu");
        let rows = |h: &Harness| h.state().drum_view.as_ref().unwrap().rows.len();
        let before = rows(&harness);
        harness.get_by_label("+ Add Sound").click();
        harness.run_steps(3);
        let edited = rows(&harness);
        assert_eq!(edited, before + 1, "the row edit lands");

        settle_jobs(&mut harness, "before Auto-detect now");
        harness.get_by_label("Auto-detect now").click();
        harness.run_steps(3);
        assert_eq!(rows(&harness), edited, "one click on Auto-detect now replaces nothing");
        assert!(harness.query_by_label("Yes, replace rows").is_some(), "Auto-detect now asks first");
        harness.query_all_by_label("Cancel").last().expect("the question's Cancel").click();
        harness.run_steps(3);
        assert_eq!(rows(&harness), edited, "Cancel keeps the edited rows");
        assert!(harness.query_by_label("Yes, replace rows").is_none());

        if harness.state().drum_view.as_ref().unwrap().auto_detect {
            // Switching it off replaces nothing, so it does not ask.
            settle_jobs(&mut harness, "before switching Auto-detect on open off");
            harness.get_by_label("Options").click();
            harness.run_steps(3);
            harness.get_by_label("Auto-detect on open").click();
            harness.run_steps(3);
            assert!(harness.query_by_label("Yes, replace rows").is_none(), "switching it off does not ask");
            assert!(!harness.state().drum_view.as_ref().unwrap().auto_detect);
        }
        let edited = rows(&harness);
        harness.get_by_label("Options").click();
        harness.run_steps(3);
        harness.get_by_label("Auto-detect on open").click();
        harness.run_steps(3);
        assert!(!harness.state().drum_view.as_ref().unwrap().auto_detect, "switching it on waits for the answer");
        assert_eq!(rows(&harness), edited);
        assert!(harness.query_by_label("Yes, replace rows").is_some(), "switching it on asks first");
        settle_jobs(&mut harness, "before Yes, replace rows");
        harness.get_by_label("Yes, replace rows").click();
        harness.run_steps(3);
        assert!(harness.state().drum_view.as_ref().unwrap().auto_detect, "Yes turns it on");
        assert!(harness.query_by_label("Yes, replace rows").is_none());
        assert!(harness.state().app.error().is_none());
    }

    /// A `.vst3` bundle whose `moduleinfo.json` names one instrument (no sidecar needed).
    fn moduleinfo_bundle(root: &Path, name: &str) -> PathBuf {
        let bundle = root.join(format!("{name}.vst3"));
        fs_create(&bundle.join("Contents").join("Resources"));
        #[cfg(target_os = "windows")]
        let inner = bundle.join("Contents").join("x86_64-win").join(format!("{name}.vst3"));
        #[cfg(target_os = "macos")]
        let inner = bundle.join("Contents").join("MacOS").join(name);
        #[cfg(all(unix, not(target_os = "macos")))]
        let inner = bundle.join("Contents").join("x86_64-linux").join(format!("{name}.so"));
        fs_create(inner.parent().unwrap());
        std::fs::write(&inner, b"bin").unwrap();
        let info = serde_json::json!({
            "Factory Info": { "Vendor": "Test Audio" },
            "Classes": [{ "CID": "0123456789ABCDEF0123456789ABCDEF", "Category": "Audio Module Class", "Name": name, "Sub Categories": ["Instrument"] }]
        });
        std::fs::write(bundle.join("Contents").join("Resources").join("moduleinfo.json"), info.to_string()).unwrap();
        bundle
    }

    fn fs_create(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
    }

    /// R-VST3-SINGLE-LOAD: "Load VST3 file…" reads only the chosen plug-in and lists it; the
    /// plug-in in the library folder stays unscanned, and Scan VST3 never runs.
    #[test]
    fn kittest_load_vst3_file_reads_only_that_plugin() {
        use crate::smoke_tests::step_until;
        use dawsu_test_support::Scratch;
        use egui_kittest::kittest::Queryable;

        let scratch = Scratch::new("kittest-drum-vst3-single-pick");
        let mut harness = open_setup(&scratch, "dawsu! - Single Pick (Tests) [Test].osu");
        let library = scratch.path("vst3-library");
        moduleinfo_bundle(&library, "Library Kit");
        let picked = moduleinfo_bundle(&scratch.path("elsewhere"), "Picked Kit");
        harness.state_mut().app.set_vst3_manager_for_test(
            dawsu_application::vst3::Vst3Manager::with_search_dirs(vec![library])
                .with_host_executable(scratch.path("missing-host.exe"))
                .with_blacklist_path(scratch.path("data").join("vst3-blacklist.json")),
        );
        harness.run_steps(2);

        // The file dialog answers the file inside the bundle, as Windows' dialog does.
        let inner = std::fs::read_dir(picked.join("Contents")).unwrap().flatten().find(|e| e.path().is_dir() && e.file_name() != "Resources").unwrap().path();
        let inner_file = std::fs::read_dir(&inner).unwrap().flatten().next().unwrap().path();
        VST3_PICK_FOR_TEST.with(|p| *p.borrow_mut() = Some(inner_file));
        harness.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some(crate::drums::LANE_SAMPLES)).click();
        harness.run_steps(2);
        harness.get_by_label("Load VST3 file…").click();
        harness.run_steps(1);
        step_until(&mut harness, std::time::Duration::from_secs(10), |n| n.app.vst3_pick_running(Vst3PickFor::DrumKit).is_none());
        harness.run_steps(3);

        let names: Vec<String> = harness.state().app.scanned_vst3_plugins().iter().map(|p| p.name.clone()).collect();
        assert_eq!(names, ["Picked Kit"], "only the picked plug-in was read");
        assert_eq!(harness.state().app.scanned_vst3_plugins()[0].path, picked, "the inner file maps to its bundle");
        assert!(!harness.state().drum_ui.scanning, "no library scan ran");
        assert!(harness.state().drum_ui.scanned_plugins().iter().any(|c| c.name == "Picked Kit"), "the Output list shows it");
    }

    #[test]
    fn drum_map_setup_scroll_room_is_generous_on_900p_and_1080p() {
        let (_w_cramped, _h_cramped, body_cramped) = setup_modal_dimensions(egui::vec2(1024.0, 640.0));
        assert!(maps_list_height(body_cramped) >= 240.0, "even on 640p, maps list stays comfortably scrollable");

        let (_, _, body_720) = setup_modal_dimensions(egui::vec2(1280.0, 720.0));
        assert!(body_720 - maps_list_height(body_720) >= 320.0, "keep room for the preset controls at 720p");

        let (w_900, _h_900, body_900) = setup_modal_dimensions(egui::vec2(1600.0, 900.0));
        let list_900 = maps_list_height(body_900);
        assert!(w_900 >= 1180.0, "wide modal on 1600x900, got {w_900}");
        assert!(list_900 >= 260.0, "maps list scroll height on 900p must be >= 260 px, got {list_900}");

        let (_w_1080, _h_1080, body_1080) = setup_modal_dimensions(egui::vec2(1920.0, 1080.0));
        let list_1080 = maps_list_height(body_1080);
        assert!(list_1080 >= 360.0, "maps list scroll height on 1080p must be >= 360 px, got {list_1080}");
    }

    #[test]
    fn kittest_drum_map_setup_lists_and_selects_pack_drum_maps() {
        use crate::smoke_tests::settle_jobs;
        use dawsu_test_support::Scratch;
        use egui_kittest::kittest::{NodeT, Queryable};

        let scratch = Scratch::new("kittest-drum-map-pack-list");
        let mut harness = open_setup(&scratch, "dawsu! - Pack Drum Maps (Tests) [Test].osu");
        assert!(harness.query_by_label("Pack drum maps").is_some(), "sidebar shows Pack drum maps section");
        assert!(harness.query_by_label("midorijeon [BASIC] Metal").is_some(), "community pack drum map is listed");

        settle_jobs(&mut harness, "before selecting pack drum map");
        harness.get_by_label("midorijeon [BASIC] Metal").click_accesskit();
        harness.run_steps(3);
        let view = harness.state().drum_view.as_ref().unwrap();
        assert_eq!(view.name, "midorijeon [BASIC] Metal");
        assert!(!view.rows.is_empty(), "selected pack drum map loads its rows");
        assert!(harness.get_by_label("Remove drum map").accesskit_node().is_disabled(), "Remove button stays disabled for pack drum maps");
        assert!(harness.state().app.error().is_none());
    }
}
