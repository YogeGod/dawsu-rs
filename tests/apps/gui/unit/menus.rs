use super::*;
use crate::menus_data::HOVER;
use dawsu_test_support::Scratch;

/// Every command a menu row names is in the editor's catalogue, as the Tauri app's own test
/// checks commands.js (`the_menu_command_list_matches_the_command_catalogue`).
#[test]
fn every_menu_command_is_in_the_catalogue() {
    let scratch = Scratch::new("native-menus");
    let app = Application::with_data_root(scratch.path("data"));
    let catalogue: Vec<String> = app.shortcuts().into_iter().map(|(id, _, _)| id.to_string()).collect();
    let named: Vec<&str> = MENUS.iter().flat_map(|(_, rows)| crate::menus_data::iter_items(rows)).filter_map(|item| item.command).collect();
    assert!(named.len() > 20, "the menus name commands");
    for command in named {
        assert!(catalogue.iter().any(|id| id == command), "{command} is not in the catalogue");
    }
}

/// View › Note colors switches the fill between volume and lane colors and saves the choice.
#[test]
fn kittest_view_note_colors_switches_mode_and_persists() {
    use crate::event_color::{NoteColors, note_colors, read_note_colors};
    use crate::smoke_tests::{build_harness, click_submenu_item, copy_synthetic_multi_diff, open_copied_map};
    let scratch = Scratch::new("kittest-note-colors");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let root = harness.state().app.data_root().to_path_buf();
    assert_eq!(note_colors(), NoteColors::Volume, "Volume is the default");

    click_submenu_item(&mut harness, "View", "Note colors", "Lane color");
    assert_eq!(note_colors(), NoteColors::Lane);
    assert_eq!(read_note_colors(&root), NoteColors::Lane, "the choice is saved");
    let lane = crate::event_color::resolve_hitsound_fill(note_colors(), false, Some(40), Some("#10b981"), None);
    assert_eq!(lane, egui::Color32::from_rgb(0x10, 0xb9, 0x81), "Lane color mode fills with the lane color");
    // A frame reads the saved choice back from the app's data folder (the restart path).
    let other = scratch.path("other-data");
    std::fs::create_dir_all(&other).unwrap();
    crate::event_color::set_note_colors(&other, NoteColors::Volume).unwrap();
    harness.run_steps(2);
    assert_eq!(note_colors(), NoteColors::Lane, "the app's saved choice is loaded again each session");

    click_submenu_item(&mut harness, "View", "Note colors", "Volume");
    assert_eq!(note_colors(), NoteColors::Volume);
    assert_eq!(read_note_colors(&root), NoteColors::Volume);
    let volume = crate::event_color::resolve_hitsound_fill(note_colors(), false, Some(40), Some("#10b981"), None);
    assert_eq!(volume, crate::theme::volume_colour(40), "Volume mode fills with the volume color");
}

/// Each toggle row reads back what it sets, both ways (the map-only one needs a map).
#[test]
fn a_toggle_row_reads_back_what_it_sets() {
    let scratch = Scratch::new("native-menu-toggles");
    let mut app = Application::with_data_root(scratch.path("data"));
    let ids = MENUS
        .iter()
        .flat_map(|(_, rows)| crate::menus_data::iter_items(rows))
        .filter_map(|item| (item.command.is_none() && toggle(&app, item.id).is_some() && item.id != "hsMode" && item.id != "tapRecord").then_some(item.id));
    let ids: Vec<&str> = ids.collect();
    // 11: View › Overview became a command (P3-02b SCR-1a), no longer a toggle row.
    // 12: Playback › Skin sounds only (IDEA-7).
    // 13: View › Reference guide (M4).
    // 14: View › Show sample set merges (M5).
    // 15: Edit › Default hitsounding.
    assert_eq!(ids.len(), 15, "{ids:?}");
    for id in ids {
        for on in [true, false, true] {
            set_toggle(&mut app, id, on);
            assert_eq!(toggle(&app, id), Some(on), "{id}");
        }
    }
}

/// Tauri `menuRules`, `keysoundsSafe` and `keysoundsOff`: rows grey out with nothing to act on,
/// while busy/mid-stroke, and (hit edits) in Keysounds mode; Keysounds Undo/Redo follow the roll's history.
#[test]
fn menu_rows_follow_tauri_s_rules() {
    let idle = Rules { history_len: 2, history_position: 2, ..Rules::default() };
    assert!(!enabled("copy", true, &idle), "nothing selected");
    assert!(enabled("copy", true, &Rules { selection: 1, ..idle }));
    assert!(!enabled("copy", true, &Rules { selection: 1, keys_mode: true, ..idle }), "Keysounds hides the hits");
    assert!(!enabled("copy", true, &Rules { selection: 1, busy: true, ..idle }));
    assert!(enabled("undo", true, &idle));
    assert!(!enabled("undo", true, &Rules { history_position: 0, ..idle }), "nothing to undo");
    assert!(!enabled("redo", true, &idle), "at the newest step");
    assert!(enabled("redo", true, &Rules { history_position: 1, ..idle }));
    assert!(!enabled("undo", true, &Rules { keys_mode: true, keys_can_undo: false, ..idle }));
    assert!(enabled("undo", true, &Rules { keys_mode: true, keys_can_undo: true, ..idle }));
    assert!(!enabled("undo", true, &Rules { keys_mode: true, keys_can_undo: true, busy_job: true, ..idle }));
    assert!(!enabled("redo", true, &Rules { keys_mode: true, keys_can_redo: false, ..idle }));
    assert!(enabled("redo", true, &Rules { keys_mode: true, keys_can_redo: true, ..idle }));
    assert!(!enabled("redo", true, &Rules { keys_mode: true, keys_can_redo: true, busy_job: true, ..idle }));
    assert!(!enabled("editRange", true, &idle));
    assert!(enabled("editRange", true, &Rules { range: true, ..idle }));
    assert!(!enabled("soundSetPlacement", true, &idle));
    assert!(enabled("soundSetPlacement", true, &Rules { placement: true, ..idle }));
    assert!(!enabled("clearDrumStem", true, &idle), "no stem");
    assert!(enabled("toggleStemMonitor", true, &Rules { stem_loaded: true, ..idle }));
    assert!(enabled("deleteActiveLane", true, &Rules { active_lane_deletable: true, ..idle }));
    assert!(!enabled("revertOriginal", true, &idle));
    assert!(enabled("revertOriginal", true, &Rules { original_snapshot: true, ..idle }));
    assert!(!enabled("revertOriginal", true, &Rules { original_snapshot: true, keys_mode: true, ..idle }));
    assert!(!enabled("undoRevert", true, &Rules { undo_revert: true, keys_mode: true, ..idle }));
    assert!(!enabled("sharedBase", true, &Rules { keys_mode: true, ..idle }));
    assert!(enabled("sharedBase", true, &Rules { busy: true, busy_job: false, ..idle }), "document rule allows open stroke");
    assert!(!enabled("sharedBase", true, &Rules { busy_job: true, ..idle }));
    assert!(enabled("export", true, &Rules { keys_mode: true, ..idle }), "document rule stays on in Keysounds");
    let project = Rules { project: true, ..idle };
    assert!(enabled("exportToOsu", true, &project) && enabled("exportToOsu", true, &Rules { keys_mode: true, ..project }));
    assert!(!enabled("exportToOsu", true, &idle), "only a project has it");
    assert!(!enabled("exportToOsu", true, &Rules { busy_job: true, ..project }), "exportToOsu off while job runs");
    assert!(enabled("exportOsz", true, &idle), "exportOsz on when map is open");
    assert!(!enabled("exportOsz", false, &idle), "exportOsz off without map");
    assert!(enabled("exportOsz", true, &Rules { keys_mode: true, ..idle }), "exportOsz stays on in Keysounds");
    assert!(!enabled("exportOsz", true, &Rules { busy_job: true, ..idle }), "exportOsz off while job runs");
    assert!(enabled("save", true, &Rules { keys_mode: true, ..idle }), "keysoundsSafe stays on");
    assert!(enabled("play", true, &Rules { keys_mode: true, ..idle }), "keysoundsSafe stays on");
    for id in ["addBookmark", "previousBookmark", "nextBookmark"] {
        assert!(enabled(id, true, &Rules { keys_mode: true, ..idle }), "{id} stays on in Keysounds, like its key");
    }
    assert!(!enabled("paste", true, &Rules { keys_mode: true, ..idle }), "default edit off in Keysounds");
    assert!(!enabled("selectAll", true, &Rules { keys_mode: true, ..idle }), "default edit off in Keysounds");
    assert!(!enabled("addLane", true, &Rules { keys_mode: true, ..idle }), "default edit off in Keysounds");
    assert!(!enabled("save", true, &Rules { busy: true, ..idle }), "default edit off while busy/stroke");
    assert!(enabled("openMap", false, &idle), "idle row works with no map");
    assert!(enabled("audioOutput", false, &idle), "idle row works with no map");
    assert!(enabled("importOsz", false, &idle), "idle row works with no map");
    assert!(enabled("importOsz", true, &Rules { keys_mode: true, ..idle }), "idle row stays on in Keysounds");
    assert!(enabled("shortcuts", false, &idle), "idle row works with no map");
    assert!(enabled("shortcuts", true, &Rules { keys_mode: true, ..idle }), "idle row stays on in Keysounds");
    assert!(!enabled("openMap", false, &Rules { busy: true, ..idle }), "idle row off while busy");
    assert!(!enabled("importOsz", false, &Rules { busy: true, ..idle }), "idle row off while busy");
    assert!(!enabled("play", false, &idle), "map row off with no map");
    let rows = MENUS.iter().flat_map(|(_, rows)| crate::menus_data::iter_items(rows));
    assert!(!rows.into_iter().any(|item| item.id == "exportStyle"), "the dead \"Generate export style\" stub is gone from the Map menu (P3-01 S4)");
    assert!(enabled("generate", true, &idle), "generate opens when map is open and idle");
    assert!(!enabled("generate", false, &idle), "generate off without map");
    assert!(!enabled("generate", true, &Rules { keys_mode: true, ..idle }), "generate off in Keysounds");
    assert!(WINDOWS.contains(&"viewSettings"), "View > View settings… is wired to Preferences");
    assert!(enabled("viewSettings", true, &idle), "viewSettings opens when map is open and idle");
    assert!(!enabled("viewSettings", false, &idle), "viewSettings off without map");
    assert!(!enabled("viewSettings", true, &Rules { busy: true, ..idle }), "viewSettings off while busy");
    assert!(enabled("viewSettings", true, &Rules { keys_mode: true, ..idle }), "viewSettings stays on in Keysounds");
    assert!(enabled("mapPreview", true, &idle), "mapPreview on when map is open");
    assert!(!enabled("mapPreview", false, &idle), "mapPreview off without map");
    assert!(enabled("mapPreview", true, &Rules { keys_mode: true, ..idle }), "mapPreview stays on in Keysounds");
    assert!(!WINDOWS.contains(&"mapPreview"), "mapPreview renders as a Checkbox, not a plain WINDOWS button");
}

/// On the Overview every menu row is off except the read-only ones (plan P3-02b § 8.1 C1):
/// each row is checked with every rule that could turn it on.
#[test]
fn overview_leaves_only_read_only_rows_on() {
    let allowed = [
        "openMap",
        "openFromOsu",
        "importOsz",
        "openFolder",
        "save",
        "saveProjectAs",
        "export",
        "exportToOsu",
        "exportOsz",
        "startScreen",
        "folders",
        "preferences",
        "jumpToTime",
        "copyOsuTimestamp",
        "play",
        "stop",
        "goToStart",
        "goToEnd",
        "playbackStart",
        "returnOnStop",
        "follow",
        "speed",
        "muteSong",
        "audioOutput",
        "skinSoundsOnly",
        "difficulty",
        "keysounds",
        "previousBookmark",
        "nextBookmark",
        "inspector",
        "browser",
        "volumePanel",
        "mapPreview",
        "laneNames",
        "compactToolbar",
        "songWaveform",
        "mapsetOverview",
        "soundFirst",
        "objectLines",
        "usedOnly",
        "viewSettings",
        "quickStart",
        "extendedTour",
        "shortcuts",
        "helpWiki",
        "helpFaq",
        "helpBugReport",
        "freePlugins",
        "openCrashLogs",
    ];
    let most = Rules {
        selection: 3,
        range: true,
        placement: true,
        history_position: 1,
        history_len: 2,
        stem_loaded: true,
        active_lane_deletable: true,
        original_snapshot: true,
        undo_revert: true,
        project: true,
        ..Rules::default()
    };
    let rows = MENUS.iter().flat_map(|(_, rows)| crate::menus_data::iter_items(rows)).map(|item| item.id);
    for id in rows {
        let on = enabled(id, true, &Rules { overview: true, ..most });
        assert_eq!(on, allowed.contains(&id), "{id} on the Overview");
        assert_eq!(overview_allows(id), allowed.contains(&id), "{id} handler guard");
    }
    for id in ["importMidi", "importManiaHitsounds", "copyHitsounds", "generate", "addBookmark", "addLane", "tapRecord", "undo", "paste"] {
        assert!(!enabled(id, true, &Rules { overview: true, ..most }), "{id} edits the map");
    }
}

/// Playback › Skin sounds only is a checkbox that switches the session flag both ways (IDEA-7).
#[test]
fn kittest_playback_skin_sounds_only_menu_item_toggles_the_flag() {
    use crate::smoke_tests::{build_harness, click_menu_item, copy_fixture_map, open_copied_map};
    let scratch = Scratch::new("kittest-skin-sounds-only");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Skin Only (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    assert!(!harness.state().app.skin_sounds_only());
    click_menu_item(&mut harness, "Playback", "Skin sounds only");
    assert!(harness.state().app.skin_sounds_only(), "the item switches it on");
    assert!(harness.state().app.error().is_none());
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    click_menu_item(&mut harness, "Playback", "Skin sounds only");
    assert!(!harness.state().app.skin_sounds_only(), "and off again");
}

/// Skin sounds only can be switched off on every screen: Keysounds mode and the Overview too.
#[test]
fn skin_sounds_only_stays_on_in_keysounds_mode_and_on_the_overview() {
    let idle = Rules::default();
    assert!(enabled("skinSoundsOnly", true, &idle));
    assert!(enabled("skinSoundsOnly", true, &Rules { keys_mode: true, ..idle }), "Keysounds mode");
    assert!(enabled("skinSoundsOnly", true, &Rules { overview: true, ..idle }), "Overview");
    assert!(HOVER.iter().any(|(id, text)| *id == "skinSoundsOnly" && text.contains("Ignore beatmap hitsounds")));
}

#[test]
fn open_map_has_ctrl_o_shortcut_in_catalogue() {
    let scratch = Scratch::new("native-menu-open-shortcut");
    let app = Application::with_data_root(scratch.path("data"));
    let open_keys = app.shortcuts().into_iter().find(|(id, _, _)| *id == "open").map(|(_, _, k)| k).unwrap_or_default();
    assert!(open_keys.iter().any(|k| k.eq_ignore_ascii_case("Ctrl+O")), "expected Ctrl+O for open, got {open_keys:?}");
}
