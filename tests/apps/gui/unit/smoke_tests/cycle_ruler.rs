//! Headless `egui_kittest` checks for the ruler's cycle strip (P2-03 S2, FEAT-01): drag sets the
//! range (right-to-left gives a skip range), flags move one locator, a click inside the range
//! toggles cycle, a click outside moves the playhead, Ctrl bypasses snap, and nothing commits
//! before release. The lower ruler keeps the FIX-04 scrub (`fix04_follow_and_snap.rs`).

use super::fix04_follow_and_snap::write_tempo_shift_map;
use super::{CTRL, build_harness, open_copied_map};
use dawsu_editor::tempo::SnapMode;
use dawsu_test_support::Scratch;
use eframe::egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;

type H = Harness<'static, crate::Native>;

#[test]
fn t12_extreme_tempo_editor_frame() {
    let scratch = Scratch::new("kittest-extreme-tempo");
    let map = write_tempo_shift_map(&scratch, 1000);
    let text = std::fs::read_to_string(&map).unwrap().replace("0,500,4", "0,1e-13,4");
    std::fs::write(&map, &text).unwrap();
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, map);
    h.run_steps(3);
    assert_eq!(h.state().app.document().unwrap().file.to_bytes(), text.as_bytes());
}

/// A map at 120 BPM until 2000 ms (1/4 snap = 125 ms), 4 ms per px from 0 ms, with L/R/cycle set.
fn setup(name: &str, ms_per_px: f64, locators: (f64, f64, bool)) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let map = write_tempo_shift_map(&scratch, 1000);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.run_steps(2);
    place(&mut harness, ms_per_px, locators);
    (scratch, harness)
}

/// Back to 0 ms at this zoom, with L/R/cycle set.
fn place(harness: &mut H, ms_per_px: f64, locators: (f64, f64, bool)) {
    let native = harness.state_mut();
    native.view.start_ms = 0.0;
    native.view.ms_per_px = ms_per_px;
    native.app.set_snap_options(true, 1, 4, SnapMode::Grid);
    native.app.set_locators(locators.0, locators.1, locators.2);
    native.app.seek(0.0);
    harness.run_steps(1);
}

fn upper(h: &H, ms: f64) -> Pos2 {
    let s = h.state();
    Pos2::new(s.view.drop_geom.time_left + s.view.x_of(ms), s.view.drop_geom.timeline.top() + 6.0)
}

fn button(h: &mut H, pos: Pos2, pressed: bool, modifiers: Modifiers) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
}

pub(super) fn drag(h: &mut H, from: Pos2, to: Pos2, modifiers: Modifiers) {
    if modifiers != Modifiers::NONE {
        h.input_mut().events.push(Event::ModifiersChanged(modifiers));
    }
    button(h, from, true, modifiers);
    h.step();
    h.input_mut().events.push(Event::PointerMoved(to));
    h.step();
    button(h, to, false, modifiers);
    h.step();
    if modifiers != Modifiers::NONE {
        h.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
        h.step();
    }
}

fn click(h: &mut H, at: Pos2) {
    button(h, at, true, Modifiers::NONE);
    button(h, at, false, Modifiers::NONE);
    h.step();
}

fn locators(h: &H) -> (f64, f64, bool) {
    let app = &h.state().app;
    (app.locator_left(), app.locator_right(), app.cycle_enabled())
}

#[test]
fn a_click_on_the_strip_switches_the_loop_or_moves_the_playhead() {
    let (_s, mut h) = setup("cycle-ruler-click", 4.0, (1000.0, 1500.0, false));
    let at = upper(&h, 1250.0);
    click(&mut h, at);
    assert_eq!(locators(&h), (1000.0, 1500.0, true));
    click(&mut h, at);
    assert_eq!(locators(&h), (1000.0, 1500.0, false));
    assert_eq!(h.state().app.position_ms(), 0.0);

    // The loop is painted thinner than the strip, and the strip takes the click below it too.
    place(&mut h, 4.0, (1000.0, 1500.0, true));
    let point = Pos2::new(at.x, h.state().view.drop_geom.timeline.top() + 10.);
    click(&mut h, point);
    assert!(!h.state().app.cycle_enabled());

    place(&mut h, 4.0, (1000.0, 1500.0, false));
    let at = upper(&h, 1748.0);
    click(&mut h, at);
    assert!((h.state().app.position_ms() - 1750.0).abs() < 1e-6, "outside the range, got {}", h.state().app.position_ms());
    assert_eq!(locators(&h), (1000.0, 1500.0, false));
}

#[test]
fn dragging_over_the_strip_sets_the_range_on_release() {
    let (_s, mut h) = setup("cycle-ruler-hold", 4.0, (0.0, 9000.0, false));
    let (from, to) = (upper(&h, 1148.0), upper(&h, 1612.0));
    button(&mut h, from, true, Modifiers::NONE);
    h.step();
    h.input_mut().events.push(Event::PointerMoved(to));
    h.step();
    assert!(h.state().view.ruler_scrubbing, "the held press keeps the lanes and overview out");
    assert_eq!(h.state().app.position_ms(), 0.0, "no seek while the strip is held");
    assert_eq!(locators(&h), (0.0, 9000.0, false), "nothing commits before release");
    button(&mut h, to, false, Modifiers::NONE);
    h.step();
    assert!(!h.state().view.ruler_scrubbing);
    assert_eq!(locators(&h), (1125.0, 1625.0, true));
    assert_eq!(h.state().app.position_ms(), 0.0, "a cycle drag never moves the playhead");

    place(&mut h, 4.0, (0.0, 9000.0, false));
    let (from, to) = (upper(&h, 1612.0), upper(&h, 1148.0));
    drag(&mut h, from, to, Modifiers::NONE);
    assert_eq!(locators(&h), (1625.0, 1125.0, true), "R before L: playback skips 1125..1625");

    place(&mut h, 4.0, (0.0, 9000.0, false));
    let (from, to) = (upper(&h, 1148.0), upper(&h, 1612.0));
    drag(&mut h, from, to, CTRL);
    let (l, r, on) = locators(&h);
    assert!((l - 1148.0).abs() < 0.5 && (r - 1612.0).abs() < 0.5 && on, "Ctrl goes past the snap, got {:?}", (l, r, on));

    // At 0.5 ms per px, a 6 px drag is 3 ms: past the click slop, under the 10 ms minimum.
    place(&mut h, 0.5, (0.0, 9000.0, false));
    let (from, to) = (upper(&h, 100.0), upper(&h, 103.0));
    drag(&mut h, from, to, CTRL);
    assert_eq!(locators(&h), (0.0, 9000.0, false), "a tiny drag is dropped");
}

/// The held drag's preview shows what the release commits: an L flag pulled past R in a loop
/// draws neither a skip range nor a moved L, since the release leaves the range alone.
#[test]
fn dragging_a_flag_moves_only_that_end_and_never_past_the_other() {
    let (_s, mut h) = setup("cycle-ruler-flag-preview", 4.0, (1000.0, 1500.0, true));
    let (from, past) = (upper(&h, 1000.0), upper(&h, 1900.0));
    button(&mut h, from, true, Modifiers::NONE);
    h.step();
    h.input_mut().events.push(Event::PointerMoved(past));
    h.step();
    let s = h.state();
    assert!(s.view.cycle_drag.is_some(), "the flag drag is still held");
    let pointer_x = past.x - s.view.drop_geom.time_left;
    assert_eq!(crate::cycle_ruler::shown_locators(&s.app, &s.view, Some(pointer_x), false), (1000.0, 1500.0, true));
    let inside = upper(&h, 1250.0);
    h.input_mut().events.push(Event::PointerMoved(inside));
    h.step();
    let s = h.state();
    let pointer_x = inside.x - s.view.drop_geom.time_left;
    assert_eq!(crate::cycle_ruler::shown_locators(&s.app, &s.view, Some(pointer_x), false), (1250.0, 1500.0, true), "a move inside the loop still previews");
    button(&mut h, past, false, Modifiers::NONE);
    h.step();
    assert_eq!(locators(&h), (1000.0, 1500.0, true));

    let (from, to) = (upper(&h, 1000.0 + 8.0), upper(&h, 1250.0));
    drag(&mut h, from, to, Modifiers::NONE);
    assert_eq!(locators(&h), (1250.0, 1500.0, true), "only L moves");
}
