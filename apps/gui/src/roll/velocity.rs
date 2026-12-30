//! Velocity bars, ramp gestures and handle overlays.

use super::*;

const BAR_REACH_PX: f32 = 6.0;

/// The velocity lane: a bar per note at its start; a press on a bar drags its velocity.
/// `timeline/volume.rs` draws the left header column (`Velocity | Mixer` and ramp tips).
pub(super) fn velocity_lane(ui: &mut egui::Ui, roll: &mut Roll, frame: &Frame, notes: &[Note], hovered: bool, asks: &mut Vec<Ask>) {
    let p = crate::theme::palette();
    let lane = frame.lower;
    let painter = ui.painter_at(lane);
    painter.rect_filled(lane, 0.0, p.volume);
    for fraction in [0.0, 0.5, 1.0] {
        let y = lane.top() + ((lane.height() - 1.0) * fraction).round();
        painter.line_segment([Pos2::new(lane.left(), y), Pos2::new(lane.right(), y)], Stroke::new(1.0, Color32::from_white_alpha(15)));
    }
    let x_of = |ms: f64| lane.left() + ((ms - frame.start_ms) / frame.ms_per_px) as f32;
    let y_of = |v: f32| lane.top() + (lane.height() - 2.0) * (1.0 - v.clamp(0.0, 127.0) / 127.0) + 1.0;
    let mut vbars = crate::volume_handles::from_keysound_notes(notes, roll);
    let (pos, pressed, released, right_down, any_down, m) = ui.input(|i| {
        (i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.secondary_pressed(), i.pointer.any_down(), i.modifiers)
    });
    // The wheel bends a ramp while it is drawn (Shift may turn it sideways).
    if let Some(ramp) = roll.ramp.as_mut() {
        let turn = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::MouseWheel { delta, .. } => Some(if delta.y != 0.0 { -delta.y } else { -delta.x }),
                _ => None,
            })
        });
        if let Some(turn) = turn {
            ramp.curve = ks::ramp_bend(ramp.curve, f64::from(turn));
        }
    }
    let draw_tool = frame.roll_tool == crate::tools::KeysoundTool::Draw;
    let vh_suppressed = m.shift || draw_tool;
    if right_down && (roll.ramp.is_some() || roll.velocity.is_some() || roll.vel_paint.is_some()) {
        (roll.ramp, roll.velocity, roll.vel_paint) = (None, None, None);
    } else if let Some(q) = pos {
        let velocity = ks::velocity_at_y(f64::from(q.y - lane.top()), f64::from(lane.height()));
        let ms = (frame.start_ms + f64::from(q.x - lane.left()) * frame.ms_per_px).max(0.0);
        let ctrl = m.ctrl || m.command;
        let vh_owned = roll.ramp.is_none()
            && roll.velocity.is_none()
            && roll.vel_paint.is_none()
            && roll.vel_handles.owns_pointer(lane, &vbars, x_of, q, m, vh_suppressed, pressed, BAR_REACH_PX);
        let over_handle = !egui::Popup::is_any_open(ui.ctx())
            && ui.ctx().layer_id_at(q).is_none_or(|l| l.order == egui::Order::Background)
            && roll.vel_handles.contains_handle(q);
        let (ramp_hover, bar_hover) = (hovered || (vh_suppressed && over_handle), hovered || (ctrl && over_handle));
        if ramp_hover && pressed && lane.contains(q) && m.shift && roll.ramp.is_none() && !roll.vel_handles.is_active() {
            let curve = ks::ramp_curve(m.alt, m.ctrl, 0.0);
            roll.ramp = Some(Ramp { start_ms: ms, end_ms: ms, start_vel: velocity, end_vel: velocity, curve, keys: curve });
        } else if let Some(ramp) = roll.ramp.as_mut() {
            (ramp.curve, ramp.keys) = ks::ramp_move(ramp.curve, ramp.keys, m.alt, m.ctrl);
            (ramp.end_ms, ramp.end_vel) = (ms, velocity);
        } else if ramp_hover && !vh_owned && pressed && lane.contains(q) && (draw_tool || m.alt) && !ctrl && roll.velocity.is_none() && roll.vel_paint.is_none()
        {
            roll.vel_paint = Some(crate::keysound_keys::VelPaint::start(notes, ms, velocity, f64::from(BAR_REACH_PX) * frame.ms_per_px));
        } else if let Some(paint) = roll.vel_paint.as_mut() {
            paint.apply(notes, ms, velocity, (3.5 * frame.ms_per_px).max(5.0));
        } else if bar_hover && !vh_owned && pressed && lane.contains(q) && roll.velocity.is_none() {
            let (reach, at) = (f64::from(BAR_REACH_PX) * frame.ms_per_px, frame.start_ms + f64::from(q.x - lane.left()) * frame.ms_per_px);
            if let Some(note) =
                notes.iter().filter(|n| (n.start_ms - at).abs() <= reach).min_by(|a, b| (a.start_ms - at).abs().total_cmp(&(b.start_ms - at).abs()))
            {
                if ctrl {
                    roll.toggle_selection(note.index);
                } else {
                    roll.set_single_selection(Some(note.index));
                    roll.velocity = Some((note.index, velocity));
                }
            }
        } else if let Some((index, _)) = roll.velocity {
            roll.velocity = Some((index, velocity));
        }
        if (released || !any_down)
            && let Some(ramp) = roll.ramp.take()
            && ramp.end_ms != ramp.start_ms
            && let Some(track) = roll.track_id()
        {
            asks.push(Ask::Send(json!({ "kind": "velocity_ramp", "trackId": track, "startMs": ramp.start_ms.round(), "endMs": ramp.end_ms.round(), "startVelocity": ramp.start_vel, "endVelocity": ramp.end_vel, "curve": ramp.curve.clamp(-4.0, 4.0) })));
        }
        if (released || !any_down)
            && let Some(paint) = roll.vel_paint.take()
            && let Some(track) = roll.track_id()
        {
            let pairs = paint.finish_pairs(notes);
            if !pairs.is_empty() {
                asks.push(Ask::Send(json!({ "kind": "set_velocities", "trackId": track, "updates": pairs })));
            }
        }
        if (released || !any_down)
            && let Some((index, velocity)) = roll.velocity.take()
            && let Some(track) = roll.track_id()
            && notes.iter().any(|n| n.index == index && n.velocity != velocity)
        {
            asks.push(Ask::Send(json!({ "kind": "set_velocity", "trackId": track, "noteIndex": index, "velocity": velocity })));
        }
    } else if !any_down {
        (roll.ramp, roll.velocity, roll.vel_paint) = (None, None, None);
    }
    crate::volume_handles::paint_ghosts(&painter, &roll.vel_handles, lane, false, x_of, y_of);
    let track_audible = roll.track_id().is_none_or(|tid| ks::is_track_audible(roll.summary.as_deref(), tid));
    let track_color = roll.summary.as_deref().and_then(Summary::active).and_then(|t| t.color.as_deref());
    for note in notes {
        let x = x_of(note.start_ms).round();
        if x < lane.left() || x > lane.right() {
            continue;
        }
        let velocity = roll
            .ramp
            .and_then(|r| r.velocity_at(note.start_ms))
            .or_else(|| roll.vel_paint.as_ref().and_then(|p| p.preview(note.index)))
            .or_else(|| roll.vel_handles.preview_value(note.index, dawsu_editor::volume_transform::ValueBounds::KEYSOUNDS).map(|v| v.clamp(1, 127) as u8))
            .unwrap_or_else(|| roll.velocity.filter(|v| v.0 == note.index).map_or(note.velocity, |v| v.1));
        let bar = ((lane.height() - 2.0) * f32::from(velocity) / 127.0).round().max(1.0);
        let (state, selected) = (if !track_audible { 0 } else { paint::note_state(note) }, roll.is_selected(note.index));
        let (tone, _) = crate::event_color::resolve_keysound_fill(state, velocity, track_color, note.color.as_deref());
        let b = Rect::from_min_size(Pos2::new(x, lane.bottom() - bar), egui::vec2(if state == 1 || selected { 5.0 } else { 3.0 }, bar));
        if state == 1 {
            painter.rect_stroke(b, 0.0, Stroke::new(1.0, tone), egui::StrokeKind::Inside);
        } else {
            painter.rect_filled(b, 0.0, tone);
        }
        if selected {
            painter.rect_stroke(b.expand(0.5), 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
        }
    }
    if let Some(ramp) = roll.ramp {
        let points: Vec<Pos2> = (0..=24)
            .map(|i| {
                let ms = ramp.start_ms + (ramp.end_ms - ramp.start_ms) * f64::from(i) / 24.0;
                Pos2::new(x_of(ms), y_of(f32::from(ramp.velocity_at(ms).unwrap_or(ramp.start_vel))))
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(1.5, Color32::from_rgb(0xef, 0xc1, 0x6a))));
    }
    for b in &mut vbars {
        b.selected = roll.is_selected(b.id);
    }
    crate::volume_handles::show_keysounds_velocity_overlay(ui, &painter, lane, notes, &vbars, BAR_REACH_PX, vh_suppressed, roll, x_of, y_of, asks);
}
