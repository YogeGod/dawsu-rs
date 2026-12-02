//! Headless `egui_kittest` user-journey tests for Beta Release Batch Wave 2
//! (Workspace Layout & UI Redesign: `W2-Q1`..`W2-Q4`).

use super::*;
use dawsu_application::RightZoneTab;
use std::path::Path;

fn build_persistent_harness(data_dir: &Path, size: egui::Vec2) -> Harness<'static, Native> {
    let app = Application::headless_persistent(data_dir.to_path_buf());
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

fn write_multi_hit_map(scratch: &Scratch) -> PathBuf {
    let dir = scratch.path("mapset");
    fs::create_dir_all(&dir).expect("create mapset dir");
    let map = dir.join("dawsu! - Wave2 (Tests) [Hitsounds].osu");
    let osu = "\
osu file format v14

[General]
AudioFilename: audio.mp3
AudioLeadIn: 0
PreviewTime: -1
SampleSet: Soft
Mode: 0

[Metadata]
Title:Wave2
Artist:dawsu!
Creator:Tests
Version:Hitsounds
BeatmapID:0
BeatmapSetID:-1

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:5
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,500,4,2,0,80,1,0

[HitObjects]
256,192,1000,1,10,2:2:0:80:
256,192,1500,1,8,2:2:0:60:
256,192,2000,1,2,2:2:0:40:
";
    fs::write(&map, osu).expect("write wave2 fixture map");
    map
}

fn scroll_inspector_until_visible(harness: &mut Harness<'_, Native>, label: &str) {
    let insp_rect = harness.state().panel_rects.0.expect("Left Inspector must be open");
    for _ in 0..8 {
        let r = harness.get_by_label(label).rect();
        if r.bottom() <= insp_rect.bottom() - 8.0 && r.top() >= insp_rect.top() + 90.0 {
            break;
        }
        let delta = if r.bottom() > insp_rect.bottom() - 8.0 {
            -(r.bottom() - insp_rect.bottom() + 80.0)
        } else {
            insp_rect.top() + 120.0 - r.top()
        };
        scroll_at(harness, insp_rect.center(), delta);
    }
    harness.run_steps(10);
}

#[test]
fn wave2_q1_cubase_three_zone_layout_tabs_persistence_and_fold_sync() {
    let scratch = Scratch::new("kittest-wave2-q1");
    let data_dir = scratch.path("data");
    let map = write_multi_hit_map(&scratch);

    // 1. Cubase 3-zone geometry: Left Inspector < Timeline < Right Zone, all 4 tabs inside Right Zone.
    let mut harness = build_persistent_harness(&data_dir, DEFAULT_SIZE);
    open_copied_map(&mut harness, map.clone());

    let (left, right) = harness.state().panel_rects;
    let left_rect = left.expect("Left Inspector must be open by default");
    let right_rect = right.expect("Right Zone must be open by default");
    let (_, first_lane_hdr) = harness.state().view.header_rects[0];
    assert!(left_rect.right() <= first_lane_hdr.left() + 2.0, "Inspector must sit left of timeline");
    assert!(first_lane_hdr.right() < right_rect.left(), "Right Zone must sit right of timeline");

    for tab_label in ["Media", "History", "Bookmarks", "Difficulty"] {
        let tab = harness.get_by_role_and_label(egui::accesskit::Role::Tab, tab_label);
        let r = tab.rect();
        assert!(
            r.left() >= right_rect.left() - 1.0 && r.right() <= right_rect.right() + 1.0,
            "Right Zone tab {tab_label:?} clipped outside right_rect: tab={r:?}, right={right_rect:?}"
        );
    }
    assert_eq!(harness.state().app.preferences().right_zone_tab, RightZoneTab::Media);
    // Preserve PR #194 Media folder-button AccessKit labels.
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Open mapset folder").is_some());
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Open sample library folder").is_some());

    // 2. Switching Right Zone tabs updates preferences & persists across restart.
    harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Bookmarks").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.preferences().right_zone_tab, RightZoneTab::Bookmarks);

    // Add a bookmark, fold Left Inspector via its panel fold button (verifying M5 bugfix!),
    // then step bookmarks via command while Left Inspector is closed.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Hide Inspector").click();
    harness.run_steps(3);
    assert!(!harness.state().app.preferences().show_inspector, "Hide Inspector fold icon must persist closed state");
    assert!(harness.state().panel_rects.0.is_none(), "Left Inspector must stay collapsed after fold click");

    harness.state_mut().app.seek(1000.0);
    harness.state_mut().app.command("addBookmark");
    harness.run_steps(2);
    harness.state_mut().app.seek(0.0);
    harness.state_mut().app.command("nextBookmark");
    harness.run_steps(2);
    assert!(
        harness.state().inspector.bookmark_pick.is_some(),
        "Bookmark stepping must still update bookmark_pick while Left Inspector is closed"
    );

    // Reopen Left Inspector via pinned ribbon PanelLeft toggle, then fold Right Zone via Hide Right Zone.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Inspector").click();
    harness.run_steps(2);
    assert!(harness.state().app.preferences().show_inspector);
    assert!(harness.state().panel_rects.0.is_some());

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Hide Right Zone").click();
    harness.run_steps(3);
    assert!(!harness.state().app.preferences().show_browser, "Hide Right Zone fold icon must persist closed state");
    assert!(harness.state().panel_rects.1.is_none());

    // Reopen Right Zone via pinned ribbon PanelRight toggle and switch to Difficulty tab.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Right Zone").click();
    harness.run_steps(2);
    assert!(harness.state().app.preferences().show_browser);
    harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Difficulty").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.preferences().right_zone_tab, RightZoneTab::Difficulty);
    drop(harness);

    // 3. Reloading from the same persistent data dir restores RightZoneTab::Difficulty.
    let mut reopened = build_persistent_harness(&data_dir, DEFAULT_SIZE);
    open_copied_map(&mut reopened, map);
    assert_eq!(reopened.state().app.preferences().right_zone_tab, RightZoneTab::Difficulty);
    assert!(reopened.state().app.error().is_none());
}

#[test]
fn wave2_q2_inspector_cubase_headers_and_sticky_track_strip() {
    let scratch = Scratch::new("kittest-wave2-q2");
    let map = write_multi_hit_map(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);

    // 1. Sticky Track Header Strip M / S / Aud / Track presets in Hitsounds mode.
    let active_idx = harness.state().app.active_lane();
    let muted_before = harness.state().lanes.rows.iter().find(|r| r.members.contains(&active_idx)).unwrap().muted;
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Mute active track").click();
    harness.run_steps(2);
    let muted_after = harness.state().lanes.rows.iter().find(|r| r.members.contains(&active_idx)).unwrap().muted;
    assert_ne!(muted_before, muted_after, "Track Header M must toggle active lane mute");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Mute active track").click();
    harness.run_steps(2);

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Solo active track").click();
    harness.run_steps(2);
    assert!(
        harness.state().lanes.rows.iter().find(|r| r.members.contains(&active_idx)).unwrap().solo,
        "Track Header S must solo active lane"
    );
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Solo active track").click();
    harness.run_steps(2);

    // 2. Stable collapse ID: collapsing Selection stays collapsed when selection count changes 0 -> N -> 0.
    assert!(harness.query_by_label("Nothing selected").is_some());
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Selection").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Nothing selected").is_none(), "Selection section must collapse");

    harness.state_mut().app.command("selectAll");
    harness.run_steps(2);
    assert!(selection_count(harness.state()) >= 3);
    assert!(
        harness.query_by_label("−5").is_none(),
        "Collapsed Selection must stay collapsed when selection count changes (stable id_salt)"
    );
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Selection").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("−5").is_some(), "Re-expanding Selection must reveal controls");

    // 3. Keysounds mode: Track Header Strip exposes M/S/Aud/Track presets and gainDb commits 1 Undo step.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode);
    // Keysounds section header uses distinct AccessKit label "Keysounds section" (zero collision with mode pill).
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Keysounds section").is_some());

    {
        let s = harness.state_mut();
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "add_track", "name": "Lead" }));
    }
    harness.run_steps(2);
    let tid = harness
        .state()
        .roll
        .summary
        .as_ref()
        .and_then(crate::keysounds::Summary::active)
        .expect("active keysound track after add_track")
        .id;

    // Track Header M toggles keysound track mute cleanly.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Mute active track").click();
    harness.run_steps(2);
    let view = harness.state_mut().app.keysounds_action(&serde_json::json!({ "kind": "view" })).unwrap();
    let track = view["tracks"].as_array().unwrap().iter().find(|t| t["id"].as_u64() == Some(tid)).unwrap();
    assert_eq!(track["muted"].as_bool(), Some(true), "Keysounds Track Header M must mute active track");

    // Setting keysound gain via set_track_gain updates summary gainDb and undoes in 1 step.
    {
        let s = harness.state_mut();
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "set_track_gain", "trackId": tid, "gainDb": -6.0 }));
    }
    harness.run_steps(2);
    assert!((harness.state().roll.summary.as_ref().unwrap().active().unwrap().gain_db - (-6.0)).abs() < 1e-6);
    {
        let s = harness.state_mut();
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "undo" }));
    }
    harness.run_steps(2);
    assert!((harness.state().roll.summary.as_ref().unwrap().active().unwrap().gain_db - 0.0).abs() < 1e-6);
    assert!(harness.state().app.error().is_none());
}

#[test]
fn wave2_q3_decluttered_selection_three_subsections_no_duplicates() {
    let scratch = Scratch::new("kittest-wave2-q3");
    let map = write_multi_hit_map(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);

    // 1. Ribbon duplicates removed from Inspector: no "Insert volume" in Inspector, only 1 "Audition" button (toolbar).
    assert!(
        harness.query_by_label("Insert volume").is_none(),
        "Duplicate 'Insert volume' row must be removed from Inspector"
    );
    assert_eq!(
        harness.query_all_by_label("Audition").count(),
        1,
        "Only the single ribbon 'Audition' button may exist (no duplicate Inspector Audition switch)"
    );

    // Batch Volume & Scale and Rhythm Gallery start collapsed by default.
    assert!(harness.query_by_label("Apply").is_none(), "Batch Volume & Scale must start collapsed");
    assert!(harness.query_by_label("1 & 3").is_none(), "Rhythm Gallery must start collapsed");
    assert_eq!(
        harness.query_all_by_label("Scale by volume…").count(),
        1,
        "Exactly one 'Scale by volume…' button when 0 hits selected"
    );

    // 2. Select ONLY the first hit on lane 0 (1000 ms, 80%) while leaving sibling hit at 1000 ms and other timestamps unselected.
    let (lane0_y, x1000) = {
        let s = harness.state();
        let (_, hdr) = s.view.header_rects[0];
        (hdr.center().y, hdr.right() + s.view.x_of(1000.0))
    };
    let hit_pt = egui::pos2(x1000, lane0_y);
    harness.input_mut().events.push(egui::Event::PointerMoved(hit_pt));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: hit_pt,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: hit_pt,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    assert_eq!(selection_count(harness.state()), 1, "Clicking first hit must select exactly 1 hit");

    // Verify all Selection controls fit strictly inside Left Inspector width.
    let insp_rect = harness.state().panel_rects.0.expect("Left Inspector open");
    for lbl in ["−5", "+5", "Soft", "Normal", "Drum", "W", "F", "C", "Quantize…", "Repeat…", "Dup", "Delete"] {
        let r = harness
            .get_by_role_and_label(egui::accesskit::Role::Button, lbl)
            .rect();
        assert!(
            r.right() <= insp_rect.right() + 1.0,
            "Selection control {lbl:?} overflows Left Inspector right edge: {r:?} vs {insp_rect:?}"
        );
    }

    // 3. Expand Batch Volume & Scale, apply selection-scoped Scale % (50%), verify ONLY selected hit changed & 1-step undo.
    scroll_inspector_until_visible(&mut harness, "Batch Volume & Scale");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Batch Volume & Scale").click();
    harness.run_steps(2);
    assert_eq!(
        harness.query_all_by_label("Scale by volume…").count(),
        1,
        "Exactly one 'Scale by volume…' button when selection is active and Batch Volume is expanded"
    );

    let vols_before: Vec<Vec<Option<i32>>> = harness.state().lanes.rows.iter().map(|r| r.volumes.clone()).collect();
    harness.state_mut().inspector.change_volume.mode = crate::inspector_selection::VolumeChangeMode::ScalePercent;
    harness.state_mut().inspector.change_volume.amount = 50;
    harness.run_steps(2);
    scroll_inspector_until_visible(&mut harness, "Apply");
    harness.get_by_label("Apply").click();
    harness.run_steps(2);

    let vols_after: Vec<Vec<Option<i32>>> = harness.state().lanes.rows.iter().map(|r| r.volumes.clone()).collect();
    let changed_cells: usize = vols_before
        .iter()
        .zip(&vols_after)
        .flat_map(|(a, b)| a.iter().zip(b.iter()))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(changed_cells, 1, "Scale % with SelectedHits must scale ONLY the 1 selected hit (not siblings or other timestamps)");
    assert_eq!(crate::inspector::selected_volume_range(&harness.state().lanes), Some((40, 40)), "80% * 50% must become 40%");

    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    let vols_undone: Vec<Vec<Option<i32>>> = harness.state().lanes.rows.iter().map(|r| r.volumes.clone()).collect();
    assert_eq!(vols_undone, vols_before, "Undo must restore original volume in one step");
    assert!(harness.state().app.error().is_none());
}

#[test]
fn wave2_q4_compact_toolbar_and_pinned_edges() {
    let scratch = Scratch::new("kittest-wave2-q4");
    let data_dir = scratch.path("data");
    let map = write_multi_hit_map(&scratch);

    // 1. At 1024x640 AND 900x640, Modes stay pinned far left & Compact + 3 Zone toggles stay pinned far right.
    for size in [CRAMPED_SIZE, egui::vec2(900.0, 640.0)] {
        let mut harness = build_persistent_harness(&data_dir, size);
        open_copied_map(&mut harness, map.clone());
        let vp = harness.ctx.content_rect();

        let hitsounds_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Hitsounds").rect();
        let compact_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Compact toolbar").rect();
        let right_zone_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Right Zone").rect();
        assert_rect_in_viewport(hitsounds_r, vp, "Pinned left Hitsounds mode");
        assert_rect_in_viewport(compact_r, vp, "Pinned right Compact toggle");
        assert_rect_in_viewport(right_zone_r, vp, "Pinned right Right Zone toggle");
        assert!(hitsounds_r.left() < 40.0, "Modes well must stay glued far left: {hitsounds_r:?}");
        assert!(vp.right() - right_zone_r.right() < 40.0, "Zone switches must stay glued far right: {right_zone_r:?} in {vp:?}");
        assert!(compact_r.right() <= right_zone_r.left(), "Compact button sits immediately left of Zone switches");

        // Vol presets stay visible in full mode at 1024x640 too.
        if size.x >= 1024.0 {
            assert_label_in_viewport(&harness, "Insert volume presets", "1024x640 full ribbon Vol presets");
        }
    }

    // 2. Toggle Compact mode at 1024x640: pills shrink to icon-only while Snap + Vol stay full & Audition/Object lines stay adjacent.
    let mut harness = build_persistent_harness(&data_dir, CRAMPED_SIZE);
    open_copied_map(&mut harness, map.clone());
    let full_select_w = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Select").rect().width();

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Compact toolbar").click();
    harness.run_steps(2);
    assert!(harness.state().app.preferences().compact_toolbar, "Compact toolbar toggle must enable compact mode");

    let compact_select_w = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Select").rect().width();
    assert!(
        compact_select_w < full_select_w - 15.0,
        "Compact mode must shrink Select pill to icon-only ({compact_select_w} vs {full_select_w})"
    );
    assert_label_in_viewport(&harness, "Insert volume presets", "Compact mode keeps Vol presets full & visible");
    let snap_pill = harness
        .query_by_label("Grid")
        .or_else(|| harness.query_by_label("Objects"))
        .expect("Compact mode keeps Snap mode pill full & visible");
    assert_rect_in_viewport(snap_pill.rect(), harness.ctx.content_rect(), "Compact mode Snap mode pill at 1024x640");

    let aud_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Audition").rect();
    let obj_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Object lines").rect();
    assert!((aud_r.center().y - obj_r.center().y).abs() < 4.0);
    assert!(obj_r.left() >= aud_r.right() - 1.0 && obj_r.left() - aud_r.right() < 24.0);

    // 3. Verify View > Compact toolbar works in Keysounds mode too and persists across restart.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds").click();
    harness.run_steps(2);
    assert!(harness.state().keys_mode);
    click_menu_item(&mut harness, "View", "Compact toolbar");
    assert!(!harness.state().app.preferences().compact_toolbar, "View > Compact toolbar must toggle off in Keysounds mode");
    click_menu_item(&mut harness, "View", "Compact toolbar");
    assert!(harness.state().app.preferences().compact_toolbar, "View > Compact toolbar must toggle back on");
    drop(harness);

    let mut reopened = build_persistent_harness(&data_dir, CRAMPED_SIZE);
    open_copied_map(&mut reopened, map);
    assert!(reopened.state().app.preferences().compact_toolbar, "compact_toolbar must persist across restarts");
    assert!(reopened.state().app.error().is_none());
}

#[test]
fn wave2_inspector_sliders_do_not_trap_keyboard_focus_after_pointer_click() {
    let scratch = Scratch::new("kittest-wave2-slider-focus");
    let map = write_multi_hit_map(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);

    // Select all hits so both Track Header gain slider and Selection gradient volume slider are active.
    harness.state_mut().app.command("selectAll");
    harness.run_steps(2);

    // 1. Click Track Header gain slider with the mouse, then press Home and ArrowLeft:
    //    active lane gain must NOT silently slam to 0% or shift.
    let track_slider = harness.get_by_role_and_label(egui::accesskit::Role::Slider, "Track gain");
    let ts_pt = track_slider.rect().center();
    harness.input_mut().events.push(egui::Event::PointerMoved(ts_pt));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: ts_pt,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: ts_pt,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    let active_idx = harness.state().app.active_lane();
    let gain_after_click = harness.state().scene.as_ref().unwrap().lanes[active_idx].gain;
    harness.key_press(egui::Key::Home);
    harness.run_steps(2);
    harness.key_press(egui::Key::ArrowLeft);
    harness.run_steps(2);
    let gain_after_keys = harness.state().scene.as_ref().unwrap().lanes[active_idx].gain;
    assert!(
        (gain_after_keys - gain_after_click).abs() < 1e-6,
        "Mouse click on Track Header gain slider must not trap focus for Home/ArrowLeft ({gain_after_click} -> {gain_after_keys})"
    );

    // 2. Click Selection gradient volume slider with the mouse, then press Home and ArrowLeft:
    //    selection volume must NOT silently slam to 5% or shift.
    let sel_slider_rect = harness
        .query_all_by_role(egui::accesskit::Role::Slider)
        .find(|n| n.accesskit_node().label().unwrap_or_default().is_empty())
        .expect("Selection gradient volume slider must render")
        .rect();
    let ss_pt = sel_slider_rect.center();
    harness.input_mut().events.push(egui::Event::PointerMoved(ss_pt));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: ss_pt,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: ss_pt,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    let vol_after_click = crate::inspector::selected_volume_range(&harness.state().lanes).unwrap();
    harness.key_press(egui::Key::Home);
    harness.run_steps(2);
    harness.key_press(egui::Key::ArrowLeft);
    harness.run_steps(2);
    let vol_after_keys = crate::inspector::selected_volume_range(&harness.state().lanes).unwrap();
    assert_eq!(
        vol_after_keys, vol_after_click,
        "Mouse click on Selection gradient volume slider must not trap focus for Home/ArrowLeft"
    );
}
