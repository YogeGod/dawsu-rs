//! The menu bar (MAP.md W2-3): the Tauri app's menus, row for row (`menus_data.rs`, recorded from
//! `ui/src/lib/commands.js`). A row that names a catalogue command runs it, with its shortcut from
//! the current keymap; a row whose Tauri version opens a JavaScript flow stays off until that flow
//! is ported, and says so.

use crate::menus_data::{MENUS, Row};
use dawsu_application::Application;
use eframe::egui;

/// What a menu asks of the app beyond running a command.
pub enum Ask {
    OpenMap,
    Palette,
    /// A row whose Tauri version opens a window the native app has: its id.
    Window(&'static str),
}

/// The menu rows (by id) the native app answers itself (a window, a file pick) instead of running a catalogue command.
pub const WINDOWS: [&str; 10] = ["drumDetection", "separateDrumsAi", "attachDrumStem", "clearDrumStem", "nodeGraph", "preferences", "folders", "startScreen", "export", "quickStart"];

/// The rows that work with no difficulty open.
const WITHOUT_MAP: [&str; 3] = ["preferences", "folders", "quickStart"];

pub fn show(ui: &mut egui::Ui, app: &mut Application) -> Option<Ask> {
    let mut ask = None;
    let keys: std::collections::HashMap<String, String> =
        app.shortcuts().into_iter().filter_map(|(id, _, keys)| keys.into_iter().next().map(|k| (id.to_string(), k))).collect();
    let has_map = app.document().is_some();
    for (title, rows) in MENUS {
        ui.menu_button(title, |ui| {
            for row in rows {
                match *row {
                    Row::Separator => {
                        ui.separator();
                    }
                    // Open map… is the native file dialog here.
                    Row::Item { id: "openMap", label, .. } => {
                        if ui.button(label).clicked() {
                            ask = Some(Ask::OpenMap);
                            ui.close();
                        }
                    }
                    Row::Item { label, command: Some(command), .. } => {
                        let shortcut = keys.get(command).map(String::as_str).unwrap_or("");
                        let button = egui::Button::new(label).shortcut_text(shortcut);
                        if ui.add_enabled(has_map, button).clicked() {
                            app.command(command);
                            ui.close();
                        }
                    }
                    Row::Item { id, label, command: None } if WINDOWS.contains(&id) => {
                        if ui.add_enabled(has_map || WITHOUT_MAP.contains(&id), egui::Button::new(label)).clicked() {
                            ask = Some(Ask::Window(id));
                            ui.close();
                        }
                    }
                    Row::Item { label, command: None, .. } => {
                        ui.add_enabled(false, egui::Button::new(label)).on_disabled_hover_text("Not in the native app yet (rust/MAP.md)");
                    }
                }
            }
            if title == "View" {
                ui.separator();
                if ui.add(egui::Button::new("Command palette…").shortcut_text("Ctrl+K")).clicked() {
                    ask = Some(Ask::Palette);
                    ui.close();
                }
            }
        });
    }
    ask
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    /// Every command a menu row names is in the editor's catalogue, as the Tauri app's own test
    /// checks commands.js (`the_menu_command_list_matches_the_command_catalogue`).
    #[test]
    fn every_menu_command_is_in_the_catalogue() {
        let scratch = Scratch::new("native-menus");
        let app = Application::with_data_root(scratch.path("data"));
        let catalogue: Vec<String> = app.shortcuts().into_iter().map(|(id, _, _)| id.to_string()).collect();
        let named: Vec<&str> = MENUS.iter().flat_map(|(_, rows)| rows.iter()).filter_map(|row| match row {
            Row::Item { command: Some(c), .. } => Some(*c),
            _ => None,
        }).collect();
        assert!(named.len() > 20, "the menus name commands");
        for command in named {
            assert!(catalogue.iter().any(|id| id == command), "{command} is not in the catalogue");
        }
    }
}
