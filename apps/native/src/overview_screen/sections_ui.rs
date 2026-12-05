//! Song sections on the Overview (P3-04 S5, OD3-A): bookmarks and kiai cut the song into
//! sections, drawn as a thin strip under the ruler. A click puts the section start 10 % in from
//! the left (the zoom stays, the playhead stays); a double-click sets the Cycle region to the
//! section. The strip only shows when sections exist, so without markers the screen is unchanged.
//! Viewing only: no click here edits a map or places hits.

use super::view::{Mapping, View};
use super::{Ask, HEADER_W};
use dawsu_application::mapset_overview::sections::Section;
use dawsu_application::{Application, ViewStateToken};
use eframe::egui::{self, Rect, Sense, pos2, vec2};

/// The strip's height.
pub(crate) const STRIP_H: f32 = 16.0;
/// The strip's screen-reader name.
pub(crate) const LABEL: &str = "Overview sections";
/// Bands narrower than this are not filled (plan § 3.4).
const MIN_FILL_PX: f32 = 2.0;
/// Where a clicked section's start lands, as a fraction of the visible width.
pub(crate) const LEAD: f64 = 0.1;
/// Sets the cycle to the section under the playhead (the editor's Cycle key).
pub(crate) const CYCLE_KEY: egui::Key = egui::Key::L;
/// The strip's hover text.
pub(crate) const TOOLTIP: &str = "Click to show this section · Double-click to cycle it · L cycles the section under the playhead";

/// The open document's sections, read again only when the view state changes (no per-frame scan).
#[derive(Debug, Default)]
pub(crate) struct Cache {
    token: Option<ViewStateToken>,
    sections: Vec<Section>,
    /// The section the last single click picked: a double-click cycles it, because that click's
    /// scroll may have moved another section under the pointer.
    clicked: Option<Section>,
}

impl Cache {
    pub(crate) fn get(&mut self, app: &Application) -> &[Section] {
        let token = app.view_state_token();
        if self.token != Some(token) {
            self.token = Some(token);
            self.sections = app.overview_sections();
            self.clicked = None;
        }
        &self.sections
    }
}

/// The section that holds `ms` (by time, so a section narrower than a pixel is still found).
/// The song's end belongs to the last section.
pub(crate) fn section_at(sections: &[Section], ms: f64) -> Option<usize> {
    if !ms.is_finite() {
        return None;
    }
    let after = sections.partition_point(|s| s.start <= ms);
    let i = after.checked_sub(1)?;
    let last = i + 1 == sections.len();
    (ms < sections[i].end || (last && ms <= sections[i].end)).then_some(i)
}

/// The cycle ask for the section under the playhead (`L` on the Overview); `None` without one.
pub(crate) fn cycle_ask(app: &Application, cache: &mut Cache) -> Option<Ask> {
    let sections = cache.get(app);
    let s = section_at(sections, app.visual_position_ms()).map(|i| sections[i])?;
    Some(Ask::SectionCycle { start: s.start, end: s.end })
}

/// Scrolls `view` so `start` sits `LEAD` in from the left, keeping the zoom. Counts as a manual
/// scroll, so the Overview's follow waits before it moves the view again.
pub(crate) fn align(view: &mut View, start: f64, duration: f64, now: f64) {
    if !(duration > 0.0 && duration.is_finite() && start.is_finite()) {
        return;
    }
    let span = view.span();
    view.scroll = (start / duration - span * LEAD).clamp(0.0, (1.0 - span).max(0.0));
    view.user_at = Some(now);
}

/// The strip: returns its ask and the hovered section's x range, for the faint band over the rows.
pub(crate) fn strip(ui: &mut egui::Ui, app: &Application, view: &View, cache: &mut Cache, duration: f64) -> (Option<Ask>, Option<(f32, f32)>) {
    cache.get(app);
    let sections = &cache.sections;
    if sections.is_empty() {
        return (None, None);
    }
    let p = crate::theme::palette();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), STRIP_H), Sense::CLICK);
    // Not focusable (like the rows): the screen keeps Up/Down/Enter.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, LABEL));
    let lane = Rect::from_min_max(pos2(rect.left() + HEADER_W, rect.top()), rect.max);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.canvas);
    painter.text(pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, "Sections", egui::FontId::proportional(10.0), p.muted);
    let m = view.mapping(lane.left(), lane.width(), duration);
    if !m.valid() {
        return (None, None);
    }
    let lane_painter = painter.with_clip_rect(lane.intersect(painter.clip_rect()));
    let cycle = app.cycle_enabled().then(|| (app.locator_left(), app.locator_right()));
    let hovered = response.hover_pos().filter(|at| lane.contains(*at)).and_then(|at| section_at(sections, m.ms_at(at.x)));
    let mut band = None;
    for (i, s) in sections.iter().enumerate() {
        let (left, right) = (m.x_of(s.start), m.x_of(s.end));
        let r = Rect::from_min_max(pos2(left, rect.top() + 2.0), pos2(right, rect.bottom() - 2.0));
        let wide = right - left >= MIN_FILL_PX;
        if wide {
            lane_painter.line_segment([pos2(left, rect.top()), pos2(left, rect.bottom())], egui::Stroke::new(1.0, p.border));
        }
        if hovered == Some(i) {
            band = Some((left, right));
            if wide {
                lane_painter.rect_filled(r, 2.0, p.text.gamma_multiply(0.18));
            }
        }
        if cycle.is_some_and(|(a, b)| (a - s.start).abs() < 0.5 && (b - s.end).abs() < 0.5) {
            lane_painter.rect_stroke(r, 2.0, egui::Stroke::new(1.5, p.cycle), egui::StrokeKind::Inside);
        }
    }
    let response = response.on_hover_text(TOOLTIP);
    let at = response.interact_pointer_pos().filter(|at| lane.contains(*at)).and_then(|at| section_at(sections, m.ms_at(at.x))).map(|i| sections[i]);
    let ask = match at {
        // egui also reports the second click of a double-click as a click: the cycle wins then.
        Some(s) if response.double_clicked() => {
            let s = cache.clicked.take().unwrap_or(s);
            Some(Ask::SectionCycle { start: s.start, end: s.end })
        }
        Some(s) if response.clicked() => {
            cache.clicked = Some(s);
            Some(Ask::SectionScroll { start: s.start, duration })
        }
        _ => None,
    };
    (ask, band)
}

/// The fainter band over the difficulty rows under the hovered section.
pub(crate) fn paint_row_band(ui: &egui::Ui, band: (f32, f32), top: f32, m: &Mapping) {
    let (left, right) = band;
    if right - left < MIN_FILL_PX || !m.valid() {
        return;
    }
    let area = Rect::from_min_max(pos2(left.max(m.left), top), pos2(right.min(m.left + m.width), ui.max_rect().bottom()));
    ui.painter().rect_filled(area, 0.0, crate::theme::palette().text.gamma_multiply(0.06));
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::mapset_overview::sections::SectionKind;

    fn s(start: f64, end: f64) -> Section {
        Section { start, end, kind: SectionKind::Bookmark }
    }

    #[test]
    fn section_hit_test_finds_section_by_time_even_when_sub_pixel() {
        // A 10 ms section in a 10-minute song: far under one pixel on a 1000 px lane.
        let sections = [s(0.0, 300_000.0), s(300_000.0, 300_010.0), s(300_010.0, 600_000.0)];
        let view = View::default();
        let m = view.mapping(0.0, 1000.0, 600_000.0);
        assert!(m.x_of(300_010.0) - m.x_of(300_000.0) < 1.0, "the middle section is sub-pixel");
        assert_eq!(section_at(&sections, 300_005.0), Some(1));
        assert_eq!(section_at(&sections, 300_000.0), Some(1), "a start belongs to its own section");
        assert_eq!(section_at(&sections, 300_010.0), Some(2), "an end belongs to the next section");
        assert_eq!(section_at(&sections, 0.0), Some(0));
        assert_eq!(section_at(&sections, 600_000.0), Some(2), "the song's end is in the last section");
        assert_eq!(section_at(&sections, -1.0), None);
        assert_eq!(section_at(&sections, 600_001.0), None);
        assert_eq!(section_at(&sections, f64::NAN), None);
        assert_eq!(section_at(&[], 5.0), None);
    }

    #[test]
    fn align_puts_the_start_a_tenth_in_and_keeps_the_zoom() {
        let mut view = View { zoom: 4.0, scroll: 0.0, user_at: None };
        align(&mut view, 50_000.0, 100_000.0, 7.0);
        let m = view.mapping(0.0, 1000.0, 100_000.0);
        assert!((m.x_of(50_000.0) - 100.0).abs() < 0.01, "{}", m.x_of(50_000.0));
        assert_eq!(view.zoom, 4.0);
        assert_eq!(view.user_at, Some(7.0));
        // Near the end the view stops at the song's end; at 1x nothing scrolls.
        align(&mut view, 99_000.0, 100_000.0, 8.0);
        assert!((view.scroll - 0.75).abs() < 1e-9);
        let mut whole = View::default();
        align(&mut whole, 50_000.0, 100_000.0, 1.0);
        assert_eq!(whole.scroll, 0.0);
    }
}
