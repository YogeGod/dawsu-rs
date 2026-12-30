//! The file windows for keysounds: the File menu, the instrument menu and the Inspector use them.

use crate::roll::{Ask, Roll};
use dawsu_application::Application;
use eframe::egui;
use serde_json::json;

fn window(title: &str) -> rfd::FileDialog {
    rfd::FileDialog::new().set_title(title).add_filter("dawsu! Keysound project", &["dawsuks"])
}

pub(crate) fn save() -> Ask {
    Ask::Send(json!({ "kind": "save_dawsuks" }))
}

pub(crate) fn ask_open() -> Option<Ask> {
    let path = window("Open keysound project").pick_file()?;
    Some(Ask::Send(json!({ "kind": "load_dawsuks", "path": path.to_string_lossy() })))
}

/// Suggests the name of the difficulty.
pub(crate) fn ask_save_as(app: &Application) -> Option<Ask> {
    let name = app.document().and_then(|d| d.path.file_stem()).map_or_else(|| "Keysounds".into(), |stem| stem.to_string_lossy());
    let path = window("Save keysounds as").set_file_name(format!("{name}.dawsuks")).save_file()?;
    Some(Ask::Send(json!({ "kind": "save_dawsuks_copy", "path": path.to_string_lossy() })))
}

pub(crate) fn save_as(app: &mut Application, roll: &mut Roll) {
    if let Some(ask) = ask_save_as(app) {
        roll.run(app, ask);
    }
}

/// The buttons at the end of the Inspector in Keysounds.
pub(crate) fn inspector_buttons(ui: &mut egui::Ui, app: &Application, unsaved: bool, asks: &mut Vec<Ask>) {
    if crate::inspector::button(ui, true, if unsaved { "Save keysound project •" } else { "Save keysound project" }).clicked() {
        asks.push(save());
    }
    if crate::inspector::button(ui, true, "Save keysounds as…").clicked() {
        asks.extend(ask_save_as(app));
    }
    if crate::inspector::button(ui, true, "Open…").clicked() {
        asks.extend(ask_open());
    }
}
