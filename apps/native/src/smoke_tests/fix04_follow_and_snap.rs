//! Headless `egui_kittest` verification for `FIX-04`:
//! - Playhead snapping on lower-ruler clicks & drags (across mid-map tempo changes) unless `Ctrl`/`Cmd` is held.
//! - 3-state `FollowMode` FSM (`Off | Active(PageScroll | StationaryCursor) | Suspended`), amber indicator,
//!   `Off` never writing `scroll_ms` during playback/scrubbing/reload, and idle repaint gating.

use super::{CTRL, DEFAULT_SIZE, build_harness, open_copied_map};
use dawsu_editor::tempo::SnapMode;
use dawsu_editor::{FollowMode, FollowStyle};
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

pub(super) fn write_tempo_shift_map(scratch: &Scratch, first_hit_ms: u32) -> PathBuf {
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).expect("create temp mapset dir");
    let map = mapset.join("dawsu! - Fix04 (Tests) [Insane].osu");
    let h2 = first_hit_ms + 1160;
    let h3 = first_hit_ms + 3400;
    let osu = format!(
        "\
osu file format v14

[General]
AudioFilename: audio.mp3
AudioLeadIn: 0
PreviewTime: -1
SampleSet: Soft
Mode: 0

[Metadata]
Title:Fix04
Artist:dawsu!
Creator:Tests
Version:Insane

[Editor]
Bookmarks: 500, 4200

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:8
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,500,4,2,0,70,1,0
2000,300,4,2,0,80,1,0

[HitObjects]
256,192,{first_hit_ms},1,8,2:2:0:70:
256,192,{h2},1,2,2:2:0:75:
256,192,{h3},1,4,2:2:0:80:
256,192,9000,1,8,2:2:0:85:
"
    );
    fs::write(&map, osu).expect("write fix04 .osu");
    map
}

fn timeline_x_for_ms(native: &crate::Native, ms: f64) -> f32 {
    native.view.drop_geom.time_left + native.view.x_of(ms)
}

#[test]
fn ruler_menu_uses_clicked_time_and_leaves_playhead_alone_until_seek() {
    let scratch = Scratch::new("ruler-menu");
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, write_tempo_shift_map(&scratch, 1000));
    h.state_mut().app.set_snap_options(true, 1, 4, SnapMode::Grid);
    for (time, label) in [(1148., "Set left locator"), (1800., "Set right locator"), (1800., "Enable loop"), (1560., "Seek here")] {
        let pos = Pos2::new(timeline_x_for_ms(h.state(), time), h.state().view.drop_geom.timeline.top() + 30.);
        h.input_mut().events.push(Event::PointerMoved(pos));
        for pressed in [true, false] {
            h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
            h.step();
        }
        h.run_steps(2);
        assert!(h.state().tool_picker.is_none());
        assert_eq!(h.state().app.position_ms(), 0.);
        h.get_by_label(label).click();
        h.run_steps(3);
    }
    assert_eq!(h.state().app.locator_left(), 1125.);
    assert_eq!(h.state().app.locator_right(), 1750.);
    assert!(h.state().app.cycle_enabled());
    assert_eq!(h.state().app.position_ms(), 1500.);
}

#[test]
fn ruler_click_and_drag_snap_unless_ctrl_held() {
    let scratch = Scratch::new("fix04-ruler-snap");
    let map = write_tempo_shift_map(&scratch, 1000);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.run_steps(2);

    {
        let native = harness.state_mut();
        native.view.start_ms = 0.0;
        native.view.ms_per_px = 4.0;
        native.app.set_snap_options(true, 1, 4, SnapMode::Grid);
    }
    harness.run_steps(1);

    // Lower ruler band (top + 30 px inside the 40 px ruler).
    let lower_ruler_y = harness.state().view.drop_geom.timeline.top() + 30.0;

    // 1. Plain click at 1148 ms snaps to 1/4 grid in 120 BPM section (125 ms steps -> 1125 ms).
    let click_1148 = Pos2::new(timeline_x_for_ms(harness.state(), 1148.0), lower_ruler_y);
    harness.input_mut().events.push(Event::PointerMoved(click_1148));
    harness.input_mut().events.push(Event::PointerButton { pos: click_1148, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.input_mut().events.push(Event::PointerButton { pos: click_1148, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    harness.step();
    assert!(
        (harness.state().app.position_ms() - 1125.0).abs() < 1e-6,
        "lower-ruler click at 1148 ms must snap to 1125 ms, got {}",
        harness.state().app.position_ms()
    );

    // 2. Multi-frame ruler drag across the 2000 ms tempo change (120 BPM -> 200 BPM, 75 ms 1/4 steps).
    let drag_start = Pos2::new(timeline_x_for_ms(harness.state(), 1612.0), lower_ruler_y);
    harness.input_mut().events.push(Event::PointerMoved(drag_start));
    harness.input_mut().events.push(Event::PointerButton { pos: drag_start, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.step();
    // P2-03 decision 6.6: a press alone waits for 4 px of motion (sideways scrubs, up/down zooms),
    // so the playhead has not moved yet; the press is still held as a ruler gesture.
    assert!(harness.state().view.ruler_scrubbing);
    assert!((harness.state().app.position_ms() - 1125.0).abs() < 1e-6, "a press alone must not seek yet");

    let drag_mid = Pos2::new(timeline_x_for_ms(harness.state(), 2162.0), lower_ruler_y);
    harness.input_mut().events.push(Event::PointerMoved(drag_mid));
    harness.step();
    assert!(
        (harness.state().app.position_ms() - 2150.0).abs() < 1e-6,
        "ruler drag past 2000 ms red line must snap to 200 BPM 1/4 grid (2150 ms), got {}",
        harness.state().app.position_ms()
    );

    harness.input_mut().events.push(Event::PointerButton { pos: drag_mid, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    harness.step();
    assert!(!harness.state().view.ruler_scrubbing);

    // 3. Holding Ctrl/Cmd bypasses snapping on both click and drag.
    let ctrl_pt1 = Pos2::new(timeline_x_for_ms(harness.state(), 1148.0), lower_ruler_y);
    let ctrl_pt2 = Pos2::new(timeline_x_for_ms(harness.state(), 2164.0), lower_ruler_y);
    harness.input_mut().events.push(Event::ModifiersChanged(CTRL));
    harness.input_mut().events.push(Event::PointerMoved(ctrl_pt1));
    harness.input_mut().events.push(Event::PointerButton { pos: ctrl_pt1, button: PointerButton::Primary, pressed: true, modifiers: CTRL });
    harness.step();
    assert!(
        (harness.state().app.position_ms() - 2150.0).abs() < 1e-6,
        "a Ctrl+press alone must not seek yet (decision 6.6), got {}",
        harness.state().app.position_ms()
    );

    harness.input_mut().events.push(Event::ModifiersChanged(CTRL));
    harness.input_mut().events.push(Event::PointerMoved(ctrl_pt2));
    harness.step();
    assert!(
        (harness.state().app.position_ms() - 2164.0).abs() < 0.5,
        "Ctrl+drag on ruler must bypass snap (~2164 ms), got {}",
        harness.state().app.position_ms()
    );

    harness.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    harness.input_mut().events.push(Event::PointerButton { pos: ctrl_pt2, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    harness.step();

    // 3b. A Ctrl+click (press and release in place) also bypasses snap.
    harness.input_mut().events.push(Event::ModifiersChanged(CTRL));
    harness.input_mut().events.push(Event::PointerMoved(ctrl_pt1));
    for pressed in [true, false] {
        harness.input_mut().events.push(Event::PointerButton { pos: ctrl_pt1, button: PointerButton::Primary, pressed, modifiers: CTRL });
    }
    harness.step();
    harness.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    harness.step();
    assert!(
        (harness.state().app.position_ms() - 1148.0).abs() < 0.5,
        "Ctrl+click on ruler must bypass snap (~1148 ms), got {}",
        harness.state().app.position_ms()
    );

    // 4. Snap disabled leaves plain ruler click unsnapped, and clicking at 95% width with Follow Off
    //    never writes view.start_ms.
    harness.state_mut().app.set_snap_options(false, 1, 4, SnapMode::Grid);
    harness.run_steps(1);
    let start_before = harness.state().view.start_ms;
    let timeline_right = harness.state().view.drop_geom.timeline.right();
    let time_left = harness.state().view.drop_geom.time_left;
    let x_95 = time_left + (timeline_right - time_left) * 0.95;
    let expected_raw = harness.state().view.ms_of(x_95 - time_left);
    let near_right = Pos2::new(x_95, lower_ruler_y);
    harness.input_mut().events.push(Event::PointerMoved(near_right));
    harness.input_mut().events.push(Event::PointerButton { pos: near_right, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.input_mut().events.push(Event::PointerButton { pos: near_right, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    harness.step();
    assert!((harness.state().app.position_ms() - expected_raw).abs() < 0.5);
    assert_eq!(harness.state().view.start_ms, start_before, "clicking near 95% ruler width with Follow Off must never yank view.start_ms");
}

#[test]
fn press_during_playback_suspends_follow_and_stop_resumes() {
    let _palette = super::palette_lock();
    let scratch = Scratch::new("fix04-follow-fsm");
    let map = write_tempo_shift_map(&scratch, 1000);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.run_steps(2);

    {
        let native = harness.state_mut();
        native.view.start_ms = 0.0;
        native.view.ms_per_px = 4.0;
        native.app.seek_timeline(0.0);
        native.app.set_simulated_playing_for_tests(Some(false));
    }
    harness.run_steps(1);
    assert_eq!(harness.state().follow.mode, FollowMode::Off);

    // 1. Start playback via Space with FollowMode::Off -> advancing past 90% and out of view never writes start_ms.
    harness.key_press(egui::Key::Space);
    harness.step();
    assert!(harness.state().app.is_playing());
    harness.state_mut().app.advance_simulated_playback_for_tests(6000.0);
    harness.run_steps(2);
    assert_eq!(harness.state().view.start_ms, 0.0, "FollowMode::Off must never write scroll_ms during playback");

    // 2. Click Follow button -> enters Active(PageScroll) and pages immediately to the live playhead.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Follow").click();
    harness.run_steps(2);
    assert_eq!(harness.state().follow.mode, FollowMode::Active(FollowStyle::PageScroll));
    assert!(harness.state().view.start_ms > 5000.0, "Active(PageScroll) must page to reveal playhead at 6000 ms, got {}", harness.state().view.start_ms);

    // 3. Click Center button -> switches to Active(StationaryCursor), locking playhead in centre.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Center").click();
    harness.run_steps(2);
    assert_eq!(harness.state().follow.mode, FollowMode::Active(FollowStyle::StationaryCursor));
    harness.state_mut().app.advance_simulated_playback_for_tests(400.0);
    harness.step();
    let centred_start = harness.state().view.start_ms;

    // 4. Press on the timeline lanes during playback -> transitions to FollowMode::Suspended!
    let lane_rect = harness.state().view.header_rects[0].1;
    let lane_canvas_pt = Pos2::new(lane_rect.right() + 180.0, lane_rect.center().y);
    harness.input_mut().events.push(Event::PointerMoved(lane_canvas_pt));
    harness.input_mut().events.push(Event::PointerButton { pos: lane_canvas_pt, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.input_mut().events.push(Event::PointerButton { pos: lane_canvas_pt, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    harness.run_steps(2);
    assert_eq!(harness.state().follow.mode, FollowMode::Suspended);

    // Verify Follow button renders the amber warning indicator (`theme::palette().warning`).
    let follow_rect = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Follow").rect();
    let ctx = harness.ctx.clone();
    let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, DEFAULT_SIZE)), ..Default::default() };
    let mut out = ctx.run_ui(raw, |ui| {
        harness.state_mut().draw_ui(ui);
    });
    out.textures_delta.clear();
    let amber = crate::theme::palette().warning;
    let shape_fill_rect = |s: &egui::Shape| match s {
        egui::Shape::Rect(r) => Some((r.fill, r.rect)),
        egui::Shape::Path(p) => Some((p.fill, p.visual_bounding_rect())),
        _ => None,
    };
    let has_amber_follow = out.shapes.iter().any(|cs| {
        // The lit fill sits 2 px inside the 26 px button (owner, 2026-12-13: a lit button never grows).
        shape_fill_rect(&cs.shape).is_some_and(|(fill, rect)| fill == amber && rect.intersects(follow_rect) && (rect.width() - 22.0).abs() < 1.5)
    });
    let ambers: Vec<egui::Rect> =
        out.shapes.iter().filter_map(|cs| shape_fill_rect(&cs.shape).and_then(|(fill, rect)| (fill == amber).then_some(rect))).collect();
    assert!(has_amber_follow, "Suspended Follow button must paint with amber warning fill ({amber:?}) inside {follow_rect:?}: {ambers:?}");

    // 5. While Suspended, advancing playback never writes view.start_ms.
    harness.state_mut().app.advance_simulated_playback_for_tests(2000.0);
    harness.run_steps(2);
    assert_eq!(harness.state().view.start_ms, centred_start, "Suspended follow must hold viewport steady while playback continues");

    // 6. Clicking the amber Follow button re-engages Active(StationaryCursor); clicking timeline
    //    again suspends, and stopping playback via Space automatically resumes Active!
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Follow").click();
    harness.run_steps(2);
    assert_eq!(harness.state().follow.mode, FollowMode::Active(FollowStyle::StationaryCursor));

    harness.input_mut().events.push(Event::PointerMoved(lane_canvas_pt));
    harness.input_mut().events.push(Event::PointerButton { pos: lane_canvas_pt, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.input_mut().events.push(Event::PointerButton { pos: lane_canvas_pt, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    harness.run_steps(2);
    assert_eq!(harness.state().follow.mode, FollowMode::Suspended);

    // Stop playback via Space -> automatically resumes Active(StationaryCursor)!
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);
    assert!(!harness.state().app.is_playing());
    assert_eq!(harness.state().follow.mode, FollowMode::Active(FollowStyle::StationaryCursor));
}

#[test]
fn late_first_hit_and_reload_keep_viewport_while_bookmark_reveals_and_idle_repaint_rests() {
    let scratch = Scratch::new("fix04-reload-and-idle");
    let map = write_tempo_shift_map(&scratch, 5000);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map.clone());
    harness.run_steps(2);

    // 1. Initial open near late first hit (5000 ms -> start_ms = 4000 ms) must not be clobbered by internal seek(0).
    assert!(
        (harness.state().view.start_ms - 4000.0).abs() < 1e-6,
        "initial open must preserve first-hit-1000ms viewport (expected 4000.0, got {})",
        harness.state().view.start_ms
    );

    // 2. Manual pan while stopped + map reload keeps panned viewport when Follow is Off.
    harness.state_mut().view.start_ms = 3200.0;
    harness.state_mut().app.request_open(map);
    super::step_until(&mut harness, Duration::from_secs(5), |n| !n.app.is_busy());
    harness.run_steps(2);
    assert_eq!(harness.state().view.start_ms, 3200.0, "reloading the same map while stopped must not pull panned viewport back to cursor");

    // 3. Explicit jump to out-of-view bookmark (500 ms) reveals destination.
    harness.state_mut().app.jump_to_bookmark(500.0);
    harness.run_steps(2);
    assert!(harness.state().view.start_ms <= 500.0, "explicit bookmark jump must reveal 500 ms target, got start_ms={}", harness.state().view.start_ms);

    // 4. Idle repaint check: when stopped with no background jobs, repaint_delay is >= 500 ms (no 0 ms spin).
    //    Frames repeat until the delay rests: widgets first seen by this raw run_ui root request a 0 ms
    //    repaint for 2 passes (egui widget_style), and the browser folder scan repaints every 150 ms
    //    until it finishes (slower under parallel tests). A permanent spin still fails after 5 s.
    let ctx = harness.ctx.clone();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let idle_delay = loop {
        let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, DEFAULT_SIZE)), ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            harness.state_mut().draw_ui(ui);
        });
        out.textures_delta.clear();
        let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        if delay >= Duration::from_millis(500) || std::time::Instant::now() >= deadline {
            break delay;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(
        idle_delay >= Duration::from_millis(500),
        "paused editor must not spin CPU at 60 Hz (got repaint_delay={idle_delay:?}, causes={:?})",
        ctx.repaint_causes()
    );
}

#[test]
fn centre_follow_near_song_start_stays_active_when_view_clamps() {
    // The timeline clamps `view.start_ms` to -1000 ms. A centred playhead near 0 ms asks for a
    // scroll left of that clamp; the clamp must not count as a user pan that suspends Follow.
    let scratch = Scratch::new("fix04-centre-clamp");
    let map = write_tempo_shift_map(&scratch, 1000);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.run_steps(2);

    {
        let native = harness.state_mut();
        native.view.start_ms = 0.0;
        native.view.ms_per_px = 4.0;
        native.app.seek_timeline(0.0);
        native.app.set_simulated_playing_for_tests(Some(false));
    }
    harness.run_steps(1);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Follow").click();
    harness.run_steps(1);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Center").click();
    harness.run_steps(1);
    assert_eq!(harness.state().follow.mode, FollowMode::Active(FollowStyle::StationaryCursor));

    harness.key_press(egui::Key::Space);
    harness.step();
    assert!(harness.state().app.is_playing());
    harness.state_mut().app.advance_simulated_playback_for_tests(100.0);
    harness.run_steps(3);
    assert_eq!(harness.state().follow.mode, FollowMode::Active(FollowStyle::StationaryCursor), "the view clamp near the song start must not suspend Follow");
    assert!(harness.state().view.start_ms >= -1000.0);
}

#[test]
fn osu_preset_follow_and_center_stay_locked_through_editing_zoom_and_seek() {
    let scratch = Scratch::new("fix04-osu-center-lock");
    let map = write_tempo_shift_map(&scratch, 5000);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.run_steps(2);

    {
        let native = harness.state_mut();
        native.app.choose_key_preset("osu!");
        native.view.ms_per_px = 4.0;
        native.app.seek_timeline(5000.0);
        native.app.set_simulated_playing_for_tests(Some(false));
    }
    harness.run_steps(2);

    // Enable Follow + Center -> Active(StationaryCursor) centered on 5000 ms.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Follow").click();
    harness.run_steps(1);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Center").click();
    harness.run_steps(2);
    assert_eq!(harness.state().follow.mode, FollowMode::Active(FollowStyle::StationaryCursor));

    let assert_centered = |h: &egui_kittest::Harness<'_, crate::Native>, label: &str| {
        let g = h.state().view.drop_geom;
        let w = (g.timeline.right() - g.time_left).max(1.0);
        let ph = h.state().app.visual_position_ms();
        let expected_start = ph - f64::from(w) * h.state().view.ms_per_px * 0.5;
        let got = h.state().view.start_ms;
        assert!((got - expected_start).abs() < 2.0, "{label}: playhead {ph} ms not centered (start_ms={got}, expected={expected_start})");
        assert_eq!(h.state().follow.mode, FollowMode::Active(FollowStyle::StationaryCursor), "{label}: Follow + Center must stay active");
    };
    assert_centered(&harness, "after enabling Follow + Center");

    // 1. Paused wheel seek in osu! preset keeps playhead centered.
    harness.state_mut().app.command("seekForward");
    harness.run_steps(2);
    assert_centered(&harness, "after paused seekForward");

    // 2. Off-center Alt+Wheel zoom in osu! preset keeps playhead centered and active.
    let lane_rect = harness.state().view.header_rects[0].1;
    let off_center_pt = Pos2::new(lane_rect.right() + 60.0, lane_rect.center().y);
    let before_ms_per_px = harness.state().view.ms_per_px;
    harness.input_mut().events.push(Event::PointerMoved(off_center_pt));
    harness.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, 2.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::ALT,
    });
    harness.run_steps(2);
    assert!(harness.state().view.ms_per_px < before_ms_per_px, "Alt+Wheel must zoom in under osu! preset");
    assert_centered(&harness, "after off-center Alt+Wheel zoom while paused");

    // 3. Start playback, edit/click on the timeline canvas AND zoom while playing -> Follow + Center stay locked!
    harness.key_press(egui::Key::Space);
    harness.step();
    assert!(harness.state().app.is_playing());
    harness.state_mut().app.advance_simulated_playback_for_tests(300.0);
    harness.run_steps(2);

    let edit_pt = Pos2::new(lane_rect.right() + 180.0, lane_rect.center().y);
    harness.input_mut().events.push(Event::PointerMoved(edit_pt));
    harness.input_mut().events.push(Event::PointerButton { pos: edit_pt, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.input_mut().events.push(Event::PointerButton { pos: edit_pt, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    harness.run_steps(2);
    assert_centered(&harness, "after editing click during playback in osu! preset");

    harness.input_mut().events.push(Event::PointerMoved(off_center_pt));
    harness.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -2.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::ALT,
    });
    harness.run_steps(2);
    assert_centered(&harness, "after Alt+Wheel zoom during playback in osu! preset");
}

#[test]
fn difficulty_plus_reviews_hs_without_writing_a_map() {
    let scratch = Scratch::new("hs-shortcut");
    let map = write_tempo_shift_map(&scratch, 5000);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map.clone());
    harness.run_steps(2);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "New HS difficulty").click();
    harness.run_steps(3);
    assert!(harness.state().app.output_review().is_none());
    harness.get_by_label("Drum VST3 kit").click();
    harness.run_steps(2);
    harness.get_by_label("Choose an instrument to preview its kit.");
    assert!(harness.state().app.output_review().is_none());
    harness.get_by_label("Custom samples").click();
    harness.run_steps(2);
    harness.get_by_label("Review output").click();
    super::step_until(&mut harness, Duration::from_secs(10), |n| n.app.output_review().is_some() || n.app.error().is_some());
    assert!(harness.state().app.output_review().is_some(), "{:?}", harness.state().app.error());
    assert_eq!(fs::read_dir(map.parent().unwrap()).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|ext| ext == "osu")).count(), 1);
}

#[test]
fn daw_plain_wheel_pans_when_lanes_fit_without_seeking() {
    let scratch = Scratch::new("daw-wheel-fit");
    let mut harness = super::build_harness_with_size(&scratch, egui::vec2(1440., 1600.));
    open_copied_map(&mut harness, write_tempo_shift_map(&scratch, 5000));
    harness.state_mut().view.ms_per_px = 2.;
    harness.state_mut().app.set_row_height(20.);
    harness.run_steps(3);
    let native = harness.state();
    let lane = native.view.header_rects[0].1;
    let before = native.view.start_ms;
    let playhead = native.app.visual_position_ms();
    super::scroll_at(&mut harness, lane.right_center() + egui::vec2(80., 0.), -80.);
    assert!(harness.state().view.start_ms > before);
    assert_eq!(harness.state().app.visual_position_ms(), playhead);
}

#[test]
fn the_users_wheel_choice_replaces_the_presets() {
    use dawsu_application::wheel::{WheelAction, WheelKeys};
    let scratch = Scratch::new("wheel-choice");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, write_tempo_shift_map(&scratch, 5000));
    harness.state_mut().app.choose_key_preset("DAW");
    harness.state_mut().app.choose_wheel(WheelKeys::None, Some(WheelAction::Zoom));
    harness.run_steps(3);
    let over_lanes = harness.state().view.header_rects[0].1.right_center() + egui::vec2(80., 0.);
    let zoom = harness.state().view.ms_per_px;
    super::scroll_at(&mut harness, over_lanes, 80.);
    assert!(harness.state().view.ms_per_px < zoom, "the plain wheel zooms now");

    harness.state_mut().app.choose_wheel(WheelKeys::None, Some(WheelAction::Nothing));
    let before = (harness.state().view.ms_per_px, harness.state().view.start_ms);
    super::scroll_at(&mut harness, over_lanes, 80.);
    assert_eq!((harness.state().view.ms_per_px, harness.state().view.start_ms), before);
}
