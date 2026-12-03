//! FIX-08: bookmark pins on the ruler and faint guide lines behind the hits. Bookmarks are kept
//! sorted by time, so only the visible ones are found with `partition_point`.

use dawsu_editor::transport::Bookmark;
use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

/// Half-width of a pin's flag, and how near a click must land to pick it, in px.
const PIN_HALF_W: f32 = 5.0;

/// The bookmarks whose pin shows between `min_ms` and `max_ms`.
pub fn visible(marks: &[Bookmark], min_ms: f64, max_ms: f64) -> &[Bookmark] {
    let lo = marks.partition_point(|m| m.time.ms() < min_ms);
    let hi = marks.partition_point(|m| m.time.ms() <= max_ms);
    &marks[lo..hi.max(lo)]
}

/// The exact time of the pin under `x` (screen px), if any: the nearest within the flag's width.
pub fn pin_at(marks: &[Bookmark], x: f32, x_of: impl Fn(f64) -> f32) -> Option<f64> {
    marks
        .iter()
        .map(|m| (m.time.ms(), (x_of(m.time.ms()) - x).abs()))
        .filter(|(_, d)| *d <= PIN_HALF_W + 1.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(ms, _)| ms)
}

/// Faint vertical guides across `lanes`, painted before the hits so they sit behind them.
pub fn paint_guides(painter: &Painter, lanes: Rect, marks: &[Bookmark], x_of: impl Fn(f64) -> f32, colour: Color32) {
    let stroke = Stroke::new(1.0, colour.gamma_multiply(0.25));
    for m in marks {
        painter.vline(x_of(m.time.ms()).round() + 0.5, lanes.y_range(), stroke);
    }
}

/// A small downward flag per bookmark at the bottom of `ruler`, its tip on the bookmark's time.
pub fn paint_pins(painter: &Painter, ruler: Rect, marks: &[Bookmark], x_of: impl Fn(f64) -> f32, colour: Color32) {
    for m in marks {
        let x = x_of(m.time.ms()).round() + 0.5;
        let (top, tip) = (ruler.bottom() - 14.0, ruler.bottom() - 1.0);
        let flag = vec![
            Pos2::new(x - PIN_HALF_W, top),
            Pos2::new(x + PIN_HALF_W, top),
            Pos2::new(x + PIN_HALF_W, tip - PIN_HALF_W),
            Pos2::new(x, tip),
            Pos2::new(x - PIN_HALF_W, tip - PIN_HALF_W),
        ];
        painter.add(Shape::convex_polygon(flag, colour, Stroke::NONE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::SongTime;

    fn marks(ms: &[f64]) -> Vec<Bookmark> {
        ms.iter().map(|&t| Bookmark { time: SongTime::from_ms(t), label: None }).collect()
    }

    #[test]
    fn visible_culls_to_the_window() {
        let all = marks(&[100.0, 500.0, 900.0, 1500.0]);
        let shown: Vec<f64> = visible(&all, 400.0, 1000.0).iter().map(|m| m.time.ms()).collect();
        assert_eq!(shown, [500.0, 900.0]);
        assert!(visible(&all, 2000.0, 3000.0).is_empty());
        assert!(visible(&[], 0.0, 1000.0).is_empty());
    }

    #[test]
    fn pin_at_picks_the_nearest_pin_within_its_flag() {
        let all = marks(&[1000.0, 1040.0]);
        let x_of = |ms: f64| (ms / 5.0) as f32; // 5 ms/px: pins at 200 px and 208 px.
        assert_eq!(pin_at(&all, 203.0, x_of), Some(1000.0));
        assert_eq!(pin_at(&all, 206.0, x_of), Some(1040.0));
        assert_eq!(pin_at(&all, 220.0, x_of), None);
    }
}
