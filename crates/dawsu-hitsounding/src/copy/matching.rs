//! Copy's source-to-target moment matching: nearest target time within the leniency, rounded
//! half to even, with the collision policy deciding what several nearby source moments do.

use super::CopyCollisionPolicy;
use super::own_changes::KeptChange;
use crate::{Moment, Place, ProblemKind, SaveProblem};
use dawsu_foundation::{SampleIdentity, SongTime};
use std::collections::{BTreeMap, HashMap};

fn round(t: f64) -> f64 {
    // .NET's Math.Round, which the old app used, rounds half to even.
    t.round_ties_even()
}

/// The index into `times` (sorted) of the nearest time: on a tie between two different times the
/// earlier wins (old `HitsoundCopier.Nearest`).
fn nearest(times: &[f64], time: f64) -> Option<usize> {
    if times.is_empty() {
        return None;
    }
    let i = times.partition_point(|t| *t < time);
    if i < times.len() && times[i] == time {
        return Some(i);
    }
    if i == 0 {
        return Some(0);
    }
    if i == times.len() {
        return Some(times.len() - 1);
    }
    Some(if time - times[i - 1] <= times[i] - time { i - 1 } else { i })
}

#[derive(Default)]
pub(super) struct Matches {
    pub(super) retained: HashMap<usize, Vec<usize>>,
    pub(super) displaced: BTreeMap<usize, Vec<usize>>,
    pub(super) dropped: Vec<usize>,
    /// Per source moment: the target moment it matched, or the nearest one it missed, with the
    /// rounded distance the match decision used. None when the target has no moments.
    pub(super) nearest: Vec<Option<(usize, f64)>>,
}

impl Matches {
    /// With every target moment `by` places later, for a match against a part of the target.
    pub(super) fn moved(mut self, by: usize) -> Self {
        if by > 0 {
            self.retained = self.retained.into_iter().map(|(target, sources)| (target + by, sources)).collect();
            self.displaced = self.displaced.into_iter().map(|(target, sources)| (target + by, sources)).collect();
            self.nearest.iter_mut().flatten().for_each(|(target, _)| *target += by);
        }
        self
    }
}

/// Why one source moment did or did not land on the target.
#[derive(Debug, Clone, PartialEq)]
pub enum MomentOutcome {
    Matched {
        target_time: SongTime,
        target_place: Place,
        distance_ms: f64,
    },
    /// It matched a target moment that cannot hold its sound, so that moment keeps its own
    /// (`CopyOptions::leave_out`).
    DoesNotFit {
        target_time: SongTime,
        target_place: Place,
        reason: ProblemKind,
    },
    /// It matched a target moment that keeps a change of the mapper (`CopyOptions::own_changes`).
    KeptChange {
        target_time: SongTime,
        target_place: Place,
    },
    OutsideTolerance {
        nearest_target: SongTime,
        distance_ms: f64,
    },
    /// The target difficulty has no moments, or none in `CopyOptions::range`.
    NoTarget,
    /// Under Later moment wins, a later source moment took this one's target moment.
    DisplacedByLaterMoment {
        target_time: SongTime,
        target_place: Place,
    },
    /// Unmatched, then placed on a slider tick or slide as timed slider audio.
    OnSliderBody {
        target_time: SongTime,
    },
}

/// One source moment and its outcome, in source time order.
#[derive(Debug, Clone, PartialEq)]
pub struct MomentReport {
    pub source_time: SongTime,
    /// The sounds of the source moment; empty when it has none.
    pub lanes: Vec<SampleIdentity>,
    pub outcome: MomentOutcome,
}

/// One report per source moment in `from`; empty only when matching did not run (hitsounds off).
pub(super) fn reports(matches: &Matches, from: &[&Moment], before: &[Moment]) -> Vec<MomentReport> {
    let mut outcomes: Vec<MomentOutcome> = matches
        .nearest
        .iter()
        .map(|nearest| match *nearest {
            None => MomentOutcome::NoTarget,
            Some((t, distance_ms)) => MomentOutcome::OutsideTolerance { nearest_target: before[t].time(), distance_ms },
        })
        .collect();
    for (&t, sources) in &matches.retained {
        for &s in sources {
            let distance_ms = matches.nearest[s].map_or(0.0, |n| n.1);
            outcomes[s] = MomentOutcome::Matched { target_time: before[t].time(), target_place: before[t].place(), distance_ms };
        }
    }
    for (&t, sources) in &matches.displaced {
        for &s in sources {
            outcomes[s] = MomentOutcome::DisplacedByLaterMoment { target_time: before[t].time(), target_place: before[t].place() };
        }
    }
    from.iter().zip(outcomes).map(|(m, outcome)| MomentReport { source_time: m.time(), lanes: m.hits().cloned().collect(), outcome }).collect()
}

/// Marks every source moment meant for a target moment of `left_out`, also one that a later moment
/// replaced there. Two objects can share a time, so the place decides.
pub(super) fn mark_left_out(reports: &mut [MomentReport], left_out: &[SaveProblem]) {
    for report in reports {
        if let MomentOutcome::Matched { target_time, target_place, .. }
        | MomentOutcome::KeptChange { target_time, target_place }
        | MomentOutcome::DisplacedByLaterMoment { target_time, target_place } = report.outcome
            && let Some(problem) = left_out.iter().find(|problem| problem.place == target_place)
        {
            report.outcome = MomentOutcome::DoesNotFit { target_time, target_place, reason: problem.kind.clone() };
        }
    }
}

/// Marks the source moments whose target moment keeps a change of the mapper.
pub(super) fn mark_kept(reports: &mut [MomentReport], kept: &[KeptChange]) {
    for report in reports {
        if let MomentOutcome::Matched { target_time, target_place, .. } = report.outcome
            && kept.iter().any(|change| change.place == target_place)
        {
            report.outcome = MomentOutcome::KeptChange { target_time, target_place };
        }
    }
}

/// Marks the source moments `copy_slider::plan` placed on slider bodies.
pub(super) fn mark_rescued(reports: &mut [MomentReport], rescued: Vec<(usize, SongTime)>) {
    for (s, target_time) in rescued {
        reports[s].outcome = MomentOutcome::OnSliderBody { target_time };
    }
}

/// Matches source moments to target moments: each source moment goes to the target moment
/// nearest in time, kept when both times rounded half-to-even differ by at most `leniency`. When
/// several target moments share that time, the k-th source moment at one source time goes to the
/// k-th of them in object order, and extra ones pile up on the last (plan decision A). Under
/// `CopyCollisionPolicy::Merge` (default), all source moments in the window are retained together;
/// under `CopyCollisionPolicy::LaterWins`, a later source moment replaces earlier ones at the same
/// target while equal-time source moments still pile up.
pub(super) fn match_moments(source_times: &[f64], target_times: &[f64], leniency: f64, policy: CopyCollisionPolicy) -> Matches {
    let mut distinct: Vec<f64> = target_times.to_vec();
    distinct.dedup();
    let mut matches = Matches::default();
    // How many source moments at one source time already went to one target time.
    let mut taken: HashMap<(u64, u64), usize> = HashMap::new();
    for (s, &time) in source_times.iter().enumerate() {
        let Some(d) = nearest(&distinct, time) else {
            matches.nearest.push(None);
            matches.dropped.push(s);
            continue;
        };
        let at = distinct[d];
        let distance = (round(time) - round(at)).abs();
        let first = target_times.partition_point(|t| *t < at);
        if distance > leniency {
            matches.nearest.push(Some((first, distance)));
            matches.dropped.push(s);
            continue;
        }
        let count = target_times[first..].iter().take_while(|t| **t == at).count();
        let k = taken.entry((time.to_bits(), at.to_bits())).or_insert(0);
        let target = first + (*k).min(count - 1);
        *k += 1;
        matches.nearest.push(Some((target, distance)));
        let list = matches.retained.entry(target).or_default();
        // Under LaterWins, a later source moment at another time replaces what was there.
        if policy == CopyCollisionPolicy::LaterWins && list.last().is_some_and(|&p| source_times[p] != time) {
            matches.displaced.entry(target).or_default().append(list);
        }
        list.push(s);
    }
    matches
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-hitsounding/unit/copy/matching.rs"]
mod tests;
