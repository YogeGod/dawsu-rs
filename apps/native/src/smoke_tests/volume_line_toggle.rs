//! Headless `egui_kittest` tests for the bottom Volume controller lane `Per-note | Line` toggle.

use super::{CTRL, build_harness, open_copied_map};
use dawsu_application::{CurveKind, VolumeEnvelope, VolumePoint};
use dawsu_hitsounding::MomentId;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::fs;
use std::path::PathBuf;

fn three_hit_map(scratch: &Scratch) -> PathBuf {
    let dir = scratch.path("mapset");
    fs::create_dir_all(&dir).unwrap();
    let map = dir.join("Artist - Song (Tests) [Hard].osu");
    let osu = "\
osu file format v14\r\n\
[General]\r\nAudioFilename: audio.mp3\r\nMode: 0\r\n\
[Metadata]\r\nArtist:Artist\r\nTitle:Song\r\nCreator:Tests\r\nVersion:Hard\r\n\
[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\
[TimingPoints]\r\n0,500,4,1,1,80,1,0\r\n\
[HitObjects]\r\n\
256,192,1000,1,0,0:0:0:0:\r\n\
256,192,2000,1,0,0:0:0:0:\r\n\
256,192,3000,1,0,0:0:0:0:\r\n";
    fs::write(&map, osu.as_bytes()).unwrap();
    map
}

#[test]
fn volume_controller_lane_toggles_between_per_note_and_line_and_edits_uniformly() {
    let scratch = Scratch::new("kittest-volume-line-toggle");
    let map = three_hit_map(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);

    assert!(!harness.state().app.preferences().volume_lane_line_mode, "starts in Per-note mode");
    let per_note_tab = harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Per-note");
    assert_eq!(per_note_tab.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True));
    let line_tab = harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Line");
    assert_eq!(line_tab.accesskit_node().toggled(), Some(egui::accesskit::Toggled::False));

    // Switch to Line mode via the real segmented tab.
    line_tab.click();
    harness.run_steps(3);
    assert!(harness.state().app.preferences().volume_lane_line_mode);
    assert_eq!(harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Line").accesskit_node().toggled(), Some(egui::accesskit::Toggled::True));
    assert_eq!(harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Per-note").accesskit_node().toggled(), Some(egui::accesskit::Toggled::False));
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Canvas, "Volume line editor").is_some());

    // Drag/click or apply an envelope inside the Line editor updates all hits uniformly and undoes in 1 step.
    let env = VolumeEnvelope::new(vec![
        VolumePoint { time_ms: 1000, volume: 30, curve: CurveKind::Linear },
        VolumePoint { time_ms: 3000, volume: 90, curve: CurveKind::Step },
    ]);
    assert!(harness.state_mut().app.apply_editor_volume_line(env, "Volume line"));
    harness.run_steps(2);
    {
        let hits = harness.state().app.document().unwrap().composer.hitsounds();
        assert_eq!(hits.moment(MomentId(0)).volume(), 30);
        assert_eq!(hits.moment(MomentId(1)).volume(), 60);
        assert_eq!(hits.moment(MomentId(2)).volume(), 90);
    }

    // Undo via real Ctrl+Z restores all 80% volumes cleanly.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    {
        let hits = harness.state().app.document().unwrap().composer.hitsounds();
        assert_eq!(hits.moment(MomentId(0)).volume(), 80);
        assert_eq!(hits.moment(MomentId(1)).volume(), 80);
        assert_eq!(hits.moment(MomentId(2)).volume(), 80);
    }

    // Clicking inside the Line canvas adds a Step point by default, and Ctrl+Z / Ctrl+Y undo and redo it.
    let before_points = harness.state().app.editor_volume_line().points;
    let canvas_rect = harness.get_by_role_and_label(egui::accesskit::Role::Canvas, "Volume line editor").rect();
    let click_at = egui::pos2(canvas_rect.left() + canvas_rect.width() * 0.45, canvas_rect.top() + canvas_rect.height() * 0.65);
    harness.input_mut().events.push(egui::Event::PointerMoved(click_at));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: click_at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: click_at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(3);
    let after_click = harness.state().app.editor_volume_line().points;
    assert_eq!(after_click.len(), before_points.len() + 1, "clicking empty space in Line mode adds a point");
    let added = after_click.iter().find(|pt| !before_points.contains(pt)).expect("newly added point");
    assert_eq!(added.curve, CurveKind::Step, "newly added volume line points default to Step");

    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    assert_eq!(harness.state().app.editor_volume_line().points, before_points, "Ctrl+Z removes the added volume point");

    harness.key_press_modifiers(CTRL, egui::Key::Y);
    harness.run_steps(3);
    assert_eq!(harness.state().app.editor_volume_line().points, after_click, "Ctrl+Y restores the added volume point");

    // Toggle back to Per-note mode via the real segmented tab.
    harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Per-note").click();
    harness.run_steps(3);
    assert!(!harness.state().app.preferences().volume_lane_line_mode);
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Canvas, "Volume line editor").is_none());
}

/// The map in Line mode, with the place of 1500 ms and 50 % in the volume line: an empty spot.
fn open_line(scratch: &Scratch) -> (egui_kittest::Harness<'static, crate::Native>, egui::Pos2) {
    let map = three_hit_map(scratch);
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, map);
    harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Line").click();
    harness.run_steps(3);
    let lane = harness.get_by_role_and_label(egui::accesskit::Role::Canvas, "Volume line editor").rect();
    let view = &harness.state().view;
    let at = egui::pos2(view.header_rects[0].1.right() + view.x_of(1500.0), lane.bottom() - 1.0 - 0.5 * (lane.height() - 3.0));
    assert!(lane.contains(at), "{at:?} is in {lane:?}");
    (harness, at)
}

fn press(harness: &mut egui_kittest::Harness<'_, crate::Native>, pos: egui::Pos2, button: egui::PointerButton, pressed: bool) {
    harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    harness.input_mut().events.push(egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE });
    harness.step();
}

/// A double click some time after the last click: egui counts three clicks when that one was anywhere on the screen just before.
fn double_click(harness: &mut egui_kittest::Harness<'_, crate::Native>, pos: egui::Pos2) {
    harness.run_steps(30);
    for pressed in [true, false, true, false] {
        press(harness, pos, egui::PointerButton::Primary, pressed);
    }
    harness.run_steps(2);
}

#[test]
fn a_right_drag_leaves_the_point_of_the_volume_line() {
    let scratch = Scratch::new("kittest-volume-line-right-drag");
    let (mut harness, at) = open_line(&scratch);
    press(&mut harness, at, egui::PointerButton::Primary, true);
    press(&mut harness, at, egui::PointerButton::Primary, false);
    harness.run_steps(2);
    let points = harness.state().app.editor_volume_line().points;
    assert!(points.iter().any(|p| p.time_ms == 1500), "the click adds a point: {points:?}");

    press(&mut harness, at, egui::PointerButton::Secondary, true);
    let to = at + egui::vec2(60.0, -20.0);
    for pos in [at + egui::vec2(30.0, -10.0), to] {
        harness.input_mut().events.push(egui::Event::PointerMoved(pos));
        harness.step();
    }
    press(&mut harness, to, egui::PointerButton::Secondary, false);
    harness.run_steps(2);
    assert_eq!(harness.state().app.editor_volume_line().points, points, "a right-drag moves nothing");
}

#[test]
fn a_double_click_on_an_empty_spot_adds_one_step_point() {
    let scratch = Scratch::new("kittest-volume-line-double-click");
    let (mut harness, at) = open_line(&scratch);
    let before = harness.state().app.editor_volume_line().points.len();
    let point = |harness: &egui_kittest::Harness<'_, crate::Native>| harness.state().app.editor_volume_line().points.into_iter().find(|p| p.time_ms == 1500);

    double_click(&mut harness, at);
    assert_eq!(harness.state().app.editor_volume_line().points.len(), before + 1, "one new point");
    assert_eq!(point(&harness).map(|p| p.curve), Some(CurveKind::Step), "the new point is a Step");

    double_click(&mut harness, at);
    assert_eq!(point(&harness).map(|p| p.curve), Some(CurveKind::Linear), "two more clicks make it a Ramp");
}
