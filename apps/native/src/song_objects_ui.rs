//! Song Object bar (`Song · objects`) left-click selection, selection highlight rendering, and
//! keyboard routing for `←`/`→` stepping (`Shift+←`/`Shift+→` multi-select) and osu! `W`/`E`/`R`
//! instant Whistle / Finish / Clap toggling.

use crate::theme;
use crate::timeline::{Action, Song, View};
use dawsu_application::Application;
use dawsu_editor::keys::{Key, KeyChord, Mods};
use dawsu_foundation::Hitsound;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

/// Hit-tests a left-click on a Song Object (circle, slider head/body, or spinner) inside
/// `song_row`. Returns `true` when an object was clicked (emitting `Action::SelectSongObject`)
/// so the caller can suppress playhead ruler scrubbing for that press.
#[expect(clippy::too_many_arguments, reason = "Song-bar hit-test pass from timeline::show")]
pub fn hit_test_song_object_click(
    ui: &egui::Ui,
    song_row: Rect,
    time_left: f32,
    main_right: f32,
    view: &View,
    song: &Song,
    allow_click: bool,
    actions: &mut Vec<Action>,
) -> bool {
    if !allow_click || egui::Popup::is_any_open(ui.ctx()) {
        return false;
    }
    let (pos, shift) = ui.input(|i| {
        if !i.pointer.primary_pressed() {
            return (None, false);
        }
        let pos = i.pointer.interact_pos().or(i.pointer.hover_pos());
        (pos, i.modifiers.shift)
    });
    let Some(pos) = pos else {
        return false;
    };
    if !song_row.contains(pos) {
        return false;
    }
    if ui.ctx().layer_id_at(pos).is_some_and(|l| l.order != egui::Order::Background) {
        return false;
    }

    let object_y = song_row.center().y;
    let diameter = crate::timeline_ux::song_object_diameter(song_row.height());
    let radius = (diameter * 0.5).max(8.0);
    let reach = radius + 6.0;
    let reach_ms = f64::from(reach) * view.ms_per_px;
    let (view_lo, view_hi) = (view.start_ms - reach_ms, view.ms_of(main_right - time_left) + reach_ms);

    // 1. Check points (circles + slider heads/tails) in reverse paint order so topmost wins.
    let shown = crate::song_cull::point_range(|i| song.points[i].1, song.points.len(), view_lo, view_hi);
    for &(_, time, object) in song.points[shown].iter().rev() {
        let x = time_left + view.x_of(time);
        let dx = pos.x - x;
        let dy = pos.y - object_y;
        let hit_r = radius + 4.0;
        if dx * dx + dy * dy <= hit_r * hit_r {
            actions.push(Action::SelectSongObject { object, shift });
            return true;
        }
    }

    // 2. Check slider bodies & spinner spans.
    let spans = crate::song_cull::span_range(|i| song.gameplay_spans[i].1, song.gameplay_spans.len(), song.max_span_ms, view_lo, view_hi);
    let half_band = (diameter * 0.42).max(8.0);
    for &(_, start, end, object) in song.gameplay_spans[spans].iter().rev() {
        let x1 = time_left + view.x_of(start);
        let x2 = time_left + view.x_of(end);
        let rect = Rect::from_min_max(Pos2::new(x1.min(x2) - 4.0, object_y - half_band), Pos2::new(x1.max(x2) + 4.0, object_y + half_band));
        if rect.contains(pos) {
            actions.push(Action::SelectSongObject { object, shift });
            return true;
        }
    }

    false
}

/// Space between a selected object's circle and its selection outline.
const SELECTION_GAP: f32 = 2.5;

/// The outline of a selected slider: one stadium around the head circle, the body and the tail
/// circle, never across them. Returns the rect and its corner radius (half its height).
fn slider_selection_outline(left: f32, right: f32, y: f32, radius: f32) -> (Rect, f32) {
    let r = radius + SELECTION_GAP;
    (Rect::from_min_max(Pos2::new(left - r, y - r), Pos2::new(right + r, y + r)), r)
}

/// Paints crisp cyan selection rings and subtle vertical column accents for every currently
/// selected Song Object visible in `song_row` / `lanes`.
#[expect(clippy::too_many_arguments, reason = "Song-bar selection overlay from timeline::show")]
pub fn paint_selected_song_objects(
    painter: &egui::Painter,
    objects_painter: &egui::Painter,
    song_row: Rect,
    lanes: Rect,
    time_left: f32,
    main_right: f32,
    view: &View,
    app: &Application,
    song: &Song,
    radii: &[(f32, bool)],
    shown: std::ops::Range<usize>,
    spans: std::ops::Range<usize>,
) {
    let selected = app.selected_song_objects();
    if selected.is_empty() {
        return;
    }
    let p = theme::palette();
    let ring = p.accent;
    let halo = Color32::from_rgba_unmultiplied(ring.r(), ring.g(), ring.b(), 56);
    let col_tint = Color32::from_rgba_unmultiplied(ring.r(), ring.g(), ring.b(), 44);
    let object_y = song_row.center().y;
    let diameter = crate::timeline_ux::song_object_diameter(song_row.height());
    let obj_scale = diameter / crate::wave::OBJECT_SIZE;
    let spin_half = (2.5 * obj_scale).clamp(2.0, 6.0);

    // Subtle vertical column accent down through the lanes for each selected object start.
    let lanes_painter = painter.with_clip_rect(lanes);
    for &(_, time, object) in &song.points[shown.clone()] {
        if !selected.contains(&object) {
            continue;
        }
        let x = time_left + view.x_of(time);
        if x >= time_left && x <= main_right {
            lanes_painter.vline(x.round() + 0.5, lanes.y_range(), Stroke::new(1.5, col_tint));
        }
    }

    // Selected slider tracks & spinners. A slider gets one outline around its head, body and
    // tail; its own points then get no rings, so nothing is drawn across a circle.
    let mut outlined = Vec::new();
    for &(kind, start, end, object) in &song.gameplay_spans[spans] {
        if !selected.contains(&object) {
            continue;
        }
        let (left, right) = (time_left + view.x_of(start), time_left + view.x_of(end));
        if right < time_left - diameter || left > main_right + diameter {
            continue;
        }
        if kind == "slider" {
            outlined.push(object);
            let (r, corner) = slider_selection_outline(left, right, object_y, diameter * 0.5);
            let halo_rect = r.expand(2.0);
            objects_painter.rect_stroke(halo_rect, crate::theme::radius_round(halo_rect), Stroke::new(4.0, halo), egui::StrokeKind::Middle);
            objects_painter.rect_stroke(r, corner, Stroke::new(2.0, ring), egui::StrokeKind::Middle);
        } else {
            let r = Rect::from_min_max(
                Pos2::new(left.max(time_left), object_y - spin_half - 2.5),
                Pos2::new(right.min(main_right).max(left.max(time_left) + 1.0), object_y + spin_half + 2.5),
            );
            objects_painter.rect_stroke(r, crate::theme::RADIUS_MARK, Stroke::new(2.0, ring), egui::StrokeKind::Outside);
        }
    }

    // Selected circles & slider heads/tails.
    for (at, &(_, time, object)) in song.points.iter().enumerate().take(shown.end).skip(shown.start) {
        if !selected.contains(&object) || outlined.contains(&object) {
            continue;
        }
        let x = time_left + view.x_of(time);
        if x < time_left - diameter || x > main_right + diameter {
            continue;
        }
        let (radius, _) = radii.get(at).copied().unwrap_or((diameter * 0.5, true));
        let center = Pos2::new(x, object_y);
        objects_painter.circle_stroke(center, radius + 4.5, Stroke::new(4.0, halo));
        objects_painter.circle_stroke(center, radius + 2.5, Stroke::new(2.0, ring));
    }
}

/// Routes `←`/`→`, `Shift+←`/`Shift+→`, `W`/`E`/`R`, and `Esc` when Song Objects are selected
/// in Hitsounds/Drums mode. Returns all remaining unconsumed chords so normal shortcuts stay intact.
pub fn handle_song_object_keys(app: &mut Application, view: &mut View, timeline_width_px: f32, presses: Vec<KeyChord>) -> Vec<KeyChord> {
    if !app.has_song_object_selection() || presses.is_empty() {
        return presses;
    }
    let mut rest = Vec::with_capacity(presses.len());
    for chord in presses {
        let consumed = match (chord.key, chord.mods) {
            (Key::Left, Mods::NONE) => {
                if let Some(ms) = app.step_song_object_selection(-1, false) {
                    reveal_ms(view, ms, timeline_width_px);
                }
                true
            }
            (Key::Right, Mods::NONE) => {
                if let Some(ms) = app.step_song_object_selection(1, false) {
                    reveal_ms(view, ms, timeline_width_px);
                }
                true
            }
            (Key::Left, Mods::SHIFT) => {
                if let Some(ms) = app.step_song_object_selection(-1, true) {
                    reveal_ms(view, ms, timeline_width_px);
                }
                true
            }
            (Key::Right, Mods::SHIFT) => {
                if let Some(ms) = app.step_song_object_selection(1, true) {
                    reveal_ms(view, ms, timeline_width_px);
                }
                true
            }
            (Key::W, Mods::NONE) => {
                app.toggle_song_objects_addition(Hitsound::Whistle);
                true
            }
            (Key::E, Mods::NONE) => {
                app.toggle_song_objects_addition(Hitsound::Finish);
                true
            }
            (Key::R, Mods::NONE) => {
                app.toggle_song_objects_addition(Hitsound::Clap);
                true
            }
            (Key::Escape, Mods::NONE) => {
                app.clear_song_object_selection();
                true
            }
            _ => false,
        };
        if !consumed {
            rest.push(chord);
        }
    }
    rest
}

fn reveal_ms(view: &mut View, ms: f64, width_px: f32) {
    let span_ms = f64::from(width_px.max(200.0)) * view.ms_per_px;
    let margin = span_ms * 0.12;
    if ms < view.start_ms + margin {
        view.start_ms = (ms - margin).max(crate::timeline::MIN_START_MS);
    } else if ms > view.start_ms + span_ms - margin {
        view.start_ms = (ms - span_ms + margin).max(crate::timeline::MIN_START_MS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The outline went straight across the head and tail circles: it must hold both whole
    /// circles with a gap, and its round caps must follow the circles (corner radius = half height).
    #[test]
    fn the_slider_selection_outline_goes_around_the_head_and_tail_circles() {
        let (left, right, y, radius) = (100.0, 300.0, 50.0, 20.0);
        let (outline, corner) = slider_selection_outline(left, right, y, radius);
        for x in [left, right] {
            let circle = Rect::from_center_size(Pos2::new(x, y), egui::vec2(2.0 * radius, 2.0 * radius));
            assert!(outline.shrink(SELECTION_GAP - 0.01).contains_rect(circle), "{outline:?} holds the circle at {x} with a gap");
        }
        assert!((corner - outline.height() / 2.0).abs() < 0.01, "round caps follow the circles");
        assert!((outline.center().y - y).abs() < 0.01);
    }
}
