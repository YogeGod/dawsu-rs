//! Headless `egui_kittest` user-journey tests for Wave 4 (Cubase Media/Pool Search & Previewer).

use super::*;
use crate::browser::{SampleDrag, SampleDrop, apply_drop, drop_action};
use dawsu_application::media_pool::{MediaLocation, MediaPoolIndex};
use dawsu_application::media_pool_query::{SortColumn, SortDirection};
use std::path::Path;

pub(super) fn write_wav(path: &Path, sample_rate: u32, channels: u16, bits: u16, frames: u32) {
    let block_align = channels * (bits / 8);
    let byte_rate = sample_rate * u32::from(block_align);
    let data_size = frames * u32::from(block_align);
    let riff_size = 36 + data_size;
    let mut bytes = Vec::with_capacity(44 + data_size as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&riff_size.to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&bits.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_size.to_le_bytes());
    // Fill with non-silent PCM so peak/outline & playback are non-zero.
    for i in 0..(frames as usize * usize::from(channels)) {
        let sample = ((i as f32 * 0.12).sin() * 14_000.0) as i16;
        match bits {
            16 => bytes.extend_from_slice(&sample.to_le_bytes()),
            24 => {
                let s24 = i32::from(sample) << 8;
                bytes.extend_from_slice(&s24.to_le_bytes()[..3]);
            }
            _ => bytes.extend_from_slice(&sample.to_le_bytes()),
        }
    }
    fs::write(path, bytes).expect("write synthetic wav");
}

fn write_minimal_flac(path: &Path, sample_rate: u32, channels: u16, bps: u16, total_samples: u64) {
    let mut flac = Vec::new();
    flac.extend_from_slice(b"fLaC");
    flac.push(0x80);
    flac.extend_from_slice(&[0x00, 0x00, 34]);
    flac.extend_from_slice(&4096u16.to_be_bytes());
    flac.extend_from_slice(&4096u16.to_be_bytes());
    flac.extend_from_slice(&[0; 6]);
    let packed: u64 = (u64::from(sample_rate) << 44) | (u64::from(channels - 1) << 41) | (u64::from(bps - 1) << 36) | total_samples;
    flac.extend_from_slice(&packed.to_be_bytes());
    flac.extend_from_slice(&[0; 16]);
    fs::write(path, flac).expect("write synthetic flac");
}

#[test]
fn media_tab_wildcard_search_filters_sorting_and_cache_isolation() {
    let scratch = Scratch::new("smoke-media-search");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = scratch.path("library");
    fs::create_dir_all(&lib).unwrap();
    write_wav(&lib.join("snare_tight_04.wav"), 48_000, 2, 24, 20_160); // 0.42s
    write_wav(&lib.join("kick_punch_01.wav"), 44_100, 1, 16, 8_820); // 0.20s
    write_minimal_flac(&lib.join("snare_room.flac"), 48_000, 2, 24, 48_000); // 1.00s

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
    });
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;

    // Wait for non-blocking background scan to populate rows.
    let lib_cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |_| lib_cache.is_file());
    harness.run_steps(3);

    // All 3 library entries should be visible in the sortable table.
    assert!(harness.query_by_label("snare_tight_04.wav").is_some());
    assert!(harness.query_by_label("kick_punch_01.wav").is_some());
    assert!(harness.query_by_label("snare_room.flac").is_some());

    // Cache file landed inside scratch/data/media-pool (isolated from %LOCALAPPDATA%).
    let cache_count = fs::read_dir(scratch.path("data/media-pool")).unwrap().count();
    assert!(cache_count >= 1, "expected media pool cache under scratch/data");

    // Wildcard search `*snare*` filters out kick_punch_01.wav.
    harness.state_mut().browser.query.search = "*snare*".into();
    harness.run_steps(2);
    assert!(harness.query_by_label("snare_tight_04.wav").is_some());
    assert!(harness.query_by_label("snare_room.flac").is_some());
    assert!(harness.query_by_label("kick_punch_01.wav").is_none());

    // The file-property drawer opens; the drum role is a filter of its own (the Role grid), and
    // "Clear all" removes it.
    harness.get_by_label("Filters").click();
    harness.run_steps(2);
    assert!(harness.state().browser.filters_open);
    harness.state_mut().browser.query.search.clear();
    harness.run_steps(2);
    harness.get_by_label("Role filter").click();
    harness.run_steps(2);
    harness.get_by_label("Kick (1)").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("kick_punch_01.wav").is_some());
    assert!(harness.query_by_label("snare_tight_04.wav").is_none());

    harness.get_by_label("Clear all").click();
    harness.run_steps(2);
    assert_eq!(harness.state().browser.filters.active_count(), 0);
    assert_eq!(harness.state().browser.query.active_filter_count(), 0);
    assert!(harness.query_by_label("snare_tight_04.wav").is_some());

    // Sortable Length header toggles Asc -> Desc.
    harness.get_by_label("Length").click();
    harness.run_steps(2);
    assert_eq!(harness.state().browser.query.sort_column, SortColumn::Length);
    assert_eq!(harness.state().browser.query.sort_direction, SortDirection::Asc);
    harness.get_by_label("Length").click();
    harness.run_steps(2);
    assert_eq!(harness.state().browser.query.sort_direction, SortDirection::Desc);
}

#[test]
fn design_c_selected_mapset_file_actions_fit_the_compact_panel() {
    let scratch = Scratch::new("compact-media-actions");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let key = "normal-hitfinish21.wav";
    write_wav(&source.parent().unwrap().join(key), 44_100, 2, 16, 44_100);
    let mut h = build_harness_with_size(&scratch, egui::vec2(976., 948.));
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.sample_browser_hint_seen = true;
    });
    h.state_mut().browser.query.search = "*finish21*".into();
    step_until(&mut h, Duration::from_secs(5), |n| n.browser.cached_row_count() == 1);
    h.run_steps(4);
    h.get_by_label(key).click();
    step_until(&mut h, Duration::from_secs(5), |n| n.app.media_preview_snapshot().is_some_and(|s| !s.loading));
    h.run_steps(5);
    let dock = h.state().zones.right_zone.unwrap();
    assert_eq!(dock.width(), 195.);
    let assign = h.get_by_label_contains("Assign to ").rect();
    assert!(dock.contains_rect(assign));
    for label in ["Auto-play", "Start at hit", "More…", "Edit…", "Show lane"] {
        let rect = h.get_by_role_and_label(egui::accesskit::Role::Button, label).rect();
        assert!(dock.contains_rect(rect), "{label} {rect:?} outside {dock:?}");
    }
    // A 1920 × 1032 window at 150% app zoom leaves 1280 × 688 logical points.
    h.set_size(egui::vec2(1296., 704.));
    h.run_steps(9);
    let dock = h.state().zones.right_zone.unwrap();
    for label in ["More…", "Edit…"] {
        let rect = h.get_by_role_and_label(egui::accesskit::Role::Button, label).rect();
        assert!(dock.contains_rect(rect), "{label} {rect:?} outside {dock:?}");
    }
}

#[test]
fn media_tab_preview_autoplay_space_stop_select_import_and_flac_gate() {
    let scratch = Scratch::new("smoke-media-preview");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = scratch.path("library");
    fs::create_dir_all(&lib).unwrap();
    write_wav(&lib.join("snare_tight_04.wav"), 48_000, 2, 16, 48_000); // 1.0s
    write_minimal_flac(&lib.join("pad_loop.flac"), 48_000, 2, 24, 48_000);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let initial_lanes = harness.state().scene.as_ref().unwrap().lanes.len();
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
        p.media_auto_play = true;
    });
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;

    let lib_cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |_| lib_cache.is_file());
    harness.run_steps(3);

    // Click row with Auto-play ON -> background preview decodes and begins playing.
    harness.get_by_label("snare_tight_04.wav").click();
    step_until(&mut harness, Duration::from_secs(5), |n| {
        n.app.media_preview_snapshot().is_some_and(|s| s.key == "snare_tight_04.wav" && !s.loading && s.playing)
    });
    assert!(harness.state().browser.row_focused);

    // Pressing Space on the focused Browser row stops preview cleanly (must NOT double-fire click).
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);
    assert!(harness.state().app.media_preview_playback().is_none(), "Space should stop preview without restarting it");

    // Auto-play toggle persists in Preferences.
    harness.get_by_label("Auto-play").click();
    harness.run_steps(2);
    assert!(!harness.state().app.preferences().media_auto_play);

    // Add lane adds a new lane and becomes visible in Mapset Folder even before Save.
    harness.get_by_label("Add lane").click();
    harness.run_steps(3);
    wait_imports(&mut harness);
    assert_eq!(harness.state().scene.as_ref().unwrap().lanes.len(), initial_lanes + 1, "Add lane must add a new timeline lane");

    harness.state_mut().browser.location = MediaLocation::Mapset;
    harness.run_steps(3);
    assert!(
        harness.query_all_by_label("snare_tight_04.wav").any(|n| n.accesskit_node().role() == egui::Role::Button),
        "unsaved imported pending sample must appear in Mapset Folder before Save"
    );

    // FLAC row previews without crashing, and Add lane is offered: it converts to WAV (P2-04 S6).
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;
    harness.run_steps(3);
    harness.get_by_label("pad_loop.flac").click();
    harness.run_steps(3);
    assert_eq!(harness.state().browser.selected_key(), Some("pad_loop.flac"));
    assert!(harness.query_by_label("FLAC converts to WAV.").is_some());
    assert!(!harness.get_by_label("Add lane").accesskit_node().is_disabled(), "Add lane is enabled for FLAC now");
}

#[test]
fn media_tab_virtualized_keyboard_navigation_refresh_and_cramped_viewport() {
    let scratch = Scratch::new("smoke-media-virt");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let custom = scratch.path("custom_pack");
    fs::create_dir_all(&custom).unwrap();
    for i in 0..32 {
        write_wav(&custom.join(format!("sample_{i:02}.wav")), 44_100, 1, 16, 4_410);
    }

    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.update_preferences(|p| {
        p.custom_media_folders = vec![custom.clone()];
        p.show_browser = true;
        p.media_auto_play = false;
    });
    harness.state_mut().browser.location = MediaLocation::Custom { path: custom.clone() };

    let custom_cache = MediaPoolIndex::cache_file_path(&custom, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |_| custom_cache.is_file());
    harness.run_steps(3);

    // Focus row 0 and press ArrowDown 22 times past the virtualized viewport edge.
    harness.get_by_label("sample_00.wav").click();
    harness.run_steps(2);
    for step in 0..22 {
        harness.key_press(egui::Key::ArrowDown);
        harness.run_steps(2);
        assert!(harness.state().browser.row_focused, "lost keyboard focus at step {step}, selected={:?}", harness.state().browser.selected_key());
    }
    assert_eq!(harness.state().browser.selected_key(), Some("sample_22.wav"));

    // Modify sample_00.wav after >= 45 ms NTFS tick and click Refresh -> updated cache rescans.
    std::thread::sleep(Duration::from_millis(45));
    write_wav(&custom.join("sample_00.wav"), 48_000, 2, 16, 24_000);
    harness.get_by_label("Refresh media folder").click();
    harness.run_steps(2);
    step_until(&mut harness, Duration::from_secs(5), |_| fs::read_to_string(&custom_cache).ok().is_some_and(|text| text.contains("48000")));
}

#[test]
fn media_tab_sample_drop_validates_mapset_library_custom_and_rejects_flac() {
    let scratch = Scratch::new("smoke-media-drop");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let map_dir = source.parent().unwrap().to_path_buf();
    let custom = scratch.path("custom_drop");
    fs::create_dir_all(&custom).unwrap();
    write_wav(&map_dir.join("unattached_clap.wav"), 48_000, 1, 16, 4_800);
    write_wav(&custom.join("custom_hat.wav"), 48_000, 1, 16, 4_800);
    write_minimal_flac(&custom.join("loop.flac"), 48_000, 2, 24, 48_000);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let doc_path = harness.state().app.document().unwrap().path.clone();
    harness.state_mut().app.update_preferences(|p| {
        p.custom_media_folders = vec![custom.clone()];
    });
    harness.run_steps(2);

    let (lane_key, can_replace) = {
        let scene = harness.state().scene.as_ref().unwrap();
        let active = harness.state().app.active_lane();
        let l = &scene.lanes[active];
        (l.source_key.clone(), l.can_replace)
    };
    assert!(can_replace);

    // Unattached Mapset sample assigns cleanly via SampleDrag -> apply_drop.
    let mapset_drag = SampleDrag { path: "unattached_clap.wav".into(), library: false, root: None };
    let drop = drop_action(&mapset_drag, Some((&lane_key, true))).unwrap();
    assert!(matches!(drop, SampleDrop::Mapset { .. }));
    let st = harness.state_mut();
    apply_drop(&mut st.app, &mut st.browser, &doc_path, drop).expect("unattached mapset drop");
    assert!(harness.state().browser.pending_imports.is_empty(), "the map's own file needs no staging");

    // Custom Folder sample assigns cleanly via SampleDrag -> apply_drop.
    let updated_lane_key = {
        harness.run_steps(2);
        let scene = harness.state().scene.as_ref().unwrap();
        scene.lanes[harness.state().app.active_lane()].source_key.clone()
    };
    let active_sample_key = |harness: &egui_kittest::Harness<'_, crate::Native>| {
        let scene = harness.state().scene.as_ref().unwrap();
        scene.lanes[harness.state().app.active_lane()].source_key.clone()
    };
    let custom_drag = SampleDrag { path: "custom_hat.wav".into(), library: true, root: Some(custom.clone()) };
    let drop = drop_action(&custom_drag, Some((&updated_lane_key, true))).unwrap();
    let st = harness.state_mut();
    apply_drop(&mut st.app, &mut st.browser, &doc_path, drop).expect("custom folder drop");
    // "Start at hit" checks the sample on a worker; the lane changes when it is done.
    step_until(&mut harness, Duration::from_secs(5), |n| n.browser.pending_imports.is_empty());
    harness.run_steps(2);
    assert_ne!(active_sample_key(&harness), updated_lane_key, "the custom sample is on the lane");

    // FLAC from Custom and Mapset converts to a WAV lane (P2-04 S6, owner decision 2026-12-04).
    // WAV-bodied .flac files decode by content, so the import path runs end to end.
    write_wav(&custom.join("pad_convert.flac"), 44_100, 1, 16, 4_410);
    write_wav(&map_dir.join("mapset_pad.flac"), 44_100, 1, 16, 4_410);
    let active_sample = |harness: &egui_kittest::Harness<'_, crate::Native>| {
        let scene = harness.state().scene.as_ref().unwrap();
        scene.lanes[harness.state().app.active_lane()].source_key.clone()
    };
    for drag in [
        SampleDrag { path: "pad_convert.flac".into(), library: true, root: Some(custom.clone()) },
        SampleDrag { path: "mapset_pad.flac".into(), library: false, root: None },
    ] {
        harness.run_steps(2);
        let lane_key = active_sample(&harness);
        let drop = drop_action(&drag, Some((&lane_key, true))).unwrap();
        let st = harness.state_mut();
        apply_drop(&mut st.app, &mut st.browser, &doc_path, drop).unwrap_or_else(|e| panic!("{} drop: {e}", drag.path));
        step_until(&mut harness, Duration::from_secs(5), |n| n.browser.pending_imports.is_empty());
        harness.run_steps(2);
        assert_ne!(active_sample(&harness), lane_key, "{} is on the lane", drag.path);
        // The conversion itself is covered by the Application test flac_and_mp3_..._become_wav_lanes.
        let after = active_sample(&harness);
        assert!(!format!("{after:?}").contains(".flac"), "{} is no FLAC lane, got {after:?}", drag.path);
    }
}

#[test]
fn hiding_browser_cancels_preview_and_keysounds_space_yields_to_focused_row() {
    let scratch = Scratch::new("smoke-media-hide-keys");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = scratch.path("library");
    fs::create_dir_all(&lib).unwrap();
    write_wav(&lib.join("snare_long.wav"), 48_000, 2, 16, 48_000 * 2); // 2.0s

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
        p.media_auto_play = true;
    });
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;

    let lib_cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |_| lib_cache.is_file());
    harness.run_steps(3);

    // Enter Keysounds mode, click a Browser row to start preview, then press Space.
    harness.state_mut().keys_mode = true;
    harness.run_steps(2);
    harness.get_by_label("snare_long.wav").click();
    step_until(&mut harness, Duration::from_secs(5), |n| n.app.media_preview_snapshot().is_some_and(|s| s.key == "snare_long.wav" && !s.loading && s.playing));
    assert!(harness.state().browser.row_focused);
    assert!(!harness.state().app.is_playing());

    // Space in Keysounds mode while Browser row is focused stops preview without starting song.
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);
    assert!(harness.state().app.media_preview_playback().is_none());
    assert!(!harness.state().app.is_playing(), "focused Browser row must prevent Keysounds Space from starting song playback");

    // Restart preview, then hide Browser via Preferences (Header/Menu path) -> preview stops.
    harness.state_mut().app.play_media_preview();
    assert!(harness.state().app.media_preview_playback().is_some());
    harness.state_mut().app.update_preferences(|p| p.show_browser = false);
    harness.run_steps(2);
    assert!(harness.state().app.media_preview_playback().is_none(), "hiding Browser panel via Header/Menu/Prefs must cancel active Media Preview");
    assert!(!harness.state().browser.row_focused);
}

/// P2-02 S4, now the sample browser: the table reads `Name | Pack | Role | Length`; a sample's pack
/// is its top folder (the place's own folder for files at its root, here `library`) and the list
/// sorts by the pack's name. The Rate column is gone; the Rate filter is unchanged.
#[test]
fn media_table_shows_and_sorts_by_pack() {
    let scratch = Scratch::new("smoke-media-folder");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = scratch.path("library");
    fs::create_dir_all(lib.join("Zeta Pack/Kicks")).unwrap();
    fs::create_dir_all(lib.join("Alpha Pack")).unwrap();
    write_wav(&lib.join("Zeta Pack/Kicks/a_kick.wav"), 44_100, 1, 16, 4_410);
    write_wav(&lib.join("Alpha Pack/z_clap.wav"), 44_100, 1, 16, 4_410);
    write_wav(&lib.join("m_root.wav"), 44_100, 1, 16, 4_410);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
    });
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;
    let lib_cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |_| lib_cache.is_file());
    harness.run_steps(3);

    assert!(harness.query_by_label("Pack").is_some(), "Pack column header");
    assert!(harness.query_by_label("Rate").is_none(), "the Rate column is gone");

    harness.get_by_label("Pack").click();
    harness.run_steps(2);
    assert_eq!(harness.state().browser.query.sort_column, SortColumn::Folder);
    let y = |name: &str| harness.get_by_label(name).rect().top();
    // Alpha Pack, then library (the root's own files), then Zeta Pack, whatever the file names.
    assert!(y("z_clap.wav") < y("m_root.wav"), "Alpha Pack before library");
    assert!(y("m_root.wav") < y("a_kick.wav"), "library before Zeta Pack");
}

#[test]
fn media_long_target_and_count_fit_and_slider_blocks_only_assignment() {
    use crate::browser_preview::{PreviewFooterState, show};
    for width in [171., 214., 240.] {
        let mut h = Harness::builder().with_size(egui::vec2(width + 16., 360.)).allow_missing_glyphs().with_accessibility_check(false).build_ui_state(
            move |ui, slider: &mut bool| {
                crate::theme::apply(ui.ctx());
                ui.set_width(width);
                show(
                    ui,
                    None,
                    PreviewFooterState {
                        auto_play: true,
                        similar_active: false,
                        selected_count: 128,
                        selected_is_flac: false,
                        file: Some("normal-hitwhistle128-extra-long-take-07.wav"),
                        short: "Whistle 128".into(),
                        target: (!*slider).then(|| "Normal Whistle 128".into()),
                        blocked: None,
                        slider: *slider,
                        secondary: "Replace matching slots (128)".into(),
                        can_delete_mapset: false,
                        keysounds: false,
                        auto_fit_pack: true,
                        trim_to_attack: false,
                        favorite: None,
                        wave_h: 33.,
                        notes: vec![],
                    },
                );
            },
            false,
        );
        h.run_steps(3);
        let assign = h.get_by_label("Assign to Normal Whistle 128").rect();
        let batch = h.get_by_label("Replace matching slots (128)").rect();
        assert_eq!(assign.height(), if width < 200. { 48. } else { 32. });
        assert!(assign.bottom() < batch.top() && batch.right() <= width + 16.);
        *h.state_mut() = true;
        h.run_steps(3);
        assert!(h.get_by_label("Assign").accesskit_node().is_disabled());
        assert!(h.query_by_label("Slider body is read-only.").is_some());
        assert!(!h.get_by_label("Replace matching slots (128)").accesskit_node().is_disabled());
    }
}
