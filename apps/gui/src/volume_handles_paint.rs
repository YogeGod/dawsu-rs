//! Pure egui painting routines for Cubase-style Volume/Velocity smart handles:
//! Pass 1 translucent ghost bars, Option A dashed pivot/mean guides + floating HUD pill,
//! and minimal vector glyphs for all 8 vertical transform modes.

use crate::volume_handles::{ActiveDrag, Config, OverlayGeometry};
use dawsu_editor::volume_transform::{TransformMode, ValueBounds, hud_readout};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke};

/// The colors of the handles and the guides, from the scheme in use.
pub(crate) struct Look {
    /// The guides: the accent, readable on the lane.
    pub line: Color32,
    /// The pivot, and what Alt changes.
    pub alt: Color32,
    pub box_fill: Color32,
    pub box_edge: Color32,
    pub pill: Color32,
    pub pill_edge: Color32,
    pub pill_lit: Color32,
    /// The accent on a lit pill, on the readout, and on the rail and the Alt chip.
    pub lit_ink: Color32,
    pub pill_ink: Color32,
    pub rail_ink: Color32,
    pub rail: Color32,
    pub icon: Color32,
}

impl Look {
    pub fn of(p: &crate::theme::Palette) -> Self {
        let (pill_lit, _, lit_ink) = crate::ribbon::active_face(p);
        Self {
            line: p.accent_text_on(p.volume),
            alt: p.warning,
            box_fill: p.hit_selection_text(p.volume).gamma_multiply(0.08),
            box_edge: p.hit_selection_text(p.volume).gamma_multiply(0.65),
            pill: p.chrome,
            pill_edge: p.selected,
            pill_lit,
            lit_ink,
            pill_ink: p.accent_text_on(p.chrome),
            rail_ink: p.accent_text(),
            rail: p.panel,
            icon: p.secondary,
        }
    }
}

pub(crate) const GHOST_FILL: Color32 = Color32::from_rgba_premultiplied(36, 36, 36, 36);

pub(crate) fn paint_pivot_guide(
    painter: &egui::Painter,
    drag: &ActiveDrag,
    geom: &OverlayGeometry,
    cfg: &Config<'_>,
    x_of: &impl Fn(f64) -> f32,
    y_of: &impl Fn(f32) -> f32,
    look: &Look,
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
            dashed_line(painter, p_left, p_right, Stroke::new(1.5, look.line), 5.0, 4.0);
            painter.circle_filled(p_right, 4.0, look.alt);
        }
        TransformMode::TiltRight => {
            let left_v = drag.originals.first().map_or(mean, |o| f64::from(o.2));
            let right_v = drag.originals.last().map_or(mean, |o| f64::from(o.2));
            let ax = x_of(drag.t_min).clamp(x0, x1);
            let rx = x_of(drag.t_max).clamp(x0, x1);
            let p_left = Pos2::new(ax, y_of(clamp_v(left_v)));
            let p_right = Pos2::new(rx, y_of(clamp_v(right_v + drag.last_delta_v)));
            dashed_line(painter, p_left, p_right, Stroke::new(1.5, look.line), 5.0, 4.0);
            painter.circle_filled(p_left, 4.0, look.alt);
        }
        TransformMode::CompressLeft | TransformMode::CompressRight | TransformMode::ScaleAroundRelativeCenter => {
            let y = y_of(mean as f32);
            dashed_line(painter, Pos2::new(x0, y), Pos2::new(x1, y), Stroke::new(1.5, look.alt), 5.0, 4.0);
        }
        TransformMode::ScaleAroundAbsoluteCenter => {
            let y = y_of(bounds.abs_center as f32);
            dashed_line(painter, Pos2::new(x0, y), Pos2::new(x1, y), Stroke::new(1.5, look.line), 5.0, 4.0);
        }
        TransformMode::ScaleVertically => {
            let y = y_of(bounds.floor as f32);
            dashed_line(painter, Pos2::new(x0, y), Pos2::new(x1, y), Stroke::new(1.5, look.line), 5.0, 4.0);
        }
        TransformMode::MoveVertically => {
            let y = y_of(clamp_v(mean + drag.last_delta_v));
            dashed_line(painter, Pos2::new(x0, y), Pos2::new(x1, y), Stroke::new(1.5, look.line), 5.0, 4.0);
        }
    }
}

pub(crate) fn paint_alt_chip(painter: &egui::Painter, box_rect: Rect, alt: bool, look: &Look) {
    let chip_rect = Rect::from_min_size(Pos2::new(box_rect.left() + 6.0, box_rect.bottom() - 20.0), egui::vec2(114.0, 16.0));
    let chip_border = if alt { look.rail_ink } else { look.pill_edge };
    let chip_ink = if alt { look.rail_ink } else { look.icon };
    painter.rect_filled(chip_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), look.rail);
    painter.rect_stroke(chip_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), Stroke::new(1.0, chip_border), egui::StrokeKind::Inside);
    painter.text(chip_rect.center(), Align2::CENTER_CENTER, "Alt: Compress / Rel", FontId::proportional(9.5), chip_ink);
}

#[expect(clippy::too_many_arguments, reason = "the pill needs the drag, its place and the look")]
pub(crate) fn paint_hud_pill(
    ui: &egui::Ui,
    painter: &egui::Painter,
    drag: &ActiveDrag,
    geom: &OverlayGeometry,
    lane: Rect,
    bounds: ValueBounds,
    suffix: &str,
    look: &Look,
) {
    let text = hud_readout(drag.last_mode, drag.last_delta_v, bounds, suffix);
    let galley = ui.painter().layout_no_wrap(text, crate::theme::semibold(11.5), Color32::WHITE);
    let hud_w = galley.size().x + 14.0;
    let hud_h = 22.0;
    let y = (geom.box_rect.bottom() - hud_h - 4.0).clamp(lane.top() + 4.0, (lane.bottom() - hud_h - 4.0).max(lane.top() + 4.0));
    let x = if !geom.narrow && geom.box_rect.width() >= hud_w + 38.0 {
        geom.box_rect.left() + 6.0
    } else if geom.box_rect.right() + 6.0 + hud_w <= lane.right() - 4.0 {
        geom.box_rect.right() + 6.0
    } else {
        (geom.box_rect.left() - hud_w - 6.0).max(lane.left() + 4.0)
    };
    let max_x = (lane.right() - hud_w - 4.0).max(lane.left() + 4.0);
    let rect = Rect::from_min_size(Pos2::new(x.clamp(lane.left() + 4.0, max_x), y), egui::vec2(hud_w, hud_h));
    painter.rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), look.pill);
    painter.rect_stroke(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), Stroke::new(1.0, look.pill_ink), egui::StrokeKind::Inside);
    painter.galley(Pos2::new(rect.left() + 7.0, rect.center().y - galley.size().y * 0.5), galley, Color32::WHITE);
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
