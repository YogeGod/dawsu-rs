use super::{build_harness, copy_synthetic_multi_diff, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, MouseWheelUnit};

#[test]
fn issue_205_follow_ignores_playback_until_enabled_but_reveals_seeks() {
    let scratch = Scratch::new("issue-205-follow");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let native = harness.state_mut();
    let width = 1000.0;
    native.app.update_preferences(|prefs| prefs.follow = false);
    native.view.start_ms = 0.0;
    native.update_playhead_view(890.0, true, width);
    native.update_playhead_view(910.0, true, width);
    assert_eq!(native.view.start_ms, 0.0, "playback crossed the paging threshold");
    native.update_playhead_view(1050.0, true, width);
    assert_eq!(native.view.start_ms, 0.0, "playback left the viewport");

    native.app.update_preferences(|prefs| prefs.follow = true);
    native.update_playhead_view(1070.0, true, width);
    assert_eq!(native.view.start_ms, 970.0);

    native.app.update_preferences(|prefs| prefs.follow = false);
    native.app.add_bookmark_at(500.0, None).unwrap();
    native.app.jump_to_bookmark(500.0);
    native.update_playhead_view(native.app.position_ms(), true, width);
    assert_eq!(native.view.start_ms, 400.0, "an explicit seek during playback reveals its time");
}

#[test]
fn issue_205_horizontal_pan_uses_viewport_for_notches_and_pixels_for_touchpads() {
    let scratch = Scratch::new("issue-205-pan");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);
    let lane = harness.state().view.header_rects[0].1;
    let pointer = egui::pos2(lane.right() + 120.0, lane.center().y);
    harness.input_mut().events.push(Event::PointerMoved(pointer));
    harness.run_steps(2);

    for preset in ["DAW", "osu!"] {
        harness.state_mut().app.update_preferences(|prefs| prefs.key_preset = preset.to_owned());
        let scale = harness.state().view.ms_per_px;
        let geometry = &harness.state().view.drop_geom;
        let width = geometry.outer.right() - geometry.time_left;
        for (unit, delta, expected) in [(MouseWheelUnit::Line, 1.0, f64::from(width) / 8.0), (MouseWheelUnit::Point, -3.0, -3.0)] {
            let before = harness.state().view.start_ms;
            harness.input_mut().events.push(Event::MouseWheel {
                unit,
                delta: egui::vec2(delta, 0.0),
                modifiers: Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            });
            harness.step();
            let distance = (before - harness.state().view.start_ms) / scale;
            assert!((distance - expected).abs() <= 1.0, "{preset} {unit:?}: expected {expected}px, got {distance}px");
        }
    }
}
