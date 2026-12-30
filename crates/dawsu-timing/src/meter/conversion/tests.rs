use super::*;
use crate::meter::MeterChange;

fn whole(n: u8, d: u8) -> MeterTrack {
    MeterTrack { whole: Some(Signature::plain(n, d)), changes: vec![] }
}

fn omitted(t: f64, beat: f64, meter: u8) -> Line {
    Line { omit_first_bar: true, ..Line::new(t, beat, meter) }
}

#[test]
fn two_seven_eight_bars_share_the_pair_end_and_the_middle_is_early() {
    let source = [Line::new(125.125, 500., 4)];
    let track = whole(7, 8);
    let convert = |mode| export_lines(&source, &track, 3625.126, mode).unwrap();
    assert_eq!(convert(MeterExport::default()), source);
    assert_eq!(convert(MeterExport::Exact), [Line::new(125.125, 250., 7)]);
    let split = convert(MeterExport::Split7);
    assert_eq!(split, [Line::new(125.125, 500., 3), Line::new(1625.125, 500., 4), Line::new(3625.125, 500., 3)]);
    assert_eq!(split[1].time_ms - (125.125 + 7. * 250.), -250.);
    assert_eq!(split[2].time_ms - split[0].time_ms, 2. * 7. * 250.);
    assert_eq!(source, [Line::new(125.125, 500., 4)]);
}

#[test]
fn odd_three_bar_section_keeps_the_last_half_quarter_and_resets() {
    let mut track = whole(7, 8);
    track.changes.push(MeterChange { time_ms: 5250., signature: Signature::plain(5, 16) });
    let lines = [Line::new(0., 500., 4)];
    let split = export_lines(&lines, &track, 7000., MeterExport::Split7).unwrap();
    assert_eq!(split, [Line::new(0., 500., 3), Line::new(1500., 500., 4), Line::new(3500., 500., 3), Line::new(5000., 500., 4), Line::new(5250., 125., 5)]);
    assert_eq!(export_lines(&lines, &whole(7, 8), 5250., MeterExport::Split7).unwrap(), split[..4]);
}

#[test]
fn tempo_changes_keep_phase_and_restore_the_exact_bar_once() {
    let lines = [Line::new(0., 500., 4), Line::new(500., 400., 4), Line::new(900., 600., 4)];
    assert_eq!(
        export_lines(&lines, &whole(7, 8), 3900., MeterExport::Split7).unwrap(),
        [Line::new(0., 500., 3), omitted(500., 400., 3), omitted(900., 600., 3), Line::new(1500., 600., 4)]
    );
    assert_eq!(
        export_lines(&lines, &whole(7, 8), 3900., MeterExport::Exact).unwrap(),
        [Line::new(0., 250., 7), omitted(500., 200., 7), omitted(900., 300., 7), Line::new(1800., 300., 7)]
    );
}

#[test]
fn pickups_before_visible_anchor_follow_the_same_clock() {
    let lines = [omitted(-3750., 500., 4), omitted(-750., 500., 4), Line::new(0., 500., 4)];
    assert_eq!(
        export_lines(&lines, &whole(7, 8), 1500., MeterExport::Split7).unwrap(),
        [omitted(-3750., 500., 4), Line::new(-3500., 500., 3), Line::new(-2000., 500., 4), omitted(-750., 500., 4), Line::new(0., 500., 3)]
    );
    assert_eq!(
        export_lines(&lines, &whole(7, 8), 1500., MeterExport::Exact).unwrap(),
        [omitted(-3750., 250., 7), Line::new(-3500., 250., 7), omitted(-750., 250., 7), Line::new(0., 250., 7)]
    );
}

#[test]
fn original_timestamp_wins_only_within_tolerance() {
    for mode in [MeterExport::Split7, MeterExport::Exact] {
        let boundary = if mode == MeterExport::Split7 { 1500. } else { 1750. };
        let convert = |delta| export_lines(&[Line::new(0., 500., 4), Line::new(boundary + delta, 400., 4)], &whole(7, 8), 2500., mode);
        for delta in [-0.0000005, 0., 0.0000005] {
            let result = convert(delta).unwrap();
            assert_eq!(result.len(), 2);
            assert_eq!(result[1].time_ms, boundary + delta);
            assert!(!result[1].omit_first_bar);
        }
        for delta in [-0.1, 0.1] {
            let why = convert(delta).unwrap_err();
            assert!(why.contains("ms") && why.contains("1 ms"), "{why}");
        }
    }
}

#[test]
fn section_only_keeps_map_prefix_and_merges_explicit_anchor() {
    let lines = [Line::new(0., 500., 6), omitted(700., 500., 5), Line::new(1000., 800., 4)];
    let track = MeterTrack { whole: None, changes: vec![MeterChange { time_ms: 1000., signature: Signature::plain(3, 32) }] };
    assert_eq!(export_lines(&lines, &track, 3000., MeterExport::Exact).unwrap(), [lines[0], lines[1], Line::new(1000., 100., 3)]);
    assert!(export_lines(&lines, &track, 3000., MeterExport::Split7).unwrap_err().contains("7/8"));
}

#[test]
fn conversion_speed_errors_show_the_rate_and_a_safe_alternative() {
    let error = |beat_ms| export_lines(&[Line::new(0., beat_ms, 4)], &whole(11, 32), 2000., MeterExport::Exact).unwrap_err();
    let whole_rate = error(500.);
    assert!(whole_rate.contains("960 BPM") && whole_rate.contains("Keep map timing"), "{whole_rate}");
    let fractional = error(512.);
    assert!(fractional.contains("937.5 BPM"), "{fractional}");
    let near_limit = error(799.9999999);
    assert!(near_limit.contains("600.000000075 BPM"), "{near_limit}");
    let source = error(80.);
    assert!(source.contains("750 BPM") && source.contains("Keep map timing"), "{source}");
}

#[test]
fn unsafe_projections_fail_instead_of_truncating_or_clamping() {
    let lines = [Line::new(0., 500., 4)];
    let why = export_lines(&lines, &whole(7, 32), 2000., MeterExport::Exact).unwrap_err();
    assert!(why.contains("7/32") && why.contains("960"), "{why}");
    for duration in [f64::NAN, -1., 3_600_001.] {
        assert!(export_lines(&lines, &whole(7, 8), duration, MeterExport::Exact).is_err());
    }
    assert!(export_lines(&[lines[0], lines[0]], &whole(7, 8), 2000., MeterExport::Exact).is_err());
    let dense: Vec<_> = (0..50000).map(|i| Line::new(f64::from(i), 500., 4)).collect();
    assert!(export_lines(&dense, &whole(7, 8), 120000., MeterExport::Split7).unwrap_err().contains("50,000"));
}

#[test]
fn split_follows_a_fractional_change_and_restores_other_signatures() {
    let track = MeterTrack {
        whole: None,
        changes: vec![MeterChange { time_ms: 100.25, signature: Signature::plain(7, 8) }, MeterChange { time_ms: 1750.25, signature: Signature::plain(6, 8) }],
    };
    let lines = [Line::new(0., 500., 5), Line::new(2250.25, 400., 4), Line::new(5100., 500., 4)];
    let result = export_lines(&lines, &track, 5000., MeterExport::Split7).unwrap();
    let restored_ms = result[5].time_ms;
    assert!((restored_ms - 3050.25).abs() < 1e-8, "{restored_ms}");
    assert_eq!(
        result,
        [
            lines[0],
            Line::new(100.25, 500., 3),
            Line::new(1600.25, 500., 4),
            Line::new(1750.25, 250., 6),
            omitted(2250.25, 200., 6),
            Line::new(restored_ms, 200., 6),
            omitted(5100., 250., 6)
        ]
    );
}

#[test]
fn file_split_rounds_only_the_generated_edge_after_projecting_its_tempo_and_phase() {
    for shift in [23., 23.25] {
        let lines = [Line::new(shift + 0.75, 500., 4), Line::new(shift + 1500., 400., 4)];
        let track = whole(7, 8);
        assert!(export_lines(&lines, &track, 3201., MeterExport::Split7).is_err());
        let out = export_file_lines(&lines, &track, 3201., MeterExport::Split7, shift).unwrap();
        assert_eq!(out.len(), 4);
        assert_eq!(out[0], Line::new(lines[0].time_ms, 500., 3));
        assert_eq!(out[1], omitted(lines[1].time_ms, 400., 3));
        // The last .75 ms of a 500 ms beat takes .6 ms at the new tempo.
        let ideal = shift + 1500.6;
        assert_eq!(out[2], Line::new(shift + 1501., 400., 4));
        for offset in [0., 24.] {
            assert_eq!(out[2].time_ms - shift - offset, (ideal - shift - offset).round());
        }
        assert!((out[2].time_ms - ideal).abs() < 0.5);
        assert!((out[3].time_ms - (ideal + 1600.)).abs() < 1e-8);
        assert_eq!(out[3].meter, 3);
    }
}

#[test]
fn file_boundary_before_a_red_line_handles_emitted_and_implicit_downbeats() {
    for mode in [MeterExport::Exact, MeterExport::Split7] {
        let edge = if mode == MeterExport::Exact { 1750. } else { 1500. };
        let lines = [Line::new(23.25, 500., 4), Line::new(523.25, 500., 4), Line::new(23. + edge + 1., 400., 4)];
        let track = whole(7, 8);
        assert!(export_lines(&lines, &track, 1900., mode).is_err());
        let out = export_file_lines(&lines, &track, 1900., mode, 23.).unwrap();
        assert_eq!(out.len(), 4);
        assert_eq!(out[1].time_ms, 523.25);
        let (scale, meter) = if mode == MeterExport::Exact { (0.5, 7) } else { (1., 4) };
        assert_eq!(out[2], Line::new(23. + edge, 500. * scale, meter));
        assert_eq!(out[3], omitted(lines[2].time_ms, 400. * scale, meter));
    }
    let implicit = [Line::new(23.25, 500., 4), Line::new(1774., 400., 4)];
    assert_eq!(export_file_lines(&implicit, &whole(7, 8), 1900., MeterExport::Exact, 23.).unwrap(), [Line::new(23.25, 250., 7), omitted(1774., 200., 7)]);
}

#[test]
fn file_grid_rejects_collisions_ties_fractional_sources_and_explicit_changes() {
    for mode in [MeterExport::Exact, MeterExport::Split7] {
        let edge = if mode == MeterExport::Exact { 1750. } else { 1500. };
        for (start, delta, shift) in [(0.25, 0., 23.), (0.75, 1., 23.), (0.5, 0., 23.), (0.75, 0.125, 23.), (0.25, 1., 23.125), (0.75, 0., f64::NAN)] {
            let lines = [Line::new(23. + start, 500., 4), Line::new(23. + edge + delta, 500., 4)];
            let error = export_file_lines(&lines, &whole(7, 8), 1900., mode, shift).unwrap_err();
            assert!(error.contains("1 ms"), "{error}");
        }
    }
    let track = MeterTrack { whole: None, changes: vec![MeterChange { time_ms: 523.75, signature: Signature::plain(7, 8) }] };
    for red in [523., 524.] {
        let lines = [Line::new(23., 500., 4), Line::new(red, 500., 4)];
        assert!(export_file_lines(&lines, &track, 1900., MeterExport::Exact, 23.).is_err());
    }
}

#[test]
fn accepted_grid_adjustments_have_the_same_file_ticks_on_both_sides_of_zero() {
    for shift in [-23.25, 0., 23., 23.25] {
        for tick in [-1., 0., 1., 23., 24., 25.] {
            let original = shift + tick;
            for step in -999..=999 {
                let delta = f64::from(step) / 1000.;
                let ideal = original + delta;
                let result = rounded_boundary(ideal, original, Some(shift));
                assert_eq!(result.is_some(), delta.abs() > 0.5);
                if let Some(sound) = result {
                    assert!((sound - ideal).abs() < 0.5);
                    assert_eq!((sound - original).abs(), 1.);
                    for offset in [0., 24.] {
                        assert_eq!(sound - shift - offset, (ideal - shift - offset).round());
                    }
                }
            }
        }
    }
}

fn pickup_track(whole: Option<Signature>, time_ms: f64, n: u8) -> MeterTrack {
    MeterTrack { whole, changes: vec![MeterChange { time_ms, signature: Signature::plain(n, 8) }] }
}

#[test]
fn pickup_change_preserves_map_phase_and_resets_after_the_original_red() {
    let source = [Line::new(2000., 500., 4)];
    for change in [1000., 2000.] {
        let track = pickup_track(None, change, 7);
        let out = export_lines(&source, &track, 5000., MeterExport::Exact).unwrap();
        assert_eq!(out[0], Line::new(0., 500., 4));
        assert_eq!(out[1], Line::new(change, 250., 7));
        if change == 1000. {
            assert_eq!(out[2..], [omitted(2000., 250., 7), Line::new(2750., 250., 7)]);
        } else {
            assert_eq!(out.len(), 2);
        }
    }
}

#[test]
fn pickup_whole_uses_the_bar_containing_zero_and_only_counts_real_splits() {
    let source = [Line::new(2000., 500., 4)];
    let track = pickup_track(Some(Signature::plain(7, 8)), 1000., 5);
    let tail = [Line::new(1000., 250., 5), omitted(2000., 250., 5), Line::new(2250., 250., 5)];
    for (mode, first) in [(MeterExport::Split7, Line::new(0., 500., 4)), (MeterExport::Exact, Line::new(-1500., 250., 7))] {
        let out = export_lines(&source, &track, 5000., mode).unwrap();
        assert_eq!(out[0], first);
        assert_eq!(out[1..], tail);
    }
    let long = [Line::new(4000., 500., 4)];
    let out = export_lines(&long, &track, 5000., MeterExport::Split7).unwrap();
    assert_eq!(out[..2], [Line::new(-1500., 500., 4), Line::new(500., 500., 3)]);
    for change in [-500., 0.] {
        let track = pickup_track(Some(Signature::plain(7, 8)), change, 5);
        assert!(export_lines(&source, &track, 5000., MeterExport::Split7).is_err());
    }
}

#[test]
fn shifted_pickup_covers_both_zeros_without_moving_the_grid() {
    let source = [Line::new(2010., 500., 4)];
    for shift in [-23.25, 23.] {
        let track = pickup_track(None, 1000., 7);
        let out = export_file_lines(&source, &track, 5000., MeterExport::Split7, shift).unwrap();
        assert_eq!(out, [Line::new(-1990., 500., 4), Line::new(1000., 500., 3), omitted(2010., 500., 3), Line::new(2500., 500., 4), Line::new(4500., 500., 3)]);
    }
    let early = pickup_track(None, -5., 7);
    let out = export_file_lines(&source, &early, 5000., MeterExport::Exact, -23.).unwrap();
    assert_eq!(out[0], Line::new(-1990., 500., 4));
    assert_eq!(out[1], Line::new(-5., 250., 7));
    assert!(export_file_lines(&source, &early, 5000., MeterExport::Exact, f64::NEG_INFINITY).is_err());
    let short = pickup_track(None, 0.0000005, 7);
    assert!(export_lines(&[Line::new(2000., 500., 4)], &short, 5000., MeterExport::Exact).is_err());
}
