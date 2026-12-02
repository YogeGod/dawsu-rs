//! Pure egui painting routines for Cubase-style Volume/Velocity smart handles:
//! Pass 1 translucent ghost bars, Option A dashed pivot/mean guides + floating HUD pill,
//! and minimal vector glyphs for all 8 vertical transform modes.

use crate::volume_handles::{ActiveDrag, Config, OverlayGeometry};
use dawsu_editor::volume_transform::{TransformMode, ValueBounds, hud_readout};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke};

pub(crate) const CYAN: Color32 = Color32::from_rgb(0x5a, 0xc8, 0xfa);
pub(crate) const YELLOW: Color32 = Color32::from_rgb(0xff, 0xd6, 0x0a);
pub(crate) const BOX_FILL: Color32 = Color32::from_rgba_premultiplied(7, 16, 20, 20);
pub(crate) const BOX_BORDER: Color32 = Color32::from_rgba_premultiplied(59, 130, 163, 166);
pub(crate) const GHOST_FILL: Color32 = Color32::from_rgba_premultiplied(36, 36, 36, 36);
pub(crate) const PILL_FILL: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1f);
pub(crate) const PILL_BORDER: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x41);
pub(crate) const PILL_ACTIVE_FILL: Color32 = Color32::from_rgb(0x08, 0x42, 0x66);
pub(crate) const RAIL_FILL: Color32 = Color32::from_rgb(0x15, 0x15, 0x17);
pub(crate) const ICON_IDLE: Color32 = Color32::from_rgb(0xc7, 0xc7, 0xcc);

pub(crate) fn paint_pivot_guide(
    painter: &egui::Painter,
    drag: &ActiveDrag,
    geom: &OverlayGeometry,
    cfg: &Config<'_>,
    x_of: &impl Fn(f64) -> f32,
    y_of: &impl Fn(f32) -> f32,
) {
    let x0 = geom.box_rect.left();
    let x1 = geom.box_rect.right();
    let mean = cfg.mean_override.unwrap_or(drag.mean);
    let bounds = cfg.bounds;
    let clamp_v = |v: f64| v.clamp(f64::from(bounds.floor), f64::from(bounds.max)) as f32;

    match drag.last_mode {
        TransformMode::TiltLeft => {
            let left_v = drag.originals.first().map_or(mean, |o| f64::from(o.2));
            let right_v = drag.originals.last().map_or(mean, |o| f64::from(o.2));
            let ax = x_of(drag.t_max).clamp(x0, x1);
            let lx = x_of(drag.t_min).clamp(x0, x1);
            let p_left = Pos2::new(lx, y_of(clamp_v(left_v + drag.last_delta_v)));
            let p_right = Pos2::new(ax, y_of(clamp_v(right_v)));
            dashed_line(painter, p_left, p_right, Stroke::new(1.5, CYAN), 5.0, 4.0);
            painter.circle_filled(p_right, 4.0, YELLOW);
        }
        TransformMode::TiltRight => {
            let left_v = drag.originals.first().map_or(mean, |o| f64::from(o.2));
            let right_v = drag.originals.last().map_or(mean, |o| f64::from(o.2));
            let ax = x_of(drag.t_min).clamp(x0, x1);
            let rx = x_of(drag.t_max).clamp(x0, x1);
            let p_left = Pos2::new(ax, y_of(clamp_v(left_v)));
            let p_right = Pos2::new(rx, y_of(clamp_v(right_v + drag.last_delta_v)));
            dashed_line(painter, p_left, p_right, Stroke::new(1.5, CYAN), 5.0, 4.0);
            painter.circle_filled(p_left, 4.0, YELLOW);
        }
        TransformMode::CompressLeft
        | TransformMode::CompressRight
        | TransformMode::ScaleAroundRelativeCenter => {
            let y = y_of(mean as f32);
            dashed_line(painter, Pos2::new(x0, y), Pos2::new(x1, y), Stroke::new(1.5, YELLOW), 5.0, 4.0);
        }
        TransformMode::ScaleAroundAbsoluteCenter => {
            let y = y_of(bounds.abs_center as f32);
            dashed_line(painter, Pos2::new(x0, y), Pos2::new(x1, y), Stroke::new(1.5, CYAN), 5.0, 4.0);
        }
        TransformMode::ScaleVertically => {
            let y = y_of(bounds.floor as f32);
            dashed_line(painter, Pos2::new(x0, y), Pos2::new(x1, y), Stroke::new(1.5, CYAN), 5.0, 4.0);
        }
        TransformMode::MoveVertically => {
            let y = y_of(clamp_v(mean + drag.last_delta_v));
            dashed_line(painter, Pos2::new(x0, y), Pos2::new(x1, y), Stroke::new(1.5, CYAN), 5.0, 4.0);
        }
    }
}

pub(crate) fn paint_alt_chip(painter: &egui::Painter, box_rect: Rect, alt: bool) {
    let chip_rect = Rect::from_min_size(
        Pos2::new(box_rect.left() + 6.0, box_rect.bottom() - 20.0),
        egui::vec2(114.0, 16.0),
    );
    let chip_border = if alt { CYAN } else { PILL_BORDER };
    let chip_ink = if alt { CYAN } else { Color32::from_rgb(0x9a, 0x9a, 0xa2) };
    painter.rect_filled(chip_rect, CornerRadius::same(3), Color32::from_rgba_unmultiplied(21, 21, 23, 215));
    painter.rect_stroke(chip_rect, CornerRadius::same(3), Stroke::new(1.0, chip_border), egui::StrokeKind::Inside);
    painter.text(chip_rect.center(), Align2::CENTER_CENTER, "Alt: Compress / Rel", FontId::proportional(9.5), chip_ink);
}

pub(crate) fn paint_hud_pill(
    ui: &egui::Ui,
    painter: &egui::Painter,
    drag: &ActiveDrag,
    geom: &OverlayGeometry,
    lane: Rect,
    bounds: ValueBounds,
    suffix: &str,
) {
    let text = hud_readout(drag.last_mode, drag.last_delta_v, bounds, suffix);
    let galley = ui.painter().layout_no_wrap(text, crate::theme::semibold(11.5), Color32::WHITE);
    let hud_w = galley.size().x + 14.0;
    let hud_h = 22.0;
    let y = (geom.box_rect.bottom() - hud_h - 4.0)
        .clamp(lane.top() + 4.0, (lane.bottom() - hud_h - 4.0).max(lane.top() + 4.0));
    let x = if !geom.narrow && geom.box_rect.width() >= hud_w + 38.0 {
        geom.box_rect.left() + 6.0
    } else if geom.box_rect.right() + 6.0 + hud_w <= lane.right() - 4.0 {
        geom.box_rect.right() + 6.0
    } else {
        (geom.box_rect.left() - hud_w - 6.0).max(lane.left() + 4.0)
    };
    let max_x = (lane.right() - hud_w - 4.0).max(lane.left() + 4.0);
    let rect = Rect::from_min_size(Pos2::new(x.clamp(lane.left() + 4.0, max_x), y), egui::vec2(hud_w, hud_h));
    painter.rect_filled(rect, CornerRadius::same(5), PILL_FILL);
    painter.rect_stroke(rect, CornerRadius::same(5), Stroke::new(1.0, CYAN), egui::StrokeKind::Inside);
    painter.galley(
        Pos2::new(rect.left() + 7.0, rect.center().y - galley.size().y * 0.5),
        galley,
        Color32::WHITE,
    );
}

fn dashed_line(painter: &egui::Painter, a: Pos2, b: Pos2, stroke: Stroke, dash: f32, gap: f32) {
    let delta = b - a;
    let len = delta.length();
    if len <= 0.5 {
        return;
    }
    let dir = delta / len;
    let step = (dash + gap).max(2.0);
    let mut t = 0.0;
    while t < len {
        let end = (t + dash).min(len);
        painter.line_segment([a + dir * t, a + dir * end], stroke);
        t += step;
    }
}

/// Paints crisp minimal vector glyphs inside each `18×18 px` handle pill for the 8 Cubase modes.
pub(crate) fn paint_mode_glyph(painter: &egui::Painter, rect: Rect, mode: TransformMode, col: Color32) {
    let c = rect.center();
    let s = Stroke::new(1.4, col);
    match mode {
        TransformMode::TiltLeft => {
            painter.line_segment([Pos2::new(c.x - 5.0, c.y - 4.0), Pos2::new(c.x + 4.5, c.y + 3.5)], s);
            painter.circle_filled(Pos2::new(c.x + 4.5, c.y + 3.5), 1.8, col);
            painter.line_segment([Pos2::new(c.x - 5.0, c.y - 4.0), Pos2::new(c.x - 2.0, c.y - 4.0)], s);
            painter.line_segment([Pos2::new(c.x - 5.0, c.y - 4.0), Pos2::new(c.x - 5.0, c.y - 1.0)], s);
        }
        TransformMode::CompressLeft => {
            painter.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], Stroke::new(1.1, col));
            painter.line_segment([Pos2::new(c.x - 4.5, c.y - 4.5), Pos2::new(c.x - 2.0, c.y - 2.0)], s);
            painter.line_segment([Pos2::new(c.x - 4.5, c.y + 4.5), Pos2::new(c.x - 2.0, c.y + 2.0)], s);
            painter.circle_filled(Pos2::new(c.x + 4.0, c.y), 1.6, col);
        }
        TransformMode::ScaleVertically => {
            painter.line_segment([Pos2::new(c.x - 5.0, c.y + 5.0), Pos2::new(c.x + 5.0, c.y + 5.0)], s);
            painter.line_segment([Pos2::new(c.x, c.y + 4.5), Pos2::new(c.x, c.y - 4.5)], s);
            painter.line_segment([Pos2::new(c.x - 3.0, c.y - 1.5), Pos2::new(c.x, c.y - 4.5)], s);
            painter.line_segment([Pos2::new(c.x + 3.0, c.y - 1.5), Pos2::new(c.x, c.y - 4.5)], s);
        }
        TransformMode::MoveVertically => {
            painter.line_segment([Pos2::new(c.x, c.y - 5.0), Pos2::new(c.x, c.y + 5.0)], s);
            painter.line_segment([Pos2::new(c.x - 3.0, c.y - 2.0), Pos2::new(c.x, c.y - 5.0)], s);
            painter.line_segment([Pos2::new(c.x + 3.0, c.y - 2.0), Pos2::new(c.x, c.y - 5.0)], s);
            painter.line_segment([Pos2::new(c.x - 3.0, c.y + 2.0), Pos2::new(c.x, c.y + 5.0)], s);
            painter.line_segment([Pos2::new(c.x + 3.0, c.y + 2.0), Pos2::new(c.x, c.y + 5.0)], s);
        }
        TransformMode::TiltRight => {
            painter.line_segment([Pos2::new(c.x - 4.5, c.y + 3.5), Pos2::new(c.x + 5.0, c.y - 4.0)], s);
            painter.circle_filled(Pos2::new(c.x - 4.5, c.y + 3.5), 1.8, col);
            painter.line_segment([Pos2::new(c.x + 5.0, c.y - 4.0), Pos2::new(c.x + 2.0, c.y - 4.0)], s);
            painter.line_segment([Pos2::new(c.x + 5.0, c.y - 4.0), Pos2::new(c.x + 5.0, c.y - 1.0)], s);
        }
        TransformMode::CompressRight => {
            painter.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], Stroke::new(1.1, col));
            painter.line_segment([Pos2::new(c.x + 4.5, c.y - 4.5), Pos2::new(c.x + 2.0, c.y - 2.0)], s);
            painter.line_segment([Pos2::new(c.x + 4.5, c.y + 4.5), Pos2::new(c.x + 2.0, c.y + 2.0)], s);
            painter.circle_filled(Pos2::new(c.x - 4.0, c.y), 1.6, col);
        }
        TransformMode::ScaleAroundAbsoluteCenter => {
            painter.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], s);
            painter.line_segment([Pos2::new(c.x, c.y - 5.0), Pos2::new(c.x, c.y - 1.5)], s);
            painter.line_segment([Pos2::new(c.x - 2.5, c.y - 2.8), Pos2::new(c.x, c.y - 5.0)], s);
            painter.line_segment([Pos2::new(c.x + 2.5, c.y - 2.8), Pos2::new(c.x, c.y - 5.0)], s);
            painter.line_segment([Pos2::new(c.x, c.y + 5.0), Pos2::new(c.x, c.y + 1.5)], s);
            painter.line_segment([Pos2::new(c.x - 2.5, c.y + 2.8), Pos2::new(c.x, c.y + 5.0)], s);
            painter.line_segment([Pos2::new(c.x + 2.5, c.y + 2.8), Pos2::new(c.x, c.y + 5.0)], s);
        }
        TransformMode::ScaleAroundRelativeCenter => {
            painter.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x - 2.0, c.y)], s);
            painter.line_segment([Pos2::new(c.x + 2.0, c.y), Pos2::new(c.x + 5.0, c.y)], s);
            painter.circle_filled(c, 1.5, col);
            painter.line_segment([Pos2::new(c.x, c.y - 5.0), Pos2::new(c.x, c.y - 2.0)], s);
            painter.line_segment([Pos2::new(c.x - 2.5, c.y - 3.0), Pos2::new(c.x, c.y - 5.0)], s);
            painter.line_segment([Pos2::new(c.x + 2.5, c.y - 3.0), Pos2::new(c.x, c.y - 5.0)], s);
            painter.line_segment([Pos2::new(c.x, c.y + 5.0), Pos2::new(c.x, c.y + 2.0)], s);
            painter.line_segment([Pos2::new(c.x - 2.5, c.y + 3.0), Pos2::new(c.x, c.y + 5.0)], s);
            painter.line_segment([Pos2::new(c.x + 2.5, c.y + 3.0), Pos2::new(c.x, c.y + 5.0)], s);
        }
    }
}
