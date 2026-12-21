//! Headless `egui_kittest` verification for `FIX-05`:
//! - `Shift + Wheel` (DAW preset) pans a viewport-proportional step per wheel notch.
//! - Trackpad `delta.x` pans 1:1 in points; middle-mouse drag pans the timeline.
//! - The timeline takes the wheel even over its own child widgets (the lane scroll bar).
//! - The time-zoom slider (now in the timeline's corner, P2-02 S3) honours the same zoom-out cap; a middle-drag over the overview does not re-centre.
//! - Zooming out stops once the whole song (from the -1000 ms lead-in) fits.

use super::fix04_follow_and_snap::write_tempo_shift_map;
use super::{build_harness, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn opened(name: &str) -> (Scratch, Harness<'static, crate::Native>) {
    let scratch = Scratch::new(name);
    let map = write_tempo_shift_map(&scratch, 1000);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.run_steps(2);
    {
        let native = harness.state_mut();
        native.view.start_ms = 2000.0;
        native.view.ms_per_px = 4.0;
    }
    harness.run_steps(2);
    (scratch, harness)
}

#[test]
fn design_c_mixer_owns_the_wheel_under_the_lane_headers() {
    let (_scratch, mut h) = opened("mixer-left-wheel");
    h.state_mut().open_mixer();
    h.run_steps(6);
    let point = h.state().mixer_rect.unwrap().left_center() + vec2(48., 0.);
    assert!(point.x < h.state().view.drop_geom.time_left);
    let before = (h.state().view.row_scroll, h.state().view.start_ms);
    for modifier in [Modifiers::NONE, Modifiers::SHIFT] {
        wheel(&mut h, point, MouseWheelUnit::Line, vec2(0., -1.), modifier);
        assert_eq!((h.state().view.row_scroll, h.state().view.start_ms), before);
    }
}

/// Visible time span of the timeline, in ms.
fn span_ms(native: &crate::Native) -> f64 {
    f64::from(native.view.drop_geom.timeline.right() - native.view.drop_geom.time_left) * native.view.ms_per_px
}

#[test]
fn design_c_grid_tracks_visible_panels_and_fit() {
    let mut measurements = Vec::new();
    for (width, left, right, expected) in [
        (1920.0, true, true, 1138.0),
        (960.0, true, true, 625.0),
        (960.0, true, false, 625.0),
        (960.0, false, true, 625.0),
        (960.0, false, false, 820.0),
        (601.0, true, true, 461.0),
    ] {
        let scratch = Scratch::new("design-c-grid");
        // egui_kittest wraps build_ui_state in an extra 8-point margin on each side.
        let mut h = super::build_harness_with_size(&scratch, vec2(width + 16.0, 932.0));
        open_copied_map(&mut h, write_tempo_shift_map(&scratch, 1000));
        h.state_mut().app.update_preferences(|p| {
            p.show_inspector = left;
            p.show_browser = right;
        });
        h.run_steps(12);
        let ctx = h.ctx.clone();
        h.state_mut().fit_timeline(&ctx);
        let n = h.state();
        assert_eq!(n.view.sizes.client_width(&ctx), width);
        let grid = n.view.drop_geom.timeline.right() - n.view.drop_geom.time_left;
        let fit = n.app.duration_ms().max(1000.0) / n.view.ms_per_px;
        measurements.push((width, (left, right), grid, fit, expected));
        assert_eq!((n.app.preferences().show_inspector, n.app.preferences().show_browser), (left, right));
        if width == 601.0 {
            assert!(n.zones.left_inspector.is_none() && n.zones.right_zone.is_none());
            h.set_size(vec2(1936.0, 932.0));
            h.run_steps(12);
            let zones = &h.state().zones;
            assert!((zones.left_inspector.unwrap().width() - 264.0).abs() <= 1.0);
            assert!((zones.right_zone.unwrap().width() - 268.0).abs() <= 1.0);
        }
    }
    assert!(measurements.iter().all(|&(_, _, grid, fit, expected)| (grid - expected).abs() <= 1.0 && (fit - f64::from(grid)).abs() <= 1.0), "{measurements:?}");
}

#[test]
fn design_c_escape_cancels_the_field_before_closing_the_overlay() {
    let (_s, mut h) = opened("design-c-overlay-escape");
    h.state_mut().app.reset_fresh_open_for_tests();
    h.set_size(vec2(617., 948.));
    h.run_steps(10);
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::A);
    h.run_steps(3);
    let count = super::selection_count(h.state());
    assert!(count > 0);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Left Inspector").click();
    h.run_steps(6);
    assert_eq!(h.state().zones.left_inspector.unwrap().width(), 242.);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Start").click();
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().zones.left_inspector.is_some(), "editing Escape should leave Inspector open");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().zones.left_inspector.is_none());
    assert_eq!(super::selection_count(h.state()), count);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Side Panel").click();
    h.run_steps(6);
    assert_eq!(h.state().zones.right_zone.unwrap().width(), 238.);
}

#[test]
fn design_c_overlay_owns_click_drag_and_wheel() {
    let (_s, mut h) = opened("design-c-gestures");
    h.set_size(vec2(617., 948.));
    h.run_steps(12);
    h.state_mut().app.set_tool(dawsu_editor::tools::ToolKind::Draw);
    let before = super::total_hits(h.state());
    for label in ["Left Inspector", "Side Panel"] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, label).click();
        h.run_steps(6);
        let n = h.state();
        let panel = n.zones.left_inspector.or(n.zones.right_zone).unwrap();
        let geom = n.view.drop_geom;
        let pt = egui::pos2(panel.right() - 4., n.view.header_rects[0].1.center().y);
        assert!(pt.x > geom.time_left && geom.timeline.contains(pt) && panel.contains(pt));
        let start = (n.view.start_ms, n.view.ms_per_px, n.view.row_scroll);
        wheel(&mut h, pt, MouseWheelUnit::Line, vec2(0., -1.), Modifiers::SHIFT);
        for button in [PointerButton::Primary, PointerButton::Middle] {
            h.input_mut().events.push(Event::PointerMoved(pt));
            h.input_mut().events.push(Event::PointerButton { pos: pt, button, pressed: true, modifiers: Modifiers::NONE });
            h.step();
            let to = pt - vec2(48., 0.);
            h.input_mut().events.push(Event::PointerMoved(to));
            h.step();
            h.input_mut().events.push(Event::PointerButton { pos: to, button, pressed: false, modifiers: Modifiers::NONE });
            h.run_steps(3);
        }
        let n = h.state();
        assert_eq!(start, (n.view.start_ms, n.view.ms_per_px, n.view.row_scroll), "{label}");
        assert_eq!(before, super::total_hits(n), "{label}");
    }
}

/// A point in the middle of the lanes area.
fn lanes_pt(native: &crate::Native) -> Pos2 {
    let t = native.view.drop_geom.timeline;
    Pos2::new((native.view.drop_geom.time_left + t.right()) / 2.0, t.top() + t.height() * 0.6)
}

fn wheel(harness: &mut Harness<'_, crate::Native>, pos: Pos2, unit: MouseWheelUnit, delta: egui::Vec2, modifiers: Modifiers) {
    harness.input_mut().events.push(Event::PointerMoved(pos));
    harness.step();
    harness.input_mut().events.push(Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers });
    harness.run_steps(2);
}

#[test]
fn shift_wheel_notch_pans_a_viewport_proportional_step() {
    let (_s, mut harness) = opened("fix05-shift-wheel");
    let pt = lanes_pt(harness.state());
    let (before, span) = (harness.state().view.start_ms, span_ms(harness.state()));
    // One notch turning down (towards later times).
    wheel(&mut harness, pt, MouseWheelUnit::Line, vec2(0.0, -1.0), Modifiers::SHIFT);
    let moved = harness.state().view.start_ms - before;
    assert!((0.15 * span..=0.20 * span).contains(&moved), "one Shift+wheel notch must pan 15-20% of the visible span ({span:.0} ms), panned {moved:.1} ms");
    // The opposite notch pans back.
    wheel(&mut harness, pt, MouseWheelUnit::Line, vec2(0.0, 1.0), Modifiers::SHIFT);
    assert!((harness.state().view.start_ms - before).abs() < 1e-6);
}

#[test]
fn wheel_view_survives_switch_and_cold_open_without_a_pointer_edit() {
    let (scratch, mut h) = opened("wheel-restore");
    let map = h.state().app.document().unwrap().path.clone();
    let sibling = map.with_file_name("Sibling.osu");
    std::fs::copy(&map, &sibling).unwrap();
    let pt = lanes_pt(h.state());
    wheel(&mut h, pt, MouseWheelUnit::Line, vec2(0., 1.), Modifiers::CTRL.plus(Modifiers::COMMAND));
    wheel(&mut h, pt, MouseWheelUnit::Line, vec2(0., -1.), Modifiers::SHIFT);
    let expected = (h.state().view.start_ms, h.state().view.ms_per_px);
    assert!(expected.0 > 2000. && expected.1 < 4., "{expected:?}");
    open_copied_map(&mut h, sibling);
    assert_ne!(h.state().view.start_ms, expected.0);
    let check = |h: &Harness<'_, crate::Native>| {
        let view = &h.state().view;
        assert!((view.start_ms - expected.0).abs() < 1e-6, "{} != {}", view.start_ms, expected.0);
        assert!((view.ms_per_px - expected.1).abs() < 1e-6);
    };
    open_copied_map(&mut h, map.clone());
    check(&h);
    drop(h);
    let mut cold = build_harness(&scratch);
    open_copied_map(&mut cold, map);
    check(&cold);
}

#[test]
fn trackpad_horizontal_delta_pans_one_to_one() {
    let (_s, mut harness) = opened("fix05-trackpad");
    let pt = lanes_pt(harness.state());
    let before = harness.state().view.start_ms;
    wheel(&mut harness, pt, MouseWheelUnit::Point, vec2(-100.0, 0.0), Modifiers::NONE);
    let moved = harness.state().view.start_ms - before;
    assert!((moved - 400.0).abs() < 1e-6, "100 pt of trackpad delta.x at 4 ms/px must pan 400 ms, panned {moved}");
}

#[test]
fn middle_mouse_drag_pans_the_timeline() {
    let (_s, mut harness) = opened("fix05-middle-drag");
    let start = lanes_pt(harness.state());
    let end = start - vec2(150.0, 0.0);
    let before = harness.state().view.start_ms;
    let selection_before = super::selection_count(harness.state());
    harness.input_mut().events.push(Event::PointerMoved(start));
    harness.step();
    harness.input_mut().events.push(Event::PointerButton { pos: start, button: PointerButton::Middle, pressed: true, modifiers: Modifiers::NONE });
    harness.step();
    for i in 1..=5 {
        harness.input_mut().events.push(Event::PointerMoved(start - vec2(30.0 * i as f32, 0.0)));
        harness.step();
    }
    harness.input_mut().events.push(Event::PointerButton { pos: end, button: PointerButton::Middle, pressed: false, modifiers: Modifiers::NONE });
    harness.run_steps(2);
    let moved = harness.state().view.start_ms - before;
    assert!((moved - 600.0).abs() < 1e-6, "dragging 150 px left with the middle button at 4 ms/px must pan 600 ms, panned {moved}");
    assert_eq!(super::selection_count(harness.state()), selection_before, "a middle-drag pan must not marquee-select");
}

#[test]
fn zoom_out_stops_once_the_whole_song_fits() {
    let (_s, mut harness) = opened("fix05-zoom-cap");
    let pt = lanes_pt(harness.state());
    let duration = harness.state().app.duration_ms().max(1000.0);
    for _ in 0..40 {
        // Ctrl+wheel turning down zooms out (DAW preset).
        wheel(&mut harness, pt, MouseWheelUnit::Line, vec2(0.0, -1.0), Modifiers::CTRL.plus(Modifiers::COMMAND));
    }
    let span = span_ms(harness.state());
    assert!(span <= duration + 1000.0 + 1e-6, "zoom-out must cap once -1000 ms..song end fits ({:.0} ms), visible span is {span:.0} ms", duration + 1000.0);
}

#[test]
fn shift_wheel_pans_over_the_ruler_and_song_row_too() {
    let (_s, mut harness) = opened("fix05-wheel-children");
    let t = harness.state().view.drop_geom.timeline;
    let x = (harness.state().view.drop_geom.time_left + t.right()) / 2.0;
    for (name, y) in [("ruler", t.top() + 30.0), ("song row", t.top() + 60.0)] {
        let before = harness.state().view.start_ms;
        wheel(&mut harness, Pos2::new(x, y), MouseWheelUnit::Line, vec2(0.0, -1.0), Modifiers::SHIFT);
        assert!(harness.state().view.start_ms > before, "Shift+wheel over the {name} must pan the timeline");
    }
}

#[test]
fn shift_wheel_pans_over_the_lane_scroll_bar() {
    let scratch = Scratch::new("fix05-wheel-scrollbar");
    let map = write_tempo_shift_map(&scratch, 1000);
    // A short window, so the lanes overflow and the scroll bar widget sits on the grid's right edge.
    let mut harness = super::build_harness_with_size(&scratch, vec2(1600.0, 520.0));
    open_copied_map(&mut harness, map);
    harness.run_steps(2);
    harness.state_mut().view.start_ms = 2000.0;
    harness.state_mut().view.ms_per_px = 4.0;
    harness.run_steps(2);
    let geom = harness.state().view.drop_geom;
    let pt = Pos2::new(geom.timeline.right() - 4.0, (geom.outer.top() + geom.outer.bottom()) / 2.0);
    let before = harness.state().view.start_ms;
    wheel(&mut harness, pt, MouseWheelUnit::Line, vec2(0.0, -1.0), Modifiers::SHIFT);
    assert!(harness.state().view.start_ms > before, "Shift+wheel over the lane scroll bar must still pan the timeline");
}

#[test]
fn middle_drag_into_the_overview_keeps_panning_without_a_jump() {
    let (_s, mut harness) = opened("fix05-middle-overview");
    let start = lanes_pt(harness.state());
    let bottom = harness.state().view.drop_geom.timeline.bottom();
    harness.input_mut().events.push(Event::PointerMoved(start));
    harness.step();
    harness.input_mut().events.push(Event::PointerButton { pos: start, button: PointerButton::Middle, pressed: true, modifiers: Modifiers::NONE });
    harness.step();
    let before = harness.state().view.start_ms;
    // Straight down into the overview strip: no horizontal movement, so the view must not move.
    let target = Pos2::new(start.x, bottom - 20.0);
    for i in 1..=5 {
        harness.input_mut().events.push(Event::PointerMoved(start + (target - start) * (i as f32 / 5.0)));
        harness.step();
    }
    assert!(
        (harness.state().view.start_ms - before).abs() < 1e-6,
        "a vertical middle-drag over the overview must not re-centre the view, moved {}",
        harness.state().view.start_ms - before
    );
    harness.input_mut().events.push(Event::PointerButton { pos: target, button: PointerButton::Middle, pressed: false, modifiers: Modifiers::NONE });
    harness.run_steps(2);
    assert!((harness.state().view.start_ms - before).abs() < 1e-6, "releasing the middle button over the overview must not re-centre the view either");
}

#[test]
fn wheel_over_the_docked_mixer_stays_the_mixers() {
    let (_s, mut harness) = opened("fix05-wheel-mixer");
    harness.state_mut().open_mixer();
    harness.run_steps(2);
    let mixer = harness.state().view.mixer_rect.expect("docked mixer rect");
    let (start, rows) = (harness.state().view.start_ms, harness.state().view.row_scroll);
    for mods in [Modifiers::SHIFT, Modifiers::NONE, Modifiers::CTRL.plus(Modifiers::COMMAND)] {
        wheel(&mut harness, mixer.center(), MouseWheelUnit::Line, vec2(0.0, -1.0), mods);
    }
    assert_eq!(harness.state().view.start_ms, start, "the wheel over the docked mixer must not pan the timeline");
    assert_eq!(harness.state().view.row_scroll, rows, "the wheel over the docked mixer must not scroll the lanes");
}

#[test]
fn time_zoom_slider_stops_at_the_song_end_cap() {
    let (_s, mut harness) = opened("fix05-slider-cap");
    // The corner time-zoom slider's left end is the widest zoom.
    let slider = harness.get_by_label("Time zoom").rect();
    let pt = Pos2::new(slider.left() + 2.0, slider.center().y);
    harness.input_mut().events.push(Event::PointerMoved(pt));
    harness.step();
    harness.input_mut().events.push(Event::PointerButton { pos: pt, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.step();
    harness.input_mut().events.push(Event::PointerButton { pos: pt, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    harness.run_steps(2);
    let duration = harness.state().app.duration_ms().max(1000.0);
    let span = span_ms(harness.state());
    assert!(harness.state().view.ms_per_px > 4.0, "the slider click must zoom out (probe hit the slider)");
    assert!(span <= duration + 1000.0 + 1e-6, "the zoom slider must not zoom out past -1000 ms..song end ({:.0} ms), span {span:.0} ms", duration + 1000.0);
}

#[test]
fn diagonal_trackpad_swipe_pans_on_its_dominant_axis() {
    let (_s, mut harness) = opened("fix05-trackpad-jitter");
    // Make the lanes overflow. When they fit, vertical wheel input now pans time.
    harness.set_size(vec2(1600., 520.));
    harness.state_mut().app.set_row_height(65.);
    harness.run_steps(3);
    let pt = lanes_pt(harness.state());
    let before = harness.state().view.start_ms;
    // A mostly-horizontal swipe with a little vertical jitter pans by its x only.
    wheel(&mut harness, pt, MouseWheelUnit::Point, vec2(-100.0, 4.0), Modifiers::NONE);
    let moved = harness.state().view.start_ms - before;
    assert!((moved - 400.0).abs() < 1e-6, "a (-100, 4) pt swipe at 4 ms/px must pan 400 ms, panned {moved}");
    // A mostly-vertical scroll with a little x jitter still scrolls the lanes, not the time.
    let start_before = harness.state().view.start_ms;
    harness.state_mut().view.row_scroll = 40.0;
    harness.run_steps(1);
    assert_eq!(harness.state().view.row_scroll, 40., "fixture must have vertical scroll room");
    wheel(&mut harness, pt, MouseWheelUnit::Point, vec2(2.0, 30.0), Modifiers::NONE);
    assert_eq!(harness.state().view.start_ms, start_before, "a mostly-vertical scroll must not pan the time");
    assert!(harness.state().view.row_scroll < 40.0, "a mostly-vertical scroll must scroll the lanes, row_scroll={}", harness.state().view.row_scroll);
}
