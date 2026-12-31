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
