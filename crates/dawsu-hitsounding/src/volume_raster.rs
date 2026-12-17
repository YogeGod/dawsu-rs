//! The volume-curve rasterizer (plan P3-05, `docs/plans/2026-12-04-p3-05-volume-automation.md`
//! § 3.2-3.3 and § 8): turns one difficulty's volume curve (a **level**, 6..=100 %, over the span
//! from its first point to its last) into green-line volumes, with the fewest added lines.
//!
//! It is an encoder at the times of existing hit objects: it never reads audio and never creates,
//! moves or deletes a hit object (osu! Ranking Criteria, AGENTS.md guardrail 2). It edits existing
//! green-line volumes where it can, never writes a red line, never touches a line at or under 5 %
//! and never adds a green line before the first red line. Inside the span, a circle or spinner
//! that holds its own volume gets the curve value written into that volume part, and no green line
//! (owner decision OD2-A, `own_volume.rs`). Own volumes of 1-5 %, Hold objects and slider node
//! entries with their own volume are never changed and are reported.
//!
//! Before it returns, a self-check runs the hitsound rules on the output; any failure returns an
//! error and no file.

mod own_volume;
mod place;
#[cfg(test)]
mod tests;

use crate::decompile::{Decompiled, decompile};
use crate::lazer::control_points::offset_for;
use crate::rules::{self, Answer, Kind, MINIMUM_PLAYED_VOLUME, ObjectAnswer, PartKind, Sample};
use crate::verify::verify_envelope_preserved;
use crate::volume_envelope::{LEVEL_MIN_VOLUME, MAX_ENVELOPE_VOLUME, VolumeEnvelope};
use dawsu_osu_format::{HitObject, LineId, ObjectKind, OsuFile};
use std::collections::{BTreeSet, HashMap};
use std::fmt;

/// A rasterized difficulty.
#[derive(Debug, Clone)]
pub struct Raster {
    /// The patched file (the input, unchanged, when nothing needed a change).
    pub file: OsuFile,
    /// Green lines added.
    pub added: usize,
    /// Existing green lines whose volume was set.
    pub edited_lines: usize,
    /// Hit-object lines changed: circles and spinners whose own volume was set to the curve.
    pub edited_objects: usize,
    /// Raw file times of sounds that miss their target because no whole millisecond separates
    /// them from the sound before (or a mapper line splits a slider's head from its body): they
    /// play the first target of their cluster, or keep their volume when the cluster cannot take
    /// a line or holds a sound pinned to its old volume.
    pub too_close: Vec<f64>,
    /// The volume each sound in `too_close` plays instead, in the same order: `Some(v)` plays the
    /// first target `v` of its cluster, `None` keeps its volume.
    pub too_close_plays: Vec<Option<i32>>,
    /// Raw file times of sounds before the first timing line (or the first red line) whose
    /// target could not be met; they keep their volume.
    pub before_first_line: Vec<f64>,
    /// Sounds that read a line at or under 5 %, own volumes of 1-5 %, Hold objects and slider node
    /// entries with their own volume: never changed.
    pub frozen: usize,
    /// Raw file times of the frozen objects among them (own volumes of 1-5 %, Hold objects, slider
    /// node entries with their own volume), in object order: reported, never written.
    pub frozen_objects: Vec<f64>,
    /// Circles and spinners that hold their own volume above 5 %, in or out of the span.
    pub own_volume: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RasterError {
    /// A taiko, catch or mania difficulty.
    UnsupportedMode { mode: i32 },
    /// The output failed the self-check; nothing may be written.
    SelfCheck { time_ms: Option<f64>, detail: String },
}

impl fmt::Display for RasterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RasterError::UnsupportedMode { mode } => write!(f, "volume curves are not supported for game mode {mode}"),
            RasterError::SelfCheck { time_ms: Some(t), detail } => write!(f, "volume curve self-check failed at {t:.0} ms: {detail}"),
            RasterError::SelfCheck { time_ms: None, detail } => write!(f, "volume curve self-check failed: {detail}"),
        }
    }
}

impl std::error::Error for RasterError {}

/// Which part of an object a sound is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    /// A circle, or a spinner's end.
    Own,
    /// A slider's head and body together.
    Unit,
    /// A slider's body alone (its head holds its own volume).
    Body,
    /// A slider node: 0 is the head, then the repeats, then the tail.
    Node(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// No samples: plays nothing a line could change.
    DontCare,
    /// A circle or spinner with its own volume above 5 %.
    OwnVolume,
    /// A circle or spinner with an own volume of 1-5 % (or one the rules answer does not play).
    OwnFrozen,
    /// A Hold object: never written.
    Hold,
    /// A slider node entry with its own volume.
    NodeVolume,
    /// Reads the green line in force at its lookup.
    Line,
}

#[derive(Debug, Clone)]
struct Sound {
    which: Which,
    /// The object's line.
    line: LineId,
    /// The object's own volume part (0 for sliders and when missing).
    own: i32,
    first: f64,
    last: f64,
    /// Lazer time the curve is read at: the object, node or spinner end time.
    time: f64,
    played: Vec<i32>,
    class: Class,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    Skip,
    Old,
    Target(i32),
}

/// Rasterizes `curve` into `file` (see the module docs). `folder_files` lists the map folder's
/// sample files, as for `rules::answer`.
pub fn rasterize(file: &OsuFile, curve: &VolumeEnvelope, folder_files: &[String]) -> Result<Raster, RasterError> {
    let objects = match rules::answer(file, folder_files) {
        Answer::Objects(objects) => objects,
        Answer::UnsupportedMode { mode } => return Err(RasterError::UnsupportedMode { mode }),
    };
    let offset = offset_for(file.format_version());
    let pre = sounds(file, &objects);

    let (mut frozen, mut own_volume) = (0, 0);
    let mut frozen_objects = Vec::new();
    let mut writes = Vec::new();
    let mut expect = vec![Expect::Skip; pre.len()];
    let mut items = Vec::new();
    for (i, s) in pre.iter().enumerate() {
        match s.class {
            Class::DontCare => {}
            Class::OwnVolume => {
                own_volume += 1;
                expect[i] = match curve.level_at(s.time) {
                    Some(level) => {
                        let target = level_volume(level);
                        if target != s.own {
                            writes.push((s.line, target, s.first));
                        }
                        Expect::Target(target)
                    }
                    None => Expect::Old,
                };
            }
            Class::OwnFrozen | Class::NodeVolume | Class::Hold => {
                frozen += 1;
                frozen_objects.push(s.time - offset);
                expect[i] = Expect::Old;
                let old = s.played[0];
                if s.class == Class::Hold && s.own <= 0 && old > MINIMUM_PLAYED_VOLUME {
                    // It reads the line: pinned to its volume, so no line it reads changes.
                    items.push(place::Item {
                        sound: i,
                        first: s.first,
                        last: s.last,
                        time: s.time,
                        target: old,
                        old,
                        body_old: old,
                        unit: false,
                        pinned: true,
                    });
                }
            }
            Class::Line => {
                let (old, body_old) = (s.played[0], *s.played.last().unwrap_or(&s.played[0]));
                if old.max(body_old) <= MINIMUM_PLAYED_VOLUME {
                    frozen += 1;
                    expect[i] = Expect::Old;
                    continue;
                }
                let target = curve.level_at(s.time).map_or(old, level_volume);
                expect[i] = Expect::Target(target);
                let pinned = old != body_old;
                items.push(place::Item { sound: i, first: s.first, last: s.last, time: s.time, target, old, body_old, unit: s.which == Which::Unit, pinned });
            }
        }
    }

    let mut out = file.clone();
    let placed = place::place(&mut out, file, offset, items);
    let hit: HashMap<LineId, HitObject> = file.hit_objects().into_iter().map(|o| (o.line(), o)).collect();
    let cp = crate::lazer::control_points::ControlPoints::from_file(file);
    for (line, target, lookup) in &writes {
        let point = crate::compile_green::Point(cp.sample_point_at(*lookup));
        if !hit.get(line).is_some_and(|o| own_volume::write(&mut out, o, *target, &point.bank_number())) {
            return Err(fail(None, "an object's own volume could not be written"));
        }
    }
    let (mut too_close, mut too_close_plays, mut before_first_line) = (Vec::new(), Vec::new(), Vec::new());
    for (i, kind, plays) in &placed.reported {
        expect[*i] = plays.map_or(Expect::Old, Expect::Target);
        let raw = pre[*i].time - offset;
        match kind {
            place::Report::TooClose => {
                too_close.push(raw);
                too_close_plays.push(*plays);
            }
            place::Report::BeforeFirstLine => before_first_line.push(raw),
        }
    }
    self_check(file, &out, folder_files, &objects, &pre, &expect, offset)?;
    Ok(Raster {
        file: out,
        added: placed.added,
        edited_lines: placed.edited,
        edited_objects: writes.len(),
        too_close,
        too_close_plays,
        before_first_line,
        frozen,
        frozen_objects,
        own_volume,
    })
}

/// The volume a curve level writes: rounded and clamped to 6..=100 (plan § 8.1 M1).
fn level_volume(level: f64) -> i32 {
    (level.round() as i32).clamp(LEVEL_MIN_VOLUME as i32, MAX_ENVELOPE_VOLUME as i32)
}

fn volumes(samples: &[Sample]) -> Vec<i32> {
    samples.iter().map(|s| s.played_volume).collect()
}

/// Every sound of every object, in the answer's order (plan § 3.2). Ticks are not sounds here.
fn sounds(file: &OsuFile, objects: &[ObjectAnswer]) -> Vec<Sound> {
    let hit: HashMap<LineId, HitObject> = file.hit_objects().into_iter().map(|o| (o.line(), o)).collect();
    let mut out = Vec::new();
    let mut push = |which, line, own, first, last, time, played: Vec<i32>, class| {
        let class = if played.is_empty() { Class::DontCare } else { class };
        out.push(Sound { which, line, own, first, last, time, played, class });
    };
    for a in objects {
        let Some(o) = hit.get(&a.line) else { continue };
        match (a.kind, a.slider.as_ref()) {
            (Kind::Slider, Some(s)) => {
                let n = s.node_lookup_times.len();
                let head = s.parts.iter().find(|p| p.kind == PartKind::Head).map(|p| volumes(&p.samples)).unwrap_or_default();
                let body = volumes(&a.samples);
                let start = a.start_time;
                if node_own_volume(o, 0, n) {
                    push(Which::Node(0), a.line, 0, s.node_lookup_times[0], s.node_lookup_times[0], start, head, Class::NodeVolume);
                    push(Which::Body, a.line, 0, a.lookup_time, a.lookup_time, start, body, Class::Line);
                } else {
                    let first = s.node_lookup_times.first().copied().unwrap_or(a.lookup_time);
                    push(Which::Unit, a.line, 0, first, a.lookup_time, start, [head, body].concat(), Class::Line);
                }
                let repeats: Vec<&rules::Part> = s.parts.iter().filter(|p| p.kind == PartKind::Repeat).collect();
                for i in 1..n {
                    let samples = if i == n - 1 { &s.tail_samples } else { repeats.get(i - 1).map_or(&s.tail_samples, |p| &p.samples) };
                    let t = s.node_lookup_times[i];
                    let class = if node_own_volume(o, i, n) { Class::NodeVolume } else { Class::Line };
                    push(Which::Node(i), a.line, 0, t, t, t - crate::lazer::control_points::CONTROL_POINT_LENIENCY, volumes(samples), class);
                }
            }
            _ => {
                let own = own_volume::own_volume(o);
                let played = volumes(&a.samples);
                let class = if matches!(o.kind(), ObjectKind::Hold { .. }) {
                    Class::Hold
                } else {
                    match own_volume::classify(own, &played) {
                        own_volume::OwnClass::ReadsLine => Class::Line,
                        own_volume::OwnClass::Frozen => Class::OwnFrozen,
                        own_volume::OwnClass::Writable => Class::OwnVolume,
                    }
                };
                let time = a.end_time.filter(|_| a.kind == Kind::Spinner).unwrap_or(a.start_time);
                push(Which::Own, a.line, own, a.lookup_time, a.lookup_time, time, played, class);
            }
        }
    }
    out
}

/// Whether slider node `i` (of `n` looked up) holds its own volume (a 3-5 part node entry). A
/// slider of zero length keeps only its first and last node (`rules.rs`, `slider_answer`).
fn node_own_volume(o: &HitObject, i: usize, n: usize) -> bool {
    let ObjectKind::Slider(fields) = o.kind() else { return false };
    let nodes = (fields.slides.saturating_sub(1).max(0) as usize) + 2;
    let entry = if n == nodes || i == 0 { i } else { nodes - 1 };
    fields.edge_sets.as_ref().and_then(|sets| sets.get(entry)).and_then(|e| e.as_ref()).is_some_and(|e| e.volume > 0)
}

fn fail(time_ms: Option<f64>, detail: impl Into<String>) -> RasterError {
    RasterError::SelfCheck { time_ms, detail: detail.into() }
}

/// The answer with every volume removed: what must not change (objects, times, slider timing,
/// sample sets, indexes, additions and files).
fn masked(objects: &[ObjectAnswer]) -> String {
    let mut objects = objects.to_vec();
    let clear = |samples: &mut Vec<Sample>| {
        for s in samples {
            s.played_volume = 0;
            s.lazer.volume = 0;
        }
    };
    for o in &mut objects {
        o.sample_point = None;
        clear(&mut o.samples);
        if let Some(s) = &mut o.slider {
            for p in &mut s.parts {
                clear(&mut p.samples);
            }
            clear(&mut s.tail_samples);
            clear(&mut s.sliding_samples);
            s.whistle_sample.played_volume = 0;
            s.whistle_sample.lazer.volume = 0;
        }
    }
    format!("{objects:?}")
}

/// Plan § 8.3 S1a item 8.
fn self_check(
    input: &OsuFile,
    out: &OsuFile,
    folder_files: &[String],
    objects: &[ObjectAnswer],
    pre: &[Sound],
    expect: &[Expect],
    offset: f64,
) -> Result<(), RasterError> {
    let Answer::Objects(post_objects) = rules::answer(out, folder_files) else {
        return Err(fail(None, "the output's game mode changed"));
    };
    if masked(objects) != masked(&post_objects) {
        return Err(fail(None, "a hit object, its timing or its samples changed"));
    }
    let post = sounds(out, &post_objects);
    if post.len() != pre.len() || post.iter().zip(pre).any(|(a, b)| a.which != b.which) {
        return Err(fail(None, "the output's sounds differ from the input's"));
    }
    for ((before, after), want) in pre.iter().zip(&post).zip(expect) {
        let ok = match want {
            Expect::Skip => true,
            Expect::Old => after.played == before.played,
            Expect::Target(t) => after.played.iter().all(|v| v == t),
        };
        if !ok {
            return Err(fail(Some(before.time - offset), format!("plays {:?}, expected {want:?} (was {:?})", after.played, before.played)));
        }
    }
    check_lines(input, out)?;
    let hits = |f: &OsuFile| match decompile(f, folder_files, &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => Ok(h),
        _ => Err(fail(None, "the file could not be decompiled")),
    };
    verify_envelope_preserved(&hits(input)?, &hits(out)?).map_err(|m| fail(m.time_ms, m.detail))
}

/// Red lines unchanged, no line removed, green lines keep their time and velocity, and every
/// added line is green, on or after the first red line's millisecond and alone on its millisecond.
fn check_lines(input: &OsuFile, out: &OsuFile) -> Result<(), RasterError> {
    let before = input.timing_points();
    let after = out.timing_points();
    let ms = |t: f64| t.round() as i64;
    for b in &before {
        let Some(a) = after.iter().find(|a| a.line() == b.line()) else {
            return Err(fail(Some(b.time()), "a timing line was removed"));
        };
        let same = if b.uninherited() { a == b } else { !a.uninherited() && a.time() == b.time() && a.beat_length().to_bits() == b.beat_length().to_bits() };
        if !same {
            return Err(fail(Some(b.time()), "a timing line changed more than its volume"));
        }
    }
    let first_red_ms = before.iter().filter(|t| t.uninherited()).map(|t| ms(t.time())).min();
    let old: BTreeSet<LineId> = before.iter().map(|t| t.line()).collect();
    for a in after.iter().filter(|a| !old.contains(&a.line())) {
        if a.uninherited() || first_red_ms.is_none_or(|r| ms(a.time()) < r) {
            return Err(fail(Some(a.time()), "a line was added before the first red line, or a red line was added"));
        }
        if after.iter().any(|o| o.line() != a.line() && !o.uninherited() && ms(o.time()) == ms(a.time())) {
            return Err(fail(Some(a.time()), "two green lines on one millisecond"));
        }
    }
    Ok(())
}
