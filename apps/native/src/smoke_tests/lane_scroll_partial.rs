//! Headless `egui_kittest` check: the lanes scroll pixel by pixel. A lane partly scrolled out of
//! view at the top or the bottom is still drawn (header and row), clipped to the lanes' viewport.

use super::fix04_follow_and_snap::write_tempo_shift_map;
use super::{build_harness_with_size, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui;

#[test]
fn half_scrolled_top_and_bottom_lanes_are_still_drawn() {
    let scratch = Scratch::new("lane-scroll-partial");
    let map = write_tempo_shift_map(&scratch, 1000);
    // A short window, so the lanes are taller than their space and scroll.
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1280.0, 560.0));
    open_copied_map(&mut harness, map);
    harness.run_steps(3);
    let row_h = harness.state().view.drop_geom.row_h;
    assert!(row_h > 0.0, "the timeline must lay out lane rows");
    // Scroll so the first lane (after any sample-set folder rows) is half out of view at the top.
    let first_lane = harness.state().lanes.header.iter().position(|h| matches!(h, crate::lanes::HeaderRow::Lane(_))).expect("the map has a lane");
    let scroll = (first_lane as f32 + 0.5) * row_h;
    harness.state_mut().view.row_scroll = scroll;
    harness.run_steps(3);
    let view = &harness.state().view;
    assert!((view.row_scroll - scroll).abs() < 0.01, "the lanes must scroll to {scroll} (max scroll too small?), row_scroll={}", view.row_scroll);
    let lanes_top = view.drop_geom.rows_top + view.row_scroll;
    let lanes_bottom = view.drop_geom.outer.bottom();
    let rects: Vec<egui::Rect> = view.header_rects.iter().map(|(_, r)| *r).collect();
    assert!(
        rects.iter().any(|r| r.top() < lanes_top - 1.0 && r.bottom() > lanes_top + 1.0),
        "the lane half scrolled off the top must still be drawn, clipped (lanes top {lanes_top}, headers {rects:?})"
    );
    let fully_shown = rects.iter().filter(|r| r.top() >= lanes_top - 0.5 && r.bottom() <= lanes_bottom + 0.5).count();
    let crossing_bottom = rects.iter().any(|r| r.top() < lanes_bottom - 1.0 && r.bottom() > lanes_bottom + 1.0);
    // Either a lane crosses the bottom edge (drawn, clipped) or the Add lane row is the one that does.
    let header_len = harness.state().lanes.header.len();
    let below_last_lane = view.drop_geom.rows_top + header_len as f32 * row_h;
    assert!(
        crossing_bottom || below_last_lane < lanes_bottom,
        "the lane half scrolled off the bottom must still be drawn (lanes bottom {lanes_bottom}, {fully_shown} whole, headers {rects:?})"
    );
}
