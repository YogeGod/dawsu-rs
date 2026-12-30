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
mod tests {
    use super::*;

    fn ctx<'a>(has_map: bool, diff_label: Option<&'a str>, rules: &'a Rules) -> HintContext<'a> {
        HintContext { has_map, diff_label, project: false, rules }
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
            "exportToOsu",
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
    fn the_tooltip_of_save_says_what_it_writes() {
        let rules = Rules::default();
        let map = ctx(true, Some("Song [Hard].osu"), &rules);
        let others = "and your keysounds in dawsu!'s own file. Other difficulties change only when \"Also export to my difficulties\" is on.";
        assert_eq!(enabled_hover("save", &map).unwrap(), format!("Saves your hitsounds in Song [Hard].osu {others}"));
        assert_eq!(enabled_hover("save", &ctx(true, None, &rules)).unwrap(), format!("Saves your hitsounds in the open difficulty {others}"));
        let project = HintContext { project: true, ..map };
        assert_eq!(enabled_hover("save", &project).unwrap(), "Saves everything in the project file. The map in osu! stays as it is.");
    }

    #[test]
    fn the_tooltips_of_both_exports_say_where_they_write() {
        let rules = Rules { project: true, ..Rules::default() };
        let map = ctx(true, None, &rules);
        assert!(!enabled_hover("export", &map).unwrap().contains("project"));
        let project = HintContext { project: true, ..map };
        let inside = enabled_hover("export", &project).unwrap();
        assert!(inside.contains("difficulties of the project") && inside.contains("The map in osu! stays as it is."), "{inside}");
        assert!(enabled_hover("exportToOsu", &project).unwrap().contains("into the map in osu!"));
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
