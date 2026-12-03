//! Cubase-style zoom sliders (P2-02 S3, owner picture round 2026-12-03): the time zoom
//! (`−` slider `+` `Fit`) in the timeline's bottom-right corner beside the overview strip, and the
//! lane-height slider on the lanes' right edge below the scroll bar. They replace the status-bar
//! zoom and the ruler row's zoom and lane-height buttons.

use eframe::egui::{self, Pos2, Rect, Sense, Ui, vec2};

/// The closest zoom the slider reaches, as `log10(px per ms)` (the old status-bar slider's end).
pub const ZOOM_MAX: f64 = 0.477;
/// The time-zoom strip's width, taken from the overview row's right end.
pub const STRIP_W: f32 = 196.0;
/// The lane-height slider's size at the lanes' bottom-right.
pub const LANE_SLIDER: egui::Vec2 = vec2(10.0, 72.0);
/// The lane heights `Application::set_row_height` clamps to.
const ROW_MIN: f32 = 20.0;
const ROW_MAX: f32 = 65.0;
/// `−` and `+` zoom by the same step the ruler's old zoom buttons used.
pub const STEP_OUT: f64 = 1.25;
pub const STEP_IN: f64 = 0.8;

/// `zoomSliderValue`: the zoom (px per ms) as the slider's log10 value; 0 when unknown.
pub fn zoom_slider_value(zoom: f64) -> f64 {
    if zoom.is_finite() && zoom > 0.0 { zoom.log10() } else { 0.0 }
}

/// The slider's left end: the widest zoom, which is the song-end cap (FIX-05), however long the song.
fn zoom_low(cap: f64) -> f64 {
    zoom_slider_value(1.0 / cap.max(0.05)).min(ZOOM_MAX - 1e-3)
}

/// Zooms `view` by `factor` keeping the time under `anchor_x` in place, from 0.05 ms/px out to the
/// cap. Unlike `View::zoom_at` it has no 200 ms/px limit, so a long song still fits, as the old
/// status-bar slider allowed.
pub fn zoom_view(view: &mut crate::timeline::View, anchor_x: f32, factor: f64, cap: f64) {
    let anchor = view.ms_of(anchor_x);
    view.ms_per_px = (view.ms_per_px * factor).clamp(0.05, cap.max(0.05));
    view.start_ms = anchor - f64::from(anchor_x) * view.ms_per_px;
}

/// Where the knob sits (0 = widest, 1 = closest) for `ms_per_px` under the cap.
pub fn time_fraction(ms_per_px: f64, cap: f64) -> f32 {
    let low = zoom_low(cap);
    ((zoom_slider_value(1.0 / ms_per_px) - low) / (ZOOM_MAX - low)).clamp(0.0, 1.0) as f32
}

/// The `ms_per_px` at knob fraction `frac`; never wider than the cap.
pub fn ms_per_px_at(frac: f32, cap: f64) -> f64 {
    let low = zoom_low(cap);
    (1.0 / 10f64.powf(low + f64::from(frac.clamp(0.0, 1.0)) * (ZOOM_MAX - low))).min(cap.max(0.05))
}

/// The lane height at knob fraction `frac` (0 = bottom = shortest), in whole px.
pub fn row_height_at(frac: f32) -> f32 {
    (ROW_MIN + frac.clamp(0.0, 1.0) * (ROW_MAX - ROW_MIN)).round()
}

/// What the time-zoom strip asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimeAsk {
    /// Zoom by this factor (above 1 zooms out), anchored by the caller.
    Factor(f64),
    /// The whole difficulty across the timeline.
    Fit,
}

fn button(ui: &mut Ui, r: Rect, label: &str, icon: Option<&str>, text: &str) -> bool {
    let p = &crate::theme::palette();
    let resp = ui.interact(r, ui.scope_id().with(("zoom-strip", label)), Sense::click());
    ui.painter().rect_filled(r, 4.0, if resp.hovered() { p.hover } else { p.control });
    match icon.and_then(|name| crate::chrome::icon(ui.ctx(), name)) {
        Some(t) => {
            ui.painter().image(t.id(), Rect::from_center_size(r.center(), vec2(14.0, 14.0)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), p.text);
        }
        None => {
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, text, crate::theme::medium(12.0), p.text);
        }
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp.on_hover_text(label).clicked()
}

/// The time-zoom strip in `rect` (the overview row's right end).
pub fn time_strip(ui: &mut Ui, rect: Rect, ms_per_px: f64, cap: f64) -> Option<TimeAsk> {
    let p = &crate::theme::palette();
    ui.painter().rect_filled(rect, 0.0, p.ruler);
    let y = rect.center().y;
    let size = vec2(22.0, 22.0);
    let mut ask = None;
    if button(ui, Rect::from_center_size(Pos2::new(rect.left() + 17.0, y), size), "Zoom out", Some("ZoomOut"), "−") {
        ask = Some(TimeAsk::Factor(STEP_OUT));
    }
    let track_area = Rect::from_min_max(Pos2::new(rect.left() + 32.0, y - 10.0), Pos2::new(rect.right() - 78.0, y + 10.0));
    if button(ui, Rect::from_center_size(Pos2::new(track_area.right() + 15.0, y), size), "Zoom in", Some("ZoomIn"), "+") {
        ask = Some(TimeAsk::Factor(STEP_IN));
    }
    if button(ui, Rect::from_center_size(Pos2::new(rect.right() - 25.0, y), vec2(38.0, 22.0)), "Fit", None, "Fit") {
        ask = Some(TimeAsk::Fit);
    }
    let resp = ui.interact(track_area, ui.scope_id().with("time-zoom-slider"), Sense::click_and_drag());
    let pad = 6.0;
    let track = Rect::from_min_max(Pos2::new(track_area.left() + pad, y - 2.0), Pos2::new(track_area.right() - pad, y + 2.0));
    let frac = time_fraction(ms_per_px, cap);
    let knob_x = track.left() + frac * track.width();
    let active = resp.hovered() || resp.dragged();
    ui.painter().rect_filled(track, 2.0, p.chrome);
    ui.painter().rect_filled(Rect::from_min_max(track.min, Pos2::new(knob_x, track.bottom())), 2.0, p.accent);
    ui.painter().circle_filled(Pos2::new(knob_x, y), if active { 6.5 } else { 5.5 }, if active { p.focus } else { p.accent });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Time zoom"));
    let resp = resp.on_hover_text("Time zoom");
    if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged()) {
        let next = ms_per_px_at((pos.x - track.left()) / track.width().max(1.0), cap);
        if (next / ms_per_px - 1.0).abs() > 1e-4 {
            ask = Some(TimeAsk::Factor(next / ms_per_px));
        }
    }
    ask
}

/// The vertical lane-height slider in `rect`: drag up for taller lanes. Returns the new height.
pub fn lane_slider(ui: &mut Ui, rect: Rect, row_height: f32) -> Option<f32> {
    let p = &crate::theme::palette();
    let resp = ui.interact(rect, ui.scope_id().with("lane-height-slider"), Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), vec2(4.0, rect.height() - 12.0));
    let frac = ((row_height - ROW_MIN) / (ROW_MAX - ROW_MIN)).clamp(0.0, 1.0);
    let knob_y = track.bottom() - frac * track.height();
    let active = resp.hovered() || resp.dragged();
    ui.painter().rect_filled(rect, 3.0, p.ruler);
    ui.painter().rect_filled(track, 2.0, p.chrome);
    ui.painter().rect_filled(Rect::from_min_max(Pos2::new(track.left(), knob_y), track.max), 2.0, p.accent);
    ui.painter().circle_filled(Pos2::new(track.center().x, knob_y), if active { 5.5 } else { 4.5 }, if active { p.focus } else { p.accent });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Lane height"));
    let resp = resp.on_hover_text("Lane height");
    let pos = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged())?;
    let next = row_height_at((track.bottom() - pos.y) / track.height().max(1.0));
    (next != row_height.round()).then_some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_slider_spans_the_cap_to_the_closest_zoom() {
        let cap = 12.0;
        assert_eq!(time_fraction(cap, cap), 0.0, "the widest zoom sits at the left end");
        assert!((ms_per_px_at(0.0, cap) - cap).abs() < 1e-9, "the left end is the cap");
        assert!(ms_per_px_at(1.0, cap) < 0.34, "the right end is the closest zoom");
        for frac in [0.1_f32, 0.5, 0.9] {
            assert!((time_fraction(ms_per_px_at(frac, cap), cap) - frac).abs() < 1e-4);
        }
        assert!(ms_per_px_at(-1.0, cap) <= cap, "never wider than the cap");
    }

    /// A long song's cap is wider than 200 ms/px; the slider's left end still reaches it, as the
    /// old status-bar slider did (ready-review #222 issue 1).
    #[test]
    fn the_left_end_reaches_a_long_songs_cap() {
        let cap = 600.0;
        assert!((ms_per_px_at(0.0, cap) - cap).abs() < 1e-6);
        assert_eq!(time_fraction(cap, cap), 0.0);
    }

    #[test]
    fn the_lane_slider_spans_the_row_height_range() {
        assert_eq!(row_height_at(0.0), 20.0);
        assert_eq!(row_height_at(1.0), 65.0);
        assert_eq!(row_height_at(2.0), 65.0);
        assert_eq!(row_height_at(0.5), 43.0);
    }
}
