use super::*;
use dawsu_timing_session::{MeterChange, MeterTrack, Signature};

#[test]
fn zoomed_row_labels_use_the_new_bar_and_signature_at_a_change() {
    let mut session = Session::silent(std::env::temp_dir().join(format!("timing-label-{}-{:?}", std::process::id(), std::thread::current().id())));
    session.demo();
    let change = MeterChange { time_ms: 625., signature: Signature::plain(3, 16) };
    session.set_meter_track(MeterTrack { whole: None, changes: vec![change] }).unwrap();
    let doc = session.song.as_ref().unwrap();
    let mut timeline = Timeline::default();
    timeline.refresh(doc);
    let grid = &mut timeline.grid;
    grid.zoom(2, 625., 0.065);
    let i = grid.index(625.);
    let at = grid.row(i).label_ms().max(0.);
    assert_eq!(doc.count.bar_at(at), doc.count.bar_at(625.));
    assert_eq!(doc.track.at(at), Some(&Signature::plain(3, 16)));
    assert!(doc.track.at(grid.row(i - 1).label_ms()).is_none());
}

#[test]
fn dense_rail_keeps_the_first_hit_and_fits_uneven_clicks() {
    let row = Row { start: 500., end: 2500. };
    for height in [28., 56., 112.] {
        let lane = Rect::from_min_size(pos2(112., 100.), vec2(360., height));
        let mut previous = lane.left();
        let clicks = (0..32).map(|i| {
            let ms = row.start + f64::from(i.min(16)) * 90. + f64::from((i - 16).max(0)) * 35.;
            x_at(lane, row, ms)
        });
        let hits: Vec<_> = rail_hits(lane, clicks.clone().map(|x| (x, 4))).collect();
        assert_eq!(hits.len(), 32);
        for ((center, radius, _), x) in hits.into_iter().zip(clicks) {
            assert_eq!(center.x, x);
            assert!(radius > 0. && center.x - radius >= previous + 1.);
            assert!(center.y - radius >= lane.top() + 4.);
            assert!(center.y + radius < lane.bottom() - ticks::mark_height(ticks::whole_height(true), height) - 1.);
            previous = center.x + radius;
        }
    }
}

#[test]
fn lone_rail_hit_scales_with_row_height() {
    let radius = |height| {
        let lane = Rect::from_min_size(Pos2::ZERO, vec2(600., height));
        rail_hits(lane, [(39., 4)].into_iter()).next().unwrap().1
    };
    assert!(radius(28.) >= 4.);
    assert!(radius(112.) > radius(28.));
}

#[test]
fn counted_rows_keep_pickup_tempo_join_tail_and_map_snap() {
    let mut session = Session::silent(std::env::temp_dir().join(format!("timing-count-{}-{:?}", std::process::id(), std::thread::current().id())));
    session.demo();
    let mut timeline = Timeline::default();
    timeline.refresh(session.song.as_ref().unwrap());
    session.set_meter_track(MeterTrack { whole: Some(Signature::plain(7, 8)), changes: vec![] }).unwrap();
    let doc = session.song.as_ref().unwrap();
    timeline.refresh(doc);
    let grid = &timeline.grid;
    assert_eq!(grid.len(), doc.count.bars.len());
    for (i, bar) in doc.count.bars.iter().enumerate() {
        let row = grid.row(i);
        assert!((row.start - bar.start_ms).abs() < 1e-6);
        assert!((row.end - bar.end_ms).abs() < 1e-6);
    }
    assert!(grid.row(0).start < 0.);
    let first = grid.row(grid.index(500.));
    assert_eq!((first.start, first.end), (500., 2250.));
    let join = grid.row(grid.index(8500.));
    assert!((join.start - 7500.).abs() < 1e-6 && (join.end - 9100.).abs() < 1e-6);
    let snap = SnapGrid::new(&doc.sheet.lines, doc.duration_ms, 4);
    assert_eq!(ticks::label(snap.nearest(750.).unwrap()), "1/2 · 750.00 ms");
    let area = Area::new(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.)));
    let at = |ms| pos2(x_at(area.rows, first, ms), area.lane(grid.index(500.)).center().y);
    assert!(timeline.hit(area, doc, at(750.), false).unwrap().beat.is_none());
    assert_eq!(timeline.hit(area, doc, at(1000.), false).unwrap().beat.unwrap().time_ms, 1000.);
}

#[test]
fn local_rail_starts_at_change_and_keeps_muted_steps() {
    let mut session = Session::silent(std::env::temp_dir().join(format!("timing-rail-{}-{:?}", std::process::id(), std::thread::current().id())));
    session.demo();
    let signature = Signature { numerator: 3, denominator: 16, accents: vec![4, 0, 1] };
    session.set_meter_track(MeterTrack { whole: None, changes: vec![MeterChange { time_ms: 625., signature }] }).unwrap();
    let doc = session.song.as_ref().unwrap();
    let mut timeline = Timeline::default();
    timeline.refresh(doc);
    let row = timeline.grid.row(timeline.grid.index(625.));
    assert_eq!((row.start, row.end), (625., 1000.));
    let steps: Vec<_> = accents(doc, row).map(|cue| (cue.time_ms, cue.level)).collect();
    assert_eq!(steps, [(625., 4), (750., 0), (875., 1)]);
    assert_eq!(accents(doc, timeline.grid.row(timeline.grid.index(500.))).count(), 0);
    let paused = focus(&timeline.grid, doc, 630., false);
    assert_eq!(paused.cursor, timeline.grid.index(625.));
    assert_eq!(paused.active, paused.cursor);
    assert_eq!(paused.beat.unwrap().time_ms, 500.);
    assert_eq!(paused.edit_row, timeline.grid.index(500.));
}
