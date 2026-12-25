//! Headless `egui_kittest` journeys for UX & User-Friendliness Wave 1:
//! - Title-row `Song | Drums` stem pill bounds, setup popup, and monitoring toggle across viewports.
//! - Top-bar `Ctrl+K` Search pill opening Command Palette while keeping transport centered.
//! - Non-blocking Start screen drop overlay and graceful handling of non-map drops.
//! - Drum lane OS audio drop (mapped replace + Undo, unmapped `HeaderRow::Drum` bind, corrupt refusal, Drum VST3 toast).
//! - Non-clipped Tap-Record status pill with accurate `A–;` copy + `Escape` and click disarm.

use super::{
    CRAMPED_SIZE, CTRL, Scratch, assert_rect_in_viewport, build_harness, build_harness_with_size, copy_fixture_map, copy_synthetic_multi_diff, open_copied_map,
    selection_count, settle_jobs, step_until,
};
use dawsu_application::drum_view::DrumMapAction;
use dawsu_application::drum_vst::{DrumBlockProcessor, DrumVstLiveHandle, ShmEvent};
use eframe::egui;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug)]
struct TestDroppedFile(PathBuf);
impl egui::DroppedFile for TestDroppedFile {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

struct SilentDrumProcessor;
impl DrumBlockProcessor for SilentDrumProcessor {
    fn process_block(&mut self, _sample_rate: f64, _events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
        left.fill(0.0);
        right.fill(0.0);
        true
    }
}

fn write_pcm_wav(path: &Path, sample_val: i16) {
    let mut wav = Vec::with_capacity(44 + 480);
    let data_bytes: u32 = 480;
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&96_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for _ in 0..240 {
        wav.extend_from_slice(&sample_val.to_le_bytes());
    }
    std::fs::write(path, wav).unwrap();
}

#[test]
fn song_header_stem_pill_bounds_popup_and_monitor_toggle_across_viewports() {
    for (label, size) in [("1024", CRAMPED_SIZE), ("1280", egui::vec2(1280.0, 720.0)), ("1440", egui::vec2(1440.0, 900.0))] {
        let scratch = Scratch::new(&format!("kittest-w1-stem-{label}"));
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let stem_wav = scratch.path("separated-drums.wav");
        write_pcm_wav(&stem_wav, 8_192);

        let mut harness = build_harness_with_size(&scratch, size);
        open_copied_map(&mut harness, source);
        harness.run_steps(3);

        // No stem yet: pill stays strictly inside viewport and opens the 2-option setup popup.
        let stem_btn = harness.get_by_label("Drum stem options");
        let pill_rect = stem_btn.rect();
        assert_rect_in_viewport(pill_rect, harness.ctx.content_rect(), &format!("stem pill at {label}px"));
        stem_btn.click();
        harness.run_steps(2);

        assert!(harness.query_by_label("Separate drums with AI…").is_some(), "{label}px: Separate drums option must appear");
        assert!(harness.query_by_label("Attach stem file…").is_some(), "{label}px: Attach stem option must appear");

        // Option 1 opens Separate drums (AI) window.
        harness.get_by_label("Separate drums with AI…").click();
        harness.run_steps(2);
        assert!(harness.state().stem_window.open, "{label}px: Separate drums option must open stem window");
        harness.state_mut().stem_window.open = false;
        harness.run_steps(2);

        // Option 2 requests the attach-stem file picker.
        harness.get_by_label("Drum stem options").click();
        harness.run_steps(2);
        harness.get_by_label("Attach stem file…").click();
        harness.run_steps(2);
        assert_eq!(harness.state().attach_stem_dialog_requests, 1, "{label}px: Attach stem must invoke picker");

        // Load a real drum stem (`load_drum_stem` auto-enables monitoring) and verify flipping Song <-> Drums.
        harness.state_mut().app.load_drum_stem(stem_wav);
        step_until(&mut harness, Duration::from_secs(60), |n| n.app.has_drum_stem());
        harness.run_steps(2);
        assert!(harness.state().app.is_monitoring_stem(), "{label}px: freshly loaded drum stem starts monitoring");

        if let Some(song_btn) = harness.query_by_label("Monitor song") {
            // Segmented `Song | Drums` pill (`>= 190 px` header): both segments exist.
            let drums_btn = harness.get_by_label("Monitor drum stem");
            assert_rect_in_viewport(song_btn.rect(), harness.ctx.content_rect(), &format!("Monitor song at {label}px"));
            assert_rect_in_viewport(drums_btn.rect(), harness.ctx.content_rect(), &format!("Monitor drum stem at {label}px"));
            song_btn.click();
            harness.run_steps(2);
            assert!(!harness.state().app.is_monitoring_stem(), "{label}px: clicking Song must return to song");

            harness.get_by_label("Monitor drum stem").click();
            harness.run_steps(2);
            assert!(harness.state().app.is_monitoring_stem(), "{label}px: clicking Drums must monitor stem");
        } else {
            // Compact < 190 px header (`1024 px`): single toggle button flips monitoring.
            let drums_btn = harness.get_by_label("Monitor drum stem");
            assert_rect_in_viewport(drums_btn.rect(), harness.ctx.content_rect(), &format!("Monitor drum stem toggle at {label}px"));
            drums_btn.click();
            harness.run_steps(2);
            assert!(!harness.state().app.is_monitoring_stem(), "{label}px: compact toggle must flip to Song");

            harness.get_by_label("Monitor song").click();
            harness.run_steps(2);
            assert!(harness.state().app.is_monitoring_stem(), "{label}px: compact toggle must flip back to Drums");
        }
    }
}

#[test]
fn top_bar_search_button_opens_palette_and_keeps_transport_centered() {
    for width in [1920.0_f32, 1440.0, 1280.0, 1024.0] {
        let scratch = Scratch::new(&format!("kittest-w1-search-{width}"));
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness_with_size(&scratch, egui::vec2(width, 900.0));
        open_copied_map(&mut harness, source);
        harness.run_steps(3);

        let transport = crate::top_bar::last_transport_rect(&harness.ctx).expect("transport drawn");
        let chip = harness.get_by_role_and_label(egui::accesskit::Role::Label, "Journey").rect();
        assert!(chip.right() <= transport.left(), "{width}px: map chip overlaps transport");

        if width >= 1280.0 {
            let window_center = harness.ctx.content_rect().center().x;
            assert!((transport.center().x - window_center).abs() <= 1.0, "{width}px: transport center {} drifted from {window_center}", transport.center().x);
        }

        if let Some(search_btn) = harness.query_by_label("Search commands") {
            let sr = search_btn.rect();
            assert_rect_in_viewport(sr, harness.ctx.content_rect(), &format!("Search button at {width}px"));
            assert!(chip.right() <= sr.left() + 0.5, "{width}px: Search overlaps map chip");
            assert!(sr.right() <= transport.left() + 0.5, "{width}px: Search overlaps transport");
            search_btn.click();
            harness.run_steps(2);
            assert!(harness.state().palette.is_open(), "{width}px: Search trigger must open Command Palette");
            harness.key_press(egui::Key::Escape);
            harness.run_steps(2);
            assert!(!harness.state().palette.is_open());
        } else {
            assert!(width <= 1280.0, "Search trigger must be visible on {width}px wide windows");
        }
    }
}

#[test]
fn start_screen_drop_overlay_is_non_blocking_and_ignores_non_map_drops() {
    let scratch = Scratch::new("kittest-w1-start-drop");
    let mut harness = build_harness(&scratch);
    harness.run_steps(2);
    assert!(harness.state().app.document().is_none(), "starts on Start screen (no open document)");

    // Hover an OS file over Start screen -> overlay paints cleanly without panic.
    let hovered = egui::HoveredFile { path: Some(scratch.path("demo.osu")), mime: String::new() };
    harness.input_mut().hovered_files.push(hovered);
    harness.run_steps(2);
    harness.input_mut().hovered_files.clear();
    harness.run_steps(2);

    // Dropping an unrelated non-map file is safely ignored with zero error.
    let junk = scratch.path("notes.txt");
    std::fs::write(&junk, b"not a beatmap").unwrap();
    harness.input_mut().dropped_files.push(Arc::new(TestDroppedFile(junk)));
    harness.run_steps(2);
    harness.input_mut().dropped_files.clear();
    harness.run_steps(2);
    assert!(harness.state().app.document().is_none(), "non-map drop must leave Start screen open");
    assert_eq!(harness.state().app.error(), None);

    // Dropping a real .osu beatmap through the Start overlay opens it cleanly.
    let (map_path, _) = copy_synthetic_multi_diff(&scratch);
    harness.input_mut().hovered_files.push(egui::HoveredFile { path: Some(map_path.clone()), mime: String::new() });
    harness.run_steps(2);
    harness.input_mut().hovered_files.clear();
    harness.input_mut().dropped_files.push(Arc::new(TestDroppedFile(map_path)));
    harness.run_steps(2);
    harness.input_mut().dropped_files.clear();
    step_until(&mut harness, Duration::from_secs(60), |n| n.app.document().is_some());
    assert_eq!(harness.state().app.error(), None);
}

#[test]
fn drum_lane_audio_drop_replaces_mapped_binds_unmapped_and_warns_vst3() {
    let scratch = Scratch::new("kittest-w1-drum-drop");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Drop (Tests) [Test].osu");
    let drop_wav = scratch.path("dropped_kick.wav");
    let second_wav = scratch.path("dropped_crash.wav");
    let corrupt_wav = scratch.path("corrupt.wav");
    write_pcm_wav(&drop_wav, 16_000);
    write_pcm_wav(&second_wav, -10_000);
    std::fs::write(&corrupt_wav, b"not valid wav audio bytes").unwrap();

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path.clone());

    // Enter Drums mode (verifies zero AccessKit label collision on "Drums").
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "entering Drums mode");
    assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled));
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(2);

    // 1. Drop valid WAV onto the first mapped drum row header -> replaces in 1 Undo step.
    let (lane_idx, header_rect) = *harness.state().view.header_rects.first().expect("mapped drum header");
    let before_row = harness.state().lanes.rows[lane_idx].scene_row;
    let before_id = harness.state().app.document().unwrap().composer.lanes[before_row].clone();
    let drop_pt = header_rect.center();

    harness.input_mut().events.push(egui::Event::PointerMoved(drop_pt));
    harness.input_mut().dropped_files.push(Arc::new(TestDroppedFile(drop_wav.clone())));
    harness.run_steps(3);
    harness.input_mut().dropped_files.clear();
    harness.run_steps(2);

    assert_eq!(harness.state().app.error(), None, "valid WAV drop must succeed");
    let after_row = harness.state().app.active_lane();
    let after_id = harness.state().app.document().unwrap().composer.lanes[after_row].clone();
    assert_eq!(after_id, before_id, "dropped WAV must replace the drum row's osu! slot in place");
    assert!(harness.state().app.is_dirty(), "in-place drum slot replacement must mark beatmap dirty for Save");
    let replaced_clip = harness.state().app.lane_clip(&after_id).expect("replaced clip must be registered");
    assert!(replaced_clip.samples[0].abs() > 0.1, "dropped WAV audio must be loaded into the drum row's slot");

    // 2. Dropping a corrupt WAV reports an error without corrupting lanes.
    let lanes_before_corrupt = harness.state().app.document().unwrap().composer.lanes.len();
    harness.input_mut().events.push(egui::Event::PointerMoved(drop_pt));
    harness.input_mut().dropped_files.push(Arc::new(TestDroppedFile(corrupt_wav)));
    harness.run_steps(3);
    harness.input_mut().dropped_files.clear();
    harness.run_steps(2);
    assert!(harness.state().app.error().is_some() || harness.state().app.status().contains("Not added"), "corrupt WAV drop must report failure cleanly");
    assert_eq!(harness.state().app.document().unwrap().composer.lanes.len(), lanes_before_corrupt);
    harness.state_mut().app.set_error(None);

    // 3. Add an unmapped drum row (visible with hide_unassigned = false) and drop a WAV onto it.
    {
        let native = harness.state_mut();
        let doc = native.app.document().unwrap().path.clone();
        native.drums.apply_action_and_sync(&mut native.app, &doc, DrumMapAction::SetHideUnassigned { on: false }).unwrap();
        native.drums.apply_action_and_sync(&mut native.app, &doc, DrumMapAction::AddRow).unwrap();
    }
    harness.run_steps(3);
    let geom = harness.state().view.drop_geom;
    let unmapped_slot = harness
        .state()
        .lanes
        .header
        .iter()
        .position(|h| matches!(h, crate::lanes::HeaderRow::Drum { index: Some(_), .. }))
        .expect("an unmapped HeaderRow::Drum row");
    let unmapped_pt = egui::pos2(geom.outer.left() + 60.0, geom.rows_top + (unmapped_slot as f32 + 0.5) * geom.row_h);
    let drum_rows_before = harness.state().lanes.rows.len();

    harness.input_mut().events.push(egui::Event::PointerMoved(unmapped_pt));
    harness.input_mut().dropped_files.push(Arc::new(TestDroppedFile(second_wav.clone())));
    harness.run_steps(3);
    harness.input_mut().dropped_files.clear();
    harness.run_steps(2);

    assert_eq!(harness.state().app.error(), None, "unmapped drum drop must succeed");
    assert!(harness.state().lanes.rows.len() > drum_rows_before, "unmapped drum row must now be bound to a mapped lane");

    // Ctrl+Z undoes the unmapped drum row bind cleanly in 1 Undo step.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    assert_eq!(harness.state().lanes.rows.len(), drum_rows_before, "Undo must unbind/hide the dropped unmapped drum lane");

    // 4. With an active Drum VST3 loaded, replacing a drum lane sample surfaces the VST3 override notice.
    {
        let native = harness.state_mut();
        let (handle, _src) =
            DrumVstLiveHandle::new("vst-override-test".into(), "Test Kit".into(), "TestKit.vst3".into(), None, true, Box::new(SilentDrumProcessor));
        native.app.install_drum_vst_for_test(handle);
    }
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::PointerMoved(drop_pt));
    harness.input_mut().dropped_files.push(Arc::new(TestDroppedFile(drop_wav)));
    harness.run_steps(3);
    harness.input_mut().dropped_files.clear();
    harness.run_steps(2);
    assert!(
        harness.state().app.status().contains("Drum VST3 still overrides live playback"),
        "expected VST3 override status, got: {}",
        harness.state().app.status()
    );
}

#[test]
fn tap_record_status_pill_shows_accurate_keys_and_disarms_via_escape_and_click() {
    let scratch = Scratch::new("kittest-w1-tap-pill");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    // Select all hits first so we can verify Escape disarms recording instead of deselecting hits.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    let selected_before = selection_count(harness.state());
    assert!(selected_before > 0);

    // Arm tap recording -> non-clipped pill shows accurate `A–;` copy (never `Numpad`) inside 1024px viewport.
    harness.state_mut().app.toggle_tap_recording().unwrap();
    harness.run_steps(3);
    assert!(harness.state().app.tap_recording_armed());

    let pill = harness.get_by_label_contains("Recording taps · Press A–;");
    assert_rect_in_viewport(pill.rect(), harness.ctx.content_rect(), "Tap-Record pill at 1024px");
    assert!(harness.query_by_label_contains("Numpad").is_none(), "pill must not advertise Numpad");

    // Pressing Escape disarms tap recording without deselecting selected hits.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().app.tap_recording_armed(), "Escape must disarm tap recording");
    assert_eq!(selection_count(harness.state()), selected_before, "Escape disarm must not fall through to deselect");
    assert!(harness.query_by_label_contains("Recording taps").is_none(), "pill must disappear when disarmed");

    // Re-arm and click the pill directly to disarm.
    harness.state_mut().app.toggle_tap_recording().unwrap();
    harness.run_steps(3);
    harness.get_by_label_contains("Recording taps · Press A–;").click();
    harness.run_steps(3);
    assert!(!harness.state().app.tap_recording_armed(), "clicking Tap-Record pill must disarm recording");
}

#[test]
fn top_bar_search_button_keeps_transport_centered_with_long_map_name() {
    let long_ver = "An Extremely Long Difficulty Name That Keeps Going On And On";
    for width in [1920.0_f32, 1600.0, 1440.0, 1280.0, 1024.0] {
        let scratch = Scratch::new(&format!("kittest-w1-search-long-{width}"));
        let map = scratch.path(&format!("Artist - Very Long Song Title (Me) [{long_ver}].osu"));
        std::fs::write(
            &map,
            format!(
                "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:Very Long Song Title\nArtist:Artist\nCreator:Me\nVersion:{long_ver}\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"
            ),
        )
        .unwrap();
        let mut harness = build_harness_with_size(&scratch, egui::vec2(width, 900.0));
        open_copied_map(&mut harness, map);
        harness.run_steps(4);

        let transport = crate::top_bar::last_transport_rect(&harness.ctx).expect("transport drawn");
        let chip = harness.get_by_role_and_label(egui::accesskit::Role::Label, "Very Long Song Title").rect();
        assert!(chip.right() <= transport.left() + 0.5, "{width}px: long map chip {chip:?} overlaps transport {transport:?}");
        if let Some(search_btn) = harness.query_by_label("Search commands") {
            let sr = search_btn.rect();
            assert!(chip.right() <= sr.left() + 0.5, "{width}px: Search {sr:?} overlaps chip {chip:?}");
            assert!(sr.right() <= transport.left() + 0.5, "{width}px: Search {sr:?} overlaps transport {transport:?}");
        }
        if width >= 1280.0 {
            let window_center = harness.ctx.content_rect().center().x;
            assert!(
                (transport.center().x - window_center).abs() <= 1.0,
                "{width}px: transport center {} drifted from window center {window_center} (chip={chip:?}, transport={transport:?})",
                transport.center().x
            );
        }
    }
}

#[test]
fn drum_drop_corrupt_files_do_not_false_warn_and_merged_row_reports_consolidation() {
    let scratch = Scratch::new("kittest-w1-drum-drop-edge");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    write_pcm_wav(&folder.join("kick_a.wav"), 4_000);
    write_pcm_wav(&folder.join("kick_b.wav"), 4_000);
    let replacement = scratch.path("tight_kick.wav");
    write_pcm_wav(&replacement, 20_000);
    let corrupt_wav = scratch.path("corrupt_drop.wav");
    let corrupt_mp3 = scratch.path("corrupt_drop.mp3");
    std::fs::write(&corrupt_wav, b"not valid wav").unwrap();
    std::fs::write(&corrupt_mp3, b"not valid mp3").unwrap();

    let map_path = folder.join("dawsu! - Merged Drop (Tests) [Test].osu");
    std::fs::write(
        &map_path,
        "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:dawsu!\nTitle:Merged Drop\nCreator:Tests\nVersion:Test\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:kick_a.wav\n256,192,1500,1,0,0:0:0:0:kick_b.wav\n",
    )
    .unwrap();

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "entering Drums mode on merged map");

    // Assign kick_a.wav to row 0 so identical-audio kick_b.wav merges into row 0 (members.len() == 2)
    // and attach an enabled Drum VST3.
    {
        let native = harness.state_mut();
        let canonical = native.app.document().unwrap().path.clone();
        native.drums.apply_action_and_sync(&mut native.app, &canonical, DrumMapAction::NewMap).unwrap();
        native
            .drums
            .apply_action_and_sync(&mut native.app, &canonical, DrumMapAction::AssignRow { row_index: 0, lane_key: Some("BeatmapFile|kick_a.wav".into()) })
            .unwrap();
        let (handle, _src) =
            DrumVstLiveHandle::new("vst-corrupt-test".into(), "Test Kit".into(), "TestKit.vst3".into(), None, true, Box::new(SilentDrumProcessor));
        native.app.install_drum_vst_for_test(handle);
    }
    harness.run_steps(3);

    let (lane_idx, header_rect) =
        *harness.state().view.header_rects.iter().find(|(idx, _)| harness.state().lanes.rows[*idx].members.len() >= 2).expect("merged drum row header");
    assert_eq!(harness.state().lanes.rows[lane_idx].members.len(), 2);
    let drop_pt = header_rect.center();

    // 1. Corrupt WAV drop with active Drum VST3 must keep "Not added" status and NOT claim replacement/VST3 override.
    harness.input_mut().events.push(egui::Event::PointerMoved(drop_pt));
    harness.input_mut().dropped_files.push(Arc::new(TestDroppedFile(corrupt_wav)));
    harness.run_steps(3);
    harness.input_mut().dropped_files.clear();
    harness.run_steps(2);
    assert!(
        harness.state().app.status().contains("Not added"),
        "corrupt WAV with active VST3 must keep Not added status, got: {}",
        harness.state().app.status()
    );
    assert!(!harness.state().app.status().contains("Sample replaced on lane"), "corrupt WAV must NOT claim replacement, got: {}", harness.state().app.status());

    // 2. Corrupt MP3 drop must NOT push a spurious MP3 hitsound health warning.
    let warnings_before = harness.state().app.warnings().len();
    harness.input_mut().events.push(egui::Event::PointerMoved(drop_pt));
    harness.input_mut().dropped_files.push(Arc::new(TestDroppedFile(corrupt_mp3)));
    harness.run_steps(3);
    harness.input_mut().dropped_files.clear();
    harness.run_steps(2);
    assert_eq!(
        harness.state().app.warnings().len(),
        warnings_before,
        "corrupt MP3 that failed to decode must not push an MP3 health warning: {:?}",
        harness.state().app.warnings()
    );

    // 3. Valid WAV drop on merged multi-lane row consolidates lanes, notes merged consolidation,
    //    AND appends the Drum VST3 override notice without losing the merged status.
    harness.input_mut().events.push(egui::Event::PointerMoved(drop_pt));
    harness.input_mut().dropped_files.push(Arc::new(TestDroppedFile(replacement)));
    harness.run_steps(3);
    harness.input_mut().dropped_files.clear();
    harness.run_steps(2);
    let status = harness.state().app.status().to_string();
    assert!(status.contains("merged"), "expected merged-row status clarity, got: {status}");
    assert!(status.contains("Drum VST3 still overrides live playback"), "expected appended VST3 override notice, got: {status}");
}

#[test]
fn tap_record_escape_disarms_in_keysounds_mode() {
    let scratch = Scratch::new("kittest-w1-tap-keysounds-esc");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    harness.get_by_label("Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode);

    harness.state_mut().app.toggle_tap_recording().unwrap();
    harness.run_steps(3);
    assert!(harness.state().app.tap_recording_armed());
    assert!(harness.query_by_label_contains("Recording taps").is_some(), "pill visible in Keysounds mode");

    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().app.tap_recording_armed(), "Escape must disarm tap recording in Keysounds mode too");
}
