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
