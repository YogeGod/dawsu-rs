//! Tooltips that say which files an action touches, or why a control is disabled and how to unlock
//! it. Dynamic text is only built on hover, so other frames allocate nothing.

use crate::menus::{self, Rules};
use eframe::egui;

/// Lightweight context read only when building a tooltip.
#[derive(Clone, Copy)]
pub struct HintContext<'a> {
    pub has_map: bool,
    /// Open difficulty filename or `[Version].osu` display label when a map is open.
    pub diff_label: Option<&'a str>,
    /// A project is open: Save writes its file.
    pub project: bool,
    pub rules: &'a Rules,
}

/// Plain-English consequence tooltip for an enabled control, when its label alone is not enough.
pub fn enabled_hover(id: &str, ctx: &HintContext<'_>) -> Option<String> {
    if id == "save" {
        if ctx.project {
            return Some("Saves everything in the project file. The map in osu! stays as it is.".into());
        }
        let diff = ctx.diff_label.unwrap_or("the open difficulty");
        return Some(format!(
            "Saves your hitsounds in {diff} and your keysounds in dawsu!'s own file. Other difficulties change only when \"Also export to my difficulties\" is on."
        ));
    }
    if id == "export" && ctx.project {
        return Some(
            "Copies hitsounds into the other difficulties of the project, with a preview and automatic backups. The map in osu! stays as it is.".into(),
        );
    }
    static_hover(id).map(str::to_string)
}

/// The tooltips of [`enabled_hover`] for a map: all but "save".
fn static_hover(id: &str) -> Option<&'static str> {
    let text = match id {
        "export" => "Copies hitsounds into other difficulties with a preview and automatic backups.",
        "exportToOsu" => "Writes the saved project into the map in osu!. It first shows what changes there, and makes backups.",
        "saveProjectAs" => "Puts the whole map and everything dawsu! knows about it in one .dawsuhs file. The map in osu! stays as it is.",
        "exportOsz" => "Packages the saved mapset folder into a .osz archive for sharing or upload.",
        "exportMidi" => "Exports the open difficulty's hitsounds to a standard .mid file.",
        "copyHitsounds" => "Copies hitsounds between difficulties with custom matching options.",
        "generate" => "Generates a dedicated [Hitsounds] difficulty from this mapset.",
        "revert" => "Discards unsaved edits and reloads the last saved .osu file.",
        "revertOriginal" => "Restores the mapset from the pre-edit original backup snapshot.",
        "undoRevert" => "Restores the files that were replaced by the last mapset revert.",
        "reloadInOsu" => "Asks osu! to reload the last saved beatmap. Check for unsaved changes before confirming.",
        "skinSoundsOnly" => "Plays default skin sounds, like osu!'s 'Ignore beatmap hitsounds'. Saved files do not change.",
        "toggleStemMonitor" => "Flips playback between the full song and the separated drum stem (T).",
        "clearDrumStem" => "Unloads the attached drum stem from this session. Cached files stay on disk.",
        "sharedBase" => "Edits hitsounds shared across every difficulty in this mapset.",
        "deleteActiveLane" => "Removes the active custom sample lane and its hits (Undoable).",
        _ => return crate::menus_data::HOVER.iter().find(|(row, _)| *row == id).map(|(_, text)| *text),
    };
    Some(text)
}

/// Plain-English prerequisite explanation for a disabled menu/ribbon control.
pub fn disabled_reason(id: &str, ctx: &HintContext<'_>) -> Option<&'static str> {
    if ctx.rules.overview && !menus::overview_allows(id) {
        return Some("Unavailable in Overview. Open a difficulty to edit.");
    }
    if ctx.rules.busy_job {
        return Some("Wait for the current background operation to finish.");
    }
    if ctx.rules.busy {
        return Some("Finish the current drag or stroke first.");
    }
    if !ctx.has_map {
        return Some("Open a map difficulty first.");
    }
    // Keysounds mode comes first: leaving it is the first step, whatever else is missing.
    let needs = |leave_keysounds: &'static str, ready: bool, missing: &'static str| {
        if ctx.rules.keys_mode {
            Some(leave_keysounds)
        } else if !ready {
            Some(missing)
        } else {
            None
        }
    };
    match id {
        "toggleStemMonitor" | "clearDrumStem" if !ctx.rules.stem_loaded => {
            Some("No drum stem yet. Click Drums on the Song header or Playback › Separate drums (AI)…")
        }
        "cut" | "copy" | "delete" | "duplicate" | "quantize" | "repeat" | "saveSoundSet" => {
            needs("Switch out of Keysounds mode to edit hitsound hits.", ctx.rules.selection != 0, "Select one or more hits on the timeline first.")
        }
        "editRange" => {
            needs("Switch out of Keysounds mode to edit a time range.", ctx.rules.range, "Set Left and Right locators on the ruler to define a range first.")
        }
        "soundSetPlacement" => {
            needs("Switch out of Keysounds mode to edit saved hit placements.", ctx.rules.placement, "Place a saved hit on the timeline first.")
        }
        "undo" => Some("Nothing to undo yet."),
        "redo" => Some("Nothing to redo."),
        "deleteActiveLane" => needs(
            "Switch out of Keysounds mode to delete a lane.",
            ctx.rules.active_lane_deletable,
            "Built-in lanes cannot be deleted. Select a custom sample lane.",
        ),
        "revertOriginal" => needs(
            "Switch out of Keysounds mode to revert the mapset.",
            ctx.rules.original_snapshot,
            "No original backup yet. One is saved on your first save or export.",
        ),
        "undoRevert" => needs("Switch out of Keysounds mode to undo a mapset revert.", ctx.rules.undo_revert, "Only available right after reverting a mapset."),
        "mapsetOverview" | "sharedBase" if ctx.rules.keys_mode => Some("Exit Keysounds mode first."),
        _ if ctx.rules.keys_mode => Some("Unavailable in Keysounds mode. Switch back to Hitsounds or Drums."),
        _ => None,
    }
}

/// Attaches the matching consequence or prerequisite tooltip to a menu/control response.
pub fn attach(response: egui::Response, id: &str, is_enabled: bool, ctx: &HintContext<'_>) -> egui::Response {
    if is_enabled {
        if has_enabled_hover(id) {
            let owned = *ctx;
            return response.on_hover_ui(move |ui| {
                if let Some(text) = enabled_hover(id, &owned) {
                    ui.label(text);
                }
            });
        }
        response
    } else if let Some(reason) = disabled_reason(id, ctx) {
        response.on_disabled_hover_text(reason)
    } else {
        response
    }
}

fn has_enabled_hover(id: &str) -> bool {
    id == "save" || static_hover(id).is_some()
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/ux_hints.rs"]
mod tests;
