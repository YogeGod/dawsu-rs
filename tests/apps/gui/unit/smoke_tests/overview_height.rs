use super::{click_at, drag, zoom_sliders::opened};
use crate::tour_targets::{self, TourTarget};
use dawsu_test_support::Scratch;
use eframe::egui::{PointerButton, Rect, vec2};
use egui_kittest::Harness;

fn overview(h: &Harness<'_, crate::Native>) -> Rect {
    // The tour target includes the status bar below the timeline.
    let mut rect = h.state().view.drop_geom.timeline;
    rect.min.y = tour_targets::get(&h.ctx, TourTarget::OverviewAndStatus).expect("Objects overview").top();
    rect
}

#[test]
fn lane_hover_links_the_header_grid_and_overview_without_selecting() {
    use eframe::egui::{Event, Shape, pos2};
    let scratch = Scratch::new("lane-hover");
    let (_, mut h) = opened(&scratch);
    let band = overview(&h);
    // The clap is the second lane to sound but the fourth row in the main editor.
    let lane = h.state().lanes.overview[0].2[1];
    assert_ne!(h.state().app.active_lane(), lane);
    let header = h.state().view.header_rects.iter().find(|(i, _)| h.state().lanes.rows[*i].members.contains(&lane)).unwrap().1;
    let grid = header.right_center() + vec2(100., 0.);
    let mini = pos2(grid.x, band.top() + 23.);
    let before = h.state().app.view_state_token();
    for pos in [grid, header.center(), mini, pos2(grid.x, band.top() + 7.)] {
        h.input_mut().events.push(Event::PointerMoved(pos));
        h.step();
        let lit = pos.y != band.top() + 7.;
        let highlights: Vec<_> = h
            .output()
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r)
                    if r.fill.a() > 0
                        && r.fill.a() < 255
                        && r.rect.contains(grid)
                        && r.rect.contains(header.center())
                        && r.rect.height() <= header.height() + 1. =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(highlights.len(), usize::from(lit), "row highlight at {pos:?}");
        let guide = h.output().shapes.iter().any(|s| {
            matches!(&s.shape, Shape::LineSegment {points: [a,b], ..}
            if a.x <= mini.x && b.x >= mini.x && (a.y - mini.y).abs() < 0.1 && a.y == b.y)
        });
        assert_eq!(guide, lit, "overview guide at {pos:?}");
        assert_eq!(h.state().app.view_state_token(), before);
        if pos == grid {
            super::project_file::shoot(&mut h, "lane-hover");
        }
    }
}

#[test]
fn objects_overview_top_edge_resizes_and_double_click_restores_45_points() {
    let scratch = Scratch::new("objects-overview-height");
    let (_, mut h) = opened(&scratch);
    let transport = |n: &crate::Native| (n.app.position_ms(), n.view.start_ms, n.view.ms_per_px);
    let before = transport(h.state());
    let initial = overview(&h);
    assert!((initial.height() - 45.0).abs() < 0.5);

    let edge = initial.center_top();
    drag(&mut h, PointerButton::Primary, edge, edge - vec2(0.0, 32.0));
    let tall = overview(&h);
    assert!(tall.height() > initial.height(), "dragging up should grow the overview: {initial:?} -> {tall:?}");
    assert_eq!(transport(h.state()), before);
    assert!(!h.state().app.is_dirty());

    let edge = tall.center_top();
    drag(&mut h, PointerButton::Primary, edge, edge + vec2(0.0, 52.0));
    let short = overview(&h);
    assert!(short.height() < initial.height(), "dragging down should shrink below the default: {tall:?} -> {short:?}");
    assert_eq!(transport(h.state()), before);
    assert!(!h.state().app.is_dirty());

    click_at(&mut h, short.center_top(), 2);
    assert_eq!(overview(&h), initial);
    assert_eq!(transport(h.state()), before);
    assert!(!h.state().app.is_dirty());

    // A click inside the overview still pans the timeline.
    let inside = eframe::egui::pos2(h.state().view.drop_geom.time_left + 30.0, initial.center().y);
    click_at(&mut h, inside, 1);
    assert_ne!(h.state().view.start_ms, before.1);
    assert_eq!(overview(&h), initial);

    // A smaller window and a click there keep the chosen height. The pause keeps that click from
    // being the second of a double-click.
    h.run_steps(60);
    let edge = overview(&h).center_top();
    drag(&mut h, PointerButton::Primary, edge, edge - vec2(0., 130.));
    let preferred = overview(&h).height();
    h.set_size(vec2(1500., 500.));
    h.run_steps(3);
    let smaller = overview(&h);
    assert!(smaller.height() < preferred);
    click_at(&mut h, smaller.center_top(), 1);
    h.set_size(super::DEFAULT_SIZE);
    h.run_steps(3);
    assert_eq!(overview(&h).height(), preferred, "a click in a small window lost the chosen height");
}
