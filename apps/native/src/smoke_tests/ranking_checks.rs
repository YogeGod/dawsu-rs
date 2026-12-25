use super::*;
#[test]
fn ranking_checks_on_copy() {
    let s = Scratch::new("rc-live");
    let mut h = build_harness(&s);
    let (path, _) = copy_synthetic_multi_diff(&s);
    open_copied_map(&mut h, path);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(3);
    if h.state().zones.right_zone.is_none() {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Side Panel").click();
        h.run_steps(3);
    }
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Difficulty").click();
    step_until(&mut h, Duration::from_secs(60), |n| n.inspector.checks.live_rc_report().is_some());
    h.run_steps(2);
    h.get_by_label("Ranking Criteria");
    h.get_by_label("Verify with Mapset Verifier");
    let first = h.state().inspector.checks.live_rc_report().unwrap();
    assert!(std::sync::Arc::ptr_eq(&first, &h.state().inspector.checks.live_rc_report().unwrap()));
    assert!(!h.state().app.is_dirty());
    let lane = h.state().lanes.rows[0].scene_row;
    assert!(h.state_mut().app.toggle_step_hit(lane, 3000.0));
    step_until(&mut h, Duration::from_secs(15), |n| {
        n.inspector.checks.live_rc_report().is_some_and(|report| !std::sync::Arc::ptr_eq(&first, &report)) && !n.inspector.checks.checking()
    });
    h.run_steps(2);
    h.get_by_label("Save first. Mapset Verifier reads the files on disk.");
    assert!(h.state().app.is_dirty());
}
