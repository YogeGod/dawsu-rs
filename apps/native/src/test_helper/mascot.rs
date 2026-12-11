//! The helper's mascot (owner decision: a small round musical-note creature in the accent
//! colour, drawn by the app, no picture file). It is still unless the panel is open (it blinks)
//! or a reply just arrived (a 1 s bounce), so a closed helper never asks for a repaint.

use crate::theme::Palette;
use eframe::egui::{self, Color32, Pos2, Stroke, epaint::CubicBezierShape, pos2, vec2};
use std::time::Duration;

/// Side of the mascot's square, in points.
pub(crate) const SIZE: f32 = 44.0;
/// How long the mascot bounces after a reply.
pub(crate) const BOUNCE_SECS: f64 = 1.0;
/// While the panel is open the mascot blinks every `BLINK_EVERY` s, eyes shut for `BLINK_SHUT` s.
const BLINK_EVERY: f64 = 4.0;
const BLINK_SHUT: f64 = 0.15;

/// How the mascot looks at time `now` (egui input time, seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pose {
    /// Upward offset in points.
    pub(crate) lift: f32,
    pub(crate) eyes_shut: bool,
}

/// `bounce_from`: when the last reply arrived. `open`: the panel is open.
pub(crate) fn pose(now: f64, open: bool, bounce_from: Option<f64>) -> Pose {
    let lift = match bounce_from.map(|t| now - t) {
        Some(t) if (0.0..BOUNCE_SECS).contains(&t) => ((t * std::f64::consts::TAU * 2.0).sin().abs() * 6.0 * (1.0 - t / BOUNCE_SECS)) as f32,
        _ => 0.0,
    };
    Pose { lift, eyes_shut: open && now.rem_euclid(BLINK_EVERY) >= BLINK_EVERY - BLINK_SHUT }
}

/// When the mascot needs the next frame: every frame while it bounces, at the next blink edge
/// while the panel is open, never otherwise (the app can idle).
pub(crate) fn next_repaint(now: f64, open: bool, bounce_from: Option<f64>) -> Option<Duration> {
    if bounce_from.is_some_and(|t| (0.0..BOUNCE_SECS).contains(&(now - t))) {
        return Some(Duration::ZERO);
    }
    if !open {
        return None;
    }
    let phase = now.rem_euclid(BLINK_EVERY);
    let edge = if phase < BLINK_EVERY - BLINK_SHUT { BLINK_EVERY - BLINK_SHUT } else { BLINK_EVERY };
    Some(Duration::from_secs_f64((edge - phase).max(0.001)))
}

/// Paints the mascot into the square `rect`.
pub(crate) fn paint(painter: &egui::Painter, rect: egui::Rect, palette: &Palette, pose: Pose) {
    let rect = rect.translate(vec2(0.0, -pose.lift));
    let s = rect.width() / SIZE;
    let at = |x: f32, y: f32| -> Pos2 { rect.min + vec2(x * s, y * s) };
    let body = palette.accent;
    let ink = palette.accent_ink;
    // Soft shadow on the ground, so the bounce reads as a jump.
    painter.add(egui::Shape::ellipse_filled(at(18.0, 41.0), vec2(11.0 * s, 2.5 * s), Color32::from_black_alpha(70)));
    // Stem and flag of an eighth note.
    painter.line_segment([at(28.5, 31.0), at(28.5, 5.0)], Stroke::new(3.0 * s, body));
    painter.add(CubicBezierShape::from_points_stroke(
        [at(28.5, 5.0), at(36.0, 9.0), at(41.0, 14.0), at(36.0, 22.0)],
        false,
        Color32::TRANSPARENT,
        Stroke::new(3.0 * s, body),
    ));
    // The round note head is the creature's face.
    let head = at(18.0, 30.0);
    painter.circle_filled(head, 12.0 * s, body);
    let (left, right) = (at(13.5, 28.0), at(22.5, 28.0));
    if pose.eyes_shut {
        for eye in [left, right] {
            painter.line_segment([eye - vec2(2.0 * s, 0.0), eye + vec2(2.0 * s, 0.0)], Stroke::new(1.5 * s, ink));
        }
    } else {
        for eye in [left, right] {
            painter.circle_filled(eye, 2.0 * s, ink);
        }
    }
    let smile: Vec<Pos2> =
        (0..=6).map(|i| (i as f32 / 6.0) * std::f32::consts::PI).map(|a| pos2(head.x - a.cos() * 4.0 * s, head.y + 3.0 * s + a.sin() * 2.5 * s)).collect();
    painter.add(egui::Shape::line(smile, Stroke::new(1.5 * s, ink)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_mascot_with_no_recent_reply_never_asks_for_a_frame() {
        for now in [0.0, 1.0, 3.9, 100.0] {
            assert_eq!(next_repaint(now, false, None), None);
            assert_eq!(next_repaint(now, false, Some(now - 5.0)), None, "an old reply does not keep it moving");
            assert_eq!(pose(now, false, None), Pose { lift: 0.0, eyes_shut: false }, "still: no bounce, no blink");
        }
    }

    #[test]
    fn a_reply_bounces_the_mascot_for_one_second_then_it_stops() {
        assert_eq!(next_repaint(10.2, false, Some(10.0)), Some(Duration::ZERO));
        assert!(pose(10.1, false, Some(10.0)).lift > 0.0);
        assert_eq!(next_repaint(11.01, false, Some(10.0)), None);
        assert_eq!(pose(11.01, false, Some(10.0)).lift, 0.0);
    }

    #[test]
    fn an_open_panel_blinks_and_waits_for_the_next_blink_edge() {
        assert!(!pose(1.0, true, None).eyes_shut);
        assert!(pose(3.9, true, None).eyes_shut);
        let wait = next_repaint(1.0, true, None).unwrap();
        assert!((wait.as_secs_f64() - 2.85).abs() < 1e-6, "{wait:?}");
        let wait = next_repaint(3.9, true, None).unwrap();
        assert!((wait.as_secs_f64() - 0.1).abs() < 1e-6, "{wait:?}");
    }
}
