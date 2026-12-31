use super::super::view::View;
use super::*;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, SongTime, Sound};
use dawsu_hitsounding::integrity::Finding;
use dawsu_hitsounding::model::Place;
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumePoint};

pub(crate) const INSIDE: Rect = Rect { min: Pos2 { x: 100.0, y: 50.0 }, max: Pos2 { x: 1100.0, y: 90.0 } };
const GUIDE: Color32 = Color32::from_rgba_unmultiplied_const(0xf5, 0xf5, 0xf7, 26);
const RED: Color32 = Color32::from_rgb(255, 69, 58);
const GOLD: Color32 = Color32::from_rgb(255, 214, 10);
const GREY: Color32 = Color32::from_rgb(152, 152, 159);

pub(crate) fn hit(ms: f64, volume: u8, mask: u64) -> OverviewHit {
    OverviewHit(ms, volume, mask)
}

fn look(pixels_per_point: f32, radius: f32) -> Look {
    Look { pixels_per_point, radius, guide: GUIDE, missing: RED, different: GOLD, dot: GREY, snap: true }
}

fn lane(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
}

/// Hits of a difficulty that is hitsounded to its end.
fn marks(hits: &[OverviewHit]) -> RowMarks {
    row_marks(hits, &DiffSounds { last_hitsound_ms: Some(f64::MAX), ..DiffSounds::default() }, None)
}

pub(crate) fn mapping(zoom: f32, duration: f64) -> Mapping {
    let mut view = View::default();
    view.set_zoom(zoom);
    view.mapping(INSIDE.left(), INSIDE.width(), duration)
}

/// Every group of 4 corners as a rect, with its color; the transparent rims are left out.
fn rects(mesh: &Mesh) -> Vec<(Rect, Color32)> {
    let all = mesh.vertices.chunks(4).map(|v| (Rect::from_points(&v.iter().map(|v| v.pos).collect::<Vec<_>>()), v[0].color));
    all.filter(|(_, c)| *c != Color32::TRANSPARENT).collect()
}

fn of_color(mesh: &Mesh, color: Color32) -> Vec<Rect> {
    rects(mesh).into_iter().filter(|(_, c)| *c == color).map(|(r, _)| r).collect()
}

fn diamonds(mesh: &Mesh) -> Vec<(Rect, Color32)> {
    rects(mesh).into_iter().filter(|(_, c)| ![GUIDE, RED, GOLD, GREY].contains(c)).collect()
}

#[test]
fn hits_on_three_lanes_draw_on_three_lane_rows() {
    // Lanes 0, 1 and 2, one hit each; a fourth hit sounds lanes 0 and 2 together.
    let hits = [hit(1000.0, 30, 0b001), hit(3000.0, 60, 0b010), hit(5000.0, 90, 0b100), hit(7000.0, 60, 0b101)];
    let marks = marks(&hits);
    assert_eq!(marks.rows, vec![0, 1, 2]);
    let m = mapping(1.0, 10_000.0);
    let (mesh, drawn) = row_mesh(&marks, INSIDE, &m, &look(1.0, 2.5), None);
    assert_eq!(drawn, 5);
    // Three guide lines, one per lane, 1 px tall, across the whole song.
    let guides = of_color(&mesh, GUIDE);
    assert_eq!(guides.len(), 3);
    assert!(guides.iter().all(|g| g.height() == 1.0 && g.left() == INSIDE.left() && g.right() == INSIDE.right()));
    let band = INSIDE.height() / 3.0;
    let mut at: Vec<(f32, usize, Color32)> =
        diamonds(&mesh).iter().map(|(r, c)| (r.center().x, ((r.center().y - INSIDE.top()) / band).floor() as usize, *c)).collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let x = |ms: f64| m.x_of(ms).round();
    let colour = |v: i32| crate::timeline::overview_colour(v);
    assert_eq!(
        at,
        vec![(x(1000.0), 0, colour(30)), (x(3000.0), 1, colour(60)), (x(5000.0), 2, colour(90)), (x(7000.0), 0, colour(60)), (x(7000.0), 2, colour(60))]
    );
    // Nothing to show, or no length: no mesh.
    assert_eq!(row_mesh(&row_marks(&[], &DiffSounds::default(), None), INSIDE, &m, &look(1.0, 2.5), None).1, 0);
    assert!(row_mesh(&marks, INSIDE, &mapping(1.0, 0.0), &look(1.0, 2.5), None).0.is_empty());
}

/// Each diamond: 4 corners in its color, then the same corners 1.4 px further out, transparent.
#[test]
fn a_diamond_has_a_soft_rim() {
    for ppp in [1.0, 1.5, 2.0] {
        let (mesh, _) = row_mesh(&marks(&[hit(5000.0, 90, 1)]), INSIDE, &mapping(1.0, 10_000.0), &look(ppp, 4.0), None);
        let v = &mesh.vertices[4..];
        assert_eq!(v.len(), 8);
        let (inner, outer) = (&v[..4], &v[4..]);
        assert!(inner.iter().all(|v| v.color == crate::timeline::overview_colour(90)) && outer.iter().all(|v| v.color == Color32::TRANSPARENT));
        for (a, b) in inner.iter().zip(outer) {
            assert!((a.pos.distance(b.pos) * ppp - 2.0 * RIM_PX).abs() < 1e-3, "{ppp}: {a:?} {b:?}");
        }
        assert_eq!(inner[0].pos.x, inner[2].pos.x, "the tips sit on the hit's time");
    }
}

/// Only lane rows with hits show, and each gets the full share of the region's height.
#[test]
fn only_lanes_with_hits_show_and_fill_the_region() {
    // 14 lanes on the 10-row spread, but only slots 0 and 13 sound: rows 0 and 9.
    let marks = marks(&[hit(1000.0, 80, 1), hit(2000.0, 80, 1 << 13)]);
    assert_eq!(marks.rows, vec![0, 9]);
    let (mesh, _) = row_mesh(&marks, INSIDE, &mapping(1.0, 10_000.0), &look(1.0, 2.5), None);
    let guides: Vec<f32> = of_color(&mesh, GUIDE).iter().map(|r| r.top()).collect();
    assert_eq!(guides, vec![(INSIDE.top() + 10.0).floor(), (INSIDE.top() + 30.0).floor()]);
}

/// The mapset view groups the editor's individual lanes into ten rows, in the same order.
#[test]
fn lane_rows_match_the_editor_overview_dots() {
    let (duration, columns) = (20_000.0, 300);
    // 14 lanes, so the 10-row cap spreads them; each lane first sounds at its own time.
    let hits: Vec<OverviewHit> =
        (0..14u64).map(|lane| hit(500.0 + lane as f64 * 1000.0, 40 + lane as u8, 1 << lane)).chain([hit(15_000.0, 80, 0b11_0000_0000_0101)]).collect();
    let marks = marks(&hits);
    let col = |ms: f64| ((ms / duration * columns as f64) as usize).min(columns - 1);
    let mut ours: Vec<(usize, usize)> = marks.lanes.iter().zip(&marks.rows).flat_map(|(lane, &row)| lane.iter().map(move |&(ms, _)| (col(ms), row))).collect();
    let moments: Vec<(f64, i32, Vec<usize>)> = hits.iter().map(|h| (h.0, i32::from(h.1), h.lanes().collect())).collect();
    let dots = crate::timeline::overview_dots(&moments, duration, columns);
    let mut editor: Vec<(usize, usize)> = dots.iter().map(|&(c, r, count, _)| (c, lane_row(r, count).0)).collect();
    ours.sort_unstable();
    ours.dedup();
    editor.sort_unstable();
    editor.dedup();
    assert_eq!(ours, editor);
    assert!(dots.iter().all(|d| d.2 == 14));
    assert_eq!(marks.rows.len(), MAX_LANE_ROWS);
}

#[test]
fn hits_closer_than_a_diamond_are_one_in_the_loudest_color() {
    let loud = crate::timeline::overview_colour(90);
    let m = mapping(1.0, 10_000.0);
    for hits in [[hit(5000.0, 90, 1), hit(5010.0, 20, 1)], [hit(5000.0, 20, 1), hit(5010.0, 90, 1)]] {
        let (mesh, drawn) = row_mesh(&marks(&hits), INSIDE, &m, &look(1.0, 2.5), None);
        assert_eq!(drawn, 1);
        assert_eq!(diamonds(&mesh)[0].1, loud);
    }
    // Zoomed in they come apart, the loud one on top.
    let (mesh, drawn) = row_mesh(&marks(&[hit(5000.0, 90, 1), hit(5010.0, 20, 1)]), INSIDE, &mapping(8.0, 10_000.0), &look(1.0, 4.0), None);
    assert_eq!(drawn, 2);
    assert_eq!(diamonds(&mesh).last().unwrap().1, loud);
}

/// Scrolling moves the marks; it never changes which hits share one.
#[test]
fn scrolling_never_regroups_the_marks() {
    let hits: Vec<OverviewHit> = (0..4000).map(|i| hit(f64::from(i) * 61.0, 60, 1)).collect();
    let marks = marks(&hits);
    let duration = 244_000.0;
    let times = |scroll: f64| {
        let mut view = View::default();
        view.set_zoom(4.0);
        view.scroll = scroll;
        let m = view.mapping(INSIDE.left(), INSIDE.width(), duration);
        let (mesh, _) = row_mesh(&marks, INSIDE, &m, &Look { snap: false, ..look(1.0, 3.0) }, None);
        diamonds(&mesh).iter().map(|(r, _)| m.ms_at(r.center().x).round() as i64).collect::<Vec<_>>()
    };
    let (a, b) = (times(0.20), times(0.2013));
    let both = |t: &&i64| **t > 52_000 && **t < 105_000;
    let (a, b): (Vec<&i64>, Vec<&i64>) = (a.iter().filter(both).collect(), b.iter().filter(both).collect());
    assert!(a.len() > 100 && a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| (**a - **b).abs() <= 1), "{} {}", a.len(), b.len());
}

/// Every centre and guide line lands on a physical pixel at a fractional scale.
#[test]
fn marks_snap_to_physical_pixels() {
    let hits: Vec<OverviewHit> = (0..50).map(|i| hit(37.3 * f64::from(i) + 11.1, 60, 1 << (i % 3))).collect();
    for (ppp, zoom) in [(1.25, 1.0), (1.5, 3.3), (2.0, 8.0)] {
        let (mesh, _) = row_mesh(&marks(&hits), INSIDE, &mapping(zoom, 2000.0), &look(ppp, 2.5), None);
        assert!(!diamonds(&mesh).is_empty());
        let centres = diamonds(&mesh).into_iter().flat_map(|(r, _)| [r.center().x, r.center().y]);
        let guides = of_color(&mesh, GUIDE).into_iter().flat_map(|r| [r.left(), r.right(), r.top(), r.bottom()]);
        for c in centres.chain(guides).map(|c| c * ppp) {
            assert!((c - c.round()).abs() < 1e-2, "{c} at {ppp}x scale");
        }
    }
}

#[test]
fn plain_hits_after_the_last_hitsound_are_grey_dots() {
    let hits = [hit(1000.0, 60, 0b01), hit(2000.0, 60, 0b11), hit(3000.0, 60, 0b01), hit(6000.0, 60, 0b01)];
    let sounds = DiffSounds { hitsounds: 1, last_hitsound_ms: Some(2000.0), ..DiffSounds::default() };
    let marks = row_marks(&hits, &sounds, None);
    assert_eq!(marks.dots, vec![3000.0, 6000.0]);
    assert_eq!(marks.lanes, vec![vec![(1000.0, 60), (2000.0, 60)], vec![(2000.0, 60)]]);
    let (mesh, drawn) = row_mesh(&marks, INSIDE, &mapping(1.0, 10_000.0), &look(1.0, 2.5), None);
    assert_eq!((drawn, of_color(&mesh, GREY).len()), (5, 2));
    let none = row_marks(&hits, &DiffSounds::default(), None);
    assert_eq!((none.lanes.len(), none.dots.len()), (0, 4), "no hitsounds: only dots");
    assert_eq!(row_mesh(&none, INSIDE, &mapping(1.0, 10_000.0), &look(1.0, 2.5), None).1, 4);
}

fn finding(ms: f64, kind: FindingKind, add: &[SampleIdentity], remove: &[SampleIdentity]) -> Finding {
    Finding { time: SongTime::from_ms(ms), place: Place::NoObject, kind, add: add.to_vec(), remove: remove.to_vec(), volume: None, mixed_gains: false }
}

#[test]
fn missing_and_different_hits_sit_on_their_sounds_lane() {
    let (normal, whistle, clap) =
        (lane(SampleSet::Soft, Hitsound::Normal, 1), lane(SampleSet::Soft, Hitsound::Whistle, 1), lane(SampleSet::Drum, Hitsound::Clap, 3));
    let sounds = DiffSounds { lanes: vec![normal.clone(), whistle.clone()], hitsounds: 1, last_hitsound_ms: Some(9000.0) };
    let report = IntegrityReport {
        findings: vec![
            finding(4000.0, FindingKind::Missing, std::slice::from_ref(&clap), &[]),
            finding(2000.0, FindingKind::MissingAndExtra, std::slice::from_ref(&clap), std::slice::from_ref(&whistle)),
            finding(3000.0, FindingKind::VolumeOnly, &[], &[]),
        ],
        ..IntegrityReport::default()
    };
    let marks = row_marks(&[hit(1000.0, 60, 0b01), hit(2000.0, 60, 0b11), hit(5000.0, 60, 0b01)], &sounds, Some(&report));
    assert_eq!(marks.names, [&normal, &whistle, &clap].map(dawsu_application::lane_name), "the clap it never plays gets a lane of its own");
    assert_eq!(marks.missing, vec![vec![], vec![], vec![2000.0, 4000.0]]);
    assert_eq!(marks.different, vec![vec![], vec![2000.0], vec![]]);
    let m = mapping(1.0, 10_000.0);
    let (mesh, drawn) = row_mesh(&marks, INSIDE, &m, &look(1.0, 3.0), None);
    assert_eq!(drawn, 4, "only hits count");
    let (_, centre) = lane_centres(INSIDE, 3);
    // A hollow diamond has two colored rings of corners.
    let missing = of_color(&mesh, RED);
    assert_eq!(missing.len(), 4);
    assert!(missing.iter().all(|r| (r.center().y - centre(2)).abs() <= 0.5), "{missing:?}");
    let ring = of_color(&mesh, GOLD);
    assert_eq!(ring.len(), 2);
    assert!((ring[0].center().x - m.x_of(2000.0)).abs() <= 0.5 && ring[0].width() > 2.0 * 3.0, "around the diamond: {ring:?}");
    // Zoomed in on 4.4 to 5.6 s, where neither stands.
    let (mesh, _) = row_mesh(&marks, INSIDE, &mapping(8.0, 10_000.0), &look(1.0, 3.0), None);
    assert!(of_color(&mesh, RED).is_empty() && of_color(&mesh, GOLD).is_empty(), "marks outside the view are left out");
    assert_eq!(diamonds(&mesh).len(), 1, "the hit at 5 s stays");
}

#[test]
fn a_row_of_several_sounds_says_how_many_more() {
    let lanes: Vec<SampleIdentity> = (1..=20).map(|i| lane(SampleSet::Drum, Hitsound::Clap, i)).collect();
    let hits: Vec<OverviewHit> = (0..20u64).map(|i| hit(i as f64 * 100.0, 60, 1 << i)).collect();
    let sounds = DiffSounds { lanes: lanes.clone(), hitsounds: 20, last_hitsound_ms: Some(1900.0) };
    let marks = row_marks(&hits, &sounds, None);
    assert_eq!(marks.names.len(), MAX_LANE_ROWS);
    assert!(marks.names[0].starts_with(&dawsu_application::lane_name(&lanes[0])) && marks.names[0].contains(" +"), "{:?}", marks.names);
}

#[test]
fn a_curve_gives_the_hits_inside_it_their_color() {
    let curve = VolumeEnvelope::new(vec![
        VolumePoint { time_ms: 2000, volume: 20, curve: CurveKind::Linear },
        VolumePoint { time_ms: 4000, volume: 100, curve: CurveKind::Linear },
    ]);
    let marks = marks(&[hit(1000.0, 60, 1), hit(2000.0, 60, 1), hit(4000.0, 60, 1), hit(5000.0, 60, 1)]);
    let (mesh, _) = row_mesh(&marks, INSIDE, &mapping(1.0, 10_000.0), &look(1.0, 2.5), Some(&curve));
    let mut colors: Vec<(f32, Color32)> = diamonds(&mesh).iter().map(|(r, c)| (r.center().x, *c)).collect();
    colors.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(colors.iter().map(|c| c.1).collect::<Vec<_>>(), [60, 20, 100, 60].map(crate::timeline::overview_colour));
}

/// Only the visible part of the song draws, and a dense row stays small: 6 rows x 2000 hits.
#[test]
fn dense_rows_stay_small_and_cull_to_the_view() {
    let duration = 240_000.0;
    let rows: Vec<RowMarks> = (0..6u64)
        .map(|r| marks(&(0..2000u64).map(|i| hit(i as f64 * 117.0 + r as f64, (i % 100) as u8, 1 << ((i * 7 + r) % 12))).collect::<Vec<_>>()))
        .collect();
    for (zoom, radius) in [(1.0_f32, 2.2), (8.0, 4.0)] {
        let m = mapping(zoom, duration);
        let meshes: Vec<(Mesh, usize)> = rows.iter().map(|marks| row_mesh(marks, INSIDE, &m, &look(1.0, radius), None)).collect();
        for ((mesh, drawn), marks) in meshes.iter().zip(&rows) {
            let (start, end) = m.window();
            let visible: usize = marks.lanes.iter().map(|lane| lane.iter().filter(|h| h.0 >= start - 400.0 && h.0 <= end + 400.0).count()).sum();
            assert!(*drawn <= visible, "culled to the view: {drawn} of {visible}");
            // One mark for each diamond's width at most.
            assert!(*drawn <= (INSIDE.width() / (2.0 * radius * SHARE)).ceil() as usize * marks.lanes.len() + marks.lanes.len());
            assert_eq!(mesh.vertices.len(), 8 * drawn + 4 * marks.lanes.len());
        }
    }
}
