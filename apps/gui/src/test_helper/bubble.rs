//! The mascot's pink speech bubble: one line from `quips.rs` beside the mascot, with a small tail
//! pointing at it. It stays about 4 s (longer for a long line), fades out, and a click puts it away.
//! Only one at a time: a new line replaces it.
//! It sits left or right of the mascot inside the mascot's height, so it never covers the panel
//! (above or below the mascot), and flips side near a window edge. It asks for frames only while
//! it is shown: one wake at the start of the fade, then 30 per second until it is gone.

use super::mascot;
use super::quips::Event;
use eframe::egui::{self, Color32, Order, Pos2, Rect, Vec2, pos2, vec2};
use std::time::Duration;

/// Shortest time on screen, in seconds.
pub(crate) const BASE_SECS: f64 = 4.0;
/// Longest time on screen, in seconds.
const MAX_SECS: f64 = 6.5;
/// Lines longer than this many characters stay a little longer.
const SHORT_CHARS: usize = 50;
/// Extra time per character past [`SHORT_CHARS`].
const SECS_PER_CHAR: f64 = 0.05;
/// The fade at the end.
pub(crate) const FADE_SECS: f64 = 0.5;
/// Redraw rate during the fade.
const FADE_FRAME_SECS: f64 = 1.0 / 30.0;
/// The widest bubble, in points.
pub(crate) const MAX_WIDTH: f32 = 230.0;
const PADDING: Vec2 = vec2(10.0, 7.0);
/// Space between the bubble and the mascot; the tail spans it.
const GAP: f32 = 12.0;
const ROUNDING: f32 = 9.0;
const FONT_SIZE: f32 = 13.0;
/// Soft pink fill, the mascot's pink border, and dark text (contrast checked in the tests).
pub(crate) const FILL: Color32 = Color32::from_rgb(255, 226, 239);
pub(crate) const BORDER: Color32 = mascot::PINK;
pub(crate) const TEXT: Color32 = Color32::from_rgb(58, 14, 38);

pub(crate) fn area_id() -> egui::Id {
    egui::Id::unique("dawsu-test-helper-bubble")
}

/// The line on screen and since when (egui time).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bubble {
    pub(crate) event: Event,
    pub(crate) text: &'static str,
    from: f64,
    secs: f64,
}

impl Bubble {
    pub(crate) fn new(event: Event, text: &'static str, now: f64) -> Bubble {
        let extra = text.chars().count().saturating_sub(SHORT_CHARS) as f64 * SECS_PER_CHAR;
        Bubble { event, text, from: now, secs: (BASE_SECS + extra).min(MAX_SECS) }
    }

    /// How long it stays on screen, fade included.
    #[cfg(test)]
    pub(crate) fn secs(&self) -> f64 {
        self.secs
    }

    pub(crate) fn shown(&self, now: f64) -> bool {
        (0.0..self.secs).contains(&(now - self.from))
    }

    /// 1 until the fade starts, then down to 0.
    pub(crate) fn alpha(&self, now: f64) -> f32 {
        if !self.shown(now) {
            return 0.0;
        }
        (((self.from + self.secs - now) / FADE_SECS).min(1.0)) as f32
    }

    /// When the bubble needs the next frame: at the start of the fade, then at 30 per second;
    /// `None` once it is gone.
    pub(crate) fn wake(&self, now: f64) -> Option<Duration> {
        if !self.shown(now) {
            return None;
        }
        let fade_at = self.from + self.secs - FADE_SECS;
        Some(Duration::from_secs_f64(if now < fade_at { fade_at - now } else { FADE_FRAME_SECS }))
    }
}

/// Where a bubble of `size` goes next to `mascot` inside `screen`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placement {
    pub(crate) rect: Rect,
    /// Where the tail points (the mascot's side, near its face).
    pub(crate) tip: Pos2,
    /// True when the bubble is left of the mascot.
    pub(crate) left: bool,
}

pub(crate) fn place(mascot: Rect, size: Vec2, screen: Rect) -> Placement {
    let need = size.x + GAP;
    let room_left = mascot.left() - screen.left();
    let room_right = screen.right() - mascot.right();
    // Left first (the mascot starts in the bottom-right corner); right when only it has room.
    let left = room_left >= need || room_left >= room_right;
    let x = if left { mascot.left() - GAP - size.x } else { mascot.right() + GAP };
    let face_y = mascot.top() + mascot.height() * 0.4;
    let y = face_y - size.y / 2.0;
    let max = (screen.max - size).max(screen.min);
    let rect = Rect::from_min_size(pos2(x, y).clamp(screen.min, max), size);
    let tip = pos2(if left { mascot.left() + 4.0 } else { mascot.right() - 4.0 }, face_y);
    Placement { rect, tip, left }
}

/// Draws `bubble` next to `mascot`. Returns true when the owner clicked it away.
pub(crate) fn show(ctx: &egui::Context, bubble: &Bubble, mascot: Rect, now: f64, crop: Option<Rect>) -> bool {
    let alpha = bubble.alpha(now);
    let galley =
        ctx.fonts_mut(|f| f.layout(bubble.text.to_owned(), egui::FontId::proportional(FONT_SIZE), TEXT.gamma_multiply(alpha), MAX_WIDTH - 2.0 * PADDING.x));
    let size = galley.size() + 2.0 * PADDING;
    let spot = place(mascot, size, ctx.content_rect());
    // Include the tail, outline and pixel rounding. The mascot alone may fit beside the crop.
    if crop.is_some_and(|r| r.intersects(spot.rect.union(mascot).expand(3.0))) {
        return false;
    }
    let mut clicked = false;
    egui::Area::new(area_id()).order(Order::Tooltip).fixed_pos(spot.rect.min).show(ctx, |ui| {
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, bubble.text));
        clicked = response.clicked();
        // The tail reaches outside the area, toward the mascot.
        let painter = ui.painter().clone().with_clip_rect(ctx.content_rect());
        let (fill, border) = (FILL.gamma_multiply(alpha), BORDER.gamma_multiply(alpha));
        let stroke = egui::Stroke::new(1.5, border);
        painter.rect(rect, ROUNDING, fill, stroke, egui::StrokeKind::Inside);
        let edge = if spot.left { rect.right() - 1.0 } else { rect.left() + 1.0 };
        let base_y = spot.tip.y.clamp(rect.top() + ROUNDING + 6.0, (rect.bottom() - ROUNDING - 6.0).max(rect.top() + ROUNDING + 6.0));
        let tail = vec![pos2(edge, base_y - 6.0), pos2(spot.tip.x, spot.tip.y), pos2(edge, base_y + 6.0)];
        painter.add(egui::Shape::convex_polygon(tail.clone(), fill, egui::Stroke::NONE));
        painter.line_segment([tail[0], tail[1]], stroke);
        painter.line_segment([tail[1], tail[2]], stroke);
        painter.galley(rect.min + PADDING, galley, TEXT);
    });
    clicked
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/test_helper/bubble.rs"]
mod tests;
