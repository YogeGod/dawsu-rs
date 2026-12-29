use super::*;
use crate::Line;

fn hits(times: &[f64]) -> Vec<Attack> {
    times.iter().map(|&time_ms| Attack { time_ms, strength: 1. }).collect()
}

#[test]
fn score_counts_each_snap_and_strike_once_including_thirds_and_quarters() {
    let sheet = Sheet::new(vec![Line::new(0., 600., 4)]);
    let strikes = hits(&[0., 1., 145., 205., 300., 400., 450., 594.9, 605.01]);
    let grid = sheet.beats(1200.);
    assert_eq!(score(&sheet, &grid, &strikes, (0., 1200.), true, &|| false).unwrap(), FitStats { matched: 6, red_lines: 1, beats: 3 });
    let fast = Sheet::new(vec![Line::new(0., 100., 4)]);
    assert_eq!(score(&fast, &fast.beats(200.), &hits(&[29.]), (0., 200.), true, &|| false).unwrap().matched, 1);
}

#[test]
fn a_tempo_join_cuts_off_old_snaps_and_whole_counts_even_offscreen_lines() {
    let sheet = Sheet::new(vec![Line::new(-600., 600., 4), Line::new(360., 500., 4), Line::new(3000., 500., 4)]);
    let grid = sheet.beats(1000.);
    let strikes = hits(&[150., 200., 360., 450., 485., 860.]);
    let whole = score(&sheet, &grid, &strikes, (0., 1000.), true, &|| false).unwrap();
    assert_eq!(whole, FitStats { matched: 5, red_lines: 3, beats: 3 });
    let local = score(&sheet, &grid, &strikes, (360., 860.), false, &|| false).unwrap();
    assert_eq!(local, FitStats { matched: 3, red_lines: 1, beats: 2 });
}

#[test]
fn one_common_sample_keeps_strong_distinct_local_hits() {
    let mut strikes = hits(&[80., 100., 102., 150., 200., 201.]);
    strikes[1].strength = 0.5;
    strikes[3].strength = 0.001;
    assert_eq!(distinct(strikes, (100., 200.), &|| false).unwrap(), hits(&[102., 200.]));
}

#[test]
fn steady_interpolates_separately_between_exact_pins() {
    let times = [1.25, 490., 1001.5, 1600., 2101.5];
    assert_eq!(steady(&times, &[true, false, true, false, true]), [1.25, 501.375, 1001.5, 1551.5, 2101.5]);
}

#[test]
fn no_apply_for_redundant_lines_but_changed_accents_matter() {
    let sheet = Sheet::new(vec![Line::new(0., 500., 4)]);
    let mut other = Sheet::new(vec![sheet.lines[0], Line::new(2000., 500., 4)]);
    assert!(same_clicks(&sheet.beats(4000.), &other.beats(4000.), 4000.));
    other.lines[1].meter = 3;
    assert!(!same_clicks(&sheet.beats(4000.), &other.beats(4000.), 4000.));
}

#[test]
fn compare_refuses_bad_frames_missing_selection_grid_and_cancellation() {
    let sheet = Sheet::default();
    let run = |channels, range, cancel| compare(&sheet, &[1.; 9], channels, 8000, range, Focus::All, &|| cancel, &|_| {});
    assert!(run(0, None, false).is_err());
    assert!(run(2, None, false).is_err());
    assert!(run(1, Some((0., 1.)), false).is_err());
    assert_eq!(run(1, None, true).unwrap_err(), CANCELLED);
}

#[test]
fn pinned_comparison_keeps_four_choices_and_a_common_denominator() {
    let sheet = Sheet::new(vec![Line::new(0., 500., 4)]);
    let mut pcm = vec![0.; 64000];
    for i in (0..64000).step_by(4000) {
        pcm[i] = 1.;
    }
    let result = compare(&sheet, &pcm, 1, 16000, Some((750., 3250.)), Focus::All, &|| false, &|_| {}).unwrap();
    assert_eq!(result.range, (1000., 3000.));
    assert_eq!(result.current.beats, 5);
    assert_eq!(result.current.red_lines, 0);
    assert!(result.attacks.len() >= 7);
    assert!(result.attacks.iter().all(|h| (1000.0..=3000.0).contains(&h.time_ms)));
    assert_eq!(result.choices.iter().map(|c| c.method).collect::<Vec<_>>(), [Method::Auto, Method::Tight, Method::Flexible, Method::Steady]);
    assert!(result.choices.iter().all(|c| c.stats.matched <= result.attacks.len()));
    let steady = &result.choices[3];
    assert!(steady.sheet.is_none());
    assert_eq!(steady.stats, result.current);
}

#[test]
fn cancelling_during_scoring_discards_partial_counts() {
    let sheet = Sheet::new(vec![Line::new(0., 500., 4)]);
    let calls = std::cell::Cell::new(0);
    let cancel = || {
        calls.set(calls.get() + 1);
        calls.get() == 2
    };
    let attacks = hits(&(0..2048).map(|i| i as f64 * 20.).collect::<Vec<_>>());
    assert_eq!(score(&sheet, &sheet.beats(42000.), &attacks, (0., 42000.), true, &cancel).unwrap_err(), CANCELLED);
}
