use super::*;

#[test]
fn the_nearest_time_takes_the_earlier_on_a_tie() {
    assert_eq!(nearest(&[1000.0, 1010.0], 1005.0), Some(0));
    assert_eq!(nearest(&[1000.0, 1010.0], 1005.1), Some(1));
    assert_eq!(nearest(&[], 1.0), None);
}

fn pairs(source: &[f64], target: &[f64]) -> (Vec<(usize, Vec<usize>)>, Vec<usize>) {
    pairs_with(source, target, CopyCollisionPolicy::Merge)
}

fn pairs_with(source: &[f64], target: &[f64], policy: CopyCollisionPolicy) -> (Vec<(usize, Vec<usize>)>, Vec<usize>) {
    let Matches { retained, dropped, .. } = match_moments(source, target, 5.0, policy);
    let mut m: Vec<_> = retained.into_iter().collect();
    m.sort();
    (m, dropped)
}

#[test]
fn a_source_moment_goes_to_the_nearest_target_within_5_ms() {
    assert_eq!(pairs(&[1000.0], &[990.0, 1004.0]), (vec![(1, vec![0])], vec![]));
    // A_hit_is_copied_only_within_the_leniency (old test, 4 and 5 ms in, 6 ms out).
    assert_eq!(pairs(&[1000.0], &[1005.0]).0.len(), 1);
    assert_eq!(pairs(&[1000.0], &[1006.0]), (vec![], vec![0]));
}

#[test]
fn each_source_moment_records_the_rounded_distance_the_decision_used() {
    let matches = match_moments(&[1000.0, 2000.0], &[1005.4, 2006.0], 5.0, CopyCollisionPolicy::Merge);
    assert_eq!(matches.nearest, [Some((0, 5.0)), Some((1, 6.0))], "1005.4 rounds to 1005: matched at 5");
    assert_eq!(matches.retained[&0], [0]);
    assert_eq!(matches.dropped, [1]);
    assert_eq!(match_moments(&[1000.0], &[], 5.0, CopyCollisionPolicy::Merge).nearest, [None]);
}

#[test]
fn times_are_rounded_half_to_even_before_the_leniency_test() {
    // 1002.5 rounds to 1002 (half to even), 6 ms from 1008: dropped. Rounding half away from
    // zero would give 1003, 5 ms, and match.
    assert_eq!(pairs(&[1002.5], &[1008.0]), (vec![], vec![0]));
    assert_eq!(pairs(&[1003.5], &[1008.0]).0.len(), 1, "1003.5 rounds to 1004");
}

#[test]
fn merge_default_collects_all_nearby_source_moments_and_later_wins_replaces_earlier() {
    // Default Merge/Union collects both 999 ms and 1001 ms onto 1000 ms with no collisions.
    let merged = match_moments(&[999.0, 1001.0], &[1000.0], 5.0, CopyCollisionPolicy::Merge);
    assert_eq!(merged.retained[&0], [0, 1]);
    assert!(merged.displaced.is_empty());

    // Optional LaterWins replaces earlier times while equal times still pile up.
    assert_eq!(pairs_with(&[1000.0, 1001.0], &[1000.0], CopyCollisionPolicy::LaterWins), (vec![(0, vec![1])], vec![]));
    assert_eq!(pairs_with(&[1000.0, 1000.0], &[1000.0], CopyCollisionPolicy::LaterWins), (vec![(0, vec![0, 1])], vec![]));
}

#[test]
fn collisions_keep_earlier_groups_separate_from_equal_time_layers() {
    let matches = match_moments(&[1998.0, 1999.0, 1999.0, 2002.0, 2002.0], &[2000.0], 5.0, CopyCollisionPolicy::LaterWins);
    assert_eq!(matches.retained[&0], [3, 4]);
    assert_eq!(matches.displaced[&0], [0, 1, 2]);
    assert!(matches.dropped.is_empty());

    let simultaneous = match_moments(&[1999.0, 1999.0], &[2000.0], 5.0, CopyCollisionPolicy::LaterWins);
    assert_eq!(simultaneous.retained[&0], [0, 1]);
    assert!(simultaneous.displaced.is_empty());
}

#[test]
fn same_time_targets_are_taken_in_order() {
    // Plan decision A: a zero-length slider's head and tail, or stacked circles.
    assert_eq!(pairs(&[1000.0, 1000.0], &[1000.0, 1000.0]), (vec![(0, vec![0]), (1, vec![1])], vec![]));
    assert_eq!(pairs(&[1000.0, 1000.0, 1000.0], &[1000.0, 1000.0]), (vec![(0, vec![0]), (1, vec![1, 2])], vec![]), "extra ones pile up on the last");
    assert_eq!(pairs(&[1000.0], &[1000.0, 1000.0]), (vec![(0, vec![0])], vec![]));
}
