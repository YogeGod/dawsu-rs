//! The read-only hitsound timeline (MAP.md W0-1): one row per lane that has hits, each hit drawn
//! as a diamond at its time, a seconds ruler and the playhead. Wave 1 replaces the ruler with
//! bars and beats from the timing points and adds the waveform and object overview.

use dawsu_application::{Application, view::snapshot_view};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Shape, Stroke};

/// What part of the song the timeline shows: its left edge and its zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub start_ms: f64,
    pub ms_per_px: f64,
}

impl Default for View {
    fn default() -> Self {
        View { start_ms: 0.0, ms_per_px: 5.0 }
    }
}

impl View {
    pub fn x_of(&self, ms: f64) -> f32 {
        ((ms - self.start_ms) / self.ms_per_px) as f32
    }
    pub fn ms_of(&self, x: f32) -> f64 {
        self.start_ms + f64::from(x) * self.ms_per_px
    }
    /// Zooms by `factor` (above 1 zooms out) keeping the time under `anchor_x` where it is.
    pub fn zoom_at(&mut self, anchor_x: f32, factor: f64) {
        let anchor = self.ms_of(anchor_x);
        self.ms_per_px = (self.ms_per_px * factor).clamp(0.05, 200.0);
        self.start_ms = anchor - f64::from(anchor_x) * self.ms_per_px;
    }
}

/// One lane with its hits' times, in the composer's lane order.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub hits_ms: Vec<f64>,
    /// Each hit's volume (its own gain, else its moment's), or `None` when it is muted.
    pub volumes: Vec<Option<i32>>,
}

/// The lanes that have at least one hit, in the scene's order: the same view snapshot the Tauri
/// app draws from (`dawsu_application::view`, MAP.md W0-2).
pub fn rows(app: &Application) -> Vec<Row> {
    let Some(scene) = snapshot_view(app, true).scene else { return Vec::new() };
    let mut rows: Vec<Row> = scene.lanes.iter().map(|lane| Row { name: lane.name.clone(), hits_ms: Vec::new(), volumes: Vec::new() }).collect();
    for (time, volume, hits) in scene.moments.hits_by_time() {
        for (row, gain, muted) in hits {
            rows[row].hits_ms.push(time);
            rows[row].volumes.push((!muted).then_some(gain.unwrap_or(volume)));
        }
    }
    rows.retain(|row| !row.hits_ms.is_empty());
    rows
}

const HEADER_W: f32 = 180.0;
const RULER_H: f32 = 24.0;
const ROW_H: f32 = 30.0;

/// Draws the timeline into the rest of `ui` and handles its scrolling and zoom: plain wheel
/// scrolls the rows, Shift+wheel pans time, Ctrl+wheel zooms time at the pointer (dawsu!'s DAW
/// preset, `.claude/skills/daw-ui-presets`). Returns the time a click on the lanes or the ruler
/// asks the playhead to move to.
pub fn show(ui: &mut egui::Ui, rows: &[Row], view: &mut View, playhead_ms: f64) -> Option<f64> {
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let lanes = Rect::from_min_max(Pos2::new(rect.left() + HEADER_W, rect.top() + RULER_H), rect.max);
    let seek = response
        .clicked()
        .then(|| response.interact_pointer_pos())
        .flatten()
        .filter(|p| p.x >= lanes.left())
        .map(|p| view.ms_of(p.x - lanes.left()).max(0.0));
    if response.hovered() {
        let (scroll, zoom, shift) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers.shift));
        if zoom != 1.0 {
            let x = ui.input(|i| i.pointer.hover_pos()).map_or(0.0, |p| p.x - lanes.left());
            view.zoom_at(x, 1.0 / f64::from(zoom));
        } else if shift || scroll.x != 0.0 {
            let dx = if shift { scroll.y + scroll.x } else { scroll.x };
            view.start_ms -= f64::from(dx) * view.ms_per_px;
        }
    }
    view.start_ms = view.start_ms.max(-1000.0);

    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 0.0, crate::theme::DARK.canvas);
    painter.rect_filled(Rect::from_min_max(rect.min, Pos2::new(lanes.left(), rect.bottom())), 0.0, visuals.panel_fill);

    // Seconds ruler: a tick every 1, 5 or 10 s, whichever keeps ticks at least 60 px apart.
    let step = [1000.0, 5000.0, 10000.0, 30000.0, 60000.0].into_iter().find(|s| s / view.ms_per_px >= 60.0).unwrap_or(60000.0);
    let mut t = (view.start_ms / step).floor() * step;
    while view.x_of(t) < lanes.width() {
        let x = lanes.left() + view.x_of(t);
        if x >= lanes.left() {
            painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.0, visuals.faint_bg_color));
            let secs = (t / 1000.0).round() as i64;
            painter.text(Pos2::new(x + 3.0, rect.top() + 4.0), Align2::LEFT_TOP, format!("{}:{:02}", secs / 60, secs % 60), FontId::monospace(11.0), visuals.weak_text_color());
        }
        t += step;
    }

    for (i, row) in rows.iter().enumerate() {
        let top = lanes.top() + i as f32 * ROW_H;
        if top > rect.bottom() {
            break;
        }
        let mid = top + ROW_H / 2.0;
        painter.line_segment([Pos2::new(rect.left(), top + ROW_H), Pos2::new(rect.right(), top + ROW_H)], Stroke::new(1.0, visuals.faint_bg_color));
        painter.text(Pos2::new(rect.left() + 10.0, mid), Align2::LEFT_CENTER, &row.name, FontId::proportional(13.0), visuals.text_color());
        for (&ms, &volume) in row.hits_ms.iter().zip(&row.volumes) {
            // Hit diamonds take their volume's colour; muted hits are grey (as the Tauri timeline draws them).
            let colour = volume.map_or(crate::theme::MUTED_HIT, crate::theme::volume_colour);
            let x = lanes.left() + view.x_of(ms);
            if x < lanes.left() - 6.0 || x > lanes.right() + 6.0 {
                continue;
            }
            let r = 6.0;
            painter.add(Shape::convex_polygon(
                vec![Pos2::new(x, mid - r), Pos2::new(x + r, mid), Pos2::new(x, mid + r), Pos2::new(x - r, mid)],
                colour,
                Stroke::NONE,
            ));
        }
    }

    let px = lanes.left() + view.x_of(playhead_ms);
    if (lanes.left()..=lanes.right()).contains(&px) {
        painter.line_segment([Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())], Stroke::new(1.5, crate::theme::DARK.text));
    }
    seek
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn a_time_and_its_x_round_trip_and_zoom_keeps_the_time_under_the_pointer() {
        let mut view = View { start_ms: 1000.0, ms_per_px: 4.0 };
        assert_eq!(view.x_of(1400.0), 100.0);
        assert_eq!(view.ms_of(100.0), 1400.0);
        view.zoom_at(100.0, 0.5);
        assert_eq!(view.ms_per_px, 2.0);
        assert_eq!(view.ms_of(100.0), 1400.0, "the time under the pointer stays put");
        view.zoom_at(0.0, 1e9);
        assert_eq!(view.ms_per_px, 200.0, "zoom is clamped");
    }

    #[test]
    fn rows_list_the_lanes_with_hits_and_their_times() {
        let scratch = Scratch::new("native-rows");
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        // A whistle object at 1000 ms (hitnormal + hitwhistle) and a plain one at 1500 ms.
        std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n").unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        assert!(rows(&app).is_empty(), "no map open: no rows");
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let rows = rows(&app);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["normal-hitnormal", "normal-hitwhistle"], "{rows:?}");
        assert_eq!(rows[0].hits_ms, [1000.0, 1500.0]);
        assert_eq!(rows[1].hits_ms, [1000.0]);
    }
}
