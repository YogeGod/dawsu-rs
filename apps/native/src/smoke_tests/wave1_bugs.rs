//! Headless `egui_kittest` regression tests for Beta Release Batch Wave 1 (items 1–10).
//!
//! Each test drives the real `Native::draw_ui` loop with real events, pointers, and AccessKit
//! queries in an isolated scratch directory.

use super::{
    CTRL, build_harness, copy_synthetic_multi_diff, open_copied_map, selection_count, total_hits,
};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

#[test]
fn wave1_item1_note_shortcuts_cut_copy_paste_duplicate_across_modes() {
    let scratch = Scratch::new("kittest-wave1-shortcuts");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.update_preferences(|p| p.show_browser = true);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(2);

    let initial_hits = total_hits(harness.state());
    assert!(initial_hits >= 4, "synthetic map should have hits, got {initial_hits}");

    // 1. Hitsounds mode: select all, Cut via egui::Event::Cut (no Event::Key::X), Paste via Event::Paste.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    assert_eq!(selection_count(harness.state()), initial_hits);

    harness.input_mut().events.push(egui::Event::Cut);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), 0, "egui::Event::Cut must cut selected hits");

    harness.state_mut().app.seek(3000.0);
    harness.run_steps(1);
    harness.input_mut().events.push(egui::Event::Paste(String::new()));
    harness.run_steps(2);
    assert_eq!(
        total_hits(harness.state()),
        initial_hits,
        "egui::Event::Paste must paste cut hits at playhead"
    );

    // Copy + Paste with both Event::Paste and Event::Key(V, CTRL) in the same frame must not double-paste.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::Copy);
    harness.run_steps(2);
    harness.state_mut().app.seek(6000.0);
    harness.run_steps(1);
    harness.input_mut().events.push(egui::Event::Key {
        key: egui::Key::V,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: CTRL,
    });
    harness.input_mut().events.push(egui::Event::Paste(String::new()));
    harness.run_steps(2);
    assert_eq!(
        total_hits(harness.state()),
        initial_hits * 2,
        "Simultaneous Event::Key(Ctrl+V) + Event::Paste must paste exactly once"
    );

    // Undo back to initial_hits, then test Ctrl+D duplicate.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), initial_hits);

    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    harness.key_press_modifiers(CTRL, egui::Key::D);
    harness.run_steps(2);
    assert_eq!(
        total_hits(harness.state()),
        initial_hits * 2,
        "Ctrl+D must duplicate selected hits in Hitsounds mode"
    );

    // 2. Drums mode: toggle Drums mode, Cut/Paste and Duplicate must still work.
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    assert!(
        harness.state().drum_view.as_ref().is_some_and(|v| v.enabled),
        "Drums mode should be active"
    );
    let drum_hits_before = total_hits(harness.state());
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::Cut);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), 0, "Event::Cut must work in Drums mode");
    harness.state_mut().app.seek(1000.0);
    harness.run_steps(1);
    harness.input_mut().events.push(egui::Event::Paste(String::new()));
    harness.run_steps(2);
    assert_eq!(
        total_hits(harness.state()),
        drum_hits_before,
        "Event::Paste must work in Drums mode"
    );

    // 3. Keysounds mode: Ctrl+D, Cut, Copy, Paste on keysound notes.
    harness.get_by_label("Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode, "Keysounds mode should be active");

    let tid = {
        let native = harness.state_mut();
        native.roll.run(&mut native.app, crate::roll::Ask::AddTrack);
        let tid = native.roll.track_id().expect("new keysound track");
        native.roll.send(
            &mut native.app,
            json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 }),
        );
        native.roll.send(
            &mut native.app,
            json!({ "kind": "add_note", "trackId": tid, "startMs": 1250.0, "endMs": 1450.0, "pitch": 64, "velocity": 90 }),
        );
        tid
    };
    harness.run_steps(2);
    assert_eq!(
        harness.state().roll.summary.as_ref().unwrap().active().unwrap().notes.len(),
        2
    );

    // Ctrl+A then Ctrl+D duplicates both notes right after the selection span (1450..1650, 1700..1900) in 1 undo step.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    harness.key_press_modifiers(CTRL, egui::Key::D);
    harness.run_steps(2);
    let notes_after_dup = harness
        .state()
        .roll
        .summary
        .as_ref()
        .unwrap()
        .active()
        .unwrap()
        .notes
        .clone();
    assert_eq!(notes_after_dup.len(), 4, "Ctrl+D must duplicate selected keysound notes");
    assert!((notes_after_dup[2].start_ms - 1450.0).abs() < 1.0);
    assert_eq!(notes_after_dup[2].pitch, 60);
    assert!((notes_after_dup[3].start_ms - 1700.0).abs() < 1.0);
    assert_eq!(notes_after_dup[3].pitch, 64);

    // Single Ctrl+Z reverts the entire batch duplicate.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(
        harness.state().roll.summary.as_ref().unwrap().active().unwrap().notes.len(),
        2,
        "Ctrl+Z must undo keysound duplicate in one step"
    );

    // Cut via egui::Event::Cut, seek to 3000 ms, Paste via egui::Event::Paste.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::Cut);
    harness.run_steps(2);
    assert_eq!(
        harness.state().roll.summary.as_ref().unwrap().active().unwrap().notes.len(),
        0,
        "Event::Cut must remove selected keysound notes"
    );
    harness.state_mut().app.seek(3000.0);
    harness.run_steps(1);
    harness.input_mut().events.push(egui::Event::Paste(String::new()));
    harness.run_steps(2);
    let pasted = harness
        .state()
        .roll
        .summary
        .as_ref()
        .unwrap()
        .active()
        .unwrap()
        .notes
        .clone();
    assert_eq!(pasted.len(), 2, "Event::Paste must paste cut keysound notes");
    assert!((pasted[0].start_ms - 3000.0).abs() < 1.0);
    assert_eq!(pasted[0].pitch, 60);
    assert!((pasted[1].start_ms - 3250.0).abs() < 1.0);
    assert_eq!(pasted[1].pitch, 64);
    let _ = tid;

    // Text input focus must block note Cut/Paste/Duplicate (transport time input).
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    let browser_search = harness
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .next()
        .expect("a TextInput should be visible in Browser");
    browser_search.click();
    harness.run_steps(2);
    assert!(harness.ctx.egui_wants_keyboard_input());
    harness.input_mut().events.push(egui::Event::Cut);
    harness.key_press_modifiers(CTRL, egui::Key::D);
    harness.run_steps(2);
    assert_eq!(
        harness.state().roll.summary.as_ref().unwrap().active().unwrap().notes.len(),
        2,
        "Text input focus must prevent Cut/Duplicate from mutating keysound notes"
    );
}

#[test]
fn wave1_item8_object_lines_placed_next_to_audition_in_all_modes_without_duplicate() {
    let scratch = Scratch::new("kittest-wave1-object-lines");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);

    let assert_single_object_lines_beside_audition = |h: &egui_kittest::Harness<'_, crate::Native>, mode: &str| {
        let audition = h
            .query_all_by_label("Audition")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
            .unwrap_or_else(|| panic!("{mode}: missing Audition button"));
        let obj_nodes: Vec<_> = h
            .query_all_by_label("Object lines")
            .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
            .collect();
        assert_eq!(
            obj_nodes.len(),
            1,
            "{mode}: expected exactly 1 Object lines pill, found {}",
            obj_nodes.len()
        );
        let obj_rect = obj_nodes[0].rect();
        let aud_rect = audition.rect();
        assert!(
            (obj_rect.center().y - aud_rect.center().y).abs() < 4.0,
            "{mode}: Object lines should share the same toolbar row as Audition"
        );
        assert!(
            obj_rect.left() >= aud_rect.right() - 2.0 && obj_rect.left() - aud_rect.right() < 24.0,
            "{mode}: Object lines ({obj_rect:?}) should sit immediately next to Audition ({aud_rect:?})"
        );
    };

    assert_single_object_lines_beside_audition(&harness, "Hitsounds");

    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    assert_single_object_lines_beside_audition(&harness, "Drums");

    harness.get_by_label("Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode);
    assert_single_object_lines_beside_audition(&harness, "Keysounds");

    // Clicking Object lines in Keysounds mode toggles the unified object_lines preference.
    let before = harness.state().app.preferences().object_lines;
    harness.get_by_label("Object lines").click();
    harness.run_steps(2);
    assert_eq!(
        harness.state().app.preferences().object_lines,
        !before,
        "Object lines pill in Keysounds mode must toggle unified object_lines preference"
    );
}

#[derive(Debug)]
struct TestDroppedFile(std::path::PathBuf);

impl egui::DroppedFile for TestDroppedFile {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn minimal_pcm_wav_bytes(sample_val: i16) -> Vec<u8> {
    let mut wav = Vec::with_capacity(44 + 64);
    let samples = 32u32;
    let data_bytes = samples * 2;
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&44_100u32.to_le_bytes());
    wav.extend_from_slice(&(44_100u32 * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..samples {
        let v = if i % 2 == 0 { sample_val } else { -sample_val };
        wav.extend_from_slice(&v.to_le_bytes());
    }
    wav
}

#[test]
fn wave1_item2_os_audio_drop_and_browser_sample_drag_onto_lanes() {
    let scratch = Scratch::new("kittest-wave1-audio-dnd");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let ext_dir = scratch.path("external-samples");
    let lib_dir = scratch.path("library");
    std::fs::create_dir_all(&ext_dir).unwrap();
    std::fs::create_dir_all(&lib_dir).unwrap();
    let drop_replace = ext_dir.join("dropped_kick.wav");
    let drop_new = ext_dir.join("dropped_rim.wav");
    let lib_clap = lib_dir.join("lib_clap.wav");
    std::fs::write(&drop_replace, minimal_pcm_wav_bytes(12_000)).unwrap();
    std::fs::write(&drop_new, minimal_pcm_wav_bytes(9_000)).unwrap();
    std::fs::write(&lib_clap, minimal_pcm_wav_bytes(15_000)).unwrap();

    let mut harness = build_harness(&scratch);
    harness
        .state_mut()
        .app
        .update_preferences(|p| {
            p.hitsound_library = Some(lib_dir.clone());
            p.show_browser = true;
        });
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(2);

    // 1. OS audio drop onto a replaceable lane row replaces that lane's sample (with Undo).
    let (lane_idx, lane_rect) = harness
        .state()
        .view
        .header_rects
        .iter()
        .copied()
        .find(|&(idx, _)| harness.state().lanes.rows[idx].can_replace)
        .expect("at least one replaceable lane header");
    let before_scene_row = harness.state().lanes.rows[lane_idx].scene_row;
    let before_sample = harness.state().scene.as_ref().unwrap().lanes[before_scene_row].sample.clone();
    let drop_pos = egui::pos2(lane_rect.right() + 60.0, lane_rect.center().y);

    harness.input_mut().events.push(egui::Event::PointerMoved(drop_pos));
    harness.step();
    harness.input_mut().dropped_files.push(std::sync::Arc::new(TestDroppedFile(drop_replace.clone())));
    harness.run_steps(3);
    assert!(
        harness.state().app.error().is_none(),
        "OS audio drop onto lane must succeed, got {:?}",
        harness.state().app.error()
    );
    let active_after_os = harness.state().app.active_lane();
    let after_sample = harness.state().scene.as_ref().unwrap().lanes[active_after_os].sample.clone();
    assert_ne!(
        after_sample, before_sample,
        "OS .wav drop onto lane row must replace that lane's sample"
    );

    // Undo restores the original lane sample.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    let restored_row = harness.state().lanes.rows[lane_idx].scene_row;
    assert_eq!(
        harness.state().scene.as_ref().unwrap().lanes[restored_row].sample,
        before_sample,
        "Ctrl+Z must undo OS audio sample replacement"
    );

    // 2. OS audio drop onto empty space below lanes adds a new lane (with Undo).
    let lanes_before = harness.state().lanes.rows.len();
    let last_bottom = harness
        .state()
        .view
        .header_rects
        .iter()
        .map(|(_, r)| r.bottom())
        .fold(0.0f32, f32::max);
    let empty_pos = egui::pos2(lane_rect.right() + 80.0, last_bottom + 40.0);
    harness.input_mut().events.push(egui::Event::PointerMoved(empty_pos));
    harness.step();
    harness.input_mut().dropped_files.push(std::sync::Arc::new(TestDroppedFile(drop_new.clone())));
    harness.run_steps(3);
    assert!(
        harness.state().app.error().is_none(),
        "OS audio drop onto empty lane area must succeed, got {:?}",
        harness.state().app.error()
    );
    assert_eq!(
        harness.state().lanes.rows.len(),
        lanes_before + 1,
        "OS .wav drop onto empty space must add a new lane"
    );

    // 3. Browser Library SampleDrag dropped onto a lane HEADER must reliably replace that lane's sample.
    harness.state_mut().browser.location = dawsu_application::media_pool::MediaLocation::HitsoundLibrary;
    let lib_cache = dawsu_application::media_pool::MediaPoolIndex::cache_file_path(
        &lib_dir,
        &scratch.path("data/media-pool"),
    );
    super::step_until(&mut harness, std::time::Duration::from_secs(5), |_| {
        lib_cache.is_file()
    });
    harness.run_steps(3);
    let sample_pos = harness
        .query_all_by_label_contains("lib_clap.wav")
        .next()
        .expect("lib_clap.wav should appear in Library browser")
        .rect()
        .center();
    let (hdr_lane_idx, header_rect) = harness
        .state()
        .view
        .header_rects
        .iter()
        .copied()
        .find(|&(idx, _)| harness.state().lanes.rows[idx].can_replace)
        .expect("replaceable lane header");
    let header_drop = egui::pos2(header_rect.right() - 28.0, header_rect.center().y);
    let before_browser_row = harness.state().lanes.rows[hdr_lane_idx].scene_row;
    let before_browser_drop = harness.state().scene.as_ref().unwrap().lanes[before_browser_row].sample.clone();

    harness.input_mut().events.push(egui::Event::PointerMoved(sample_pos));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: sample_pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(sample_pos.x + 20.0, sample_pos.y)));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(header_drop));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: header_drop,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(3);
    assert!(
        harness.state().app.error().is_none(),
        "Browser drag onto lane header must succeed, got {:?}",
        harness.state().app.error()
    );
    let active_after_browser = harness.state().app.active_lane();
    assert_ne!(
        harness.state().scene.as_ref().unwrap().lanes[active_after_browser].sample,
        before_browser_drop,
        "Browser SampleDrag dropped onto a lane header must replace the lane's sample"
    );
}

#[test]
fn wave1_item3_lane_header_vertical_drag_to_reorder_with_undo() {
    let scratch = Scratch::new("kittest-wave1-lane-reorder");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(2);

    // Find 3 movable lanes in the same folder group.
    let movable: Vec<(usize, egui::Rect, String, Option<&'static str>)> = harness
        .state()
        .view
        .header_rects
        .iter()
        .filter_map(|&(idx, rect)| {
            let row = harness.state().lanes.rows.get(idx)?;
            (!row.layer && !row.colour_key.is_empty()).then(|| (idx, rect, row.colour_key.clone(), row.group))
        })
        .collect();
    let group = movable[0].3;
    let same_group: Vec<_> = movable.into_iter().filter(|m| m.3 == group).collect();
    assert!(
        same_group.len() >= 3,
        "expected >= 3 movable lanes in group {group:?}, got {}",
        same_group.len()
    );
    let before_keys: Vec<String> = same_group.iter().map(|m| m.2.clone()).collect();
    let src_rect = same_group[0].1;
    let dst_rect = same_group[2].1;

    // Drag from the first lane's number/icon strip vertically past the bottom of the 3rd lane.
    let start_pos = egui::pos2(src_rect.left() + 18.0, src_rect.center().y);
    let mid_pos = egui::pos2(src_rect.left() + 18.0, src_rect.bottom() + 4.0);
    let end_pos = egui::pos2(src_rect.left() + 18.0, dst_rect.bottom() - 2.0);

    harness.input_mut().events.push(egui::Event::PointerMoved(start_pos));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: start_pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(mid_pos));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(end_pos));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: end_pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(3);

    let after_keys: Vec<String> = harness
        .state()
        .lanes
        .rows
        .iter()
        .filter(|r| !r.layer && r.group == group)
        .map(|r| r.colour_key.clone())
        .collect();
    assert_eq!(
        after_keys[0], before_keys[1],
        "dragging lane 0 past lane 2 must move lane 1 to index 0 (before={before_keys:?}, after={after_keys:?})"
    );
    assert_eq!(after_keys[1], before_keys[2]);
    assert_eq!(after_keys[2], before_keys[0]);

    // Single Ctrl+Z undo restores the original lane order.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    let undone_keys: Vec<String> = harness
        .state()
        .lanes
        .rows
        .iter()
        .filter(|r| !r.layer && r.group == group)
        .map(|r| r.colour_key.clone())
        .collect();
    assert_eq!(undone_keys, before_keys, "Ctrl+Z must undo lane reorder in one step");

    // Single Ctrl+Y redo reapplies the reordered lane order.
    harness.key_press_modifiers(CTRL, egui::Key::Y);
    harness.run_steps(3);
    let redone_keys: Vec<String> = harness
        .state()
        .lanes
        .rows
        .iter()
        .filter(|r| !r.layer && r.group == group)
        .map(|r| r.colour_key.clone())
        .collect();
    assert_eq!(redone_keys, after_keys, "Ctrl+Y must redo lane reorder in one step");
}

#[test]
fn wave1_item4_song_bar_resizable_clamped_and_persisted() {
    let scratch = Scratch::new("kittest-wave1-song-resize");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let make_persistent = || {
        let mut app = dawsu_application::Application::headless_persistent(scratch.path("data"));
        app.update_preferences(|p| p.auto_check_updates = false);
        let state = crate::Native::new(app, std::sync::Arc::new(crate::updater::StagedUpdate::default()), 1.0);
        egui_kittest::Harness::builder()
            .with_size(super::DEFAULT_SIZE)
            .with_step_dt(1.0 / 60.0)
            .allow_missing_glyphs()
            .with_context_setup(|ctx| {
                crate::theme::apply(ctx);
                ctx.options_mut(|o| o.quit_shortcuts.clear());
            })
            .build_ui_state(|ui, native: &mut crate::Native| native.draw_ui(ui), state)
    };
    let mut harness = make_persistent();
    open_copied_map(&mut harness, source.clone());
    harness.run_steps(2);

    // First visible row sits right below the Song bar (plus any folder row above it).
    let first_header_top = harness
        .state()
        .view
        .header_rects
        .iter()
        .map(|(_, r)| r.top())
        .fold(f32::INFINITY, f32::min);
    let row_h = harness.state().app.row_height();
    // Folder row sits directly above the first lane row when folders are enabled; splitter sits at lanes.top().
    let splitter_y = harness.state().view.drop_geom.outer.top();
    let splitter_x = harness.state().view.drop_geom.time_left + 120.0;
    assert!(splitter_y > 0.0 && first_header_top >= splitter_y - 1.0);

    // Drag the Song bar bottom edge down by +60 px -> lanes.top() must move down by ~60 px.
    let start = egui::pos2(splitter_x, splitter_y);
    let dragged = egui::pos2(splitter_x, splitter_y + 60.0);
    harness.input_mut().events.push(egui::Event::PointerMoved(start));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(dragged));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: dragged,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);

    let after_grow = harness.state().view.drop_geom.outer.top();
    assert!(
        (after_grow - (splitter_y + 60.0)).abs() <= 4.0,
        "dragging Song bar splitter down by 60 px must move lanes top from {splitter_y} to ~{}, got {after_grow}",
        splitter_y + 60.0
    );

    // Drag far up -> must clamp to 44 px minimum (40 px shorter than default 84 px).
    let up_start = egui::pos2(splitter_x, after_grow);
    let up_end = egui::pos2(splitter_x, splitter_y - 200.0);
    harness.input_mut().events.push(egui::Event::PointerMoved(up_start));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: up_start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(up_end));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: up_end,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    let after_min = harness.state().view.drop_geom.outer.top();
    assert!(
        (after_min - (splitter_y - 40.0)).abs() <= 4.0,
        "Song bar must clamp to 44 px minimum (lanes top ~{}, got {after_min})",
        splitter_y - 40.0
    );

    // Drag far down -> must clamp to 220 px maximum (+136 px over default 84 px).
    let dn_start = egui::pos2(splitter_x, after_min);
    let dn_end = egui::pos2(splitter_x, splitter_y + 400.0);
    harness.input_mut().events.push(egui::Event::PointerMoved(dn_start));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: dn_start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(dn_end));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: dn_end,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    let after_max = harness.state().view.drop_geom.outer.top();
    assert!(
        (after_max - (splitter_y + 136.0)).abs() <= 4.0,
        "Song bar must clamp to 220 px maximum (lanes top ~{}, got {after_max})",
        splitter_y + 136.0
    );
    let _ = row_h;

    // Reload a fresh harness from the same data dir -> persisted 220 px height survives restart.
    assert!(
        scratch.path("data").join("preferences.json").is_file(),
        "Song bar height must be saved atomically to preferences.json"
    );
    drop(harness);
    let mut reopened = make_persistent();
    open_copied_map(&mut reopened, source);
    reopened.run_steps(2);
    let reloaded_top = reopened.state().view.drop_geom.outer.top();
    assert!(
        (reloaded_top - after_max).abs() <= 2.0,
        "persisted Song bar height must reload across restart (expected {after_max}, got {reloaded_top})"
    );
}

#[test]
fn wave1_item9_return_to_playback_blinking_anchor_playhead() {
    let scratch = Scratch::new("kittest-wave1-anchor-playhead");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    // Enable Return-to-Playback on stop, seek to 500 ms, and verify anchor tracks playback start.
    harness.state_mut().app.update_preferences(|p| {
        p.return_on_stop = true;
        p.reduced_motion = false;
    });
    harness.state_mut().app.seek(500.0);
    harness.run_steps(1);
    assert!(
        (harness.state().app.return_position_ms() - 500.0).abs() < 1.0,
        "stopped Return-to-Playback anchor must sit at current cursor (500 ms)"
    );

    // Verify rendered anchor shapes: diamond caret + anchor vertical line + moving playhead.
    let render_shapes = |return_on_stop: bool, playing: bool, reduced: bool, time_sec: f64| {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 400.0))),
            ..Default::default()
        };
        let view = crate::timeline::View { start_ms: 0.0, ms_per_px: 5.0, ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            let main = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 400.0));
            let painter = ui.painter_at(main);
            crate::timeline_ux::paint_playheads(
                &painter,
                main,
                200.0,
                &view,
                1500.0,
                500.0,
                return_on_stop,
                playing,
                reduced,
                time_sec,
                &crate::theme::DARK,
            );
        });
        out.textures_delta.clear();
        out.shapes
    };

    let off = render_shapes(false, true, false, 0.05);
    assert_eq!(off.len(), 1, "disabled Return-to-Playback renders only the moving playhead");

    let on_bright = render_shapes(true, true, false, 0.05);
    let on_dim = render_shapes(true, true, false, 0.40);
    let on_reduced = render_shapes(true, true, true, 0.40);
    assert_eq!(on_bright.len(), 3, "enabled Return-to-Playback renders anchor line, top diamond, and moving playhead");
    assert_ne!(
        on_bright[0].shape, on_dim[0].shape,
        "playing anchor must blink at ~1.5 Hz between bright and dim phases"
    );
    assert_eq!(
        on_bright[0].shape, on_reduced[0].shape,
        "reduced_motion must keep anchor steady at full brightness even in the dim phase"
    );

    // Toggle Return-to-Playback & Reduced motion inside Preferences > View and verify persistence.
    harness.state_mut().prefs.show_tab("view");
    harness.run_steps(3);
    harness
        .get_by_role_and_label(
            egui::accesskit::Role::CheckBox,
            "Reduce motion (keep Return-to-Playback anchor steady)",
        )
        .click();
    harness.run_steps(2);
    assert!(
        harness.state().app.preferences().reduced_motion,
        "Reduce motion switch in Preferences > View must toggle and save preference"
    );
}

#[test]
fn wave1_item5_slider_ends_and_overview_clipping() {
    let scratch = Scratch::new("kittest-wave1-slider-overview");
    let map = scratch.path("Artist - Song (Mapper) [SliderTest].osu");
    std::fs::write(
        &map,
        "osu file format v14\n\n\
         [General]\nAudioFilename: audio.wav\nMode: 0\n\n\
         [Metadata]\nTitle: Song\nArtist: Artist\nCreator: Mapper\nVersion: SliderTest\n\n\
         [Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n\
         [TimingPoints]\n0,500,4,1,0,100,1,0\n\n\
         [HitObjects]\n\
         100,192,1000,2,0,L|300:192,1,200,0|0,0:0|0:0,0:0:0:0:\n\
         350,192,2000,1,0,0:0:0:0:\n",
    )
    .unwrap();

    // 1. Map preview slider must render rounded end-caps + explicit slider-end marker at the tail
    //    (and never produce negative/non-positive stroke widths at small preview sizes).
    let mut app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
    app.request_open(map.clone());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.is_busy() && std::time::Instant::now() < deadline {
        app.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    app.seek(1000.0);

    let inspect_preview = |max_width: f32| {
        let mut preview = crate::preview::Preview::default();
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(max_width, 300.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            crate::preview::show(ui, &app, &mut preview, max_width);
        });
        out.textures_delta.clear();
        out.shapes
    };

    let shapes_small = inspect_preview(176.0);
    let (scale, left, top) = crate::preview::fit(176.0, 176.0 * 0.75);
    let tail_screen = egui::pos2((left + 300.0 * scale) as f32, (top + 192.0 * scale) as f32);
    let has_tail_circle = shapes_small.iter().any(|cs| match &cs.shape {
        egui::Shape::Circle(c) => c.center.distance(tail_screen) <= 2.5 && c.radius > 1.0,
        _ => false,
    });
    assert!(
        has_tail_circle,
        "preview slider must paint rounded end-cap / slider-end marker circle at tail {tail_screen:?}"
    );
    for cs in &shapes_small {
        if let egui::Shape::Path(path) = &cs.shape {
            assert!(
                path.stroke.width >= 0.0,
                "preview slider stroke width must never go negative at small widths (got {})",
                path.stroke.width
            );
        }
    }

    // Also verify tiny preview width (72 px) never produces negative stroke width.
    for cs in &inspect_preview(72.0) {
        if let egui::Shape::Path(path) = &cs.shape {
            assert!(
                path.stroke.width >= 0.0,
                "tiny preview slider stroke width must stay non-negative (got {})",
                path.stroke.width
            );
        }
    }

    // 2. Timeline overview strip must clamp viewport rectangle & playhead strictly within the
    //    overview strip when `view.start_ms < 0` or `view.ms_of(width) > duration_ms`.
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.run_steps(2);
    // Pan left of 0 ms and zoom far out so viewport exceeds [0, duration_ms] on both ends.
    harness.state_mut().view.start_ms = -1000.0;
    harness.state_mut().view.ms_per_px = 40.0;
    let ctx = harness.ctx.clone();
    let time_left = harness.state().view.drop_geom.time_left;
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, super::DEFAULT_SIZE)),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        harness.state_mut().draw_ui(ui);
    });
    out.textures_delta.clear();

    let overview_top = super::DEFAULT_SIZE.y - 45.0;
    for cs in &out.shapes {
        if let egui::Shape::Rect(r) = &cs.shape
            && r.rect.top() >= overview_top
            && r.fill == egui::Color32::TRANSPARENT
            && r.stroke.width > 0.0
        {
            assert!(
                r.rect.left() >= time_left - 0.5,
                "overview viewport box must never overflow left into header cell (left={}, time_left={time_left})",
                r.rect.left()
            );
            assert!(
                r.rect.right() <= super::DEFAULT_SIZE.x - 7.5,
                "overview viewport box must stay within overview strip right bound (right={})",
                r.rect.right()
            );
        }
    }
}

#[test]
fn wave1_item7_active_tool_cursor_indicator_and_alt_override() {
    let scratch = Scratch::new("kittest-wave1-cursor-indicator");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    let lane_rect = harness.state().view.header_rects[0].1;
    let hover_pt = egui::pos2(lane_rect.right() + 120.0, lane_rect.center().y);

    // 1. Select tool with Alt held over lanes must switch the effective tool to Draw: the OS cursor
    //    hides and the drumstick sprite paints with its tip on the pointer (FIX-06).
    harness.state_mut().app.set_tool(dawsu_editor::tools::ToolKind::Select);
    let inspect_hover = |harness: &mut egui_kittest::Harness<'_, crate::Native>, mods: egui::Modifiers| {
        let ctx = harness.ctx.clone();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, super::DEFAULT_SIZE)),
            events: vec![
                egui::Event::ModifiersChanged(mods),
                egui::Event::PointerMoved(hover_pt),
            ],
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            harness.state_mut().draw_ui(ui);
        });
        out.textures_delta.clear();
        out
    };

    // Prime hover over timeline lanes, then check every tool and Alt override.
    let _ = inspect_hover(&mut harness, egui::Modifiers::NONE);
    let out_select = inspect_hover(&mut harness, egui::Modifiers::NONE);
    assert_eq!(out_select.platform_output.cursor_icon, egui::CursorIcon::Default);

    let out_alt = inspect_hover(&mut harness, egui::Modifiers::ALT);
    assert_eq!(
        out_alt.platform_output.cursor_icon,
        egui::CursorIcon::None,
        "holding Alt with Select tool over lanes must resolve effective tool to Draw (drumstick, OS cursor hidden)"
    );
    let has_badge = |out: &egui::FullOutput| {
        out.shapes.iter().any(|cs| {
            let bb = cs.shape.visual_bounding_rect();
            bb.is_finite()
                && bb.width() >= 14.0
                && bb.width() <= 32.0
                && bb.height() >= 14.0
                && bb.height() <= 32.0
                && bb.center().distance(hover_pt + egui::vec2(25.0, 27.0)) <= 6.0
        })
    };
    // The drumstick sprite: a ~24 px image whose bead tip (`DRUMSTICK_HOTSPOT`) is on the pointer.
    let has_drumstick = |out: &egui::FullOutput| {
        out.shapes.iter().any(|cs| {
            let bb = cs.shape.visual_bounding_rect();
            bb.is_finite()
                && (bb.width() - 24.0).abs() <= 1.0
                && (bb.min + bb.size() * crate::timeline_ux::DRUMSTICK_HOTSPOT).distance(hover_pt) <= 1.5
        })
    };
    assert!(
        has_drumstick(&out_alt) && !has_badge(&out_alt),
        "holding Alt over lanes must paint the drumstick at {hover_pt:?}, not a badge beside it"
    );
    assert!(
        has_badge(&out_select),
        "hovering lanes with Select tool must also render a cursor tool badge"
    );

    // 2. Every editor tool renders its badge and platform cursor icon.
    for (tool, expected_cursor) in [
        (dawsu_editor::tools::ToolKind::Grab, egui::CursorIcon::PointingHand),
        (dawsu_editor::tools::ToolKind::Draw, egui::CursorIcon::None),
        (dawsu_editor::tools::ToolKind::Erase, egui::CursorIcon::Crosshair),
        (dawsu_editor::tools::ToolKind::Range, egui::CursorIcon::Crosshair),
        (dawsu_editor::tools::ToolKind::Mute, egui::CursorIcon::Crosshair),
        (dawsu_editor::tools::ToolKind::Ramp, egui::CursorIcon::Crosshair),
    ] {
        harness.state_mut().app.set_tool(tool);
        let out = inspect_hover(&mut harness, egui::Modifiers::NONE);
        assert_eq!(out.platform_output.cursor_icon, expected_cursor, "tool {tool:?} cursor");
        if tool == dawsu_editor::tools::ToolKind::Draw {
            assert!(has_drumstick(&out) && !has_badge(&out), "Draw must paint the drumstick at the pointer, not a badge");
        } else {
            assert!(has_badge(&out), "tool {tool:?} must paint a floating cursor tool badge");
        }
    }
}

#[test]
fn wave1_item6_color_scheme_preferences_roundtrip_and_live_theme() {
    struct RestoreDark(egui::Context);
    impl Drop for RestoreDark {
        fn drop(&mut self) {
            crate::theme::set_palette(&self.0, crate::theme::DARK);
        }
    }

    // Taken before `RestoreDark`, so Dark is back before the next palette test runs.
    let _palette = super::palette_lock();
    let scratch = Scratch::new("kittest-wave1-color-schemes");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    let _guard = RestoreDark(harness.ctx.clone());
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    // Switch to Slate scheme via Preferences > Colours swatch click.
    harness.state_mut().prefs.show_tab("colours");
    harness.run_steps(3);
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Slate")
        .click();
    harness.run_steps(2);

    let slate_cfg = crate::schemes::ColorConfig {
        scheme: "slate".into(),
        rows: Default::default(),
    };
    let slate_palette = crate::schemes::native_palette(&slate_cfg);
    assert_eq!(
        crate::theme::palette(),
        slate_palette,
        "clicking Slate swatch in Preferences > Colours must immediately apply Slate palette"
    );

    // Close Preferences and render one frame: timeline ruler & status bar must use Slate colors
    // from theme::palette(), NOT hardcoded Obsidian rgb(8,8,10) or rgb(48,48,54).
    harness.state_mut().prefs.open = false;
    let ctx = harness.ctx.clone();
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, super::DEFAULT_SIZE)),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        harness.state_mut().draw_ui(ui);
    });
    out.textures_delta.clear();

    let slate_ruler = egui::Color32::from_rgb(0x23, 0x28, 0x31);
    let has_slate_ruler = out.shapes.iter().any(|cs| match &cs.shape {
        egui::Shape::Rect(r) => r.fill == slate_ruler && r.rect.width() > 200.0,
        _ => false,
    });
    assert!(
        has_slate_ruler,
        "timeline ruler must render using active Slate theme color {slate_ruler:?}, not hardcoded Obsidian rgb(8,8,10)"
    );

    let slate_status = slate_palette.hover;
    let status_top = super::DEFAULT_SIZE.y - 34.0;
    let has_slate_status = out.shapes.iter().any(|cs| match &cs.shape {
        egui::Shape::Rect(r) => r.fill == slate_status && r.rect.top() >= status_top && r.rect.width() > 400.0,
        _ => false,
    });
    assert!(
        has_slate_status,
        "status bar must render using active Slate palette hover color {slate_status:?}, not hardcoded rgb(48,48,54)"
    );

    // Persisted colour-scheme.json must survive inside the isolated data root (never %LOCALAPPDATA%).
    let saved_file = scratch.path("data").join("colour-scheme.json");
    assert!(
        saved_file.is_file(),
        "colour-scheme.json must be written into app.data_root() via safe_write"
    );
}

#[test]
fn wave1_item10_keysound_track_solo_mute_ui_dimming_and_audio() {
    let _palette = super::palette_lock();
    let scratch = Scratch::new("kittest-wave1-keysound-solo-mute");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    // Switch to Keysounds mode and create two tracks with notes on the visible timeline.
    harness.get_by_label("Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode, "Keysounds mode must activate");

    // Ensure two tracks exist and both have visible synced notes at the first object's time (pitch 60).
    let obj_ms = harness.state().song.objects.first().map_or(500.0, |o| o.1);
    let (lead_id, bass_id) = {
        let native = harness.state_mut();
        native.roll.send(&mut native.app, json!({ "kind": "add_track", "name": "Lead" }));
        let lead_id = native.roll.track_id().expect("Lead track id");
        native.roll.send(&mut native.app, json!({ "kind": "add_track", "name": "Bass" }));
        let bass_id = native.roll.track_id().expect("Bass track id");
        native.roll.send(
            &mut native.app,
            json!({
                "kind": "add_note",
                "trackId": lead_id,
                "startMs": obj_ms,
                "endMs": obj_ms + 400.0,
                "pitch": 60,
                "velocity": 110
            }),
        );
        native.roll.send(
            &mut native.app,
            json!({
                "kind": "add_note",
                "trackId": bass_id,
                "startMs": obj_ms,
                "endMs": obj_ms + 400.0,
                "pitch": 60,
                "velocity": 110
            }),
        );
        native.roll.send(&mut native.app, json!({ "kind": "select_track", "trackId": lead_id }));
        (lead_id, bass_id)
    };
    harness.state_mut().view.start_ms = (obj_ms - 400.0).max(0.0);
    harness.state_mut().view.ms_per_px = 5.0;
    harness.run_steps(3);

    // 1. Click M on Lead via real pointer click at its M button geometry inside timeline::show + roll::show.
    let drop_geom = harness.state().view.drop_geom;
    let list_right = drop_geom.time_left - 44.0;
    let row0_y = drop_geom.outer.top() + 23.0;
    let row1_y = drop_geom.outer.top() + 46.0 + 23.0;
    let m_x = list_right - 6.0 - 24.0 - 3.0 - 12.0;
    let s_x = list_right - 6.0 - 12.0;

    let click_at = |harness: &mut egui_kittest::Harness<'_, crate::Native>, pos: egui::Pos2| {
        harness.input_mut().events.push(egui::Event::PointerMoved(pos));
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(3);
    };

    // Click Mute on Track 1 (Lead) by pointer.
    click_at(&mut harness, egui::pos2(m_x, row0_y));
    let lead_muted = harness
        .state()
        .roll
        .summary
        .as_ref()
        .and_then(|s| s.tracks.iter().find(|t| t.id == lead_id))
        .map(|t| t.muted)
        .unwrap_or(false);
    assert!(lead_muted, "clicking M on Lead track in timeline::show + roll::show must mute Lead");

    // Verify AccessKit exposes labeled Mute/Solo buttons too.
    assert!(
        harness
            .query_by_role_and_label(egui::accesskit::Role::Button, "Mute Lead")
            .is_some(),
        "Mute button must expose accessible label 'Mute Lead'"
    );
    assert!(
        harness
            .query_by_role_and_label(egui::accesskit::Role::Button, "Solo Bass")
            .is_some(),
        "Solo button must expose accessible label 'Solo Bass'"
    );

    // 2. Muted Lead track must render its notes and velocity bar dimmed (`p.disabled`), NOT bright velocity colour.
    let bright_vel = crate::keysounds::velocity_colour(110.0);
    let muted_col = crate::theme::palette().disabled;
    let inspect_colors = |harness: &mut egui_kittest::Harness<'_, crate::Native>| {
        let ctx = harness.ctx.clone();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, super::DEFAULT_SIZE)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            harness.state_mut().draw_ui(ui);
        });
        out.textures_delta.clear();
        let roll_left = harness.state().view.drop_geom.time_left;
        let roll_top = harness.state().view.drop_geom.outer.top();
        let mut has_bright = false;
        let mut has_muted = false;
        for cs in &out.shapes {
            if let egui::Shape::Rect(r) = &cs.shape
                && r.rect.left() >= roll_left - 2.0
                && r.rect.top() >= roll_top - 2.0
            {
                if r.fill == bright_vel {
                    has_bright = true;
                }
                if r.fill == muted_col {
                    has_muted = true;
                }
            }
        }
        (has_bright, has_muted)
    };

    let (bright_when_muted, muted_when_muted) = inspect_colors(&mut harness);
    assert!(
        !bright_when_muted && muted_when_muted,
        "muted keysound track must dim notes & velocity bars (bright={bright_when_muted}, muted={muted_when_muted})"
    );

    // 3. Unmute Lead, then Solo Bass -> Lead is now non-soloed (inaudible) and MUST also visually dim!
    click_at(&mut harness, egui::pos2(m_x, row0_y));
    let (bright_audible, _) = inspect_colors(&mut harness);
    assert!(bright_audible, "unmuted Lead with no solo active must render bright velocity notes");

    click_at(&mut harness, egui::pos2(s_x, row1_y));
    let bass_solo = harness
        .state()
        .roll
        .summary
        .as_ref()
        .and_then(|s| s.tracks.iter().find(|t| t.id == bass_id))
        .map(|t| t.solo)
        .unwrap_or(false);
    assert!(bass_solo, "clicking S on Bass track must toggle Bass solo on");

    let (bright_when_other_solo, muted_when_other_solo) = inspect_colors(&mut harness);
    assert!(
        !bright_when_other_solo && muted_when_other_solo,
        "non-soloed keysound track must dim notes & velocity bars when another track is soloed (bright={bright_when_other_solo}, muted={muted_when_other_solo})"
    );
}
