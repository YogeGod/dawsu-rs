//! Context-aware consequence and prerequisite tooltip catalog (Wave 1 UX polish).
//!
//! Keeps menu, header, and ribbon explanations in one pure lookup table so:
//! - Consequence actions (`Save`, `Export…`, `Export .osz…`, `Revert…`, etc.) tell mappers
//!   exactly what files they touch before clicking.
//! - Disabled controls explain *why* they are unavailable and how to unlock them.
//! - Unhovered frames perform zero heap allocations (`on_hover_ui` / `&'static str`).

use crate::menus::{self, Rules};
use eframe::egui;

/// Lightweight context read only when building a tooltip.
#[derive(Clone, Copy)]
pub struct HintContext<'a> {
    pub has_map: bool,
    /// Open difficulty filename or `[Version].osu` display label when a map is open.
    pub diff_label: Option<&'a str>,
    pub rules: &'a Rules,
}

/// Plain-English consequence tooltip for an enabled control, when its label alone is not enough.
pub fn enabled_hover(id: &str, ctx: &HintContext<'_>) -> Option<String> {
    match id {
        "save" => Some(match ctx.diff_label {
            Some(diff) => format!("Writes your edits into {diff} only. Other difficulties stay unchanged."),
            None => "Writes your edits into the open .osu file only. Other difficulties stay unchanged.".into(),
        }),
        "export" => Some("Copies hitsounds into other difficulties with a preview and automatic backups. In a project, it writes to the map in osu!.".into()),
        "exportToDifficulties" => Some("Copies the hitsounds of this difficulty into the other ones.".into()),
        "saveProjectAs" => Some("Puts the whole map and everything dawsu! knows about it in one .dawsuhs file. The map in osu! stays as it is.".into()),
        "exportOsz" => Some("Packages the saved mapset folder into a .osz archive for sharing or upload.".into()),
        "exportMidi" => Some("Exports the open difficulty's hitsounds to a standard .mid file.".into()),
        "copyHitsounds" => Some("Copies hitsounds between difficulties with custom matching options.".into()),
        "generate" => Some("Generates a dedicated [Hitsounds] difficulty from this mapset.".into()),
        "revert" => Some("Discards unsaved edits and reloads the last saved .osu file.".into()),
        "revertOriginal" => Some("Restores the mapset from the pre-edit original backup snapshot.".into()),
        "undoRevert" => Some("Restores the files that were replaced by the last mapset revert.".into()),
        "reloadInOsu" => Some("Asks osu! to reload the last saved beatmap. Check for unsaved changes before confirming.".into()),
        "skinSoundsOnly" => Some("Plays default skin sounds, like osu!'s 'Ignore beatmap hitsounds'. Saved files do not change.".into()),
        "toggleStemMonitor" => Some("Flips playback between the full song and the separated drum stem (T).".into()),
        "clearDrumStem" => Some("Unloads the attached drum stem from this session. Cached files stay on disk.".into()),
        "sharedBase" => Some("Edits hitsounds shared across every difficulty in this mapset.".into()),
        "deleteActiveLane" => Some("Removes the active custom sample lane and its hits (Undoable).".into()),
        _ => crate::menus_data::HOVER.iter().find(|(row, _)| *row == id).map(|(_, text)| (*text).to_string()),
    }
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
    match id {
        "toggleStemMonitor" | "clearDrumStem" if !ctx.rules.stem_loaded => {
            Some("No drum stem yet. Click Drums on the Song header or Playback › Separate drums (AI)…")
        }
        "cut" | "copy" | "delete" | "duplicate" | "quantize" | "repeat" | "saveSoundSet" => {
            if ctx.rules.keys_mode {
                Some("Switch out of Keysounds mode to edit hitsound hits.")
            } else if ctx.rules.selection == 0 {
                Some("Select one or more hits on the timeline first.")
            } else {
                None
            }
        }
        "editRange" => {
            if ctx.rules.keys_mode {
                Some("Switch out of Keysounds mode to edit a time range.")
            } else if !ctx.rules.range {
                Some("Set Left and Right locators on the ruler to define a range first.")
            } else {
                None
            }
        }
        "soundSetPlacement" => {
            if ctx.rules.keys_mode {
                Some("Switch out of Keysounds mode to edit saved hit placements.")
            } else if !ctx.rules.placement {
                Some("Place a saved hit on the timeline first.")
            } else {
                None
            }
        }
        "undo" => Some("Nothing to undo yet."),
        "redo" => Some("Nothing to redo."),
        "deleteActiveLane" => {
            if ctx.rules.keys_mode {
                Some("Switch out of Keysounds mode to delete a lane.")
            } else if !ctx.rules.active_lane_deletable {
                Some("Built-in lanes cannot be deleted. Select a custom sample lane.")
            } else {
                None
            }
        }
        "revertOriginal" => {
            if ctx.rules.keys_mode {
                Some("Switch out of Keysounds mode to revert the mapset.")
            } else if !ctx.rules.original_snapshot {
                Some("No original backup yet. One is saved on your first save or export.")
            } else {
                None
            }
        }
        "undoRevert" => {
            if ctx.rules.keys_mode {
                Some("Switch out of Keysounds mode to undo a mapset revert.")
            } else if !ctx.rules.undo_revert {
                Some("Only available right after reverting a mapset.")
            } else {
                None
            }
        }
        "mapsetOverview" | "sharedBase" if ctx.rules.keys_mode => Some("Exit Keysounds mode first."),
        _ if ctx.rules.keys_mode => Some("Unavailable in Keysounds mode. Switch back to Hitsounds or Drums."),
        _ => None,
    }
}

/// Attaches the matching consequence or prerequisite tooltip to a menu/control response.
/// Performs zero heap allocations when the widget is not hovered.
pub fn attach(response: egui::Response, id: &str, is_enabled: bool, ctx: &HintContext<'_>) -> egui::Response {
    if is_enabled {
        // Check hover before allocating any dynamic tooltip string.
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
    matches!(
        id,
        "save"
            | "export"
            | "exportToDifficulties"
            | "saveProjectAs"
            | "exportOsz"
            | "exportMidi"
            | "copyHitsounds"
            | "generate"
            | "revert"
            | "revertOriginal"
            | "undoRevert"
            | "reloadInOsu"
            | "skinSoundsOnly"
            | "toggleStemMonitor"
            | "clearDrumStem"
            | "sharedBase"
            | "deleteActiveLane"
    ) || crate::menus_data::HOVER.iter().any(|(row, _)| *row == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx<'a>(has_map: bool, diff_label: Option<&'a str>, rules: &'a Rules) -> HintContext<'a> {
        HintContext { has_map, diff_label, rules }
    }

    #[test]
    fn consequence_tooltips_name_open_diff_and_cover_save_export_copy_revert() {
        let rules = Rules::default();
        let c = ctx(true, Some("[Hard].osu"), &rules);
        assert!(enabled_hover("save", &c).unwrap().contains("[Hard].osu"));
        assert!(enabled_hover("export", &c).unwrap().contains("backups"));
        assert!(enabled_hover("exportOsz", &c).unwrap().contains(".osz"));
        assert!(enabled_hover("copyHitsounds", &c).unwrap().contains("Copies hitsounds"));
        assert!(enabled_hover("revert", &c).unwrap().contains("Discards unsaved edits"));
        assert!(enabled_hover("skinSoundsOnly", &c).unwrap().contains("Ignore beatmap hitsounds"));
        // Every id advertised by `has_enabled_hover` yields `Some`.
        for id in [
            "save",
            "export",
            "exportOsz",
            "exportMidi",
            "copyHitsounds",
            "generate",
            "revert",
            "revertOriginal",
            "undoRevert",
            "reloadInOsu",
            "skinSoundsOnly",
            "toggleStemMonitor",
            "clearDrumStem",
            "sharedBase",
            "deleteActiveLane",
        ] {
            assert!(has_enabled_hover(id), "{id}");
            assert!(enabled_hover(id, &c).is_some(), "{id}");
        }
    }

    #[test]
    fn disabled_reasons_explain_prerequisites_and_unlock_steps() {
        let idle = Rules::default();
        assert!(disabled_reason("save", &ctx(false, None, &idle)).unwrap().contains("Open a map"));
        assert!(disabled_reason("toggleStemMonitor", &ctx(true, None, &idle)).unwrap().contains("Drums"));
        assert!(disabled_reason("copy", &ctx(true, None, &idle)).unwrap().contains("Select"));
        assert!(disabled_reason("editRange", &ctx(true, None, &idle)).unwrap().contains("locators"));
        assert!(disabled_reason("undo", &ctx(true, None, &idle)).unwrap().contains("undo"));
        assert!(disabled_reason("deleteActiveLane", &ctx(true, None, &idle)).unwrap().contains("custom sample lane"));
        assert!(disabled_reason("revertOriginal", &ctx(true, None, &idle)).unwrap().contains("original backup"));

        let overview = Rules { overview: true, ..idle };
        assert!(disabled_reason("undo", &ctx(true, None, &overview)).unwrap().contains("Overview"));

        let busy = Rules { busy_job: true, ..idle };
        assert!(disabled_reason("export", &ctx(true, None, &busy)).unwrap().contains("background"));

        let keys = Rules { keys_mode: true, selection: 2, ..idle };
        assert!(disabled_reason("copy", &ctx(true, None, &keys)).unwrap().contains("Keysounds"));
        assert!(disabled_reason("soundSetPlacement", &ctx(true, None, &keys)).unwrap().contains("Keysounds"));
        assert!(disabled_reason("revertOriginal", &ctx(true, None, &keys)).unwrap().contains("Keysounds"));
        assert!(disabled_reason("undoRevert", &ctx(true, None, &keys)).unwrap().contains("Keysounds"));
    }
}
