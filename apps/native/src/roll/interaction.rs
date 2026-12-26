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

/// `pitch` after a drag of `anchor` by `rows` rows; `None` past the ends. A pitch without a row moves
/// by as many semitones as the anchor.
fn shifted_pitch(pitch: u8, anchor: u8, rows: i32, pitches: &[u8]) -> Option<u8> {
    let on_rows = |from: u8| {
        let row = pitches.iter().position(|&p| p == from)?;
        Some(usize::try_from(row as i32 + rows).ok().and_then(|to| pitches.get(to).copied()))
    };
    if let Some(target) = on_rows(pitch) {
        return target;
    }
    let semitones = match on_rows(anchor) {
        Some(target) => i32::from(target?) - i32::from(anchor),
        None => -rows,
    };
    u8::try_from(i32::from(pitch) + semitones).ok().filter(|&p| p <= 127)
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
    let group: Vec<&Note> = indices.iter().filter_map(|&idx| notes.iter().find(|n| n.index == idx)).collect();
    // The group stops as a whole where its first note reaches the start of the song or the end of the rows.
    let earliest = group.iter().map(|n| n.start_ms).fold(f64::INFINITY, f64::min);
    let delta_ms = (snap.nearest(anchor_note.start_ms + dx / view.zoom) - anchor_note.start_ms).max(-earliest);
    let wanted = js_round(dy / axis.row_height) as i32;
    let fits = |rows: &i32| group.iter().all(|n| shifted_pitch(n.pitch, anchor_note.pitch, *rows, pitches).is_some());
    let row_delta = (1..=wanted.abs()).rev().map(|rows| rows * wanted.signum()).find(fits).unwrap_or(0);
    if delta_ms.abs() < 1e-6 && row_delta == 0 {
        return Vec::new();
    }
    group
        .into_iter()
        .map(|n| {
            let pitch = shifted_pitch(n.pitch, anchor_note.pitch, row_delta, pitches).unwrap_or(n.pitch);
            (n.index, (n.start_ms + delta_ms).round().max(0.0), pitch)
        })
        .collect()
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
    let eff_tool = crate::timeline_ux::keysound_effective_tool(frame.roll_tool, alt && !ctrl && !shift);
    let scissor_step_from = |clicked: &Note, cut_ms: f64| -> f64 { (cut_ms - clicked.start_ms).round().max(ks::NOTE_FLOOR_MS) };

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

        // Cubase double-click on existing note selects & previews (Shift extends later same pitch);
        // double-click on empty roll still places a note in Select tool.
        let mut handled_double = false;
        if on_roll && double && eff_tool == crate::tools::KeysoundTool::Select && !alt && !ctrl {
            if let Some((index, _)) = hit {
                roll.drag = None;
                if let Some(n) = notes.iter().find(|n| n.index == index) {
                    if shift {
                        asks.push(Ask::SelectLaterPitch { pitch: n.pitch, from_ms: n.start_ms, additive: false });
                    } else {
                        roll.set_single_selection(Some(index));
                        if frame.audition {
                            asks.push(Ask::Preview(n.pitch, n.velocity));
                        }
                    }
                }
                handled_double = true;
            } else if !shift {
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
            if eff_tool == crate::tools::KeysoundTool::Erase {
                roll.drag = Some(Drag::Erase { indices: hit.map(|h| vec![h.0]).unwrap_or_default(), last: (x, y), right_button: false, start_pos: q });
            } else if eff_tool == crate::tools::KeysoundTool::Split {
                let raw_ms = ks::point_at(x, y, view, axis).0;
                let cut_ms = frame.snap.nearest(raw_ms).round().max(0.0);
                if let Some((index, _)) = hit {
                    let note_indices =
                        if roll.is_selected(index) && !roll.selected_note_indices().is_empty() { roll.selected_note_indices() } else { vec![index] };
                    let repeated_step_ms = if alt { notes.iter().find(|n| n.index == index).map(|n| scissor_step_from(n, cut_ms)) } else { None };
                    asks.push(Ask::SplitAt { track_id, note_indices, cut_ms, repeated_step_ms });
                } else {
                    let crossing: Vec<usize> = roll
                        .selected_note_indices()
                        .into_iter()
                        .filter(|&idx| {
                            notes
                                .iter()
                                .find(|n| n.index == idx)
                                .is_some_and(|n| cut_ms > n.start_ms + ks::NOTE_FLOOR_MS - 1e-6 && cut_ms < n.end_ms - ks::NOTE_FLOOR_MS + 1e-6)
                        })
                        .collect();
                    if !crossing.is_empty() {
                        asks.push(Ask::SplitAt { track_id, note_indices: crossing, cut_ms, repeated_step_ms: None });
                    }
                }
            } else if let Some((index, edge)) = hit {
                let clicked_note = notes.iter().find(|n| n.index == index);
                if ctrl && shift {
                    let multi_preserved = roll.is_selected(index) && roll.selected_note_indices().len() > 1;
                    if !multi_preserved {
                        roll.set_single_selection(Some(index));
                    }
                    let target_notes: Vec<(usize, u8)> =
                        roll.selected_note_indices().into_iter().filter_map(|idx| notes.iter().find(|n| n.index == idx).map(|n| (idx, n.velocity))).collect();
                    roll.drag = Some(Drag::Velocity { anchor: index, notes: target_notes, y0: q.y, delta: 0 });
                } else if ctrl && !alt {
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
                    let copy = ctrl && alt;
                    let multi_preserved = roll.is_selected(index) && roll.selected_note_indices().len() > 1;
                    if multi_preserved {
                        roll.selected = Some(index);
                    } else {
                        roll.set_single_selection(Some(index));
                    }
                    let indices = roll.selected_note_indices();
                    let can_resize = !copy && edge && indices.len() == 1;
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
                        copy,
                        x0: q.x,
                        y0: q.y,
                        moves: Vec::new(),
                        resize_payload: None,
                        last_preview_pitch: pitch,
                        collapse_on_click: !copy && multi_preserved,
                    });
                }
            } else if eff_tool == crate::tools::KeysoundTool::Draw {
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
            Some(Drag::Velocity { y0, delta, .. }) => {
                *delta = f64::from(*y0 - q.y).div_euclid(1.5).round() as i32;
            }
            Some(Drag::Note { anchor, indices, resize, copy, x0, y0, moves, resize_payload, last_preview_pitch, collapse_on_click, .. }) => {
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
                    // A drag that stops at the edge is no click: the notes stay selected.
                    *collapse_on_click = false;
                    *resize_payload = None;
                    *moves = compute_multi_moves(*anchor, indices, notes, f64::from(dx), f64::from(dy), pitches, view, axis, frame.snap);
                    if !*copy
                        && let Some(&(_, _, new_pitch)) = moves.iter().find(|&&(idx, _, _)| idx == *anchor)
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
                if on_roll && hit.is_none() && eff_tool == crate::tools::KeysoundTool::Draw {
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
                Drag::Velocity { notes: targets, delta, .. } => {
                    if delta != 0 {
                        let note_indices: Vec<usize> = targets.into_iter().map(|(idx, _)| idx).collect();
                        asks.push(Ask::AdjustVelocities { track_id, note_indices, delta });
                    }
                }
                Drag::Note { anchor, copy, moves, resize_payload, collapse_on_click, .. } => {
                    if let Some(payload) = resize_payload {
                        let note = notes.iter().find(|n| n.index == anchor);
                        asks.push(Ask::Moved { payload, from_pitch: note.map_or(0, |n| n.pitch), velocity: note.map_or(100, |n| n.velocity) });
                    } else if copy && !moves.is_empty() {
                        let mut copied_json = Vec::with_capacity(moves.len());
                        let mut select = Vec::with_capacity(moves.len());
                        for &(idx, start_ms, pitch) in &moves {
                            if let Some(orig) = notes.iter().find(|n| n.index == idx) {
                                let dur = (orig.end_ms - orig.start_ms).max(ks::NOTE_FLOOR_MS);
                                copied_json.push(serde_json::json!({
                                    "startMs": start_ms,
                                    "endMs": (start_ms + dur).round(),
                                    "pitch": pitch,
                                    "velocity": orig.velocity,
                                    "color": orig.color,
                                }));
                                select.push((start_ms, pitch));
                            }
                        }
                        if !copied_json.is_empty() {
                            asks.push(Ask::CopyMany { track_id, notes: copied_json, select });
                        }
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
        let cursor = if matches!(roll.drag, Some(Drag::Velocity { .. })) {
            egui::CursorIcon::ResizeVertical
        } else if eff_tool == crate::tools::KeysoundTool::Select {
            if landing.is_some() {
                egui::CursorIcon::Crosshair
            } else if let Some((_, edge)) = hit {
                if edge { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Grab }
            } else {
                crate::timeline_ux::keysound_tool_cursor_icon(eff_tool)
            }
        } else {
            crate::timeline_ux::keysound_tool_cursor_icon(eff_tool)
        };
        if on_roll {
            ui.ctx().set_cursor_icon(cursor);
            crate::timeline_ux::paint_keysound_tool_cursor_badge(
                ui.ctx(),
                q,
                eff_tool,
                alt && !ctrl && !shift && frame.roll_tool == crate::tools::KeysoundTool::Select,
                p,
            );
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

    /// Where notes at (start, pitch) land after a drag of `anchor` by `dx` ms and `rows_up` rows, Snap off.
    fn dragged(notes: &[(f64, u8)], anchor: usize, dx: f64, rows_up: i32, scale: &'static str) -> Vec<(f64, u8)> {
        let roll = Roll { scale, fold: true, ..Roll::default() };
        let axis = RollAxis { top: 0.0, height: 400.0, row_height: 10.0, scroll_y: 0.0, pitches: roll.pitches() };
        let notes: Vec<Note> = notes
            .iter()
            .enumerate()
            .map(|(index, &(start_ms, pitch))| Note { index, start_ms, end_ms: start_ms + 100.0, pitch, velocity: 100, ..Note::default() })
            .collect();
        let indices: Vec<usize> = (0..notes.len()).collect();
        let view = TimeAxis { start: 0.0, zoom: 1.0 };
        let dy = f64::from(-rows_up) * axis.row_height;
        let moves = compute_multi_moves(anchor, &indices, &notes, dx, dy, &axis.pitches, view, &axis, &ks::SnapScene::default());
        // A note without a move stays where it is.
        notes.iter().map(|n| moves.iter().find(|m| m.0 == n.index).map_or((n.start_ms, n.pitch), |m| (m.1, m.2))).collect()
    }

    #[test]
    fn a_sideways_drag_keeps_the_pitch_of_a_note_below_the_roll() {
        assert_eq!(dragged(&[(1000.0, 24), (1000.0, 60)], 1, 50.0, 0, "chromatic"), [(1050.0, 24), (1050.0, 60)]);
    }

    #[test]
    fn a_sideways_drag_keeps_the_pitch_of_a_note_outside_the_folded_scale() {
        assert_eq!(dragged(&[(1000.0, 61), (1000.0, 60)], 1, 50.0, 0, "major"), [(1050.0, 61), (1050.0, 60)]);
    }

    #[test]
    fn a_note_below_the_roll_moves_as_far_as_the_note_under_the_pointer() {
        assert_eq!(dragged(&[(1000.0, 24), (1000.0, 60)], 1, 0.0, 2, "chromatic"), [(1000.0, 26), (1000.0, 62)]);
    }

    #[test]
    fn a_chord_on_the_top_row_stays_when_dragged_up() {
        let chord = [(1000.0, 81), (1000.0, 83), (1000.0, 84)];
        assert_eq!(dragged(&chord, 0, 0.0, 3, "chromatic"), chord);
    }

    #[test]
    fn a_chord_stops_as_a_whole_at_the_top_row() {
        let chord = [(1000.0, 79), (1000.0, 81), (1000.0, 83)];
        assert_eq!(dragged(&chord, 0, 0.0, 3, "chromatic"), [(1000.0, 80), (1000.0, 82), (1000.0, 84)]);
    }

    #[test]
    fn notes_stop_as_a_whole_at_the_start_of_the_song() {
        assert_eq!(dragged(&[(100.0, 60), (600.0, 64)], 1, -300.0, 0, "chromatic"), [(0.0, 60), (500.0, 64)]);
    }
}
