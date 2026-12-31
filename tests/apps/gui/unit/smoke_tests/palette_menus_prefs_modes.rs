//! Phase 3 — Command Palette, Menus, Preferences & Workspace Modes user journeys
//! (`palette.rs`, `menus.rs`, `prefs.rs`, `mixer.rs`, `roll.rs`, `start.rs`).

use super::{
    CRAMPED_SIZE, CTRL, Scratch, assert_label_in_viewport, assert_rect_in_viewport, build_harness, build_harness_with_size, click_menu_item,
    copy_synthetic_multi_diff, open_copied_map, replace_focused_text, selection_count, total_hits,
};
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::Instant;

#[test]
fn command_palette_typing_isolation_arrow_nav_execute_and_esc() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-palette");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let initial_hits = total_hits(harness.state());
    let initial_tool = harness.state().app.tool();
    assert!(initial_hits > 0);

    // Select all hits first so a leaked Delete key would visibly destroy beatmap data.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    assert_eq!(selection_count(harness.state()), initial_hits);

    // 1. Open Command Palette via real Ctrl+K shortcut.
    harness.key_press_modifiers(CTRL, egui::Key::K);
    harness.run_steps(3);
    assert!(harness.state().palette.is_open(), "Ctrl+K must open Command Palette");
    assert!(
        harness.query_by_role_and_label(egui::accesskit::Role::TextInput, "Command palette search").is_some(),
        "Command Palette search input must expose accessible label"
    );

    // 2. Type shortcut-colliding queries ('delete', 'a', 'z', 's') and verify zero beatmap mutation.
    for query in ["delete", "a", "z", "s"] {
        replace_focused_text(&mut harness, query);
        harness.run_steps(2);
        assert_eq!(total_hits(harness.state()), initial_hits, "Typing {query:?} in Command Palette must NOT delete or add beatmap hits");
        assert_eq!(harness.state().app.tool(), initial_tool, "Typing {query:?} in Command Palette must NOT switch editor tool");
        assert!(!harness.state().app.is_dirty(), "Typing {query:?} in Command Palette must NOT dirty the beatmap");
    }

    // 3. Esc closes cleanly without running any command or mutating the map.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().palette.is_open(), "Esc must close Command Palette");
    assert_eq!(total_hits(harness.state()), initial_hits);
    assert!(!harness.state().app.is_dirty());

    // Clear selection via Esc on timeline so we can verify executing "Select all" from the palette.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert_eq!(selection_count(harness.state()), 0);

    // 4. Re-open via Ctrl+K, filter to "select all", arrow down & back up, press Enter to execute.
    harness.key_press_modifiers(CTRL, egui::Key::K);
    harness.run_steps(3);
    assert!(harness.state().palette.is_open());

    replace_focused_text(&mut harness, "select all");
    harness.run_steps(2);
    assert!(
        harness.query_by_role_and_label(egui::accesskit::Role::Button, "Select all hits").is_some(),
        "Command Palette matching rows must expose accessible Button labels"
    );

    // Arrow through matches (down then up returns to top "Select all" match), then press Enter.
    harness.key_press(egui::Key::ArrowDown);
    harness.step();
    harness.key_press(egui::Key::ArrowUp);
    harness.step();
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);

    assert!(!harness.state().palette.is_open(), "Enter on Command Palette must close the palette");
    assert_eq!(selection_count(harness.state()), initial_hits, "Executing 'Select all' from Command Palette must select all hits");
    assert_eq!(total_hits(harness.state()), initial_hits);
    assert!(!harness.state().app.is_dirty());
    assert!(harness.state().app.error().is_none());
    eprintln!("[timing] palette_journey: {} ms", t0.elapsed().as_millis());
}

#[test]
fn menus_and_workspace_mode_switching_with_start_screen_shortcut_gating() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-modes");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let initial_hits = total_hits(harness.state());
    let initial_tool = harness.state().app.tool();
    assert!(!harness.state().start.home);
    assert!(!harness.state().keys_mode);
    assert!(!harness.state().mixer.open);

    // 1. Switch bottom drawer to the Mixer tab, verify visible strips + Mute toggle,
    //    close via View -> Volume and Mixer menu, then toggle back on and off via toolbar button.
    harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Mixer").click();
    harness.run_steps(3);
    assert!(harness.state().mixer.open, "Mixer tab must open Mixer view inside the drawer");
    assert!(harness.state().mixer_rect.is_some(), "Mixer drawer must paint a non-empty rect");
    assert!(harness.query_by_label("Master output").is_some());

    let mute_before = harness.state().app.preferences().song_muted;
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Mute Song").click();
    harness.run_steps(2);
    assert_ne!(harness.state().app.preferences().song_muted, mute_before, "Clicking Mixer 'Mute Song' button must toggle song mute state");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Mute Song").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.preferences().song_muted, mute_before);

    click_menu_item(&mut harness, "View", "Volume and Mixer");
    assert!(!harness.state().view.mixer && !harness.state().app.preferences().show_controller, "View -> Volume and Mixer must hide the Volume and Mixer panel");
    assert!(harness.state().mixer_rect.is_none());
    // Re-enable Volume and Mixer via toolbar button (restoring Mixer tab), then hide the drawer via toolbar button.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer").click();
    harness.run_steps(3);
    assert!(harness.state().app.preferences().show_controller && harness.state().view.mixer && harness.state().mixer_rect.is_some());
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer").click();
    harness.run_steps(2);
    assert!(!harness.state().app.preferences().show_controller && !harness.state().view.mixer && harness.state().mixer_rect.is_none());

    // 2. Switch to Keysounds piano roll via real mode pill, verify visible Keysounds markers,
    //    then switch back to Hitsounds via the Hitsounds mode pill.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode, "Clicking 'Keysounds' pill must enter Keysounds mode");
    assert!(harness.state().roll.summary.is_some(), "Keysounds mode must load the piano roll summary");
    assert!(
        harness.query_by_role_and_label(egui::accesskit::Role::Button, "Export to Hitsounds").is_some(),
        "Keysounds Inspector footer must render accessible 'Export to Hitsounds' button"
    );

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Hitsounds").click();
    harness.run_steps(3);
    assert!(!harness.state().keys_mode, "Clicking 'Hitsounds' pill must return to Hitsounds editor mode");
    assert_eq!(total_hits(harness.state()), initial_hits);

    // 3. Select all hits, switch to Start screen via File -> Start screen, verify editing shortcuts
    //    stay strictly blocked while on Start screen, then click 'Resume editing' to restore intact.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    assert_eq!(selection_count(harness.state()), initial_hits);

    click_menu_item(&mut harness, "File", "Start screen");
    assert!(harness.state().start.home, "File -> Start screen must open Start screen");
    assert!(harness.query_by_label("Recent").is_some(), "Start screen must list the recent maps");
    assert!(
        harness.query_by_role_and_label(egui::accesskit::Role::Button, "Resume editing").is_some(),
        "Start screen must render accessible 'Resume editing' button while map is open"
    );

    // Press editing/transport shortcuts while on Start screen — none may mutate or play hidden map.
    harness.key_press(egui::Key::Delete);
    harness.step();
    harness.key_press(egui::Key::Num3);
    harness.step();
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.step();
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);

    assert_eq!(total_hits(harness.state()), initial_hits, "Delete on Start screen must NOT mutate hidden open beatmap");
    assert_eq!(harness.state().app.tool(), initial_tool, "Tool key on Start screen must NOT change editor tool");
    assert!(!harness.state().app.is_dirty());
    assert!(!harness.state().app.is_playing());

    // Return to editor via real 'Resume editing' button and confirm open map + selection intact.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Resume editing").click();
    harness.run_steps(3);
    assert!(!harness.state().start.home, "'Resume editing' must return to editor");
    assert_eq!(total_hits(harness.state()), initial_hits);
    assert_eq!(selection_count(harness.state()), initial_hits);
    assert!(harness.state().app.error().is_none());
    eprintln!("[timing] modes_journey: {} ms", t0.elapsed().as_millis());
}

#[test]
fn preferences_f1_tabs_filter_isolation_toggle_and_close() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-prefs");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let initial_hits = total_hits(harness.state());
    let initial_tool = harness.state().app.tool();

    // Select all hits so any leaked Delete shortcut inside Preferences would immediately show up.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    assert_eq!(selection_count(harness.state()), initial_hits);

    // 1. Open Preferences via real F1 shortcut -> lands on Shortcuts tab.
    harness.key_press(egui::Key::F1);
    harness.run_steps(3);
    assert!(harness.state().prefs.open, "F1 must open Preferences");
    assert_eq!(harness.state().prefs.tab, "shortcuts", "F1 must open Shortcuts tab");

    // 2. Type shortcut-colliding keys inside Shortcuts search input; verify zero map leakage.
    let filter_input = harness.get_by_role_and_label(egui::accesskit::Role::TextInput, "Search commands or keys");
    filter_input.click();
    harness.run_steps(2);
    for text in ["delete", "z", "3"] {
        replace_focused_text(&mut harness, text);
        harness.run_steps(2);
        assert_eq!(total_hits(harness.state()), initial_hits);
        assert_eq!(harness.state().app.tool(), initial_tool);
        assert!(!harness.state().app.is_dirty());
    }
    replace_focused_text(&mut harness, "delete");
    harness.run_steps(2);
    assert!(harness.query_all_by_label_contains("Delete").next().is_some(), "Shortcuts filter 'delete' must show matching Delete command");

    // Close via Esc.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().prefs.open, "Esc must close Preferences");

    // 3. Re-open via File -> Preferences… (lands on General), click tabs by label, toggle a setting.
    click_menu_item(&mut harness, "File", "Preferences…");
    assert!(harness.state().prefs.open);
    assert_eq!(harness.state().prefs.tab, "general");

    for (tab_label, expected_id) in
        [("Folders", "folders"), ("Audio output", "audio"), ("Editor view", "view"), ("Shortcuts", "shortcuts"), ("Editor view", "view")]
    {
        harness.get_by_role_and_label(egui::accesskit::Role::Button, tab_label).click();
        harness.run_steps(2);
        assert_eq!(harness.state().prefs.tab, expected_id, "Clicking Preferences tab {tab_label:?} must activate {expected_id:?}");
    }

    let before_obj_lines = harness.state().app.preferences().object_lines;
    harness.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show object lines").click();
    harness.run_steps(2);
    assert_ne!(harness.state().app.preferences().object_lines, before_obj_lines, "Toggling 'Show object lines' in Preferences must update preferences");
    // Restore original value.
    harness.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show object lines").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.preferences().object_lines, before_obj_lines);

    // Close via real footer Close button (header also has an '×' button labelled "Close").
    let close_btn = harness
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Close")
        .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("Preferences footer Close button must render");
    close_btn.click();
    harness.run_steps(2);
    assert!(!harness.state().prefs.open, "Close button must close Preferences");
    assert_eq!(total_hits(harness.state()), initial_hits);
    assert!(harness.state().app.error().is_none());
    eprintln!("[timing] prefs_journey: {} ms", t0.elapsed().as_millis());
}

#[test]
fn phase3_palette_prefs_mixer_and_keysounds_fit_cramped_viewport() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-phase3-cramped");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);

    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source);
    let viewport = harness.ctx.content_rect();

    // 1. Command Palette at 1024x640.
    harness.key_press_modifiers(CTRL, egui::Key::K);
    harness.run_steps(3);
    assert!(harness.state().palette.is_open());
    let search_rect = harness.get_by_role_and_label(egui::accesskit::Role::TextInput, "Command palette search").rect();
    assert_rect_in_viewport(search_rect, viewport, "Palette search input (1024x640)");
    replace_focused_text(&mut harness, "select all");
    harness.run_steps(2);
    assert_label_in_viewport(&harness, "Select all hits", "Palette row (1024x640)");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);

    // 2. Preferences at 1024x640.
    click_menu_item(&mut harness, "File", "Preferences…");
    assert!(harness.state().prefs.open);
    for label in ["General", "Shortcuts", "Editor view"] {
        let r = harness.get_by_role_and_label(egui::accesskit::Role::Button, label).rect();
        assert_rect_in_viewport(r, viewport, &format!("Preferences {label} (1024x640)"));
    }
    let close_buttons: Vec<_> = harness.query_all_by_role_and_label(egui::accesskit::Role::Button, "Close").collect();
    assert!(close_buttons.len() >= 2, "Preferences must render both header '×' and footer 'Close' buttons");
    for (idx, btn) in close_buttons.into_iter().enumerate() {
        assert_rect_in_viewport(btn.rect(), viewport, &format!("Preferences Close[{idx}] (1024x640)"));
    }
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);

    // 3. Mixer drawer at 1024x640.
    harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Mixer").click();
    harness.run_steps(3);
    let mixer_rect = harness.state().mixer_rect.expect("Mixer rect must be painted at 1024x640");
    assert_rect_in_viewport(mixer_rect, viewport, "Mixer drawer (1024x640)");
    assert_label_in_viewport(&harness, "Master output", "Mixer Master output (1024x640)");
    let mute_rect = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Mute Song").rect();
    assert_rect_in_viewport(mute_rect, viewport, "Mixer Mute Song (1024x640)");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer").click();
    harness.run_steps(2);
    assert!(!harness.state().app.preferences().show_controller && harness.state().mixer_rect.is_none());

    // 4. Keysounds mode at 1024x640.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds").click();
    harness.run_steps(3);
    for label in ["Hitsounds", "Keysounds", "Export to Hitsounds"] {
        let r = harness.get_by_role_and_label(egui::accesskit::Role::Button, label).rect();
        assert_rect_in_viewport(r, viewport, &format!("Keysounds {label} (1024x640)"));
    }
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Hitsounds").click();
    harness.run_steps(2);

    assert!(harness.state().app.error().is_none());
    eprintln!("[timing] phase3_cramped: {} ms", t0.elapsed().as_millis());
}

#[test]
fn user_facing_strings_have_no_jargon() {
    fn collect_labels(rows: &'static [crate::menus_data::Row], out: &mut Vec<&'static str>) {
        for row in rows {
            match *row {
                crate::menus_data::Row::Separator => {}
                crate::menus_data::Row::Item { label, .. } => out.push(label),
                crate::menus_data::Row::Submenu { label, rows } => {
                    out.push(label);
                    collect_labels(rows, out);
                }
            }
        }
    }
    let mut labels: Vec<&str> = Vec::new();
    for (_, rows) in crate::menus_data::MENUS.iter() {
        collect_labels(rows, &mut labels);
    }
    labels.extend(crate::prefs::TABS.iter().map(|(_, label)| *label));
    labels.extend(crate::lane_menu::Item::ALL.iter().map(|item| item.label()));
    for label in labels {
        let words: Vec<String> = label.to_lowercase().split(|c: char| !c.is_alphanumeric()).map(str::to_owned).collect();
        assert!(!label.contains("Right Zone"), "jargon in {label:?}");
        for jargon in ["colour", "colours", "pill", "chip", "popover", "modal"] {
            assert!(!words.iter().any(|w| w == jargon), "jargon {jargon:?} in {label:?}");
        }
    }
}

#[test]
fn menus_have_no_detection_or_graph_items() {
    let rows: Vec<(&str, &str)> =
        crate::menus_data::MENUS.iter().flat_map(|(_, rows)| crate::menus_data::iter_items(rows)).map(|item| (item.id, item.label)).collect();
    for (id, label) in &rows {
        let lower = label.to_lowercase();
        assert!(!lower.contains("node graph") && !lower.contains("detection"), "removed feature still in a menu: {label}");
        assert!(!matches!(*id, "drumDetection" | "nodeGraph"), "removed menu id: {id}");
    }
    assert!(!crate::menus::WINDOWS.iter().any(|w| matches!(*w, "drumDetection" | "nodeGraph")));
    // + Stem stays as a listening aid.
    for id in ["separateDrumsAi", "attachDrumStem", "clearDrumStem"] {
        assert!(rows.iter().any(|(row, _)| *row == id), "missing {id}");
        assert!(crate::menus::WINDOWS.contains(&id), "{id} must open its window");
    }
}

#[test]
fn volume_and_mixer_drawer_toggle_hides_drawer_and_remembers_active_tab() {
    let scratch = Scratch::new("kittest-volume-mixer-drawer-toggle");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let drawer_toggled =
        |h: &egui_kittest::Harness<'_, crate::Native>| h.get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer").accesskit_node().toggled();

    // Initial state: bottom drawer visible on the Volume tab.
    assert!(harness.state().app.preferences().show_controller, "drawer starts visible");
    assert!(!harness.state().mixer.open && !harness.state().view.mixer, "drawer starts on Volume tab");
    assert_eq!(drawer_toggled(&harness), Some(egui::accesskit::Toggled::True), "toolbar button is lit while drawer is visible");

    // (a) On Volume tab: toggling off hides the whole drawer; toggling back on restores Volume tab.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer").click();
    harness.run_steps(3);
    assert!(!harness.state().app.preferences().show_controller, "toggling off from Volume hides the drawer");
    assert!(!harness.state().view.mixer && !harness.state().mixer.open && harness.state().mixer_rect.is_none());
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Tab, "Volume").is_none(), "Volume tab is gone while drawer is hidden");
    assert_eq!(drawer_toggled(&harness), Some(egui::accesskit::Toggled::False));

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer").click();
    harness.run_steps(3);
    assert!(harness.state().app.preferences().show_controller, "toggling back on re-opens the drawer");
    assert!(!harness.state().mixer.open && !harness.state().view.mixer && harness.state().mixer_rect.is_none(), "Volume tab is restored");
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Tab, "Volume").is_some(), "Volume tab renders again");
    assert_eq!(drawer_toggled(&harness), Some(egui::accesskit::Toggled::True));

    // (b) Switch to Mixer tab: toggling off hides the whole drawer while remembering Mixer; toggling back on restores Mixer.
    harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Mixer").click();
    harness.run_steps(3);
    assert!(harness.state().mixer.open && harness.state().view.mixer && harness.state().mixer_rect.is_some());

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer").click();
    harness.run_steps(3);
    assert!(!harness.state().app.preferences().show_controller, "toggling off from Mixer hides the drawer");
    assert!(!harness.state().view.mixer && harness.state().mixer_rect.is_none(), "Mixer is no longer painted while drawer is hidden");
    assert!(harness.state().mixer.open, "active Mixer tab stays remembered while drawer is hidden");
    assert_eq!(drawer_toggled(&harness), Some(egui::accesskit::Toggled::False));

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer").click();
    harness.run_steps(3);
    assert!(harness.state().app.preferences().show_controller, "toggling back on re-opens the drawer");
    assert!(harness.state().mixer.open && harness.state().view.mixer && harness.state().mixer_rect.is_some(), "Mixer tab is restored");
    assert_eq!(drawer_toggled(&harness), Some(egui::accesskit::Toggled::True));
}

#[test]
fn ctrl_k_stays_closed_while_the_start_screen_covers_the_editor() {
    let scratch = Scratch::new("kittest-palette-start");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    assert!(selection_count(harness.state()) > 0);

    harness.state_mut().start.home = true;
    harness.run_steps(2);
    harness.key_press_modifiers(CTRL, egui::Key::K);
    harness.run_steps(2);
    assert!(!harness.state().palette.is_open(), "the palette does not open over the song list");

    harness.state_mut().start.home = false;
    harness.run_steps(2);
    harness.key_press_modifiers(CTRL, egui::Key::K);
    harness.run_steps(2);
    assert!(harness.state().palette.is_open(), "back in the editor it opens");
}
