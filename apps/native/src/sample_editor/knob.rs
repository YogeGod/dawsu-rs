//! Compact DAW-style rotary knob widget for the Sample Editor Channel Strip.
//!
//! Vertical drag changes value (`Shift` for fine precision), mouse wheel nudges, and
//! double-click resets to the parameter's default value. Exposes `egui::WidgetInfo::slider`
//! so accessibility and `egui_kittest` queries see every knob by its label.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::f32::consts::{FRAC_PI_4, PI};
use std::ops::RangeInclusive;

/// 270-degree sweep from 7 o'clock (135 deg) clockwise to 5 o'clock (405 deg).
const START_ANGLE: f32 = 3.0 * FRAC_PI_4;
const SWEEP_ANGLE: f32 = 1.5 * PI;
const ARC_SEGMENTS: usize = 24;

pub(super) struct RotaryKnob<'a> {
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    label: &'a str,
    suffix: &'a str,
    decimals: usize,
    default_value: f32,
    bipolar: bool,
    logarithmic: bool,
    color: Color32,
    diameter: f32,
}

impl<'a> RotaryKnob<'a> {
    pub(super) fn new(value: &'a mut f32, range: RangeInclusive<f32>, label: &'a str) -> Self {
        let min = *range.start();
        let max = *range.end();
        let default_value = if min <= 0.0 && max >= 0.0 { 0.0 } else { min };
        Self {
            value,
            range,
            label,
            suffix: "",
            decimals: 1,
            default_value,
            bipolar: false,
            logarithmic: false,
            color: crate::theme::palette().accent,
            diameter: 32.0,
        }
    }

    pub(super) fn suffix(mut self, suffix: &'a str) -> Self {
        self.suffix = suffix;
        self
    }

    pub(super) fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    pub(super) fn default_value(mut self, default_value: f32) -> Self {
        self.default_value = default_value;
        self
    }

    pub(super) fn bipolar(mut self, bipolar: bool) -> Self {
        self.bipolar = bipolar;
        self
    }

    pub(super) fn logarithmic(mut self, logarithmic: bool) -> Self {
        self.logarithmic = logarithmic;
        self
    }

    pub(super) fn color(mut self, color: Color32) -> Self {
        self.color = color;
        self
    }

    fn value_to_norm(&self, v: f32) -> f32 {
        let (min, max) = (*self.range.start(), *self.range.end());
        let v = v.clamp(min, max);
        if self.logarithmic && min > 0.0 && max > min {
            ((v / min).ln() / (max / min).ln()).clamp(0.0, 1.0)
        } else if (max - min).abs() > f32::EPSILON {
            ((v - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn norm_to_value(&self, t: f32) -> f32 {
        let (min, max) = (*self.range.start(), *self.range.end());
        let t = t.clamp(0.0, 1.0);
        if self.logarithmic && min > 0.0 && max > min { min * (max / min).powf(t) } else { min + (max - min) * t }
    }

    fn format_value(&self, v: f32) -> String {
        let sign = if self.bipolar && v > 0.0005 { "+" } else { "" };
        format!("{sign}{v:.prec$}{suffix}", prec = self.decimals, suffix = self.suffix)
    }

    pub(super) fn show(self, ui: &mut Ui) -> Response {
        let p = crate::theme::palette();
        let enabled = ui.is_enabled();
        let label_h = 13.0;
        let readout_h = 13.0;
        let total_w = self.diameter.max(46.0);
        let total_h = label_h + self.diameter + readout_h + 2.0;

        let (rect, mut response) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::click_and_drag());
        let mut changed = false;

        if enabled {
            if response.double_clicked() {
                let target = self.default_value.clamp(*self.range.start(), *self.range.end());
                if (*self.value - target).abs() > 1e-5 {
                    *self.value = target;
                    changed = true;
                }
            } else if response.dragged() {
                let fine = ui.input(|i| i.modifiers.shift);
                let delta_px = -response.drag_delta().y;
                if delta_px.abs() > 0.0 {
                    let sensitivity = if fine { 560.0 } else { 140.0 };
                    let next_norm = (self.value_to_norm(*self.value) + delta_px / sensitivity).clamp(0.0, 1.0);
                    let next_val = self.norm_to_value(next_norm);
                    if (*self.value - next_val).abs() > 1e-5 {
                        *self.value = next_val;
                        changed = true;
                    }
                }
            } else if response.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll.abs() > 0.5 {
                    let fine = ui.input(|i| i.modifiers.shift);
                    let step = if fine { 0.004 } else { 0.02 } * scroll.signum();
                    let next_norm = (self.value_to_norm(*self.value) + step).clamp(0.0, 1.0);
                    let next_val = self.norm_to_value(next_norm);
                    if (*self.value - next_val).abs() > 1e-5 {
                        *self.value = next_val;
                        changed = true;
                    }
                }
            }
            if response.hovered() || response.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
        }

        if changed {
            response.mark_changed();
        }

        let formatted = self.format_value(*self.value);
        response.widget_info(|| egui::WidgetInfo::slider(enabled, f64::from(*self.value), self.label));

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let center = pos2(rect.center().x, rect.top() + label_h + self.diameter * 0.5 + 1.0);
            let outer_r = self.diameter * 0.5;
            let dial_r = outer_r - 3.5;

            // Label above knob
            let off = crate::theme::off_ink(ui);
            let label_color = if enabled { p.secondary } else { off };
            painter.text(pos2(rect.center().x, rect.top() + label_h * 0.5), Align2::CENTER_CENTER, self.label, FontId::proportional(10.0), label_color);

            // Background 270-degree track arc
            let track_color = if enabled { p.border.gamma_multiply(1.25) } else { p.border.gamma_multiply(0.55) };
            paint_arc(painter, center, outer_r - 1.2, 0.0, 1.0, Stroke::new(2.4, track_color));

            // Active value arc
            let norm = self.value_to_norm(*self.value);
            let active_color = if enabled { self.color } else { off };
            let (arc_start, arc_end) = if self.bipolar {
                let mid = self.value_to_norm(self.default_value);
                (mid.min(norm), mid.max(norm))
            } else {
                (0.0, norm)
            };
            if (arc_end - arc_start).abs() > 0.005 {
                paint_arc(painter, center, outer_r - 1.2, arc_start, arc_end, Stroke::new(2.6, active_color));
            }

            // Dial body
            let dial_fill = if !enabled {
                p.panel.gamma_multiply(0.7)
            } else if response.dragged() {
                p.hover
            } else if response.hovered() {
                p.control
            } else {
                p.panel
            };
            let rim_stroke = if enabled && (response.hovered() || response.dragged()) { Stroke::new(1.2, active_color) } else { Stroke::new(1.0, p.border) };
            painter.circle(center, dial_r, dial_fill, rim_stroke);

            // Pointer notch
            let angle = START_ANGLE + norm * SWEEP_ANGLE;
            let dir = Vec2::angled(angle);
            let inner = center + dir * (dial_r * 0.28);
            let tip = center + dir * (dial_r - 2.0);
            let notch_color = if enabled { Color32::WHITE } else { off };
            painter.line_segment([inner, tip], Stroke::new(1.8, notch_color));

            // Numeric readout below knob
            let value_color = if enabled { p.text } else { off };
            painter.text(pos2(rect.center().x, rect.bottom() - readout_h * 0.5), Align2::CENTER_CENTER, &formatted, FontId::monospace(9.5), value_color);
        }

        response.on_hover_text(format!("{}: {formatted}\nDrag up/down · Shift: fine · Double-click: reset", self.label))
    }
}

fn paint_arc(painter: &egui::Painter, center: Pos2, radius: f32, start_norm: f32, end_norm: f32, stroke: Stroke) {
    let span = (end_norm - start_norm).clamp(0.0, 1.0);
    if span <= 0.001 {
        return;
    }
    let steps = ((span * ARC_SEGMENTS as f32).ceil() as usize).max(2);
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = start_norm + span * (i as f32 / steps as f32);
        let a = START_ANGLE + t * SWEEP_ANGLE;
        pts.push(center + Vec2::angled(a) * radius);
    }
    painter.add(egui::Shape::line(pts, stroke));
}
