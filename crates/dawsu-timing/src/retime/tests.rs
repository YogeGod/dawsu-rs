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
    assert_eq!(steady(&times, &[true, false, true, false, true], &[false; 4]), [1.25, 501.375, 1001.5, 1551.5, 2101.5]);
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

#[test]
fn selected_auto_aligns_a_new_count_to_the_attacks_between_both_pins() {
    let mut pcm = vec![0f32; 25 * 48000];
    let pulses = (500..4500).step_by(500).chain((4500..20500).step_by(400)).chain((20500..=24000).step_by(500));
    for (i, ms) in pulses.enumerate() {
        let hz = if i % 4 == 0 { 505. } else { 742. };
        for (j, x) in pcm[ms * 48..][..2160].iter_mut().enumerate() {
            let t = j as f64 / 48000.;
            *x = (0.22 * (std::f64::consts::TAU * hz * t).cos() * (-182. * t).exp()) as f32;
        }
    }
    let sheet = Sheet::new(vec![Line::new(500., 500., 4)]);
    let result = compare(&sheet, &pcm, 1, 48000, Some((4225., 20775.)), Focus::All, &|| false, &|_| {}).unwrap();
    assert_eq!(result.range, (4500., 20500.));
    let auto = &result.choices[0];
    assert_eq!(auto.note, "Fresh count.");
    assert_eq!(auto.stats.beats, 41);
    assert_eq!(auto.stats.matched, result.attacks.len());
    assert!(auto.stats.matched >= 40);
    let grid = auto.sheet.as_ref().unwrap().beats(25000.);
    let start = grid.partition_point(|b| b.time_ms < 4500.);
    for i in 0..=40 {
        assert!((grid[start + i].time_ms - (4500. + i as f64 * 400.)).abs() < 1e-6);
    }
    assert_eq!(grid[start - 1].time_ms, 4000.);
    assert_eq!(grid[start + 41].time_ms, 21000.);
}

#[test]
fn phase_correction_preserves_mid_bar_origin_at_different_tempos() {
    for period in [312.5, 60000. / 137., 625.] {
        let start = 2500.25;
        let end = start + 24. * period;
        let sheet = Sheet::new(vec![Line::new(start - period, period, 3)]);
        let window = region::window(&sheet, end + 1000., Some((start - 1., end + 1.))).unwrap();
        let old = sheet.beats(end + 1000.);
        let mut raw = old.clone();
        let mut strikes = Vec::new();
        for beat in &mut raw {
            if (start - 1. ..=end + 1.).contains(&beat.time_ms) {
                strikes.push(Attack { time_ms: beat.time_ms, strength: 1. });
                if beat.time_ms > start + 1. && beat.time_ms < end - 1. {
                    beat.time_ms += 31.;
                }
            }
        }
        let line = pinned_phase(&old, &raw, &window, &strikes, &|| false).unwrap().unwrap();
        assert_eq!(line.meter, 3);
        assert!((line.time_ms - (start - period)).abs() < 1e-6);
        assert!((line.beat_ms - period).abs() < 1e-6);
    }
}

#[test]
fn ambiguous_or_changing_passages_keep_the_original_phase() {
    let sheet = Sheet::new(vec![Line::new(0., 500., 4)]);
    let mut window = region::window(&sheet, 9000., Some((0., 8000.))).unwrap();
    let old = sheet.beats(9000.);
    let mut raw = old.clone();
    for b in &mut raw {
        if 0. < b.time_ms && b.time_ms < 8000. {
            b.time_ms -= 33.;
        }
    }
    let strikes = hits(&window.times);
    let aligned = |grid: &[Beat], evidence: &[Attack], w: &region::Window| pinned_phase(&old, grid, w, evidence, &|| false).unwrap().is_some();
    assert!(aligned(&raw, &strikes, &window));
    assert!(!aligned(&old, &strikes, &window));
    assert!(!aligned(&raw, &[], &window));
    assert!(!aligned(&raw, &strikes[1..16], &window));
    let mut weak = strikes.clone();
    weak[5].strength = 0.2;
    assert!(!aligned(&raw, &weak, &window));
    let mut extra = strikes.clone();
    extra.insert(2, Attack { time_ms: 750., strength: 1. });
    assert!(!aligned(&raw, &extra, &window));
    let mut changing = raw.clone();
    changing.iter_mut().find(|x| x.time_ms == 3967.).unwrap().time_ms += 25.;
    assert!(!aligned(&changing, &strikes, &window));
    let mut reset = raw.clone();
    reset.iter_mut().find(|x| x.time_ms == 3967.).unwrap().index = 2;
    assert!(!aligned(&reset, &strikes, &window));
    assert_eq!(pinned_phase(&old, &raw, &window, &strikes, &|| true).unwrap_err(), CANCELLED);
    window.pinned[8] = true;
    assert!(!aligned(&raw, &strikes, &window));
}

#[test]
fn auto_warns_before_replacing_a_mixed_meter() {
    let mut pcm = vec![0f32; 16 * 16000];
    for i in (0..pcm.len()).step_by(8000) {
        pcm[i] = 1.;
    }
    let sheet = Sheet::new(vec![Line::new(0., 600., 4), Line::new(4800., 600., 3), Line::new(12000., 600., 4)]);
    for range in [None, Some((2400., 14400.))] {
        let result = compare(&sheet, &pcm, 1, 16000, range, Focus::All, &|| false, &|_| {}).unwrap();
        let auto = &result.choices[0];
        assert!(auto.sheet.is_some(), "{}", auto.note);
        assert_eq!(auto.note, "Fresh count. Changes beats per bar.", "{range:?}");
    }
}

#[test]
fn meter_warning_tracks_entry_and_exit_only_in_playable_time() {
    let passage = |entry, exit| Sheet::new(vec![Line::new(-500., 500., 4), Line::new(entry, 500., 3), Line::new(exit, 500., 4)]);
    let old = passage(2000., 5000.);
    let changed = |other: Sheet| meters(&old, 6000.).ne(meters(&other, 6000.));
    assert!(changed(passage(2100., 5000.)));
    assert!(changed(passage(2000., 4900.)));
    assert!(!changed(Sheet::new(vec![
        Line::new(-1000., 500., 5),
        Line::new(-100., 400., 4),
        Line::new(2000., 400., 3),
        Line::new(3000., 300., 3),
        Line::new(5000., 400., 4),
        Line::new(6100., 400., 5),
    ])));
    assert!(meters(&passage(-250., 5000.), 6000.).ne(meters(&old, 6000.)));
}

#[test]
fn selected_phase_recovers_from_any_regular_crop_bar_origin() {
    let sheet = Sheet::new(vec![Line::new(500., 500., 4)]);
    let window = region::window(&sheet, 25000., Some((4500., 20500.))).unwrap();
    let old = sheet.beats(25000.);
    let targets: Vec<_> = (0..=40).map(|i| 4500. + f64::from(i) * 400.).collect();
    let attacks = hits(&targets);
    for origin in [3730., 3330., 4130., 4530.] {
        let project = |line| region::automatic(&sheet, &window, &[line], 25000., &|| false).unwrap().beats(25000.);
        let raw = project(Line::new(origin, 400., 4));
        let aligned = pinned_phase(&old, &raw, &window, &attacks, &|| false).unwrap();
        assert_eq!(aligned, Some(Line::new(4500., 400., 4)), "origin {origin}");
        let grid = project(aligned.unwrap());
        let passage: Vec<_> = grid.iter().map(|b| b.time_ms).filter(|t| (4500.0..=20500.).contains(t)).collect();
        assert_eq!(passage, targets);
    }
}

#[test]
fn steady_preserves_both_sides_of_reset_gaps() {
    for gap in [50., 2050.] {
        let reset = 1000. + gap;
        let times = [0., 480., 1000., reset, reset + 520., reset + 1000.];
        assert_eq!(
            steady(&times, &[true, false, false, false, false, true], &[false, false, true, false, false]),
            [0., 500., 1000., reset, reset + 500., reset + 1000.]
        );
    }
}

#[test]
fn steady_keeps_a_short_bar_reset_between_different_meters() {
    let sheet = Sheet::new(vec![Line::new(0., 500., 4), Line::new(1000., 500., 4), Line::new(1050., 500., 3)]);
    let w = region::window(&sheet, 3050., None).unwrap();
    let times = steady(&w.times, &w.pinned, &w.interrupted);
    assert_eq!(times, w.times);
    let projected = region::rebuild(&sheet, &w, &times, 3050., &|| false).unwrap();
    assert_eq!(projected.lines, sheet.lines);
}

#[test]
fn fits_keep_in_range_reset_gaps_without_locking_auto() {
    for gap in [350., 650.] {
        let reset = 3000. + gap;
        let sheet = Sheet::new(vec![Line::new(0., 500., 4), Line::new(reset, 500., 3)]);
        let end = reset + 3000.;
        for range in [None, Some((490., end - 490.))] {
            let w = region::window(&sheet, end, range).unwrap();
            let left = w.times.iter().position(|&t| t == 3000.).unwrap();
            assert!(!w.pinned[left] && !w.pinned[left + 1]);
            let attacks = hits(&w.times.iter().map(|t| t + 12.).collect::<Vec<_>>());
            for method in [Method::Tight, Method::Flexible, Method::Steady] {
                let times = if method == Method::Steady {
                    steady(&w.times, &w.pinned, &w.interrupted)
                } else {
                    fit::optimize(method, &w.times, &w.pinned, &w.interrupted, &attacks, &|| false).unwrap()
                };
                assert_eq!(times[left..=left + 1], [3000., reset], "{method:?} {range:?}");
                if method == Method::Steady {
                    assert_eq!(times, w.times);
                } else {
                    for i in [left - 3, left + 4] {
                        assert!(times[i] > w.times[i], "{method:?} {times:?}");
                    }
                }
                let projected = region::rebuild(&sheet, &w, &times, end, &|| false).unwrap();
                let grid = projected.beats(end);
                let before = grid.iter().find(|b| b.time_ms == 3000.).unwrap();
                assert_eq!(before.beat_ms, 500.);
                assert!(grid.iter().any(|b| b.time_ms == reset && b.index == 0 && b.meter == 3));
            }
        }
    }
}

#[test]
fn reset_subdivisions_do_not_supply_fit_evidence() {
    let sheet = Sheet::new(vec![Line::new(0., 500., 4), Line::new(1350., 500., 3)]);
    let w = region::window(&sheet, 3350., None).unwrap();
    for method in [Method::Tight, Method::Flexible] {
        let fit = fit::optimize(method, &w.times, &w.pinned, &w.interrupted, &hits(&[1100., 1250.]), &|| false);
        assert!(fit.unwrap_err().starts_with("Too few"));
    }
}

#[test]
fn only_incomplete_beats_break_the_fit() {
    for gap in [1., 50., 350., 650., 2400.] {
        let period = if gap > 2000. { 1800. } else { 500. };
        let sheet = Sheet::new(vec![Line::new(0., 500., 4), Line::new(1000., period, 4), Line::new(1000. + gap, 400., 3)]);
        let w = region::window(&sheet, 1800. + gap, None).unwrap();
        assert_eq!(w.interrupted, [false, false, true, false, false]);
    }
    let sheet = Sheet::new(vec![Line::new(0., 500., 4), Line::new(1000., 400., 3)]);
    let w = region::window(&sheet, 1800., None).unwrap();
    assert_eq!(w.interrupted, [false; 4]);
    assert_eq!(steady(&w.times, &w.pinned, &w.interrupted), [0., 450., 900., 1350., 1800.]);
}

#[test]
fn rounded_red_lines_allow_short_runs_to_follow_hits() {
    for run in [1, 2] {
        let mut t: f64 = 0.;
        let mut lines = vec![];
        for bpm in [137., 136., 138.].into_iter().cycle().take(13) {
            let period = 60000. / bpm;
            lines.push(Line::new(t.round(), period, 4));
            t += f64::from(run) * period;
        }
        let end = lines.last().unwrap().time_ms;
        let sheet = Sheet::new(lines);
        let w = region::window(&sheet, end, None).unwrap();
        let attacks = hits(&w.times.iter().map(|t| t + 12.).collect::<Vec<_>>());
        for method in [Method::Tight, Method::Flexible] {
            let times = fit::optimize(method, &w.times, &w.pinned, &w.interrupted, &attacks, &|| false).unwrap();
            let grid = region::rebuild(&sheet, &w, &times, end, &|| false).unwrap().beats(end);
            for &t in &w.times[4..w.times.len() - 4] {
                assert!(grid.iter().any(|b| (b.time_ms - t - 12.).abs() < 5.), "{method:?} run {run} at {t}");
            }
        }
    }
}

#[test]
fn rounded_tempo_changes_can_straighten_or_retain_exact_untouched_periods() {
    let sheet = Sheet::new(vec![Line::new(0., 60000. / 137., 4), Line::new(1752., 60000. / 136., 4), Line::new(3517., 60000. / 138., 4)]);
    let w = region::window(&sheet, 5300., None).unwrap();
    let times = steady(&w.times, &w.pinned, &w.interrupted);
    let out = region::rebuild(&sheet, &w, &times, 5300., &|| false).unwrap();
    assert_eq!(out.lines.len(), 1);
    let mut partial = w.times.clone();
    partial[10] += 12.;
    let out = region::rebuild(&sheet, &w, &partial, 5300., &|| false).unwrap();
    assert_eq!(out.lines[..2], sheet.lines[..2]);
}

#[test]
fn rounding_tolerance_stops_at_one_ms_and_the_fit_tempo_limits() {
    for (period, gap, interrupted) in
        [(500., 499., false), (500., 501., false), (500., 498.99, true), (500., 501.01, true), (100., 99.9, true), (2000., 2000.1, true)]
    {
        let sheet = Sheet::new(vec![Line::new(0., period, 4), Line::new(gap, 500., 3)]);
        let w = region::window(&sheet, gap + 1000., None).unwrap();
        assert_eq!(w.interrupted[0], interrupted, "gap {gap}");
    }
}
