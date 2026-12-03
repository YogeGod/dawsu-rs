//! Headless checks for the Cubase-style corner sliders (P2-02 S3): the time-zoom strip beside the
//! overview (`Zoom out`, `Time zoom`, `Zoom in`, `Fit`), the `Lane height` slider on the lanes'
//! right edge, and that the status bar and the ruler row no longer carry zoom controls.

use super::fix04_follow_and_snap::write_tempo_shift_map;
use super::{CRAMPED_SIZE, build_harness, build_harness_with_size, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui::{Event, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn opened(scratch: &Scratch) -> (std::path::PathBuf, Harness<'static, crate::Native>) {
    let map = write_tempo_shift_map(scratch, 1000);
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, map.clone());
    harness.run_steps(2);
    {
        let native = harness.state_mut();
        native.view.start_ms = 2000.0;
        native.view.ms_per_px = 4.0;
    }
    harness.run_steps(2);
    (map, harness)
}

fn click(harness: &mut Harness<'_, crate::Native>, pt: Pos2) {
    harness.input_mut().events.push(Event::PointerMoved(pt));
    harness.step();
    harness.input_mut().events.push(Event::PointerButton { pos: pt, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.step();
    harness.input_mut().events.push(Event::PointerButton { pos: pt, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    harness.run_steps(2);
}

fn span_ms(native: &crate::Native) -> f64 {
    f64::from(native.view.drop_geom.timeline.right() - native.view.drop_geom.time_left) * native.view.ms_per_px
}

#[test]
fn time_zoom_slider_zooms_and_fit_fits() {
    let scratch = Scratch::new("p2-02-time-zoom");
    let (_, mut harness) = opened(&scratch);
    let slider = harness.get_by_label("Time zoom").rect();

    // A click near the right end zooms in.
    click(&mut harness, Pos2::new(slider.right() - 8.0, slider.center().y));
    let zoomed_in = harness.state().view.ms_per_px;
    assert!(zoomed_in < 1.0, "the slider's right end zooms in, got {zoomed_in} ms/px");

    // − and + step by the old ruler buttons' factor.
    harness.get_by_label("Zoom out").click();
    harness.run_steps(2);
    assert!((harness.state().view.ms_per_px / zoomed_in - 1.25).abs() < 1e-6, "Zoom out steps x1.25");
    harness.get_by_label("Zoom in").click();
    harness.run_steps(2);
    assert!((harness.state().view.ms_per_px / zoomed_in - 1.0).abs() < 1e-6, "Zoom in steps back x0.8");

    // The left end stops at the song-end cap (FIX-05).
    click(&mut harness, Pos2::new(slider.left() + 2.0, slider.center().y));
    let duration = harness.state().app.duration_ms().max(1000.0);
    let span = span_ms(harness.state());
    assert!(harness.state().view.ms_per_px > 4.0, "the slider's left end zooms out");
    assert!(span <= duration + 1000.0 + 1e-6, "no wider than -1000 ms..song end ({:.0} ms), span {span:.0} ms", duration + 1000.0);

    // Fit shows the whole difficulty.
    harness.state_mut().view.ms_per_px = 0.5;
    harness.run_steps(2);
    harness.get_by_label("Fit").click();
    harness.run_steps(3);
    let fitted = harness.state().view.ms_per_px;
    assert!(fitted > 0.5, "Fit zooms out from a close zoom, got {fitted}");
    assert_eq!(harness.state().view.start_ms, 0.0, "Fit starts at the song start");
    let span = span_ms(harness.state());
    assert!(span >= duration * 0.98, "Fit shows the whole song ({duration:.0} ms), span {span:.0} ms");
    assert!(span <= duration + 1000.0 + 1e-6, "Fit stays within the cap");

}

#[test]
fn lane_height_slider_sets_row_height() {
    let scratch = Scratch::new("p2-02-lane-height");
    let (map, mut harness) = opened(&scratch);
    let slider = harness.get_by_label("Lane height").rect();
    click(&mut harness, Pos2::new(slider.center().x, slider.top() + 2.0));
    assert!(harness.state().app.row_height() >= 60.0, "near the top: tall lanes, got {}", harness.state().app.row_height());
    click(&mut harness, Pos2::new(slider.center().x, slider.bottom() - 2.0));
    let short = harness.state().app.row_height();
    assert!((20.0..=25.0).contains(&short), "near the bottom: short lanes, clamped at 20, got {short}");

    // The height is saved with the project and comes back when the map opens again.
    harness.state_mut().app.save_session().unwrap();
    drop(harness);
    let mut reopened = build_harness(&scratch);
    open_copied_map(&mut reopened, map);
    assert_eq!(reopened.state().app.row_height(), short, "the lane height is saved with the project");
}

#[test]
fn status_bar_and_ruler_row_have_no_zoom_controls() {
    let scratch = Scratch::new("p2-02-no-old-zoom");
    let (_, harness) = opened(&scratch);
    assert!(harness.query_by_label("Time zoom").is_some(), "the corner strip is drawn");
    assert_eq!(harness.query_all_by_label("Fit").count(), 1, "only the corner strip's Fit (the status bar's is gone)");
    for old in ["Timeline zoom", "Fit all", "Zoom in (H)", "Zoom out (G)", "Shorter lanes", "Taller lanes"] {
        assert!(harness.query_by_label(old).is_none(), "old zoom control still drawn: {old}");
    }
}

/// The lane-height slider stays inside the lanes with room for the scroll bar above it, at the
/// default and cramped sizes, and on short lanes (a short window with a tall song row) it shrinks
/// or hides rather than spilling over the song row or the overview (plan risk row for S3).
#[test]
fn lane_slider_stays_inside_the_lanes_at_small_sizes() {
    let scratch = Scratch::new("p2-02-slider-overlap");
    let map = write_tempo_shift_map(&scratch, 1000);
    for (size, song_h) in [(None, None), (Some(CRAMPED_SIZE), None), (Some(vec2(1024.0, 480.0)), Some(220.0))] {
        let mut harness = match size {
            Some(size) => build_harness_with_size(&scratch, size),
            None => build_harness(&scratch),
        };
        open_copied_map(&mut harness, map.clone());
        if let Some(h) = song_h {
            harness.state_mut().view.song_height = h;
        }
        harness.run_steps(3);
        let lanes = harness.state().view.drop_geom.outer;
        let strip = harness.get_by_label("Time zoom").rect();
        assert!(!lanes.intersects(strip), "{size:?}: the time strip sits in the overview row, below the lanes");
        match harness.query_by_label("Lane height") {
            Some(node) => {
                let slider = node.rect();
                assert!(lanes.expand(0.5).contains_rect(slider), "{size:?}: slider {slider:?} spills out of the lanes {lanes:?}");
                assert!(slider.top() - lanes.top() >= 28.0, "{size:?}: the scroll bar keeps 28 px above the slider");
            }
            None => assert!(lanes.height() < 60.0, "{size:?}: the slider hides only on very short lanes ({lanes:?})"),
        }
    }
}

/// G/H and View › Zoom in/out zoom the timeline by the corner strip's steps (×1.25 / ×0.8).
/// Before, they changed a zoom value the timeline never read.
#[test]
fn zoom_keys_and_menu_zoom_the_timeline() {
    let scratch = Scratch::new("p2-02-gh-zoom");
    let (_, mut harness) = opened(&scratch);
    let before = harness.state().view.ms_per_px;
    harness.key_press(eframe::egui::Key::H);
    harness.run_steps(2);
    let zoomed_in = harness.state().view.ms_per_px;
    assert!((zoomed_in / before - 0.8).abs() < 1e-6, "H zooms in x0.8: {before} -> {zoomed_in}");
    harness.key_press(eframe::egui::Key::G);
    harness.run_steps(2);
    assert!((harness.state().view.ms_per_px / before - 1.0).abs() < 1e-6, "G zooms back out x1.25");
    super::click_menu_item(&mut harness, "View", "Zoom in");
    assert!((harness.state().view.ms_per_px / before - 0.8).abs() < 1e-6, "View > Zoom in zooms in");
}
