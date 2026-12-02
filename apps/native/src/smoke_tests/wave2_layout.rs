//! Beta Release Batch Wave 2 headless `egui_kittest` journeys (Workspace Layout & UI Redesign).
//!
//! PR 2A (`W2-Q1`): Cubase 3-Zone layout — Left Inspector + tabbed Right Zone
//! (`Media | History | Bookmarks | Difficulty`), fold-button & header-toggle persistence,
//! right-to-center Media drag-and-drop, and `1024x640` cramped viewport verification.

use super::{
    CRAMPED_SIZE, DEFAULT_SIZE, assert_rect_in_viewport, build_harness_with_size,
    copy_synthetic_multi_diff, open_copied_map, total_hits,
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

    // 2. Click in-panel fold buttons ("Hide Left Inspector" / "Hide Right Zone") and verify they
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
        .get_by_role_and_label(egui::accesskit::Role::Button, "Hide Right Zone")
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

    // 3. Reopen both zones via remapped header switches ("Left Inspector" and "Right Zone").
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
        .get_by_role_and_label(egui::accesskit::Role::Button, "Right Zone")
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
        .get_by_role_and_label(egui::accesskit::Role::Button, "Hide Right Zone")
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
