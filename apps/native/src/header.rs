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
/// difficulties and opens the one picked. Clamps width to leave room for the transport and right controls.
pub fn map_chip(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, max_width: f32) {
    let p = crate::theme::palette();
    let Some(scene) = scene else { return };
    let title = if scene.map_title.is_empty() { scene.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { scene.map_title.clone() };
    let show_version = !scene.version.is_empty() && scene.version != title;
    // Reserve padding + chevron (plus version pill padding & gap when shown).
    let chrome_w = if show_version { 68.0 } else { 44.0 };
    let text_budget = (max_width - chrome_w).max(70.0);
    let version_budget = if show_version { (text_budget * 0.42).clamp(36.0, 120.0) } else { 0.0 };
    let title_budget = (text_budget - version_budget).max(34.0);
    let mut title_job = egui::text::LayoutJob::simple_singleline(title.clone(), crate::theme::medium(13.0), p.text);
    title_job.wrap = egui::text::TextWrapping::truncate_at_width(title_budget);
    let title_g = ui.fonts_mut(|f| f.layout_job(title_job));
    let version_g = show_version.then(|| {
        let mut version_job = egui::text::LayoutJob::simple_singleline(scene.version.clone(), egui::FontId::new(13.0, egui::FontFamily::Proportional), p.text);
        version_job.wrap = egui::text::TextWrapping::truncate_at_width(version_budget);
        ui.fonts_mut(|f| f.layout_job(version_job))
    });
    let version_total = version_g.as_ref().map_or(0.0, |g| 8.0 + g.size().x + 16.0);
    let width = (12.0 + title_g.size().x + version_total + 8.0 + 14.0 + 10.0).min(max_width.max(110.0));
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), if response.hovered() { p.control } else { chrome::WELL });
    let mut x = rect.left() + 12.0;
    painter.galley(egui::pos2(x, rect.center().y - title_g.size().y / 2.0), title_g.clone(), p.text);
    x += title_g.size().x;
    if let Some(version_g) = version_g {
        x += 8.0;
        let pill = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 11.0), vec2(version_g.size().x + 16.0, 22.0));
        painter.rect_filled(pill, CornerRadius::same(11), p.selected);
        painter.galley(egui::pos2(pill.left() + 8.0, pill.center().y - version_g.size().y / 2.0), version_g, p.text);
    }
    if let Some(chevron) = chrome::icon(ui.ctx(), "ChevronDown") {
        let r = egui::Rect::from_center_size(egui::pos2(rect.right() - 17.0, rect.center().y), vec2(14.0, 14.0));
        painter.image(chevron.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), p.secondary);
    }
    let tip = if scene.version.is_empty() { title } else { format!("{title} [{}]", scene.version) };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
    let response = response.on_hover_text(tip);
    egui::Popup::menu(&response).show(|ui| {
        for difficulty in &scene.difficulties {
            let version = crate::strip::label(difficulty);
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
    pub toggle_mixer: bool,
}

/// Export… (filled with the accent), Save, and the Left Inspector, Right Zone and Volume-and-Mixer
/// switches, laid out right to left.
pub fn right(ui: &mut egui::Ui, app: &mut Application, mixer_active: bool) -> Right {
    let p = crate::theme::palette();
    let mut asked = Right::default();
    let open = app.document().is_some();
    let prefs = app.preferences().clone();
    for (name, on, tip, which) in [
        ("Sliders", mixer_active, "Volume and Mixer", 2),
        ("PanelRight", prefs.show_browser, "Right Zone", 1),
        ("PanelLeft", prefs.show_inspector, "Left Inspector", 0),
    ] {
        let btn = chrome::icon_button(ui, name, vec2(32.0, 32.0), 16.0, Color32::TRANSPARENT, p.selected, on, if on { p.text } else { p.muted });
        btn.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tip));
        if btn.on_hover_text(tip).clicked() {
            match which {
                0 => {
                    app.update_preferences(|pr| pr.show_inspector = !on);
                    app.save_preferences();
                }
                1 => {
                    app.update_preferences(|pr| pr.show_browser = !on);
                    app.save_preferences();
                }
                _ => {
                    asked.toggle_mixer = true;
                }
            }
        }
        ui.add_space(4.0 - ui.spacing().item_spacing.x);
    }
    ui.add_space(8.0);
    chrome::divider(ui);
    ui.add_space(8.0);
    let dirty = open && app.is_dirty();
    ui.add_enabled_ui(open, |ui| {
        let save_label = if dirty { "Save •" } else { "Save" };
        let save = chrome::pill(ui, chrome::Pill { height: 32.0, icon_size: 15.0, semibold: true, accent_border: dirty, ..chrome::Pill::new(Some("Save"), save_label, dirty) });
        let save_tip = if dirty { "Save unsaved changes (Ctrl+S)" } else { "Save the difficulty (Ctrl+S)" };
        if save.on_hover_text(save_tip).clicked() {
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, open, "Export…"));
    if response.on_hover_text("Export… (copy the hitsounds into the mapset's other difficulties)").clicked() {
        asked.export = true;
    }
    asked
}
