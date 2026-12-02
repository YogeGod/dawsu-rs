//! Right-pane 11-column Cubase drum sound table and vertical-grip drag-to-reorder logic
//! for the Drum Map Setup modal (`apps/native/src/drum_setup.rs`).

use crate::drum_setup::{
    compute_move_destination, drop_gap_index, format_pitch_short, parse_midi_note_input,
    sidebar_btn,
};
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
            let scene_lane = scene.and_then(|s| {
                s.lanes
                    .iter()
                    .find(|l| l.source_key == item.scene_key || l.key == item.scene_key)
            });
            let sample = scene_lane.and_then(|l| l.sample.clone());
            let label = match sample {
                Some(sample) if !item.name.contains(&sample) => format!("{} ({sample})", item.name),
                _ => item.name.clone(),
            };
            let set = scene_lane.and_then(|l| l.group).map(str::to_string);
            (item.key.clone(), label, set)
        })
        .collect();
    let vst_live = app.drum_vst().is_some_and(|v| v.is_enabled());
    let vst_name = app.drum_vst().map(|v| v.plugin_name.clone());

    ui.vertical(|ui| {
        let table_w = ui.available_width();
        egui::ScrollArea::horizontal()
            .id_salt("drum-setup-table-h")
            .show(ui, |ui| {
                ui.set_min_width(table_w.min(720.0));
                table_header_row(ui);
                ui.separator();

                state.setup_ui.row_rects.clear();
                state.setup_ui.grip_rects.clear();
                let mut pending_move: Option<(usize, usize)> = None;
                let scroll_h = (height - 74.0).max(160.0);
                let scroll_resp = egui::ScrollArea::vertical()
                    .id_salt("drum-setup-table-v")
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for row in &view.rows {
                            let (row_rect, grip_rect) = sound_row(
                                ui,
                                app,
                                drums,
                                row,
                                &choices,
                                vst_live,
                                vst_name.as_deref(),
                                state,
                            );
                            state.setup_ui.row_rects.push(row_rect);
                            state.setup_ui.grip_rects.push(grip_rect);
                        }
                    });

                if let Some(from) = state.setup_ui.drag_from {
                    let cancel = from >= view.rows.len()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape));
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
                act(app, drums, DrumMapAction::SetAutoDetect { on: auto });
            }
            let mut hide = view.hide_unassigned;
            if ui.checkbox(&mut hide, "Hide unassigned rows").changed() {
                act(app, drums, DrumMapAction::SetHideUnassigned { on: hide });
            }
            if ui
                .button("Auto-detect now")
                .on_hover_text("Match the drum rows to this mapset's samples by their sound")
                .clicked()
            {
                act(app, drums, DrumMapAction::AutoDetect);
            }
        });
    });
}

fn table_header_row(ui: &mut egui::Ui) {
    let p = crate::theme::palette();
    let cols: [(&str, f32); 11] = [
        ("", 18.0),
        ("Pitch", 34.0),
        ("Instrument", 122.0),
        ("Snap", 44.0),
        ("M", 24.0),
        ("I-Note", 42.0),
        ("O-Note", 42.0),
        ("Ch", 38.0),
        ("Aud", 26.0),
        ("Sample / Output", 118.0),
        ("osu! Lane", 128.0),
    ];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for (title, w) in cols {
            ui.add_sized(
                egui::vec2(w, 20.0),
                egui::Label::new(RichText::new(title).size(11.0).color(p.muted)),
            );
        }
    });
}

#[expect(clippy::too_many_arguments, reason = "one row renderer for the 11-column Cubase drum setup table")]
fn sound_row(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    row: &DrumSetupRow,
    choices: &[(String, String, Option<String>)],
    vst_live: bool,
    vst_name: Option<&str>,
    state: &mut DrumUi,
) -> (Rect, Rect) {
    let p = crate::theme::palette();
    let is_dragged = state.setup_ui.drag_from == Some(row.index);
    let bg = if is_dragged {
        Color32::from_rgba_unmultiplied(90, 200, 250, 32)
    } else if row.index % 2 == 1 {
        p.panel
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if is_dragged {
        Stroke::new(1.0, p.accent)
    } else {
        Stroke::NONE
    };
    let mut grip_rect = Rect::NOTHING;
    let frame_resp = egui::Frame::new()
        .fill(bg)
        .stroke(stroke)
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(2, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                // 1. Leading vertical-grip drag handle (replaces ↑/↓).
                let (gr, g_resp) = ui.allocate_exact_size(egui::vec2(18.0, 24.0), Sense::click_and_drag());
                grip_rect = gr;
                g_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("Drag to reorder {}", row.name),
                    )
                });
                paint_grip_dots(ui.painter(), gr, if g_resp.hovered() || is_dragged { p.accent } else { p.muted });
                if g_resp.hovered() && state.setup_ui.drag_from.is_none() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if g_resp.drag_started_by(egui::PointerButton::Primary)
                    || (g_resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()))
                {
                    state.setup_ui.drag_from = Some(row.index);
                }

                // 2. Pitch (Yamaha/Cubase short label).
                let effective_note = row.midi_note.or_else(|| Some(drum_row_to_midi_note(&row.name, row.midi_note)));
                ui.add_sized(
                    egui::vec2(34.0, 22.0),
                    egui::Label::new(
                        RichText::new(format_pitch_short(effective_note))
                            .size(11.5)
                            .monospace()
                            .color(if row.assigned { p.text } else { p.muted }),
                    ),
                );

                // 3. Instrument name (double-click to rename inline).
                instrument_cell(ui, app, drums, row, state);

                // 4. Snap divisor.
                let snap_text = row.snap_divisor.map_or_else(|| "Map".to_string(), |d| format!("1/{d}"));
                egui::ComboBox::from_id_salt(("drum-snap", row.index))
                    .selected_text(RichText::new(snap_text).size(11.0).monospace())
                    .width(44.0)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(row.snap_divisor.is_none(), "Map").clicked() && row.snap_divisor.is_some() {
                            act(app, drums, DrumMapAction::SetSnapDivisor { row_index: row.index, divisor: None });
                        }
                        for &div in VALID_SNAP_DIVISORS {
                            if ui.selectable_label(row.snap_divisor == Some(div), format!("1/{div}")).clicked()
                                && row.snap_divisor != Some(div)
                            {
                                act(app, drums, DrumMapAction::SetSnapDivisor { row_index: row.index, divisor: Some(div) });
                            }
                        }
                    });

                // 5. M (inline Mute toggle synced with mapped lane(s)).
                mute_cell(ui, app, drums, row);

                // 6. I-Note (input MIDI note).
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

                // 7. O-Note (output MIDI note).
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

                // 8. Ch (MIDI Channel 1..=16, default 10).
                let ch_shown = row.midi_channel.unwrap_or(10);
                egui::ComboBox::from_id_salt(("drum-ch", row.index))
                    .selected_text(RichText::new(ch_shown.to_string()).size(11.0).monospace())
                    .width(38.0)
                    .show_ui(ui, |ui| {
                        for ch in 1..=16u8 {
                            if ui.selectable_label(ch_shown == ch, ch.to_string()).clicked()
                                && row.midi_channel != Some(ch)
                            {
                                act(app, drums, DrumMapAction::SetMidiChannel { row_index: row.index, channel: Some(ch) });
                            }
                        }
                    });

                // 9. Aud (audition on VST3 when live, else mapped hitsound lane).
                audition_cell(ui, app, drums, row, vst_live);

                // 10. Sample / Output.
                sample_cell(ui, row, vst_live, vst_name);

                // 11. osu! Lane (color-coded set pill ComboBox).
                lane_cell(ui, app, drums, row, choices);
            });
        });
    (frame_resp.response.rect, grip_rect)
}

fn instrument_cell(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    row: &DrumSetupRow,
    state: &mut DrumUi,
) {
    let p = crate::theme::palette();
    let editing_this = state.setup_ui.rename_row.as_ref().is_some_and(|(i, _)| *i == row.index);
    if editing_this {
        let mut commit: Option<String> = None;
        let mut cancel = false;
        if let Some((_, draft)) = &mut state.setup_ui.rename_row {
            let te = ui.add_sized(
                egui::vec2(122.0, 22.0),
                egui::TextEdit::singleline(draft).font(FontId::proportional(12.0)),
            );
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
    if n_resp.on_hover_text("Double-click to rename instrument").double_clicked() {
        state.setup_ui.rename_row = Some((row.index, row.name.clone()));
        state.setup_ui.rename_just_started = true;
    }
}

fn mute_cell(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, row: &DrumSetupRow) {
    let p = crate::theme::palette();
    let (mr, m_resp) = ui.allocate_exact_size(egui::vec2(24.0, 22.0), Sense::click());
    m_resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, row.muted, format!("Mute {}", row.name))
    });
    let m_fill = if row.muted { p.error } else if m_resp.hovered() { p.hover } else { p.control };
    let m_ink = if row.muted { Color32::WHITE } else { p.secondary };
    ui.painter().rect(
        mr.shrink2(egui::vec2(3.0, 1.0)),
        CornerRadius::same(4),
        m_fill,
        if row.muted { Stroke::NONE } else { Stroke::new(1.0, p.border) },
        egui::StrokeKind::Inside,
    );
    ui.painter().text(mr.center(), Align2::CENTER_CENTER, "M", crate::theme::semibold(11.0), m_ink);
    if m_resp.on_hover_text(format!("Mute {}", row.name)).clicked() {
        act(app, drums, DrumMapAction::ToggleRowMute { row_index: row.index });
    }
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
        .add_sized(
            egui::vec2(42.0, 22.0),
            egui::TextEdit::singleline(text)
                .font(FontId::monospace(11.0))
                .align(egui::Align2::CENTER_CENTER),
        )
        .on_hover_text(tooltip);
    if field.lost_focus() {
        if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            let typed = text.trim().to_string();
            let next = if typed.is_empty() || typed == "—" {
                None
            } else {
                parse_midi_note_input(&typed)
            };
            if next != stored && (typed.is_empty() || typed == "—" || next.is_some()) {
                let action = if is_output {
                    DrumMapAction::SetMidiNote { row_index, midi_note: next }
                } else {
                    DrumMapAction::SetInputNote { row_index, note: next }
                };
                act(app, drums, action);
            }
        }
        edits.remove(&row_index);
    }
}

fn audition_cell(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    row: &DrumSetupRow,
    vst_live: bool,
) {
    let p = crate::theme::palette();
    let can_aud = vst_live || row.assigned;
    let (ar, a_resp) = ui.allocate_exact_size(egui::vec2(26.0, 22.0), if can_aud { Sense::click() } else { Sense::hover() });
    a_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, can_aud, format!("Audition {}", row.name))
    });
    let a_fill = if !can_aud { p.panel } else if a_resp.hovered() { p.hover } else { p.control };
    ui.painter().rect(
        ar.shrink2(egui::vec2(3.0, 1.0)),
        CornerRadius::same(4),
        a_fill,
        Stroke::new(1.0, if can_aud { p.border } else { p.grid }),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        ar.center(),
        Align2::CENTER_CENTER,
        "▶",
        FontId::proportional(10.5),
        if can_aud { p.accent } else { p.disabled },
    );
    if a_resp
        .on_hover_text(if vst_live {
            "Audition MIDI note on live Drum VST3"
        } else if row.assigned {
            "Audition mapped osu! hitsound lane"
        } else {
            "Assign a lane or enable a Drum VST3 to audition"
        })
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
        if row.merged_lane_keys.len() > 1 {
            format!("{sample} (+{})", row.merged_lane_keys.len() - 1)
        } else {
            sample.clone()
        }
    } else {
        "—".to_string()
    };
    let (sr, s_resp) = ui.allocate_exact_size(egui::vec2(118.0, 22.0), Sense::hover());
    let mut sjob = egui::text::LayoutJob::simple_singleline(
        sample_text,
        FontId::proportional(11.5),
        if row.assigned || vst_live { p.secondary } else { p.disabled },
    );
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
    choices: &[(String, String, Option<String>)],
) {
    let p = crate::theme::palette();
    let current = row
        .lane_key
        .as_ref()
        .filter(|k| row.assigned && choices.iter().any(|(c, _, _)| c == *k));
    let shown = current
        .and_then(|k| choices.iter().find(|(c, _, _)| c == k))
        .map_or("Unassigned".to_string(), |(_, l, _)| l.clone());
    let pill_accent = lane_pill_accent(row.lane_set.as_deref(), row.assigned, &p);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_stroke = Stroke::new(1.0, pill_accent);
        w.hovered.bg_stroke = Stroke::new(1.0, pill_accent);
        w.inactive.bg_fill = pill_accent.gamma_multiply(0.16);
        egui::ComboBox::from_id_salt(("drum-lane", row.index))
            .selected_text(RichText::new(shown).size(11.5).color(if row.assigned { p.text } else { p.muted }))
            .width(128.0)
            .truncate()
            .show_ui(ui, |ui| {
                if ui.selectable_label(current.is_none(), "Unassigned").clicked() && current.is_some() {
                    act(app, drums, DrumMapAction::AssignRow { row_index: row.index, lane_key: None });
                }
                for (key, label, _) in choices {
                    if ui.selectable_label(current == Some(key), label).clicked() && current != Some(key) {
                        act(app, drums, DrumMapAction::AssignRow { row_index: row.index, lane_key: Some(key.clone()) });
                    }
                }
            });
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
