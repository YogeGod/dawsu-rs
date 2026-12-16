//! Song sections on the Overview (P3-04 S5, OD3-A): bookmarks and kiai cut the song into
//! sections, drawn as a lane at the ruler's bottom, under the editor's ruler band
//! (R-OVX-SHARED-RULER). A click puts the section start 10 % in from the left (the zoom stays, the
//! playhead stays); a double-click sets the Cycle region to the section. The lane only shows when
//! sections exist, so without markers the ruler is the editor's alone. Viewing only: no click here
//! edits a map or places hits.

use super::Ask;
use super::view::{Mapping, View};
use dawsu_application::mapset_overview::sections::{Section, SectionKind};
use dawsu_application::{Application, ViewStateToken};
use eframe::egui::{self, Rect, pos2};

/// The section lane's height at the ruler's bottom.
pub(crate) const LANE_H: f32 = 16.0;
/// Bands narrower than this are not filled (plan § 3.4).
const MIN_FILL_PX: f32 = 2.0;
/// Space left of a section's name and kept free right of it.
const NAME_PAD: f32 = 4.0;
/// Where a clicked section's start lands, as a fraction of the visible width.
pub(crate) const LEAD: f64 = 0.1;
/// Sets the cycle to the section under the playhead (the editor's Cycle key).
pub(crate) const CYCLE_KEY: egui::Key = egui::Key::L;
/// The section lane's hover text.
pub(crate) const TOOLTIP: &str = "Click to show this section · Double-click to cycle it · L cycles the section under the playhead";

/// The open document's sections, read again only when the view state changes (no per-frame scan).
#[derive(Debug, Default)]
pub(crate) struct Cache {
    token: Option<ViewStateToken>,
    document_generation: u64,
    sections: Vec<Section>,
    /// The section the last single click picked: a double-click cycles it, because that click's
    /// scroll may have moved another section under the pointer.
    clicked: Option<Section>,
}

impl Cache {
    pub(crate) fn get(&mut self, app: &Application) -> &[Section] {
        self.refresh(app);
        &self.sections
    }

    fn refresh(&mut self, app: &Application) {
        let token = app.view_state_token();
        if self.token != Some(token) {
            let sections = app.overview_sections();
            // A background job can finish between clicks without changing the song or its sections.
            if self.clicked.is_some() && (self.document_generation != app.document_generation() || self.sections != sections) {
                self.clicked = None;
            }
            self.token = Some(token);
            self.document_generation = app.document_generation();
            self.sections = sections;
        }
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

/// Scrolls `view` so `start` sits `LEAD` in from the left, keeping the zoom. The caller suspends
/// the editor's follow while playing, as for any manual scroll.
pub(crate) fn align(view: &mut View, start: f64, duration: f64) {
    if !(duration > 0.0 && duration.is_finite() && start.is_finite()) {
        return;
    }
    let span = view.span();
    view.scroll = (start / duration - span * LEAD).clamp(0.0, (1.0 - span).max(0.0));
}

/// A section's fill on the lane: kiai in the kiai colour, the others in two clearly different
/// shades in turn, so neighbours never read as one bar.
pub(crate) fn fill(kind: SectionKind, i: usize, p: &crate::theme::Palette) -> egui::Color32 {
    match kind {
        SectionKind::Kiai => super::rows::KIAI,
        _ => p.text.gamma_multiply(if i.is_multiple_of(2) { 0.08 } else { 0.18 }),
    }
}

/// A section's name on the lane: "Start" before the first marker, "Kiai", else "Section n"
/// (n counts every section from 1).
pub(crate) fn name(kind: SectionKind, i: usize) -> String {
    match kind {
        SectionKind::Lead => "Start".to_owned(),
        SectionKind::Kiai => "Kiai".to_owned(),
        SectionKind::Bookmark => format!("Section {}", i + 1),
    }
}

/// The section lane `rect` (the lane's time area only) on the ruler's `response`: paints the
/// sections (`fill`, a divider at each start, the name when it fits, the hovered one brighter,
/// the cycled one outlined) and returns a click's ask and the hovered section's x range, for the
/// faint band over the rows.
pub(crate) fn lane(
    ui: &egui::Ui,
    response: &egui::Response,
    rect: Rect,
    app: &Application,
    cache: &mut Cache,
    m: &Mapping,
) -> (Option<Ask>, Option<(f32, f32)>) {
    cache.refresh(app);
    let sections = &cache.sections;
    if sections.is_empty() || !m.valid() {
        return (None, None);
    }
    let p = crate::theme::palette();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.canvas);
    let cycle = app.cycle_enabled().then(|| (app.locator_left(), app.locator_right()));
    let hovered = response.hover_pos().filter(|at| rect.contains(*at)).and_then(|at| section_at(sections, m.ms_at(at.x)));
    let mut band = None;
    for (i, s) in sections.iter().enumerate() {
        let (left, right) = (m.x_of(s.start), m.x_of(s.end));
        // A 1 px gap after the divider keeps neighbours apart.
        let r = Rect::from_min_max(pos2(left + 1.0, rect.top() + 1.0), pos2(right, rect.bottom() - 1.0));
        let wide = right - left >= MIN_FILL_PX;
        if wide {
            painter.rect_filled(r, crate::theme::RADIUS_MARK, fill(s.kind, i, &p));
            painter.line_segment([pos2(left, rect.top()), pos2(left, rect.bottom())], egui::Stroke::new(1.0, p.secondary));
            let galley = painter.layout_no_wrap(name(s.kind, i), egui::FontId::proportional(10.0), p.secondary);
            if galley.size().x + 2.0 * NAME_PAD <= right - left {
                painter.galley(pos2(left + NAME_PAD, rect.center().y - galley.size().y / 2.0), galley, p.secondary);
            }
        }
        if hovered == Some(i) {
            band = Some((left, right));
            if wide {
                painter.rect_filled(r, crate::theme::RADIUS_MARK, p.text.gamma_multiply(0.18));
            }
        }
        if cycle.is_some_and(|(a, b)| (a - s.start).abs() < 0.5 && (b - s.end).abs() < 0.5) {
            painter.rect_stroke(r, crate::theme::RADIUS_MARK, egui::Stroke::new(1.5, p.cycle), egui::StrokeKind::Inside);
        }
    }
    if hovered.is_some() {
        response.show_tooltip_text(TOOLTIP);
    }
    let at = response.interact_pointer_pos().filter(|at| rect.contains(*at)).and_then(|at| section_at(sections, m.ms_at(at.x))).map(|i| sections[i]);
    let ask = match at {
        // egui also reports the second click of a double-click as a click: the cycle wins then.
        Some(s) if response.double_clicked() => {
            let s = cache.clicked.take().unwrap_or(s);
            Some(Ask::SectionCycle { start: s.start, end: s.end })
        }
        Some(s) if response.clicked() => {
            cache.clicked = Some(s);
            Some(Ask::SectionScroll { start: s.start, duration: m.duration })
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
    fn neighbour_sections_get_different_shades_and_names() {
        let p = crate::theme::palette();
        let (a, b) = (fill(SectionKind::Bookmark, 1, &p), fill(SectionKind::Bookmark, 2, &p));
        assert_ne!(a, b, "neighbours never share a shade");
        // Clearly apart, not a near-identical grey (the r1 render read as one plain bar).
        assert!(a.a().abs_diff(b.a()) >= 20 || a.r().abs_diff(b.r()) >= 20, "{a:?} vs {b:?}");
        assert_eq!(fill(SectionKind::Kiai, 3, &p), super::super::rows::KIAI);
        assert_eq!(name(SectionKind::Lead, 0), "Start");
        assert_eq!(name(SectionKind::Kiai, 2), "Kiai");
        assert_eq!(name(SectionKind::Bookmark, 4), "Section 5");
    }

    #[test]
    fn align_puts_the_start_a_tenth_in_and_keeps_the_zoom() {
        let mut view = View { zoom: 4.0, scroll: 0.0 };
        align(&mut view, 50_000.0, 100_000.0);
        let m = view.mapping(0.0, 1000.0, 100_000.0);
        assert!((m.x_of(50_000.0) - 100.0).abs() < 0.01, "{}", m.x_of(50_000.0));
        assert_eq!(view.zoom, 4.0);
        // Near the end the view stops at the song's end; at 1x nothing scrolls.
        align(&mut view, 99_000.0, 100_000.0);
        assert!((view.scroll - 0.75).abs() < 1e-9);
        let mut whole = View::default();
        align(&mut whole, 50_000.0, 100_000.0);
        assert_eq!(whole.scroll, 0.0);
    }
}
