//! The Songs card when it has no cards to show: no match, filters too tight, or a Songs folder
//! the app cannot read (R-UX-START M5: that one says why and offers another folder).

use super::{GroupMode, STARS_MAX, SortMode, Start};
use dawsu_application::Application;
use eframe::egui::{self, RichText};

/// The line under the Songs card when no mapset shows.
pub(super) fn empty_text(query: &str, filters: &[String], hide_offline: bool) -> String {
    if !query.is_empty() {
        "No matching mapsets".to_string()
    } else if !filters.is_empty() {
        format!("No mapsets match these filters: {}.", filters.join(", "))
    } else if hide_offline {
        "No online mapsets found. Turn off Hide offline maps to see every mapset.".into()
    } else {
        "No mapsets found in Songs folder".into()
    }
}

/// The line for a Songs folder that cannot be read (missing, not a folder, no access).
pub(super) fn folder_error_text(folder: &str, error: &str) -> String {
    format!("Can't read the Songs folder {folder}: {error}")
}

/// No cards: the reason, and Clear filters when filters hide them.
pub(super) fn show(ui: &mut egui::Ui, start: &mut Start, query: &str, filters: &[String], busy: bool) {
    let p = crate::theme::palette();
    ui.label(RichText::new(empty_text(query, filters, start.hide_offline)).color(p.secondary));
    if !filters.is_empty() && ui.add_enabled(!busy, egui::Button::new("Clear filters")).clicked() {
        start.mode = None;
        start.converts = true;
        start.collection.clear();
        start.stars = (0.0, STARS_MAX);
        start.group = GroupMode::None;
        start.sort = SortMode::Artist;
    }
}

/// The Songs folder cannot be read: the error, and a button to choose another folder.
pub(super) fn folder_error(ui: &mut egui::Ui, app: &mut Application, folder: &std::path::Path, error: &str, busy: bool) {
    let p = crate::theme::palette();
    let shown = dawsu_foundation::display_path(folder);
    ui.label(RichText::new(folder_error_text(&shown, error)).color(p.error));
    if ui.add_enabled(!busy, egui::Button::new("Choose Songs folder…")).clicked() {
        choose_songs_folder(app);
    }
}

/// As Preferences › Folders' Songs folder picker.
fn choose_songs_folder(app: &mut Application) {
    if app.first_launch() {
        app.set_error(Some("Choose a keyboard preset first.".into()));
    } else if let Some(folder) = rfd::FileDialog::new().set_title("osu! Songs folder").pick_folder() {
        app.update_preferences(|p| p.songs_folder = folder);
        app.save_preferences();
    }
}
