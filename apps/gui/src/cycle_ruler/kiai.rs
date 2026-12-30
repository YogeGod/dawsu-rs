//! The main editor shows the active difficulty's Kiai below the cycle strip and behind
//! the Objects overview. Neither the grid nor the hits take on the section colour.
use crate::grid::Mark;
use crate::overview_screen::rows::KIAI;
use crate::theme::Palette;
use crate::timeline::{Song, View};
use eframe::egui::{self, Color32, Painter, Rangef, Rect, Stroke, pos2};

const AMBER: Color32 = Color32::from_rgb(255, 190, 86);

/// Keep the section number and both original bounds even when the start is off-screen.
pub(super) fn at(ranges: &[(f64, f64)], ms: f64) -> Option<(usize, f64, f64)> {
    let i = ranges.partition_point(|&(_, end)| end <= ms);
    let &(start, end) = ranges.get(i)?;
    (start <= ms).then_some((i + 1, start, end))
}

/// Match the transport, with up to three extra digits for fractional timing points.
pub(crate) fn clock(ms: f64) -> String {
    let mut time = crate::transport::clock(ms);
    if let Some((_, fraction)) = ms.to_string().split_once('.') {
        time.extend(fraction.chars().take(3));
    }
    time
}

pub(crate) fn hover(ui: &egui::Ui, ruler: Rect, view: &View, ranges: &[(f64, f64)]) {
    let Some(pos) = ui.input(|i| i.pointer.hover_pos().filter(|_| !i.pointer.any_down())) else { return };
    if !ruler.contains(pos) || pos.y < ruler.top() + super::CYCLE_BAND_H || egui::Popup::is_any_open(ui.ctx()) {
        return;
    }
    let Some((number, start, end)) = at(ranges, view.ms_of(pos.x - ruler.left())) else { return };
    let anchor = pos2(pos.x, ruler.bottom());
    let id = ui.scope_id().with(("kiai", number));
    egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id, anchor).show(|ui| {
        ui.label(format!("Kiai {number}    {} – {}", clock(start), clock(end)));
        if end - start >= dawsu_application::presentation::MIN_CYCLE_MS {
            ui.weak("Right-click to loop this Kiai");
        }
    });
}

/// Returns only the columns occupied by names, so ticks can stop just below them.
pub(super) fn paint_ruler(painter: &Painter, ruler: Rect, view: &View, ranges: &[(f64, f64)], marks: &[Mark], p: &Palette) -> Vec<Rangef> {
    let mut labels = Vec::new();
    let first = ranges.partition_point(|&(_, end)| end <= view.start_ms);
    let until = view.ms_of(ruler.width());
    if ranges.get(first).is_none_or(|&(start, _)| start >= until) {
        return labels;
    }
    let ink = crate::schemes::readable_ink(p.ruler.blend(KIAI), &[AMBER, Color32::from_rgb(99, 50, 0), Color32::WHITE, Color32::BLACK]);
    let band = ruler.with_min_y(ruler.top() + super::CYCLE_BAND_H);
    let x = |ms| (band.left() + view.x_of(ms)).clamp(band.left(), band.right());
    // Both lists are sorted by time. Keep a number's right edge across adjacent intervals.
    let mut numbers = marks.iter().filter_map(|m| Some((ruler.left() + m.x, m.label?))).peekable();
    let mut reserved = ruler.left();
    for (i, &(start, end)) in ranges.iter().enumerate().skip(first).take_while(|(_, r)| r.0 < until) {
        let rect = Rect::from_x_y_ranges(x(start)..=x(end), band.y_range());
        painter.rect_filled(rect, 0., KIAI);
        painter.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1., ink));
        if rect.width() < 36. {
            continue;
        }
        let label = painter.layout_no_wrap(format!("Kiai {}", i + 1), crate::theme::semibold(11.), ink);
        let mut left = (rect.left() + 5.).max(reserved);
        while let Some(&(line, number)) = numbers.peek() {
            if left + label.size().x + 4. > rect.right() || line >= left + label.size().x + 4. {
                break;
            }
            reserved = line + 12. + (number.to_string().len() * 8) as f32;
            left = left.max(reserved);
            numbers.next();
        }
        if left + label.size().x + 4. <= rect.right() {
            labels.push(Rangef::new(left - 2., left + label.size().x + 2.));
            painter.galley(pos2(left, rect.top() + 1.), label, ink);
        }
    }
    labels
}

pub(crate) fn paint_overview(painter: &Painter, band: Rect, song: &Song) {
    let x = |ms: f64| band.left() + (ms / song.duration_ms) as f32 * band.width();
    for &(start, end) in &song.kiai {
        let rect = Rect::from_x_y_ranges(x(start)..=x(end), band.y_range());
        painter.rect_filled(rect, 0., KIAI);
        painter.hline(rect.x_range(), band.top() + 2.5, Stroke::new(1., AMBER));
    }
}
