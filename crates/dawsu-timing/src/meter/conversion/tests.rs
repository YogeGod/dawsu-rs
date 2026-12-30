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
