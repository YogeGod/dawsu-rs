//! Segments, runs and line placement for the volume-curve rasterizer (plan P3-05 § 3.3 with
//! § 8.1 M2 and M4 and § 8.2 m1-m3).
//!
//! Every timing line starts a segment; a sound belongs to the last line at or before its lookup.
//! Inside a segment the sounds are walked in lookup order. Before each sound there is one
//! **boundary**: the segment line itself for the first sound (edit a green line, or add a green
//! line on or after a red line), otherwise a window `(previous lookup, this lookup]` that takes one
//! added green line. A boundary that cannot take a line joins its sounds into one **cluster**,
//! which must play one volume. When its targets differ, a cluster whose first boundary takes a
//! line plays its first sound's target and the sounds that miss their own are reported (owner
//! decision 2026-12-05, R-RV-PACK1 choice 2). A cluster that holds a sound pinned to its old
//! volume or a sound before the first line or red line, or has no boundary at all, keeps the
//! volume in force, and its changed sounds are reported. Then every change of target writes exactly one line, at its
//! boundary.
//!
//! Sounds whose lookup is before the first timing line read the first line (`SamplePointAt`): they
//! open the first line's segment, they share one cluster (nothing may go before the first line),
//! and only an edit of the first line or a line on its exact time reaches them.

use crate::green_line_text::{beat_length_text, meter_and_effects, points_at_or_before, time_text};
use crate::lazer::control_points::{ControlPoints, default_sample_set};
use dawsu_osu_format::{LineId, OsuFile};
use std::collections::BTreeSet;

/// One line-reading sound to place. Times are lazer times (raw file time plus the format offset).
#[derive(Debug, Clone)]
pub(super) struct Item {
    /// Index of the sound in the rasterizer's sound list.
    pub sound: usize,
    /// The first and last lookup of the sound (a slider's head at start + 5, its body at start + 6).
    pub first: f64,
    pub last: f64,
    /// The object time the curve is read at; an added line prefers this time.
    pub time: f64,
    pub target: i32,
    /// The volume the sound plays now (for a slider unit: the head's, then the body's).
    pub old: i32,
    pub body_old: i32,
    /// A slider head and body that are placed together.
    pub unit: bool,
    /// The sound must keep its old volume.
    pub pinned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Report {
    TooClose,
    BeforeFirstLine,
}

#[derive(Debug, Default)]
pub(super) struct Placed {
    pub added: usize,
    pub edited: usize,
    /// Reported sounds, once each, in the order they were found, with the volume they play
    /// instead of their target: `None` keeps the old volume, `Some(v)` plays the cluster's `v`.
    pub reported: Vec<(usize, Report, Option<i32>)>,
}

struct Line {
    id: LineId,
    raw: f64,
    time: f64,
    red: bool,
    zero_bank: bool,
}

#[derive(Debug, Clone, Copy)]
enum Action {
    Edit(LineId, bool),
    /// Add a green line at this raw file time.
    Insert(f64),
}

/// Places the lines that make `items` play their targets, editing `out` (a copy of `input`).
pub(super) fn place(out: &mut OsuFile, input: &OsuFile, offset: f64, items: Vec<Item>) -> Placed {
    let mut placed = Placed::default();
    let mut lines: Vec<Line> = input
        .timing_points()
        .iter()
        .map(|tp| Line { id: tp.line(), raw: tp.time(), time: tp.time() + offset, red: tp.uninherited(), zero_bank: tp.sample_set() == Some(0) })
        .collect();
    // Red before green at one time, file order otherwise (`cleanup.rs`, lazer's pending flush).
    lines.sort_by(|a, b| a.time.total_cmp(&b.time).then_with(|| b.red.cmp(&a.red)));
    let ms = |raw: f64| raw.round() as i64;
    let first_red_ms = lines.iter().filter(|l| l.red).map(|l| ms(l.raw)).min();

    let Some(first_line) = lines.first() else {
        // No timing line: nothing can be written, and every sound reads the default point.
        for it in items.iter().filter(|it| it.target != it.old) {
            report(&mut placed, it.sound, Report::BeforeFirstLine, None);
        }
        return placed;
    };
    let seg_of = |t: f64| lines.partition_point(|l| l.time <= t).checked_sub(1);
    let first_holder = seg_of(first_line.time).expect("the first line is at or before its own time");

    // Split slider units whose head and body read different lines: both keep their volumes.
    let mut by_segment: Vec<Vec<(Item, bool)>> = (0..lines.len()).map(|_| Vec::new()).collect();
    // The first sound at or after the first line, with its target (plan § 8.1 M2 (2)).
    let mut next_after_first: Option<(f64, i32)> = None;
    for it in items {
        let (head_seg, body_seg) = (seg_of(it.first), seg_of(it.last));
        let mut parts = vec![it.clone()];
        if it.unit && head_seg != body_seg {
            report(&mut placed, it.sound, Report::TooClose, None);
            let head = Item { last: it.first, target: it.old, pinned: true, unit: false, ..it.clone() };
            let body = Item { first: it.last, old: it.body_old, target: it.body_old, pinned: true, unit: false, ..it };
            parts = vec![head, body];
        }
        for p in parts {
            let seg = seg_of(p.first);
            if seg.is_some() && next_after_first.is_none_or(|(t, _)| p.first < t) {
                next_after_first = Some((p.first, p.target));
            }
            by_segment[seg.unwrap_or(first_holder)].push((p, seg.is_none()));
        }
    }

    let cp = ControlPoints::from_file(input);
    // Every green line's millisecond, and every one a boundary may write: never two on one.
    let mut taken: BTreeSet<i64> = input.timing_points().iter().filter(|tp| !tp.uninherited()).map(|tp| ms(tp.time())).collect();
    for (seg, mut seg_items) in by_segment.into_iter().enumerate() {
        if seg_items.is_empty() {
            continue;
        }
        seg_items.sort_by(|a, b| a.0.first.total_cmp(&b.0.first).then_with(|| a.0.last.total_cmp(&b.0.last)));
        let line = &lines[seg];
        let v = cp.sample_point_at(line.time).map_or(100, |p| p.volume);
        if v <= crate::rules::MINIMUM_PLAYED_VOLUME {
            // Frozen: a mapper's mute is never edited and nothing goes inside it.
            continue;
        }
        // Never before the first red line's millisecond, never on another green line's.
        let ok = |raw: f64, taken: &BTreeSet<i64>| first_red_ms.is_some_and(|r| ms(raw) >= r) && !taken.contains(&ms(raw));

        // One boundary before each sound.
        let mut bounds: Vec<Option<Action>> = Vec::with_capacity(seg_items.len());
        for k in 0..seg_items.len() {
            let (it, pre) = (&seg_items[k].0, seg_items[k].1);
            let action = if k == 0 {
                if !line.red {
                    Some(Action::Edit(line.id, line.zero_bank))
                } else {
                    // A green line before the red line would lose to it: on the red line's own time,
                    // or later at the object time while that is still at or before the lookup.
                    let c1 = it.time.round();
                    let raw = if !pre && c1 >= line.time && c1 <= it.first { c1 - offset } else { line.raw };
                    ok(raw, &taken).then_some(Action::Insert(raw))
                }
            } else if pre {
                None
            } else {
                // Strictly after the previous lookup, and strictly after the first line when the
                // previous sound is before it (a line on that time would reach it too).
                let lo = seg_items[k - 1].0.last.max(if seg_items[k - 1].1 { line.time } else { f64::NEG_INFINITY });
                [it.time.round(), lo.floor() + 1.0].into_iter().find(|&c| c > lo && c <= it.first && ok(c - offset, &taken)).map(|c| Action::Insert(c - offset))
            };
            if let Some(Action::Insert(raw)) = action {
                taken.insert(ms(raw));
            }
            bounds.push(action);
        }

        // Clusters: sounds no boundary can separate play one volume.
        let mut k = 0;
        while k < seg_items.len() {
            let mut end = k + 1;
            while end < seg_items.len() && bounds[end].is_none() {
                end += 1;
            }
            let cluster = &seg_items[k..end];
            let t0 = cluster[0].0.target;
            let mixed = cluster.iter().any(|(it, _)| it.pinned || it.target != t0) || (bounds[k].is_none() && t0 != v);
            if mixed {
                // The first sound's target wins when its boundary takes a line; a pinned sound, no
                // boundary, or a sound before the first line or red line (plan § 8.1 M2) keeps `v`.
                let before_first = |it: &Item, pre: bool| pre || first_red_ms.is_none_or(|r| ms(it.first - offset) < r);
                let first_wins = bounds[k].is_some() && !cluster.iter().any(|(it, pre)| it.pinned || before_first(it, *pre));
                let plays = if first_wins { t0 } else { v };
                for (it, pre) in &seg_items[k..end] {
                    if it.target != plays && !it.pinned {
                        let kind = if before_first(it, *pre) { Report::BeforeFirstLine } else { Report::TooClose };
                        report(&mut placed, it.sound, kind, first_wins.then_some(plays));
                    }
                }
                for (it, _) in &mut seg_items[k..end] {
                    it.target = plays;
                }
            }
            k = end;
        }

        // Plan § 8.1 M2 (2)-(4): the first line (or a line on its time) carries the pre-first-line
        // sounds only when they share the target of the run after them; otherwise the first line is
        // left, those sounds keep its volume and are reported, and the run gets its own line.
        // The run is the next sound after the first line even when a line separates them (one the
        // rasterizer added earlier), so a second pass decides the same way and the bytes converge.
        let pre_end = seg_items.iter().take_while(|(_, pre)| *pre).count();
        let run_target = seg_items.get(pre_end).map(|(it, _)| it.target).or(next_after_first.map(|(_, t)| t));
        if pre_end > 0 && run_target.is_some_and(|t| t != seg_items[0].0.target) {
            for (it, _) in &mut seg_items[..pre_end] {
                if it.target != v && !it.pinned {
                    report(&mut placed, it.sound, Report::BeforeFirstLine, None);
                }
                it.target = v;
            }
        }

        // Runs: one line per change of target, at its boundary.
        let mut cur = v;
        for (k, (it, _)) in seg_items.iter().enumerate() {
            if it.target == cur {
                continue;
            }
            match bounds[k] {
                Some(Action::Edit(id, zero_bank)) => {
                    if out.set_field(id, 5, &it.target.to_string()).is_ok() {
                        if zero_bank {
                            let _ = out.set_field(id, 3, "2");
                        }
                        placed.edited += 1;
                    }
                }
                Some(Action::Insert(raw)) => {
                    out.insert_green_line(&green_line(input, offset, raw, it.target));
                    placed.added += 1;
                }
                // Clusters guarantee a boundary at every change; the self-check catches a miss.
                None => continue,
            }
            cur = it.target;
        }
    }
    placed
}

fn report(placed: &mut Placed, sound: usize, kind: Report, plays: Option<i32>) {
    if !placed.reported.iter().any(|(s, _, _)| *s == sound) {
        placed.reported.push((sound, kind, plays));
    }
}

/// A green line at raw time `raw` with `volume`, copying the sample set, index, slider velocity,
/// meter and effects of the line in force there.
fn green_line(input: &OsuFile, offset: f64, raw: f64, volume: i32) -> String {
    let x = raw + offset;
    let in_force = points_at_or_before(input, offset, x);
    let last = in_force.last();
    let set = crate::rules::ClientRules::Stable.timing_bank(last.and_then(|tp| tp.sample_set()), default_sample_set(input));
    let set = if set == 0 { 1 } else { set };
    let index = last.and_then(|tp| tp.sample_index()).unwrap_or(0);
    let (meter, effects) = meter_and_effects(input, offset, x);
    format!("{},{},{meter},{set},{index},{volume},0,{effects}", time_text(raw), beat_length_text(input, offset, x))
}
