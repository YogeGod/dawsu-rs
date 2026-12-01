//! The header row as Tauri draws it (`#editor-header`, measured in `rust/LOOK.md`): 52 px on the
//! chrome colour with the ◆ dawsu! mark, the menus in a panel-coloured pill, the map chip (title
//! and difficulty, a click lists the mapset's difficulties), the transport, then Export…, Save and
//! the three panel switches on the right, with 1 × 24 px dividers between the groups.

use crate::chrome;
use dawsu_application::{Application, view::SceneSnapshot};
use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, vec2};

/// The ◆ dawsu! mark: an accent diamond (16 px box) and the name in 18 px semibold.
pub fn brand(ui: &mut egui::Ui) {
    ui.scope(brand_inner);
}

fn brand_inner(ui: &mut egui::Ui) {
    let p = crate::theme::palette();
    ui.spacing_mut().item_spacing.x = 0.0;
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    let c = rect.center();
    let r = 8.0;
    ui.painter().add(egui::Shape::convex_polygon(vec![egui::pos2(c.x, c.y - r), egui::pos2(c.x + r, c.y), egui::pos2(c.x, c.y + r), egui::pos2(c.x - r, c.y)], p.accent, egui::Stroke::NONE));
    ui.add_space(6.0);
    ui.label(RichText::new("dawsu!").size(18.0).family(crate::theme::semi_family()).color(p.text));
}

/// The map chip: the song title and the difficulty in a pill, on black; a click lists the mapset's
/// difficulties and opens the one picked.
pub fn map_chip(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>) {
    let p = crate::theme::palette();
    let Some(scene) = scene else { return };
    let title = if scene.map_title.is_empty() { scene.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { scene.map_title.clone() };
    let font = crate::theme::medium(13.0);
    let title_g = ui.painter().layout_no_wrap(title, font.clone(), p.text);
    let version_g = ui.painter().layout_no_wrap(scene.version.clone(), egui::FontId::new(13.0, egui::FontFamily::Proportional), p.text);
    let width = 12.0 + title_g.size().x + 8.0 + version_g.size().x + 16.0 + 8.0 + 14.0 + 10.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), if response.hovered() { p.control } else { chrome::WELL });
    let mut x = rect.left() + 12.0;
    painter.galley(egui::pos2(x, rect.center().y - title_g.size().y / 2.0), title_g.clone(), p.text);
    x += title_g.size().x + 8.0;
    let pill = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 11.0), vec2(version_g.size().x + 16.0, 22.0));
    painter.rect_filled(pill, CornerRadius::same(11), p.selected);
    painter.galley(egui::pos2(pill.left() + 8.0, pill.center().y - version_g.size().y / 2.0), version_g, p.text);
    if let Some(chevron) = chrome::icon(ui.ctx(), "ChevronDown") {
        let r = egui::Rect::from_center_size(egui::pos2(rect.right() - 17.0, rect.center().y), vec2(14.0, 14.0));
        painter.image(chevron.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), p.secondary);
    }
    let response = response.on_hover_text("Difficulty");
    egui::Popup::menu(&response).show(|ui| {
        for difficulty in &scene.difficulties {
            let name = difficulty.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let version = name.rfind('[').map_or(name.clone(), |i| name[i + 1..].trim_end_matches(']').to_string());
            let current = *difficulty == scene.path;
            if ui.radio(current, version).clicked() && !current {
                app.request_open(difficulty.clone());
                ui.close();
            }
        }
    });
}

/// What the right end of the header asks for.
#[derive(Default)]
pub struct Right {
    pub export: bool,
}

/// Export… (filled with the accent), Save, and the Browser, Inspector and Volume-and-Mixer
/// switches, laid out right to left.
pub fn right(ui: &mut egui::Ui, app: &mut Application, mixer_open: &mut bool) -> Right {
    let p = crate::theme::palette();
    let mut asked = Right::default();
    let open = app.document().is_some();
    let prefs = app.preferences().clone();
    for (name, on, tip, which) in [("Sliders", *mixer_open, "Volume and Mixer", 2), ("PanelRight", prefs.show_inspector, "Inspector", 1), ("PanelLeft", prefs.show_browser, "Browser", 0)] {
        if chrome::icon_button(ui, name, vec2(32.0, 32.0), 16.0, Color32::TRANSPARENT, p.selected, on, p.text).on_hover_text(tip).clicked() {
            match which {
                0 => {
                    app.update_preferences(|pr| pr.show_browser = !on);
                    app.save_preferences();
                }
                1 => {
                    app.update_preferences(|pr| pr.show_inspector = !on);
                    app.save_preferences();
                }
                _ => *mixer_open = !on,
            }
        }
        ui.add_space(4.0 - ui.spacing().item_spacing.x);
    }
    ui.add_space(8.0);
    chrome::divider(ui);
    ui.add_space(8.0);
    ui.add_enabled_ui(open, |ui| {
        let save = chrome::pill(ui, chrome::Pill { height: 32.0, icon_size: 15.0, semibold: true, ..chrome::Pill::new(Some("Save"), "Save", false) });
        if save.on_hover_text("Save the difficulty (Ctrl+S)").clicked() {
            app.command("save");
        }
    });
    ui.add_space(8.0);
    chrome::divider(ui);
    ui.add_space(8.0);
    // Export…: the accent fill with dark ink, as Tauri's primary button.
    let font = crate::theme::semibold(13.0);
    let g = ui.painter().layout_no_wrap("Export…".into(), font, p.accent_ink);
    let (rect, response) = ui.allocate_exact_size(vec2(12.0 + 15.0 + 6.0 + g.size().x + 12.0, 32.0), if open { Sense::click() } else { Sense::hover() });
    let fill = if !open { p.control } else if response.hovered() { p.focus } else { p.accent };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    if let Some(t) = chrome::icon(ui.ctx(), "Export") {
        let r = egui::Rect::from_min_size(egui::pos2(rect.left() + 12.0, rect.center().y - 7.5), vec2(15.0, 15.0));
        ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), p.accent_ink);
    }
    ui.painter().galley(egui::pos2(rect.left() + 33.0, rect.center().y - g.size().y / 2.0), g, p.accent_ink);
    if response.on_hover_text("Export… (copy the hitsounds into the mapset's other difficulties)").clicked() {
        asked.export = true;
    }
    asked
}
