//! The Songs card when it has no cards to show: no match, filters too tight, or a Songs folder
//! the app cannot read (R-UX-START M5: that one says why and offers another folder).

use super::filters::Filters;
use dawsu_application::Application;
use eframe::egui::{self, RichText};

/// The text when a map stats filter (BPM, stars, AR, length …) meets an index without osu!.db stats (all 0).
pub(super) const NEEDS_OSU_DB: &str = "BPM, stars and other map stats need osu!.db (not found)";

/// The line under the Songs card when no mapset shows.
pub(super) fn empty_text(query: &str, filters: &[String], hide_offline: bool, needs_osu_db: bool) -> String {
    if needs_osu_db {
        NEEDS_OSU_DB.to_string()
    } else if !query.is_empty() {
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
    format!("Can't read the Songs folder {folder}: {}", plain_folder_error(error))
}

/// The OS error in plain words: not found, not a folder or no access; any other error keeps its
/// text without the `(os error N)` code.
fn plain_folder_error(error: &str) -> String {
    let code = error.rsplit_once("(os error ").and_then(|(_, rest)| rest.trim_end_matches(')').parse::<i32>().ok());
    let lower = error.to_ascii_lowercase();
    match code {
        Some(2 | 3) => "not found".into(),
        Some(5 | 13) => "no access".into(),
        Some(20 | 267) => "not a folder".into(),
        _ if lower.contains("not found") || lower.contains("no such file") => "not found".into(),
        _ if lower.contains("permission denied") || lower.contains("access is denied") => "no access".into(),
        _ if lower.contains("not a directory") => "not a folder".into(),
        _ => error.rsplit_once(" (os error ").map_or(error, |(text, _)| text).to_owned(),
    }
}

/// No songs: the reason, and Clear filters when filters hide them. `true`: clear them.
pub(super) fn show(ui: &mut egui::Ui, filters: &Filters, busy: bool, needs_osu_db: bool) -> bool {
    let p = crate::theme::palette();
    let names = filters.names();
    ui.label(RichText::new(empty_text(filters.query.trim(), &names, filters.hide_offline, needs_osu_db)).color(p.secondary));
    !names.is_empty() && crate::chrome::secondary_button(ui, "Clear filters", !busy).clicked()
}

/// The button that picks the osu! Songs folder.
pub(super) const CHOOSE: &str = "Choose Songs folder…";

/// The Songs folder cannot be read: the error, and a button to choose another folder. `true`:
/// choose one.
pub(super) fn folder_error(ui: &mut egui::Ui, folder: &std::path::Path, error: &str, busy: bool) -> bool {
    let p = crate::theme::palette();
    let shown = dawsu_foundation::display_path(folder);
    ui.label(RichText::new(folder_error_text(&shown, error)).color(p.error));
    crate::chrome::secondary_button(ui, CHOOSE, !busy).clicked()
}

/// There is no Songs folder yet. `true`: choose one.
pub(super) fn no_folder(ui: &mut egui::Ui, busy: bool) -> bool {
    let p = crate::theme::palette();
    ui.label(RichText::new("Choose your osu! Songs folder to see every mapset here.").color(p.secondary));
    crate::chrome::secondary_button(ui, CHOOSE, !busy).clicked()
}

/// Nothing to list at all: what dawsu! is for, and the first step. `true`: choose the Songs folder.
pub(super) fn welcome(ui: &mut egui::Ui, busy: bool) -> bool {
    let p = crate::theme::palette();
    ui.vertical_centered(|ui| {
        ui.add_space(48.0);
        if let Some(icon) = crate::chrome::app_icon(ui.ctx()) {
            ui.add(egui::Image::new(&icon).fit_to_exact_size(egui::Vec2::splat(56.0)));
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Open a map to start hitsounding").size(23.0).family(crate::theme::semi_family()).color(p.text));
        ui.label(RichText::new("Choose your osu! Songs folder, or drop a map on this window.").size(13.0).color(p.muted));
        ui.add_space(8.0);
        crate::chrome::primary_button(ui, CHOOSE, !busy).clicked()
    })
    .inner
}

/// As Preferences › Folders' Songs folder picker.
pub(super) fn choose_songs_folder(app: &mut Application) {
    if app.first_launch() {
        app.set_error(Some("Choose a keyboard preset first.".into()));
    } else if let Some(folder) = rfd::FileDialog::new().set_title("osu! Songs folder").pick_folder() {
        app.update_preferences(|p| p.songs_folder = folder);
        app.save_preferences();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Finding 1: a BPM or stars filter on an index without osu!.db said nothing useful.
    #[test]
    fn a_bpm_or_stars_filter_without_osu_db_says_why_the_list_is_empty() {
        let stars = ["Stars 4.5 to no limit".to_string()];
        assert_eq!(empty_text("bpm>200", &[], false, true), NEEDS_OSU_DB);
        assert_eq!(empty_text("", &stars, false, true), NEEDS_OSU_DB);
        assert_eq!(empty_text("bpm>200", &[], false, false), "No matching mapsets");
    }

    #[test]
    fn folder_errors_read_in_plain_words() {
        assert_eq!(plain_folder_error("The system cannot find the path specified. (os error 3)"), "not found");
        assert_eq!(plain_folder_error("Access is denied. (os error 5)"), "no access");
        assert_eq!(plain_folder_error("The directory name is invalid. (os error 267)"), "not a folder");
        assert_eq!(plain_folder_error("Not a directory (os error 20)"), "not a folder");
        assert_eq!(plain_folder_error("The disk is full. (os error 112)"), "The disk is full.");
        assert_eq!(folder_error_text("C:/Songs", "No such file or directory"), "Can't read the Songs folder C:/Songs: not found");
    }
}
