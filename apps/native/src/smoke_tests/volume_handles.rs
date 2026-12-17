//! Strict `egui_kittest` user-journey suite for Cubase-style Volume & Velocity smart handles
//! (Tasks 4 & 5) and Cubase Pro 16 Drum Editor operations (Section 7).
//!
//! Every journey drives the real `Native::draw_ui` loop via AccessKit queries, real pointer
//! drags, and real keyboard modifiers/shortcuts (never bypassing via backend mutators).

use super::{CRAMPED_SIZE, CTRL, assert_rect_in_viewport, build_harness, build_harness_with_size, open_copied_map, selection_count, total_hits};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::PathBuf;

const HANDLE_LABELS_BASE: [&str; 5] = ["Tilt Left", "Scale Vertically", "Move Vertically", "Tilt Right", "Scale Around Absolute Center"];

const HANDLE_LABELS_ALT: [&str; 5] = ["Compress Left", "Scale Vertically", "Move Vertically", "Compress Right", "Scale Around Relative Center"];

fn write_three_hit_map(scratch: &Scratch, vols: [i32; 3]) -> PathBuf {
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).expect("create temp mapset dir");
    let map = mapset.join("dawsu! - SmartHandles (Tests) [Hard].osu");
    let osu = format!(
        "\
osu file format v14

[General]
AudioFilename: audio.mp3
Mode: 0

[Metadata]
Title:SmartHandles
Artist:dawsu!
Creator:Tests
Version:Hard

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,0:0:0:{}:
256,192,1500,1,0,0:0:0:{}:
256,192,2000,1,0,0:0:0:{}:
",
        vols[0], vols[1], vols[2]
    );
    fs::write(&map, osu).expect("write test .osu");
    map
}

fn moment_volumes(native: &crate::Native) -> Vec<i32> {
    native.app.document().unwrap().composer.hitsounds().moments().iter().map(|m| m.reference_volume()).collect()
}

fn time_left(native: &crate::Native) -> f32 {
    native.view.header_rects.first().map(|(_, r)| r.right()).expect("timeline must paint lane headers")
}

fn volume_lane_mid_y(harness: &Harness<'_, crate::Native>) -> f32 {
    // Bottom layout: 32 px status bar + 45 px overview strip + 160 px volume lane.
    harness.ctx.content_rect().bottom() - 32.0 - 45.0 - 80.0
}

fn set_mods(harness: &mut Harness<'_, crate::Native>, mods: egui::Modifiers) {
    harness.input_mut().events.push(egui::Event::ModifiersChanged(mods));
}

fn drag_with_mods(harness: &mut Harness<'_, crate::Native>, from: egui::Pos2, to: egui::Pos2, mods: egui::Modifiers) {
    set_mods(harness, mods);
    harness.input_mut().events.push(egui::Event::PointerMoved(from));
    harness.step();
    set_mods(harness, mods);
    harness.input_mut().events.push(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: mods });
    harness.step();
    set_mods(harness, mods);
    harness.input_mut().events.push(egui::Event::PointerMoved(to));
    harness.step();
    set_mods(harness, mods);
    harness.input_mut().events.push(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: mods });
    harness.step();
    set_mods(harness, egui::Modifiers::NONE);
    harness.run_steps(2);
}

fn drag_handle_by_label(harness: &mut Harness<'_, crate::Native>, label: &str, dy: f32, mods: egui::Modifiers) {
    set_mods(harness, mods);
    harness.step();
    let handle_rect = harness.get_by_role_and_label(egui::accesskit::Role::Button, label).rect();
    let start = handle_rect.center();
    let end = egui::pos2(start.x, start.y + dy);
    drag_with_mods(harness, start, end, mods);
}

#[test]
fn volume_lane_marquee_all_eight_modes_undo_escape_and_alt_swap() {
    let scratch = Scratch::new("kittest-vol-8-modes");
    let map = write_three_hit_map(&scratch, [40, 60, 80]);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);

    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);
    assert_eq!(selection_count(harness.state()), 0);

    // 1. Marquee drag across empty Volume lane background selects all 3 bars and reveals 5 pills.
    let tl = time_left(harness.state());
    let x0 = tl + harness.state().view.x_of(850.0);
    let x1 = tl + harness.state().view.x_of(2150.0);
    let mid_y = volume_lane_mid_y(&harness);
    drag_with_mods(&mut harness, egui::pos2(x0, mid_y), egui::pos2(x1, mid_y), egui::Modifiers::NONE);
    assert_eq!(selection_count(harness.state()), 3, "Volume marquee drag must select all 3 bars");

    let viewport = harness.ctx.content_rect();
    for label in HANDLE_LABELS_BASE {
        let node = harness.get_by_role_and_label(egui::accesskit::Role::Button, label);
        assert_rect_in_viewport(node.rect(), viewport, label);
    }

    // Holding Alt live-swaps corner & BR AccessKit labels.
    set_mods(&mut harness, egui::Modifiers::ALT);
    harness.step();
    for label in HANDLE_LABELS_ALT {
        let node = harness.get_by_role_and_label(egui::accesskit::Role::Button, label);
        assert_rect_in_viewport(node.rect(), viewport, label);
    }
    set_mods(&mut harness, egui::Modifiers::NONE);
    harness.step();

    // 2. Test all 8 vertical Cubase transform modes via real handle drags + single Ctrl+Z undo.
    // Mode 1: Tilt Left (up -> left rises, right anchored at 80).
    drag_handle_by_label(&mut harness, "Tilt Left", -35.0, egui::Modifiers::NONE);
    let v = moment_volumes(harness.state());
    assert!(v[0] > 40 && v[2] == 80, "Tilt Left up: {v:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);
    assert!(!harness.state().app.is_dirty());

    // Mode 2: Alt + Compress Left (down -> left pulled toward mean 60, right anchored at 80).
    drag_handle_by_label(&mut harness, "Compress Left", 60.0, egui::Modifiers::ALT);
    let v = moment_volumes(harness.state());
    assert!(v[0] > 40 && v[0] <= 60 && v[2] == 80, "Compress Left down: {v:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);

    // Mode 3: Scale Vertically (up -> all rise proportionally).
    drag_handle_by_label(&mut harness, "Scale Vertically", -35.0, egui::Modifiers::NONE);
    let v = moment_volumes(harness.state());
    assert!(v[0] > 40 && v[1] > 60 && v[2] > 80, "Scale Vertically up: {v:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);

    // Mode 4: Move Vertically (up past lane top — C1 unclamped -> uniform shift).
    drag_handle_by_label(&mut harness, "Move Vertically", -25.0, egui::Modifiers::NONE);
    let v = moment_volumes(harness.state());
    let delta = v[0] - 40;
    assert!(delta > 5 && v[1] - 60 == delta && v[2] - 80 == delta, "Move Vertically: {v:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);

    // Mode 5: Alt + Compress Right (down -> right pulled toward mean 60, left anchored at 40).
    drag_handle_by_label(&mut harness, "Compress Right", 60.0, egui::Modifiers::ALT);
    let v = moment_volumes(harness.state());
    assert!(v[0] == 40 && v[2] < 80 && v[2] >= 60, "Compress Right down: {v:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);

    // Mode 6: Tilt Right (down -> right drops, left anchored at 40).
    drag_handle_by_label(&mut harness, "Tilt Right", 35.0, egui::Modifiers::NONE);
    let v = moment_volumes(harness.state());
    assert!(v[0] == 40 && v[2] < 80, "Tilt Right down: {v:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);

    // Mode 8: Scale Around Absolute Center (52.5%) — drag down collapses toward 52%.
    drag_handle_by_label(&mut harness, "Scale Around Absolute Center", 80.0, egui::Modifiers::NONE);
    let v = moment_volumes(harness.state());
    assert!(v[0] > 40 && v[1] < 60 && v[2] < 80, "Scale Abs Center down: {v:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);

    // Mode 9: Alt + Scale Around Relative Center (mean = 60%) — drag down collapses toward 60%.
    drag_handle_by_label(&mut harness, "Scale Around Relative Center", 80.0, egui::Modifiers::ALT);
    let v = moment_volumes(harness.state());
    assert!(v[0] > 40 && v[1] == 60 && v[2] < 80, "Scale Rel Center down: {v:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);

    // 3. Escape mid-drag cancels cleanly without deselecting or dirtying the map (C2).
    let tl_pos = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Tilt Left").rect().center();
    harness.input_mut().events.push(egui::Event::PointerMoved(tl_pos));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: tl_pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(tl_pos.x, tl_pos.y - 45.0)));
    harness.step();
    assert_ne!(moment_volumes(harness.state()), vec![40, 60, 80], "live preview must update");

    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: egui::pos2(tl_pos.x, tl_pos.y - 45.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80], "Esc restores originals");
    assert!(!harness.state().app.is_dirty(), "Esc cancel must leave map clean");
    assert_eq!(selection_count(harness.state()), 3, "Esc cancel must preserve selection");

    // 4. Mid-drag Alt toggle (start Tilt Left without Alt, hold Alt mid-drag -> Compress Left).
    let tl_mid = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Tilt Left").rect().center();
    harness.input_mut().events.push(egui::Event::PointerMoved(tl_mid));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: tl_mid,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    // Hold Alt mid-drag and drag down 60 px -> Compress Left pulls left bar (40) UP toward mean (60),
    // opposite of Tilt Left dragging down (which would push 40 DOWN)!
    set_mods(&mut harness, egui::Modifiers::ALT);
    harness.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(tl_mid.x, tl_mid.y + 60.0)));
    harness.step();
    set_mods(&mut harness, egui::Modifiers::ALT);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: egui::pos2(tl_mid.x, tl_mid.y + 60.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::ALT,
    });
    harness.step();
    set_mods(&mut harness, egui::Modifiers::NONE);
    harness.run_steps(2);
    let swapped = moment_volumes(harness.state());
    assert!(swapped[0] > 40 && swapped[2] == 80, "Mid-drag Alt toggle must live-switch Tilt Left -> Compress Left: {swapped:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);
    assert!(!harness.state().app.is_dirty());

    // 5. Upper box border strip drag performs MoveVertically (Cubase #4 fidelity).
    let tl_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Tilt Left").rect();
    let scl_r = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Scale Vertically").rect();
    let border_pt = egui::pos2(0.5 * (tl_r.right() + scl_r.left()), tl_r.top() + 2.0);
    drag_with_mods(&mut harness, border_pt, egui::pos2(border_pt.x, border_pt.y - 25.0), egui::Modifiers::NONE);
    let v_border = moment_volumes(harness.state());
    let bdelta = v_border[0] - 40;
    assert!(bdelta > 5 && v_border[1] - 60 == bdelta && v_border[2] - 80 == bdelta, "Upper border strip drag must Move Vertically uniformly: {v_border:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![40, 60, 80]);
    assert!(!harness.state().app.is_dirty());

    // 6. No-op click on a handle pill does not dirty the map.
    drag_handle_by_label(&mut harness, "Move Vertically", 0.0, egui::Modifiers::NONE);
    assert!(!harness.state().app.is_dirty(), "No-op handle click must not dirty the map");
    assert!(harness.state().app.error().is_none());
}

/// Build 3 finding 9: Space with a button focused during an open Volume-lane stroke does not play
/// and does not press the button.
#[test]
fn space_during_a_volume_stroke_does_not_play() {
    let scratch = Scratch::new("kittest-vol-space-stroke");
    let map = write_three_hit_map(&scratch, [40, 60, 80]);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.state_mut().app.set_simulated_playing_for_tests(Some(false));
    let tl = time_left(harness.state());
    let from = egui::pos2(tl + harness.state().view.x_of(850.0), volume_lane_mid_y(&harness));
    let to = egui::pos2(tl + harness.state().view.x_of(2150.0), volume_lane_mid_y(&harness));
    // Press and move, but do not release: the marquee stroke stays open.
    harness.input_mut().events.push(egui::Event::PointerMoved(from));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(to));
    harness.step();
    harness.get_by_label("Compact toolbar").focus();
    harness.step();
    assert!(harness.state().view.vol_handles.is_active(), "the Volume stroke is open");
    assert!(harness.ctx.memory(|m| m.focused().is_some()), "a button has the focus");
    let compact = harness.state().app.preferences().compact_toolbar;
    harness.key_press(egui::Key::Space);
    harness.step();
    assert!(!harness.state().app.is_playing(), "Space does not play during a stroke");
    assert_eq!(harness.state().app.preferences().compact_toolbar, compact, "Space does not press the focused button");
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
}

#[test]
fn narrow_selection_renders_option_x_rail_and_cramped_viewport_stays_in_bounds() {
    let scratch = Scratch::new("kittest-vol-narrow-cramped");
    let map = write_three_hit_map(&scratch, [50, 65, 80]);
    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, map);

    // Zoom out so the 1000 ms span fits inside ~40 px (< 116 px Option X narrow threshold).
    harness.state_mut().view.ms_per_px = 25.0;
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(3);
    assert_eq!(selection_count(harness.state()), 3);

    let viewport = harness.ctx.content_rect();
    let mut rects = Vec::new();
    for label in HANDLE_LABELS_BASE {
        let rect = harness.get_by_role_and_label(egui::accesskit::Role::Button, label).rect();
        assert_rect_in_viewport(rect, viewport, &format!("narrow 1024x640 {label}"));
        rects.push((label, rect));
    }
    // Option X places all 5 pills on one horizontal rail with non-overlapping visual centers.
    let y0 = rects[0].1.center().y;
    for (label, r) in &rects {
        assert!((r.center().y - y0).abs() < 1.5, "Option X rail pills must align on top rail: {label} at {:?}", r.center());
    }
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            assert!((rects[i].1.center().x - rects[j].1.center().x).abs() >= 20.0, "Option X pills {:?} and {:?} must not overlap", rects[i].0, rects[j].0);
        }
    }
    // Insert Vol preset button must stay fully visible and clickable at 1024x640.
    let preset_btn = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Insert volume presets");
    assert_rect_in_viewport(preset_btn.rect(), viewport, "1024x640 Insert Vol presets");
    preset_btn.click();
    harness.run_steps(2);
    harness.get_by_label("70% Mid").click();
    harness.run_steps(2);
    assert_eq!(harness.state().scene.as_ref().unwrap().insert_volume, 70);
    assert!(harness.state().app.error().is_none());
}

#[test]
fn keysounds_velocity_marquee_handle_drag_and_undo() {
    let scratch = Scratch::new("kittest-ks-vel-handles");
    let map = write_three_hit_map(&scratch, [60, 60, 60]);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);

    // Switch to Keysounds mode via the real mode bar pill.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode);

    // Seed one track with 3 notes at 1000, 1500, 2000 ms (velocities 40, 80, 120).
    let tid = {
        let s = harness.state_mut();
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "add_track", "name": "Lead" }));
        let tid = s.roll.summary.as_ref().unwrap().tracks[0].id;
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "select_track", "trackId": tid }));
        for (t, vel) in [(1000.0, 40), (1500.0, 80), (2000.0, 120)] {
            s.roll.send(
                &mut s.app,
                serde_json::json!({
                    "kind": "add_note", "trackId": tid,
                    "startMs": t, "endMs": t + 200.0, "pitch": 60, "velocity": vel
                }),
            );
        }
        tid
    };
    let _ = tid;
    harness.run_steps(3);

    // Marquee drag in Keysounds Velocity lane selects all 3 notes and reveals the 5 handles.
    let tl = harness.state().zones.left_inspector.map_or(harness.ctx.content_rect().left(), |r| r.right())
        + crate::timeline::header_width(harness.ctx.content_rect().width());
    let x0 = tl + harness.state().view.x_of(850.0);
    let x1 = tl + harness.state().view.x_of(2150.0);
    let mid_y = volume_lane_mid_y(&harness);
    drag_with_mods(&mut harness, egui::pos2(x0, mid_y), egui::pos2(x1, mid_y), egui::Modifiers::NONE);
    assert_eq!(harness.state().roll.selected_notes.len(), 3, "Velocity marquee drag must select all 3 keysound notes");

    let vels = |n: &crate::Native| -> Vec<u8> { n.roll.summary.as_ref().unwrap().active().unwrap().notes.iter().map(|note| note.velocity).collect() };
    assert_eq!(vels(harness.state()), vec![40, 80, 120]);

    // Drag Tilt Left handle down -> lowers left note velocity, anchors right note at 120.
    drag_handle_by_label(&mut harness, "Tilt Left", 30.0, egui::Modifiers::NONE);
    let after = vels(harness.state());
    assert!(after[0] < 40 && after[2] == 120, "Keysounds Tilt Left down: {after:?}");

    // Single Ctrl+Z reverts all notes atomically.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    assert_eq!(vels(harness.state()), vec![40, 80, 120], "single Ctrl+Z undoes batch set_velocities");

    // Escape mid-drag in Keysounds Velocity lane cancels without clearing multi-selection (C2).
    let mv_pos = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Move Vertically").rect().center();
    harness.input_mut().events.push(egui::Event::PointerMoved(mv_pos));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: mv_pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(mv_pos.x, mv_pos.y - 30.0)));
    harness.step();
    assert!(harness.state().roll.vel_handles.is_dragging());
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: egui::pos2(mv_pos.x, mv_pos.y - 30.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    assert!(!harness.state().roll.vel_handles.is_active());
    assert_eq!(harness.state().roll.selected_notes.len(), 3, "Esc cancels drag without deselecting");
    assert_eq!(vels(harness.state()), vec![40, 80, 120]);

    // Ctrl+click toggles selection in the velocity lane and updates handle visibility on the same frame.
    // Click near the top of bar 2 (inside the TopRight pill hit zone) to verify Ctrl+click neither
    // triggers a phantom handle drag on reveal nor gets swallowed when deselecting under a live pill.
    let bar0 = egui::pos2(tl + harness.state().view.x_of(1000.0), mid_y);
    let bar2_top = egui::pos2(tl + harness.state().view.x_of(2000.0), mid_y - 65.0);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(harness.state().roll.selected_notes.is_empty());
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Tilt Left").is_none());
    // Ctrl+click bar 0 (1 selected -> still hidden), then Ctrl+click bar 2 near its top (2 selected -> immediate reveal, no drag!).
    drag_with_mods(&mut harness, bar0, bar0, CTRL);
    assert_eq!(harness.state().roll.selected_notes.len(), 1);
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Tilt Left").is_none());
    set_mods(&mut harness, CTRL);
    harness.input_mut().events.push(egui::Event::PointerMoved(bar2_top));
    harness.step();
    set_mods(&mut harness, CTRL);
    harness.input_mut().events.push(egui::Event::PointerButton { pos: bar2_top, button: egui::PointerButton::Primary, pressed: true, modifiers: CTRL });
    harness.step();
    assert_eq!(harness.state().roll.selected_notes.len(), 2);
    assert!(
        harness.query_by_role_and_label(egui::accesskit::Role::Button, "Tilt Left").is_some(),
        "Ctrl+clicking 2nd bar must reveal smart handles on the same frame"
    );
    assert!(!harness.state().roll.vel_handles.is_dragging(), "Ctrl+clicking 2nd bar in a handle hit zone must not start a phantom transform drag");
    // Slight pointer drift before button release must not mutate any velocity.
    let drifted = egui::pos2(bar2_top.x, bar2_top.y + 18.0);
    set_mods(&mut harness, CTRL);
    harness.input_mut().events.push(egui::Event::PointerMoved(drifted));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton { pos: drifted, button: egui::PointerButton::Primary, pressed: false, modifiers: CTRL });
    set_mods(&mut harness, egui::Modifiers::NONE);
    harness.run_steps(2);
    assert_eq!(vels(harness.state()), vec![40, 80, 120]);

    // Ctrl+clicking bar 2 again directly underneath the live TopRight pill must deselect it without dragging.
    drag_with_mods(&mut harness, bar2_top, bar2_top, CTRL);
    assert_eq!(harness.state().roll.selected_notes.len(), 1, "Ctrl+clicking a bar under a live smart-handle pill must toggle it off");
    assert!(!harness.state().roll.vel_handles.is_dragging());
    assert_eq!(vels(harness.state()), vec![40, 80, 120]);

    assert!(harness.state().app.error().is_none());
}

#[test]
fn cubase_drum_editor_insert_vol_presets_and_select_double_click_drag() {
    let scratch = Scratch::new("kittest-drum-ops");
    let map = write_three_hit_map(&scratch, [80, 80, 80]);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);

    // 1. Pick "35% Ghost" from toolbar Insert Vol preset dropdown.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Insert volume presets").click();
    harness.run_steps(2);
    harness.get_by_label("35% Ghost").click();
    harness.run_steps(2);
    assert_eq!(harness.state().scene.as_ref().unwrap().insert_volume, 35, "Toolbar Insert Vol preset must sync scene.insert_volume");

    // Switch Snap from Objects to Grid via the real toolbar pill so empty grid slots accept hits.
    // The toolbar scrolls sideways; at 1600 px the Focus | Studio toggle leaves Snap past its edge.
    if let Some(btn) = harness.query_by_label("Objects") {
        btn.scroll_to_me();
        harness.run_steps(3);
    }
    if let Some(btn) = harness.query_by_label("Objects") {
        btn.click();
        harness.run_steps(2);
    }
    assert_eq!(harness.state().scene.as_ref().unwrap().snap_mode, "grid");

    // 2. A quick second press followed by a drag selects, even inside the double-click window.
    let (lane_y, tl) = {
        let s = harness.state();
        let (_, r) = s.view.header_rects[0];
        (r.center().y, r.right())
    };
    let hits_before = total_hits(harness.state());
    let start_pos = egui::pos2(tl + harness.state().view.x_of(2500.0), lane_y);
    let end_pos = egui::pos2(tl + harness.state().view.x_of(2750.0), lane_y);

    let double_click_drag = |harness: &mut Harness<'_, crate::Native>, from: egui::Pos2, to: egui::Pos2| {
        harness.input_mut().events.push(egui::Event::PointerMoved(from));
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerMoved(to));
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(2);
    };

    double_click_drag(&mut harness, start_pos, end_pos);

    assert_eq!(total_hits(harness.state()), hits_before, "Select must not paint notes during a drag");
    double_click_drag(&mut harness, start_pos, start_pos);
    assert_eq!(total_hits(harness.state()), hits_before + 1, "A stationary double-click still inserts one hit");
    let new_vols = moment_volumes(harness.state());
    assert_eq!(*new_vols.last().unwrap(), 35, "Newly inserted hit must use toolbar Insert Vol (35%): {new_vols:?}");
    // Single Ctrl+Z reverts the insertion.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), hits_before);

    // 3. Select tool double-click-and-drag on an existing hit deletes & wipes crossed hits in 1 undo step.
    let wipe_from = egui::pos2(tl + harness.state().view.x_of(1000.0), lane_y);
    let wipe_to = egui::pos2(tl + harness.state().view.x_of(1500.0), lane_y);
    // Pause past 0.45 s isn't needed because start_pos and wipe_from are far apart (> 6 px).
    double_click_drag(&mut harness, wipe_from, wipe_to);
    assert_eq!(total_hits(harness.state()), hits_before - 2, "Select double-click-and-drag on existing hit must wipe both 1000 ms and 1500 ms hits");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), hits_before);
}

#[test]
fn cubase_drum_editor_draw_alt_lane_and_shift_time_via_ui() {
    let scratch = Scratch::new("kittest-drum-alt-shift");
    let (source, _target) = super::copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);

    if let Some(btn) = harness.query_by_label("Objects") {
        btn.click();
        harness.run_steps(2);
    }
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Draw").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.tool(), dawsu_editor::tools::ToolKind::Draw);

    let (row0_y, row1_y, row1_idx, tl) = {
        let s = harness.state();
        assert!(s.view.header_rects.len() >= 2, "multi-diff fixture has multiple lanes");
        let (_, r0) = s.view.header_rects[0];
        let (idx1, r1) = s.view.header_rects[1];
        (r0.center().y, r1.center().y, idx1, r0.right())
    };
    let row1_before = harness.state().lanes.rows[row1_idx].hits_ms.len();
    let x_start = tl + harness.state().view.x_of(3000.0);
    let x_shift = tl + harness.state().view.x_of(3250.0);

    // Press Draw on row 0 at 3000 ms -> hold Alt and drag to row 1 -> hold Shift and shift to 3250 ms.
    let p0 = egui::pos2(x_start, row0_y);
    let p_alt = egui::pos2(x_start, row1_y);
    let p_shift = egui::pos2(x_shift, row1_y);
    harness.input_mut().events.push(egui::Event::PointerMoved(p0));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: p0,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    set_mods(&mut harness, egui::Modifiers::ALT);
    harness.input_mut().events.push(egui::Event::PointerMoved(p_alt));
    harness.step();
    set_mods(&mut harness, egui::Modifiers::SHIFT);
    harness.input_mut().events.push(egui::Event::PointerMoved(p_shift));
    harness.step();
    set_mods(&mut harness, egui::Modifiers::NONE);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: p_shift,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);

    let row1_hits = &harness.state().lanes.rows[row1_idx].hits_ms;
    assert_eq!(row1_hits.len(), row1_before + 1, "Alt lane move + Shift time shift must place the single hit onto row 1");
    assert!(row1_hits.iter().any(|&t| (t - 3250.0).abs() < 2.0), "Shifted hit must land at snapped 3250 ms on row 1, got {row1_hits:?}");
    // Single Ctrl+Z undoes the entire insert + lane move + time shift cleanly.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(harness.state().lanes.rows[row1_idx].hits_ms.len(), row1_before);
    assert!(harness.state().app.error().is_none());
}

#[test]
fn smooth_volume_and_velocity_draw_with_draw_tool_and_alt() {
    let scratch = Scratch::new("kittest-smooth-vol-draw");
    let map = write_three_hit_map(&scratch, [80, 80, 80]);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);

    // 1. Hitsounds Volume lane with Draw tool: fast single-step sweep from empty space before bar 0
    //    to empty space past bar 2 smoothly interpolates ALL 3 bars (even when sweeping past top/bottom),
    //    never hijacks into marquee selection, and undoes atomically in one Ctrl+Z.
    harness.get_by_label("Draw").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.tool(), dawsu_editor::tools::ToolKind::Draw);

    let tl = time_left(harness.state());
    let mid_y = volume_lane_mid_y(&harness);
    let lane_top = mid_y - 80.0;
    let lane_bot = mid_y + 80.0;
    let x_before = tl + harness.state().view.x_of(850.0);
    let x_after = tl + harness.state().view.x_of(2150.0);
    // Single fast drag from low (near 20%) to high (near 90%) across all 3 hits (1000, 1500, 2000 ms).
    drag_with_mods(&mut harness, egui::pos2(x_before, lane_bot - 30.0), egui::pos2(x_after, lane_top + 15.0), egui::Modifiers::NONE);
    assert_eq!(selection_count(harness.state()), 0, "Draw tool sweep from empty space in Volume lane must paint, not marquee-select");
    let after_draw = moment_volumes(harness.state());
    assert!(
        after_draw[0] < 45 && after_draw[1] > after_draw[0] && after_draw[2] > after_draw[1] && after_draw[2] >= 75,
        "Draw tool fast sweep must smoothly interpolate every bar without skipping: {after_draw:?}"
    );
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![80, 80, 80], "Single Ctrl+Z must undo the entire Draw volume stroke atomically");

    // Dragging below the bottom of the Volume lane must clamp to 5% rather than jumping to 100%.
    drag_with_mods(&mut harness, egui::pos2(x_before, mid_y), egui::pos2(x_after, lane_bot + 30.0), egui::Modifiers::NONE);
    let clamped = moment_volumes(harness.state());
    assert!(clamped[2] <= 20, "Dragging below the bottom of the Volume lane must clamp downward toward 5%, not snap to 100%: {clamped:?}");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![80, 80, 80]);

    // 2. Select tool + Alt held: sweeping smoothly from empty space paints every bar in one undo step.
    harness.get_by_label("Select").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.tool(), dawsu_editor::tools::ToolKind::Select);
    drag_with_mods(&mut harness, egui::pos2(x_before, lane_top + 15.0), egui::pos2(x_after, lane_bot - 25.0), egui::Modifiers::ALT);
    let after_alt = moment_volumes(harness.state());
    assert!(
        after_alt[0] >= 70 && after_alt[1] < after_alt[0] && after_alt[2] < after_alt[1] && after_alt[2] <= 40,
        "Select + Alt fast sweep must smoothly interpolate every bar in Volume lane: {after_alt:?}"
    );
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), vec![80, 80, 80], "Single Ctrl+Z must undo the entire Alt volume paint stroke");

    // 2b. Ctrl+drag on a selected bar directly underneath a live TopRight pill runs Spread cleanly.
    // First give bars distinct volumes (40, 80, 100) via a Draw sweep, then marquee-select all 3.
    harness.get_by_label("Draw").click();
    harness.run_steps(2);
    drag_with_mods(&mut harness, egui::pos2(x_before, lane_bot - 50.0), egui::pos2(x_after, lane_top + 5.0), egui::Modifiers::NONE);
    let pre_spread = moment_volumes(harness.state());
    assert!(pre_spread[2] > pre_spread[0] + 20, "need distinct volumes before spread: {pre_spread:?}");
    harness.get_by_label("Select").click();
    harness.run_steps(2);
    drag_with_mods(&mut harness, egui::pos2(x_before, mid_y), egui::pos2(x_after, mid_y), egui::Modifiers::NONE);
    assert_eq!(selection_count(harness.state()), 3);
    let bar2_under_pill = egui::pos2(tl + harness.state().view.x_of(2000.0), lane_top + 15.0);
    drag_with_mods(&mut harness, bar2_under_pill, egui::pos2(bar2_under_pill.x, bar2_under_pill.y + 40.0), CTRL);
    let after_spread = moment_volumes(harness.state());
    assert_ne!(after_spread, pre_spread, "Ctrl+drag on a selected bar under a live handle pill must trigger volume spread, not be swallowed");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(moment_volumes(harness.state()), pre_spread);

    // 3. Keysounds Velocity lane with Draw tool and Select+Alt: smooth multi-bar paint in 1 undo step.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode);
    {
        let s = harness.state_mut();
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "add_track", "name": "Lead" }));
        let tid = s.roll.summary.as_ref().unwrap().tracks[0].id;
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "select_track", "trackId": tid }));
        for (ms, pitch, vel) in [(1000.0, 60, 80), (1500.0, 64, 80), (2000.0, 67, 80)] {
            s.roll.send(
                &mut s.app,
                serde_json::json!({
                    "kind": "add_note", "trackId": tid,
                    "startMs": ms, "endMs": ms + 250.0, "pitch": pitch, "velocity": vel,
                }),
            );
        }
    }
    harness.run_steps(3);
    let ks_tl = harness.state().zones.left_inspector.map_or(harness.ctx.content_rect().left(), |r| r.right())
        + crate::timeline::header_width(harness.ctx.content_rect().width());
    let ks_x0 = ks_tl + harness.state().view.x_of(850.0);
    let ks_x1 = ks_tl + harness.state().view.x_of(2150.0);
    let vels = |n: &crate::Native| -> Vec<u8> { n.roll.summary.as_ref().unwrap().active().unwrap().notes.iter().map(|note| note.velocity).collect() };
    assert_eq!(vels(harness.state()), vec![80, 80, 80]);

    harness.get_by_label("Draw").click();
    harness.run_steps(2);
    drag_with_mods(&mut harness, egui::pos2(ks_x0, lane_bot - 25.0), egui::pos2(ks_x1, lane_top + 15.0), egui::Modifiers::NONE);
    let ks_draw = vels(harness.state());
    assert!(
        ks_draw[0] < 50 && ks_draw[1] > ks_draw[0] && ks_draw[2] > ks_draw[1] && ks_draw[2] >= 95,
        "Keysounds Draw tool fast sweep must smoothly paint every velocity bar: {ks_draw:?}"
    );
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    assert_eq!(vels(harness.state()), vec![80, 80, 80], "Single Ctrl+Z undoes Keysounds velocity paint");

    // Keysounds Draw vertical scrub clicking right edge of bar 0 (x + 4.5 px) stays anchored smoothly.
    let bar0_right_edge = ks_tl + harness.state().view.x_of(1000.0) + 4.5;
    drag_with_mods(&mut harness, egui::pos2(bar0_right_edge, mid_y), egui::pos2(bar0_right_edge, lane_top + 12.0), egui::Modifiers::NONE);
    let ks_scrub = vels(harness.state());
    assert!(
        ks_scrub[0] >= 105 && ks_scrub[1] == 80 && ks_scrub[2] == 80,
        "Keysounds Draw vertical scrub on right edge of bar must stay anchored, not freeze: {ks_scrub:?}"
    );
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    assert_eq!(vels(harness.state()), vec![80, 80, 80]);

    // Keysounds Select tool + Alt held: smooth multi-bar velocity paint in 1 undo step.
    harness.get_by_label("Select").click();
    harness.run_steps(2);
    drag_with_mods(&mut harness, egui::pos2(ks_x0, lane_top + 15.0), egui::pos2(ks_x1, lane_bot - 25.0), egui::Modifiers::ALT);
    let ks_alt = vels(harness.state());
    assert!(
        ks_alt[0] >= 90 && ks_alt[1] < ks_alt[0] && ks_alt[2] < ks_alt[1] && ks_alt[2] <= 50,
        "Keysounds Select + Alt fast sweep must smoothly paint every velocity bar: {ks_alt:?}"
    );
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    assert_eq!(vels(harness.state()), vec![80, 80, 80], "Single Ctrl+Z undoes Keysounds Alt velocity paint");
    assert!(harness.state().app.error().is_none());
}

#[test]
fn t12_tiny_editor_with_cycle_and_volume_selection() {
    let scratch = Scratch::new("kittest-tiny-cycle-volume");
    let map = write_three_hit_map(&scratch, [40, 60, 80]);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, map);
    let at = |ms| egui::pos2(time_left(h.state()) + h.state().view.x_of(ms), volume_lane_mid_y(&h));
    let (a, b) = (at(850.0), at(2150.0));
    drag_with_mods(&mut h, a, b, egui::Modifiers::NONE);
    h.state_mut().app.set_locators(500., 2500., true);
    let normal = h.ctx.content_rect().size();
    for line in [false, true] {
        if line {
            h.get_by_role_and_label(egui::accesskit::Role::Tab, "Line").click();
            h.run_steps(3);
        }
        assert_eq!(h.state().app.preferences().volume_lane_line_mode, line);
        assert_eq!(selection_count(h.state()), 3);
        assert!(h.state().app.cycle_enabled());
        for size in [[100., 200.], [180., 300.], [400., 90.]] {
            h.set_size(size.into());
            h.run_steps(3);
            assert_eq!(h.ctx.content_rect().size(), egui::Vec2::from(size));
        }
        h.set_size(normal);
        h.run_steps(2);
    }
}
