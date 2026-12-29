use super::*;

#[test]
fn thirds_pickups_and_closed_intervals() {
    let lines = [Line::new(500., 500., 4)];
    let g = SnapGrid::new(&lines, 900., 3);
    let ticks: Vec<_> = g.between(-5., 1000.).collect();
    assert_eq!(ticks.len(), 6);
    assert_eq!(ticks[0], SnapTick { time_ms: 0., numerator: 0, denominator: 1 });
    assert!((ticks[1].time_ms - 500. / 3.).abs() < EPS);
    assert_eq!((ticks[1].numerator, ticks[2].numerator), (1, 2));
    assert_eq!(g.nearest(250.), Some(ticks[1]));
    assert_eq!(g.step(ticks[1].time_ms - 0.01, true), Some(ticks[2]));
    assert_eq!(g.step(ticks[1].time_ms + 0.01, false), Some(ticks[0]));
    assert_eq!(g.step(0., false), None);
    assert_eq!(g.step(900., true), None);
    assert_eq!(g.between(ticks[2].time_ms, ticks[2].time_ms).next(), Some(ticks[2]));
}

#[test]
fn joins_reset_the_fraction_and_search_across_both_sides() {
    let lines = [Line::new(0., 500., 4), Line::new(505., 300., 3), Line::new(805., 400., 4)];
    let g = SnapGrid::new(&lines, 1000., 3);
    let times: Vec<_> = g.between(490., 805.).map(|t| t.time_ms).collect();
    assert_eq!(times, [500., 505., 605., 705., 805.]);
    assert_eq!(g.nearest(502.5).unwrap().time_ms, 500.);
    assert_eq!(g.nearest(503.).unwrap().time_ms, 505.);
    assert_eq!(g.step(505., false).unwrap().time_ms, 500.);
    assert_eq!(g.step(500., true).unwrap().time_ms, 505.);
}

#[test]
fn reduced_fractions_and_long_song() {
    let lines = [Line::new(0., 100., 4)];
    for divisor in SNAP_DIVISORS {
        let g = SnapGrid::new(&lines, MAX_TIME, divisor);
        let ticks: Vec<_> = g.between(MAX_TIME - 100., MAX_TIME).collect();
        assert_eq!(ticks.len(), usize::from(divisor) + 1);
        assert_eq!(g.nearest(MAX_TIME - 0.01), ticks.last().copied());
        if divisor == 12 {
            assert_eq!(ticks.iter().map(|t| t.denominator).collect::<Vec<_>>(), [1, 12, 6, 4, 3, 12, 2, 12, 3, 4, 6, 12, 1]);
        }
    }
}

#[test]
fn bad_queries_and_empty_songs() {
    let lines = [Line::new(0., 500., 4)];
    for g in [SnapGrid::new(&[], 500., 4), SnapGrid::new(&lines, 500., 0), SnapGrid::new(&lines, 500., 10), SnapGrid::new(&lines, f64::NAN, 4)] {
        assert_eq!(g.nearest(0.), None);
        assert_eq!(g.step(0., true), None);
        assert_eq!(g.between(0., 500.).next(), None);
    }
    let g = SnapGrid::new(&lines, 5., 4);
    assert_eq!(g.nearest(f64::NAN), None);
    assert_eq!(g.step(0., true), None);
    assert_eq!(g.between(10., 0.).next(), None);
}

#[test]
fn grid_drag_skips_attack_and_noop_skips_mark_repair() {
    let mut s = Sheet::new(vec![Line::new(0., 500., 4)]);
    let found = Analysis { attacks: vec![Attack { time_ms: 670., strength: 1. }], ..Analysis::default() };
    let drag = |to_ms| Edit::DragGrid { from_ms: 500., to_ms, divisor: 3 };
    s.put_mark(1910., false);
    let old = s.clone();
    s.apply(drag(501.), &found, 5000.).unwrap();
    assert_eq!(s, old);
    s.marks.clear();
    s.apply(drag(669.), &found, 5000.).unwrap();
    assert!((s.marks[0].time_ms - 2000. / 3.).abs() < EPS);
    assert!(!s.marks[0].locked);
    let mut locked = Sheet::new(vec![Line::new(0., 500., 4)]);
    locked.put_mark(500., true);
    let old = locked.clone();
    assert!(locked.apply(drag(669.), &found, 5000.).is_err());
    assert_eq!(locked, old);
}

#[test]
fn fractional_points_keep_pickups_meter_and_other_anchors() {
    for downbeat in [false, true] {
        let mut s = Sheet::new(vec![Line::new(2000., 500., 3), Line::new(3500., 400., 4)]);
        s.put_mark(500., true);
        s.apply(Edit::GridPoint { at_ms: 1168., divisor: 3, downbeat }, &Analysis::default(), 5000.).unwrap();
        let point = s.lines.iter().find(|l| (l.time_ms - 3500. / 3.).abs() < EPS).unwrap();
        assert_eq!((point.beat_ms, point.meter, point.omit_first_bar), (500., 3, !downbeat));
        assert!(s.lines.contains(&Line::new(2000., 500., 3)));
        assert!(s.lines.contains(&Line::new(3500., 400., 4)));
        let beats = s.beats(5000.);
        for t in [0., 500., 1000.] {
            assert!(beats.iter().any(|b| b.time_ms == t));
        }
        assert!(s.marks[0].locked);
    }
}

#[test]
fn whole_ticks_reuse_the_standard_edits() {
    for downbeat in [false, true] {
        let mut s = Sheet::new(vec![Line::new(0., 500.25, 4)]);
        let mut expected = s.clone();
        let at_ms = 500.25;
        expected.apply(if downbeat { Edit::Downbeat { at_ms } } else { Edit::Split { at_ms } }, &Analysis::default(), 5000.).unwrap();
        s.apply(Edit::GridPoint { at_ms: 501., divisor: 3, downbeat }, &Analysis::default(), 5000.).unwrap();
        assert_eq!(s, expected);
    }
}

#[test]
fn suppressed_whole_tick_does_not_move_to_the_next_red() {
    let mut s = Sheet::new(vec![Line::new(0., 500., 4), Line::new(1050., 400., 3)]);
    let edit = Edit::GridPoint { at_ms: 1000., divisor: 4, downbeat: false };
    s.apply(edit, &Analysis::default(), 3000.).unwrap();
    assert!(s.lines.iter().any(|l| l.time_ms == 1000. && l.beat_ms == 500.));
    assert!(s.lines.contains(&Line::new(1050., 400., 3)));
}

#[test]
fn points_after_tempo_changes_inherit_the_local_meter_and_keep_locks() {
    let mut s = Sheet::new(vec![Line::new(0., 500., 4), Line::new(1050., 400., 3)]);
    s.put_mark(1850., true);
    s.apply(Edit::GridPoint { at_ms: 1151., divisor: 4, downbeat: true }, &Analysis::default(), 3000.).unwrap();
    assert!(s.lines.contains(&Line::new(1150., 400., 3)));
    assert!(s.marks.contains(&Mark { time_ms: 1850., locked: true }));
    assert!(s.beats(3000.).iter().any(|b| b.time_ms == 1850.));
}

#[test]
fn rounding_at_a_tempo_change_prefers_the_exact_new_anchor() {
    let beat = 60000. / 101.;
    for (divisor, k, red) in [(1, 11., 660000. / 101.), (3, 5., 300000. / 303.)] {
        let predicted = k * beat / f64::from(divisor);
        assert!(predicted < red && red - predicted < EPS);
        let lines = [Line::new(0., beat, 4), Line::new(red, 400., 3)];
        let grid = SnapGrid::new(&lines, 9000., divisor);
        let anchor = SnapTick { time_ms: red, numerator: 0, denominator: 1 };
        assert_eq!(grid.between(predicted, red).collect::<Vec<_>>(), [anchor]);
        assert_eq!(grid.between(red, red).next(), Some(anchor));
        assert_eq!(grid.nearest(predicted), Some(anchor));
        assert_eq!(grid.step(red - 1., true), Some(anchor));
        assert_eq!(grid.step(red + 1., false), Some(anchor));
        let mut sheet = Sheet::new(lines.to_vec());
        sheet.apply(Edit::GridPoint { at_ms: predicted, divisor, downbeat: false }, &Analysis::default(), 9000.).unwrap();
        assert!(sheet.lines.contains(&lines[1]));
    }
}

#[test]
fn triplet_roundoff_at_song_edges_keeps_the_endpoint_ticks() {
    let beat = 60000. / 101.;
    let end = 2220000. / 303.;
    assert!(end - 37. * beat / 3. < 0.);
    let pickup = [Line::new(end, beat, 4)];
    let grid = SnapGrid::new(&pickup, end, 3);
    let first = SnapTick { time_ms: 0., numerator: 2, denominator: 3 };
    assert_eq!(grid.between(0., 0.).next(), Some(first));
    assert_eq!(grid.nearest(0.), Some(first));
    assert_eq!(grid.step(1., false), Some(first));
    let lines = [Line::new(0., beat, 4)];
    let grid = SnapGrid::new(&lines, end, 3);
    assert_eq!(grid.between(end, end).next(), Some(SnapTick { time_ms: end, numerator: 1, denominator: 3 }));
}

#[test]
fn ticks_outside_anchor_tolerance_remain_distinct() {
    let red = 500. + 2. * EPS;
    let lines = [Line::new(0., 500., 4), Line::new(red, 400., 3)];
    let grid = SnapGrid::new(&lines, 1000., 3);
    assert_eq!(grid.between(500., red).map(|t| t.time_ms).collect::<Vec<_>>(), [500., red]);
}
