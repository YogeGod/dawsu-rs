use egui::{Color32, CornerRadius};

/// Paints a filled and/or inside-stroked continuous-corner squircle (superellipse corners).
pub fn squircle(painter: &egui::Painter, rect: egui::Rect, radius: CornerRadius, fill: Color32, stroke: egui::Stroke) {
    let has_stroke = stroke.width > 0.0 && stroke.color != Color32::TRANSPARENT;
    if fill == Color32::TRANSPARENT && !has_stroke {
        return;
    }
    let inset = if has_stroke { stroke.width * 0.5 } else { 0.0 };
    let inner = rect.shrink(inset);
    if !inner.is_positive() {
        return;
    }
    let points = squircle_points(inner, radius, inset);
    painter.add(egui::epaint::PathShape::convex_polygon(points, fill, if has_stroke { stroke } else { egui::Stroke::NONE }));
}

/// Paints a filled squircle.
pub fn squircle_filled(painter: &egui::Painter, rect: egui::Rect, radius: CornerRadius, fill: Color32) {
    squircle(painter, rect, radius, fill, egui::Stroke::NONE);
}

/// Paints an inside-stroked squircle outline.
pub fn squircle_stroke(painter: &egui::Painter, rect: egui::Rect, radius: CornerRadius, stroke: egui::Stroke) {
    squircle(painter, rect, radius, Color32::TRANSPARENT, stroke);
}

/// Clockwise polygon vertices for a continuous-corner squircle inside `rect`.
fn squircle_points(rect: egui::Rect, radius: CornerRadius, inset: f32) -> Vec<egui::Pos2> {
    const EXP: f32 = 2.0 / 3.6;
    const EXTENT: f32 = 1.55;
    const SEGMENTS: usize = 8;
    let max_e = (rect.width() * 0.5).min(rect.height() * 0.5);
    let corner_e = |r: u8| -> f32 { if r == 0 { 0.0 } else { ((f32::from(r) - inset).max(0.0) * EXTENT).min(max_e) } };
    let mut pts = Vec::with_capacity(4 * (SEGMENTS + 1));
    let mut push = |p: egui::Pos2| {
        if pts.last().is_none_or(|prev: &egui::Pos2| prev.distance_sq(p) > 1e-4) {
            pts.push(p);
        }
    };
    let add_corner = |push: &mut dyn FnMut(egui::Pos2), e: f32, sharp: egui::Pos2, pivot: egui::Pos2, map: &dyn Fn(f32, f32) -> egui::Pos2| {
        if e <= 0.05 {
            push(sharp);
            return;
        }
        for i in 0..=SEGMENTS {
            let theta = std::f32::consts::FRAC_PI_2 * (i as f32 / SEGMENTS as f32);
            let s = theta.sin().max(0.0).powf(EXP) * e;
            let c = theta.cos().max(0.0).powf(EXP) * e;
            let off = map(c, s);
            push(egui::pos2(pivot.x + off.x, pivot.y + off.y));
        }
    };
    let ne = corner_e(radius.ne);
    add_corner(&mut push, ne, rect.right_top(), egui::pos2(rect.right() - ne, rect.top() + ne), &|c, s| egui::pos2(s, -c));
    let se = corner_e(radius.se);
    add_corner(&mut push, se, rect.right_bottom(), egui::pos2(rect.right() - se, rect.bottom() - se), &|c, s| egui::pos2(c, s));
    let sw = corner_e(radius.sw);
    add_corner(&mut push, sw, rect.left_bottom(), egui::pos2(rect.left() + sw, rect.bottom() - sw), &|c, s| egui::pos2(-s, c));
    let nw = corner_e(radius.nw);
    add_corner(&mut push, nw, rect.left_top(), egui::pos2(rect.left() + nw, rect.top() + nw), &|c, s| egui::pos2(-c, -s));
    if pts.len() > 2 && pts.first().unwrap().distance_sq(*pts.last().unwrap()) <= 1e-4 {
        pts.pop();
    }
    pts
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-ui/unit/shape.rs"]
mod tests;
