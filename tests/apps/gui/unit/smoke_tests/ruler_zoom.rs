//! Headless `egui_kittest` checks for the lower ruler's vertical-drag zoom (P2-03 S3): the first
//! 4 px of motion decide the gesture, up or down zooms around the press point (down zooms in)
//! without moving the playhead, sideways scrubs as FIX-04 does, and the song row still seeks on
//! the press itself.

use super::fix04_follow_and_snap::write_tempo_shift_map;
use super::{build_harness_with_size, open_copied_map};
use dawsu_editor::tempo::SnapMode;
use dawsu_test_support::Scratch;
use eframe::egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;

type H = Harness<'static, crate::Native>;

fn setup(name: &str) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let map = write_tempo_shift_map(&scratch, 1000);
    let mut harness = build_harness_with_size(&scratch, super::DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut harness, map);
    harness.run_steps(2);
    {
        let native = harness.state_mut();
        native.view.start_ms = 0.0;
        native.view.ms_per_px = 4.0;
        native.app.set_snap_options(true, 1, 4, SnapMode::Grid);
        native.app.seek(0.0);
    }
    harness.run_steps(1);
    (scratch, harness)
}

/// A point at `ms` on the lower ruler (30 px into the 40 px ruler).
fn lower(h: &H, ms: f64) -> Pos2 {
    let s = h.state();
    Pos2::new(s.view.drop_geom.time_left + s.view.x_of(ms), s.view.drop_geom.timeline.top() + 30.0)
}

fn button(h: &mut H, pos: Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
}

/// Press at `from`, move by `dy` in `steps` frames, release.
fn vertical_drag(h: &mut H, from: Pos2, dy: f32, steps: u32) -> Pos2 {
    button(h, from, true);
    h.step();
    let mut at = from;
    for _ in 0..steps {
        at.y += dy / steps as f32;
        h.input_mut().events.push(Event::PointerMoved(at));
        h.step();
    }
    button(h, at, false);
    h.step();
    at
}

/// The time under screen `x` now.
fn time_at(h: &H, x: f32) -> f64 {
    let s = h.state();
    s.view.ms_of(x - s.view.drop_geom.time_left)
}

#[test]
fn a_vertical_drag_zooms_around_the_press_and_never_moves_the_playhead() {
    let (_s, mut h) = setup("ruler-zoom-in");
    let press = lower(&h, 3000.0);
    vertical_drag(&mut h, press, 60.0, 3);
    let ms_per_px = h.state().view.ms_per_px;
    assert!(ms_per_px < 4.0 * 0.7, "dragging down 60 px must zoom in, ms/px = {ms_per_px}");
    assert!((time_at(&h, press.x) - 3000.0).abs() <= ms_per_px, "the time under the press stays put");
    assert_eq!(h.state().app.position_ms(), 0.0, "a zoom drag never moves the playhead");
    assert!(!h.state().view.ruler_scrubbing);

    // Each drag starts from the same view, past the double-click time.
    let reset = |h: &mut H| {
        let view = &mut h.state_mut().view;
        (view.start_ms, view.ms_per_px) = (0.0, 4.0);
        h.run_steps(30);
    };
    reset(&mut h);
    let press = lower(&h, 3000.0);
    let bottom = h.state().view.drop_geom.timeline.bottom() - 4.0;
    vertical_drag(&mut h, press, bottom - press.y, 6);
    let ms_per_px = h.state().view.ms_per_px;
    assert!((time_at(&h, press.x) - 3000.0).abs() <= ms_per_px.max(1.0), "down into the overview, only the zoom anchor moves the view");
    assert_eq!(h.state().app.position_ms(), 0.0);

    reset(&mut h);
    let press = lower(&h, 3000.0);
    vertical_drag(&mut h, press, -2000.0, 4);
    let s = h.state();
    let width = s.view.drop_geom.timeline.right() - s.view.drop_geom.time_left;
    let cap = crate::timeline::View::zoom_out_cap(s.app.duration_ms(), width);
    assert!(s.view.ms_per_px > 4.0, "dragging up zooms out");
    assert!(s.view.ms_per_px <= cap + 1e-9, "{} must not pass the cap {cap}", s.view.ms_per_px);
}

#[test]
fn a_sideways_drag_scrubs_without_zooming_and_the_song_row_seeks_on_the_press() {
    let (_s, mut h) = setup("ruler-zoom-horizontal");
    let (from, to) = (lower(&h, 1148.0), lower(&h, 1612.0));
    button(&mut h, from, true);
    h.step();
    h.input_mut().events.push(Event::PointerMoved(to));
    h.step();
    button(&mut h, to, false);
    h.step();
    assert_eq!(h.state().view.ms_per_px, 4.0);
    assert!((h.state().app.position_ms() - 1625.0).abs() < 1e-6, "got {}", h.state().app.position_ms());

    h.run_steps(30);
    let mut at = lower(&h, 1148.0);
    at.y = h.state().view.drop_geom.timeline.top() + crate::timeline::RULER_H + 8.0;
    button(&mut h, at, true);
    h.step();
    assert!((h.state().app.position_ms() - 1125.0).abs() < 1e-6, "got {}", h.state().app.position_ms());
    button(&mut h, at, false);
    h.step();
}

#[test]
fn live_ruler_holds_preview_until_release_without_moving_audio() {
    let (_s, mut h) = setup("ruler-sync-preview");
    h.state_mut().app.set_live_sync_synced_for_tests(true, false);
    h.run_steps(2);
    assert!(h.state().app.live_sync_osu_scroll_active());
    let (from, to) = (lower(&h, 1148.), lower(&h, 1612.));
    button(&mut h, from, true);
    h.step();
    h.input_mut().events.push(Event::PointerMoved(to));
    h.step();
    let preview = h.state().view.last_scrub_ms.expect("pointer preview");
    assert!(preview > 0.);
    h.run_steps(24);
    assert!(h.state().app.live_sync_osu_scroll_active());
    assert_eq!(h.state().view.last_scrub_ms, Some(preview));
    assert_eq!(h.state().app.position_ms(), 0.);
    button(&mut h, to, false);
    h.step();
    assert_eq!(h.state().app.position_ms(), preview);
    assert!(!h.state().view.ruler_scrubbing);
}
