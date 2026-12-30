//! Export the rest (owner, 2026-12-22): where a hit does not fit a target, the target keeps what it
//! plays there now and every other hit is still copied (`CopyOptions::leave_out`).

use super::{CopyOptions, TargetPlan, file_time, matching, own_changes, range, storyboard};
use crate::compile::{Compiled, Placement, ProblemKind, SaveProblem, compile_in_range, problem_is_mixable};
use crate::lazer::control_points::offset_for;
use crate::model::{BodyState, Hitsounds, MomentId, Place};
use dawsu_osu_format::OsuFile;
use std::collections::HashSet;

/// What the storyboard step after each compile needs.
pub(super) struct Storyboard<'a> {
    pub(super) source_file: &'a OsuFile,
    pub(super) target_times: &'a [f64],
    pub(super) folder_files: &'a [String],
    pub(super) options: &'a CopyOptions,
}

/// A target compiled with what it can hold.
pub(super) struct Written {
    pub(super) file: OsuFile,
    pub(super) problems: Vec<SaveProblem>,
    pub(super) left_out: Vec<SaveProblem>,
    pub(super) pile_ups: Vec<SaveProblem>,
}

/// Compiles `to` into `target`; `None` when cancelled. When hits may be left out, each object that
/// no mix can write goes back in `to` to what `target` plays now, and the rest is compiled again
/// from `target`, so `to` always says what the file plays. Every round puts back at least one part.
pub(super) fn compile_target(
    target: &OsuFile,
    to: &mut Hitsounds,
    mut pile_ups: Vec<SaveProblem>,
    storyboard: &Storyboard<'_>,
    mut left_out: Vec<SaveProblem>,
    cancel: &dyn Fn() -> bool,
) -> Option<Written> {
    loop {
        let compiled = compile_in_range(target, to, Placement::GreenLines, storyboard.options.range, cancel, &mut |_, _| {});
        let Compiled::Done { mut file, problems } = compiled else { return None };
        let blocked: Vec<_> = problems.iter().filter(|problem| !problem_is_mixable(problem, Placement::GreenLines)).cloned().collect();
        if storyboard.options.leave_out && (separate_bodies(to, &blocked) || put_back(to, &blocked, &mut pile_ups, &mut left_out)) {
            continue;
        }
        if let Some(reaching) = range::put_back_reaching(storyboard.options, target, &file, to, &mut pile_ups) {
            if storyboard.options.leave_out { &mut left_out } else { &mut pile_ups }.extend(reaching);
            continue;
        }
        if storyboard.options.copy_storyboarded_samples {
            storyboard::copy(storyboard.source_file, &mut file, to, storyboard.target_times, storyboard.folder_files, storyboard.options);
        }
        let mut problems: Vec<_> = pile_ups.iter().cloned().chain(problems).collect();
        problems.sort_by(|a, b| a.time.ms().total_cmp(&b.time.ms()));
        left_out.sort_by(|a, b| a.time.ms().total_cmp(&b.time.ms()));
        return Some(Written { file, problems, left_out, pile_ups });
    }
}

/// A slider with slide or tick files of its own cannot share the green line of its start when the
/// start plays at another number. It then gets one of its own. False when no slider here can.
fn separate_bodies(to: &mut Hitsounds, blocked: &[SaveProblem]) -> bool {
    let mut moved = false;
    for problem in blocked.iter().filter(|problem| problem.kind == ProblemKind::BodyVolumeNeedsHead) {
        moved |= to.separate_body(problem.place);
    }
    moved
}

/// Puts the objects of `failed` back in `to` to what the target plays now and lists each once.
/// False when nothing was left to put back.
pub(super) fn put_back(to: &mut Hitsounds, failed: &[SaveProblem], pile_ups: &mut Vec<SaveProblem>, left_out: &mut Vec<SaveProblem>) -> bool {
    let mut moved = false;
    let mut seen = HashSet::new();
    // A slider start is listed twice when its body does not fit either.
    for problem in failed.iter().filter(|problem| seen.insert(problem.place)) {
        let waiting = pile_ups.len();
        pile_ups.retain(|pile_up| pile_up.place != problem.place);
        let pile_up = pile_ups.len() != waiting;
        if !put_back_place(to, problem.place, pile_up) && !pile_up {
            continue;
        }
        moved = true;
        if !left_out.iter().any(|listed| listed.place == problem.place) {
            left_out.push(problem.clone());
        }
    }
    moved
}

/// A slider's body plays at its start's volume (one green line sets both), so they go back
/// together. When neither has changed, the body's own sounds are what does not fit. `pile_up`:
/// `to` never had the sounds that did not fit, so there is nothing else to put back.
fn put_back_place(to: &mut Hitsounds, place: Place, pile_up: bool) -> bool {
    let moment = to.moments().iter().position(|moment| moment.place() == place && moment.is_changed());
    if let Some(moment) = moment {
        to.reset_moment(MomentId(moment));
    }
    let Place::SliderNode { object, node: 0 } = place else { return moment.is_some() };
    let Some(body) = to.bodies().iter().position(|body| body.object() == object) else { return moment.is_some() };
    let (now, before) = (to.bodies()[body].state(), to.bodies()[body].decompiled_state());
    let only_volume = pile_up || moment.is_some() || now.volume != before.volume;
    let back = if only_volume { BodyState { volume: before.volume, ..now.clone() } } else { before };
    let moved = back != now;
    to.set_body_state(body, back);
    moved || moment.is_some()
}

impl TargetPlan {
    /// Leaves out the objects of `failed` too, after their mix did not fit, and writes the rest again
    /// into `target`, the difficulty this plan was made for. False when cancelled.
    pub fn leave_out(
        &mut self,
        source_file: &OsuFile,
        target: &OsuFile,
        folder_files: &[String],
        options: &CopyOptions,
        failed: &[SaveProblem],
        cancel: &dyn Fn() -> bool,
    ) -> bool {
        let to = &mut self.expected_hitsounds;
        let changed = |to: &Hitsounds| to.moments().iter().filter(|moment| moment.is_changed()).count();
        let before = changed(to);
        put_back(to, failed, &mut self.pile_ups, &mut self.left_out);
        let offset = offset_for(target.format_version());
        let target_times: Vec<f64> = to.moments().iter().map(|moment| file_time(moment, offset)).collect();
        let storyboard = Storyboard { source_file, target_times: &target_times, folder_files, options };
        let (pile_ups, left_out) = (std::mem::take(&mut self.pile_ups), std::mem::take(&mut self.left_out));
        let Some(written) = compile_target(target, to, pile_ups, &storyboard, left_out, cancel) else { return false };
        self.changed = self.changed.saturating_sub(before - changed(to));
        Written { file: self.file, problems: self.problems, left_out: self.left_out, pile_ups: self.pile_ups } = written;
        matching::mark_left_out(&mut self.moments, &self.left_out);
        own_changes::leave_out(&mut self.own_changes, &mut self.kept_changes, &mut self.gave_way, &self.left_out);
        true
    }
}
