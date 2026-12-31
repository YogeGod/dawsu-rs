use super::*;

/// Transforms `(time_ms, original_value)` items, sorted by time, over their time span and mean.
fn apply_transform(items: &[(f64, i32)], mode: TransformMode, delta_v: f64, bounds: ValueBounds) -> Vec<i32> {
    let (t_min, t_max) = (items[0].0, items[items.len() - 1].0);
    let mean = selection_mean(items.iter().map(|&(_, v)| v), bounds);
    items.iter().map(|&(t, v)| transform_value(v, normalized_u(t, t_min, t_max), mean, mode, delta_v, bounds)).collect()
}

#[test]
fn handle_slot_alt_pairing_matches_cubase_layout() {
    assert_eq!(HandleSlot::TopLeft.mode(false), TransformMode::TiltLeft);
    assert_eq!(HandleSlot::TopLeft.mode(true), TransformMode::CompressLeft);
    assert_eq!(HandleSlot::TopCenterLeft.mode(false), TransformMode::ScaleVertically);
    assert_eq!(HandleSlot::TopCenterLeft.mode(true), TransformMode::ScaleVertically);
    assert_eq!(HandleSlot::TopCenterRight.mode(false), TransformMode::MoveVertically);
    assert_eq!(HandleSlot::TopRight.mode(false), TransformMode::TiltRight);
    assert_eq!(HandleSlot::TopRight.mode(true), TransformMode::CompressRight);
    assert_eq!(HandleSlot::BottomRight.mode(false), TransformMode::ScaleAroundAbsoluteCenter);
    assert_eq!(HandleSlot::BottomRight.mode(true), TransformMode::ScaleAroundRelativeCenter);
}

#[test]
fn tilt_left_and_tilt_right_anchor_opposite_ends() {
    let items = [(0.0, 60), (500.0, 60), (1000.0, 60)];
    let left_up = apply_transform(&items, TransformMode::TiltLeft, 20.0, ValueBounds::HITSOUNDS);
    assert_eq!(left_up, vec![80, 70, 60]);

    let right_down = apply_transform(&items, TransformMode::TiltRight, -20.0, ValueBounds::HITSOUNDS);
    assert_eq!(right_down, vec![60, 50, 40]);
}

#[test]
fn compress_left_and_right_weight_dynamics_around_mean() {
    // Mean = 60. Dragging down by half range (-47.5) -> scale_factor = 0.0 (flat at anchor side).
    let items = [(0.0, 80), (500.0, 40), (1000.0, 60)];
    let comp_l = apply_transform(&items, TransformMode::CompressLeft, -47.5, ValueBounds::HITSOUNDS);
    // u=0 -> weight 1.0 -> collapses to mean 60; u=0.5 -> weight 0.5 -> halfway (50); u=1.0 -> unchanged (60).
    assert_eq!(comp_l, vec![60, 50, 60]);

    let items2 = [(0.0, 60), (500.0, 40), (1000.0, 80)];
    let comp_r = apply_transform(&items2, TransformMode::CompressRight, -47.5, ValueBounds::HITSOUNDS);
    assert_eq!(comp_r, vec![60, 50, 60]);
}

#[test]
fn scale_vertically_move_vertically_and_center_modes_match_spec() {
    let items = [(0.0, 40), (1000.0, 80)];
    // Move +15
    assert_eq!(apply_transform(&items, TransformMode::MoveVertically, 15.0, ValueBounds::HITSOUNDS), vec![55, 95]);
    // Scale vertically by +half_range -> f = 2.0 -> 80, 100 (clamped)
    assert_eq!(apply_transform(&items, TransformMode::ScaleVertically, 47.5, ValueBounds::HITSOUNDS), vec![80, 100]);
    // Relative center (mean = 60): f = 0.0 -> both collapse to 60
    assert_eq!(apply_transform(&items, TransformMode::ScaleAroundRelativeCenter, -47.5, ValueBounds::HITSOUNDS), vec![60, 60]);
    // Absolute center (52.5): f = 0.0 -> both collapse to 52 (round_ties_even of 52.5 = 52)
    assert_eq!(apply_transform(&items, TransformMode::ScaleAroundAbsoluteCenter, -47.5, ValueBounds::HITSOUNDS), vec![52, 52]);
}

#[test]
fn preserves_silent_zero_and_r15_subfloor_and_handles_edge_cases() {
    // Silent 0% stays 0%; 3% sub-floor never pushed below 3%; normal 50% floors at 5%.
    let items = [(1000.0, 0), (1000.0, 3), (1000.0, 50)];
    // Equal timestamps (span == 0) -> u = 0.5, no NaN/panic.
    let down = apply_transform(&items, TransformMode::MoveVertically, -80.0, ValueBounds::HITSOUNDS);
    assert_eq!(down, vec![0, 3, 5]);

    // NaN and Inf delta_v keep original values intact.
    assert_eq!(apply_transform(&items, TransformMode::TiltLeft, f64::NAN, ValueBounds::HITSOUNDS), vec![0, 3, 50]);
    assert_eq!(apply_transform(&items, TransformMode::ScaleVertically, f64::INFINITY, ValueBounds::HITSOUNDS), vec![0, 3, 50]);

    // Keysounds bounds clamp cleanly to 1..=127 around abs_center 64.
    let ks_items = [(0.0, 20), (500.0, 120)];
    assert_eq!(apply_transform(&ks_items, TransformMode::MoveVertically, 30.0, ValueBounds::KEYSOUNDS), vec![50, 127]);
    assert_eq!(apply_transform(&ks_items, TransformMode::MoveVertically, -40.0, ValueBounds::KEYSOUNDS), vec![1, 80]);
    assert_eq!(apply_transform(&ks_items, TransformMode::ScaleAroundAbsoluteCenter, -63.0, ValueBounds::KEYSOUNDS), vec![64, 64]);
}

#[test]
fn hud_readout_formats_deltas_and_multipliers() {
    assert_eq!(hud_readout(TransformMode::TiltLeft, -26.0, ValueBounds::HITSOUNDS, "%"), "Tilt Left  −26%");
    assert_eq!(hud_readout(TransformMode::MoveVertically, 12.0, ValueBounds::KEYSOUNDS, ""), "Move  +12");
    assert_eq!(hud_readout(TransformMode::ScaleAroundRelativeCenter, 0.0, ValueBounds::HITSOUNDS, "%"), "Rel Center  ×1.00");
}
