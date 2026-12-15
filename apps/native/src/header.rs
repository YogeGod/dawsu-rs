//! The header row as Tauri draws it (`#editor-header`, measured in `rust/LOOK.md`): 52 px on the
//! jet-black top bar with the ◆ dawsu! mark, the menus in a panel-coloured pill, the read-only
//! song title chip, the transport, then Export…, Save and the workspace switch on the right, with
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
    ui.painter().rect_filled(full, 0.0, p.top_bar_bg());
    ui.painter()
        .line_segment([egui::pos2(full.left(), full.bottom() - 0.5), egui::pos2(full.right(), full.bottom() - 0.5)], egui::Stroke::new(1.0, p.bar_divider()));
    let font = crate::theme::semibold(18.0);
    let galley = ui.painter().layout_no_wrap("dawsu!".into(), font, p.text);
    let icon_side = 20.0;
    let pad_x = 6.0;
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
pub fn map_chip(ui: &mut egui::Ui, _app: &mut Application, scene: Option<&SceneSnapshot>, max_width: f32) {
    let p = crate::theme::palette();
    let Some(scene) = scene else { return };
    let title =
        if scene.map_title.is_empty() { scene.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { scene.map_title.clone() };
    let pad_x = 12.0;
    let chrome_w = pad_x * 2.0;
    let title_budget = (max_width - chrome_w).max(48.0);
    let mut title_job = egui::text::LayoutJob::simple_singleline(title.clone(), crate::theme::medium(13.0), p.text);
    title_job.wrap = egui::text::TextWrapping::truncate_at_width(title_budget);
    let title_g = ui.fonts_mut(|f| f.layout_job(title_job));
    let width = (chrome_w + title_g.size().x).min(max_width.max(72.0));
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let painter = ui.painter();
    chrome::squircle(painter, rect, crate::theme::CONTROL, p.panel, egui::Stroke::new(1.0, p.border));
    painter.galley(egui::pos2(rect.left() + pad_x, rect.center().y - title_g.size().y / 2.0), title_g, p.text);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &title));
    response.on_hover_text(title);
}

/// What the right end of the header asks for.
#[derive(Default)]
pub struct Right {
    pub export: bool,
    /// The Overview button (P3-02b): back to the Overview screen.
    pub overview: bool,
    /// The room kept for the `Focus | Studio` switch at its short width ([`workspace_switch`]).
    pub switch_slot: Option<egui::Rect>,
}

/// Export… (filled with the accent) and Save, laid out right to left, then (in the editor) the
/// `Focus | Studio` switch beside the transport.
/// Zone switches (`Left Inspector`, `Volume and Mixer`, `Right Zone`) live on the pinned right
/// edge of `ribbon.rs` (`W2-Q4`) to prevent duplicate controls and give Transport more room.
/// `editor` is false on the Overview screen, which hides Export…; `overview` shows the Overview
/// button (the editor outside Keysounds mode). `level` is the header's narrow-window step
/// (`top_bar::header_fit_level`): from `1` the three are icons with their tooltips, from `3` the
/// Overview button and what the transport leaves out move to a `…` menu. `selection` is the
/// selection's modding timestamp.
pub fn right(ui: &mut egui::Ui, app: &mut Application, editor: bool, overview: bool, level: usize, selection: Option<&str>) -> Right {
    let icons = level >= 1;
    let p = crate::theme::palette();
    let mut asked = Right::default();
    let open = app.document().is_some();
    let dirty = open && app.is_dirty();
    ui.add_enabled_ui(open, |ui| {
        let save_label = if dirty { "Save •" } else { "Save" };
        let save = chrome::pill(
            ui,
            chrome::Pill {
                height: 32.0,
                icon_size: 15.0,
                semibold: true,
                accent_border: dirty,
                icon_only: icons,
                ..chrome::Pill::new(Some("Save"), save_label, dirty)
            },
        );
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
    ui.add_space(8.0);
    chrome::divider(ui);
    ui.add_space(8.0);
    // Export…: the accent fill with dark ink, as Tauri's primary button.
    let font = crate::theme::semibold(13.0);
    let g = ui.painter().layout_no_wrap("Export…".into(), font, p.accent_ink);
    let width = if icons { 12.0 + 15.0 + 12.0 } else { 12.0 + 15.0 + 6.0 + g.size().x + 12.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), if open { Sense::click() } else { Sense::hover() });
    crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::HeaderActions, rect);
    let fill = if !open {
        p.control
    } else if response.hovered() {
        p.focus
    } else {
        p.accent
    };
    ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill);
    if let Some(t) = chrome::icon(ui.ctx(), "Export") {
        let r = egui::Rect::from_min_size(egui::pos2(rect.left() + 12.0, rect.center().y - 7.5), vec2(15.0, 15.0));
        ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), p.accent_ink);
    }
    if !icons {
        ui.painter().galley(egui::pos2(rect.left() + 33.0, rect.center().y - g.size().y / 2.0), g, p.accent_ink);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, open, "Export…"));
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
                chrome::Pill { height: 32.0, icon_size: 15.0, icon_only: icons, ..chrome::Pill::new(icons.then_some("Layers"), "Overview", false) },
            );
            crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::HeaderActions, back.rect);
            if back.on_hover_text("Every difficulty of this mapset (F2)").clicked() {
                asked.overview = true;
            }
        }
        ui.add_space(8.0);
        // Stay a compact 30x32 icon+dot when Live Sync is Off (or on narrow windows) so the
        // centered transport and full-width `Focus | Studio` switch keep their breathing room.
        let sync_compact = icons || !app.live_sync_view().enabled;
        crate::live_sync_ui::top_bar_pill(ui, app, sync_compact);
    }
    // `Focus | Studio` (owner, 2026-12-12): room for its short form is kept here, so it stays in the
    // bar at every width and never goes to the `…` menu; [`workspace_switch`] draws it.
    ui.add_space(8.0);
    let short = vec2(crate::workspace_preset::WORKSPACE_TOGGLE_SHORT_WIDTH, 30.0);
    asked.switch_slot = Some(ui.allocate_exact_size(short, Sense::hover()).0);
    asked
}

/// Draws the `Focus | Studio` switch right of the transport, after the transport is drawn: at full
/// width in the free gap beside it when the gap holds it, else as `F | S` in `slot` (the room
/// [`right`] kept). The transport keeps its centre either way.
pub fn workspace_switch(ui: &mut egui::Ui, app: &mut Application, slot: Option<egui::Rect>) {
    let Some(slot) = slot else { return };
    let full = crate::workspace_preset::WORKSPACE_TOGGLE_WIDTH;
    let beside = crate::top_bar::last_transport_rect(ui.ctx())
        .map(|t| t.right() + 8.0)
        .filter(|&x| x <= slot.left() && slot.right() - x >= full)
        .map(|x| egui::Rect::from_min_size(egui::pos2(x, slot.top()), vec2(full, slot.height())));
    let rect = beside.unwrap_or(slot);
    crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::WorkspaceSwitch, rect);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), |ui| {
        if let Some(mode) = crate::workspace_preset::workspace_toggle(ui, app.preferences().workspace_preset, beside.is_none()) {
            app.set_workspace_preset(mode);
        }
    });
}

/// The header's `…` menu in a narrow window: the Overview button and the transport parts that
/// `trim` (`transport::show`) leaves out, so nothing is gone, only one click away. Not drawn when
/// it would be empty.
fn more_menu(ui: &mut egui::Ui, app: &mut Application, asked: &mut Right, overview: bool, trim: usize, selection: Option<&str>) {
    ui.add_space(8.0);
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
