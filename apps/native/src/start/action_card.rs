//! The start screen's action cards (Open map…, Open from osu!, …): icon, title and detail.

use eframe::egui;

pub(super) enum ActionIcon {
    Bundled(&'static str),
    Link,
}

fn paint_link_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let s = egui::Stroke::new(1.8, color);
    let c = rect.center();
    let r = rect.height() * 0.22;
    let lx = c.x - rect.width() * 0.19;
    let rx = c.x + rect.width() * 0.19;
    // Left half-capsule (open on right) + right half-capsule (open on left) + center bridge.
    let mut left_pts = Vec::with_capacity(9);
    let mut right_pts = Vec::with_capacity(9);
    for i in 0..=8 {
        let a = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 8.0);
        left_pts.push(egui::pos2(lx + a.cos() * r, c.y + a.sin() * r));
        let b = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 8.0);
        right_pts.push(egui::pos2(rx + b.cos() * r, c.y + b.sin() * r));
    }
    left_pts.insert(0, egui::pos2(lx + r * 0.65, c.y + r));
    left_pts.push(egui::pos2(lx + r * 0.65, c.y - r));
    right_pts.insert(0, egui::pos2(rx - r * 0.65, c.y - r));
    right_pts.push(egui::pos2(rx - r * 0.65, c.y + r));
    painter.add(egui::Shape::line(left_pts, s));
    painter.add(egui::Shape::line(right_pts, s));
    painter.line_segment([egui::pos2(lx + r * 0.35, c.y), egui::pos2(rx - r * 0.35, c.y)], s);
}

pub(super) fn action_card_height(ui: &egui::Ui, width: f32, title: &str, detail: &str) -> f32 {
    let p = crate::theme::palette();
    let text_w = (width - 11.0 * 2.0 - 20.0 - 10.0).max(60.0);
    let title_g = ui.painter().layout(title.to_string(), crate::theme::semibold(13.0), p.text, text_w);
    let detail_g = ui.painter().layout(detail.to_string(), egui::FontId::proportional(12.0), p.secondary, text_w);
    (title_g.size().y + 4.0 + detail_g.size().y + 20.0).max(64.0)
}

pub(super) fn action_card(ui: &mut egui::Ui, width: f32, min_height: f32, icon: ActionIcon, title: &str, detail: &str, enabled: bool) -> bool {
    let p = crate::theme::palette();
    let pad_x = 11.0;
    let pad_y = 10.0;
    let icon_sz = 20.0;
    let icon_gap = 10.0;
    let text_w = (width - pad_x * 2.0 - icon_sz - icon_gap).max(60.0);
    let title_color = if enabled { p.text } else { p.disabled };
    let detail_color = if enabled { p.secondary } else { p.disabled };
    let title_g = ui.painter().layout(title.to_string(), crate::theme::semibold(13.0), title_color, text_w);
    let detail_g = ui.painter().layout(detail.to_string(), egui::FontId::proportional(12.0), detail_color, text_w);
    let content_h = title_g.size().y + 4.0 + detail_g.size().y;
    let height = (content_h + pad_y * 2.0).max(min_height);
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, title));
    let hovered = enabled && response.hovered();
    let primary = enabled && matches!(icon, ActionIcon::Bundled("FolderOpen"));
    let fill = if hovered {
        p.hover
    } else if primary {
        p.control
    } else {
        p.chrome
    };
    let stroke = egui::Stroke::new(1.0, if hovered || primary { p.accent } else { p.major });
    let painter = ui.painter();
    painter.rect(rect, egui::CornerRadius::same(crate::theme::RADIUS_PANEL), fill, stroke, egui::StrokeKind::Inside);
    let icon_rect = egui::Rect::from_min_size(egui::pos2(rect.left() + pad_x, rect.center().y - icon_sz * 0.5), egui::Vec2::splat(icon_sz));
    let icon_tint = if primary || hovered {
        p.accent
    } else if enabled {
        p.secondary
    } else {
        p.disabled
    };
    match icon {
        ActionIcon::Bundled(name) => {
            if let Some(tex) = crate::chrome::icon(ui.ctx(), name) {
                painter.image(tex.id(), icon_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), icon_tint);
            }
        }
        ActionIcon::Link => paint_link_icon(painter, icon_rect, icon_tint),
    }
    let tx = icon_rect.right() + icon_gap;
    let ty = rect.center().y - content_h * 0.5;
    painter.galley(egui::pos2(tx, ty), title_g.clone(), title_color);
    painter.galley(egui::pos2(tx, ty + title_g.size().y + 4.0), detail_g, detail_color);
    enabled && response.clicked()
}
