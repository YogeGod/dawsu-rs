//! Piano-roll canvas painting: row shading, high-contrast Snap-following grid, object lines,
//! ghost notes, sustain pedal band, notes (with multi-note drag preview), and marquee box.

use super::{Drag, Frame, Roll};
use crate::grid::Kind as GridKind;
use crate::keysounds::{self as ks, Note, RollAxis, TimeAxis};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke};

/// Height of the band along the roll's bottom edge that shows where the sustain pedal is held.
const SUSTAIN_BAND_PX: f32 = 4.0;

pub(super) fn active_notes(summary: Option<&ks::Summary>) -> (Option<&ks::Track>, &[Note]) {
    let track = summary.and_then(ks::Summary::active);
    (track, track.map_or(&[], |t| t.notes.as_slice()))
}

/// How the roll draws a note: grey (Generate never considers it), hollow (left out), filled.
pub(super) fn note_state(note: &Note) -> u8 {
    if note.muted || note.synced.is_none() {
        0
    } else if note.synced == Some(false) {
        1
    } else {
        2
    }
}

/// The x ranges of the sustain band inside `left..right` for a roll starting at `start_ms`.
pub(super) fn sustain_band(spans: &[(f64, f64)], start_ms: f64, ms_per_px: f64, left: f32, right: f32) -> Vec<(f32, f32)> {
    if !(ms_per_px.is_finite() && ms_per_px > 0.0) {
        return Vec::new();
    }
    let x_of = |ms: f64| left + ((ms - start_ms) / ms_per_px) as f32;
    spans.iter().map(|&(start, end)| (x_of(start).max(left), x_of(end).min(right))).filter(|(x0, x1)| x1 > x0).collect()
}

#[expect(clippy::too_many_arguments, reason = "focused roll painting pass taking frame and resolved layout")]
pub(super) fn paint_roll(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    roll: &Roll,
    frame: &Frame,
    view: TimeAxis,
    axis: &RollAxis,
    pitches: &[u8],
    notes: &[Note],
    track: Option<&ks::Track>,
    landing: Option<(f64, f64, u8)>,
    hovered: bool,
) {
    let p = &crate::theme::palette();
    let area = frame.area;
    let x_of = |ms: f64| area.left() + ((ms - frame.start_ms) / frame.ms_per_px) as f32;
    let rect_of = |note: &Note| {
        ks::note_rect(note, view, axis).map(|b| Rect::from_min_size(Pos2::new(area.left() + b.x as f32, b.y as f32), egui::vec2(b.w as f32, b.h as f32)))
    };

    // 1. Pitch rows: white/black key and out-of-scale fills, plus horizontal row dividers.
    let editor = crate::grid::editor_palette(p);
    painter.rect_filled(area, 0.0, editor.grid_bg);
    let scale_mask = roll.active_scale_mask();
    let (first, last) = ks::visible_rows(axis);
    for row in first..=last.max(0) as usize {
        let Some(&pitch) = pitches.get(row) else { break };
        let y = area.top() + row as f32 * roll.row_height - axis.scroll_y as f32;
        let outside = !roll.fold && (scale_mask >> (pitch % 12)) & 1 == 0;
        if outside || ks::is_black_key(pitch) {
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(area.left(), y), egui::vec2(area.width(), roll.row_height)),
                0.0,
                if outside { editor.grid_bg.lerp_to_gamma(editor.grid, 0.55) } else { editor.alternate_row },
            );
        }
        let edge = if pitch % 12 == 0 { editor.grid } else { editor.grid_sub };
        painter.line_segment([Pos2::new(area.left(), y + roll.row_height - 0.5), Pos2::new(area.right(), y + roll.row_height - 0.5)], Stroke::new(1.0, edge));
    }

    // 2. High-contrast vertical Snap-following grid painted AFTER row fills so row shading never hides it.
    let area_painter = painter.with_clip_rect(area);
    for mark in frame.marks {
        let x = crate::grid::line_center(area.left() + mark.x, area_painter.pixels_per_point());
        if x < area.left() || x > area.right() {
            continue;
        }
        let stroke = match mark.kind {
            GridKind::Bar | GridKind::EditorBar | GridKind::LongSnap => Stroke::new(1.25, editor.grid_bar),
            GridKind::Beat => Stroke::new(1.0, editor.grid_beat),
            GridKind::Sub(div) if p.editor_grid_ink == Color32::TRANSPARENT => {
                // Keep the piano roll's divisor cues until a specific grid color is chosen.
                let tint = crate::grid::snap_colour(div);
                Stroke::new(1.0, editor.grid_sub.lerp_to_gamma(tint, if div <= 4 { 0.18 } else { 0.12 }))
            }
            GridKind::Sub(_) => Stroke::new(1.0, editor.grid_sub),
        };
        area_painter.vline(x, area.top()..=area.bottom(), stroke);
    }

    // 3. Object lines (always in Snap mode Objects, where the grid is gone) and ghost notes from
    // other tracks.
    if roll.object_lines || frame.snap.objects {
        let object_line = crate::grid::object_line_colour(p);
        for &time in frame.objects {
            let x = x_of(time).round();
            if (area.left()..=area.right()).contains(&x) {
                area_painter.line_segment([Pos2::new(x, area.top()), Pos2::new(x, area.bottom())], Stroke::new(1.0, object_line));
            }
        }
    }
    if roll.ghosts
        && let Some(summary) = &roll.summary
    {
        for other in summary.tracks.iter().filter(|t| Some(t.id) != summary.active_track_id) {
            for note in &other.notes {
                if let Some(b) = rect_of(note) {
                    area_painter.rect_filled(b, 0.0, Color32::from_rgba_unmultiplied(148, 163, 184, 56));
                }
            }
        }
    }

    // 4. Sustain pedal band along the bottom edge, under the notes.
    for (x0, x1) in sustain_band(&roll.sustain, frame.start_ms, frame.ms_per_px, area.left(), area.right()) {
        let band = Rect::from_min_max(Pos2::new(x0, area.bottom() - SUSTAIN_BAND_PX), Pos2::new(x1, area.bottom()));
        area_painter.rect_filled(band, 0.0, p.accent.gamma_multiply(if roll.sustain_off { 0.15 } else { 0.5 }));
        area_painter.hline(x0..=x1, band.top() + 0.5, Stroke::new(1.0, p.accent.gamma_multiply(if roll.sustain_off { 0.6 } else { 1.0 })));
        ui.interact(band, ui.scope_id().with(("sustain-band", x0 as i32)), egui::Sense::hover()).on_hover_text(if roll.sustain_off {
            "Sustain pedal held (off for this track)"
        } else {
            "Sustain pedal held"
        });
    }

    // 5. Active track's notes (selected/dragged last); live preview for single or multi-note drag/velocity.
    let preview = |note: &Note| -> Option<Note> {
        if let Some(Drag::Note { anchor, copy: false, moves, resize_payload, .. }) = &roll.drag {
            if let Some(payload) = resize_payload
                && *anchor == note.index
                && let Some(end) = payload["endMs"].as_f64()
            {
                let mut resized = note.clone();
                resized.end_ms = end;
                return Some(resized);
            }
            if let Some(&(_, new_start, new_pitch)) = moves.iter().find(|&&(idx, _, _)| idx == note.index) {
                let mut moved = note.clone();
                moved.end_ms = new_start + (note.end_ms - note.start_ms);
                moved.start_ms = new_start;
                moved.pitch = new_pitch;
                return Some(moved);
            }
        }
        if let Some(Drag::Velocity { notes: targets, delta, .. }) = &roll.drag
            && targets.iter().any(|&(idx, _)| idx == note.index)
        {
            let mut adj = note.clone();
            adj.velocity = (i32::from(note.velocity) + *delta).clamp(1, 127) as u8;
            return Some(adj);
        }
        None
    };
    let erasing: Vec<usize> = match &roll.drag {
        Some(Drag::Erase { indices, .. }) => indices.clone(),
        _ => Vec::new(),
    };
    let mut order: Vec<&Note> = notes.iter().filter(|n| !roll.is_selected(n.index)).collect();
    order.extend(notes.iter().filter(|n| roll.is_selected(n.index)));
    let track_audible = roll.track_id().is_none_or(|tid| ks::is_track_audible(roll.summary.as_deref(), tid));
    let track_color = track.and_then(|t| t.color.as_deref());
    for note in order {
        let change = preview(note);
        let drawn = change.as_ref().unwrap_or(note);
        let Some(b) = rect_of(drawn) else { continue };
        if b.right() < area.left() || b.left() > area.right() || b.bottom() < area.top() || b.top() > area.bottom() {
            continue;
        }
        let state = if !track_audible { 0 } else { note_state(note) };
        let (base_tone, custom_fill) = crate::event_color::resolve_keysound_fill(state, drawn.velocity, track_color, note.color.as_deref());
        let performance = super::performance::note_ink(roll, drawn);
        let base_tone = performance.as_ref().filter(|_| state == 2 && !custom_fill).map_or(base_tone, |v| v.0);
        let light = if state != 0 {
            crate::hit_paint::note_light_intensity(frame.playhead_ms, drawn.start_ms, drawn.end_ms, frame.playing, frame.reduced_motion)
        } else {
            0.0
        };
        let tone = if light > 0.01 { crate::hit_paint::brighten_for_hit(base_tone, light) } else { base_tone };
        if state != 1 {
            area_painter.rect_filled(b, 0.0, tone);
            if custom_fill {
                crate::event_color::paint_note_volume_bar(&area_painter, b, drawn.velocity);
            }
        }
        let edge = if roll.is_selected(note.index) {
            Color32::WHITE
        } else if state == 1 {
            tone
        } else if light > 0.01 {
            Color32::from_white_alpha((115.0 + light * 125.0).round() as u8)
        } else {
            Color32::from_black_alpha(115)
        };
        area_painter.rect_stroke(b, 0.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
        if roll.row_height >= 11.0 && b.width() >= 22.0 {
            area_painter.text(
                Pos2::new(b.left() + 3.0, b.center().y),
                Align2::LEFT_CENTER,
                performance.filter(|_| b.width() > 100.).map_or_else(|| ks::pitch_name(drawn.pitch), |v| v.1),
                crate::theme::semibold(if b.width() > 100. { 11. } else { 9. }),
                if state == 1 { tone } else { p.accent_ink },
            );
        }
        if erasing.contains(&note.index) {
            area_painter.rect_filled(b, 0.0, p.error.gamma_multiply(0.55));
            area_painter.rect_stroke(b, 0.0, Stroke::new(1.0, p.error), egui::StrokeKind::Inside);
        }
    }

    // 5b. Ctrl+Alt copy-drag ghosts and Ctrl+Shift velocity delta readout.
    if let Some(Drag::Note { copy: true, moves, .. }) = &roll.drag {
        for &(idx, start_ms, pitch) in moves {
            if let Some(orig) = notes.iter().find(|n| n.index == idx) {
                let ghost = Note { start_ms, end_ms: start_ms + (orig.end_ms - orig.start_ms), pitch, velocity: orig.velocity, ..Note::default() };
                if let Some(b) = rect_of(&ghost) {
                    area_painter.rect_filled(b, 0.0, p.accent.gamma_multiply(0.45));
                    area_painter.rect_stroke(b, 0.0, Stroke::new(1.0, editor.playhead), egui::StrokeKind::Inside);
                }
            }
        }
    }
    if let Some(Drag::Velocity { anchor, delta, .. }) = &roll.drag
        && let Some(orig) = notes.iter().find(|n| n.index == *anchor)
        && let Some(b) = rect_of(orig)
    {
        let next_v = (i32::from(orig.velocity) + *delta).clamp(1, 127);
        let txt = if *delta >= 0 { format!("vel {next_v} (+{delta})") } else { format!("vel {next_v} ({delta})") };
        area_painter.text(Pos2::new(b.left(), (b.top() - 4.0).max(area.top() + 10.0)), Align2::LEFT_BOTTOM, txt, FontId::proportional(10.0), editor.playhead);
    }

    // 5c. Active growing Tap Recording preview bars while holding keys during playback.
    for (start_ms, end_ms, pitch, velocity) in roll.active_tap_notes(frame.playhead_ms) {
        let tap_note = Note { start_ms, end_ms, pitch, velocity, ..Note::default() };
        if let Some(b) = rect_of(&tap_note) {
            area_painter.rect_filled(b, 0.0, p.accent.gamma_multiply(0.75));
            area_painter.rect_stroke(b, 0.0, Stroke::new(1.5, editor.playhead), egui::StrokeKind::Inside);
            if roll.row_height >= 11.0 && b.width() >= 22.0 {
                area_painter.text(Pos2::new(b.left() + 3.0, b.center().y), Align2::LEFT_CENTER, ks::pitch_name(pitch), FontId::proportional(9.0), p.accent_ink);
            }
        }
    }

    // 5d. Scissor cut guide line (+ Alt repeated split lines).
    if hovered
        && frame.roll_tool == crate::tools::KeysoundTool::Split
        && let Some(q) = ui.input(|i| i.pointer.hover_pos())
        && area.contains(q)
    {
        let (x, y) = (f64::from(q.x - area.left()), f64::from(q.y));
        let raw_ms = ks::point_at(x, y, view, axis).0;
        let cut_ms = frame.snap.nearest(raw_ms).round().max(0.0);
        let cx = x_of(cut_ms).round() + 0.5;
        if (area.left()..=area.right()).contains(&cx) {
            area_painter.vline(cx, area.top()..=area.bottom(), Stroke::new(1.5, p.warning));
        }
        if ui.input(|i| i.modifiers.alt)
            && let Some((idx, _)) = ks::hit_test(notes, x, y, view, axis)
            && let Some(clicked) = notes.iter().find(|n| n.index == idx)
        {
            let step_ms = (cut_ms - clicked.start_ms).round().max(ks::NOTE_FLOOR_MS);
            for repeat_ms in ks::repeated_split_cuts(clicked.start_ms, clicked.end_ms, step_ms) {
                let rx = x_of(repeat_ms).round() + 0.5;
                if (area.left()..=area.right()).contains(&rx) {
                    area_painter.vline(rx, area.top()..=area.bottom(), Stroke::new(1.0, p.warning.gamma_multiply(0.55)));
                }
            }
        }
    }

    // 6. Marquee selection rectangle while dragging on empty roll space.
    if let Some(Drag::Marquee { start, current, .. }) = &roll.drag {
        let mrect = Rect::from_two_pos(*start, *current).intersect(area);
        if mrect.width() >= 2.0 || mrect.height() >= 2.0 {
            let fill = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 52);
            area_painter.rect_filled(mrect, crate::theme::RADIUS_MARK, fill);
            area_painter.rect_stroke(mrect, crate::theme::RADIUS_MARK, Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
        }
    }

    // 7. Landing ghost note (Draw / Alt-hover) and empty-roll hint.
    if let Some((start, end, pitch)) = landing {
        let ghost = Note { start_ms: start, end_ms: end, pitch, ..Note::default() };
        if let Some(b) = rect_of(&ghost) {
            area_painter.rect_stroke(b, 0.0, Stroke::new(1.0, editor.playhead.gamma_multiply(0.85)), egui::StrokeKind::Inside);
            if roll.row_height >= 11.0 && b.width() >= 22.0 {
                area_painter.text(
                    Pos2::new(b.left() + 3.0, b.center().y),
                    Align2::LEFT_CENTER,
                    ks::pitch_name(pitch),
                    FontId::proportional(9.0),
                    editor.playhead,
                );
            }
        }
    }
    if let Some(track) = track
        && track.notes.is_empty()
    {
        let hint = crate::schemes::text_on(p.muted, editor.grid_bg);
        area_painter.text(area.center(), Align2::CENTER_CENTER, ks::empty_roll_hint(&track.name, frame.draw_key), FontId::proportional(13.0), hint);
    }
}
