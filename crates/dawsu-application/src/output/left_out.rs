//! Export the rest (owner, 2026-12-22): a hit that does not fit one difficulty keeps the sound that
//! difficulty has, a difficulty that cannot take hits is skipped, and everything else is written.

use super::{Source, WritePlan};
use crate::mixes::{MixFiles, StageFailure, needs_only_blank};
use crate::pending::sample_folder;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::copy::{CopyOptions, MomentOutcome, MomentReport, TargetPlan};
use dawsu_hitsounding::hs::hs_group_time;
use dawsu_hitsounding::{Decompiled, Hitsounds, Place, ProblemKind, SaveProblem, decompile};
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A chosen difficulty Export does not write, with the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedTarget {
    pub path: PathBuf,
    pub name: String,
    pub reason: String,
    /// It has hitsounds and no Export into it is known, so the mapper has to choose first.
    pub unknown: bool,
    /// It is the new hitsound difficulty, and `path` is the file it would be.
    pub new_difficulty: bool,
}

/// One difficulty's hits, counted one way everywhere: source moments that have a sound, so a kick
/// and a snare at one time are one hit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HitCounts {
    /// Hits the difficulty gets.
    pub written: usize,
    /// Hits that do not fit: the difficulty keeps the sound it has there.
    pub left_out: usize,
    /// Hits on an object that keeps a change of the mapper.
    pub kept: usize,
    /// Hits that gave way to a later one on the same object, under Later one wins.
    pub replaced: usize,
    /// Hits without an object near enough.
    pub no_object: usize,
    /// Objects no hit is meant for that keep their sound, because a plain hitnormal does not fit.
    pub others_left_out: usize,
}

impl HitCounts {
    /// Every hit of the open difficulty, whatever became of it. `others_left_out` are objects of this
    /// difficulty, not hits, so they are not part of it.
    pub fn total(&self) -> usize {
        self.written + self.left_out + self.kept + self.replaced + self.no_object
    }
}

/// The left-out places no hit with a sound is meant for.
fn others<'a>(moments: &[MomentReport], left_out: &'a [SaveProblem]) -> impl Iterator<Item = &'a SaveProblem> {
    let meant: HashSet<_> = moments
        .iter()
        .filter(|moment| !moment.lanes.is_empty())
        .filter_map(|moment| match moment.outcome {
            MomentOutcome::DoesNotFit { target_time, target_place, .. } => Some((target_place, target_time.ms().to_bits())),
            _ => None,
        })
        .collect();
    left_out.iter().filter(move |problem| !meant.contains(&(problem.place, problem.time.ms().to_bits())))
}

fn count(moments: &[MomentReport], left_out: &[SaveProblem]) -> HitCounts {
    let mut counts = HitCounts { others_left_out: others(moments, left_out).count(), ..HitCounts::default() };
    for moment in moments.iter().filter(|moment| !moment.lanes.is_empty()) {
        match moment.outcome {
            MomentOutcome::Matched { .. } | MomentOutcome::OnSliderBody { .. } => counts.written += 1,
            MomentOutcome::KeptChange { .. } => counts.kept += 1,
            MomentOutcome::DisplacedByLaterMoment { .. } => counts.replaced += 1,
            MomentOutcome::DoesNotFit { .. } => counts.left_out += 1,
            MomentOutcome::OutsideTolerance { .. } | MomentOutcome::NoTarget => counts.no_object += 1,
        }
    }
    counts
}

impl WritePlan {
    /// The hits of each difficulty, in the order the plan has them.
    pub fn hit_counts(&self) -> Vec<(PathBuf, HitCounts)> {
        self.moments.iter().map(|(path, moments)| (path.clone(), count(moments, self.left_out_of(path)))).collect()
    }

    /// What happens to every hit in each difficulty, in the order the plan has them.
    pub fn moments(&self) -> &[(PathBuf, Vec<MomentReport>)] {
        &self.moments
    }

    fn left_out_of(&self, path: &Path) -> &[SaveProblem] {
        self.left_out.iter().find(|(of, _)| of == path).map_or(&[], |(_, problems)| problems.as_slice())
    }

    /// The objects of one difficulty no hit is meant for that keep their sound, with the reason.
    pub fn others_left_out(&self, path: &Path) -> impl Iterator<Item = &SaveProblem> {
        let moments = self.moments.iter().find(|(of, _)| of == path).map_or(&[][..], |(_, moments)| moments.as_slice());
        others(moments, self.left_out_of(path))
    }
}

/// Finds the hits whose sound is gone, after a mix failed. Reads each sound once per Export.
pub(super) struct Sounds<'a> {
    source: &'a Source,
    defaults: &'a Path,
    defaults_list: Vec<String>,
    readable: HashMap<SampleIdentity, bool>,
}

impl<'a> Sounds<'a> {
    pub(super) fn new(source: &'a Source, defaults: &'a Path) -> Self {
        Self { source, defaults, defaults_list: sample_folder(defaults), readable: HashMap::new() }
    }

    /// Looks where the mixer looks: in the open difficulty, then in the `target`.
    fn can_read(&mut self, target: Option<&Hitsounds>, lane: &SampleIdentity, cancel: &dyn Fn() -> bool) -> bool {
        if let Some(readable) = self.readable.get(lane) {
            return *readable;
        }
        let Some(found) = self.source.hits.lane(lane).or_else(|| target.and_then(|target| target.lane(lane))) else { return cancel() };
        let path = self.source.path.parent().and_then(|root| crate::sample_path(found, root, &self.source.pending, self.defaults, &self.defaults_list).ok());
        let readable = path.is_some_and(|path| dawsu_export::rc_master::decode_or_blank(&path, cancel).is_ok());
        // A cancelled read says nothing about the file.
        if !cancel() {
            self.readable.insert(lane.clone(), readable);
        }
        readable || cancel()
    }

    /// The mixes of `problems` that need a sound that cannot be read, with that sound as the reason.
    /// A hit that only needs a blank hitnormal beside its own files is listed when no other is: the
    /// blank may still have a place, and then nothing reads those files.
    pub(super) fn unavailable(&mut self, target: Option<&Hitsounds>, problems: &[SaveProblem], cancel: &dyn Fn() -> bool) -> Vec<SaveProblem> {
        let (mut mixed, mut beside_blank) = (Vec::new(), Vec::new());
        for problem in problems {
            let ProblemKind::NeedsSampleMix(layers) = &problem.kind else { continue };
            if let Some((lane, _)) = layers.iter().find(|(lane, _)| !self.can_read(target, lane, cancel)) {
                let found = if needs_only_blank(&self.source.hits, layers) { &mut beside_blank } else { &mut mixed };
                found.push(SaveProblem { kind: ProblemKind::SoundUnavailable(lane.clone()), ..problem.clone() });
            }
        }
        if mixed.is_empty() { beside_blank } else { mixed }
    }
}

type Staged = Result<(OsuFile, MixFiles), StageFailure>;

/// Stages the mixes of one Copy target with `stage`. With `CopyOptions::leave_out`, a hit whose sound
/// is gone or whose mix has no room keeps the target's sound, and the rest is staged again from the
/// start, so a failed round leaves no file behind. Every round leaves out at least one hit.
pub(super) fn stage_target(
    target: &mut TargetPlan,
    original: &OsuFile,
    source: &Source,
    options: &CopyOptions,
    sounds: &mut Sounds<'_>,
    stage: &dyn Fn(&TargetPlan) -> Staged,
    cancel: &dyn Fn() -> bool,
) -> Result<(OsuFile, MixFiles), String> {
    let mut failed = Vec::new();
    loop {
        if !failed.is_empty() {
            let waiting = target.problems.len();
            if !target.leave_out(&source.file, original, &source.folder_files, options, &failed, cancel) {
                return Err("Copy was cancelled.".into());
            }
            if target.problems.len() >= waiting {
                return Err(StageFailure::NoRoom(failed).into());
            }
        }
        if target.problems.is_empty() {
            return Ok((target.file.clone(), MixFiles::default()));
        }
        failed = match stage(target) {
            Err(StageFailure::NoRoom(problems)) if options.leave_out => problems,
            Err(StageFailure::Stopped(error)) if options.leave_out => {
                let Decompiled::Done(played) = decompile(&target.file, &source.folder_files, cancel, &mut |_, _| {}) else { return Err(error) };
                let missing = sounds.unavailable(Some(&played), &target.problems, cancel);
                if missing.is_empty() {
                    return Err(error);
                }
                missing
            }
            staged => return Ok(staged?),
        };
    }
}

/// The hits the new hitsound difficulty has no circle for, by their time in the file.
#[derive(Default)]
pub(super) struct LeftOutGroups(BTreeMap<i64, SaveProblem>);

impl LeftOutGroups {
    pub(super) fn times(&self) -> BTreeSet<i64> {
        self.0.keys().copied().collect()
    }

    /// Leaves out the circles of `unfit` too. False when none of them is new.
    pub(super) fn add(&mut self, file: &OsuFile, unfit: &[SaveProblem]) -> bool {
        let before = self.0.len();
        for problem in unfit {
            // The circle goes, so the hit has no object there.
            self.0.entry(hs_group_time(file, problem.time)).or_insert_with(|| SaveProblem { place: Place::NoObject, ..problem.clone() });
        }
        self.0.len() > before
    }

    pub(super) fn into_problems(self) -> Vec<SaveProblem> {
        self.0.into_values().collect()
    }
}

/// What the new hitsound difficulty does with every source hit, as Copy reports it for a target.
pub(super) fn base_moments(source: &Source, file: &OsuFile, circles: &Hitsounds, left_out: &LeftOutGroups) -> Vec<MomentReport> {
    let circles: HashMap<i64, _> = circles.moments().iter().map(|circle| (hs_group_time(file, circle.time()), circle)).collect();
    let hits = source.hits.moments().iter().filter(|moment| moment.hits().next().is_some());
    let mut reports: Vec<_> = hits
        .filter_map(|moment| {
            let group = hs_group_time(&source.file, moment.time());
            let outcome = match (left_out.0.get(&group), circles.get(&group)) {
                (Some(problem), _) => MomentOutcome::DoesNotFit { target_time: problem.time, target_place: problem.place, reason: problem.kind.clone() },
                (None, Some(circle)) => MomentOutcome::Matched {
                    target_time: circle.time(),
                    target_place: circle.place(),
                    distance_ms: (circle.time().ms() - moment.time().ms()).abs(),
                },
                (None, None) => return None,
            };
            Some(MomentReport { source_time: moment.time(), lanes: moment.hits().cloned().collect(), outcome })
        })
        .collect();
    reports.sort_by(|a, b| a.source_time.ms().total_cmp(&b.source_time.ms()));
    reports
}
