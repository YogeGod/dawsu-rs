//! Song Object bar (`Song · objects`) left-click selection, selection highlight rendering, and
//! keyboard routing for `←`/`→` stepping (`Shift+←`/`Shift+→` multi-select) and osu! `W`/`E`/`R`
//! instant Whistle / Finish / Clap toggling.

use crate::timeline::{Action, Song, View};
use dawsu_application::Application;
use dawsu_editor::keys::{Key, KeyChord, Mods};
use dawsu_foundation::Hitsound;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

/// Selection outline yellow replacing a selected circle's white border (or wrapping a selected
/// slider body).
pub const SELECTED_OUTLINE: Color32 = Color32::from_rgb(0xFF, 0xD6, 0x0A);

/// Prunes `view.selected_song_points` to objects still present in `app.selected_song_objects()`.
pub fn sync_selected_song_points(view: &mut View, app: &Application) {
    let selected = app.selected_song_objects();
    view.selected_song_points.retain(|(object, _)| selected.contains(object));
}

/// Whether `object` has point-level selection (e.g. only its slider head or tail was clicked).
pub fn has_point_selection(view: &View, object: usize) -> bool {
    view.selected_song_points.iter().any(|&(o, _)| o == object)
}

/// Whether the individual circle at `(kind, object, time_ms)` should replace its white outline
/// with [`SELECTED_OUTLINE`].
pub fn is_circle_outline_selected(app: &Application, view: &View, kind: &str, object: usize, time_ms: f64) -> bool {
    if !app.selected_song_objects().contains(&object) {
        return false;
    }
    if has_point_selection(view, object) { view.selected_song_points.contains(&(object, time_ms.round() as i64)) } else { kind != "slider" }
}

/// Outline color for a hit circle or slider node in the Song row: yellow when selected, else white.
pub fn circle_outline_color(app: &Application, view: &View, kind: &str, object: usize, time_ms: f64) -> Color32 {
    if is_circle_outline_selected(app, view, kind, object, time_ms) { SELECTED_OUTLINE } else { Color32::WHITE }
}

/// Selects and seeks to the clicked point, or to the start of a slider body or spinner.
/// Returns true to suppress free scrubbing for that press.
#[expect(clippy::too_many_arguments, reason = "Song-bar hit-test pass from timeline::show")]
pub fn hit_test_song_object_click(
    ui: &egui::Ui,
    song_row: Rect,
    time_left: f32,
    main_right: f32,
    view: &mut View,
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
            let key = (object, time.round() as i64);
            if shift {
                if !view.selected_song_points.remove(&key) {
                    view.selected_song_points.insert(key);
                }
            } else {
                view.selected_song_points.clear();
                view.selected_song_points.insert(key);
            }
            actions.push(Action::SelectSongObject { object, shift });
            actions.push(Action::Seek(time));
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
            if shift {
                view.selected_song_points.retain(|&(o, _)| o != object);
            } else {
                view.selected_song_points.clear();
            }
            actions.push(Action::SelectSongObject { object, shift });
            actions.push(Action::Seek(start));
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

/// Paints crisp yellow selection outlines and subtle vertical column accents for every currently
/// selected Song Object visible in `song_row` / `lanes`. When a slider has point-level selection
/// (e.g. only its head or tail was clicked), only that circle's outline turns yellow and no
/// full-slider stadium outline is painted.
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
    let ring = SELECTED_OUTLINE;
    let halo = Color32::from_rgba_unmultiplied(ring.r(), ring.g(), ring.b(), 56);
    let col_tint = Color32::from_rgba_unmultiplied(ring.r(), ring.g(), ring.b(), 44);
    let object_y = song_row.center().y;
    let diameter = crate::timeline_ux::song_object_diameter(song_row.height());
    let obj_scale = diameter / crate::wave::OBJECT_SIZE;
    let ring_w = (2.0 * obj_scale).clamp(1.5, 3.5);
    let spin_half = (2.5 * obj_scale).clamp(2.0, 6.0);

    // Subtle vertical column accent down through the lanes for each selected point.
    let lanes_painter = painter.with_clip_rect(lanes);
    for &(_, time, object) in &song.points[shown.clone()] {
        if !selected.contains(&object) {
            continue;
        }
        if has_point_selection(view, object) && !view.selected_song_points.contains(&(object, time.round() as i64)) {
            continue;
        }
        let x = time_left + view.x_of(time);
        if x >= time_left && x <= main_right {
            lanes_painter.vline(x.round() + 0.5, lanes.y_range(), Stroke::new(1.5, col_tint));
        }
    }

    // Selected slider tracks & spinners. Whole-slider body selection gets one yellow stadium
    // outline around head, body, and tail; point-selected slider heads/tails skip the stadium so
    // only the clicked circle is highlighted.
    let mut outlined = Vec::new();
    for &(kind, start, end, object) in &song.gameplay_spans[spans] {
        if !selected.contains(&object) {
            continue;
        }
        if kind == "slider" && has_point_selection(view, object) {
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

    // Selected circles & point-selected slider heads/repeats/tails: yellow ring directly on the
    // circle outline (keeps custom skins highlighted identically to Argon circles).
    for (at, &(kind, time, object)) in song.points.iter().enumerate().take(shown.end).skip(shown.start) {
        if !selected.contains(&object) || outlined.contains(&object) || !is_circle_outline_selected(app, view, kind, object, time) {
            continue;
        }
        let x = time_left + view.x_of(time);
        if x < time_left - diameter || x > main_right + diameter {
            continue;
        }
        let (radius, _) = radii.get(at).copied().unwrap_or((diameter * 0.5, true));
        objects_painter.circle_stroke(Pos2::new(x, object_y), radius, Stroke::new(ring_w, ring));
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
                    view.selected_song_points.clear();
                    reveal_ms(view, ms, timeline_width_px);
                    if app.live_sync_osu_scroll_active() {
                        app.seek_timeline(ms);
                        app.queue_outbound_selection();
                    }
                }
                true
            }
            (Key::Right, Mods::NONE) => {
                if let Some(ms) = app.step_song_object_selection(1, false) {
                    view.selected_song_points.clear();
                    reveal_ms(view, ms, timeline_width_px);
                    if app.live_sync_osu_scroll_active() {
                        app.seek_timeline(ms);
                        app.queue_outbound_selection();
                    }
                }
                true
            }
            (Key::Left, Mods::SHIFT) => {
                let prev = app.selected_song_objects().clone();
                if let Some(ms) = app.step_song_object_selection(-1, true) {
                    view.selected_song_points.retain(|&(o, _)| app.selected_song_objects().contains(&o) && prev.contains(&o));
                    reveal_ms(view, ms, timeline_width_px);
                    if app.live_sync_osu_scroll_active() {
                        app.seek_timeline(ms);
                        app.queue_outbound_selection();
                    }
                }
                true
            }
            (Key::Right, Mods::SHIFT) => {
                let prev = app.selected_song_objects().clone();
                if let Some(ms) = app.step_song_object_selection(1, true) {
                    view.selected_song_points.retain(|&(o, _)| app.selected_song_objects().contains(&o) && prev.contains(&o));
                    reveal_ms(view, ms, timeline_width_px);
                    if app.live_sync_osu_scroll_active() {
                        app.seek_timeline(ms);
                        app.queue_outbound_selection();
                    }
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
                view.selected_song_points.clear();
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

    #[test]
    fn point_selection_highlights_only_the_clicked_slider_endpoint_in_yellow() {
        let scratch = dawsu_test_support::Scratch::new("song-obj-point-outline");
        let map = scratch.path("SliderPoint.osu");
        std::fs::write(
            &map,
            concat!(
                "osu file format v14\r\n",
                "[General]\r\nMode:0\r\n",
                "[Metadata]\r\nTitle:Pt\r\nArtist:Test\r\nVersion:Hard\r\n",
                "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
                "[TimingPoints]\r\n0,500,4,2,0,80,1,0\r\n",
                "[HitObjects]\r\n",
                "100,100,500,1,0,0:0:0:0:\r\n",
                "100,100,1000,2,0,L|240:100,1,140\r\n",
            ),
        )
        .unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let song = crate::timeline::song(&app);
        let song_row = Rect::from_min_size(Pos2::new(100.0, 40.0), egui::vec2(600.0, 84.0));
        let lanes = Rect::from_min_size(Pos2::new(100.0, 150.0), egui::vec2(600.0, 200.0));
        let diameter = crate::timeline_ux::song_object_diameter(song_row.height());
        let radii = crate::wave::node_radii(&song.points, diameter);
        let mut view = View { start_ms: 0.0, ms_per_px: 5.0, ..View::default() };

        let render = |app: &Application, view: &View| -> (Vec<f32>, usize) {
            let ctx = egui::Context::default();
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 400.0))), ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let p = ui.painter();
                let op = p.with_clip_rect(song_row);
                paint_selected_song_objects(
                    p,
                    &op,
                    song_row,
                    lanes,
                    100.0,
                    700.0,
                    view,
                    app,
                    &song,
                    &radii,
                    0..song.points.len(),
                    0..song.gameplay_spans.len(),
                );
            });
            out.textures_delta.clear();
            let mut yellow_circles = Vec::new();
            let mut yellow_stadiums = 0;
            for clipped in &out.shapes {
                match &clipped.shape {
                    egui::Shape::Circle(c) if c.stroke.color == SELECTED_OUTLINE => yellow_circles.push(c.center.x),
                    egui::Shape::Rect(r) if r.stroke.color == SELECTED_OUTLINE => yellow_stadiums += 1,
                    _ => {}
                }
            }
            (yellow_circles, yellow_stadiums)
        };

        // 1. Slider head only (object 1 at 1000 ms).
        app.select_song_object(1, false);
        view.selected_song_points.clear();
        view.selected_song_points.insert((1, 1000));
        assert_eq!(circle_outline_color(&app, &view, "slider", 1, 1000.0), SELECTED_OUTLINE);
        assert_eq!(circle_outline_color(&app, &view, "slider", 1, 1500.0), Color32::WHITE);
        let (circles, stadiums) = render(&app, &view);
        assert_eq!(stadiums, 0, "head-only selection must not paint full-slider stadium outline");
        assert_eq!(circles, vec![100.0 + view.x_of(1000.0)], "only the slider head circle gets the yellow outline");

        // 2. Slider tail only (object 1 at 1500 ms).
        view.selected_song_points.clear();
        view.selected_song_points.insert((1, 1500));
        assert_eq!(circle_outline_color(&app, &view, "slider", 1, 1000.0), Color32::WHITE);
        assert_eq!(circle_outline_color(&app, &view, "slider", 1, 1500.0), SELECTED_OUTLINE);
        let (circles, stadiums) = render(&app, &view);
        assert_eq!(stadiums, 0, "tail-only selection must not paint full-slider stadium outline");
        assert_eq!(circles, vec![100.0 + view.x_of(1500.0)], "only the slider tail circle gets the yellow outline");

        // 3. Whole-slider body selection (no point entries).
        view.selected_song_points.clear();
        let (circles, stadiums) = render(&app, &view);
        assert_eq!(stadiums, 1, "body selection paints the yellow stadium outline");
        assert!(circles.is_empty(), "whole-slider stadium outline skips per-endpoint circle strokes");
    }
}
