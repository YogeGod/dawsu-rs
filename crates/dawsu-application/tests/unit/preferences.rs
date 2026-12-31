use super::*;
use dawsu_test_support::Scratch;
use std::path::PathBuf;

#[test]
fn helper_settings_default_off_and_load_from_older_files() {
    assert_eq!(Preferences::default().helper, HelperPreferences::default());
    let old: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
    assert!(!old.helper.asked && !old.helper.enabled && !old.helper.developer && !old.helper.intro_seen, "a file from before the helper asks again");
    let part: Preferences = serde_json::from_str(r#"{"helper":{"asked":true}}"#).unwrap();
    assert_eq!(part.helper, HelperPreferences { asked: true, ..HelperPreferences::default() }, "missing helper fields take their defaults");
    let on = Preferences { helper: HelperPreferences { asked: true, enabled: true, developer: true, intro_seen: true }, ..Preferences::default() };
    let back: Preferences = serde_json::from_str(&serde_json::to_string(&on).unwrap()).unwrap();
    assert_eq!(back.helper, on.helper, "the helper settings survive a restart");
}

#[test]
fn default_preferences_start_with_side_panel_closed() {
    let prefs = Preferences::default();
    assert!(!prefs.show_browser, "Side Panel must start closed");
    assert!(prefs.show_inspector, "Inspector stays open by default");
    let saved: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
    assert!(saved.show_browser, "a saved open Side Panel stays open");
}

/// R-DRUM-DEFAULTS-SETUP: the drum sound defaults survive a restart; only changes are stored,
/// and a bad value in the file is dropped on load.
#[test]
fn drum_sound_defaults_survive_a_restart() {
    let scratch = Scratch::new("prefs-drum-sound-defaults");
    let root = scratch.path("data");
    std::fs::create_dir_all(&root).unwrap();
    let mut app = crate::Application::headless_persistent(root.clone());
    app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
    app.set_drum_sound_default("ride", "drum-hitwhistle").unwrap();
    app.set_drum_sound_default("snare", "soft-hitclap").unwrap();
    assert!(app.set_drum_sound_default("kick", "auto").is_err(), "a family slot is never automatic");
    drop(app);
    let app = crate::Application::headless_persistent(root.clone());
    let want: std::collections::BTreeMap<String, String> =
        [("kick", "normal-hitnormal"), ("ride", "drum-hitwhistle")].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    assert_eq!(app.drum_sound_choices(), &want, "the snare's own default is not stored");
    drop(app);
    let text = std::fs::read_to_string(root.join("preferences.json")).unwrap().replace("drum-hitwhistle", "drum-sliderslide");
    std::fs::write(root.join("preferences.json"), text).unwrap();
    let mut app = crate::Application::headless_persistent(root.clone());
    assert_eq!(app.drum_sound_choices().len(), 1, "a bad value is dropped on load");
    app.reset_drum_sound_defaults();
    assert!(crate::Application::headless_persistent(root).drum_sound_choices().is_empty(), "Reset to dawsu! defaults");
}

#[test]
fn recent_dedupes_unc_and_plain_forms() {
    let mut recent = vec![PathBuf::from(r"E:\Maps\a.osu"), PathBuf::from(r"\\srv\share\b.osu")];
    remember_recent(&mut recent, PathBuf::from(r"\\?\E:\Maps\a.osu"));
    assert_eq!(recent, [PathBuf::from(r"\\?\E:\Maps\a.osu"), PathBuf::from(r"\\srv\share\b.osu")]);
    remember_recent(&mut recent, PathBuf::from(r"\\?\UNC\srv\share\b.osu"));
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0], PathBuf::from(r"\\?\UNC\srv\share\b.osu"));
    // Case only folds on Windows, where the file system ignores it.
    remember_recent(&mut recent, PathBuf::from(r"e:\maps\A.osu"));
    assert_eq!(recent.len(), if cfg!(windows) { 2 } else { 3 });
    for n in 0..30 {
        remember_recent(&mut recent, PathBuf::from(format!("{n}.osu")));
    }
    assert_eq!(recent.len(), 20);
}

#[test]
fn first_launch_reads_a_copied_csharp_file_without_changing_it() {
    let fixture = Scratch::new("legacy-preferences");
    let native = fixture.path("rust.json");
    let legacy = fixture.path("csharp.json");
    let bytes = br#"{
            "SongsFolder":"test Songs",
            "HitsoundFolder":"test Library",
            "RecentMaps":["first.osu","second.osz","first.osu"],
            "KeyPreset":1,
            "KeyStyleAsked":true,
            "ClassicBrowser":true,
            "InspectorOpen":false,
            "BrowserOpen":false,
            "GlobalVolume":47,
            "BufferMs":45,
            "AuditionOnPlacement":false,
            "ProtectHitnormals":true,
            "LaneNamesCollapsed":true,
            "KeyOverrides":{
                "Cubase":{"undo":["None+F6"]},
                "Osu":{"undo":["None+F5"],"play":["None+F5","None+Space"],"moveLeft":["Alt+OemComma"]}
            }
        }"#;
    std::fs::write(&legacy, bytes).unwrap();
    let (pref, first) = load(&native, Some(&legacy));
    assert!(!first);
    assert_eq!(pref.songs_folder, PathBuf::from("test Songs"));
    assert_eq!(pref.hitsound_library, Some(PathBuf::from("test Library")));
    assert_eq!(pref.recent, ["first.osu", "second.osz"].map(PathBuf::from));
    assert_eq!(pref.key_preset, "osu!");
    assert_eq!(pref.audio_buffer_ms, Some(45));
    assert_eq!(pref.key_overrides["DAW"]["undo"], ["None+F6"]);
    assert!(pref.key_overrides["osu!"]["undo"].is_empty());
    assert_eq!(pref.key_overrides["osu!"]["nudgeLeft"], ["Alt+OemComma"]);
    let app = crate::Application::create(pref.clone(), false, None, None, false, crate::data_folder());
    assert_eq!(app.shell.keymap.command_for(dawsu_editor::keys::KeyCombination::plain(dawsu_editor::keys::Key::F5)), Some("play"));
    assert!(pref.classic_browser && pref.protect_hitnormals);
    assert!(!pref.show_browser && !pref.show_inspector && !pref.audition && !pref.lane_names);
    assert!((pref.master_gain - 0.47).abs() < 0.0001);
    assert!(pref.default_samples.as_os_str().is_empty());
    assert!(!native.exists());
    assert_eq!(std::fs::read(&legacy).unwrap(), bytes);

    std::fs::write(&native, br#"{"classic_browser":false,"key_preset":"DAW"}"#).unwrap();
    let (pref, first) = load(&native, Some(&legacy));
    assert!(!first && !pref.classic_browser);
    assert_eq!(pref.key_preset, "DAW");
    assert!(pref.hitsound_library.is_none());
    assert!(pref.audio_buffer_ms.is_none());

    std::fs::write(&native, b"invalid").unwrap();
    let (pref, first) = load(&native, Some(&legacy));
    assert!(!first && !pref.classic_browser);
    assert_eq!(std::fs::read(&native).unwrap(), b"invalid");
    assert_eq!(std::fs::read(&legacy).unwrap(), bytes);
}

#[test]
fn songs_folder_auto_detection_respects_existing_value_and_picks_first_existing_dir() {
    let fixture = Scratch::new("songs-autodetect");
    let missing = fixture.path("missing");
    let existing = fixture.path("Songs");
    std::fs::create_dir_all(&existing).unwrap();

    let mut pref = Preferences::default();
    detect_songs_folder_with(&mut pref, vec![missing.clone(), existing.clone()]);
    assert_eq!(pref.songs_folder, existing);

    let custom = fixture.path("CustomSongs");
    pref.songs_folder = custom.clone();
    detect_songs_folder_with(&mut pref, vec![existing]);
    assert_eq!(pref.songs_folder, custom);
}

#[test]
fn startup_auto_applies_installed_sample_packs_even_when_songs_folder_is_already_configured() {
    let fixture = Scratch::new("startup-packs-with-existing-songs");
    let existing_songs = fixture.path("Songs");
    let exe_without_packs = fixture.path("test-build");
    let installed_app = fixture.path("installed-dawsu");
    let hitsounds = installed_app.join("Sample Packs").join("Hitsounds");
    let drums = installed_app.join("Sample Packs").join("Drums");
    std::fs::create_dir_all(&existing_songs).unwrap();
    std::fs::create_dir_all(&exe_without_packs).unwrap();
    std::fs::create_dir_all(&hitsounds).unwrap();
    std::fs::create_dir_all(&drums).unwrap();
    std::fs::write(hitsounds.join("kick.wav"), b"RIFF").unwrap();
    std::fs::write(drums.join("snare.wav"), b"RIFF").unwrap();

    let pack_candidates = vec![exe_without_packs, installed_app.clone()];

    // 1. Existing songs_folder + unset hitsound_library -> sets hitsound_library to Sample Packs.
    let mut pref = Preferences { songs_folder: existing_songs.clone(), ..Preferences::default() };
    detect_startup_folders_with(&mut pref, vec![fixture.path("OtherSongs")], &pack_candidates);
    assert_eq!(pref.songs_folder, existing_songs, "existing songs_folder must not be overwritten");
    assert_eq!(pref.hitsound_library, Some(installed_app.join("Sample Packs")));
    assert!(pref.custom_media_folders.is_empty());

    // 2. Existing songs_folder + user-chosen hitsound_library -> appends Hitsounds & Drums custom folders.
    let user_lib = fixture.path("UserLibrary");
    std::fs::create_dir_all(&user_lib).unwrap();
    let mut pref2 = Preferences { songs_folder: existing_songs.clone(), hitsound_library: Some(user_lib.clone()), ..Preferences::default() };
    detect_startup_folders_with(&mut pref2, vec![fixture.path("OtherSongs")], &pack_candidates);
    assert_eq!(pref2.songs_folder, existing_songs);
    assert_eq!(pref2.hitsound_library, Some(user_lib));
    assert_eq!(pref2.custom_media_folders, vec![hitsounds, drums]);
}

#[test]
fn autosave_interval_preferences_normalize_when_the_app_loads_them() {
    let fixture = Scratch::new("autosave-interval-preferences");
    for (stored, expected) in [(Some(5), 15), (Some(999), 120), (Some(0), 0), (Some(60), 60), (None, 30)] {
        let root = fixture.path(&format!("data-{stored:?}"));
        std::fs::create_dir_all(&root).unwrap();
        let json = match stored {
            Some(secs) => format!("{{\"autosave_interval_secs\": {secs}}}"),
            None => "{}".into(),
        };
        std::fs::write(root.join("preferences.json"), json).unwrap();
        let app = crate::Application::with_data_root(root);
        assert_eq!(app.preferences().autosave_interval_secs, expected, "{stored:?}");
    }
}

#[test]
fn media_pool_preferences_default_autoplay_true_and_normalize_custom_folders() {
    let fixture = Scratch::new("media-pool-preferences");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();
    let mut folders = Vec::new();
    for i in 0..20 {
        folders.push(format!("custom_{i}"));
    }
    folders.push("custom_0".into()); // duplicate
    folders.push("".into()); // empty
    let json = serde_json::json!({ "custom_media_folders": folders }).to_string();
    std::fs::write(root.join("preferences.json"), json).unwrap();
    let app = crate::Application::with_data_root(root);
    assert!(app.preferences().media_auto_play, "missing media_auto_play must default true");
    assert_eq!(app.preferences().custom_media_folders.len(), crate::media_pool::MAX_CUSTOM_MEDIA_FOLDERS);
}

#[test]
fn right_zone_tab_normalizes_in_load_and_headless_persistent_and_persists() {
    let fixture = Scratch::new("right-zone-tab-preferences");
    for (idx, (raw, expected)) in [
        (None, "media"),
        (Some("media"), "media"),
        (Some("History"), "history"),
        (Some("bookmarks"), "bookmarks"),
        (Some("DIFFICULTY"), "difficulty"),
        (Some("bogus-tab"), "media"),
        (Some(""), "media"),
    ]
    .into_iter()
    .enumerate()
    {
        let root = fixture.path(&format!("case-{idx}"));
        std::fs::create_dir_all(&root).unwrap();
        let json = match raw {
            Some(tab) => format!("{{\"right_zone_tab\": {tab:?}}}"),
            None => "{}".into(),
        };
        std::fs::write(root.join("preferences.json"), json).unwrap();
        let app = crate::Application::headless_persistent(root.clone());
        assert_eq!(app.preferences().right_zone_tab, expected, "headless_persistent {raw:?}");
        let (loaded, _) = load(&root.join("preferences.json"), None);
        assert_eq!(loaded.right_zone_tab, expected, "load {raw:?}");
    }

    // Round-trip save via Application::save_preferences -> reload via headless_persistent.
    let save_root = fixture.path("save-roundtrip");
    std::fs::create_dir_all(&save_root).unwrap();
    let mut app = crate::Application::headless_persistent(save_root.clone());
    assert_eq!(app.preferences().right_zone_tab, "media");
    app.update_preferences(|p| p.right_zone_tab = "bookmarks".into());
    app.save_preferences();
    let reloaded = crate::Application::headless_persistent(save_root);
    assert_eq!(reloaded.preferences().right_zone_tab, "bookmarks");
}

#[test]
fn mapset_overview_preferences_default_and_round_trip() {
    let old: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
    assert!(old.open_mapset_in_overview, "old files without the field open mapsets in the Overview (P3-02b SD2)");
    assert!(Preferences::default().open_mapset_in_overview);
    // A file from the old panel (P3-02) still loads; its two keys are dropped (P3-02b m5).
    let panel: Preferences = serde_json::from_str(r#"{"show_browser":false,"show_mapset_overview":false,"mapset_overview_height":150.0}"#).unwrap();
    assert!(!panel.show_browser, "the other keys still load");
    assert!(panel.open_mapset_in_overview);
    let saved = serde_json::to_string(&panel).unwrap();
    assert!(!saved.contains("show_mapset_overview") && !saved.contains("mapset_overview_height"), "{saved}");

    let fixture = Scratch::new("prefs_mapset_overview");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();
    let mut app = crate::Application::headless_persistent(root.clone());
    assert!(app.preferences().open_mapset_in_overview);
    app.update_preferences(|p| p.open_mapset_in_overview = false);
    app.save_preferences();
    let reloaded = crate::Application::headless_persistent(root);
    assert!(!reloaded.preferences().open_mapset_in_overview, "the choice survives a restart");
}

#[test]
fn a_file_from_the_old_mapset_overview_panel_still_loads() {
    // The old in-editor panel's two keys (P3-02 S2) are gone (R-OVX-DEL-OLDPANEL); a file that
    // still carries them loads with every other key kept, and the next save drops them.
    let fixture = Scratch::new("prefs_old_mapset_overview");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("preferences.json");
    std::fs::write(&file, r#"{"show_browser":false,"right_zone_tab":"bookmarks","show_mapset_overview":true,"mapset_overview_height":150.0}"#).unwrap();
    let mut app = crate::Application::headless_persistent(root.clone());
    assert!(!app.preferences().show_browser, "the other keys load, not the defaults");
    assert_eq!(app.preferences().right_zone_tab, "bookmarks");
    app.update_preferences(|p| p.lane_names = !p.lane_names);
    app.save_preferences();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("show_mapset_overview") && !saved.contains("mapset_overview_height"), "{saved}");
    let reloaded = crate::Application::headless_persistent(root);
    assert!(!reloaded.preferences().show_browser);
    assert_eq!(reloaded.preferences().right_zone_tab, "bookmarks");
}

#[test]
fn a_file_with_the_removed_step_pads_switch_still_loads() {
    // The beat step pads are gone (R-UX-REMOVE-STEP-PADS); a file that still carries
    // `step_pads_mode: true` loads with every other key kept, and the next save drops it.
    let fixture = Scratch::new("prefs_old_step_pads");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("preferences.json");
    std::fs::write(&file, r#"{"show_browser":true,"right_zone_tab":"bookmarks","step_pads_mode":true}"#).unwrap();
    let mut app = crate::Application::headless_persistent(root.clone());
    assert!(app.preferences().show_browser, "the other keys load, not the defaults");
    assert_eq!(app.preferences().right_zone_tab, "bookmarks");
    app.update_preferences(|p| p.lane_names = !p.lane_names);
    app.save_preferences();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("step_pads_mode"), "{saved}");
    let reloaded = crate::Application::headless_persistent(root);
    assert!(reloaded.preferences().show_browser);
    assert_eq!(reloaded.preferences().right_zone_tab, "bookmarks");
}

#[test]
fn vst3_always_on_top_persists_and_initializes_vst3_manager_on_boot() {
    let fixture = Scratch::new("prefs_vst3_topmost");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();

    let mut app = crate::Application::headless_persistent(root.clone());
    assert!(!app.preferences().vst3_always_on_top);
    assert!(!app.plugins.vst3.always_on_top());

    app.set_vst3_always_on_top(true);
    assert!(app.preferences().vst3_always_on_top);
    assert!(app.plugins.vst3.always_on_top());

    let reloaded = crate::Application::headless_persistent(root);
    assert!(reloaded.preferences().vst3_always_on_top);
    assert!(reloaded.plugins.vst3.always_on_top());
}

#[test]
fn the_last_vst3_instrument_survives_a_restart_and_old_files_still_load() {
    let old: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
    assert_eq!(old.last_vst3_instrument, None);
    assert!(!serde_json::to_string(&old).unwrap().contains("last_vst3_instrument"));

    let fixture = Scratch::new("prefs_last_vst3");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();
    let mut app = crate::Application::headless_persistent(root.clone());
    let last = LastVst3Instrument {
        plugin_path: PathBuf::from("C:/VST3/Kontakt 7.vst3"),
        plugin_uid: Some("UID-K7".into()),
        plugin_name: "Kontakt 7".into(),
        state_b64: Some("S0FUQ0g=".into()),
    };
    app.shell.preferences.last_vst3_instrument = Some(last.clone());
    app.save_preferences();
    let reloaded = crate::Application::headless_persistent(root);
    assert_eq!(reloaded.preferences().last_vst3_instrument, Some(last));
}

#[test]
fn show_set_merges_defaults_false_deserializes_from_legacy_json_and_roundtrips() {
    assert!(!Preferences::default().show_set_merges);
    let old: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
    assert!(!old.show_set_merges);

    let fixture = Scratch::new("prefs_show_set_merges");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();
    let mut app = crate::Application::headless_persistent(root.clone());
    assert!(!app.preferences().show_set_merges);
    let token_before = app.view_state_token();
    app.set_show_set_merges(true);
    assert!(app.preferences().show_set_merges);
    assert_ne!(app.view_state_token(), token_before);

    let reloaded = crate::Application::headless_persistent(root);
    assert!(reloaded.preferences().show_set_merges);
}

#[test]
fn workspace_preset_defaults_studio_deserializes_legacy_json_and_roundtrips() {
    assert_eq!(Preferences::default().workspace_preset, WorkspacePreset::Studio);
    let old: Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
    assert_eq!(old.workspace_preset, WorkspacePreset::Studio, "existing installs must default to Studio");

    let fixture = Scratch::new("prefs_workspace_preset");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();
    let mut app = crate::Application::headless_persistent(root.clone());
    assert_eq!(app.preferences().workspace_preset, WorkspacePreset::Studio);

    let token_before = app.view_state_token();
    app.set_workspace_preset(WorkspacePreset::Focus);
    assert_eq!(app.preferences().workspace_preset, WorkspacePreset::Focus);
    assert_ne!(app.view_state_token(), token_before);

    let reloaded = crate::Application::headless_persistent(root.clone());
    assert_eq!(reloaded.preferences().workspace_preset, WorkspacePreset::Focus);

    // Atomic first-launch commit sets both key preset and workspace mode independently.
    let mut fresh = crate::Application::create(Preferences::default(), false, None, None, true, root.clone());
    fresh.shell.first_launch = true;
    fresh.complete_first_launch("osu!", WorkspacePreset::Focus);
    assert!(!fresh.first_launch());
    assert_eq!(fresh.preferences().key_preset, "osu!");
    assert_eq!(fresh.preferences().workspace_preset, WorkspacePreset::Focus);
    let reloaded2 = crate::Application::headless_persistent(root);
    assert_eq!(reloaded2.preferences().key_preset, "osu!");
    assert_eq!(reloaded2.preferences().workspace_preset, WorkspacePreset::Focus);
}

#[test]
fn a_value_this_build_does_not_know_costs_only_that_setting() {
    let fixture = Scratch::new("prefs_odd_value");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("preferences.json");
    std::fs::write(&file, r#"{"workspace_preset":"cinema","ui_scale_pct":-5,"songs_folder":"E:/osu!/Songs","key_overrides":{"DAW":{"undo":["None+F6"]}}}"#)
        .unwrap();
    let mut app = crate::Application::headless_persistent(root);
    app.save_preferences();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["songs_folder"], "E:/osu!/Songs", "the Songs folder stays");
    assert_eq!(saved["key_overrides"]["DAW"]["undo"][0], "None+F6", "the changed shortcut stays");
    assert_eq!((app.preferences().workspace_preset, app.preferences().ui_scale_pct), (WorkspacePreset::Studio, 100), "the odd values are the defaults");
}

#[test]
fn a_damaged_settings_file_is_kept_aside_and_named() {
    let fixture = Scratch::new("prefs_damaged");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("preferences.json"), b"{ not json").unwrap();
    let mut app = crate::Application::headless_persistent(root.clone());
    let error = app.error().map(str::to_owned);
    app.save_preferences();
    let kept = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).find(|p| p.is_file() && std::fs::read(p).unwrap() == b"{ not json");
    let name = kept.expect("the old file is still in the folder").file_name().unwrap().to_string_lossy().into_owned();
    let want = format!("Your settings file was damaged. dawsu! starts with the default settings and keeps the old file as {name}.");
    assert_eq!(error, Some(want));
    assert!(serde_json::from_slice::<Preferences>(&std::fs::read(root.join("preferences.json")).unwrap()).is_ok(), "the new settings are saved");
}

#[cfg(windows)]
#[test]
fn a_settings_file_that_cannot_be_read_is_not_written_over() {
    use std::os::windows::fs::OpenOptionsExt;
    let fixture = Scratch::new("prefs_held");
    let root = fixture.path("data");
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("preferences.json");
    let old = br#"{"songs_folder":"E:/osu!/Songs"}"#;
    std::fs::write(&file, old).unwrap();
    let holder = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
    let mut app = crate::Application::headless_persistent(root);
    drop(holder);
    let error = app.error().unwrap_or_default().to_owned();
    app.save_preferences();
    assert_eq!(std::fs::read(&file).unwrap(), old, "the file stays byte for byte");
    assert!(error.starts_with("Your settings could not be read: "), "{error}");
    assert!(error.ends_with(" dawsu! shows the default settings and saves no settings until you start it again."), "{error}");
}
