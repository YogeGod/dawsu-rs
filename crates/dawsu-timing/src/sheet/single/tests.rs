use super::*;

fn drag(from_ms: f64, to_ms: f64) -> Edit {
    Edit::DragBeat { from_ms, to_ms, lock: false }
}

fn check_move(sheet: &mut Sheet, from: f64, to: f64) {
    let mut expected = sheet.beats(10000.);
    let i = expected.iter().position(|b| b.time_ms == from).unwrap();
    expected[i - 1].beat_ms = to - expected[i - 1].time_ms;
    expected[i].time_ms = to;
    expected[i].beat_ms = expected[i + 1].time_ms - to;
    sheet.apply(drag(from, to), &Analysis::default(), 10000.).unwrap();
    assert_eq!(sheet.beats(10000.), expected);
}

#[test]
fn drift_snap_retune_and_lock_only_the_selected_beat() {
    let mut s = Sheet::new(vec![Line::new(500., 500., 4)]);
    let found = Analysis { attacks: vec![Attack { time_ms: 6514.5, strength: 1. }], ..Analysis::default() };
    s.apply(drag(6500., 6510.), &found, 10000.).unwrap();
    assert_eq!(s.lines.iter().map(|l| (l.time_ms, l.beat_ms)).collect::<Vec<_>>(), [(500., 500.), (6000., 514.5), (6514.5, 485.5), (7000., 500.)]);
    assert!(s.marks.is_empty());
    check_move(&mut s, 6514.5, 6511.);
    s.apply(Edit::DragBeat { from_ms: 6511., to_ms: 6513., lock: true }, &found, 10000.).unwrap();
    assert_eq!(s.lines.len(), 4);
    assert_eq!(s.marks, [Mark { time_ms: 6513., locked: true }]);
    reject(&mut s, drag(6513., 6515.));
}

#[test]
fn preserve_pickups_first_anchor_and_double_time() {
    for from in [250., 500., 750., 1000., 1250., 1500.] {
        let mut s = Sheet::new(vec![Line::new(1000., 250., 4)]);
        check_move(&mut s, from, from + 12.);
        let count = s.lines.len();
        check_move(&mut s, from + 12., from - 8.);
        assert_eq!(s.lines.len(), count);
    }
}

#[test]
fn variable_mid_bar_and_meter_changes_preserve_neighbors_and_marks() {
    let mut s = Sheet::new(vec![Line::new(0., 500., 4), Line { omit_first_bar: true, ..Line::new(1000., 400., 4) }, Line::new(1800., 300., 3)]);
    s.put_mark(500., true);
    s.put_mark(1000., false);
    s.put_mark(1400., true);
    check_move(&mut s, 1000., 993.);
    assert!(s.lines[1].omit_first_bar && s.lines[2].omit_first_bar && s.lines[3].omit_first_bar);
    assert_eq!(s.marks.iter().map(|m| (m.time_ms, m.locked)).collect::<Vec<_>>(), [(500., true), (993., false), (1400., true)]);
    check_move(&mut s, 1800., 1811.);
}

fn reject(s: &mut Sheet, edit: Edit) {
    let before = s.clone();
    assert!(s.apply(edit, &Analysis::default(), 10000.).is_err());
    assert_eq!(*s, before);
}

#[test]
fn invalid_requests_and_intervening_marks_leave_everything_untouched() {
    let mut s = Sheet::new(vec![Line::new(0., 500., 4)]);
    for t in [-1., f64::NAN, f64::INFINITY, 10001.] {
        reject(&mut s, drag(t, 510.));
        reject(&mut s, drag(500., t));
    }
    for (from, to) in [(0., 5.), (10000., 9999.), (500., 95.), (500., 990.), (500., 1100.), (710., 730.)] {
        reject(&mut s, drag(from, to));
    }
    s.put_mark(750., false);
    reject(&mut s, drag(500., 520.));
    s.marks[0].locked = true;
    reject(&mut s, drag(500., 520.));
}

#[test]
fn no_global_repair_of_marks_or_subdivision_locks() {
    let mut s = Sheet::new(vec![Line::new(0., 500., 4)]);
    s.put_mark(250., true);
    s.put_mark(3107., false);
    let marks = s.marks.clone();
    check_move(&mut s, 1500., 1490.);
    assert_eq!(s.marks, marks);
    assert_eq!(s.lines.len(), 4);
    reject(&mut s, drag(500., 510.));
}

#[test]
fn omitted_pickup_stays_in_the_same_bar() {
    let mut s = Sheet::new(vec![Line { omit_first_bar: true, ..Line::new(0., 500., 4) }, Line::new(2000., 400., 3)]);
    check_move(&mut s, 500., 490.);
    check_move(&mut s, 1500., 1510.);
    assert_eq!(s.lines.iter().find(|l| !l.omit_first_bar).unwrap().time_ms, 2000.);
}
