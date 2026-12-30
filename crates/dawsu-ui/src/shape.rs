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
mod tests {
    use super::*;

    #[test]
    fn squircle_buttons_stay_inside_rect_and_are_convex() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(100.0, 30.0));
        let left_only = CornerRadius { nw: crate::theme::RADIUS_SMALL, ne: 0, sw: crate::theme::RADIUS_SMALL, se: 0 };
        let right_only = CornerRadius { nw: 0, ne: crate::theme::RADIUS_SMALL, sw: 0, se: crate::theme::RADIUS_SMALL };
        for (radius, inset, min_pts) in [(crate::theme::CONTROL, 0.0, 16), (crate::theme::CONTROL, 0.5, 16), (left_only, 0.0, 10), (right_only, 0.0, 10)] {
            let inner = rect.shrink(inset);
            let pts = squircle_points(inner, radius, inset);
            assert!(pts.len() >= min_pts, "rounded squircle has smooth corners: {}", pts.len());
            let bounds = egui::Rect::from_points(&pts);
            assert!((bounds.left() - inner.left()).abs() < 0.01);
            assert!((bounds.right() - inner.right()).abs() < 0.01);
            assert!((bounds.top() - inner.top()).abs() < 0.01);
            assert!((bounds.bottom() - inner.bottom()).abs() < 0.01);
            // Clockwise winding in screen coordinates (+x right, +y down): every cross product >= 0.
            for i in 0..pts.len() {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                let c = pts[(i + 2) % pts.len()];
                let cross = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
                assert!(cross >= -1e-4, "squircle must be convex at vertex {i}: cross={cross}");
            }
        }
    }
}
