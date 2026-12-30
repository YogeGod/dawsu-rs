//! Grid controls and a live sample using the same paint paths as the editor.

use super::{ColorConfig, Hsb, Row, hex_to_hsb, hsb_to_hex, native_palette, parse_css_color, row_start_hsb};
use crate::grid::{self, Kind, Mark};
use crate::theme::DARK;
use eframe::egui::{self, Color32, Stroke};

pub(super) fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

pub(super) fn background(config: &ColorConfig, resolved: Color32) -> Color32 {
    // Obsidian's drum lanes have their own blue-grey hue. A user scheme takes priority.
    if config.scheme != "obsidian" || config.rows.contains_key("scheme") {
        return resolved;
    }
    let Some(bg) = config.rows.get("gridBg") else { return DARK.grid_bg };
    let h = hex_to_hsb(&hex(DARK.grid_bg)).h;
    parse_css_color(&hsb_to_hex(Hsb { h, ..*bg }, None)).unwrap_or(resolved)
}

pub(super) fn initial(row: &Row, config: &ColorConfig) -> Hsb {
    match row.id {
        "gridBg" => hex_to_hsb(&hex(native_palette(config).grid_bg)),
        "gridLines" => {
            let editor = grid::editor_palette(&native_palette(config));
            hex_to_hsb(&hex(editor.grid_bg.lerp_to_gamma(editor.grid_bar, 1. / 0.94)))
        }
        _ => row_start_hsb(row, &config.scheme),
    }
}

pub(super) fn preview(ui: &mut egui::Ui, config: &ColorConfig, app: &mut dawsu_application::Application) {
    let mut stable = app.preferences().stable_snap_colors;
    if crate::chrome::switch_row(ui, &mut stable, "osu!stable snap colors", true)
        .on_hover_text("Color the ruler and grid by beat division in Hitsounds and Drums. Applies to every map and color scheme.")
        .changed()
    {
        app.update_preferences(|p| p.stable_snap_colors = stable);
        app.save_preferences();
    }
    let size = egui::vec2(ui.available_width().min(384.), 66.);
    let (area, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if !ui.is_rect_visible(area) {
        return;
    }
    let editor = grid::editor_palette(&native_palette(config));
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0., editor.grid_bg);
    let middle = egui::Rect::from_center_size(area.center(), egui::vec2(size.x, 22.));
    painter.rect_filled(middle, 0., editor.active_row);
    for y in [middle.top(), middle.bottom()] {
        painter.hline(area.x_range(), y - 0.5, Stroke::new(1., editor.grid));
    }
    let step = size.x / 32.;
    let marks: [Mark; 32] = std::array::from_fn(|i| Mark {
        x: i as f32 * step,
        kind: if i % 16 == 0 {
            Kind::Bar
        } else if i % 4 == 0 {
            Kind::Beat
        } else {
            Kind::Sub(grid::reduced_divisor(i as i64, 4))
        },
        label: None,
    });
    grid::paint_editor_lines(&painter, area, &marks, area.left(), &editor, stable);
    painter.rect_filled(area.with_min_x(area.center().x), 0., editor.cycle_tint);
    if stable {
        for mark in marks {
            let d = if let Kind::Sub(d) = mark.kind { d } else { 1 };
            let x = grid::line_center(area.left() + mark.x, painter.pixels_per_point());
            grid::paint_stable_tick(&painter, x, area.bottom() - grid::snap_tick_height(d), area.bottom(), d);
        }
    }
    let mut hits = crate::timeline_paint::DiamondBatch::for_grid(8, &painter);
    for (tick, row, volume) in [(2, 0, 60), (6, 1, 84), (10, 0, 60), (14, 2, 74), (18, 0, 60), (22, 1, 84), (26, 0, 60), (30, 2, 74)] {
        let x = hits.grid_center(area.left() + tick as f32 * step);
        let y = hits.grid_center(area.top() + 11. + row as f32 * 22.);
        hits.outlined(x, y, crate::timeline_paint::hit_diamond_radius(middle.height()), crate::theme::volume_colour(volume));
    }
    hits.finish(&painter);
    response.on_hover_text("The middle lane is active. The right half shows the cycle region.");
}
