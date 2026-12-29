use super::*;
use Edit::*;
fn grid() -> Sheet {
    Sheet::new(vec![Line::new(0., 500., 4)])
}
fn apply(s: &mut Sheet, e: Edit) {
    s.apply(e, &Analysis::default(), 20000.).unwrap();
}
fn drag(from_ms: f64, to_ms: f64) -> Edit {
    Drag { from_ms, to_ms, lock: false }
}
fn has(s: &Sheet, t: f64) -> bool {
    s.beats(20000.).iter().any(|b| (b.time_ms - t).abs() < 1e-6)
}
#[test]
fn joins() {
    let s = Sheet::new(vec![Line::new(100., 500., 4), Line { omit_first_bar: true, ..Line::new(1097., 400., 4) }, Line::new(1897., 400., 4)]);
    let b = s.beats(2000.);
    let visible: Vec<_> = b.iter().filter(|x| x.time_ms >= 0.).map(|x| (x.time_ms, x.bar, x.index)).collect();
    assert_eq!(visible, [(100., 1, 0), (600., 1, 1), (1097., 1, 2), (1497., 1, 3), (1897., 2, 0), (2297., 2, 1), (2697., 2, 2), (3097., 2, 3), (3497., 3, 0)]);
    assert!(b[0].time_ms <= -1500.);
}
#[test]
fn seed_snap_and_exact() {
    let mut s = Sheet::default();
    assert!(s.beats(10.).is_empty());
    apply(&mut s, Downbeat { at_ms: 100. });
    let f = Analysis { attacks: vec![Attack { time_ms: 2080.25, strength: 1. }], ..Analysis::default() };
    assert_eq!(nearest_attack(&f.attacks, 2088.25), Some(2080.25));
    assert_eq!(nearest_attack(&f.attacks, 2088.26), None);
    s.apply(drag(2100., 2086.), &f, 20000.).unwrap();
    assert!(has(&s, 595.0625));
    assert!(has(&s, 2080.25));
    s.apply(Drag { from_ms: 2080.25, to_ms: 2082., lock: true }, &f, 20000.).unwrap();
    assert!(s.marks[1].locked);
    assert!(has(&s, 2082.));
}
#[test]
fn pulse_uses_average_phase_and_returns() {
    let mut s = grid();
    let f = Analysis { pulse: vec![Line::new(0., 250., 4), Line::new(8000., 500., 4)], ..Analysis::default() };
    apply(&mut s, drag(0., 2.));
    s.apply(drag(2002., 1998.), &f, 20000.).unwrap();
    for t in [2., 501., 1998., 2500., 7500., 8000., 8500.] {
        assert!(has(&s, t), "{t} {s:?}");
    }
    assert!(!has(&s, 8250.));
}
#[test]
fn marks_and_scope() {
    let mut s = grid();
    apply(&mut s, Lock { at_ms: 4500. });
    apply(&mut s, Confirm { at_ms: 0. });
    apply(&mut s, drag(2000., 2030.));
    assert!(has(&s, 4500.));
    assert!(has(&s, 5000.));
    apply(&mut s, Tempo { at_ms: 2030., bpm: 180., scope: Scope::FromHere });
    assert!(has(&s, 4500.));
    assert!(has(&s, 2030.));
    assert!(has(&s, 507.5));
    let old = s.clone();
    assert!(s.apply(drag(2030., 4510.), &Analysis::default(), 20000.).is_err());
    assert_eq!(s, old);
}
#[test]
fn counts() {
    let mut s = grid();
    apply(&mut s, Confirm { at_ms: 500. });
    for (count, bpm) in [
        (super::Count::Half, 60.),
        (super::Count::Double, 120.),
        (super::Count::ThreeForTwo, 180.),
        (super::Count::TwoForThree, 120.),
        (super::Count::Later, 120.),
    ] {
        apply(&mut s, Edit::Count { at_ms: 0., count, scope: Scope::Song });
        assert!((s.lines[0].bpm() - bpm).abs() < 1e-7);
        assert_eq!(s.marks[0].time_ms, 500.);
    }
    assert!(has(&s, 250.));
}
#[test]
fn fit_passage() {
    let mut s = grid();
    apply(&mut s, Lock { at_ms: 0. });
    apply(&mut s, Lock { at_ms: 4000. });
    let f = Analysis {
        attacks: (0..=8).map(|i| Attack { time_ms: i as f64 * 500. + (4 - (i32::abs(i - 4))) as f64 * 5., strength: 1. }).collect(),
        ..Analysis::default()
    };
    s.apply(Tighten { start_ms: 0., end_ms: 4000., tolerance_ms: 3. }, &f, 20000.).unwrap();
    assert!(has(&s, 2020.));
    assert!(has(&s, 4000.));
    assert!(has(&s, 4500.));
    apply(&mut s, Straighten { start_ms: 0., end_ms: 4000. });
    assert!(has(&s, 2000.));
    assert!(!has(&s, 2020.));
}
#[test]
fn checks_skip_confirmed() {
    let mut s = grid();
    let f = Analysis::default();
    let list = s.checks(&f, 20000.);
    assert!(list.len() >= 2);
    let t = list[0].time_ms;
    apply(&mut s, Confirm { at_ms: t });
    assert!(!s.checks(&f, 20000.).iter().any(|x| x.time_ms == t));
}

#[test]
fn ten_thousand_edits() {
    let mut state = 817245u32;
    let mut next = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        state
    };
    let found = Analysis { attacks: (0..40).map(|i| Attack { time_ms: f64::from(i) * 500. + 4., strength: 1. }).collect(), ..Analysis::default() };
    let mut s = grid();
    let mut accepted = 0;
    for step in 0..10000 {
        if step % 100 == 0 {
            s = grid();
            apply(&mut s, Lock { at_ms: 4000. });
            apply(&mut s, Lock { at_ms: 16000. });
        }
        let b = s.beats(20000.);
        let at_ms = b[next() as usize % b.len()].time_ms;
        let scope = if next() % 3 == 0 { Scope::Song } else { Scope::FromHere };
        let edit = match next() % 13 {
            0 => Edit::Confirm { at_ms },
            1 => Edit::Lock { at_ms },
            2 => Edit::Delete { at_ms },
            3 => Edit::Downbeat { at_ms },
            4 => Edit::Split { at_ms },
            5 => Edit::Tempo { at_ms, bpm: 60. + f64::from(next() % 200), scope },
            6 => Edit::Meter { at_ms, meter: (next() % 8 + 1) as u8, scope },
            7 => Edit::Count {
                at_ms,
                count: [super::Count::Double, super::Count::Half, super::Count::ThreeForTwo, super::Count::TwoForThree, super::Count::Later]
                    [next() as usize % 5],
                scope,
            },
            8 => Edit::Shift { delta_ms: (next() % 21) as i32 - 10 },
            9 => Edit::Straighten { start_ms: 2000., end_ms: 18000. },
            10 => Edit::Tighten { start_ms: 2000., end_ms: 18000., tolerance_ms: 8. },
            _ => Edit::Drag { from_ms: at_ms, to_ms: at_ms + f64::from(next() % 151) - 75., lock: next() % 3 == 0 },
        };
        let old = s.clone();
        if s.apply(edit.clone(), &found, 20000.).is_err() {
            assert_eq!(s, old);
            continue;
        }
        accepted += 1;
        s.validate().unwrap();
        let beats = s.beats(20000.);
        assert!(beats.windows(2).all(|p| p[0].time_ms < p[1].time_ms));
        for m in &old.marks {
            let t = m.time_ms + if let Edit::Shift { delta_ms } = edit { f64::from(delta_ms) } else { 0. };
            if !m.locked && matches!(edit, Edit::Delete { .. } | Edit::Drag { .. }) {
                continue;
            }
            assert!(s.marks.iter().any(|a| a.time_ms == t), "lost mark at {step}: {edit:?}");
        }
        for m in s.marks.iter().filter(|m| m.locked && m.time_ms >= 0. && m.time_ms <= 20000.) {
            let on_grid = beats.iter().any(|b| {
                [1., 2., 3.].iter().any(|&d| {
                    let n = (m.time_ms - b.time_ms) * d / b.beat_ms;
                    n >= -0.01 && n < d && (n - n.round()).abs() * b.beat_ms / d <= 0.500001
                })
            });
            assert!(on_grid, "step {step} {edit:?} lock {m:?} {s:?}");
        }
    }
    assert!(accepted > 6000);
}

#[test]
fn reject_invalid_and_keep_original() {
    let mut s = grid();
    for e in [
        Tempo { at_ms: 0., bpm: f64::NAN, scope: Scope::Song },
        drag(0., f64::INFINITY),
        Meter { at_ms: 0., meter: 0, scope: Scope::FromHere },
        Straighten { start_ms: 3., end_ms: 2. },
    ] {
        assert!(s.apply(e, &Analysis::default(), 20000.).is_err());
        assert_eq!(s, grid());
    }
}
#[test]
fn typed_tempo_from_middle_resets_bar_at_new_tempo() {
    let mut s = grid();
    apply(&mut s, Tempo { at_ms: 500., bpm: 150., scope: Scope::FromHere });
    assert!(has(&s, 1700.));
    assert!(has(&s, 2100.));
    assert!(!has(&s, 2000.));
}
#[test]
fn count_release_reverts_to_original_pulse_through_later_changes() {
    let mut s = grid();
    let f = Analysis { pulse: vec![Line::new(0., 250., 4), Line::new(8000., 500., 4), Line::new(10000., 400., 4)], ..Analysis::default() };
    apply(&mut s, drag(0., 0.));
    s.apply(drag(2000., 2000.), &f, 20000.).unwrap();
    assert!(has(&s, 10400.));
    assert!(!has(&s, 10500.));
}
#[test]
fn pulse_fit_boundary_and_mismatch() {
    let f = Analysis { pulse: vec![Line::new(0., 500., 4)], ..Analysis::default() };
    for (w, next) in [(2013., 2506.5), (2014., 2517.5)] {
        let mut s = grid();
        apply(&mut s, Confirm { at_ms: 0. });
        s.apply(drag(2000., w), &f, 20000.).unwrap();
        assert!(has(&s, next), "{s:?}");
        if w > 2013. {
            assert!(has(&s, 4500.))
        }
    }
}
#[test]
fn later_from_here_has_no_old_click() {
    let mut s = grid();
    apply(&mut s, Edit::Count { at_ms: 2000., count: super::Count::Later, scope: Scope::FromHere });
    assert!(has(&s, 1500.));
    assert!(has(&s, 2250.));
    assert!(!has(&s, 2000.));
}
#[test]
fn lock_and_delete_require_explicit_unlock() {
    let mut s = grid();
    apply(&mut s, Lock { at_ms: 1500. });
    let old = s.clone();
    for e in [Delete { at_ms: 1500. }, drag(1500., 1600.)] {
        assert!(s.apply(e, &Analysis::default(), 20000.).is_err());
        assert_eq!(s, old);
    }
    apply(&mut s, Lock { at_ms: 1500. });
    apply(&mut s, Delete { at_ms: 1500. });
    assert!(s.marks.is_empty());
}
#[test]
fn checks_include_short_margin_between_bars() {
    let s = grid();
    let f = Analysis { margins: vec![crate::Margin { start_ms: 910., end_ms: 1100., count: 0., phase: 10. }], ..Analysis::default() };
    assert!(s.checks(&f, 20000.).iter().any(|c| c.time_ms == 1000. && c.severity > 1.));
}
#[test]
fn pulse_bend_warns_on_straight_sheet() {
    let s = grid();
    let f = Analysis { pulse: vec![Line::new(0., 500., 4), Line::new(4000., 490., 4)], ..Analysis::default() };
    assert!(s.checks(&f, 20000.).iter().any(|c| c.time_ms == 4000. && c.severity > 1.));
}
#[test]
fn close_mark_before_join_survives_line_only_projection() {
    let mut s = grid();
    apply(&mut s, Lock { at_ms: 2500. });
    apply(&mut s, Confirm { at_ms: 0. });
    apply(&mut s, drag(2000., 2300.));
    assert!(has(&s, 2300.));
    assert!(has(&s, 2500.));
    assert_eq!(s.beats(20000.), Sheet::new(s.lines.clone()).beats(20000.));
}
#[test]
fn tighten_uses_fewest_supported_segments() {
    let mut s = grid();
    let f = Analysis {
        attacks: [0., 497., 994., 1491., 1994., 2497., 3000.].into_iter().map(|time_ms| Attack { time_ms, strength: 1. }).collect(),
        ..Analysis::default()
    };
    s.apply(Tighten { start_ms: 0., end_ms: 3000., tolerance_ms: 5. }, &f, 20000.).unwrap();
    let changes = s.lines.windows(2).filter(|p| p[1].time_ms < 3000. && (p[1].beat_ms - p[0].beat_ms).abs() > 1e-6).count();
    assert_eq!(changes, 1, "{s:?}");
}
#[test]
fn earlier_bend_avoids_extra_tempo_change() {
    let mut s = grid();
    let f = Analysis {
        attacks: [0., 495., 990., 1490., 2000., 2495., 3000.].into_iter().map(|time_ms| Attack { time_ms, strength: 1. }).collect(),
        ..Analysis::default()
    };
    s.apply(Tighten { start_ms: 0., end_ms: 3000., tolerance_ms: 5. }, &f, 20000.).unwrap();
    assert!(has(&s, 990.));
    assert!(has(&s, 1492.5));
}

#[test]
fn replacing_grid_keeps_both_leading_locks() {
    let mut s = grid();
    apply(&mut s, Lock { at_ms: 0. });
    apply(&mut s, Lock { at_ms: 500. });
    let marks = s.marks.clone();
    s.replace_lines(vec![Line::new(1200., 400., 4)]).unwrap();
    assert_eq!(s.marks, marks);
    assert!(has(&s, 0.) && has(&s, 500.) && has(&s, 1200.), "{s:?}");
    apply(&mut s, Shift { delta_ms: 10 });
    assert!(has(&s, 10.) && has(&s, 510.));
}

#[test]
fn added_anchor_cannot_suppress_an_earlier_locked_beat() {
    let mut s = grid();
    apply(&mut s, Lock { at_ms: 500. });
    apply(&mut s, Lock { at_ms: 1000. });
    s.replace_lines(vec![Line::new(-1900., 1200., 4)]).unwrap();
    assert!(has(&s, 500.) && has(&s, 1000.), "{s:?}");
}

#[test]
fn leading_hidden_changes_count_back_from_bar_one() {
    let hidden = |t, p| Line { omit_first_bar: true, ..Line::new(t, p, 4) };
    let s = Sheet::new(vec![hidden(0., 500.), hidden(500., 400.), Line::new(1300., 400., 4)]);
    let beats = s.beats(1400.);
    let pickup: Vec<_> = beats.iter().filter(|b| (0. ..=1300.).contains(&b.time_ms)).map(|b| (b.time_ms, b.bar, b.index)).collect();
    assert_eq!(pickup, [(0., 0, 1), (500., 0, 2), (900., 0, 3), (1300., 1, 0)]);
    assert_eq!(s.checks(&Analysis::default(), 1400.).iter().find(|c| c.reason == "Check the count").unwrap().time_ms, 1300.);
}

#[test]
fn whole_song_tempo_preserves_two_backwards_locks() {
    let mut s = Sheet::new(vec![Line::new(2000., 500., 4)]);
    apply(&mut s, Lock { at_ms: 0. });
    apply(&mut s, Lock { at_ms: 500. });
    apply(&mut s, Tempo { at_ms: 0., bpm: 150., scope: Scope::Song });
    assert!(has(&s, 0.) && has(&s, 500.));
    assert!(s.lines.iter().all(|l| l.beat_ms == 400.));
    s.validate().unwrap();
}

#[test]
fn stale_lock_is_rejected_but_count_subdivisions_are_allowed() {
    let mut s = grid();
    apply(&mut s, Lock { at_ms: 500. });
    apply(&mut s, Edit::Count { at_ms: 0., count: super::Count::Half, scope: Scope::Song });
    assert_eq!(s.lines, [Line::new(0., 1000., 4)]);
    s.validate().unwrap();
    s.lines[0].time_ms = 25.;
    assert!(s.validate().is_err());
    s.replace_lines(vec![Line::new(25., 1000., 4)]).unwrap();
    assert!(has(&s, 500.));
    let before = s.clone();
    assert!(s.replace_lines(vec![Line::new(500.75, 500., 4)]).is_err());
    assert_eq!(s, before);
}

#[test]
fn two_pickup_beats_precede_the_only_bar_one() {
    let first = Line { omit_first_bar: true, ..Line::new(0., 500., 4) };
    let s = Sheet::new(vec![first, Line::new(1000., 500., 4)]);
    let beats = s.beats(1100.);
    let positions: Vec<_> = beats.iter().filter(|b| b.time_ms >= 0.).take(3).map(|b| (b.bar, b.index)).collect();
    assert_eq!(positions, [(0, 2), (0, 3), (1, 0)]);
}

#[test]
fn replacing_detected_timing_preserves_dragged_lock() {
    let mut s = grid();
    apply(&mut s, Drag { from_ms: 500., to_ms: 525., lock: true });
    s.replace_lines(grid().lines).unwrap();
    assert_eq!(s.marks, [Mark { time_ms: 525., locked: true }]);
    assert!(has(&s, 525.));
}

#[test]
fn without_a_visible_anchor_keep_the_original_meter_phase() {
    let s = Sheet::new(vec![Line { omit_first_bar: true, ..Line::new(0., 500., 3) }]);
    let beats = s.beats(1600.);
    let positions: Vec<_> = beats.iter().filter(|b| b.time_ms >= 0.).take(4).map(|b| (b.bar, b.index)).collect();
    assert_eq!(positions, [(1, 0), (1, 1), (1, 2), (2, 0)]);
}

#[test]
fn protecting_a_pickup_keeps_the_original_anchor_for_later_locks() {
    let mut s = Sheet::new(vec![Line::new(5000., 500., 4)]);
    apply(&mut s, Lock { at_ms: 1000. });
    apply(&mut s, Lock { at_ms: 6000. });
    let marks = s.marks.clone();
    apply(&mut s, Tempo { at_ms: 5000., bpm: 156., scope: Scope::Song });
    assert_eq!(s.marks, marks);
    assert_eq!(s.lines, [1000., 5000., 6000.].map(|t| Line::new(t, 60000. / 156., 4)));
    assert!(has(&s, 1000.) && has(&s, 6000.));
}

#[test]
fn a_lock_cannot_nudge_an_unrelated_line_to_make_room() {
    let mut s = grid();
    apply(&mut s, Lock { at_ms: 500. });
    let old = s.clone();
    for t in [499.4, 500.99] {
        assert!(s.replace_lines(vec![Line::new(0., 400., 4), Line::new(t, 500., 3)]).is_err());
        assert_eq!(s, old);
    }
}

#[test]
fn dragging_a_pickup_stops_at_the_next_mark_before_or_on_the_first_line() {
    for t in [3000., 3500., 5000.] {
        for locked in [false, true] {
            let first = Line::new(5000., 500., 4);
            let mut s = Sheet::new(vec![first]);
            apply(&mut s, if locked { Lock { at_ms: t } } else { Confirm { at_ms: t } });
            apply(&mut s, drag(1000., 1050.));
            assert_eq!(s.marks, [Mark { time_ms: 1050., locked: false }, Mark { time_ms: t, locked }]);
            assert_eq!(s.lines.last(), Some(&first));
            assert!(has(&s, 1050.) && has(&s, 1550.) && !has(&s, 1000.) && has(&s, t), "{s:?}");
            assert!(s.beats(6000.).windows(2).all(|p| p[1].time_ms - p[0].time_ms >= 450.));
        }
    }
}

#[test]
fn from_here_at_the_start_keeps_the_first_downbeat() {
    for at_ms in [0., 500.] {
        let scope = Scope::FromHere;
        for (edit, period) in [
            (Edit::Count { at_ms, count: super::Count::Half, scope }, 1000.),
            (Edit::Count { at_ms, count: super::Count::Double, scope }, 250.),
            (Tempo { at_ms, bpm: 150., scope }, 400.),
        ] {
            let mut s = Sheet::new(vec![Line::new(500., 500., 4)]);
            apply(&mut s, edit);
            assert_eq!(s.lines, [Line::new(500., period, 4)]);
            assert!(s.beats(3000.).windows(2).all(|p| p[1].time_ms - p[0].time_ms == period));
        }
    }
}

#[test]
fn from_here_does_not_force_a_downbeat_just_before_the_next_section() {
    for join in [1800., 2000., 2100.] {
        let mut s = Sheet::new(vec![Line::new(0., 500., 4), Line::new(join, 500., 3)]);
        apply(&mut s, Tempo { at_ms: 500., bpm: 150., scope: Scope::FromHere });
        assert_eq!(s.lines.iter().any(|l| l.time_ms == 1700.), join == 2100.);
        assert_eq!(s.lines.last(), Some(&Line::new(join, 400., 3)));
        assert!(s.beats(3000.).windows(2).all(|p| p[1].time_ms - p[0].time_ms >= 300.));
    }
}
