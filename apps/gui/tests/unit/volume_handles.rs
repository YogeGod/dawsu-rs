use super::*;

#[test]
fn wide_and_narrow_geometry_have_non_overlapping_pills_inside_lane() {
    let lane = Rect::from_min_max(Pos2::new(200.0, 500.0), Pos2::new(1000.0, 660.0));
    let wide_bars = [Bar { id: 0, ms: 1000.0, value: 60, selected: true }, Bar { id: 1, ms: 2000.0, value: 80, selected: true }];
    let g = OverlayGeometry::compute(lane, &wide_bars, |ms| 200.0 + (ms / 5.0) as f32).unwrap();
    assert!(!g.narrow);
    assert!(g.rail_rect.is_none());
    for i in 0..5 {
        for j in (i + 1)..5 {
            assert!(!g.pill_hit_rect(i).intersects(g.pill_hit_rect(j)), "wide pills {i} and {j} overlap");
        }
    }

    let narrow_bars = [Bar { id: 0, ms: 10.0, value: 60, selected: true }, Bar { id: 1, ms: 50.0, value: 80, selected: true }];
    let ng = OverlayGeometry::compute(lane, &narrow_bars, |ms| 200.0 + (ms / 5.0) as f32).unwrap();
    assert!(ng.narrow);
    let rail = ng.rail_rect.unwrap();
    assert!(rail.left() >= lane.left() + 3.9);
    assert!(rail.right() <= lane.right() - 3.9);
    assert_eq!(ng.box_rect.top(), lane.top() + 28.0);
    for i in 0..5 {
        assert!(rail.contains(ng.pill_centers[i]));
        for j in (i + 1)..5 {
            assert!(!ng.pill_visual_rect(i).intersects(ng.pill_visual_rect(j)), "narrow pills {i} and {j} overlap");
        }
    }
}

#[test]
fn t12_inverted_volume_lane_hides_handles() {
    let bars = [Bar { id: 0, ms: 100.0, value: 60, selected: true }, Bar { id: 1, ms: 500.0, value: 80, selected: true }];
    let lane = Rect::from_min_max(Pos2::new(300., 0.), Pos2::new(200., 160.));
    assert!(OverlayGeometry::compute(lane, &bars, |ms| ms as f32).is_none());
}

#[test]
fn short_lane_and_single_selection_hide_handles() {
    let short_lane = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(800.0, 40.0));
    let bars = [Bar { id: 0, ms: 100.0, value: 60, selected: true }, Bar { id: 1, ms: 500.0, value: 80, selected: true }];
    assert!(OverlayGeometry::compute(short_lane, &bars, |ms| ms as f32).is_none());

    let normal_lane = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(800.0, 160.0));
    let single = [Bar { id: 0, ms: 100.0, value: 60, selected: true }];
    assert!(OverlayGeometry::compute(normal_lane, &single, |ms| ms as f32).is_none());
}

#[test]
fn unclamped_delta_v_works_past_lane_edges() {
    let d_up = delta_v_from_drag(520.0, 441.5, 160.0, ValueBounds::HITSOUNDS);
    assert!((d_up - 47.5).abs() < 0.05, "dragging up half lane = +47.5%, got {d_up}");
    let d_above = delta_v_from_drag(520.0, 363.0, 160.0, ValueBounds::HITSOUNDS);
    assert!(d_above > 90.0, "dragging above lane top stays unclamped: {d_above}");
}

#[test]
fn push_timeline_actions_preserves_negative_marquee_times() {
    let mut actions = Vec::new();
    push_timeline_actions(
        vec![Event::MarqueeSelect { x_lo: 10.0, x_hi: 50.0, additive: false, scope_rows: vec![0] }],
        &[0],
        |x| -500.0 + f64::from(x) * 5.0,
        &mut actions,
    );
    assert_eq!(actions, vec![crate::timeline::Action::VolumeMarquee { from_ms: -450.0, to_ms: -250.0, rows: vec![0], additive: false }]);
}
