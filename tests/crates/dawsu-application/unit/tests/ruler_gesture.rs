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
fn a_drag_on_the_ruler_sets_the_loop_or_a_skip_and_an_unusable_one_changes_nothing() {
    let (_s, mut app) = app_with_map("ruler-draw");
    RulerGesture::Draw.apply(&mut app, 1000.0, 1000.0 + MIN_CYCLE_MS - 0.5, true);
    RulerGesture::Draw.apply(&mut app, 1500.0, 1500.0, true);
    assert_eq!(locators(&app), (0.0, 3000.0, false), "too short");
    RulerGesture::Draw.apply(&mut app, f64::NAN, 2000.0, true);
    assert_eq!(locators(&app), (0.0, 3000.0, false), "no time");

    let (l, r) = (app.snap_playhead_ms(1060.0, false), app.snap_playhead_ms(1940.0, false));
    assert!(l != 1060.0 && r != 1940.0, "the map's grid must move both ends");
    RulerGesture::Draw.apply(&mut app, 1060.0, 1940.0, false);
    assert_eq!(locators(&app), (l, r, true));

    app.set_locators(0.0, 3000.0, false);
    RulerGesture::Draw.apply(&mut app, 1940.0, 1060.0, false);
    // L at the press, R at the release: R before L skips L..R.
    assert_eq!(locators(&app), (r, l, true));
    assert!(app.locator_right() < app.locator_left());

    app.set_locators(0.0, 3000.0, false);
    RulerGesture::Draw.apply(&mut app, 1060.0, 1940.0, true);
    assert_eq!(locators(&app), (1060.0, 1940.0, true), "without snap");

    let mut app = Application::headless();
    app.set_locators(0.0, 3000.0, false);
    RulerGesture::Draw.apply(&mut app, 1000.0, 2000.0, true);
    assert_eq!(locators(&app), (0.0, 3000.0, false), "no map is open");
}

#[test]
fn a_loop_keeps_its_length_when_a_flag_is_dragged_too_far_and_its_place_when_switched() {
    let (_s, mut app) = app_with_map("ruler-flags");
    app.set_locators(1000.0, 2000.0, true);
    RulerGesture::Left.apply(&mut app, 1000.0, 1500.0, true);
    assert_eq!(locators(&app), (1500.0, 2000.0, true));
    RulerGesture::Left.apply(&mut app, 1500.0, 2600.0, true);
    assert_eq!(locators(&app), (1500.0, 2000.0, true), "L dragged onto R would leave no range");
    RulerGesture::Right.apply(&mut app, 2000.0, 2500.0, true);
    assert_eq!(locators(&app), (1500.0, 2500.0, true));

    app.set_locators(2500.0, 500.0, false);
    RulerGesture::Toggle.apply(&mut app, 600.0, 600.0, false);
    assert_eq!(locators(&app), (2500.0, 500.0, true));
    RulerGesture::Toggle.apply(&mut app, 600.0, 600.0, false);
    assert_eq!(locators(&app), (2500.0, 500.0, false));
}
