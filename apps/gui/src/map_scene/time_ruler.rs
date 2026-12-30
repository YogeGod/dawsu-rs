//! The ruler of a song in the list: minutes and seconds, with the kiai parts behind them. (The
//! Overview has the editor's own ruler with bar numbers.)

use crate::overview_screen::view::Mapping;
use crate::theme::{self, Palette};
use eframe::egui::{Painter, Rect, Stroke, pos2};

/// The time between two labels and between two ticks, in seconds: the first one with room.
const STEPS: [(f64, f64); 9] = [(1.0, 0.5), (2.0, 1.0), (5.0, 1.0), (10.0, 5.0), (15.0, 5.0), (30.0, 10.0), (60.0, 10.0), (120.0, 30.0), (300.0, 60.0)];
/// The room one label takes.
const LABEL_W: f64 = 62.0;

fn step_for(px_per_s: f64) -> (f64, f64) {
    STEPS.into_iter().find(|(label, _)| label * px_per_s >= LABEL_W).unwrap_or(STEPS[STEPS.len() - 1])
}

/// Each tick in `start..=end` (seconds), and whether it has a label.
fn ticks(start: f64, end: f64, (label, tick): (f64, f64)) -> impl Iterator<Item = (f64, bool)> {
    let (first, last) = ((start / tick).ceil().max(0.0) as u64, (end / tick).floor().max(0.0) as u64);
    let each = (label / tick).round().max(1.0) as u64;
    (first..=last).map(move |n| (n as f64 * tick, n.is_multiple_of(each)))
}

pub(crate) fn paint(painter: &Painter, rect: Rect, m: &Mapping, kiai: &[(f64, f64)], p: &Palette) {
    painter.rect_filled(rect, 0.0, p.ruler);
    if !m.valid() {
        return;
    }
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    for &(from, to) in kiai {
        let part = Rect::from_min_max(pos2(m.x_of(from), rect.top()), pos2(m.x_of(to), rect.bottom()));
        painter.rect_filled(part, 0.0, crate::overview_screen::rows::KIAI);
    }
    let (start, end) = m.window();
    let px_per_s = 1000.0 / m.ms_per_px();
    let step = step_for(px_per_s);
    let every_tick = step.1 * px_per_s >= 5.0;
    for (s, label) in ticks(start / 1000.0, end / 1000.0, step).filter(|(_, label)| *label || every_tick) {
        let x = m.x_of(s * 1000.0).round() + 0.5;
        let h = if label { 11.0 } else { 5.0 };
        painter.vline(x, rect.bottom() - h..=rect.bottom(), Stroke::new(1.0, if label { p.secondary } else { p.muted.gamma_multiply(0.5) }));
        if label && x + 36.0 < rect.right() {
            let text = super::paint::minutes(s * 1000.0 + 0.5);
            painter.text(pos2(x + 4.0, rect.center().y - 2.0), eframe::egui::Align2::LEFT_CENTER, text, theme::semibold(12.0), p.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_never_crowd() {
        for px_per_s in [0.5, 1.0, 5.0, 20.0, 100.0] {
            let (label, tick) = step_for(px_per_s);
            assert!(label * px_per_s >= LABEL_W || label == 300.0, "{px_per_s}: {label}");
            assert!((label / tick).fract() == 0.0, "every label is on a tick");
        }
    }

    #[test]
    fn ticks_stand_on_whole_steps() {
        assert_eq!(ticks(0.0, 16.0, (15.0, 5.0)).collect::<Vec<_>>(), [(0.0, true), (5.0, false), (10.0, false), (15.0, true)]);
        assert_eq!(ticks(12.0, 31.0, (15.0, 5.0)).collect::<Vec<_>>(), [(15.0, true), (20.0, false), (25.0, false), (30.0, true)]);
        assert_eq!(ticks(-3.0, 1.0, (1.0, 0.5)).count(), 3, "nothing before the song");
    }
}
