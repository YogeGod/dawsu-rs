//! The Overview ruler (P3-02b SCR-1b): bar numbers from `grid::marks` over the anchor's tempo
//! sections (Bar marks only, labels at least 48 px apart), kiai bands in the Song row's kiai
//! colour, bookmark dividers, and the playhead. Click or drag seeks (never the cycle region);
//! middle-drag scrolls; hover shows bar:beat.

use super::view::{self, Mapping, View};
use super::{Ask, HEADER_W};
use dawsu_application::Application;
use dawsu_application::mapset_overview::sections::SectionKind;
use eframe::egui::{self, Rect, Sense, pos2, vec2};

pub(crate) const RULER_H: f32 = 24.0;
/// The ruler's screen-reader name (not under "Overview: ", which names the rows).
pub(crate) const LABEL: &str = "Overview ruler";

/// The anchor's tempo sections `(start, beat ms, beats per bar)`.
pub(crate) fn sections(app: &Application) -> Vec<(f64, f64, u32)> {
    app.document().map_or_else(Vec::new, |d| d.composer.tempo.sections().iter().map(|s| (s.start.ms(), s.beat_length_ms, s.beats_per_bar)).collect())
}

/// The bar ticks and the thinned labels `(x from the lane's left, bar)` for the visible window.
pub(crate) fn marks(sections: &[(f64, f64, u32)], m: &Mapping) -> (Vec<f32>, Vec<(f32, i64)>) {
    if !m.valid() {
        return (Vec::new(), Vec::new());
    }
    let spec = crate::grid::Spec { sections: sections.to_vec(), ..Default::default() };
    let (start, end) = m.window();
    let bars: Vec<_> = crate::grid::marks(&spec, start, end, 1.0 / m.ms_per_px(), true).into_iter().filter(|mark| mark.kind == crate::grid::Kind::Bar).collect();
    let labels = view::thin_labels(bars.iter().filter_map(|mark| mark.label.map(|bar| (mark.x, bar))));
    (bars.iter().map(|mark| mark.x).collect(), labels)
}

/// Draws the ruler row and returns a seek.
pub(crate) fn show(ui: &mut egui::Ui, app: &Application, view: &mut View, duration: f64, now: f64) -> Option<Ask> {
    let p = crate::theme::palette();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), RULER_H), Sense::CLICK | Sense::DRAG);
    // Not focusable (like the rows): Tab never lands on the ruler, which has no keyboard action.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, LABEL));
    let lane = Rect::from_min_max(pos2(rect.left() + HEADER_W, rect.top()), rect.max);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.ruler);
    painter.text(pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, "Bars", egui::FontId::proportional(11.0), p.muted);
    let m = view.mapping(lane.left(), lane.width(), duration);
    if !m.valid() {
        return None;
    }
    let lane_painter = painter.with_clip_rect(lane.intersect(painter.clip_rect()));
    // Kiai bands (the Song texture's kiai colour) and bookmark dividers.
    let mut dividers = Vec::new();
    let bookmarks: Vec<f64> = app.document().map_or_else(Vec::new, |d| d.bookmarks().iter().map(|b| b.time.ms()).collect());
    for section in app.overview_sections() {
        if section.kind == SectionKind::Kiai {
            let band = Rect::from_min_max(pos2(m.x_of(section.start), rect.top()), pos2(m.x_of(section.end), rect.bottom()));
            lane_painter.rect_filled(band, 0.0, super::rows::KIAI);
        }
        // Every section that starts on a real bookmark gets its divider, a kiai one too.
        let Some(n) = bookmarks.iter().position(|b| (b.clamp(0.0, duration) - section.start).abs() < 0.5) else { continue };
        let x = m.x_of(section.start);
        dividers.push((x, n + 1));
    }
    // Dividers above the kiai bands, so a band never covers a bookmark that starts or sits in it.
    for (x, n) in dividers {
        lane_painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], egui::Stroke::new(1.0, p.accent));
        lane_painter.text(pos2(x + 3.0, rect.top() + 2.0), egui::Align2::LEFT_TOP, format!("Bookmark {n}"), egui::FontId::proportional(9.0), p.accent);
    }
    let tempo = sections(app);
    let (ticks, labels) = marks(&tempo, &m);
    for x in ticks {
        let x = lane.left() + x;
        lane_painter.line_segment([pos2(x, rect.bottom() - 8.0), pos2(x, rect.bottom())], egui::Stroke::new(1.0, p.ruler_bar));
    }
    for (x, bar) in labels {
        lane_painter.text(pos2(lane.left() + x + 3.0, rect.bottom() - 2.0), egui::Align2::LEFT_BOTTOM, bar.to_string(), egui::FontId::proportional(11.0), p.secondary);
    }
    let playhead = app.visual_position_ms();
    if m.shows(playhead) {
        let x = m.x_of(playhead);
        lane_painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], egui::Stroke::new(1.0, p.playhead));
    }
    painter.line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0, p.border));
    // Middle-drag scrolls the view.
    if response.dragged_by(egui::PointerButton::Middle) {
        view.scroll_by(-response.drag_delta().x, lane.width(), now);
    }
    if let Some(at) = response.hover_pos().filter(|at| lane.contains(*at))
        && let Some((bar, beat)) = view::bar_beat(&tempo, m.ms_at(at.x))
    {
        response.show_tooltip_text(format!("{bar}:{beat}"));
    }
    // Click or drag seeks the playhead only.
    if (response.clicked_by(egui::PointerButton::Primary) || response.dragged_by(egui::PointerButton::Primary))
        && let Some(at) = response.interact_pointer_pos().filter(|at| at.x >= lane.left())
    {
        return Some(Ask::Seek(m.ms_at(at.x)));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Several red lines (one 7/4, fast tempi) at every zoom and scroll: labels never come closer
    /// than 48 px and stay in bar order.
    #[test]
    fn labels_keep_48_px_at_every_zoom() {
        let sections = [(0.0, 300.0, 4), (5000.0, 250.0, 7), (5100.0, 600.0, 3), (60_000.0, 200.0, 4)];
        for tenth in 10..=80 {
            let zoom = tenth as f32 / 10.0;
            for step in 0..=10 {
                let view = View { zoom, scroll: f64::from(step) / 10.0 * (1.0 - 1.0 / f64::from(zoom)), user_at: None };
                let (ticks, labels) = marks(&sections, &view.mapping(0.0, 1024.0, 120_000.0));
                assert!(!ticks.is_empty(), "zoom {zoom}");
                assert!(labels.windows(2).all(|w| w[1].0 - w[0].0 >= view::LABEL_GAP && w[1].1 > w[0].1), "zoom {zoom} step {step}: {labels:?}");
            }
        }
    }
}
