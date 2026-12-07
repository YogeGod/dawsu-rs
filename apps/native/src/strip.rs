//! The Base and difficulty strip above the timeline (Tauri `BaseDiffStrip.svelte`): Base, then a
//! tab per difficulty of the mapset (the open one outlined in the accent; a click opens another),
//! and Capture, Apply and Apply all (while the Shared Base is on) and Base Studio… at the right
//! end. 33 px on the panel colour.
//!
//! Not here yet: the per-difficulty matched counts on the tabs, which read the Base file.

use dawsu_application::view::SceneSnapshot;
use eframe::egui::{self, Color32, CornerRadius, FontId, Sense, Stroke, vec2};
use std::path::PathBuf;

pub enum Ask {
    Open(PathBuf),
    Studio,
    Capture,
    Apply,
    ApplyAll,
}

/// A difficulty's tab label: the version in the file name's brackets (Tauri `diffLabel`).
pub fn label(path: &std::path::Path) -> String {
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    match (name.rfind('['), name.rfind(']')) {
        (Some(a), Some(b)) if b > a => name[a + 1..b].to_string(),
        _ => name,
    }
}

fn tab(ui: &mut egui::Ui, text: &str, active: bool, dot: bool, tip: &str) -> bool {
    let p = crate::theme::palette();
    let ink = if active { p.text } else { p.secondary };
    // Tauri's active tab and Base are semibold.
    let font = if active || dot { crate::theme::semibold(11.0) } else { FontId::proportional(11.0) };
    let g = ui.painter().layout_no_wrap(text.to_string(), font, ink);
    let lead = if dot { 15.0 } else { 9.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(lead + g.size().x + 9.0, 28.0), Sense::click());
    let fill = if active {
        Color32::from_rgba_unmultiplied(88, 166, 255, 36)
    } else if response.hovered() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(rect, CornerRadius::same(4), fill, Stroke::new(1.0, if active { p.accent } else { Color32::TRANSPARENT }), egui::StrokeKind::Inside);
    if dot {
        ui.painter().circle_filled(egui::pos2(rect.left() + 12.0, rect.center().y), 3.0, p.secondary);
    }
    ui.painter().galley(egui::pos2(rect.left() + lead + if dot { 3.0 } else { 0.0 }, rect.center().y - g.size().y / 2.0), g, ink);
    response.on_hover_text(tip).clicked()
}

pub fn show(ui: &mut egui::Ui, scene: &SceneSnapshot, busy: bool, base_on: bool, matched: &std::collections::HashMap<PathBuf, usize>) -> Option<Ask> {
    let p = crate::theme::palette();
    let mut ask = None;
    egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 10, right: 10, top: 2, bottom: 3 }).show(ui, |ui| {
        ui.set_height(28.0);
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if tab(ui, "Base", false, true, "Open Shared Base Studio") {
                    ask = Some(Ask::Studio);
                }
                ui.add_space(2.0);
                let (sep, _) = ui.allocate_exact_size(vec2(1.0, 14.0), Sense::hover());
                ui.painter().rect_filled(sep, 0.0, p.border);
                ui.add_space(2.0);
                for path in &scene.difficulties {
                    let current = *path == scene.path;
                    let name = label(path);
                    let display = match matched.get(path) {
                        Some(&count) if base_on => format!("{name} ({count})"),
                        _ => name.clone(),
                    };
                    let tip = match matched.get(path) {
                        Some(&count) if base_on => format!("{name} · {count} matched with Base"),
                        _ => name,
                    };
                    if tab(ui, &display, current, false, &tip) && !current {
                        ask = Some(Ask::Open(path.clone()));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button = |text: &str| {
                        egui::Button::new(egui::RichText::new(text).size(11.0).color(p.text))
                            .fill(p.panel)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(4)
                            .min_size(vec2(0.0, 28.0))
                    };
                    if ui.add(button("Base Studio…")).on_hover_text("Open Shared Base rules, overrides & volume curve").clicked() {
                        ask = Some(Ask::Studio);
                    }
                    if base_on {
                        if ui.add(button("Apply all")).on_hover_text("Apply Shared Base to every difficulty in the mapset").clicked() {
                            ask = Some(Ask::ApplyAll);
                        }
                        if ui.add(button("Apply")).on_hover_text("Apply Shared Base to the open difficulty").clicked() {
                            ask = Some(Ask::Apply);
                        }
                    }
                    if ui.add(button("Capture")).on_hover_text("Capture this difficulty's hitsounds into the Shared Base").clicked() {
                        ask = Some(Ask::Capture);
                    }
                });
            });
        });
    });
    ask
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tab_is_named_by_the_difficulty() {
        assert_eq!(super::label(std::path::Path::new("E:/S/Plini - Pan (Stravez0r) [Dignity].osu")), "Dignity");
        assert_eq!(super::label(std::path::Path::new("E:/S/odd.osu")), "odd");
    }
}
