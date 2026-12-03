//! Beta Release Batch Wave 2 headless `egui_kittest` journeys (Workspace Layout & UI Redesign).
//!
//! PR 2A (`W2-Q1`): Cubase 3-Zone layout — Left Inspector + tabbed Right Zone
//! (`Media | History | Bookmarks | Difficulty`), fold-button & header-toggle persistence,
//! right-to-center Media drag-and-drop, and `1024x640` cramped viewport verification.

use super::{
    CRAMPED_SIZE, CTRL, DEFAULT_SIZE, assert_rect_in_viewport, build_harness,
    build_harness_with_size, copy_synthetic_multi_diff, open_copied_map, total_hits,
};
use crate::{Native, theme, updater};
use dawsu_application::Application;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::sync::Arc;

fn build_persistent_harness(scratch: &Scratch, size: egui::Vec2) -> Harness<'static, Native> {
    let app = Application::headless_persistent(scratch.path("data"));
    let state = Native::new(app, Arc::new(updater::StagedUpdate::default()), 1.0);
    Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(|ctx| {
            theme::apply(ctx);
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        })
        .build_ui_state(
            |ui, native: &mut Native| {
                native.draw_ui(ui);
            },
            state,
        )
}

fn minimal_pcm_wav_bytes(sample_val: i16) -> Vec<u8> {
    let num_samples: u32 = 200;
    let data_len = num_samples * 2;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&44100u32.to_le_bytes());
    out.extend_from_slice(&(44100u32 * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for _ in 0..num_samples {
        out.extend_from_slice(&sample_val.to_le_bytes());
    }
    out
}

#[test]
fn wave2_q1_three_zone_layout_panel_toggles_and_right_zone_tabs() {
    let scratch = Scratch::new("kittest-wave2-q1-zones");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_persistent_harness(&scratch, DEFAULT_SIZE);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(3);

    // 1. Verify Left Inspector is strictly left of timeline and Right Zone is strictly right of timeline.
    let left_insp = harness
        .state()
        .zones
        .left_inspector
        .expect("Left Inspector must render by default");
    let right_zone = harness
        .state()
        .zones
        .right_zone
        .expect("Right Zone must render by default");
    let (_, first_lane_header) = harness.state().view.header_rects[0];
    assert!(
        left_insp.right() <= first_lane_header.left() + 2.0,
        "Left Inspector ({left_insp:?}) must sit to the left of timeline ({first_lane_header:?})"
    );
    assert!(
        right_zone.left() >= first_lane_header.right(),
        "Right Zone ({right_zone:?}) must sit to the right of timeline ({first_lane_header:?})"
    );
    assert_eq!(harness.state().app.preferences().right_zone_tab, "media");

    // 2. Click in-panel fold buttons ("Hide Left Inspector" / "Hide Side Panel") and verify they
    //    actually collapse their panels and persist (regression check for show_collapsible clobber).
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Hide Left Inspector")
        .click();
    harness.run_steps(3);
    assert!(
        harness.state().zones.left_inspector.is_none(),
        "Hide Left Inspector fold button must collapse Left Inspector"
    );
    assert!(!harness.state().app.preferences().show_inspector);

    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Hide Side Panel")
        .click();
    harness.run_steps(3);
    assert!(
        harness.state().zones.right_zone.is_none(),
        "Hide Right Zone fold button must collapse Right Zone"
    );
    assert!(!harness.state().app.preferences().show_browser);

    // Confirm folded state persisted on disk.
    let reloaded_closed = Application::headless_persistent(scratch.path("data"));
    assert!(!reloaded_closed.preferences().show_inspector);
    assert!(!reloaded_closed.preferences().show_browser);

    // 3. Reopen both zones via remapped header switches ("Left Inspector" and "Side Panel").
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Left Inspector")
        .click();
    harness.run_steps(3);
    assert!(
        harness.state().zones.left_inspector.is_some(),
        "Header Left Inspector toggle must reopen Left Inspector"
    );
    assert!(harness.state().app.preferences().show_inspector);

    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Side Panel")
        .click();
    harness.run_steps(3);
    assert!(
        harness.state().zones.right_zone.is_some(),
        "Header Right Zone toggle must reopen Right Zone"
    );
    assert!(harness.state().app.preferences().show_browser);

    // 4. Make one edit so History has a jumpable step, then walk all 4 Right Zone tabs.
    let hits_before = total_hits(harness.state());
    let lane_row = harness.state().lanes.rows[0].scene_row;
    assert!(harness.state_mut().app.toggle_step_hit(lane_row, 3000.0));
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), hits_before + 1);

    // Switch to History tab -> verify "Opened difficulty" renders and clicking it jumps history back.
    harness
        .get_by_role_and_label(egui::accesskit::Role::Tab, "History")
        .click();
    harness.run_steps(3);
    assert_eq!(harness.state().app.preferences().right_zone_tab, "history");
    harness.get_by_label("Opened difficulty").click();
    harness.run_steps(3);
    assert_eq!(
        total_hits(harness.state()),
        hits_before,
        "Clicking Opened difficulty in Right Zone History tab must undo back to initial state"
    );

    // Switch to Bookmarks tab -> verify "+ Add" / "Previous" / "Next" render.
    harness
        .get_by_role_and_label(egui::accesskit::Role::Tab, "Bookmarks")
        .click();
    harness.run_steps(3);
    assert_eq!(harness.state().app.preferences().right_zone_tab, "bookmarks");
    assert!(
        harness
            .query_by_role_and_label(egui::accesskit::Role::Button, "Add bookmark")
            .is_some(),
        "Bookmarks tab must render accessible Add bookmark button"
    );
    assert!(harness.query_by_label("Previous").is_some());
    assert!(harness.query_by_label("Next").is_some());

    // Switch to Difficulty tab -> verify action buttons render and persist across reload.
    harness
        .get_by_role_and_label(egui::accesskit::Role::Tab, "Difficulty")
        .click();
    harness.run_steps(3);
    assert_eq!(harness.state().app.preferences().right_zone_tab, "difficulty");
    assert!(harness.query_by_label("Generate…").is_some());
    assert!(harness.query_by_label("Merge settings…").is_some());

    let reloaded_tab = Application::headless_persistent(scratch.path("data"));
    assert_eq!(
        reloaded_tab.preferences().right_zone_tab,
        "difficulty",
        "Selected Right Zone tab must persist across restart"
    );

    // Switch back to Media tab -> verify Wave 4 Media search & filter controls render.
    harness
        .get_by_role_and_label(egui::accesskit::Role::Tab, "Media")
        .click();
    harness.run_steps(3);
    assert_eq!(harness.state().app.preferences().right_zone_tab, "media");
    assert!(harness.query_by_label("Filters").is_some());
    assert!(harness.query_by_label("Refresh media folder").is_some());
    assert!(harness.state().app.error().is_none());
}

#[test]
fn wave2_q1_media_right_to_center_sample_drag_and_cramped_1024x640() {
    let scratch = Scratch::new("kittest-wave2-q1-cramped-dnd");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib_dir = scratch.path("sample-lib");
    fs::create_dir_all(&lib_dir).unwrap();
    fs::write(lib_dir.join("right_zone_snare.wav"), minimal_pcm_wav_bytes(9000)).unwrap();

    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness
        .state_mut()
        .app
        .update_preferences(|p| p.hitsound_library = Some(lib_dir.clone()));
    harness.run_steps(3);

    let viewport = harness.ctx.content_rect();
    let left_insp = harness
        .state()
        .zones
        .left_inspector
        .expect("Left Inspector must render at 1024x640");
    let right_zone = harness
        .state()
        .zones
        .right_zone
        .expect("Right Zone must render at 1024x640");
    assert_rect_in_viewport(left_insp, viewport, "1024x640 Left Inspector");
    assert_rect_in_viewport(right_zone, viewport, "1024x640 Right Zone");

    // Verify all 4 Right Zone tabs + Hide Right Zone fold button fit inside right_zone with zero overlap.
    let mut tab_rects = Vec::new();
    for label in ["Media", "History", "Bookmarks", "Difficulty"] {
        let r = harness
            .get_by_role_and_label(egui::accesskit::Role::Tab, label)
            .rect();
        assert_rect_in_viewport(r, right_zone, &format!("1024x640 Right Zone tab {label}"));
        tab_rects.push((label, r));
    }
    let fold_rect = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Hide Side Panel")
        .rect();
    assert_rect_in_viewport(fold_rect, right_zone, "1024x640 Hide Right Zone button");
    for w in tab_rects.windows(2) {
        assert!(
            w[0].1.right() <= w[1].1.left() + 1.0,
            "Right Zone tabs {:?} ({:?}) and {:?} ({:?}) must not overlap",
            w[0].0,
            w[0].1,
            w[1].0,
            w[1].1
        );
    }
    assert!(
        tab_rects.last().unwrap().1.right() <= fold_rect.left() + 1.0,
        "Last tab must sit left of Hide Right Zone button"
    );

    // Media top bar controls (Refresh + Filters) must fit cleanly inside Right Zone without clipping.
    let refresh_btn = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Refresh media folder")
        .rect();
    let filters_btn = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Filters")
        .rect();
    assert!(
        (right_zone.width() - crate::workspace_zones::RIGHT_ZONE_W).abs() <= 2.0
            && filters_btn.right() <= right_zone.right() - 2.0,
        "Right Zone width/buttons overflow: right_zone={right_zone:?}, refresh_btn={refresh_btn:?}, filters_btn={filters_btn:?}"
    );
    assert_rect_in_viewport(refresh_btn, right_zone, "1024x640 Media button Refresh media folder");
    assert_rect_in_viewport(filters_btn, right_zone, "1024x640 Media button Filters");

    // Drag a library sample right-to-center from Right Zone Media tab onto a timeline lane header.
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
        .query_all_by_label_contains("right_zone_snare.wav")
        .next()
        .expect("right_zone_snare.wav must appear in Right Zone Media -> Hitsound Library")
        .rect()
        .center();
    assert!(
        sample_pos.x >= right_zone.left() && sample_pos.x <= viewport.right(),
        "Media sample row ({sample_pos:?}) must originate inside Right Zone within viewport"
    );
    let (lane_idx, header_rect) = harness
        .state()
        .view
        .header_rects
        .iter()
        .copied()
        .find(|&(idx, _)| harness.state().lanes.rows[idx].can_replace)
        .expect("replaceable lane header at 1024x640");
    let drop_target = egui::pos2(header_rect.right() - 24.0, header_rect.center().y);
    let target_scene_row = harness.state().lanes.rows[lane_idx].scene_row;
    let before_sample = harness.state().scene.as_ref().unwrap().lanes[target_scene_row]
        .sample
        .clone();

    harness.input_mut().events.push(egui::Event::PointerMoved(sample_pos));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: sample_pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(egui::pos2(sample_pos.x - 24.0, sample_pos.y)));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(drop_target));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: drop_target,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(3);

    assert!(
        harness.state().app.error().is_none(),
        "Right-to-center Media drag must succeed, got {:?}",
        harness.state().app.error()
    );
    let active_row = harness.state().app.active_lane();
    assert_ne!(
        harness.state().scene.as_ref().unwrap().lanes[active_row].sample,
        before_sample,
        "Dragging sample from Right Zone Media tab onto timeline lane header must replace its sample"
    );
}

#[test]
fn wave2_q2_track_header_mute_solo_gain_and_presets() {
    let scratch = Scratch::new("kittest-wave2-q2-track-header");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(3);

    // 1. Verify vertical ordering: Track Header -> Selection -> Sample & Routing -> Map Preview.
    let mute_rect = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Track mute")
        .rect();
    let sel_rect = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Selection")
        .rect();
    let sample_routing_rect = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Sample & Routing")
        .rect();
    let map_preview_rect = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Map Preview")
        .rect();
    assert!(
        mute_rect.bottom() <= sel_rect.top() + 8.0
            && sel_rect.bottom() <= sample_routing_rect.top()
            && sample_routing_rect.bottom() <= map_preview_rect.top(),
        "Left Inspector vertical order mismatch: mute={mute_rect:?}, sel={sel_rect:?}, sample_routing={sample_routing_rect:?}, map_preview={map_preview_rect:?}"
    );

    // 2. Toggle Track Header Mute / Solo in Hitsounds mode and verify timeline lane state updates.
    let active = harness.state().app.active_lane();
    let muted_before = harness.state().scene.as_ref().unwrap().lanes[active].muted;
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Track mute")
        .click();
    harness.run_steps(2);
    assert_ne!(
        harness.state().scene.as_ref().unwrap().lanes[active].muted,
        muted_before,
        "Track mute button must toggle active lane mute state"
    );
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Track mute")
        .click();
    harness.run_steps(2);

    let solo_before = harness.state().scene.as_ref().unwrap().lanes[active].solo;
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Track solo")
        .click();
    harness.run_steps(2);
    assert_ne!(
        harness.state().scene.as_ref().unwrap().lanes[active].solo,
        solo_before,
        "Track solo button must toggle active lane solo state"
    );
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Track solo")
        .click();
    harness.run_steps(2);

    // 3. Apply a Track Preset gain ("Soft (70%)") and confirm scene lane gain updates.
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Track presets")
        .click();
    harness.run_steps(2);
    harness.get_by_label("Soft (70%)").click();
    harness.run_steps(2);
    let gain_after = harness.state().scene.as_ref().unwrap().lanes[active].gain;
    assert!(
        (gain_after - 0.70).abs() < 0.02,
        "Soft (70%) Track Preset must set active lane gain to 0.70, got {gain_after}"
    );

    // 4. Drums mode: Track presets offers "Open Drum Map…" and opens Drum setup modal.
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Track presets")
        .click();
    harness.run_steps(2);
    harness.get_by_label("Open Drum Map…").click();
    harness.run_steps(2);
    assert!(
        harness.state().drum_ui.setup,
        "Open Drum Map… inside Track presets must open the Drum Map setup dialog"
    );
    harness.state_mut().drum_ui.setup = false;
    harness.run_steps(2);

    // 5. Keysounds mode: works cleanly with 0 tracks ("No tracks") and with >=1 track (M/S + velocity).
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds")
        .click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode);
    {
        let s = harness.state_mut();
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "add_track", "name": "Lead" }));
        let tid = s.roll.summary.as_ref().unwrap().tracks[0].id;
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "select_track", "trackId": tid }));
    }
    harness.run_steps(3);
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Track mute")
        .click();
    harness.run_steps(2);
    assert!(
        harness.state().roll.summary.as_ref().unwrap().active().unwrap().muted,
        "Track mute in Keysounds mode must mute the active keysound track"
    );
    assert!(
        harness
            .query_by_role_and_label(egui::accesskit::Role::Slider, "Track velocity")
            .is_some(),
        "Keysounds Track Header must expose accessible Track velocity slider"
    );
    harness.state_mut().roll.typing.velocity = 127;
    harness.run_steps(2);
    let vel_rect = harness
        .get_by_role_and_label(egui::accesskit::Role::Label, "Vel 127")
        .rect();
    assert!(
        vel_rect.height() <= 22.0,
        "Keysounds 'Vel 127' readout must remain single-line without wrapping: {vel_rect:?}"
    );
    assert!(harness.state().app.error().is_none());
}

#[test]
fn wave2_q3_decluttered_selection_subsections_scale_undo_and_no_dupes() {
    let scratch = Scratch::new("kittest-wave2-q3-selection");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(3);

    let left_insp = harness
        .state()
        .zones
        .left_inspector
        .expect("Left Inspector must render at 1024x640");

    // 1. Empty selection: "Insert volume" duplicate is gone; Batch Volume & Scale still exposes
    //    "Scale by volume…" when expanded.
    assert!(
        harness.query_by_label("Insert volume").is_none(),
        "Insert volume duplicate must be removed from Selection Inspector"
    );
    assert!(
        harness.query_by_label("Scale by volume…").is_none(),
        "Batch Volume & Scale must start collapsed by default"
    );
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Batch Volume & Scale")
        .click();
    harness.run_steps(2);
    assert!(
        harness.query_by_label("Scale by volume…").is_some(),
        "Scale by volume… must remain reachable inside Batch Volume & Scale even with 0 hits selected"
    );
    // Collapse Batch Volume & Scale again before checking cramped core fit.
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Batch Volume & Scale")
        .click();
    harness.run_steps(2);

    // 2. Select all hits -> verify Selection · N hits core controls + pills fit inside Left Inspector at 1024x640.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(3);
    let sel_count = harness
        .state()
        .scene
        .as_ref()
        .and_then(|s| s.selection.as_ref())
        .map_or(0, |s| s.count);
    assert!(sel_count >= 2, "expected multiple hits selected, got {sel_count}");
    let header_label = format!("Selection · {sel_count} hits");
    let header_rect = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, &header_label)
        .rect();
    assert_rect_in_viewport(header_rect, left_insp, "1024x640 Selection header");
    for label in ["Move", "−5", "+5", "Quantize…", "Repeat…", "Duplicate", "Delete"] {
        let r = harness
            .get_by_role_and_label(egui::accesskit::Role::Button, label)
            .rect();
        assert_rect_in_viewport(r, left_insp, &format!("1024x640 Selection button {label}"));
    }

    // 3. Multi-step drag on osu! gradient slider must commit release-frame value in exactly ONE undo step.
    let hist_before = harness.state().scene.as_ref().unwrap().history.len();
    let vol_before = crate::inspector::selected_volume_range(&harness.state().lanes).unwrap();
    let slider_rect = harness
        .get_by_role_and_label(egui::accesskit::Role::Slider, "Selection volume")
        .rect();
    let p_start = egui::pos2(slider_rect.left() + slider_rect.width() * 0.25, slider_rect.center().y);
    let p_mid = egui::pos2(slider_rect.left() + slider_rect.width() * 0.55, slider_rect.center().y);
    let p_end = egui::pos2(slider_rect.left() + slider_rect.width() * 0.90, slider_rect.center().y);
    let p_release = egui::pos2(slider_rect.right() - 6.0, slider_rect.center().y);
    harness.input_mut().events.push(egui::Event::PointerMoved(p_start));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: p_start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(p_mid));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(p_end));
    harness.step();
    // Move to 100% on the release frame itself so release-frame position is committed rather than previous draft.
    harness.input_mut().events.push(egui::Event::PointerMoved(p_release));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: p_release,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(3);
    let hist_after_drag = harness.state().scene.as_ref().unwrap().history.len();
    assert_eq!(
        hist_after_drag,
        hist_before + 1,
        "Multi-step drag on volume gradient slider must create exactly 1 History entry"
    );
    let vol_after_drag = crate::inspector::selected_volume_range(&harness.state().lanes).unwrap();
    let mid = crate::inspector::volume_slider_value(vol_before.0, vol_before.1);
    let expected_after_drag = if vol_before.0 == vol_before.1 {
        (100, 100)
    } else {
        let delta = 100 - mid;
        ((vol_before.0 + delta).clamp(5, 100), (vol_before.1 + delta).clamp(5, 100))
    };
    assert_eq!(
        vol_after_drag,
        expected_after_drag,
        "Gradient slider release must commit the release-frame position (100%, expected {expected_after_drag:?}), got {vol_after_drag:?}"
    );
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(
        crate::inspector::selected_volume_range(&harness.state().lanes).unwrap(),
        vol_before,
        "Single Ctrl+Z must undo the entire gradient slider drag"
    );

    // 4. Expand Batch Volume & Scale (scroll Left Inspector into view at 1024x640), apply Scale % (50%), verify volume drops, and undo cleanly.
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Batch Volume & Scale")
        .click();
    harness.run_steps(2);
    let scroll_pt = egui::pos2(left_insp.center().x, left_insp.bottom() - 120.0);
    let combo_rect = harness.get_by_value("Set all").rect();
    if combo_rect.bottom() > left_insp.bottom() - 16.0 {
        super::scroll_at(&mut harness, scroll_pt, -(combo_rect.bottom() - left_insp.bottom() + 48.0));
    }
    harness.get_by_value("Set all").click();
    harness.run_steps(2);
    harness.get_by_label("Scale %").click();
    harness.run_steps(2);
    assert_eq!(
        harness.state().inspector.selection.change_volume.mode,
        crate::inspector::VolumeChangeMode::Scale,
        "Clicking Scale % must switch mode to Scale"
    );
    let before_scale = crate::inspector::selected_volume_range(&harness.state().lanes).unwrap();
    harness.state_mut().inspector.selection.change_volume.amount = 50;
    harness.run_steps(1);
    let apply_rect = harness.get_by_label("Apply").rect();
    if apply_rect.bottom() > left_insp.bottom() - 16.0 {
        super::scroll_at(&mut harness, scroll_pt, -(apply_rect.bottom() - left_insp.bottom() + 96.0));
        harness.run_steps(8);
    }
    let apply_rect_after = harness.get_by_label("Apply").rect();
    assert_rect_in_viewport(apply_rect_after, left_insp, "Apply button before click");
    harness.get_by_label("Apply").click();
    harness.run_steps(2);
    let after_scale = crate::inspector::selected_volume_range(&harness.state().lanes).unwrap();
    assert!(
        after_scale.1 < before_scale.1,
        "Batch Volume Scale % (50%) must scale selected volumes down: before={before_scale:?}, after={after_scale:?}"
    );
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(
        crate::inspector::selected_volume_range(&harness.state().lanes).unwrap(),
        before_scale,
        "Ctrl+Z must undo Batch Volume Scale % cleanly"
    );

    // 5. Expand Rhythm Gallery -> verify presets + Custom… render.
    let rg_rect = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Rhythm Gallery")
        .rect();
    if rg_rect.bottom() > left_insp.bottom() - 16.0 {
        super::scroll_at(&mut harness, scroll_pt, -(rg_rect.bottom() - left_insp.bottom() + 96.0));
        harness.run_steps(8);
    }
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Rhythm Gallery")
        .click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Custom…").is_some());
    assert!(harness.query_by_label("Bar").is_some());

    // 6. Scroll back to top, collapse Selection core -> deselect (title changes from "Selection · N hits" to "Selection")
    //    -> confirm section stays collapsed via stable spec.id!
    super::scroll_at(&mut harness, scroll_pt, 1200.0);
    harness.run_steps(8);
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, &header_label)
        .click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Move").is_none());
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(
        harness.query_by_label("Nothing selected").is_none(),
        "Selection core must remain collapsed even when dynamic title changes from Selection · N hits to Selection"
    );
    assert!(harness.state().app.error().is_none());
}

#[test]
fn wave2_q4_compact_toolbar_and_pinned_edges() {
    let scratch = Scratch::new("kittest-wave2-q4-ribbon");
    let (source, _) = copy_synthetic_multi_diff(&scratch);

    // 1. At 1024x640 AND 900x640, Modes stay pinned far left & Compact + 3 Zone switches stay pinned far right.
    for size in [CRAMPED_SIZE, egui::vec2(900.0, 640.0)] {
        let mut harness = build_persistent_harness(&scratch, size);
        open_copied_map(&mut harness, source.clone());
        let vp = harness.ctx.content_rect();

        let hitsounds_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Hitsounds").rect();
        let compact_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Compact toolbar").rect();
        let left_insp_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Left Inspector").rect();
        let right_zone_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Side Panel").rect();
        assert_rect_in_viewport(hitsounds_r, vp, "Pinned left Hitsounds mode");
        assert_rect_in_viewport(compact_r, vp, "Pinned right Compact toggle");
        assert_rect_in_viewport(left_insp_r, vp, "Pinned right Left Inspector toggle");
        assert_rect_in_viewport(right_zone_r, vp, "Pinned right Right Zone toggle");
        assert!(hitsounds_r.left() < 40.0, "Modes well must stay glued far left: {hitsounds_r:?}");
        assert!(vp.right() - right_zone_r.right() < 40.0, "Zone switches must stay glued far right: {right_zone_r:?} in {vp:?}");
        assert!(compact_r.right() <= left_insp_r.left(), "Compact button sits immediately left of Zone switches");

        if size.x >= 1024.0 {
            super::assert_label_in_viewport(&harness, "Insert volume presets", "1024x640 full ribbon Vol presets");
        }
    }

    // 2. Toggle Compact mode at 1024x640: pills shrink to icon-only while Snap + Vol stay full & Audition/Object lines stay adjacent.
    let mut harness = build_persistent_harness(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source.clone());
    let full_select_w = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Select").rect().width();

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Compact toolbar").click();
    harness.run_steps(2);
    assert!(harness.state().app.preferences().compact_toolbar, "Compact toolbar toggle must enable compact mode");

    let compact_select_w = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Select").rect().width();
    assert!(
        compact_select_w < full_select_w - 15.0,
        "Compact mode must shrink Select pill to icon-only ({compact_select_w} vs {full_select_w})"
    );
    super::assert_label_in_viewport(&harness, "Insert volume presets", "Compact mode keeps Vol presets full & visible");
    let snap_pill = harness
        .query_by_label("Grid")
        .or_else(|| harness.query_by_label("Objects"))
        .expect("Compact mode keeps Snap mode pill full & visible");
    assert_rect_in_viewport(snap_pill.rect(), harness.ctx.content_rect(), "Compact mode Snap mode pill at 1024x640");

    let aud_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Audition").rect();
    let obj_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Object lines").rect();
    assert!((aud_r.center().y - obj_r.center().y).abs() < 4.0);
    assert!(obj_r.left() >= aud_r.right() - 1.0 && obj_r.left() - aud_r.right() < 24.0);

    // 3. View > Compact toolbar works in Keysounds mode too and persists across restart.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds").click();
    harness.run_steps(2);
    assert!(harness.state().keys_mode);
    super::click_menu_item(&mut harness, "View", "Compact toolbar");
    assert!(!harness.state().app.preferences().compact_toolbar, "View > Compact toolbar must toggle off in Keysounds mode");
    super::click_menu_item(&mut harness, "View", "Compact toolbar");
    assert!(harness.state().app.preferences().compact_toolbar, "View > Compact toolbar must toggle back on");
    drop(harness);

    let mut reopened = build_persistent_harness(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut reopened, source);
    assert!(reopened.state().app.preferences().compact_toolbar, "compact_toolbar must persist across restarts");
    assert!(reopened.state().app.error().is_none());
}
