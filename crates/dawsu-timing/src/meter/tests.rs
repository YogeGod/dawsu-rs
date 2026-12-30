use super::*;
use crate::sheet::Sheet;

fn whole(n: u8, d: u8) -> MeterTrack {
    MeterTrack { whole: Some(Signature::plain(n, d)), changes: vec![] }
}
fn project(track: &MeterTrack, lines: &[Line], end: f64) -> MeterPlan {
    MeterPlan::project(track, lines, &Sheet::new(lines.to_vec()).beats(end), end)
}
#[test]
fn clock_inverts_on_both_sides_of_tempo_changes() {
    let lines = [Line::new(100., 500., 4), Line::new(850., 250., 3)];
    let clock = QuarterClock::new(&lines);
    for ms in [-500., 0., 100., 849.99, 850., 1000., 4000.] {
        assert!((clock.time(clock.quarter(ms)) - ms).abs() < 1e-6);
    }
    assert_eq!(clock.quarter(1100.) - clock.quarter(100.), 2.5);
}
#[test]
fn strict_draft_and_wide_click_limits() {
    let mut t = whole(32, 32);
    t.validate().unwrap();
    let json = serde_json::to_string(&t).unwrap();
    assert_eq!(serde_json::from_str::<MeterTrack>(&json).unwrap(), t);
    assert!(serde_json::from_str::<MeterTrack>(r#"{"whole":null,"changes":[],"extra":0}"#).is_err());
    for (n, d, levels) in [(0, 4, vec![1]), (33, 8, vec![1]), (4, 3, vec![1]), (1, 32, vec![1, 2]), (4, 4, vec![]), (7, 8, vec![5])] {
        assert!(Signature { numerator: n, denominator: d, accents: levels }.validate().is_err());
    }
    let change = MeterChange { time_ms: 0., signature: Signature::plain(7, 8) };
    t.changes = vec![change.clone(), change];
    for time in [f64::NAN, -1., 0.99, 3600001.] {
        t.changes[1].time_ms = time;
        assert!(t.validate().is_err());
    }
    t.changes[1].time_ms = 1.;
    t.validate().unwrap();
    assert_eq!(t.at(-1.).unwrap().denominator, 32);
    assert_eq!(t.at(0.).unwrap().numerator, 7);
}
#[test]
fn odd_meter_follows_quarters_even_when_click_count_differs() {
    let mut t = whole(7, 8);
    t.whole.as_mut().unwrap().accents = vec![4, 0];
    let p = project(&t, &[Line::new(0., 500., 4), Line::new(500., 250., 4)], 2000.);
    assert_eq!(p.bars[0].end_ms, 1125.);
    assert_eq!(p.clicks[1], ClickCue { time_ms: 687.5, level: 0 });
    assert_eq!(p.beat_number(200.), Some(1));
    assert_eq!(p.beat_number(500.), Some(3));
    assert_eq!(p.beat_number(1000.), Some(7));
    assert_eq!(p.beat_number(1125.), Some(1));
    assert_eq!(p.bar_at(1125.).unwrap().number, 2);
}
#[test]
fn pickups_and_partial_bars_keep_count_across_changes() {
    let mut t = whole(7, 8);
    t.changes.push(MeterChange { time_ms: 2250., signature: Signature::plain(3, 16) });
    let mut pickup = Line::new(0., 500., 4);
    pickup.omit_first_bar = true;
    let p = project(&t, &[pickup, Line::new(250., 500., 4)], 2800.);
    assert_eq!(
        p.bars.iter().map(|b| (b.start_ms, b.end_ms, b.number)).collect::<Vec<_>>(),
        [(-1500., 250., 0), (250., 2000., 1), (2000., 2250., 2), (2250., 2625., 3), (2625., 3000., 4)]
    );
    assert_eq!(p.clicks[0], ClickCue { time_ms: 0., level: 2 });
    assert_eq!(p.clicks.iter().filter(|c| c.time_ms == 2250.).count(), 1);
    assert_eq!(p.beat_number(0.), Some(7));
    assert_eq!(p.beat_number(2375.), Some(2));
}
#[test]
fn map_before_change_retains_real_beats_and_downbeats() {
    let t = MeterTrack { whole: None, changes: vec![MeterChange { time_ms: 1460., signature: Signature::plain(1, 32) }] };
    let lines = [Line::new(200., 500., 4), Line::new(960., 500., 3)];
    let p = project(&t, &lines, 1510.);
    assert_eq!(p.clicks.iter().map(|c| (c.time_ms, c.level)).collect::<Vec<_>>(), [(200., 4), (700., 2), (960., 4), (1460., 4)]);
    assert_eq!(p.bar_at(1000.).unwrap().end_ms, 1460.);
    assert_eq!(p.beat_number(700.), Some(2));
    assert_eq!(p.bar_at(1460.).unwrap().number, 3);
}
#[test]
fn outside_changes_and_roundoff_at_zero_have_no_ghosts() {
    let t = MeterTrack {
        whole: None,
        changes: vec![MeterChange { time_ms: -250., signature: Signature::plain(7, 8) }, MeterChange { time_ms: 5000., signature: Signature::plain(4, 4) }],
    };
    let p = project(&t, &[Line::new(0., 500., 4)], 1700.);
    assert_eq!(p.bars.len(), 2);
    assert_eq!(p.bars[0].number, 0);
    assert_eq!(p.bars[1].number, 1);
    assert_eq!(p.clicks[0].time_ms, 0.);
    assert_eq!(p.clicks.last().unwrap().time_ms, 1500.);
    let p = project(&whole(1, 4), &[Line::new(660000. / 101., 60000. / 101., 4)], 500.);
    assert_eq!(p.clicks.as_ref(), [ClickCue { time_ms: 0., level: 4 }]);
}
#[test]
fn bounded_projection_and_bad_inputs() {
    let lines = [Line::new(0., 100., 4)];
    let t = whole(1, 32);
    let p = project(&t, &lines, LIMIT);
    assert_eq!(p.clicks.len(), 288001);
    assert_eq!(p.bar_at(LIMIT).unwrap().start_ms, LIMIT);
    assert!(p.bar_at(f64::NAN).is_none());
    assert!(project(&MeterTrack::default(), &lines, 500.).bars.is_empty());
    assert!(project(&t, &[], 500.).bars.is_empty());
    assert!(project(&t, &[Line::new(0., 0., 4)], 500.).bars.is_empty());
    assert!(project(&whole(1, 0), &lines, 500.).bars.is_empty());
    assert!(project(&t, &lines, f64::INFINITY).bars.is_empty());
}

#[test]
fn explicit_change_wins_at_a_fractional_join() {
    let mut t = whole(1, 4);
    let at = 660000. / 101.;
    t.changes.push(MeterChange { time_ms: at, signature: Signature::plain(7, 8) });
    let p = project(&t, &[Line::new(0., 60000. / 101., 4)], at + 1.);
    assert_eq!(p.clicks.len(), 12);
    assert_eq!(p.clicks.last().unwrap().time_ms, at);
    assert_eq!(p.bars[10].end_ms, at);
    assert_eq!(p.bar_at(at).unwrap().number, 12);
    assert_eq!(p.beat_number(at), Some(1));
}

#[test]
fn many_short_sections_reset_phase_only() {
    let mut t = whole(4, 4);
    t.changes = (0..4096).map(|i| MeterChange { time_ms: f64::from(i), signature: Signature::plain(3, 8) }).collect();
    let p = project(&t, &[Line::new(0., 500., 4)], 4096.);
    assert_eq!(p.bars.len(), 4096);
    assert_eq!(p.clicks.len(), 4096);
    assert_eq!(p.bars.last().unwrap().number, 4096);
    t.changes.push(MeterChange { time_ms: 4096., signature: Signature::plain(7, 8) });
    assert!(t.validate().is_err());
}
