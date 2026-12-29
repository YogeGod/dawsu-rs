use super::*;

fn grid() -> Sheet {
    Sheet::new(vec![Line::new(0., 500., 4)])
}

#[test]
fn selection_uses_inside_beats_and_restores_mid_bar() {
    let s = grid();
    let w = window(&s, 6000., Some((480., 3020.))).unwrap();
    assert_eq!(w.range, (500., 3000.));
    assert!(window(&s, 6000., Some((501., 1999.))).is_err());
    let mut t = w.times.clone();
    t[2] += 12.;
    let out = rebuild(&s, &w, &t, 6000., &|| false).unwrap();
    for (a, b) in s.beats(6000.).iter().zip(out.beats(6000.)) {
        assert_eq!((a.index, a.bar), (b.index, b.bar));
        assert_eq!(b.time_ms, if a.time_ms == 1500. { 1512. } else { a.time_ms });
    }
}

#[test]
fn preserve_marks_and_lock_support() {
    let mut s = grid();
    s.marks = [250., 1000., 1750., 3500.].map(|time_ms| Mark { time_ms, locked: time_ms != 1000. }).to_vec();
    let w = window(&s, 4000., Some((500., 3000.))).unwrap();
    assert_eq!(w.pinned, [true, true, true, true, false, true]);
    let mut t = w.times.clone();
    t[4] -= 10.;
    assert_eq!(rebuild(&s, &w, &t, 4000., &|| false).unwrap().marks, s.marks);
    t[2] -= 5.;
    assert!(rebuild(&s, &w, &t, 4000., &|| false).is_err());
    assert!(automatic(&s, &w, &[Line::new(0., 400., 4)], 4000., &|| false).is_err());
}

#[test]
fn mixed_meter_and_short_bar_survive_fractional_fit() {
    let p = 60000. / 137.;
    let s = Sheet::new(vec![Line::new(-p, p, 4), Line::new(5. * p, p, 3), Line::new(11. * p, p, 4)]);
    let w = window(&s, 20. * p, None).unwrap();
    assert_eq!(w.range, (0., 20. * p));
    assert_eq!(rebuild(&s, &w, &w.times, 20. * p, &|| false).unwrap(), s);
    let mut t = w.times.clone();
    t[8] += 7.;
    let out = rebuild(&s, &w, &t, 20. * p, &|| false).unwrap();
    assert!(out.lines.len() <= 8);
    for (a, b) in s.beats(20. * p).iter().zip(out.beats(20. * p)) {
        assert_eq!((a.index, a.meter, a.bar), (b.index, b.meter, b.bar));
    }
}

#[test]
fn pickup_keeps_earlier_clicks_and_first_red() {
    let s = Sheet::new(vec![Line::new(4000., 500., 4)]);
    let w = window(&s, 5000., Some((500., 3000.))).unwrap();
    let mut t = w.times.clone();
    t[1] += 10.;
    let out = rebuild(&s, &w, &t, 5000., &|| false).unwrap();
    assert_eq!(out.lines.last(), s.lines.last());
    assert!(out.beats(5000.).iter().any(|b| b.time_ms == 0. && b.index == 0));
}

#[test]
fn auto_changes_count_only_in_passage() {
    let s = grid();
    let w = window(&s, 6000., Some((2000., 4000.))).unwrap();
    let lines = [Line::new(0., 250., 4)];
    let out = automatic(&s, &w, &lines, 6000., &|| false).unwrap();
    assert_eq!(out.beats(6000.).len(), s.beats(6000.).len() + 4);
    assert_eq!(out.lines[0], s.lines[0]);
    assert!(out.beats(6000.).iter().any(|b| b.time_ms == 4500. && b.index == 1 && b.beat_ms == 500.));
    let whole = window(&s, 6000., None).unwrap();
    assert_eq!(automatic(&s, &whole, &lines, 6000., &|| false).unwrap().lines, lines);
    assert_eq!(automatic(&s, &w, &lines, 6000., &|| true).unwrap_err(), crate::CANCELLED);
    assert_eq!(rebuild(&s, &w, &w.times, 6000., &|| true).unwrap_err(), crate::CANCELLED);
}

#[test]
fn hidden_change_restarts_visible_bars_and_preserves_outside_lines() {
    let s = Sheet::new(vec![Line::new(0., 500., 4), Line::new(7900., 410., 3)]);
    let w = window(&s, 10000., Some((500., 5000.))).unwrap();
    let mut t = w.times.clone();
    t[1] += 10.;
    let out = rebuild(&s, &w, &t, 10000., &|| false).unwrap();
    assert!(out.lines.contains(&Line::new(2000., 500., 4)));
    assert_eq!(out.lines.last(), s.lines.last());
}

#[test]
fn moving_first_visible_bar_preserves_pickup_numbering() {
    let s = Sheet::new(vec![Line::new(2000., 500., 4)]);
    let w = window(&s, 6000., None).unwrap();
    let mut t = w.times.clone();
    t[4] -= 10.;
    let out = rebuild(&s, &w, &t, 6000., &|| false).unwrap();
    assert!(out.beats(6000.).iter().any(|b| b.time_ms == 1990. && b.index == 0 && b.bar == 1));
}

#[test]
fn automatic_keeps_mid_bar_phase_when_local_count_agrees() {
    let s = grid();
    let w = window(&s, 6000., Some((500., 3500.))).unwrap();
    let out = automatic(&s, &w, &[Line::new(510., 500., 4)], 6000., &|| false).unwrap();
    assert!(out.beats(6000.).iter().any(|b| b.time_ms == 1010. && b.index == 2));
}

#[test]
fn irregular_join_and_end_of_song() {
    let s = Sheet::new(vec![Line::new(0., 500., 4), Line::new(1500., 500., 4), Line::new(1550., 500., 3)]);
    let w = window(&s, 4070., Some((0., 4070.))).unwrap();
    assert_eq!(w.range, (0., 4050.));
    let mut t = w.times.clone();
    t[6] += 11.;
    let out = rebuild(&s, &w, &t, 4070., &|| false).unwrap();
    assert!(out.beats(4070.).iter().any(|b| b.time_ms == 1550. && b.index == 0));
}

#[test]
fn unchanged_partial_beat_keeps_its_subdivisions() {
    for mark in [None, Some(1250.), Some(1000. + 500. / 3. + 0.49)] {
        let mut s = Sheet::new(vec![Line::new(0., 500., 4), Line::new(1350., 500., 3)]);
        if let Some(time_ms) = mark {
            s.marks.push(Mark { time_ms, locked: true });
        }
        let w = window(&s, 9800., Some((500., 6350.))).unwrap();
        let mut t = w.times.clone();
        t[8] += 10.;
        let out = rebuild(&s, &w, &t, 9800., &|| false).unwrap();
        assert_eq!(out.lines[..2], s.lines);
        assert_eq!(out.marks, s.marks);
        assert_eq!(out.beats(9800.).iter().find(|x| x.time_ms == 1000.).unwrap().beat_ms, 500.);
    }
}

#[test]
fn restore_midbar_for_export_only_when_needed() {
    for next in [4000., 4200., 4500., 7900.] {
        let s = Sheet::new(vec![Line::new(0., 500., 4), Line::new(next, 410., 3)]);
        let w = window(&s, 10000., Some((500., 3000.))).unwrap();
        let mut t = w.times.clone();
        for v in &mut t[1..5] {
            *v += 12.;
        }
        let out = rebuild(&s, &w, &t, 10000., &|| false).unwrap();
        assert!(out.lines.contains(&Line { omit_first_bar: true, ..Line::new(3000., 500., 4) }));
        assert_eq!(out.lines.contains(&Line::new(4000., 500., 4)), next >= 4500.);
        assert_eq!(out.lines.last(), s.lines.last());
        let outside = |sheet: &Sheet| sheet.beats(10000.).into_iter().filter(|b| b.time_ms < 500. || b.time_ms >= 3000.).collect::<Vec<_>>();
        assert_eq!(outside(&out), outside(&s));
        let mut t = w.times.clone();
        t[2] += 12.;
        let out = rebuild(&s, &w, &t, 10000., &|| false).unwrap();
        assert!(!out.lines.iter().any(|l| l.time_ms == 3000.));
    }
}

#[test]
fn fresh_count_cannot_relabel_a_marked_downbeat() {
    for locked in [false, true] {
        let mut s = grid();
        s.apply(Edit::Downbeat { at_ms: 2000. }, &Analysis::default(), 9000.).unwrap();
        if locked {
            s.apply(Edit::Lock { at_ms: 2000. }, &Analysis::default(), 9000.).unwrap();
        }
        for range in [Some((0., 4000.)), None] {
            let w = window(&s, 9000., range).unwrap();
            assert!(automatic(&s, &w, &[Line::new(0., 400., 4)], 9000., &|| false).is_err());
            assert!(automatic(&s, &w, &[Line::new(0., 250., 4)], 9000., &|| false).is_ok());
        }
    }
}

#[test]
fn automatic_preserves_locked_meter_and_fraction() {
    for time_ms in [2000., 250.49, 500. / 3. - 0.49] {
        let mut s = grid();
        s.marks.push(Mark { time_ms, locked: true });
        for range in [None, Some((0., 4000.))] {
            let w = window(&s, 9000., range).unwrap();
            let line = if time_ms == 2000. { Line::new(0., 250., 3) } else { Line::new(0., 250., 4) };
            assert!(automatic(&s, &w, &[line], 9000., &|| false).is_err());
        }
    }
}

#[test]
fn fresh_count_after_an_unchanged_partial_beat_keeps_its_lock() {
    let mut s = Sheet::new(vec![Line::new(0., 500., 4), Line::new(1350., 500., 3)]);
    s.marks.push(Mark { time_ms: 1250., locked: true });
    let w = window(&s, 9800., Some((0., 5850.))).unwrap();
    let fresh = [Line::new(0., 500., 4), Line::new(1350., 250., 3)];
    let out = automatic(&s, &w, &fresh, 9800., &|| false).unwrap();
    assert_eq!(out.lines[..2], fresh);
    assert_eq!(out.marks, s.marks);
}

#[test]
fn first_period_change_does_not_export_display_beats() {
    for start in [0., 477., 2000., -500.] {
        let mut s = Sheet::new(vec![Line::new(start, 500., 4)]);
        s.marks.push(Mark { time_ms: start.max(0.) + 2500., locked: true });
        for range in [None, Some((0., 3500.))] {
            let w = window(&s, 6000., range).unwrap();
            let mut t = w.times.clone();
            t[1] += 10.;
            let out = rebuild(&s, &w, &t, 6000., &|| false).unwrap();
            assert_eq!(out.lines[0].time_ms, start.min(0.) + start.max(0.) % 500.);
            assert_eq!(out.marks, s.marks);
        }
    }
}

#[test]
fn unchanged_playable_pickup_needs_no_extra_anchor() {
    let s = Sheet::new(vec![Line::new(1750., 500., 4)]);
    for range in [None, Some((750., 4750.))] {
        let w = window(&s, 6000., range).unwrap();
        let mut t = w.times.clone();
        *t.iter_mut().find(|t| **t == 3750.).unwrap() += 10.;
        let out = rebuild(&s, &w, &t, 6000., &|| false).unwrap();
        assert_eq!(out.lines[0], s.lines[0]);
        assert_eq!(out.beats(6000.)[..w.start + 2], s.beats(6000.)[..w.start + 2]);
    }
}

#[test]
fn whole_song_tail_only_restores_when_needed() {
    let s = grid();
    for end in [6000., 6495.] {
        let w = window(&s, end, None).unwrap();
        let mut t = w.times.clone();
        t[11] += 10.;
        let out = rebuild(&s, &w, &t, end, &|| false).unwrap();
        assert_eq!(out.lines.last().unwrap().time_ms, if end == 6000. { 5510. } else { 6000. });
        assert_eq!(out.beats(end).iter().filter(|x| x.time_ms >= 0. && x.time_ms <= end).count(), t.len());
    }
}

#[test]
fn changed_count_uses_anchor_phase_across_crop_origins() {
    let s = Sheet::new(vec![Line::new(500., 500., 4)]);
    for a in [4500., 5000.] {
        let w = window(&s, 25000., Some((a, a + 16000.))).unwrap();
        for offset in [0., 400., 800., 1200.] {
            let out = automatic(&s, &w, &[Line::new(a + 30. - offset, 400., 4)], 25000., &|| false).unwrap();
            let passage = out.beats(25000.).into_iter().filter(|b| b.time_ms >= a && b.time_ms <= a + 16000.).collect::<Vec<_>>();
            assert_eq!(passage.len(), 41);
            for (i, b) in passage.iter().enumerate() {
                assert_eq!(b.index, (w.grid[w.start].index + i as u8) % 4);
            }
            assert!(!out.lines.iter().any(|l| l.time_ms == a + 830.));
        }
    }
}

#[test]
fn shifted_crop_keeps_internal_short_bar_and_meter_reset() {
    let s = Sheet::new(vec![Line::new(500., 500., 4)]);
    let w = window(&s, 25000., Some((4500., 20500.))).unwrap();
    let local = [Line::new(3730., 400., 4), Line::new(6530., 400., 4), Line::new(8530., 400., 3), Line::new(10930., 400., 4)];
    let out = automatic(&s, &w, &local, 25000., &|| false).unwrap();
    for line in &local[1..] {
        assert!(out.lines.contains(line));
    }
    assert!(!out.lines.iter().any(|l| l.time_ms == 5330.));
}

#[test]
fn keep_downbeat_anchor_before_a_close_reset() {
    for (gap, next_period) in [(50., 500.), (250., 400.)] {
        let s = Sheet::new(vec![Line::new(0., 500., 4), Line::new(2000., 500., 4), Line::new(2000. + gap, next_period, 3)]);
        for range in [None, Some((500., 6550.))] {
            let w = window(&s, 7050., range).unwrap();
            let mut times = w.times.clone();
            *times.iter_mut().find(|t| **t >= 4050.).unwrap() += 14.;
            let out = rebuild(&s, &w, &times, 7050., &|| false).unwrap();
            assert_eq!(out.lines[..3], s.lines);
        }
    }
}
