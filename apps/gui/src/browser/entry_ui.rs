//! The sidebar's way into the sample browser window: an "Open sample browser" button, the place's
//! folder as a breadcrumb that opens the window at that folder, and a hint shown once.

use super::{Browser, tree_ui};
use dawsu_application::Application;
use eframe::egui::{self, RichText};
use std::path::Path;

/// Opens and closes the sample browser window (also View › Sample browser).
pub(crate) const SHORTCUT: egui::Key = egui::Key::F3;
pub(crate) const SHORTCUT_TEXT: &str = "F3";
pub(crate) const OPEN_LABEL: &str = "Open sample browser";
const HINT: &str = "The sample browser has a folder tree, pack, role and slot filters and a bigger list.";

/// Opens the window at `folder` (`None`: the place's root).
pub(crate) fn open_at(state: &mut Browser, folder: Option<String>) {
    state.query.folder = folder;
    state.window_open = true;
    state.row_focused = false;
}

/// Add lane's "Browse supplied sounds": the Media tab on the whole Hitsound Library, ready to search.
pub(crate) fn browse_library(ctx: &egui::Context, app: &mut Application, state: &mut Browser, search: &str) {
    state.switch_location(super::MediaLocation::HitsoundLibrary);
    app.cancel_media_preview();
    state.query.reset_filters();
    state.query.search = search.to_owned();
    state.filters.clear();
    state.focus_search = true;
    state.adding = app.document().map(|_| app.document_generation());
    app.update_preferences(|p| {
        p.show_browser = true;
        p.right_zone_tab = "media".into();
    });
    app.save_preferences();
    // A narrow window keeps its side panels folded until asked.
    if crate::panel_sizes::compact_visible(ctx, "browser") == Some(false) {
        crate::panel_sizes::toggle_compact(ctx, "browser", None);
    }
}

/// The window's shortcut, for the main window's frame. Not while typing or with no map open.
pub(crate) fn handle_shortcut(ctx: &egui::Context, app: &Application, state: &mut Browser) {
    if app.document().is_none() || ctx.egui_wants_keyboard_input() {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, SHORTCUT)) {
        state.window_open = !state.window_open;
        state.row_focused = false;
    }
}

/// The top of the docked Media tab: the open button, the breadcrumb with its folder menu, and the
/// one-time hint.
pub(crate) fn show(ui: &mut egui::Ui, app: &mut Application, state: &mut Browser, root: Option<&Path>) {
    let p = crate::theme::palette();
    let text = RichText::new(OPEN_LABEL).size(12.0).strong();
    let button = match crate::chrome::icon(ui.ctx(), "FolderOpen") {
        Some(icon) => egui::Button::image_and_text(egui::Image::new(&icon).fit_to_exact_size(egui::vec2(14.0, 14.0)), text),
        None => egui::Button::new(text),
    };
    let open = ui
        .add(button.shortcut_text(SHORTCUT_TEXT).min_size(egui::vec2(ui.available_width(), 26.0)))
        .on_hover_text("The full browser in its own window: folder tree, filters and a bigger list (you can move it to a second screen)");
    if open.clicked() {
        let folder = state.query.folder.clone();
        open_at(state, folder);
    }
    if !app.preferences().sample_browser_hint_seen {
        hint(ui, app, state);
    }
    breadcrumb(ui, app, state, root, p.muted);
}

fn hint(ui: &mut egui::Ui, app: &mut Application, state: &mut Browser) {
    let p = crate::theme::palette();
    egui::Frame::new().fill(p.selected).corner_radius(crate::theme::RADIUS_PANEL).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(HINT).size(11.0));
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Open it").size(11.0)).clicked() {
                let folder = state.query.folder.clone();
                open_at(state, folder);
                close_hint(app);
            }
            if ui.button(RichText::new("Got it").size(11.0)).clicked() {
                close_hint(app);
            }
        });
    });
}

pub(crate) fn close_hint(app: &mut Application) {
    app.update_preferences(|pr| pr.sample_browser_hint_seen = true);
    app.save_preferences();
}

/// `Place / Drums / Kicks`: each part opens the window at that folder. The arrow at the end keeps
/// the quick folder menu for the docked list.
fn breadcrumb(ui: &mut egui::Ui, app: &mut Application, state: &mut Browser, root: Option<&Path>, dim: egui::Color32) {
    let Some(tree) = state.source.as_ref().map(|s| std::sync::Arc::clone(&s.tree)) else { return };
    let raw_name = root.and_then(Path::file_name).and_then(|n| n.to_str()).unwrap_or("Place");
    let root_name = if matches!(state.location, super::MediaLocation::Mapset) && raw_name.starts_with("session-") {
        "Practice mapset".to_string()
    } else {
        raw_name.to_string()
    };
    let current = state.query.folder.clone().filter(|f| !f.is_empty());
    let mut parts: Vec<(String, Option<String>)> = vec![(root_name.clone(), None)];
    if let Some(folder) = &current {
        let mut path = String::new();
        for seg in folder.split('/') {
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(seg);
            parts.push((seg.to_string(), Some(path.clone())));
        }
    }
    // Long paths keep the place and the last two folders.
    if parts.len() > 3 {
        parts.drain(1..parts.len() - 2);
        parts.insert(1, ("…".into(), None));
    }
    let mut open = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.set_max_width(ui.available_width());
        // A separate selection row would move the list under the pointer between clicks.
        if let Some(key) = state.selected_key.as_deref()
            && state.visible_picks == 1
            && crate::controls::add_enabled(ui, super::state::rows_current(app, state), egui::Button::new(RichText::new("Find uses…").size(11.))).clicked()
        {
            state.find_uses = Some(super::actions::import_source(app, &state.location, key).map(|source| source.path));
        }
        let new_folder = super::state::shows_folders(state);
        let menu_w = if new_folder { 46.0 } else { 22.0 };
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width() - menu_w - 4.0, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            for (i, (name, path)) in parts.iter().enumerate() {
                if i > 0 {
                    ui.label(RichText::new("/").size(11.0).color(dim));
                }
                if name == "…" {
                    ui.label(RichText::new(name).size(11.0).color(dim));
                    continue;
                }
                let text = ui.add(egui::Label::new(RichText::new(name).size(11.0).underline()).truncate());
                let crumb = ui
                    .interact(text.rect.expand2(egui::vec2(1.0, 6.0)), text.id.with("open"), egui::Sense::click())
                    .on_hover_text(format!("Open the sample browser at {name}"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                crumb.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open the browser at {name}")));
                if crumb.clicked() {
                    open = Some(path.clone());
                }
            }
        });
        if new_folder {
            super::folders::button(ui, app, state, true);
        }
        folder_menu(ui, state, &tree, &root_name, current.as_deref());
    });
    super::folders::show(ui, app, state, &root_name, false);
    if let Some(folder) = open {
        open_at(state, folder);
    }
}

/// The docked list's own folder pick: the tree in a small menu.
fn folder_menu(ui: &mut egui::Ui, state: &mut Browser, tree: &dawsu_application::media_pool_wave::FolderNode, root_name: &str, current: Option<&str>) {
    let button = match crate::chrome::icon(ui.ctx(), "ChevronDown") {
        Some(icon) => egui::Button::image(egui::Image::new(&icon).fit_to_exact_size(egui::vec2(12.0, 12.0))),
        None => egui::Button::new("v"),
    }
    .min_size(egui::vec2(22.0, 20.0));
    let (resp, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
        ui.set_min_width(240.0);
        ui.set_max_height(380.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(picked) = tree_ui::show(ui, tree, root_name, current, &mut state.tree_expanded) {
                state.query.folder = picked;
            }
        });
        ui.separator();
        crate::chrome::switch_row(ui, &mut state.query.folder_only, "This folder only (no subfolders)", true);
    });
    resp.on_hover_text("Show a folder in this list").widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Pick a folder"));
}
