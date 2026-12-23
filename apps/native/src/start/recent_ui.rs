//! The start screen's Recent list: a chip per recent map (name, difficulty, HS badge), dimmed
//! while the worker checks it, with Locate… for a map that moved.

use super::{draw_hs_badge, layout, recent, recent_map_name};
use crate::theme::RADIUS_SMALL;
use dawsu_application::Application;
use eframe::egui::{self, RichText};
use std::path::PathBuf;

/// The Recent heading and its entries, at most three rows high (more scroll inside).
pub(super) fn recent(ui: &mut egui::Ui, app: &mut Application, start_home: &mut bool, items: &[recent::Row], busy: bool, col_w: f32) {
    let p = crate::theme::palette();
    if items.is_empty() {
        return;
    }
    ui.add_space(16.0);
    ui.label(RichText::new("Recent").size(14.0).family(crate::theme::semi_family()).color(p.text));
    ui.add_space(10.0);
    let gap = layout::RECENT_GAP;
    let cols = layout::recent_cols(col_w);
    let cell_w = ((col_w - gap * (cols - 1) as f32) / cols as f32).floor();
    // At most three rows; more scroll inside, so Recent never starves the Songs card list.
    let rows_h = layout::recent_rows_height(items.len(), col_w);
    let scroll = egui::ScrollArea::vertical().id_salt("start-recent").min_scrolled_height(rows_h).max_height(rows_h).auto_shrink([false, true]);
    scroll.show(ui, |ui| recent_rows(ui, app, start_home, items, busy, cols, cell_w));
}

/// The Recent entries, `cols` per row, each `cell_w` wide.
fn recent_rows(ui: &mut egui::Ui, app: &mut Application, start_home: &mut bool, items: &[recent::Row], busy: bool, cols: usize, cell_w: f32) {
    const FAMILY_TINTS: [egui::Color32; 5] = [
        egui::Color32::from_rgb(0xe2, 0x8d, 0xd1),
        egui::Color32::from_rgb(0x62, 0xd6, 0xcf),
        egui::Color32::from_rgb(0x9c, 0x9c, 0xfc),
        egui::Color32::from_rgb(0xf1, 0xad, 0x67),
        egui::Color32::from_rgb(0xa7, 0xd6, 0x7d),
    ];
    let p = crate::theme::palette();
    let gap = layout::RECENT_GAP;
    ui.set_width(cols as f32 * (cell_w + gap) - gap);
    for (row_idx, chunk) in items.chunks(cols).enumerate() {
        if row_idx > 0 {
            ui.add_space(gap);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (i, recent::Row { path, hs, missing, checking }) in chunk.iter().enumerate() {
                let idx = row_idx * cols + i;
                let (name, difficulty) = recent_map_name(&path.to_string_lossy());
                let missing = *missing;
                let locate_w = if missing { 62.0 } else { 0.0 };
                let locate_gap = if missing { 6.0 } else { 0.0 };
                let chip_w = (cell_w - locate_w - locate_gap).max(120.0);
                let enabled = !busy && !missing && !checking;
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(chip_w, 40.0), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
                let hovered = enabled && resp.hovered();
                let fill = if hovered { p.chrome } else { p.panel };
                let stroke = egui::Stroke::new(1.0, if hovered { p.muted } else { p.border });
                let painter = ui.painter();
                painter.rect(rect, egui::CornerRadius::same(RADIUS_SMALL), fill, stroke, egui::StrokeKind::Inside);
                let mut x = rect.left() + 12.0;
                let icon_sz = 14.0;
                if let Some(tex) = crate::chrome::icon(ui.ctx(), "AudioWaveform") {
                    let ir = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - icon_sz * 0.5), egui::Vec2::splat(icon_sz));
                    let tint = if missing || *checking { p.disabled } else { FAMILY_TINTS[idx % FAMILY_TINTS.len()] };
                    painter.image(tex.id(), ir, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
                }
                x += icon_sz + 8.0;
                let hs_space = if *hs { 32.0 } else { 0.0 };
                let max_x = (rect.right() - 10.0 - hs_space).max(x);
                let clip = egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(max_x, rect.bottom()));
                let name_color = if missing || *checking { p.muted } else { p.text };
                let name_g = painter.layout_no_wrap(name, crate::theme::semibold(12.5), name_color);
                painter.with_clip_rect(clip).galley(egui::pos2(x, rect.center().y - name_g.size().y * 0.5), name_g.clone(), name_color);
                let dx = x + name_g.size().x + 6.0;
                if !difficulty.is_empty() && dx < max_x {
                    let diff_g = painter.layout_no_wrap(difficulty, egui::FontId::proportional(12.0), p.muted);
                    painter.with_clip_rect(clip).galley(egui::pos2(dx, rect.center().y - diff_g.size().y * 0.5), diff_g, p.muted);
                }
                if *hs {
                    draw_hs_badge(painter, rect.right() - 34.0, rect.center().y);
                }
                if enabled && resp.on_hover_text(dawsu_foundation::display_path(path)).clicked() {
                    app.request_open(path.clone());
                    *start_home = false;
                }
                if missing {
                    ui.add_space(locate_gap - gap);
                    let (lr, lresp) = ui.allocate_exact_size(egui::vec2(locate_w, 40.0), if !busy { egui::Sense::click() } else { egui::Sense::hover() });
                    let lhov = !busy && lresp.hovered();
                    let lfill = if lhov { p.hover } else { p.control };
                    let lstroke = egui::Stroke::new(1.0, if lhov { p.muted } else { p.border });
                    ui.painter().rect(lr, egui::CornerRadius::same(RADIUS_SMALL), lfill, lstroke, egui::StrokeKind::Inside);
                    let link = if lhov { p.text } else { p.muted };
                    let lg = ui.painter().layout_no_wrap("Locate…".into(), egui::FontId::proportional(11.0), link);
                    ui.painter().galley(egui::pos2(lr.center().x - lg.size().x * 0.5, lr.center().y - lg.size().y * 0.5), lg, link);
                    let project = dawsu_application::project_file::is_project_file(path);
                    let tip = if project { "This project moved: find the file" } else { "This map moved: find its new folder" };
                    let clicked = lresp.on_hover_text(tip).clicked() && !busy;
                    if clicked && project {
                        let dialog = rfd::FileDialog::new().set_title("Find the moved project").add_filter("dawsu! project", &["dawsuhs"]);
                        if let Some(file) = dialog.pick_file() {
                            app.update_preferences(|p| p.recent.retain(|known| known != path));
                            app.request_open(file);
                            *start_home = false;
                        }
                    } else if clicked && let Some(folder) = rfd::FileDialog::new().set_title("Find the moved mapset folder").pick_folder() {
                        match app.relink_moved_mapset(path, Some(&folder)) {
                            Ok(relinked) => {
                                app.request_open(PathBuf::from(relinked.new_path));
                                *start_home = false;
                            }
                            Err(error) => app.set_error(Some(error)),
                        }
                    }
                }
            }
        });
    }
}
