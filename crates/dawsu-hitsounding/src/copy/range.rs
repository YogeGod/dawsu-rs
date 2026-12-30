//! Export of one section (`CopyOptions::range`): what counts as inside, and that nothing outside
//! sounds different afterwards.
//!
//! Every part of an object counts at the time it plays: a slider's start, turns and end each on
//! their own, and a spinner at its end. A slide is inside only when all of it is. A tick outside
//! keeps its sound also when it follows a turn inside.

use super::CopyOptions;
use super::left_out::put_back;
use crate::compile::{ProblemKind, SaveProblem};
use crate::decompile::{Decompiled, decompile};
use crate::lazer::control_points::CONTROL_POINT_LENIENCY;
use crate::model::{Hitsounds, Moment, Place, SliderBody, TickOwner};
use dawsu_foundation::CustomIndex;
use dawsu_osu_format::{LineId, OsuFile};
use std::ops::Range;

/// The start and end of a section, in song ms.
pub type Section = (f64, f64);

/// The times of a slider's turns and end are computed, so they can miss a marker by a hair.
const EPS: f64 = 1e-6;

/// Whether what plays at `ms` belongs to `range`: its first time does, its last does not.
pub fn in_range(range: Section, ms: f64) -> bool {
    ms >= range.0 - EPS && ms < range.1 - EPS
}

/// Whether the whole slide of a slider is in `range`. One that stops where the range stops is.
pub fn body_in_range(range: Section, body: &SliderBody) -> bool {
    in_range(range, body.start().ms()) && body.end().ms() <= range.1 + EPS
}

pub(super) fn holds(range: Option<Section>, ms: f64) -> bool {
    range.is_none_or(|range| in_range(range, ms))
}

pub(super) fn holds_body(range: Option<Section>, body: &SliderBody) -> bool {
    range.is_none_or(|range| body_in_range(range, body))
}

/// osu! reads the timing line of a tick at its rounded time.
fn holds_tick(range: Section, ms: f64) -> bool {
    in_range(range, ms) && ms.round() < range.1 - EPS
}

/// The hits of `moments`, which are in time order, that are in `range`.
pub(super) fn of(range: Option<Section>, moments: &[Moment]) -> Range<usize> {
    let Some(range) = range else { return 0..moments.len() };
    let start = moments.partition_point(|m| m.time().ms() < range.0 - EPS);
    start..start.max(moments.partition_point(|m| m.time().ms() < range.1 - EPS))
}

/// Ticks outside keep the sound they have now, whatever the turn before them gets.
pub(super) fn hold_ticks(range: Option<Section>, hits: &mut Hitsounds) {
    let Some(range) = range else { return };
    for body in &mut hits.bodies {
        for (time, (_, owner)) in body.ticks.iter().zip(&mut body.tick_samples) {
            if !holds_tick(range, time.ms())
                && let TickOwner::Body(volume) | TickOwner::Repeat { volume, .. } = *owner
            {
                *owner = TickOwner::Timing(volume);
            }
        }
    }
}

/// The times outside `range` where a slider must not play a line of a hit inside: its ticks, and
/// the rest of a slide that goes on. Compile ends its lines before them.
pub(crate) fn kept_lookups(range: Section, hits: &Hitsounds) -> Vec<(f64, LineId)> {
    let of_body = |body: &SliderBody| {
        let goes_on = body.start().ms() < range.1 - EPS && body.end().ms() > range.1 + EPS;
        let ticks = body.ticks().iter().map(|tick| tick.ms()).filter(|ms| !holds_tick(range, *ms)).map(f64::round);
        let line = body.object().0;
        goes_on.then_some(range.1 + CONTROL_POINT_LENIENCY).into_iter().chain(ticks).map(|at| (at, line)).collect::<Vec<_>>()
    };
    hits.bodies().iter().flat_map(of_body).collect()
}

/// The number of the slide at `ms`, where a line inside the slider can give it another one.
fn slide_number(body: &SliderBody, ms: f64) -> Option<CustomIndex> {
    body.slide_numbers.iter().rfind(|(at, _)| at.ms() <= ms + EPS).map(|(_, number)| *number)
}

/// When something outside `range` sounds different in `after`, which has the objects of `before`.
fn changed_outside(range: Section, before: &Hitsounds, after: &Hitsounds) -> Vec<f64> {
    let hits = before.moments().iter().zip(after.moments());
    let mut found: Vec<f64> = hits.filter(|(old, new)| !in_range(range, old.time().ms()) && !old.plays_like(new)).map(|(old, _)| old.time().ms()).collect();
    for (old, new) in before.bodies().iter().zip(after.bodies()) {
        if !body_in_range(range, old) && old.state() != new.state() {
            found.push(old.start().ms());
        }
        let ticks = old.tick_events().zip(new.tick_events());
        found.extend(ticks.filter(|(old, new)| !holds_tick(range, old.0.ms()) && old != new).map(|(old, _)| old.0.ms()));
        let goes_on = (old.start().ms() < range.1 && old.end().ms() > range.1 + EPS).then_some(range.1);
        let lines = old.slide_numbers.iter().chain(&new.slide_numbers).map(|(at, _)| at.ms()).filter(|ms| !in_range(range, *ms));
        found.extend(goes_on.into_iter().chain(lines).filter(|ms| slide_number(old, *ms) != slide_number(new, *ms)));
    }
    found
}

/// Puts back in `to` the hits because of which `written` sounds different outside the section. The
/// nearest change is the one whose timing line reaches there. Answers with them, and `None` when
/// nothing outside changed.
pub(super) fn put_back_reaching(
    options: &CopyOptions,
    target: &OsuFile,
    written: &OsuFile,
    to: &mut Hitsounds,
    pile_ups: &mut Vec<SaveProblem>,
) -> Option<Vec<SaveProblem>> {
    let range = options.range?;
    let read = |file: &OsuFile| match decompile(file, &to.folder_files, &|| false, &mut |_, _| {}) {
        Decompiled::Done(hits) => Some(hits),
        _ => None,
    };
    let outside = changed_outside(range, &read(target)?, &read(written)?);
    if outside.is_empty() {
        return None;
    }
    let hits = to.moments().iter().filter(|m| m.is_changed() && m.place() != Place::NoObject).map(|m| (m.time(), m.place()));
    let slides = to.bodies().iter().filter(|b| b.is_changed()).map(|b| (b.start(), Place::SliderNode { object: b.object(), node: 0 }));
    let changed: Vec<_> = hits.chain(slides).collect();
    let mut reaching: Vec<SaveProblem> = Vec::new();
    for ms in outside {
        let away = |time: f64| (time - ms).abs();
        let Some(nearest) = changed.iter().map(|(time, _)| away(time.ms())).min_by(f64::total_cmp) else { continue };
        for &(time, place) in changed.iter().filter(|(time, _)| away(time.ms()) <= nearest) {
            if !reaching.iter().any(|problem| problem.place == place) {
                reaching.push(SaveProblem { time, place, kind: ProblemKind::LookupWindowTaken });
            }
        }
    }
    let mut left_out = Vec::new();
    put_back(to, &reaching, pile_ups, &mut left_out);
    (!left_out.is_empty()).then_some(left_out)
}
