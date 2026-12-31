//! The ruler's cycle-strip gestures (P2-03 S2): `RulerGesture::apply` snaps like a ruler click
//! (FIX-04), keeps a drag's direction so right-to-left makes a skip range, and drops ranges
//! shorter than `MIN_CYCLE_MS`.
use super::*;
use crate::presentation::{MIN_CYCLE_MS, RulerGesture};

const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

fn app_with_map(name: &str) -> (Scratch, Application) {
    let scratch = Scratch::new(name);
    let map = scratch.path("Map.osu");
    std::fs::write(&map, MAP).unwrap();
    let mut app = Application::headless();
    open(&mut app, map);
    app.reset_fresh_open_for_tests();
    app.set_locators(0.0, 3000.0, false);
    (scratch, app)
}

fn locators(app: &Application) -> (f64, f64, bool) {
    (app.locator_left(), app.locator_right(), app.cycle_enabled())
}

#[test]
fn draw_forward_sets_snapped_locators_and_cycle_on() {
    let (_s, mut app) = app_with_map("ruler-draw-forward");
    let (l, r) = (app.snap_playhead_ms(1060.0, false), app.snap_playhead_ms(1940.0, false));
    assert!(l != 1060.0 && r != 1940.0, "the map's grid must move both ends");
    RulerGesture::Draw.apply(&mut app, 1060.0, 1940.0, false);
    assert_eq!(locators(&app), (l, r, true));
}

#[test]
fn draw_backward_makes_a_skip_range() {
    let (_s, mut app) = app_with_map("ruler-draw-backward");
    let (from, to) = (app.snap_playhead_ms(1940.0, false), app.snap_playhead_ms(1060.0, false));
    RulerGesture::Draw.apply(&mut app, 1940.0, 1060.0, false);
    // L at the press, R at the release: R before L skips L..R.
    assert_eq!(locators(&app), (from, to, true));
    assert!(app.locator_right() < app.locator_left());
}

#[test]
fn bypass_keeps_raw_times() {
    let (_s, mut app) = app_with_map("ruler-bypass");
    RulerGesture::Draw.apply(&mut app, 1060.0, 1940.0, true);
    assert_eq!(locators(&app), (1060.0, 1940.0, true));
}

#[test]
fn short_and_zero_length_ranges_are_dropped() {
    let (_s, mut app) = app_with_map("ruler-short");
    RulerGesture::Draw.apply(&mut app, 1000.0, 1000.0 + MIN_CYCLE_MS - 0.5, true);
    RulerGesture::Draw.apply(&mut app, 1500.0, 1500.0, true);
    assert_eq!(locators(&app), (0.0, 3000.0, false));
}

#[test]
fn flag_drags_stop_at_the_other_locator_and_never_collapse() {
    let (_s, mut app) = app_with_map("ruler-flags");
    app.set_locators(1000.0, 2000.0, true);
    RulerGesture::Left.apply(&mut app, 1000.0, 1500.0, true);
    assert_eq!(locators(&app), (1500.0, 2000.0, true));
    RulerGesture::Left.apply(&mut app, 1500.0, 2600.0, true);
    assert_eq!(locators(&app), (1500.0, 2000.0, true), "L dragged onto R would leave no range");
    RulerGesture::Right.apply(&mut app, 2000.0, 2500.0, true);
    assert_eq!(locators(&app), (1500.0, 2500.0, true));
}

#[test]
fn toggle_flips_cycle_only() {
    let (_s, mut app) = app_with_map("ruler-toggle");
    app.set_locators(2500.0, 500.0, false);
    RulerGesture::Toggle.apply(&mut app, 600.0, 600.0, false);
    assert_eq!(locators(&app), (2500.0, 500.0, true));
    RulerGesture::Toggle.apply(&mut app, 600.0, 600.0, false);
    assert_eq!(locators(&app), (2500.0, 500.0, false));
}

#[test]
fn nothing_happens_without_a_map_or_with_bad_times() {
    let mut app = Application::headless();
    app.set_locators(0.0, 3000.0, false);
    RulerGesture::Draw.apply(&mut app, 1000.0, 2000.0, true);
    assert_eq!(locators(&app), (0.0, 3000.0, false));
    let (_s, mut app) = app_with_map("ruler-nan");
    RulerGesture::Draw.apply(&mut app, f64::NAN, 2000.0, true);
    assert_eq!(locators(&app), (0.0, 3000.0, false));
}
