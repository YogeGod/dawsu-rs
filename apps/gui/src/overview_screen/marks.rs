//! A difficulty's hits as small diamonds: one row of them for each sound, in the volume's color,
//! with a hollow diamond where the main difficulty has a hit this one misses, a ring around a hit
//! only this one has, and grey dots after the last hitsound. The lane order is the editor's
//! Objects overview strip's first-sounding order. This mapset view groups it into at most ten rows.
//!
//! Everything is one mesh for each row. egui does not smooth the edges of a mesh, so every shape
//! brings its own rim: a copy of its corners a little further out, fully transparent.

use super::view::Mapping;
use dawsu_application::mapset_overview::{DiffSounds, OverviewHit, lane_count};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::integrity::{FindingKind, IntegrityReport};
use dawsu_hitsounding::volume_envelope::VolumeEnvelope;
use eframe::egui::{Color32, Mesh, Pos2, Rect, Vec2, pos2, vec2};

/// The most lane rows a difficulty shows in the mapset view.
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

/// The lane row (from 0) and the row count a lane slot draws on, of `lanes` lanes.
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
#[path = "../../../../tests/apps/gui/unit/overview_screen/marks.rs"]
pub(crate) mod tests;
