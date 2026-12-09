//! Piano-roll pointer and wheel interaction: Select tool parity (click, Shift+Click range,
//! Ctrl+Click toggle, marquee drag, multi-note move, double-click delete/add, right-drag erase,
//! empty-roll right-click tool picker) and note audition on highlight.

use super::{Ask, Drag, Frame, Roll};
use crate::colour::js_round;
use crate::keysounds::{self as ks, Note, RollAxis, TimeAxis};
use eframe::egui::{self, Pos2, Rect};
use std::collections::BTreeSet;

/// Maximum simultaneous audition voices emitted when highlighting a multi-note selection.
const MAX_AUDITION_VOICES: usize = 6;

fn emit_highlight_audition(notes: &[Note], indices: &[usize], asks: &mut Vec<Ask>) {
    let mut picked: Vec<(u8, u8)> = Vec::new();
    for &idx in indices {
        if let Some(n) = notes.iter().find(|n| n.index == idx)
            && !picked.iter().any(|&(p, _)| p == n.pitch)
        {
            picked.push((n.pitch, n.velocity));
        }
    }
    picked.sort_by_key(|&(p, _)| p);
    for (pitch, vel) in picked.into_iter().take(MAX_AUDITION_VOICES) {
        asks.push(Ask::Preview(pitch, vel));
    }
}

fn shifted_pitch(pitch: u8, row_delta: i32, pitches: &[u8]) -> u8 {
    if pitches.is_empty() {
        return (i32::from(pitch) - row_delta).clamp(i32::from(ks::ROLL_LOW), i32::from(ks::ROLL_HIGH)) as u8;
    }
    let current = pitches
        .iter()
        .position(|&p| p == pitch)
        .unwrap_or_else(|| (0..pitches.len()).min_by_key(|&i| (i32::from(pitches[i]) - i32::from(pitch)).abs()).unwrap_or(0));
    let target = (current as i32 + row_delta).clamp(0, pitches.len().saturating_sub(1) as i32) as usize;
    pitches[target]
}

#[expect(clippy::too_many_arguments, reason = "batch note drag projection helper")]
fn compute_multi_moves(
    anchor: usize,
    indices: &[usize],
    notes: &[Note],
    dx: f64,
    dy: f64,
    pitches: &[u8],
    view: TimeAxis,
    axis: &RollAxis,
    snap: &ks::SnapScene,
) -> Vec<(usize, f64, u8)> {
    let Some(anchor_note) = notes.iter().find(|n| n.index == anchor) else {
        return Vec::new();
    };
    let anchor_new_start = snap.nearest(anchor_note.start_ms + dx / view.zoom).max(0.0);
    let delta_ms = anchor_new_start - anchor_note.start_ms;
    let row_delta = js_round(dy / axis.row_height) as i32;
    if delta_ms.abs() < 1e-6 && row_delta == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(indices.len());
    for &idx in indices {
        if let Some(n) = notes.iter().find(|n| n.index == idx) {
            let start_ms = (n.start_ms + delta_ms).round().max(0.0);
            let pitch = shifted_pitch(n.pitch, row_delta, pitches);
            out.push((idx, start_ms, pitch));
        }
    }
    out
}

#[expect(clippy::too_many_arguments, reason = "focused pointer/wheel handler taking frame and resolved layout")]
pub(super) fn handle_input(
    ui: &mut egui::Ui,
    roll: &mut Roll,
    frame: &Frame,
    view: TimeAxis,
    axis: &RollAxis,
    pitches: &[u8],
    max_scroll: f32,
    notes: &[Note],
    hovered: bool,
    asks: &mut Vec<Ask>,
) -> Option<(f64, f64, u8)> {
    let p = &crate::theme::palette();
    let area = frame.area;

    // Wheel over the roll: plain scrolls the pitches, Ctrl+Shift sets row height.
    let pointer = ui.input(|i| i.pointer.hover_pos());
    if hovered && pointer.is_some_and(|q| area.contains(q) || frame.side.contains(q)) {
        let wheel = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::MouseWheel { delta, modifiers, .. } => Some((delta.y, *modifiers)),
                _ => None,
            })
        });
        if let Some((dy, m)) = wheel {
            match ks::roll_wheel_action(f64::from(-dy), m.ctrl, m.shift, m.alt, m.mac_cmd) {
                Some("rows") => roll.row_height = (roll.row_height + if dy > 0.0 { 2.0 } else { -2.0 }).clamp(ks::ROLL_ROW_MIN, ks::ROLL_ROW_MAX),
                Some(_) => roll.scroll_y = Some((roll.scroll_y.unwrap_or(0.0) - dy * 40.0).clamp(0.0, max_scroll)),
                None => {}
            }
        }
    }

    let rect_of = |note: &Note| {
        ks::note_rect(note, view, axis).map(|b| Rect::from_min_size(Pos2::new(area.left() + b.x as f32, b.y as f32), egui::vec2(b.w as f32, b.h as f32)))
    };

    let (pos, primary_pressed, primary_released, secondary_pressed, secondary_released, any_down, double, mods) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.secondary_pressed(),
            i.pointer.secondary_released(),
            i.pointer.any_down(),
            i.pointer.button_double_clicked(egui::PointerButton::Primary),
            i.modifiers,
        )
    });
    let ctrl = mods.ctrl || mods.command;
    let shift = mods.shift;
    let alt = mods.alt;
    let local = |q: Pos2| (f64::from(q.x - area.left()), f64::from(q.y));
    let tool = match frame.tool {
        dawsu_editor::tools::ToolKind::Draw => "draw",
        dawsu_editor::tools::ToolKind::Erase => "erase",
        _ => "select",
    };

    let mut landing = None;
    if let (Some(q), Some(track_id)) = (pos, roll.track_id()) {
        let (x, y) = local(q);
        let on_roll = hovered && area.contains(q);
        let hit = ks::hit_test(notes, x, y, view, axis);
        let placed = || {
            let (ms, pitch) = ks::point_at(x, y, view, axis);
            let (start, length) = frame.snap.place_note(ms);
            (start, length, pitch)
        };

        // Double-click on empty roll (add) or on an existing note (delete) in Select tool.
        let mut handled_double = false;
        if on_roll && double && tool == "select" && !alt && !ctrl && !shift {
            if let Some((index, _)) = hit {
                roll.drag = None;
                asks.push(Ask::Delete(vec![index]));
                handled_double = true;
            } else {
                roll.drag = None;
                let (start, length, pitch) = placed();
                asks.push(Ask::Add { start, length, pitch });
                handled_double = true;
            }
        }

        if !handled_double && on_roll && secondary_pressed && roll.drag.is_none() {
            let initial: Vec<usize> = hit.map(|h| vec![h.0]).unwrap_or_default();
            roll.drag = Some(Drag::Erase { indices: initial, last: (x, y), right_button: true, start_pos: q });
        } else if !handled_double && on_roll && primary_pressed && roll.drag.is_none() {
            if tool == "erase" {
                roll.drag = Some(Drag::Erase { indices: hit.map(|h| vec![h.0]).unwrap_or_default(), last: (x, y), right_button: false, start_pos: q });
            } else if let Some((index, edge)) = hit {
                let clicked_note = notes.iter().find(|n| n.index == index);
                if ctrl {
                    roll.toggle_selection(index);
                    if frame.audition
                        && roll.is_selected(index)
                        && let Some(n) = clicked_note
                    {
                        asks.push(Ask::Preview(n.pitch, n.velocity));
                    }
                } else if shift
                    && let Some(anchor_idx) = roll.selected
                    && let Some(anchor_note) = notes.iter().find(|n| n.index == anchor_idx)
                    && let Some(target_note) = clicked_note
                {
                    let lo = anchor_note.start_ms.min(target_note.start_ms);
                    let hi = anchor_note.start_ms.max(target_note.start_ms);
                    let mut newly = Vec::new();
                    for n in notes {
                        if n.start_ms >= lo - 0.5 && n.start_ms <= hi + 0.5 && roll.selected_notes.insert(n.index) {
                            newly.push(n.index);
                        }
                    }
                    roll.selected = Some(index);
                    if frame.audition {
                        if !newly.is_empty() {
                            emit_highlight_audition(notes, &newly, asks);
                        } else {
                            asks.push(Ask::Preview(target_note.pitch, target_note.velocity));
                        }
                    }
                } else {
                    let multi_preserved = roll.is_selected(index) && roll.selected_note_indices().len() > 1;
                    if multi_preserved {
                        roll.selected = Some(index);
                    } else {
                        roll.set_single_selection(Some(index));
                    }
                    let indices = roll.selected_note_indices();
                    let can_resize = edge && indices.len() == 1;
                    let pitch = clicked_note.map_or(60, |n| n.pitch);
                    if frame.audition
                        && let Some(n) = clicked_note
                    {
                        asks.push(Ask::Preview(n.pitch, n.velocity));
                    }
                    roll.drag = Some(Drag::Note {
                        anchor: index,
                        indices,
                        resize: can_resize,
                        x0: q.x,
                        y0: q.y,
                        moves: Vec::new(),
                        resize_payload: None,
                        last_preview_pitch: pitch,
                        collapse_on_click: multi_preserved,
                    });
                }
            } else if tool == "draw" || alt {
                let (start, length, pitch) = placed();
                roll.drag = Some(Drag::Draw { start, length, pitch, x0: q.x, end: start + length, dragged: false });
            } else {
                let mut prior: BTreeSet<usize> = roll.selected_notes.clone();
                if let Some(s) = roll.selected {
                    prior.insert(s);
                }
                roll.drag = Some(Drag::Marquee { start: q, current: q, additive: ctrl || shift, prior });
            }
        }

        // Active drag updates.
        match roll.drag.as_mut() {
            Some(Drag::Erase { indices, last, .. }) => {
                for index in ks::notes_along(notes, *last, (x, y), view, axis) {
                    if !indices.contains(&index) {
                        indices.push(index);
                    }
                }
                *last = (x, y);
            }
            Some(Drag::Draw { start, length, x0, end, dragged, .. }) => {
                *dragged |= (q.x - *x0).abs() >= 2.0;
                *end = frame.snap.draw_end(*start, *length, ks::point_at(x, y, view, axis).0, *dragged);
            }
            Some(Drag::Note { anchor, indices, resize, x0, y0, moves, resize_payload, last_preview_pitch, .. }) => {
                let (dx, dy) = (q.x - *x0, q.y - *y0);
                if dx.abs() < 2.0 && dy.abs() < 2.0 {
                    moves.clear();
                    *resize_payload = None;
                } else if *resize {
                    moves.clear();
                    *resize_payload = notes.iter().find(|n| n.index == *anchor).and_then(|n| {
                        ks::note_drag_payload(track_id, n, true, f64::from(dx), f64::from(dy), Some(pitches), view.zoom, axis.row_height, Some(frame.snap))
                    });
                } else {
                    *resize_payload = None;
                    *moves = compute_multi_moves(*anchor, indices, notes, f64::from(dx), f64::from(dy), pitches, view, axis, frame.snap);
                    if let Some(&(_, _, new_pitch)) = moves.iter().find(|&&(idx, _, _)| idx == *anchor)
                        && new_pitch != *last_preview_pitch
                    {
                        *last_preview_pitch = new_pitch;
                        if frame.audition {
                            let vel = notes.iter().find(|n| n.index == *anchor).map_or(100, |n| n.velocity);
                            asks.push(Ask::Preview(new_pitch, vel));
                        }
                    }
                }
            }
            Some(Drag::Marquee { start, current, additive, prior }) => {
                *current = q;
                let mrect = Rect::from_two_pos(*start, *current);
                if mrect.width() >= 3.0 || mrect.height() >= 3.0 {
                    let mut next = if *additive { prior.clone() } else { BTreeSet::new() };
                    for note in notes {
                        if let Some(b) = rect_of(note)
                            && b.intersects(mrect)
                        {
                            next.insert(note.index);
                        }
                    }
                    roll.selected_notes = next;
                    roll.selected = roll.selected_notes.iter().next().copied();
                }
            }
            None => {
                if on_roll && hit.is_none() && (tool == "draw" || (tool == "select" && alt)) {
                    let (start, length, pitch) = placed();
                    landing = Some((start, start + length, pitch));
                }
            }
        }

        // Release handling (respecting which mouse button owns Drag::Erase).
        let should_release = match &roll.drag {
            Some(Drag::Erase { right_button: true, .. }) => secondary_released || !any_down,
            Some(_) => primary_released || !any_down,
            None => false,
        };
        if should_release && let Some(done) = roll.drag.take() {
            match done {
                Drag::Erase { indices, right_button, start_pos, .. } => {
                    if !indices.is_empty() {
                        asks.push(Ask::Delete(indices));
                    } else if right_button && (q - start_pos).length() < 4.0 {
                        asks.push(Ask::ToolPicker(q));
                    }
                }
                Drag::Draw { start, pitch, end, .. } => asks.push(Ask::Add { start, length: end - start, pitch }),
                Drag::Note { anchor, moves, resize_payload, collapse_on_click, .. } => {
                    if let Some(payload) = resize_payload {
                        let note = notes.iter().find(|n| n.index == anchor);
                        asks.push(Ask::Moved { payload, from_pitch: note.map_or(0, |n| n.pitch), velocity: note.map_or(100, |n| n.velocity) });
                    } else if !moves.is_empty() {
                        asks.push(Ask::MovedMany { track_id, moves });
                    } else if collapse_on_click {
                        roll.set_single_selection(Some(anchor));
                    }
                }
                Drag::Marquee { start, current, additive, prior } => {
                    if (current - start).length() < 3.0 {
                        if !additive {
                            roll.clear_selection();
                        }
                    } else if frame.audition {
                        let newly: Vec<usize> = roll.selected_notes.iter().copied().filter(|idx| !prior.contains(idx)).collect();
                        let to_audition: Vec<usize> = if !newly.is_empty() { newly } else { roll.selected_note_indices() };
                        emit_highlight_audition(notes, &to_audition, asks);
                    }
                }
            }
        }

        // Cursor icon + tool badge.
        let roll_base = match tool {
            "draw" => dawsu_editor::tools::ToolKind::Draw,
            "erase" => dawsu_editor::tools::ToolKind::Erase,
            _ => dawsu_editor::tools::ToolKind::Select,
        };
        let eff = crate::timeline_ux::effective_tool(roll_base, alt && roll_base == dawsu_editor::tools::ToolKind::Select);
        let cursor = if eff == dawsu_editor::tools::ToolKind::Draw {
            egui::CursorIcon::None
        } else if eff == dawsu_editor::tools::ToolKind::Erase || landing.is_some() {
            egui::CursorIcon::Crosshair
        } else if let Some((_, edge)) = hit {
            if edge { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Grab }
        } else {
            egui::CursorIcon::Default
        };
        if on_roll {
            ui.ctx().set_cursor_icon(cursor);
            crate::timeline_ux::paint_tool_cursor_badge(ui.ctx(), q, eff, alt && roll_base == dawsu_editor::tools::ToolKind::Select, p);
        }
    } else if !any_down {
        roll.drag = None;
    }

    if let Some(Drag::Draw { start, pitch, end, .. }) = &roll.drag {
        landing = Some((*start, *end, *pitch));
    }
    landing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlight_audition_deduplicates_sorts_low_to_high_and_caps_at_six_voices() {
        let notes: Vec<Note> = [76u8, 60, 64, 67, 72, 60, 79, 84, 48]
            .into_iter()
            .enumerate()
            .map(|(index, pitch)| Note { index, start_ms: 1000.0, end_ms: 1200.0, pitch, velocity: 95, ..Note::default() })
            .collect();
        let indices: Vec<usize> = (0..notes.len()).collect();
        let mut asks = Vec::new();
        emit_highlight_audition(&notes, &indices, &mut asks);
        let pitches: Vec<u8> = asks
            .into_iter()
            .filter_map(|a| match a {
                Ask::Preview(p, _) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(pitches, vec![48, 60, 64, 67, 72, 76]);
    }
}
