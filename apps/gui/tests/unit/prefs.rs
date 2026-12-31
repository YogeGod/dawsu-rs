use super::*;

#[test]
fn the_scan_summary_equals_the_recorded_js() {
    let cases: serde_json::Value = serde_json::from_str(include_str!("../../src/cases/scan-summary.json")).unwrap();
    for x in cases.as_array().unwrap() {
        let n = |i: usize| x[i].as_u64().unwrap() as usize;
        assert_eq!(scan_summary(n(0), n(1), n(2)), x[3].as_str().unwrap(), "{x}");
    }
}

#[test]
fn the_audio_checks_equal_the_recorded_js() {
    let cases: serde_json::Value = serde_json::from_str(include_str!("../../src/cases/audio-prefs.json")).unwrap();
    for x in cases.as_array().unwrap() {
        let s = |i: usize| x[i].as_str().unwrap();
        assert_eq!(buffer_error(s(0), s(1)), s(5), "{x}");
        assert_eq!(asio_driver_missing(s(0), s(2)), x[6].as_bool().unwrap(), "{x}");
        assert_eq!(can_apply(x[3].as_bool().unwrap(), s(4), s(0), s(2), s(1)), x[7].as_bool().unwrap(), "{x}");
    }
}

#[test]
fn tab_normalization_covers_view_and_midi_aliases() {
    assert_eq!(normalize_tab("view"), "view");
    assert_eq!(normalize_tab("midi"), "midi");
    assert_eq!(normalize_tab("vst3"), "midi");
    assert_eq!(normalize_tab("unknown"), "general");
    assert!(TABS.iter().any(|(id, label)| *id == "view" && *label == "Editor view"));
    assert!(TABS.iter().any(|(id, label)| *id == "midi" && *label == "MIDI Input & VST3"));
}

#[test]
fn midi_port_selection_matches_connected_or_reports_disconnected() {
    let ports = vec!["Launchpad Mini".to_string(), "Roland TD-17".to_string()];
    assert_eq!(selected_midi_port_index(None, &ports), None);
    assert_eq!(selected_midi_port_index(Some(""), &ports), None);
    assert_eq!(selected_midi_port_index(Some("Roland TD-17"), &ports), Some(1));
    assert_eq!(selected_midi_port_index(Some("Missing Pad"), &ports), None);
    assert_eq!(midi_port_label(None, &ports), "First available port");
    assert_eq!(midi_port_label(Some("Launchpad Mini"), &ports), "Launchpad Mini");
    assert_eq!(midi_port_label(Some("Missing Pad"), &ports), "Missing Pad (not connected)");
}

#[test]
fn midi_input_port_persists_in_application_preferences() {
    let scratch = dawsu_test_support::Scratch::new("native-prefs-midi-port");
    let data = scratch.path("data");
    {
        let mut app = Application::with_data_root(data.clone());
        assert_eq!(app.preferences().midi_input_port, None);
        app.set_midi_input_port(Some("Roland TD-17".into()));
        assert_eq!(app.preferences().midi_input_port.as_deref(), Some("Roland TD-17"));
    }
    let reloaded = Application::with_data_root(data);
    assert_eq!(reloaded.preferences().midi_input_port.as_deref(), Some("Roland TD-17"));
}

mod kittest {
    use crate::Native;
    use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map, palette_lock};
    use dawsu_test_support::Scratch;
    use eframe::egui;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn click(harness: &mut Harness<'_, Native>, label: &str) {
        harness.get_by_label(label).click();
        harness.run_steps(3);
    }

    fn keys(harness: &Harness<'_, Native>) -> Vec<(String, Vec<String>)> {
        harness.state().app.shortcuts().into_iter().map(|(id, _, keys)| (id.to_string(), keys.iter().map(|k| k.to_string()).collect())).collect()
    }

    /// Rebinds the first shortcut to F7 through the capture, as a user does.
    fn rebind_first(harness: &mut Harness<'_, Native>) {
        let id = harness.state().app.shortcuts().first().map(|(id, _, _)| id.to_string()).expect("a shortcut");
        harness.state_mut().prefs.capturing = Some(id);
        harness.run_steps(2);
        harness.key_press(egui::Key::F7);
        harness.run_steps(3);
    }

    #[test]
    fn the_updates_tab_links_the_privacy_note() {
        let _palette = palette_lock();
        let scratch = Scratch::new("prefs-privacy-link");
        let mut harness = build_harness(&scratch);
        harness.state_mut().prefs.show_tab("updates");
        harness.run_steps(3);
        assert!(harness.query_by_label("Check for updates automatically").is_some(), "the update switch");
        assert!(harness.query_by_label("Privacy note").is_some(), "the privacy link sits under the update switch");
        let summary = "No telemetry. dawsu! only goes online for update checks, the + Stem model and free SoundFonts.";
        assert!(harness.query_by_label(summary).is_some(), "the three cases of PRIVACY.md in one line");
        assert!(super::super::PRIVACY_URL.ends_with("/PRIVACY.md"));
    }

    #[test]
    fn only_windows_offers_to_download_an_update() {
        let _palette = palette_lock();
        let scratch = Scratch::new("prefs-update-button");
        let mut harness = build_harness(&scratch);
        harness.state_mut().prefs.show_tab("updates");
        harness.state_mut().prefs.update_check = Some(Ok(crate::updater::UpdateCheckResult {
            current_version: "2.5.0-beta.1".into(),
            latest_version: "9.0.0".into(),
            update_available: true,
            is_installed: false,
            release_url: "https://github.com/YogeGod/dawsu-rs/releases/tag/v9.0.0".into(),
            notes: String::new(),
            installer_url: None,
            installer_name: None,
            portable_url: None,
            sha256sums_url: None,
        }));
        harness.run_steps(3);
        assert!(harness.query_by_label("Open release page").is_some());
        assert_eq!(harness.query_by_label("Download & verify update").is_some(), cfg!(windows));
    }

    #[test]
    fn resetting_all_shortcuts_asks_first() {
        let _palette = palette_lock();
        let scratch = Scratch::new("prefs-reset-shortcuts");
        let mut harness = build_harness(&scratch);
        harness.state_mut().prefs.show_tab("shortcuts");
        harness.run_steps(3);
        let defaults = keys(&harness);
        rebind_first(&mut harness);
        let custom = keys(&harness);
        assert_ne!(custom, defaults, "the capture rebinds a shortcut");
        assert_eq!(harness.query_all_by_label("Reset all").count(), 1, "one reset on the Shortcuts tab");

        click(&mut harness, "Reset all");
        assert_eq!(keys(&harness), custom, "the reset button alone changes nothing");
        assert!(harness.query_by_label("Reset every shortcut and the wheel to the preset?").is_some(), "it asks first");
        assert!(harness.get_by_label("Cancel").is_focused(), "keyboard focus starts on Cancel");
        click(&mut harness, "Cancel");
        assert_eq!(keys(&harness), custom, "Cancel keeps the shortcuts");
        assert!(harness.query_by_label("Reset all shortcuts").is_none());

        click(&mut harness, "Reset all");
        click(&mut harness, "Reset all shortcuts");
        assert_eq!(keys(&harness), defaults, "the confirm resets every shortcut");
    }

    #[test]
    fn restoring_default_colors_asks_first() {
        let _palette = palette_lock();
        let scratch = Scratch::new("prefs-reset-colors");
        let mut harness = build_harness(&scratch);
        let mut custom = crate::schemes::ColorConfig::default();
        custom.rows.insert("accent".into(), crate::schemes::row_start_hsb(&crate::schemes::COLOR_ROWS[1], &custom.scheme));
        crate::schemes::write_in(harness.state().app.data_root(), &custom).expect("save the custom colors");
        harness.state_mut().prefs.show_tab("colours");
        harness.run_steps(3);
        assert_eq!(harness.state().prefs.colours, custom);

        click(&mut harness, "Defaults");
        assert_eq!(harness.state().prefs.colours, custom, "Defaults alone keeps the custom colors");
        click(&mut harness, "Cancel");
        assert_eq!(harness.state().prefs.colours, custom, "Cancel keeps the custom colors");

        click(&mut harness, "Defaults");
        click(&mut harness, "Restore default colors");
        assert_eq!(harness.state().prefs.colours, crate::schemes::ColorConfig::default());
        assert_eq!(crate::schemes::read_in(harness.state().app.data_root()), crate::schemes::ColorConfig::default(), "the defaults are saved");
    }

    /// R-UX-PREFS-COLORS review: a user with only a built-in scheme is asked about the
    /// scheme, not about custom colors they do not have.
    #[test]
    fn defaults_without_custom_rows_asks_about_the_scheme() {
        let _palette = palette_lock();
        let scratch = Scratch::new("prefs-defaults-scheme-only");
        let mut harness = build_harness(&scratch);
        let slate = crate::schemes::ColorConfig { scheme: "slate".into(), ..Default::default() };
        crate::schemes::write_in(harness.state().app.data_root(), &slate).expect("save the scheme");
        harness.state_mut().prefs.show_tab("colours");
        harness.run_steps(3);
        click(&mut harness, "Defaults");
        assert!(harness.query_by_label("Switch back to the Obsidian scheme?").is_some());
        assert!(harness.query_by_label_contains("custom colors").is_none(), "no custom colors to discard");
        click(&mut harness, "Cancel");
    }

    #[test]
    fn a_key_of_another_command_is_asked_about_and_found_by_pressing_it() {
        let _palette = palette_lock();
        let scratch = Scratch::new("prefs-shortcut-taken");
        let mut harness = build_harness(&scratch);
        harness.state_mut().prefs.show_tab("shortcuts");
        harness.run_steps(3);
        let press = |harness: &mut Harness<'_, Native>, id: &str| {
            harness.state_mut().prefs.capturing = Some(id.into());
            harness.run_steps(2);
            harness.key_press_modifiers(egui::Modifiers { ctrl: true, command: true, ..Default::default() }, egui::Key::Z);
            harness.run_steps(3);
        };
        let has = |harness: &Harness<'_, Native>, id: &str| harness.state().app.keymap().keys_of(id).iter().any(|key| key.to_string() == "Ctrl+Z");
        press(&mut harness, "play");
        assert!(harness.query_by_label_contains("Ctrl+Z belongs to").is_some(), "it says who has the key");
        harness.key_press(egui::Key::Escape);
        harness.run_steps(3);
        assert!(harness.state().prefs.open && has(&harness, "undo") && !has(&harness, "play"), "Escape leaves everything as it is");
        press(&mut harness, "play");
        harness.state_mut().app.change_shortcut("undo", None).unwrap();
        harness.run_steps(3);
        assert!(harness.query_by_label_contains("Ctrl+Z belongs to").is_none(), "nothing to ask once no command has the key");
        harness.state_mut().app.reset_shortcut("undo");
        press(&mut harness, "play");
        // Both are in one long list: scroll there first, as a user does.
        let find_and_click = |harness: &mut Harness<'_, Native>, label: &str| {
            harness.get_by_label(label).scroll_to_me();
            harness.run_steps(24);
            click(harness, label);
        };
        find_and_click(&mut harness, "Use it here");
        assert!(has(&harness, "play") && !has(&harness, "undo"));
        press(&mut harness, "undo");
        harness.state_mut().app.reset_shortcut("undo");
        harness.run_steps(3);
        assert!(harness.query_by_label_contains("Ctrl+Z belongs to").is_none(), "Reset gave it back, so nothing is asked about its own key");
        press(&mut harness, "play");
        find_and_click(&mut harness, "Use it here");

        find_and_click(&mut harness, "Find by key");
        harness.key_press_modifiers(egui::Modifiers { ctrl: true, command: true, ..Default::default() }, egui::Key::Z);
        harness.run_steps(3);
        assert_eq!(harness.query_all_by_label("+ Add key").count(), 1, "only the command that has the key");
        click(&mut harness, "Reset");
        assert!(!has(&harness, "play"), "one command goes back to its preset keys");
        assert!(harness.query_by_label("No command has Ctrl+Z").is_some());
    }

    #[test]
    fn a_search_with_no_match_says_so() {
        let _palette = palette_lock();
        let scratch = Scratch::new("prefs-shortcut-search");
        let mut harness = build_harness(&scratch);
        harness.state_mut().prefs.show_tab("shortcuts");
        harness.state_mut().prefs.query = "zzqxv-no-such-command".into();
        harness.run_steps(3);
        assert!(harness.query_by_label("No matching commands").is_some());
    }

    #[test]
    fn a_failed_color_save_is_a_toast() {
        let _palette = palette_lock();
        let scratch = Scratch::new("prefs-colors-save-error");
        let mut harness = build_harness(&scratch);
        // A folder where the file goes makes every save fail.
        std::fs::create_dir_all(harness.state().app.data_root().join("colour-scheme.json")).unwrap();
        harness.state_mut().prefs.show_tab("colours");
        harness.run_steps(3);
        click(&mut harness, "Defaults");
        click(&mut harness, "Restore default colors");
        harness.run_steps(3);
        assert!(harness.query_by_label_contains("Colors not saved").is_some(), "the failed save shows a toast");
    }

    #[test]
    fn a_failed_scale_save_is_an_error() {
        let scratch = Scratch::new("prefs-scale-save-error");
        let target = scratch.path("ui-scale.txt");
        std::fs::create_dir_all(&target).unwrap();
        assert!(super::super::write_scale_in(&target, 1.25).is_err());
        let ok = scratch.path("ok-scale.txt");
        super::super::write_scale_in(&ok, 1.25).unwrap();
        assert_eq!(std::fs::read_to_string(ok).unwrap(), "1.25");
    }

    #[test]
    fn a_key_after_changing_to_this_map_is_no_shortcut() {
        let _palette = palette_lock();
        let scratch = Scratch::new("prefs-capture-this-map");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        harness.state_mut().prefs.show_tab("shortcuts");
        harness.state_mut().prefs.query = "undo".into();
        harness.run_steps(3);
        harness.query_all_by_label("+ Add key").next().expect("a command").click();
        harness.run_steps(3);
        assert!(harness.state().prefs.capturing.is_some(), "it waits for a key");
        click(&mut harness, "This map");
        harness.key_press(egui::Key::F7);
        harness.run_steps(3);
        let with_f7: Vec<String> = keys(&harness).into_iter().filter(|(_, keys)| keys.iter().any(|key| key == "F7")).map(|(id, _)| id).collect();
        assert!(with_f7.is_empty(), "F7 became a shortcut of {with_f7:?} behind the map's page");
    }

    #[test]
    fn a_running_vst3_scan_is_still_there_after_reopening() {
        let _palette = palette_lock();
        let scratch = Scratch::new("prefs-scan-reopen");
        let mut harness = build_harness(&scratch);
        harness.state_mut().prefs.scanning = true;
        harness.state_mut().prefs.open = false;
        harness.state_mut().prefs.show_tab("midi");
        assert!(harness.state().prefs.scanning, "Preferences forgot the scan that still runs");
        harness.run_steps(3);
        assert!(!harness.state().prefs.scanning && harness.state().prefs.scan.is_some(), "the answer ends the scan and shows");
    }

    #[test]
    fn checking_for_updates_by_hand_takes_back_install_when_closing() {
        use crate::updater::{StagedUpdate, UpdatePackageKind, VerifiedDownload};
        let scratch = Scratch::new("prefs-check-disarms");
        std::fs::create_dir_all(scratch.path("updates")).unwrap();
        let path = scratch.path("updates").join("dawsu-setup-test.exe");
        std::fs::write(&path, b"test").unwrap();
        let update = StagedUpdate::default();
        update.record_download(VerifiedDownload { version: "9.9.9".into(), path, expected_sha256: String::new(), kind: UpdatePackageKind::Installer });
        update.arm_verified_download(scratch.dir()).expect("the update waits for closing");
        let mut prefs = crate::prefs::Prefs { update_armed: true, ..Default::default() };
        prefs.forget_update(&update);
        assert!(!prefs.update_armed, "the page shows no update");
        assert!(update.take_armed().is_none(), "the page shows no update, but closing dawsu! still installs it");
    }
}
