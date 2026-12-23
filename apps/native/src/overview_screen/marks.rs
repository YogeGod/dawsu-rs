//! A difficulty's hits as small diamonds: one row of them for each sound, in the volume's color,
//! with a hollow diamond where the main difficulty has a hit this one misses, a ring around a hit
//! only this one has, and grey dots after the last hitsound. The lane order is the editor's
//! Objects overview strip's (`timeline::overview_dots`: first-sounding order, at most 10 rows).
//!
//! Everything is one mesh for each row. egui does not smooth the edges of a mesh, so every shape
//! brings its own rim: a copy of its corners a little further out, fully transparent.

use super::view::Mapping;
use dawsu_application::mapset_overview::{DiffSounds, OverviewHit, lane_count};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::integrity::{FindingKind, IntegrityReport};
use dawsu_hitsounding::volume_envelope::VolumeEnvelope;
use eframe::egui::{Color32, Mesh, Pos2, Rect, Vec2, pos2, vec2};

/// The most lane rows a difficulty shows (as the editor's `overview_dots`).
pub(crate) const MAX_LANE_ROWS: usize = 10;
/// Half the rim's width in physical pixels, along the axes: the slanted edges of a diamond then
/// fade over about one pixel.
const RIM_PX: f32 = 0.7;
/// Marks on one lane closer together than this share of a diamond's width are drawn as one.
const SHARE: f32 = 0.9;
/// A missing hit's line and a ring's line, in points.
const LINE: f32 = 1.2;
/// A missing hit is at least this large, so it stays hollow in a low row.
const MISSING_R: f32 = 3.8;
/// How much wider than its diamond a ring is.
const RING: f32 = 2.6;
/// A dot's radius, in points.
const DOT_R: f32 = 1.7;

/// One row's marks by lane: the lane rows that have marks (top to bottom), and for each its marks
/// sorted by time (finite times only).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RowMarks {
    /// The editor lane row (`lane_row`) each shown lane stands for, ascending.
    pub(crate) rows: Vec<usize>,
    /// Per shown lane, `(time, volume)` of its hits.
    pub(crate) lanes: Vec<Vec<(f64, u8)>>,
    /// Per shown lane, when the main difficulty plays its sound and this one does not.
    pub(crate) missing: Vec<Vec<f64>>,
    /// Per shown lane, when only this difficulty plays its sound.
    pub(crate) different: Vec<Vec<f64>>,
    /// The hits after the last hitsound: plain hitnormals, one grey dot each.
    pub(crate) dots: Vec<f64>,
    /// Per shown lane, its sound as the editor names it ("Drum Clap 3").
    pub(crate) names: Vec<String>,
}

/// The lane row (from 0) and the row count a lane slot draws on, of `lanes` lanes: the editor's
/// `overview_dots` spread, at most `MAX_LANE_ROWS` rows.
pub(crate) fn lane_row(slot: usize, lanes: usize) -> (usize, usize) {
    let count = lanes.min(MAX_LANE_ROWS);
    let row = if count > 1 { slot.min(lanes - 1) * (count - 1) / (lanes - 1).max(1) } else { 0 };
    (row, count)
}

/// The distinct lane rows a hit draws on, of `lanes` lanes.
pub(crate) fn mark_rows(hit: &OverviewHit, lanes: usize) -> Vec<usize> {
    let mut rows: Vec<usize> = hit.lanes().map(|slot| lane_row(slot, lanes).0).collect();
    rows.dedup();
    rows
}

/// Groups a row's hits by the lane rows they sound on, with the sounds `report` finds missing or
/// different. A missing sound the difficulty never plays gets a lane after its own. Only lane rows
/// with marks are shown; a hit on two lanes of one row counts once there.
pub(crate) fn row_marks(hits: &[OverviewHit], sounds: &DiffSounds, report: Option<&IntegrityReport>) -> RowMarks {
    let own = lane_count(hits).max(sounds.lanes.len());
    let mut unplayed: Vec<&SampleIdentity> = Vec::new();
    // `(slot, time, missing)`; a slot past `own` is a lane of `unplayed`.
    let mut findings: Vec<(usize, f64, bool)> = Vec::new();
    for f in report.iter().flat_map(|r| &r.findings).filter(|f| f.kind != FindingKind::VolumeOnly && f.time.ms().is_finite()) {
        for (lane, missing) in f.add.iter().map(|l| (l, true)).chain(f.remove.iter().map(|l| (l, false))) {
            let slot = sounds.lanes.iter().position(|l| l == lane).unwrap_or_else(|| {
                let at = unplayed.iter().position(|l| *l == lane).unwrap_or_else(|| {
                    unplayed.push(lane);
                    unplayed.len() - 1
                });
                own + at
            });
            findings.push((slot, f.time.ms(), missing));
        }
    }
    let lanes = own + unplayed.len();
    let mut full = RowMarks { rows: (0..MAX_LANE_ROWS).collect(), ..RowMarks::default() };
    full.lanes = vec![Vec::new(); MAX_LANE_ROWS];
    full.missing = vec![Vec::new(); MAX_LANE_ROWS];
    full.different = vec![Vec::new(); MAX_LANE_ROWS];
    let mut played = vec![false; lanes];
    for hit in hits.iter().filter(|h| h.0.is_finite()) {
        if sounds.last_hitsound_ms.is_none_or(|last| hit.0 > last) {
            full.dots.push(hit.0);
            continue;
        }
        hit.lanes().for_each(|slot| played[slot] = true);
        for row in mark_rows(hit, lanes) {
            full.lanes[row].push((hit.0, hit.1));
        }
    }
    for &(slot, ms, missing) in &findings {
        played[slot] = true;
        let row = lane_row(slot, lanes).0;
        (if missing { &mut full.missing } else { &mut full.different })[row].push(ms);
    }
    full.dots.sort_by(f64::total_cmp);
    let mut out = RowMarks { dots: full.dots, ..RowMarks::default() };
    for row in 0..MAX_LANE_ROWS {
        let (mut hits, mut missing, mut different) =
            (std::mem::take(&mut full.lanes[row]), std::mem::take(&mut full.missing[row]), std::mem::take(&mut full.different[row]));
        if hits.is_empty() && missing.is_empty() && different.is_empty() {
            continue;
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        missing.sort_by(f64::total_cmp);
        different.sort_by(f64::total_cmp);
        out.rows.push(row);
        out.lanes.push(hits);
        out.missing.push(missing);
        out.different.push(different);
        out.names.push(row_name(row, lanes, &played, |slot| if slot < own { sounds.lanes.get(slot) } else { unplayed.get(slot - own).copied() }));
    }
    out
}

/// The name of a lane row: its first sound, and how many more share the row past 10 sounds.
fn row_name<'a>(row: usize, lanes: usize, played: &[bool], lane: impl Fn(usize) -> Option<&'a SampleIdentity>) -> String {
    let mut slots = (0..lanes).filter(|&slot| played[slot] && lane_row(slot, lanes).0 == row);
    let name = slots.next().and_then(lane).map(dawsu_application::lane_name).unwrap_or_default();
    match slots.count() {
        0 => name,
        more => format!("{name} +{more}"),
    }
}

/// How a row's marks look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) pixels_per_point: f32,
    /// A diamond's half width and height, in points.
    pub(crate) radius: f32,
    /// The faint line through each lane.
    pub(crate) guide: Color32,
    pub(crate) missing: Color32,
    pub(crate) different: Color32,
    pub(crate) dot: Color32,
    /// Puts every mark on whole pixels. Off while the picture moves, where that would jitter.
    pub(crate) snap: bool,
}

/// The height of one lane and the centre of lane `i`, of `n` lanes in `inside`.
pub(crate) fn lane_centres(inside: Rect, n: usize) -> (f32, impl Fn(usize) -> f32) {
    let h = inside.height() / n.max(1) as f32;
    (h, move |i: usize| inside.top() + (i as f32 + 0.5) * h)
}

/// The diamond with its rim: 4 inner corners in `color`, then 4 transparent outer ones. `r` and
/// the rim in points.
pub(crate) fn push_diamond(mesh: &mut Mesh, at: Pos2, r: Vec2, rim: f32, color: Color32) {
    let base = mesh.vertices.len() as u32;
    for (grow, color) in [(-rim, color), (rim, Color32::TRANSPARENT)] {
        let (x, y) = ((r.x + grow).max(0.0), (r.y + grow).max(0.0));
        for corner in [vec2(0.0, -y), vec2(x, 0.0), vec2(0.0, y), vec2(-x, 0.0)] {
            mesh.colored_vertex(at + corner, color);
        }
    }
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
    push_band(mesh, base, base + 4);
}

/// Joins two rings of 4 corners.
fn push_band(mesh: &mut Mesh, inner: u32, outer: u32) {
    for i in 0..4 {
        let j = (i + 1) % 4;
        mesh.add_triangle(inner + i, outer + i, outer + j);
        mesh.add_triangle(inner + i, outer + j, inner + j);
    }
}

/// A hollow diamond: a line of `line` points inside `r`, soft on both sides (4 rings of corners).
fn push_hollow(mesh: &mut Mesh, at: Pos2, r: Vec2, line: f32, rim: f32, color: Color32) {
    let base = mesh.vertices.len() as u32;
    // Along the axes a slanted line of `line` points is this much longer.
    let line = line * std::f32::consts::SQRT_2;
    for (grow, color) in [(-rim, color), (rim, Color32::TRANSPARENT), (rim - line, color), (-line - rim, Color32::TRANSPARENT)] {
        let (x, y) = ((r.x + grow).max(0.0), (r.y + grow).max(0.0));
        for corner in [vec2(0.0, -y), vec2(x, 0.0), vec2(0.0, y), vec2(-x, 0.0)] {
            mesh.colored_vertex(at + corner, color);
        }
    }
    push_band(mesh, base, base + 4);
    push_band(mesh, base + 8, base);
    push_band(mesh, base + 12, base + 8);
}

/// Calls `each` with the time and the loudest volume of every group of marks closer than `apart`
/// ms to the group's first, for groups inside `start..=end`. Groups are counted from the song's
/// start, so scrolling never regroups them.
fn grouped(times: impl Iterator<Item = (f64, u8)>, apart: f64, (start, end): (f64, f64), mut each: impl FnMut(f64, u8)) {
    let mut group: Option<(f64, u8)> = None;
    let mut out = |(ms, volume): (f64, u8)| {
        if ms >= start && ms <= end {
            each(ms, volume);
        }
    };
    for (ms, volume) in times {
        if ms > end + apart {
            break;
        }
        match &mut group {
            Some((first, loud)) if ms - *first < apart => *loud = (*loud).max(volume),
            _ => {
                if let Some(done) = group.replace((ms, volume)) {
                    out(done);
                }
            }
        }
    }
    if let Some(done) = group {
        out(done);
    }
}

/// The row's mesh and how many hits it shows (diamonds and dots, after grouping): guide lines,
/// dots, diamonds with the quiet ones first, then missing hits and rings. `curve` gives the hits
/// inside it their volume, for the colors while a volume curve is drawn.
pub(crate) fn row_mesh(marks: &RowMarks, inside: Rect, m: &Mapping, look: &Look, curve: Option<&VolumeEnvelope>) -> (Mesh, usize) {
    let mut mesh = Mesh::default();
    let n = marks.lanes.len();
    if !m.valid() || inside.height() <= 0.0 || inside.width() <= 0.0 {
        return (mesh, 0);
    }
    let ppp = if look.pixels_per_point.is_finite() && look.pixels_per_point > 0.0 { look.pixels_per_point } else { 1.0 };
    let whole = |v: f32| (v * ppp).round() / ppp;
    let place = |x: f32, y: f32| if look.snap { pos2(whole(x), whole(y)) } else { pos2(x, y) };
    let rim = RIM_PX / ppp;
    let (lane_h, centre) = lane_centres(inside, n);
    let (left, right) = (whole(m.x_of(0.0).max(inside.left())), whole(m.x_of(m.duration).min(inside.right())));
    if right > left {
        for lane in 0..n {
            let y = (centre(lane) * ppp).floor() / ppp;
            mesh.add_colored_rect(Rect::from_min_max(pos2(left, y), pos2(right, y + 1.0 / ppp)), look.guide);
        }
    }
    let radius = if look.radius.is_finite() { look.radius.max(1.0) } else { 1.0 };
    let r = vec2(radius, radius.min((lane_h * 0.5).max(1.0)));
    let (start, end) = m.window();
    let seen = |r: f32| {
        let reach = f64::from(r + 1.0) * m.ms_per_px();
        (start - reach, end + reach)
    };
    let apart = |r: f32| f64::from(2.0 * r * SHARE) * m.ms_per_px();
    let mut shown = 0;
    // The dots have no lane: they sit in the middle.
    let dot = vec2(DOT_R, DOT_R.min(inside.height() * 0.5));
    grouped(marks.dots.iter().map(|&ms| (ms, 0)), apart(DOT_R) * 1.6, seen(DOT_R), |ms, _| {
        push_diamond(&mut mesh, place(m.x_of(ms), inside.center().y), dot, rim, look.dot);
        shown += 1;
    });
    let mut hits: Vec<(u8, usize, f64)> = Vec::new();
    for (lane, of) in marks.lanes.iter().enumerate() {
        let volume = |&(ms, volume): &(f64, u8)| (ms, curve.and_then(|c| c.level_at(ms)).map_or(volume, |v| v.round().clamp(0.0, 100.0) as u8));
        grouped(of.iter().map(volume), apart(radius), seen(radius), |ms, volume| hits.push((volume, lane, ms)));
    }
    hits.sort_by_key(|hit| hit.0);
    mesh.reserve_vertices(8 * hits.len());
    mesh.reserve_triangles(10 * hits.len());
    for &(volume, lane, ms) in &hits {
        push_diamond(&mut mesh, place(m.x_of(ms), centre(lane)), r, rim, crate::timeline::overview_colour(i32::from(volume)));
    }
    shown += hits.len();
    let missing = (radius + 0.4).max(MISSING_R);
    let hollow = vec2(missing, missing.min((lane_h * 0.5).max(1.0) + 0.4));
    for (lane, times) in marks.missing.iter().enumerate() {
        grouped(times.iter().map(|&ms| (ms, 0)), apart(missing), seen(missing), |ms, _| {
            push_hollow(&mut mesh, place(m.x_of(ms), centre(lane)), hollow, LINE, rim, look.missing);
        });
    }
    for (lane, times) in marks.different.iter().enumerate() {
        grouped(times.iter().map(|&ms| (ms, 0)), apart(radius), seen(radius + RING), |ms, _| {
            push_hollow(&mut mesh, place(m.x_of(ms), centre(lane)), r + vec2(RING, RING), LINE, rim, look.different);
        });
    }
    (mesh, shown)
}

#[cfg(test)]
mod tests {
    use super::super::view::View;
    use super::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, SongTime, Sound};
    use dawsu_hitsounding::integrity::Finding;
    use dawsu_hitsounding::model::Place;
    use dawsu_hitsounding::volume_envelope::{CurveKind, VolumePoint};

    const INSIDE: Rect = Rect { min: Pos2 { x: 100.0, y: 50.0 }, max: Pos2 { x: 1100.0, y: 90.0 } };
    const GUIDE: Color32 = Color32::from_rgba_unmultiplied_const(0xf5, 0xf5, 0xf7, 26);
    const RED: Color32 = Color32::from_rgb(255, 69, 58);
    const GOLD: Color32 = Color32::from_rgb(255, 214, 10);
    const GREY: Color32 = Color32::from_rgb(152, 152, 159);

    fn hit(ms: f64, volume: u8, mask: u64) -> OverviewHit {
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

    fn mapping(zoom: f32, duration: f64) -> Mapping {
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

    /// The lane rows are the ones the editor's Objects overview strip puts its dots on: the same
    /// lane order, the same 10-row cap.
    #[test]
    fn lane_rows_match_the_editor_overview_dots() {
        let (duration, columns) = (20_000.0, 300);
        // 14 lanes, so the 10-row cap spreads them; each lane first sounds at its own time.
        let hits: Vec<OverviewHit> =
            (0..14u64).map(|lane| hit(500.0 + lane as f64 * 1000.0, 40 + lane as u8, 1 << lane)).chain([hit(15_000.0, 80, 0b11_0000_0000_0101)]).collect();
        let marks = marks(&hits);
        let col = |ms: f64| ((ms / duration * columns as f64) as usize).min(columns - 1);
        let mut ours: Vec<(usize, usize)> =
            marks.lanes.iter().zip(&marks.rows).flat_map(|(lane, &row)| lane.iter().map(move |&(ms, _)| (col(ms), row))).collect();
        let moments: Vec<(f64, i32, Vec<usize>)> = hits.iter().map(|h| (h.0, i32::from(h.1), h.lanes().collect())).collect();
        let dots = crate::timeline::overview_dots(&moments, duration, columns);
        let mut editor: Vec<(usize, usize)> = dots.iter().map(|&(c, r, _, _)| (c, r)).collect();
        ours.sort_unstable();
        ours.dedup();
        editor.sort_unstable();
        assert_eq!(ours, editor);
        assert!(dots.iter().all(|d| d.2 == MAX_LANE_ROWS));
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
    /// Prints the build time per frame (all 6 rows) at 1x and 8x.
    #[test]
    fn dense_rows_stay_small_and_cull_to_the_view() {
        let duration = 240_000.0;
        let rows: Vec<RowMarks> = (0..6u64)
            .map(|r| marks(&(0..2000u64).map(|i| hit(i as f64 * 117.0 + r as f64, (i % 100) as u8, 1 << ((i * 7 + r) % 12))).collect::<Vec<_>>()))
            .collect();
        for (zoom, radius) in [(1.0_f32, 2.2), (8.0, 4.0)] {
            let m = mapping(zoom, duration);
            let started = std::time::Instant::now();
            let meshes: Vec<(Mesh, usize)> = rows.iter().map(|marks| row_mesh(marks, INSIDE, &m, &look(1.0, radius), None)).collect();
            let took = started.elapsed().as_secs_f64() * 1000.0;
            println!("6 rows x 2000 hits at {zoom}x: {took:.3} ms, {} vertices", meshes.iter().map(|(m, _)| m.vertices.len()).sum::<usize>());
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
}
