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

/// A map at 120 BPM until 2000 ms (1/4 snap = 125 ms), 4 ms per px from 0 ms, with L/R/cycle set.
fn setup(name: &str, ms_per_px: f64, locators: (f64, f64, bool)) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let map = write_tempo_shift_map(&scratch, 1000);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.run_steps(2);
    {
        let native = harness.state_mut();
        native.view.start_ms = 0.0;
        native.view.ms_per_px = ms_per_px;
        native.app.set_snap_options(true, 1, 4, SnapMode::Grid);
        native.app.set_locators(locators.0, locators.1, locators.2);
        native.app.seek(0.0);
    }
    harness.run_steps(1);
    (scratch, harness)
}

fn upper(h: &H, ms: f64) -> Pos2 {
    let s = h.state();
    Pos2::new(s.view.drop_geom.time_left + s.view.x_of(ms), s.view.drop_geom.timeline.top() + 6.0)
}

fn button(h: &mut H, pos: Pos2, pressed: bool, modifiers: Modifiers) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
}

fn drag(h: &mut H, from: Pos2, to: Pos2, modifiers: Modifiers) {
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
fn upper_band_drag_sets_snapped_locators_and_cycle_on() {
    let (_s, mut h) = setup("cycle-ruler-drag", 4.0, (0.0, 9000.0, false));
    let (from, to) = (upper(&h, 1148.0), upper(&h, 1612.0));
    drag(&mut h, from, to, Modifiers::NONE);
    assert_eq!(locators(&h), (1125.0, 1625.0, true));
    assert_eq!(h.state().app.position_ms(), 0.0, "a cycle drag never moves the playhead");
}

#[test]
fn upper_band_reverse_drag_makes_a_skip_range() {
    let (_s, mut h) = setup("cycle-ruler-reverse", 4.0, (0.0, 9000.0, false));
    let (from, to) = (upper(&h, 1612.0), upper(&h, 1148.0));
    drag(&mut h, from, to, Modifiers::NONE);
    assert_eq!(locators(&h), (1625.0, 1125.0, true), "R before L: playback skips 1125..1625");
}

#[test]
fn upper_band_click_inside_range_toggles_cycle() {
    let (_s, mut h) = setup("cycle-ruler-toggle", 4.0, (1000.0, 1500.0, false));
    let at = upper(&h, 1250.0);
    click(&mut h, at);
    assert_eq!(locators(&h), (1000.0, 1500.0, true));
    click(&mut h, at);
    assert_eq!(locators(&h), (1000.0, 1500.0, false));
    assert_eq!(h.state().app.position_ms(), 0.0);
}

#[test]
fn upper_band_click_outside_range_seeks_snapped() {
    let (_s, mut h) = setup("cycle-ruler-seek", 4.0, (1000.0, 1500.0, false));
    let at = upper(&h, 1748.0);
    click(&mut h, at);
    assert!((h.state().app.position_ms() - 1750.0).abs() < 1e-6, "got {}", h.state().app.position_ms());
    assert_eq!(locators(&h), (1000.0, 1500.0, false));
}

#[test]
fn upper_band_press_does_not_scrub_and_commits_only_on_release() {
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
}

#[test]
fn dragging_the_l_flag_moves_only_l() {
    let (_s, mut h) = setup("cycle-ruler-flag", 4.0, (1000.0, 1500.0, true));
    let (from, to) = (upper(&h, 1000.0 + 8.0), upper(&h, 1250.0));
    drag(&mut h, from, to, Modifiers::NONE);
    assert_eq!(locators(&h), (1250.0, 1500.0, true));
}

#[test]
fn a_flag_dragged_onto_the_other_leaves_the_range_alone() {
    let (_s, mut h) = setup("cycle-ruler-flag-stop", 4.0, (1000.0, 1500.0, true));
    let (from, to) = (upper(&h, 1000.0), upper(&h, 1900.0));
    drag(&mut h, from, to, Modifiers::NONE);
    assert_eq!(locators(&h), (1000.0, 1500.0, true));
}

#[test]
fn ctrl_drag_bypasses_snap() {
    let (_s, mut h) = setup("cycle-ruler-ctrl", 4.0, (0.0, 9000.0, false));
    let (from, to) = (upper(&h, 1148.0), upper(&h, 1612.0));
    drag(&mut h, from, to, CTRL);
    let (l, r, on) = locators(&h);
    assert!((l - 1148.0).abs() < 0.5 && (r - 1612.0).abs() < 0.5 && on, "got {:?}", (l, r, on));
}

#[test]
fn a_tiny_ctrl_drag_is_dropped() {
    // At 0.5 ms per px, a 6 px drag is 3 ms: past the click slop, under the 10 ms minimum.
    let (_s, mut h) = setup("cycle-ruler-tiny", 0.5, (0.0, 9000.0, false));
    let (from, to) = (upper(&h, 100.0), upper(&h, 103.0));
    drag(&mut h, from, to, CTRL);
    assert_eq!(locators(&h), (0.0, 9000.0, false));
}
