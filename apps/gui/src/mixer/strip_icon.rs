//! The small icon in a mixer strip's foot: the song's waveform, the hitsound bus's rings, or the
//! lane's own icon.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

/// Which icon a strip shows.
#[derive(Clone, Copy)]
pub(super) enum StripIcon {
    Song,
    Hitsounds,
    Lane(crate::lanes::LaneIcon),
}

pub(super) fn draw_strip_icon(painter: &egui::Painter, rect: Rect, kind: StripIcon, colour: Color32) {
    let ink = Stroke::new(1.3, colour);
    let s = rect.width() / 16.0;
    let p = |x: f32, y: f32| Pos2::new(rect.left() + x * s, rect.top() + y * s);
    match kind {
        StripIcon::Song => {
            for (x, y0, y1) in [(2.0, 7.0, 9.0), (4.5, 5.5, 10.5), (7.0, 3.0, 13.0), (9.5, 5.0, 11.0), (12.0, 6.5, 9.5), (14.0, 7.5, 8.5)] {
                painter.line_segment([p(x, y0), p(x, y1)], ink);
            }
        }
        StripIcon::Hitsounds => {
            painter.circle_stroke(rect.center(), 4.5 * s, ink);
            painter.circle_stroke(rect.center(), 1.8 * s, ink);
        }
        StripIcon::Lane(kind) => crate::timeline::draw_lane_icon(painter, rect, kind, colour),
    }
}
