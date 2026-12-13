//! The folder tree: where browsing starts (the place's root) and the folders under it that hold
//! audio, folded until opened. Picking a folder shows its samples (and its subfolders' samples
//! unless "This folder only" is on).

use dawsu_application::media_pool_wave::FolderNode;
use eframe::egui::{self, CornerRadius, FontId, Sense};
use std::collections::BTreeSet;

/// Draws `root` (named `root_name`) and its open folders. Returns the folder picked this frame:
/// `Some(None)` for the root, `Some(Some(path))` for a folder.
pub(crate) fn show(ui: &mut egui::Ui, root: &FolderNode, root_name: &str, current: Option<&str>, expanded: &mut BTreeSet<String>) -> Option<Option<String>> {
    let mut picked = None;
    ui.spacing_mut().item_spacing.y = 1.0;
    let current = current.filter(|c| !c.is_empty());
    if row(ui, root_name, root.file_count, 0, None, current.is_none()).1 {
        picked = Some(None);
    }
    for child in &root.children {
        node(ui, child, 1, current, expanded, &mut picked);
    }
    picked
}

fn node(ui: &mut egui::Ui, n: &FolderNode, depth: usize, current: Option<&str>, expanded: &mut BTreeSet<String>, picked: &mut Option<Option<String>>) {
    let open = expanded.contains(&n.path);
    let arrow = if n.children.is_empty() { None } else { Some(open) };
    let selected = current.is_some_and(|c| c.eq_ignore_ascii_case(&n.path));
    let (arrow_clicked, row_clicked) = row(ui, &n.name, n.file_count, depth, arrow, selected);
    if arrow_clicked || (row_clicked && !open && !n.children.is_empty()) {
        if open && arrow_clicked {
            expanded.remove(&n.path);
        } else {
            expanded.insert(n.path.clone());
        }
    }
    if row_clicked {
        *picked = Some(Some(n.path.clone()));
    }
    if expanded.contains(&n.path) {
        for child in &n.children {
            node(ui, child, depth + 1, current, expanded, picked);
        }
    }
}

/// One tree line. Returns (arrow clicked, row clicked).
fn row(ui: &mut egui::Ui, name: &str, count: usize, depth: usize, arrow: Option<bool>, selected: bool) -> (bool, bool) {
    let p = crate::theme::palette();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 20.0), Sense::click());
    let fill = if selected {
        p.selected
    } else if resp.hovered() {
        p.hover
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill);
    let indent = rect.left() + 4.0 + depth as f32 * 12.0;
    let arrow_rect = egui::Rect::from_min_size(egui::pos2(indent, rect.top()), egui::vec2(12.0, rect.height()));
    let mut arrow_clicked = false;
    if let Some(open) = arrow {
        let a = ui.interact(arrow_rect, resp.id.with("arrow"), Sense::click());
        // A painted triangle: the UI font has no small arrow glyphs.
        let c = egui::pos2(arrow_rect.left() + 5.0, rect.center().y);
        let pts = if open {
            vec![c + egui::vec2(-3.5, -2.0), c + egui::vec2(3.5, -2.0), c + egui::vec2(0.0, 2.5)]
        } else {
            vec![c + egui::vec2(-2.0, -3.5), c + egui::vec2(2.5, 0.0), c + egui::vec2(-2.0, 3.5)]
        };
        ui.painter().add(egui::Shape::convex_polygon(pts, p.muted, egui::Stroke::NONE));
        a.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if open { format!("Fold {name}") } else { format!("Open {name}") }));
        arrow_clicked = a.clicked();
    }
    let ink = if selected { p.text } else { p.secondary };
    let count_g = ui.painter().layout_no_wrap(count.to_string(), FontId::monospace(10.0), p.muted);
    let x = arrow_rect.right() + 2.0;
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), FontId::proportional(11.5), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - x - count_g.size().x - 10.0).max(20.0));
    let g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(egui::pos2(x, rect.center().y - g.size().y * 0.5), g, ink);
    ui.painter().galley(egui::pos2(rect.right() - count_g.size().x - 4.0, rect.center().y - count_g.size().y * 0.5), count_g, p.muted);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, format!("Folder {name}")));
    (arrow_clicked, resp.clicked() && !arrow_clicked)
}
