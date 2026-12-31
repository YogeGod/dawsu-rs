use super::*;

fn rows(r: &[(usize, Vec<f64>, Vec<bool>)]) -> impl Iterator<Item = (usize, &[f64], &[bool])> + Clone {
    r.iter().map(|(row, h, s)| (*row, h.as_slice(), s.as_slice()))
}

#[test]
fn a_placed_hit_pops_for_120_ms_then_stops() {
    let mut m = HitMotion::default();
    let before = vec![(0, vec![100.0, 500.0], vec![false, false])];
    m.observe(rows(&before), 1.0, true);
    assert!(!m.is_active(), "the first scene only seeds the diff");
    let after = vec![(0, vec![100.0, 300.0, 500.0], vec![false, true, false])];
    m.observe(rows(&after), 1.0, true);
    assert!(m.tick(1.0, false), "the new hit pops");
    let (scale, alpha) = m.pop(0, 300.0).expect("pop at 300 ms");
    assert!(scale >= 1. && alpha == 1., "full size and visible on first paint: {scale} {alpha}");
    assert_eq!(m.pop(0, 100.0), None, "untouched hits do not pop");
    assert!(m.tick(1.06, false));
    let (mid, _) = m.pop(0, 300.0).unwrap();
    assert!(mid > scale && mid < 1.06, "grows with a slight overshoot at most: {mid}");
    assert!(!m.tick(1.0 + POP_SECS, false), "stops after 120 ms, so the repaints stop too");
    assert_eq!(m.pop(0, 300.0), None);
}

#[test]
fn reduce_motion_records_nothing_and_clears_running_pops() {
    let mut m = HitMotion::default();
    let before = vec![(0, vec![100.0], vec![false])];
    let after = vec![(0, vec![100.0, 300.0], vec![false, false])];
    m.observe(rows(&before), 0.0, false);
    m.observe(rows(&after), 0.0, false);
    assert!(!m.tick(0.0, false), "animate=false (Reduce motion) records no pop");
    m.observe(rows(&before), 0.0, true);
    m.observe(rows(&after), 0.0, true);
    assert!(m.tick(0.01, false));
    assert!(!m.tick(0.02, true), "turning Reduce motion on stops it at once");
}

#[test]
fn a_drag_glides_the_selection_and_does_not_pop() {
    let mut m = HitMotion::default();
    let a = vec![(0, vec![100.0, 400.0, 900.0], vec![false, true, true])];
    let b = vec![(0, vec![100.0, 525.0, 1025.0], vec![false, true, true])];
    m.observe(rows(&a), 2.0, true);
    m.observe(rows(&b), 2.0, true);
    assert_eq!(m.pop(0, 525.0), None, "a move is not a placement");
    assert!(m.tick(2.0, false));
    assert!((m.follow_offset_ms() - 125.0).abs() < 1e-6, "starts at the old place");
    m.tick(2.045, false);
    let mid = m.follow_offset_ms();
    assert!(mid > 0.0 && mid < 125.0, "{mid}");
    assert!(!m.tick(2.0 + FOLLOW_SECS, false));
    assert_eq!(m.follow_offset_ms(), 0.0);
}

#[test]
fn selecting_another_hit_does_not_glide() {
    let mut m = HitMotion::default();
    m.observe(rows(&[(0, vec![100.0, 400.0], vec![true, false])]), 0.0, true);
    m.observe(rows(&[(0, vec![100.0, 400.0], vec![false, true])]), 0.0, true);
    assert!(!m.tick(0.0, false), "only a move glides, not a new selection");
}

#[test]
fn bulk_changes_and_new_rows_do_not_pop() {
    let mut m = HitMotion::default();
    let a = vec![(0, vec![0.0], vec![false])];
    m.observe(rows(&a), 0.0, true);
    let many = vec![(0, (0..40).map(|i| i as f64 * 10.0).collect(), vec![false; 40]), (7, vec![5.0], vec![false])];
    m.observe(rows(&many), 0.0, true);
    assert!(!m.tick(0.0, false), "a paste of 39 hits and a new row stay still");
}

#[test]
fn a_fast_stroke_keeps_at_most_32_pops_without_growing() {
    let mut m = HitMotion::default();
    let mut hits = vec![0.0];
    m.observe(rows(&[(0, hits.clone(), vec![false])]), 0.0, true);
    for i in 1..50 {
        hits.push(i as f64 * 10.0);
        let r = vec![(0, hits.clone(), vec![false; hits.len()])];
        m.observe(rows(&r), i as f64 * 0.001, true);
    }
    assert_eq!(m.len, MAX_POPS);
    assert!(m.pop(0, 490.0).is_some(), "the newest pop survives");
}
