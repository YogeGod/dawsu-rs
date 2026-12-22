//! Right-pane Cubase-style drum sound table (plain headers; MIDI columns optional) and vertical-grip drag-to-reorder logic
//! for the Drum Map Setup modal (`apps/native/src/drum_setup.rs`).

use crate::drum_setup::drum_setup_slots;
use crate::drum_setup::{compute_move_destination, drop_gap_index, format_pitch_short, parse_midi_note_input, sidebar_btn};
use crate::drums::{DrumUi, act, drum_row_to_midi_note};
use dawsu_application::{
    Application,
    drum_view::{DrumMapAction, DrumSetupRow, DrumView, DrumViewSnapshot},
    view::SceneSnapshot,
};
use dawsu_hitsounding::drums::VALID_SNAP_DIVISORS;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke};

pub(crate) fn right_sound_table(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    view: &DrumViewSnapshot,
    scene: Option<&SceneSnapshot>,
    state: &mut DrumUi,
    height: f32,
) {
    let p = crate::theme::palette();
    let choices: Vec<(String, String, Option<String>)> = view
        .lanes
        .iter()
        .map(|item| {
            let scene_lane = scene.and_then(|s| s.lanes.iter().find(|l| l.source_key == item.scene_key || l.key == item.scene_key));
            let sample = scene_lane.and_then(|l| l.sample.clone());
            let label = match sample {
                Some(sample) if !item.name.contains(&sample) => format!("{} ({sample})", item.name),
                Some(_) => item.name.clone(),
                None => drum_setup_slots::lane_slot_stem(&item.key)
                    .filter(|stem| drum_setup_slots::stem_file(stem) != stem)
                    .map_or_else(|| item.name.clone(), |stem| drum_setup_slots::stem_label(&stem)),
            };
            let set = scene_lane.and_then(|l| l.group).map(str::to_string);
            (item.key.clone(), label, set)
        })
        .collect();
    let vst_live = app.drum_vst().is_some_and(|v| v.is_enabled());
    let vst_name = app.drum_vst().map(|v| v.plugin_name.clone());
    let colours: Vec<RowColour> = view.rows.iter().map(|row| row_colour(row, view, scene)).collect();

    ui.vertical(|ui| {
        drum_setup_slots::group_edit_bar(ui, app, drums, view, &choices, state);
        // Detect wheel cycling over color swatches (plain scroll or Ctrl+Alt+Scroll) or anywhere
        // over a row (Ctrl+Alt+Scroll) BEFORE the vertical ScrollArea consumes wheel events.
        let hover_pos = ui.input(|i| i.pointer.hover_pos());
        let color_wheel_step = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::MouseWheel { delta, modifiers, .. } if delta.y != 0.0 => {
                    let ctrl_alt = (modifiers.ctrl || modifiers.command) && modifiers.alt;
                    let on_swatch = hover_pos.is_some_and(|pos| state.setup_ui.color_rects.iter().any(|r| r.contains(pos)));
                    let on_row = ctrl_alt && hover_pos.is_some_and(|pos| state.setup_ui.row_rects.iter().any(|r| r.contains(pos)));
                    if on_swatch || on_row { Some(if delta.y < 0.0 { 1 } else { -1 }) } else { None }
                }
                _ => None,
            })
        });
        if let (Some(step), Some(pos)) = (color_wheel_step, hover_pos) {
            let target_idx =
                state.setup_ui.color_rects.iter().position(|r| r.contains(pos)).or_else(|| state.setup_ui.row_rects.iter().position(|r| r.contains(pos)));
            if let Some(idx) = target_idx
                && let Some(row) = view.rows.get(idx)
            {
                let next = crate::colour::cycle_lane_colour(row.color.as_deref(), step);
                drum_setup_slots::apply_color_to_targets(app, drums, row, &state.setup_ui.selected_rows, next);
                // Consume the wheel event so the table does not scroll while cycling swatch colors.
                ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::MouseWheel { .. })));
            }
        }
        let table_w = ui.available_width();
        egui::ScrollArea::horizontal().id_salt("drum-setup-table-h").show(ui, |ui| {
            ui.set_min_width(table_w.min(820.0));
            table_header_row(ui, state.setup_ui.show_midi_columns);
            ui.separator();

            state.setup_ui.row_rects.clear();
            state.setup_ui.grip_rects.clear();
            state.setup_ui.color_rects.clear();
            let mut pending_move: Option<(usize, usize)> = None;
            let scroll_h = (height - if state.setup_ui.selected_rows.len() > 1 { 108.0 } else { 74.0 }).max(160.0);
            let scroll_resp = egui::ScrollArea::vertical().id_salt("drum-setup-table-v").max_height(scroll_h).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for (row, colour) in view.rows.iter().zip(&colours) {
                    let (row_rect, grip_rect, color_rect) =
                        sound_row(ui, app, drums, row, &view.rows, &choices, (vst_live, vst_name.as_deref()), colour, state);
                    state.setup_ui.row_rects.push(row_rect);
                    state.setup_ui.grip_rects.push(grip_rect);
                    state.setup_ui.color_rects.push(color_rect);
                }
            });

            if let Some(from) = state.setup_ui.drag_from {
                let cancel = from >= view.rows.len() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                if cancel {
                    state.setup_ui.drag_from = None;
                } else {
                    let pointer = ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()));
                    let primary_down = ui.input(|i| i.pointer.primary_down());
                    let gap = pointer.map_or(from, |pos| drop_gap_index(pos.y, &state.setup_ui.row_rects));
                    paint_drop_line(ui, scroll_resp.inner_rect, &state.setup_ui.row_rects, gap, p.accent);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    if !primary_down {
                        let to = compute_move_destination(from, gap, view.rows.len());
                        state.setup_ui.drag_from = None;
                        if to != from {
                            pending_move = Some((from, to));
                        }
                    }
                }
            }
            if let Some((from_index, to_index)) = pending_move {
                act(app, drums, DrumMapAction::MoveRow { from_index, to_index });
            }
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if sidebar_btn(ui, "+ Add Sound", 94.0, true, false).clicked() {
                act(app, drums, DrumMapAction::AddRow);
            }
            let mut auto = view.auto_detect;
            if ui.checkbox(&mut auto, "Auto-detect on open").changed() {
                if auto {
                    // Turning it on detects at once, which replaces the rows: ask first.
                    state.setup_ui.confirm_auto_detect = Some(AutoDetectAsk::TurnOn);
                } else {
                    act(app, drums, DrumMapAction::SetAutoDetect { on: false });
                }
            }
            ui.checkbox(&mut state.setup_ui.show_midi_columns, "Show MIDI columns")
                .on_hover_text("Show In note, Out note and Channel, for playing the map from a MIDI drum kit or a drum VST");
            let mut hide = view.hide_unassigned;
            if ui.checkbox(&mut hide, "Hide unassigned rows").changed() {
                act(app, drums, DrumMapAction::SetHideUnassigned { on: hide });
            }
            if ui.button("Auto-detect now").on_hover_text("Match the drum rows to this mapset's samples by their sound").clicked() {
                state.setup_ui.confirm_auto_detect = Some(AutoDetectAsk::Now);
            }
        });
        confirm_auto_detect(ui, app, drums, state);
    });
}

/// What waits for "Yes, replace rows": auto-detect replaces the kit and drops this difficulty's
/// own row edits (UX review M3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AutoDetectAsk {
    /// "Auto-detect now".
    Now,
    /// "Auto-detect on open" switched on (it detects at once).
    TurnOn,
}

fn confirm_auto_detect(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, state: &mut DrumUi) {
    let Some(ask) = state.setup_ui.confirm_auto_detect else { return };
    let p = crate::theme::palette();
    ui.label(RichText::new("Replace the drum rows with auto-detected ones? Your row edits for this difficulty are lost.").size(11.5).color(p.warning));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if sidebar_btn(ui, "Yes, replace rows", 120.0, true, true).clicked() {
            state.setup_ui.confirm_auto_detect = None;
            let action = match ask {
                AutoDetectAsk::Now => DrumMapAction::AutoDetect,
                AutoDetectAsk::TurnOn => DrumMapAction::SetAutoDetect { on: true },
            };
            act(app, drums, action);
        }
        if sidebar_btn(ui, "Cancel", 68.0, true, false).clicked() {
            state.setup_ui.confirm_auto_detect = None;
        }
    });
}

/// The table's columns in cell order: header, width, hover text (the Cubase term), and whether it
/// is a MIDI column shown only with "Show MIDI columns". `sound_row` draws its cells in this order
/// and skips the same MIDI ones.
const COLUMNS: [(&str, f32, &str, bool); 12] = [
    ("", 18.0, "Drag to reorder", false),
    ("Pitch", 34.0, "Drum pitch", false),
    ("Instrument", 122.0, "Double-click a name to rename it", false),
    ("Snap", 44.0, "Snap for this drum (Map = the map's snap)", false),
    ("Mute", 46.0, "Mute (M)", false),
    ("In note", 50.0, "Input MIDI note (I-Note)", true),
    ("Out note", 50.0, "Output MIDI note (O-Note)", true),
    ("Channel", 50.0, "MIDI channel (Ch)", true),
    ("Listen", 40.0, "Listen to this drum (Aud)", false),
    ("Sample", 118.0, "Sample, or the drum VST output (Sample / Output)", false),
    ("osu! lane", 128.0, "The osu! hitsound lane this drum writes to", false),
    ("Color", 40.0, "Instrument color (saved with the drum map)", false),
];

/// The color a row's Drums view lane shows: the row's own color, else its timeline lanes' color
/// (`SceneLane::colour_key`: its osu! lane and the lanes merged into it), else its kind's
/// standard color.
pub(crate) struct RowColour {
    current: Option<String>,
}

fn row_colour(row: &DrumSetupRow, view: &DrumViewSnapshot, scene: Option<&SceneSnapshot>) -> RowColour {
    let lanes = lane_colour(row, view, scene);
    RowColour { current: row.color.clone().or(lanes).or_else(|| Some(row.standard_color.clone())) }
}

fn lane_colour(row: &DrumSetupRow, view: &DrumViewSnapshot, scene: Option<&SceneSnapshot>) -> Option<String> {
    let scene = scene.filter(|_| row.assigned)?;
    let lane_keys = row.lane_key.iter().chain(&row.merged_lane_keys);
    let mut keys: Vec<String> = Vec::new();
    for lane_key in lane_keys {
        let Some(item) = view.lanes.iter().find(|l| &l.key == lane_key) else { continue };
        if let Some(lane) = scene.lanes.iter().find(|l| l.source_key == item.scene_key || l.key == item.scene_key)
            && !keys.contains(&lane.colour_key)
        {
            keys.push(lane.colour_key.clone());
        }
    }
    keys.first().and_then(|k| scene.lane_layout.as_ref()?.lane_colour(k)).map(str::to_string)
}

/// The row's color swatch; a click opens the swatch grid, which sets the instrument's own color
/// (or all selected rows when multi-selecting). Hovering and scrolling (or Ctrl+Alt+Scroll) cycles colors.
fn colour_cell(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    row: &DrumSetupRow,
    colour: &RowColour,
    selected: &std::collections::BTreeSet<usize>,
) -> Rect {
    let p = crate::theme::palette();
    let mut swatch_rect = Rect::NOTHING;
    fixed_cell(ui, 40.0, |ui| {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(26.0, 20.0), Sense::click());
        swatch_rect = rect;
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Instrument color {}", row.name)));
        let fill = colour.current.as_deref().map_or(p.control, |hex| crate::colour::colour32(hex, 255));
        let stroke = Stroke::new(1.0, if resp.hovered() { p.accent } else { p.border });
        ui.painter().rect(rect.shrink(2.0), CornerRadius::same(crate::theme::RADIUS_SMALL), fill, stroke, egui::StrokeKind::Inside);
        let resp = resp.on_hover_text("Instrument color (saved with the drum map; scroll or Ctrl+Alt+Scroll to cycle)");
        egui::Popup::menu(&resp).show(|ui| {
            if let Some(choice) = crate::color_popover::inline_swatch_grid(ui, ("drum-lane-color", row.index), row.color.as_deref(), None) {
                drum_setup_slots::apply_color_to_targets(app, drums, row, selected, choice);
                ui.close();
            }
        });
    });
    swatch_rect
}

/// Lays `add` out in a slot that takes exactly `w` px of the row. A `ComboBox` draws about 54 px
/// wide whatever its `.width(..)`; drawn in a child that is not allocated back into the row, the
/// extra spills into the gap after it instead of pushing the later cells off their headers.
fn fixed_cell(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui)) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 22.0), Sense::hover());
    add(&mut ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center))));
}

fn table_header_row(ui: &mut egui::Ui, show_midi: bool) {
    let p = crate::theme::palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        // The rows sit in a frame with a 2 px inner margin; start the headers at the same x.
        ui.add_space(2.0);
        for (title, w, tip, midi) in COLUMNS {
            if midi && !show_midi {
                continue;
            }
            let label = ui.add_sized(egui::vec2(w, 20.0), egui::Label::new(RichText::new(title).size(11.0).color(p.muted)));
            if !title.is_empty() {
                label.on_hover_text(tip);
            }
        }
    });
}

#[expect(clippy::too_many_arguments, reason = "one row renderer for the Drum Map Setup table, cells in `COLUMNS` order")]
fn sound_row(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    row: &DrumSetupRow,
    all_rows: &[DrumSetupRow],
    choices: &[(String, String, Option<String>)],
    (vst_live, vst_name): (bool, Option<&str>),
    colour: &RowColour,
    state: &mut DrumUi,
) -> (Rect, Rect, Rect) {
    let row_count = all_rows.len();
    let p = crate::theme::palette();
    let is_dragged = state.setup_ui.drag_from == Some(row.index);
    let is_selected = state.setup_ui.selected_rows.contains(&row.index);
    let bg = if is_dragged {
        Color32::from_rgba_unmultiplied(90, 200, 250, 36)
    } else if is_selected {
        Color32::from_rgba_unmultiplied(90, 200, 250, 22)
    } else if row.index % 2 == 1 {
        p.panel
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if is_dragged || is_selected { Stroke::new(1.0, p.accent) } else { Stroke::NONE };
    let mut grip_rect = Rect::NOTHING;
    let mut color_rect = Rect::NOTHING;
    let frame_resp =
        egui::Frame::new().fill(bg).stroke(stroke).corner_radius(crate::theme::RADIUS_SMALL).inner_margin(egui::Margin::symmetric(2, 2)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                // 1. Leading vertical-grip drag handle (replaces ↑/↓).
                let (gr, g_resp) = ui.allocate_exact_size(egui::vec2(18.0, 24.0), Sense::click_and_drag());
                grip_rect = gr;
                g_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Drag to reorder {}", row.name)));
                paint_grip_dots(ui.painter(), gr, if g_resp.hovered() || is_dragged { p.accent } else { p.muted });
                if g_resp.hovered() && state.setup_ui.drag_from.is_none() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if g_resp.drag_started_by(egui::PointerButton::Primary) || (g_resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed())) {
                    state.setup_ui.drag_from = Some(row.index);
                }

                // 2. Pitch (short label; click / Ctrl+click / Shift+click selects row for group editing).
                let effective_note = row.midi_note.or_else(|| Some(drum_row_to_midi_note(&row.name, row.midi_note)));
                let pitch_resp = ui
                    .add_sized(
                        egui::vec2(34.0, 22.0),
                        egui::Label::new(RichText::new(format_pitch_short(effective_note)).size(11.5).monospace().color(if row.assigned {
                            p.text
                        } else {
                            p.muted
                        }))
                        .sense(Sense::click()),
                    )
                    .on_hover_text("Click to select row (Ctrl+click / Shift+click to group edit)");
                if pitch_resp.clicked() {
                    let (ctrl, shift) = ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
                    drum_setup_slots::update_row_selection(
                        &mut state.setup_ui.selected_rows,
                        &mut state.setup_ui.selection_anchor,
                        row.index,
                        row_count,
                        ctrl,
                        shift,
                    );
                }

                // 3. Instrument name (click selects for group editing; double-click renames inline).
                instrument_cell(ui, app, drums, row, row_count, state);

                // 4. Snap divisor (applies to all selected rows when multi-selecting).
                let snap_text = row.snap_divisor.map_or_else(|| "Map".to_string(), |d| format!("1/{d}"));
                let targets = drum_setup_slots::edit_targets(&state.setup_ui.selected_rows, row.index);
                fixed_cell(ui, 44.0, |ui| {
                    egui::ComboBox::from_id_salt(("drum-snap", row.index)).selected_text(RichText::new(snap_text).size(11.0).monospace()).width(44.0).show_ui(
                        ui,
                        |ui| {
                            if ui.selectable_label(row.snap_divisor.is_none(), "Map").clicked() && (row.snap_divisor.is_some() || targets.len() > 1) {
                                for &idx in &targets {
                                    act(app, drums, DrumMapAction::SetSnapDivisor { row_index: idx, divisor: None });
                                }
                            }
                            for &div in VALID_SNAP_DIVISORS {
                                if ui.selectable_label(row.snap_divisor == Some(div), format!("1/{div}")).clicked()
                                    && (row.snap_divisor != Some(div) || targets.len() > 1)
                                {
                                    for &idx in &targets {
                                        act(app, drums, DrumMapAction::SetSnapDivisor { row_index: idx, divisor: Some(div) });
                                    }
                                }
                            }
                        },
                    );
                });

                // 5. Mute (inline toggle synced with mapped lane(s); applies to group when multi-selecting).
                ui.add_space(11.0);
                mute_cell(ui, app, drums, row, &targets);
                ui.add_space(11.0);

                if state.setup_ui.show_midi_columns {
                    // 6. In note (input MIDI note).
                    note_cell(
                        ui,
                        app,
                        drums,
                        row.index,
                        row.input_note,
                        row.input_note.or(row.midi_note),
                        &mut state.setup_ui.inote_edits,
                        "Input MIDI note (e.g. C1 or 36)",
                        false,
                    );

                    // 7. Out note (output MIDI note).
                    note_cell(
                        ui,
                        app,
                        drums,
                        row.index,
                        row.midi_note,
                        row.midi_note,
                        &mut state.setup_ui.onote_edits,
                        "Output MIDI note (e.g. C1 or 36; clear to use sample playback)",
                        true,
                    );

                    // 8. Channel (MIDI Channel 1..=16, default 10; applies to group when multi-selecting).
                    let ch_shown = row.midi_channel.unwrap_or(10);
                    fixed_cell(ui, 50.0, |ui| {
                        egui::ComboBox::from_id_salt(("drum-ch", row.index))
                            .selected_text(RichText::new(ch_shown.to_string()).size(11.0).monospace())
                            .width(50.0)
                            .show_ui(ui, |ui| {
                                for ch in 1..=16u8 {
                                    if ui.selectable_label(ch_shown == ch, ch.to_string()).clicked() && (row.midi_channel != Some(ch) || targets.len() > 1) {
                                        for &idx in &targets {
                                            act(app, drums, DrumMapAction::SetMidiChannel { row_index: idx, channel: Some(ch) });
                                        }
                                    }
                                }
                            });
                    });
                }

                // 9. Listen (audition on VST3 when live, else mapped hitsound lane), centred.
                ui.add_space(7.0);
                audition_cell(ui, app, drums, row, vst_live);
                ui.add_space(7.0);

                // 10. Sample (or VST output).
                sample_cell(ui, row, vst_live, vst_name);

                // 11. osu! lane (Sample-Browser-style slot grid + lane list).
                lane_cell(ui, app, drums, row, all_rows, choices, &targets);

                // 12. Instrument color (saved with the drum map; hover-scroll or Ctrl+Alt+Scroll cycles).
                color_rect = colour_cell(ui, app, drums, row, colour, &state.setup_ui.selected_rows);
            });
        });
    (frame_resp.response.rect, grip_rect, color_rect)
}

fn instrument_cell(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, row: &DrumSetupRow, row_count: usize, state: &mut DrumUi) {
    let p = crate::theme::palette();
    let editing_this = state.setup_ui.rename_row.as_ref().is_some_and(|(i, _)| *i == row.index);
    if editing_this {
        let mut commit: Option<String> = None;
        let mut cancel = false;
        if let Some((_, draft)) = &mut state.setup_ui.rename_row {
            let te = ui.add_sized(egui::vec2(122.0, 22.0), egui::TextEdit::singleline(draft).font(FontId::proportional(12.0)));
            if std::mem::take(&mut state.setup_ui.rename_just_started) {
                te.request_focus();
            }
            if te.lost_focus() {
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                } else {
                    commit = Some(draft.clone());
                }
            }
        }
        if cancel {
            state.setup_ui.rename_row = None;
            state.setup_ui.rename_just_started = false;
        } else if let Some(new_name) = commit {
            state.setup_ui.rename_row = None;
            state.setup_ui.rename_just_started = false;
            if new_name.trim() != row.name && !new_name.trim().is_empty() {
                act(app, drums, DrumMapAction::RenameRow { row_index: row.index, name: new_name });
            }
        }
        return;
    }
    let (nr, n_resp) = ui.allocate_exact_size(egui::vec2(122.0, 22.0), Sense::click());
    let ink = if row.assigned { p.text } else { p.secondary };
    let mut job = egui::text::LayoutJob::simple_singleline(row.name.clone(), FontId::proportional(12.0), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(118.0);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(Pos2::new(nr.left() + 2.0, nr.center().y - galley.size().y * 0.5), galley, ink);
    n_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &row.name));
    // UX review L5: Rename is also on the right-click menu, not only on a double-click.
    let mut rename = false;
    let n_resp = n_resp.on_hover_text("Click to select (Ctrl/Shift for group edit); double-click or right-click to rename");
    n_resp.context_menu(|ui| {
        crate::theme::menu(ui);
        if ui.button("Rename").clicked() {
            rename = true;
            ui.close();
        }
    });
    if rename || n_resp.double_clicked() {
        state.setup_ui.rename_row = Some((row.index, row.name.clone()));
        state.setup_ui.rename_just_started = true;
    } else if n_resp.clicked() {
        let (ctrl, shift) = ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
        drum_setup_slots::update_row_selection(&mut state.setup_ui.selected_rows, &mut state.setup_ui.selection_anchor, row.index, row_count, ctrl, shift);
    }
}

fn mute_cell(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, row: &DrumSetupRow, targets: &[usize]) {
    let p = crate::theme::palette();
    let (mr, m_resp) = ui.allocate_exact_size(egui::vec2(24.0, 22.0), Sense::click());
    m_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, row.muted, format!("Mute {}", row.name)));
    let m_fill = if row.muted {
        p.error
    } else if m_resp.hovered() {
        p.hover
    } else {
        p.control
    };
    let m_ink = if row.muted { Color32::WHITE } else { p.secondary };
    ui.painter().rect(
        mr.shrink2(egui::vec2(3.0, 1.0)),
        CornerRadius::same(crate::theme::RADIUS_SMALL),
        m_fill,
        if row.muted { Stroke::NONE } else { Stroke::new(1.0, p.border) },
        egui::StrokeKind::Inside,
    );
    ui.painter().text(mr.center(), Align2::CENTER_CENTER, "M", crate::theme::semibold(11.0), m_ink);
    if m_resp.on_hover_text(format!("Mute {}", row.name)).clicked() {
        for &idx in targets {
            act(app, drums, DrumMapAction::ToggleRowMute { row_index: idx });
        }
    }
}

/// Why a typed In note or Out note is refused, or `None` when it is a note or empty (no note).
pub(crate) fn note_input_error(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed == "—" || parse_midi_note_input(typed).is_some() {
        return None;
    }
    Some(format!("\"{typed}\" is not a MIDI note. Type 0 to 127, or a note name such as C1 or F#1."))
}

#[expect(clippy::too_many_arguments, reason = "shared I-Note / O-Note inline editor cell")]
fn note_cell(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    row_index: usize,
    stored: Option<u8>,
    display_note: Option<u8>,
    edits: &mut std::collections::HashMap<usize, String>,
    tooltip: &str,
    is_output: bool,
) {
    let text = edits.entry(row_index).or_insert_with(|| format_pitch_short(display_note));
    let field = ui
        .add_sized(egui::vec2(50.0, 22.0), egui::TextEdit::singleline(text).font(FontId::monospace(11.0)).align(egui::Align2::CENTER_CENTER))
        .on_hover_text(tooltip);
    if field.lost_focus() {
        if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            let typed = text.trim().to_string();
            let next = if typed.is_empty() || typed == "—" { None } else { parse_midi_note_input(&typed) };
            // UX review L5: a note that does not parse no longer reverts without a word.
            if let Some(message) = note_input_error(&typed) {
                crate::toasts::show(crate::toasts::Input { tone: "warning", title: "Not a MIDI note".into(), body: message, ..Default::default() });
            }
            if next != stored && (typed.is_empty() || typed == "—" || next.is_some()) {
                let action =
                    if is_output { DrumMapAction::SetMidiNote { row_index, midi_note: next } } else { DrumMapAction::SetInputNote { row_index, note: next } };
                act(app, drums, action);
            }
        }
        edits.remove(&row_index);
    }
}

fn audition_cell(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, row: &DrumSetupRow, vst_live: bool) {
    let p = crate::theme::palette();
    let can_aud = vst_live || row.assigned;
    let (ar, a_resp) = ui.allocate_exact_size(egui::vec2(26.0, 22.0), if can_aud { Sense::click() } else { Sense::hover() });
    a_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can_aud, format!("Audition {}", row.name)));
    let a_fill = if !can_aud {
        p.panel
    } else if a_resp.hovered() {
        p.hover
    } else {
        p.control
    };
    ui.painter().rect(
        ar.shrink2(egui::vec2(3.0, 1.0)),
        CornerRadius::same(crate::theme::RADIUS_SMALL),
        a_fill,
        Stroke::new(1.0, if can_aud { p.border } else { p.grid }),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(ar.center(), Align2::CENTER_CENTER, "▶", FontId::proportional(10.5), if can_aud { p.accent } else { p.disabled });
    if let Some(vst) = app.drum_vst().filter(|v| vst_live && v.is_enabled())
        && let Some(note) = row.midi_note
    {
        let current = drums.active_map(app).and_then(|map| map.rows.get(row.index));
        let id = ui.scope_id().with(("preview-strength", app.document_generation(), current.map(|r| &r.id), &row.lane_key));
        let default = current.and_then(|r| r.strength).unwrap_or(100);
        let mut velocity: u8 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(default);
        let bounds = id.with("input");
        let mut range: [u8; 2] = ui.ctx().data(|d| d.get_temp(bounds)).unwrap_or_else(|| current.and_then(|r| r.input_velocity).unwrap_or([1, 127]));
        let mut save = None;
        a_resp.context_menu(|ui| {
            ui.label(format!("{} · MIDI {note}", row.name));
            if ui.add(egui::Slider::new(&mut velocity, 1..=127).text("Preview velocity")).changed() {
                ui.ctx().data_mut(|d| d.insert_temp(id, velocity));
            }
            if ui.button(format!("Preview at {velocity}")).clicked() {
                vst.preview(note, velocity);
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Input velocity");
                ui.add(egui::DragValue::new(&mut range[0]).range(1..=127));
                ui.label("to");
                ui.add(egui::DragValue::new(&mut range[1]).range(1..=127));
            });
            ui.ctx().data_mut(|d| d.insert_temp(bounds, range));
            ui.small("MIDI input keeps the strength you play. Hit volume stays separate.");
            if ui.add_enabled(range[0] <= range[1], egui::Button::new("Use for this row")).clicked() {
                save = Some((Some(velocity), (range != [1, 127]).then_some(range)));
                ui.close();
            }
            if ui.button("Reset strength and range").clicked() {
                save = Some((None, None));
                ui.close();
            }
        });
        if a_resp.on_hover_text(format!("Play MIDI {note} at velocity {velocity}. Right-click for strength and input range.")).clicked() {
            vst.preview(note, velocity);
        }
        if let Some((strength, input)) = save
            && let Some(map) = app.document().map(|d| d.path.clone())
        {
            ui.ctx().data_mut(|d| {
                d.remove::<u8>(id);
                d.remove::<[u8; 2]>(bounds);
            });
            if let Err(error) = drums.set_row_dynamics(app, &map, row.index, strength, input) {
                app.set_error(Some(error));
            }
        }
    } else if a_resp
        .on_hover_text(if row.assigned { "Audition mapped osu! hitsound lane" } else { "Assign a lane or enable a Drum VST3 to audition" })
        .clicked()
    {
        drums.audition_row(app, row.index);
    }
}

fn sample_cell(ui: &mut egui::Ui, row: &DrumSetupRow, vst_live: bool, vst_name: Option<&str>) {
    let p = crate::theme::palette();
    let sample_text = if vst_live {
        vst_name.unwrap_or("Drum VST3").to_string()
    } else if let Some(sample) = &row.sample_label {
        if row.merged_lane_keys.len() > 1 { format!("{sample} (+{})", row.merged_lane_keys.len() - 1) } else { sample.clone() }
    } else {
        "—".to_string()
    };
    let (sr, s_resp) = ui.allocate_exact_size(egui::vec2(118.0, 22.0), Sense::hover());
    let mut sjob =
        egui::text::LayoutJob::simple_singleline(sample_text, FontId::proportional(11.5), if row.assigned || vst_live { p.secondary } else { p.disabled });
    sjob.wrap = egui::text::TextWrapping::truncate_at_width(114.0);
    let sgalley = ui.fonts_mut(|f| f.layout_job(sjob));
    ui.painter().galley(Pos2::new(sr.left() + 2.0, sr.center().y - sgalley.size().y * 0.5), sgalley, p.secondary);
    if row.merged_lane_keys.len() > 1 {
        s_resp.on_hover_text(row.merged_lane_keys.join("\n"));
    }
}

fn lane_cell(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    row: &DrumSetupRow,
    all_rows: &[DrumSetupRow],
    choices: &[(String, String, Option<String>)],
    targets: &[usize],
) {
    let p = crate::theme::palette();
    let current = row.lane_key.as_ref().filter(|k| row.assigned && choices.iter().any(|(c, _, _)| c == *k));
    let missing = row.lane_key.as_deref().and_then(|k| k.strip_prefix("BeatmapFile|")).filter(|_| !row.assigned);
    let shown = current.and_then(|k| choices.iter().find(|(c, _, _)| c == k)).map_or("Unassigned".to_string(), |(_, l, _)| l.clone());
    let active_stem = row.lane_key.as_deref().filter(|_| row.assigned).and_then(drum_setup_slots::lane_slot_stem);
    let used_slots = drum_setup_slots::used_slots_map(all_rows, targets);
    let collision_owner = active_stem.as_deref().and_then(|stem| used_slots.get(stem)).cloned();
    let pill_accent = if collision_owner.is_some() { p.warning } else { lane_pill_accent(row.lane_set.as_deref(), row.assigned, &p) };
    let display_text = match &collision_owner {
        _ if missing.is_some() => "Missing · Relink…".into(),
        Some(_) => format!("⚠ {shown}"),
        None => shown,
    };
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_stroke = Stroke::new(1.0, pill_accent);
        w.hovered.bg_stroke = Stroke::new(1.0, pill_accent);
        w.inactive.bg_fill = pill_accent.gamma_multiply(0.16);
        let resp = egui::ComboBox::from_id_salt(("drum-lane", row.index))
            .selected_text(RichText::new(display_text).size(11.5).color(if collision_owner.is_some() {
                p.warning
            } else if row.assigned {
                p.text
            } else {
                p.muted
            }))
            .width(128.0)
            .truncate()
            .show_ui(ui, |ui| {
                if ui.selectable_label(current.is_none(), "Unassigned").clicked() && (current.is_some() || targets.len() > 1) {
                    for &idx in targets {
                        act(app, drums, DrumMapAction::AssignRow { row_index: idx, lane_key: None });
                    }
                }
                ui.separator();
                if let Some((set, sound, index)) = drum_setup_slots::osu_slot_grid(ui, row.index, active_stem.as_deref(), &used_slots, 0) {
                    let target = dawsu_application::drum_library::drum_osu_target(set, sound, index);
                    if let Some(key) = app.ensure_drum_target_lane(&target) {
                        for &idx in targets {
                            act(app, drums, DrumMapAction::AssignRow { row_index: idx, lane_key: Some(key.clone()) });
                        }
                    }
                }
                ui.separator();
                for (key, label, _) in choices {
                    if ui.selectable_label(current == Some(key), label).clicked() && (current != Some(key) || targets.len() > 1) {
                        for &idx in targets {
                            act(app, drums, DrumMapAction::AssignRow { row_index: idx, lane_key: Some(key.clone()) });
                        }
                    }
                }
            });
        if let Some(file) = missing {
            resp.response.on_hover_text(format!("{file} is missing. Choose a lane to relink this row."));
        } else if let Some(owner) = collision_owner {
            resp.response.on_hover_text(format!("Slot collision: also used by {owner}"));
        }
    });
}

fn lane_pill_accent(set: Option<&str>, assigned: bool, p: &crate::theme::Palette) -> Color32 {
    if !assigned {
        return p.border;
    }
    match set {
        Some("Drum") => p.accent,
        Some("Normal") => p.warning,
        Some("Soft") => p.play,
        _ => p.clap,
    }
}

fn paint_grip_dots(painter: &egui::Painter, rect: Rect, color: Color32) {
    let cx = rect.center().x;
    let cy = rect.center().y;
    for dx in [-2.5, 2.5] {
        for dy in [-4.5, 0.0, 4.5] {
            painter.circle_filled(Pos2::new(cx + dx, cy + dy), 1.15, color);
        }
    }
}

fn paint_drop_line(ui: &egui::Ui, clip: Rect, row_rects: &[Rect], gap: usize, accent: Color32) {
    if row_rects.is_empty() {
        return;
    }
    let y = if gap == 0 {
        row_rects[0].top() - 1.0
    } else if gap >= row_rects.len() {
        row_rects[row_rects.len() - 1].bottom() + 1.0
    } else {
        (row_rects[gap - 1].bottom() + row_rects[gap].top()) * 0.5
    };
    let left = row_rects[0].left() + 4.0;
    let right = row_rects[0].right() - 4.0;
    let painter = ui.painter().with_clip_rect(clip.expand(6.0));
    painter.line_segment([Pos2::new(left, y), Pos2::new(right, y)], Stroke::new(2.0, accent));
    painter.circle_filled(Pos2::new(left, y), 3.5, accent);
    painter.circle_filled(Pos2::new(right, y), 3.5, accent);
}
