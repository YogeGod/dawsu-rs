//! The header row as Tauri draws it (`#editor-header`, measured in `rust/LOOK.md`): 52 px on the
//! jet-black top bar with the ◆ dawsu! mark, the menus in a panel-coloured pill, the read-only
//! song title chip, the transport, then Export…, Save on the right, with
//! 1 × 24 px dividers between the groups.

use crate::chrome;
use dawsu_application::{Application, view::SceneSnapshot};
use eframe::egui::{self, CornerRadius, Sense, vec2};

/// The dawsu! brand button (`icon.png` + name in 18 px semibold): acts as a Home / Start Screen
/// button whenever `can_go_home` is true (leaving any open map edits intact).
/// `icon_only` (a narrow window) draws the logo without the "dawsu!" word.
pub fn brand(ui: &mut egui::Ui, can_go_home: bool, icon_only: bool) -> bool {
    ui.scope(|ui| brand_inner(ui, can_go_home, icon_only)).inner
}

fn brand_inner(ui: &mut egui::Ui, can_go_home: bool, icon_only: bool) -> bool {
    let p = crate::theme::palette();
    // Paint the Logic Pro for iPad jet-black top bar surface + crisp 1 px bottom separator across
    // the full panel width before any header widgets draw.
    let bar = ui.max_rect();
    let full = egui::Rect::from_min_max(egui::pos2(bar.left() - 16.0, bar.top()), egui::pos2(bar.right() + 16.0, bar.bottom()));
    ui.painter().rect_filled(full, 0.0, if p == crate::theme::DARK { egui::Color32::from_rgb(16, 16, 18) } else { p.top_bar_bg() });
    ui.painter()
        .line_segment([egui::pos2(full.left(), full.bottom() - 0.5), egui::pos2(full.right(), full.bottom() - 0.5)], egui::Stroke::new(1.0, p.bar_divider()));
    let font = crate::theme::semibold(19.0);
    let galley = ui.painter().layout_no_wrap("dawsu!".into(), font, p.text);
    let icon_side = 20.0;
    let pad_x = if icon_only { 3. } else { 6. };
    let gap = 6.0;
    let width = if icon_only { pad_x + icon_side + pad_x } else { pad_x + icon_side + gap + galley.size().x + pad_x };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), if can_go_home { Sense::click() } else { Sense::hover() });
    crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::BrandMenus, rect);
    let painter = ui.painter();
    if can_go_home && response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let icon_rect = egui::Rect::from_min_size(egui::pos2(rect.left() + pad_x, rect.center().y - icon_side * 0.5), vec2(icon_side, icon_side));
    if let Some(tex) = chrome::app_icon(ui.ctx()) {
        painter.image(tex.id(), icon_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    } else {
        let c = icon_rect.center();
        let r = 8.0;
        painter.add(egui::Shape::convex_polygon(
            vec![egui::pos2(c.x, c.y - r), egui::pos2(c.x + r, c.y), egui::pos2(c.x, c.y + r), egui::pos2(c.x - r, c.y)],
            p.accent,
            egui::Stroke::NONE,
        ));
    }
    if !icon_only {
        painter.galley(egui::pos2(icon_rect.right() + gap, rect.center().y - galley.size().y * 0.5), galley, p.text);
    }
    if can_go_home {
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Home — Start screen"));
        response.on_hover_text("Start screen — your open map stays loaded").clicked()
    } else {
        false
    }
}

/// The map chip: read-only song title label in the top bar (difficulties live in the Base and
/// difficulty strip below). Clamps width to leave room for the transport and right controls.
pub fn map_chip(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, max_width: f32) {
    let p = crate::theme::palette();
    let Some(scene) = scene else { return };
    let title =
        if scene.map_title.is_empty() { scene.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { scene.map_title.clone() };
    // Metadata lives in the document. Cache the two lookups rather than walking
    // the file on every transport repaint.
    let id = ui.make_persistent_id("title-byline");
    let token = app.document_generation();
    let byline = ui.data_mut(|d| {
        let cached = d.get_temp_mut_or_default::<Option<(u64, String)>>(id);
        if let Some((key, line)) = cached
            && *key == token
        {
            return line.clone();
        }
        let line = app
            .document()
            .map(|doc| {
                ["Artist", "Creator"].into_iter().filter_map(|k| doc.file.value("Metadata", k)).filter(|v| !v.is_empty()).collect::<Vec<_>>().join("  /  ")
            })
            .unwrap_or_default();
        *cached = Some((token, line.clone()));
        line
    });
    let line = |text: &str, font, ink| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(max_width);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let main = line(&title, crate::theme::semibold(13.), p.text);
    let sub = line(&byline, crate::theme::medium(12.), p.muted);
    let width = main.size().x.max(sub.size().x).min(max_width);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
    let painter = ui.painter_at(rect);
    let offset = if byline.is_empty() { 0. } else { 8. };
    painter.galley(rect.left_center() - vec2(0., offset + main.size().y / 2.), main, p.text);
    if !byline.is_empty() {
        painter.galley(rect.left_center() + vec2(0., 8. - sub.size().y / 2.), sub, p.muted);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &title));
    response.on_hover_text(format!("{title}\n{byline}").trim_end());
}

/// Save keeps a readable label even after Export collapses to its icon.
fn file_action(ui: &mut egui::Ui, label: &str, icon: Option<&str>, width: f32, icon_only: bool, dirty: bool) -> egui::Response {
    let p = crate::theme::palette();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.), Sense::click());
    let ink = if !ui.is_enabled() {
        p.disabled
    } else if dirty {
        p.accent
    } else {
        p.text
    };
    let stroke = egui::Stroke::new(1., if dirty { p.accent } else { p.selected });
    chrome::squircle(ui.painter(), rect, crate::theme::CONTROL, if response.hovered() { p.hover } else { p.control }, stroke);
    let text = (!icon_only).then(|| ui.painter().layout_no_wrap(label.to_string(), crate::theme::semibold(13.), ink));
    let offset = text.as_ref().map_or(0., |g| g.size().x / 2. + 3.);
    if let Some(name) = icon {
        chrome::draw(ui, name, rect.center() - vec2(offset, 0.), 15., ink);
    }
    if let Some(g) = text {
        let center = rect.center() + vec2(if icon.is_some() { 10.5 } else { 0. }, 0.);
        ui.painter().galley(center - g.size() * 0.5, g, ink);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    response
}

/// What the right end of the header asks for.
#[derive(Default)]
pub struct Right {
    pub export: bool,
    /// The Overview button (P3-02b): back to the Overview screen.
    pub overview: bool,
}

/// Export… and Save are laid out right to left.
/// Zone switches (`Left Inspector`, `Volume and Mixer`, `Right Zone`) live on the pinned right
/// edge of `ribbon.rs` (`W2-Q4`) to prevent duplicate controls and give Transport more room.
/// `editor` is false on the Overview screen, which hides Export…; `overview` shows the Overview
/// button (the editor outside Keysounds mode). `level` is the header's narrow-window step
/// (`top_bar::header_fit_level`): from `1` Export and Overview use icons with tooltips, from `3` the
/// Overview button and what the transport leaves out move to a `…` menu. `selection` is the
/// selection's modding timestamp.
pub fn right(ui: &mut egui::Ui, app: &mut Application, editor: bool, overview: bool, level: usize, selection: Option<&str>) -> Right {
    let icons = level >= 1;
    if level >= 3 {
        ui.spacing_mut().item_spacing.x = 4.;
    }
    let mut asked = Right::default();
    let open = app.document().is_some();
    let dirty = open && app.is_dirty();
    ui.add_enabled_ui(open, |ui| {
        let save_label = if dirty { "Save •" } else { "Save" };
        let save = file_action(ui, save_label, (!icons).then_some("Save"), if icons { 54. } else { 97. }, false, dirty);
        let save = save
            .on_hover_ui(|ui| {
                let prefix = if dirty { "Save unsaved changes (Ctrl+S): " } else { "Save (Ctrl+S): " };
                let diff_name = app.document().and_then(|d| d.path.file_name()).map(|n| n.to_string_lossy());
                let target = diff_name.as_deref().unwrap_or("the open .osu file");
                ui.label(format!("{prefix}writes into {target} only. Other difficulties stay unchanged."));
            })
            .on_disabled_hover_text("Open a map difficulty first.");
        if save.clicked() {
            app.command("save");
        }
        crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::HeaderActions, save.rect);
    });
    if !editor {
        return asked;
    }
    let response = ui.add_enabled_ui(open, |ui| file_action(ui, "Export…", Some("Export"), if icons { 30. } else { 105. }, icons, false)).inner;
    crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::HeaderActions, response.rect);
    let response = response
        .on_hover_text("Copies hitsounds into other difficulties with a preview and automatic backups.")
        .on_disabled_hover_text("Open a map difficulty first.");
    if response.clicked() {
        asked.export = true;
    }
    if level >= 3 {
        more_menu(ui, app, &mut asked, overview, level - 3, selection);
    } else {
        if overview {
            ui.add_space(8.0);
            let back = chrome::pill(
                ui,
                chrome::Pill { height: 32.0, icon_size: 15.0, icon_only: icons, ..chrome::Pill::new(Some("OverviewGrid"), "Overview", false) },
            );
            crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::HeaderActions, back.rect);
            if back.on_hover_text("Every difficulty of this mapset (F2)").clicked() {
                asked.overview = true;
            }
        }
        ui.add_space(8.0);
        // Keep the text status whenever the file actions have room for labels.
        let sync_compact = icons;
        crate::live_sync_ui::top_bar_pill(ui, app, sync_compact);
    }
    asked
}

/// The header's `…` menu in a narrow window: the Overview button and the transport parts that
/// `trim` (`transport::show`) leaves out, so nothing is gone, only one click away. Not drawn when
/// it would be empty.
fn more_menu(ui: &mut egui::Ui, app: &mut Application, asked: &mut Right, overview: bool, trim: usize, selection: Option<&str>) {
    let (button, _) = egui::containers::menu::MenuButton::new("…").ui(ui, |ui| {
        if overview && ui.button("Overview").on_hover_text("Every difficulty of this mapset (F2)").clicked() {
            asked.overview = true;
        }
        let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        egui::containers::menu::SubMenuButton::new("Live Sync").config(stay).ui(ui, |ui| crate::live_sync_ui::popover_contents(ui, app));
        if trim >= 1 {
            let text = dawsu_application::presentation::musical_position_text(app, app.visual_position_ms()).unwrap_or_default();
            ui.label(egui::RichText::new(text).weak()).on_hover_text("Bar.beat, BPM and TIME at the playhead");
        }
        if trim >= 2 {
            match selection {
                Some(stamp) => {
                    if ui.button(format!("Copy {stamp}")).on_hover_text("Copy the selection for a mod post").clicked() {
                        crate::transport::copy_selection(ui.ctx(), stamp);
                    }
                }
                None => {
                    ui.add_enabled(false, egui::Button::new("No selection"));
                }
            }
        }
        if trim >= 3 {
            if ui.button("Go to start").on_hover_text("Z; twice: the song's start").clicked() {
                app.command("first");
            }
            if ui.button("Go to end").on_hover_text("V; twice: the song's end").clicked() {
                app.command("last");
            }
        }
    });
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, MORE_TOP_BAR));
    button.on_hover_text("More top bar controls (the window is too narrow to show them all)");
}

/// The screen-reader name of the header's `…` menu button.
pub const MORE_TOP_BAR: &str = "More top bar controls";
