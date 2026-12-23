//! The Overview ruler (R-OVX-SHARED-RULER): the editor's own ruler, drawn and driven by the
//! editor's code over the Overview's window (`view::editor_view`). Its top is the editor's cycle
//! strip (draw, move, resize, switch on or off), under it the editor's bar numbers, beat and snap
//! ticks and bookmark pins, where a click or drag seeks and an up or down drag zooms, as in the
//! editor. The Overview adds kiai bands and red lines (R-OVX-REGIONS: the Song row is gone), and
//! the song sections lane at the bottom (`sections_ui`). Middle-drag scrolls; hover shows bar:beat.
//! After the rows, `paint_over` draws the editor's cycle band and playhead over the whole screen.
//! Nothing here edits a map: the cycle and the playhead are session state.

use super::view::{self, View};
use super::{Ask, sections_ui};
use crate::timeline::{Action, RULER_H};
use dawsu_application::Application;
use dawsu_application::mapset_overview::sections::SectionKind;
use eframe::egui::{self, Rect, Sense, pos2, vec2};

/// How high the ruler is: the editor's ruler, and the sections under it when the song has any.
pub(crate) fn sections_h(app: &Application, cache: &mut sections_ui::Cache) -> f32 {
    if cache.get(app).is_empty() { 0.0 } else { sections_ui::LANE_H }
}

/// The ruler's screen-reader name (not under "Overview: ", which names the rows).
pub(crate) const LABEL: &str = "Overview ruler";

/// Red lines on the ruler: the old Song row's red, faint.
pub(crate) const RED_LINE: egui::Color32 = egui::Color32::from_rgba_unmultiplied_const(0xff, 0x4d, 0x4d, 160);

/// The anchor's tempo sections `(start, beat ms, beats per bar)`.
pub(crate) fn sections(app: &Application) -> Vec<(f64, f64, u32)> {
    app.document().map_or_else(Vec::new, |d| d.composer.tempo.sections().iter().map(|s| (s.start.ms(), s.beat_length_ms, s.beats_per_bar)).collect())
}

/// The editor's grid marks for the rows (`grid::marks` with `ruler: false`) over `proxy`'s window
/// `width` px wide: the same marks the editor's lanes draw.
pub(crate) fn grid_marks(app: &Application, proxy: &crate::timeline::View, width: f32) -> Vec<crate::grid::Mark> {
    app.document().map_or_else(Vec::new, |d| crate::grid::marks(&crate::grid::Spec::of(d), proxy.start_ms, proxy.ms_of(width), 1.0 / proxy.ms_per_px, false))
}

/// What one frame of the ruler gives the screen.
#[derive(Debug)]
pub(crate) struct Out {
    /// A section click or double-click.
    pub(crate) ask: Option<Ask>,
    /// The editor's ruler actions: `Seek`, `Ruler` (the cycle) and `TimelineInteract`.
    pub(crate) actions: Vec<Action>,
    /// The hovered section's x range, for the faint band over the rows.
    pub(crate) band: Option<(f32, f32)>,
    /// The editor ruler band (the time area's top `RULER_H`), for `paint_over`.
    pub(crate) ruler_band: Rect,
}

/// Draws the ruler row. `proxy` is the editor `View` the editor's ruler code reads and writes
/// (it keeps the cycle drag and the scrub between frames); its zoom drag comes back into `view`.
/// `names_w` is the column at the left; what stands there is the screen's.
pub(crate) fn show(
    ui: &mut egui::Ui,
    names_w: f32,
    app: &Application,
    view: &mut View,
    proxy: &mut crate::timeline::View,
    cache: &mut sections_ui::Cache,
    duration: f64,
) -> Out {
    let p = crate::theme::palette();
    let sections_h = sections_h(app, cache);
    let has_sections = sections_h > 0.0;
    let height = RULER_H + sections_h;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::CLICK | Sense::DRAG);
    // Not focusable (like the rows): Tab never lands on the ruler, which has no keyboard action.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, LABEL));
    let time_left = rect.left() + names_w;
    let width = (rect.right() - time_left).max(0.0);
    let band = Rect::from_min_max(pos2(time_left, rect.top()), pos2(rect.right(), rect.top() + RULER_H));
    let mut out = Out { ask: None, actions: Vec::new(), band: None, ruler_band: band };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.ruler);
    let mut m = view.mapping(time_left, width, duration);
    if !m.valid() {
        return out;
    }
    // Input first, as the editor's timeline does: the cycle strip, then the scrub and zoom band.
    view::editor_view(&m, proxy);
    let before = (proxy.start_ms, proxy.ms_per_px);
    let hovered = response.hovered();
    // The zoom anchor before the scrub runs: on the release frame it zooms, then resets the axis.
    let anchor_x = match proxy.ruler_axis {
        crate::follow_ui::RulerAxis::Zoom { anchor_x, .. } => anchor_x,
        crate::follow_ui::RulerAxis::Pending(at) => at.x - time_left,
        crate::follow_ui::RulerAxis::Scrub => 0.0,
    };
    crate::cycle_ruler::update_cycle_band(ui, app, proxy, hovered, false, time_left, rect.right(), rect.top(), &mut out.actions);
    crate::follow_ui::update_ruler_scrub(ui, app, proxy, hovered, false, time_left, rect.right(), rect.top(), band.bottom(), &mut out.actions);
    crate::follow_ui::detect_timeline_canvas_press(ui, hovered, rect, time_left, &mut out.actions);
    if (proxy.start_ms, proxy.ms_per_px) != before {
        // The editor's up or down drag zoomed the proxy around its anchor: the Overview zooms too.
        view.zoom_to(proxy.ms_per_px, before.0 + f64::from(anchor_x) * before.1, anchor_x, width, duration);
    }
    // Middle-drag scrolls the view.
    if response.dragged_by(egui::PointerButton::Middle) {
        view.scroll_by(-response.drag_delta().x, width);
        out.actions.push(Action::TimelineInteract);
    }
    m = view.mapping(time_left, width, duration);
    view::editor_view(&m, proxy);
    let band_painter = painter.with_clip_rect(band.intersect(painter.clip_rect()));
    // Kiai bands (the Song texture's kiai colour) and red lines, under the editor's marks.
    for section in app.overview_sections().iter().filter(|s| s.kind == SectionKind::Kiai) {
        band_painter.rect_filled(Rect::from_min_max(pos2(m.x_of(section.start), band.top()), pos2(m.x_of(section.end), band.bottom())), 0.0, super::rows::KIAI);
    }
    for &ms in app.mapset_overview().song.red_lines.iter().filter(|ms| m.shows(**ms)) {
        let x = m.x_of(ms);
        band_painter.line_segment([pos2(x, band.top()), pos2(x, band.bottom())], egui::Stroke::new(1.0, RED_LINE));
    }
    if let Some(spec) = app.document().map(crate::grid::Spec::of) {
        crate::cycle_ruler::paint_ruler(&painter, band, &spec, proxy.start_ms, proxy.ms_of(width), 1.0 / proxy.ms_per_px, time_left, &p);
    }
    painter.hline(time_left..=rect.right(), band.bottom() - 0.5, egui::Stroke::new(1.0, p.border));
    let shown_marks = app.document().map_or(&[][..], |d| crate::bookmark_pins::visible(d.bookmarks(), proxy.ms_of(-8.0), proxy.ms_of(width + 8.0)));
    crate::bookmark_pins::paint_pins(&painter.with_clip_rect(band), band, shown_marks, |ms| time_left + proxy.x_of(ms), p.accent);
    if has_sections {
        let lane = Rect::from_min_max(pos2(time_left, band.bottom()), rect.max);
        (out.ask, out.band) = sections_ui::lane(ui, &response, lane, app, cache, &m);
        painter.hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, p.border));
    }
    if let Some(at) = response.hover_pos().filter(|at| band.contains(*at))
        && let Some((bar, beat)) = view::bar_beat(&sections(app), m.ms_at(at.x))
    {
        response.show_tooltip_text(format!("{bar}:{beat}"));
    }
    out
}

/// After the rows: the editor's cycle band (its strip on `ruler_band`, its tint over `rows`) and
/// the editor's playhead from the ruler's top to the rows' bottom.
pub(crate) fn paint_over(ui: &egui::Ui, app: &Application, proxy: &crate::timeline::View, ruler_band: Rect, rows: Rect, playhead: f64) {
    if ruler_band.width() <= 0.0 || rows.width() <= 0.0 {
        return;
    }
    let p = crate::theme::palette();
    let painter = ui.painter();
    let time_left = ruler_band.left();
    crate::cycle_ruler::paint_cycle_band(ui, painter, ruler_band, rows, app, proxy, time_left, &p);
    let main = Rect::from_min_max(ruler_band.min, pos2(ruler_band.right(), rows.bottom().max(ruler_band.bottom())));
    let reduced_motion = app.preferences().reduced_motion || ui.style().animation_time == 0.0;
    let time = ui.input(|i| i.time);
    crate::timeline_ux::paint_playheads(
        painter,
        main,
        time_left,
        proxy,
        playhead,
        app.return_position_ms(),
        app.preferences().return_on_stop,
        app.is_playing(),
        reduced_motion,
        time,
        &p,
    );
}
