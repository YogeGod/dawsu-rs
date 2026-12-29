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
