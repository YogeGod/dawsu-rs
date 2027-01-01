//! Cross-difficulty integrity (P3-03, slices S1 and S2): where a child difficulty's hitsounds differ from
//! the master's, as a dry run of Import (Copy hitsounds, master to child). Read-only diagnostics:
//! nothing here writes a file or places a hit (osu! Ranking Criteria).
//!
//! A finding is what the Import's own plan would change. `check` runs one Copy plan with the
//! caller's options (`import_options()` for the overview), decompiles the child the same way Copy
//! does, and compares, per child object moment the master covers, what each lane plays:
//! - a plan problem Copy could not render (`compile::problem_is_mixable` false) counts as
//!   `blocking`: Copy refuses the whole plan while any is left;
//! - a mixable problem is a `PileUp` (layers Copy would render into a mix), unless the child plays
//!   just those layers: additions drawn alone, over the silent hitnormal that Export wrote;
//! - a hitnormal whose file is silent is left out on both sides;
//! - otherwise sounds the plan plays and the child does not are Missing, the reverse are Extra,
//!   and the same sounds at other gains are VolumeOnly.
//!
//! Uncovered child object moments (no master moment matched to them) are never compared, only
//! counted: as neutral (at most one plain hitnormal), or as child-only, which blocks clean but which
//! Import cannot fix, because it keeps unmatched hits. Every pile-up here is unresolved: only
//! rendering its mix can resolve it, and this crate renders nothing.

use crate::compile::{Placement, ProblemKind, SaveProblem, problem_is_mixable};
use crate::copy::{CopyMode, CopyOptions, CopyOutcome, MomentOutcome, MomentReport, TargetOutcome, copy_hitsounds};
use crate::decompile::{Decompiled, decompile};
use crate::model::{Hitsounds, Moment, MomentId, Place, legacy_sample};
use crate::rules::{Plays, played_volume, resolve_one};
use dawsu_foundation::{Hitsound, SampleIdentity, SongTime, Sound};
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeMap, HashSet};

/// The Copy options Import uses, and so the options the overview check uses (OD4 A: Copy's
/// defaults with "Keep unmatched hits"). The one place OD4 changes.
pub fn import_options() -> CopyOptions {
    CopyOptions { mode: CopyMode::OverwriteOnlyDefined, ..CopyOptions::default() }
}

/// How one child moment differs from the plan (compared), or plays more than a plain hitnormal
/// where the master has no moment (ChildOnly, uncovered).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindingKind {
    /// The plan plays a sound the child does not.
    Missing,
    /// The child plays a sound the plan does not.
    Extra,
    MissingAndExtra,
    /// The same sounds, at another gain.
    VolumeOnly,
    /// An uncovered child moment that plays more than a plain hitnormal (8.1 M2): shown as Extra,
    /// but Import keeps it ("remove them by hand or Import with Overwrite everything").
    ChildOnly,
}

/// One child moment with a difference: a compared one Import would change, or an uncovered
/// ChildOnly one Import keeps.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub time: SongTime,
    pub place: Place,
    pub kind: FindingKind,
    /// Lanes the plan plays and the child does not (as the plan names them).
    pub add: Vec<SampleIdentity>,
    /// Lanes the child plays and the plan does not (as the child names them); for ChildOnly, every
    /// lane the child plays there.
    pub remove: Vec<SampleIdentity>,
    /// For VolumeOnly with one gain on each side: (current, expected) played volumes.
    pub volume: Option<(i32, i32)>,
    /// For VolumeOnly: the lanes of either side play at different gains ("mixed gains").
    pub mixed_gains: bool,
}

/// A child moment where several master layers land and Copy would render a sample mix (M1).
#[derive(Debug, Clone, PartialEq)]
pub struct PileUp {
    pub time: SongTime,
    pub place: Place,
    pub layers: Vec<(SampleIdentity, i32)>,
}

/// The counts of one master-to-child check. Moments, not lanes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IntegrityReport {
    /// Findings in child moment order (ChildOnly included).
    pub findings: Vec<Finding>,
    /// Mixable plan problems on child objects, in child moment order.
    pub pile_ups: Vec<PileUp>,
    /// Moments with Missing (MissingAndExtra included).
    pub missing: usize,
    /// Moments with Extra (MissingAndExtra included).
    pub extra: usize,
    pub volume_only: usize,
    /// Uncovered child object moments that play more than a plain hitnormal (ChildOnly findings).
    pub child_only: usize,
    /// Uncovered child object moments that play at most one hitnormal; never block clean.
    pub uncovered_neutral: usize,
    /// Distinct places with a plan problem Copy cannot render; Copy refuses the plan while any is left.
    pub blocking: usize,
    /// Of `blocking`, the slider heads whose body volume cannot follow the head (one green line
    /// both read, and the head or the body cannot take it).
    pub blocking_slider_heads: usize,
    /// Covered child object moments not compared because the plan has a blocking problem there
    /// (pile-ups are in `pile_ups`, not here).
    pub not_checked: usize,
    /// Covered child object moments compared.
    pub compared: usize,
    /// Child moments on an object.
    pub child_objects: usize,
    /// Child object moments at a time some master moment matched (m1: stacked objects all count).
    pub covered: usize,
}

impl IntegrityReport {
    /// Pile-ups nothing has resolved yet. In this crate that is every pile-up (S5 resolves them).
    pub fn unresolved_pile_ups(&self) -> usize {
        self.pile_ups.len()
    }

    /// No master moment matched any child object: nothing to compare, never clean.
    pub fn nothing_to_compare(&self) -> bool {
        self.covered == 0
    }

    /// Every object plays the master's sounds (volumes and slider bodies may still differ):
    /// something covered, nothing blocking, and no Missing, Extra, child-only or unresolved
    /// pile-up moment. Volume-only and neutral uncovered moments never block it (OD3 A).
    pub fn is_clean(&self) -> bool {
        !self.nothing_to_compare() && self.blocking == 0 && self.missing + self.extra + self.child_only + self.unresolved_pile_ups() == 0
    }

    /// Moments with Missing, Extra, child-only or an unresolved pile-up, each moment once.
    pub fn discrepancies(&self) -> usize {
        self.findings.iter().filter(|f| f.kind != FindingKind::VolumeOnly).count() + self.unresolved_pile_ups()
    }

    /// Import (with `import_options()`) can run and would change something. Child-only sounds do
    /// not count: Import keeps them (OD4 A).
    pub fn import_would_change(&self) -> bool {
        self.blocking == 0 && self.missing + self.extra + self.unresolved_pile_ups() + self.volume_only > 0
    }
}

/// The outcome of one check.
#[derive(Debug, Clone, PartialEq)]
pub enum IntegrityOutcome {
    Report(IntegrityReport),
    /// The plan and the child disagree on the child's moments; no finding is given.
    NotChecked(String),
    /// A taiko, catch or mania child.
    UnsupportedMode {
        mode: i32,
    },
    /// Copy cannot plan this pair with these options.
    Refused(String),
    Cancelled,
}

/// Dry-runs Copy from `master` (decompiled from `master_file`, edits included) onto `child_file`
/// and reports the differences. Pure: no I/O, no mix rendering.
pub fn check(
    master: &Hitsounds,
    master_file: &OsuFile,
    child_file: &OsuFile,
    folder_files: &[String],
    options: &CopyOptions,
    cancel: &dyn Fn() -> bool,
) -> IntegrityOutcome {
    check_heard(master, master_file, child_file, folder_files, &HashSet::new(), options, cancel)
}

/// Same as [`check`] for a caller that knows which files of the folder are `silent`, by name as
/// `folder_files` lists them: a hitnormal that plays one of them is no difference.
pub fn check_heard(
    master: &Hitsounds,
    master_file: &OsuFile,
    child_file: &OsuFile,
    folder_files: &[String],
    silent: &HashSet<String>,
    options: &CopyOptions,
    cancel: &dyn Fn() -> bool,
) -> IntegrityOutcome {
    let mut child = match decompile(child_file, folder_files, cancel, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        Decompiled::UnsupportedMode { mode } => return IntegrityOutcome::UnsupportedMode { mode },
        Decompiled::Cancelled => return IntegrityOutcome::Cancelled,
    };
    let targets = std::slice::from_ref(child_file);
    match copy_hitsounds(master, master_file, targets, folder_files, options, cancel, &mut |_, _| {}) {
        CopyOutcome::Targets(outcomes) => match outcomes.into_iter().next() {
            Some(TargetOutcome::Planned(mut plan)) => {
                drop_silent_hitnormals(&mut plan.expected_hitsounds, folder_files, silent);
                let had_one = drop_silent_hitnormals(&mut child, folder_files, silent);
                plan.problems.retain(|problem| {
                    let moments = had_one.iter().map(|&index| &child.moments()[index]);
                    !moments.filter(|m| m.place() == problem.place && m.time() == problem.time).any(|m| plays_just(m, problem, folder_files, silent))
                });
                compare(&plan.expected_hitsounds, &plan.moments, &plan.problems, &child, folder_files)
            }
            Some(TargetOutcome::UnsupportedMode { mode }) => IntegrityOutcome::UnsupportedMode { mode },
            Some(TargetOutcome::Refused(why)) => IntegrityOutcome::Refused(why),
            None => IntegrityOutcome::Refused("Copy planned no target".into()),
        },
        CopyOutcome::InvalidOptions(why) => IntegrityOutcome::Refused(why),
        CopyOutcome::Cancelled => IntegrityOutcome::Cancelled,
    }
}

fn is_silent_hitnormal(lane: &SampleIdentity, folder_files: &[String], silent: &HashSet<String>) -> bool {
    matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })
        && matches!(resolve_one(&legacy_sample(lane), folder_files).plays, Plays::BeatmapFile(name) if silent.contains(&name))
}

/// Whether `have` plays the layers that `problem` wants mixed, each once and at its volume. The plan's
/// expected hitsounds cannot tell: where layers need a mix they keep the child's own.
fn plays_just(have: &Moment, problem: &SaveProblem, folder_files: &[String], silent: &HashSet<String>) -> bool {
    let ProblemKind::NeedsSampleMix(layers) = &problem.kind else { return false };
    let own = sounds(have, folder_files);
    let heard: Vec<_> = layers.iter().filter(|(lane, _)| !is_silent_hitnormal(lane, folder_files, silent)).collect();
    let keys: HashSet<String> = heard.iter().map(|(lane, _)| plays_key(lane, folder_files)).collect();
    keys.len() == heard.len()
        && own.len() == heard.len()
        && heard.iter().all(|(lane, volume)| own.get(&plays_key(lane, folder_files)).is_some_and(|(_, played)| *played == played_volume(*volume)))
}

/// Answers with the moments that had one.
fn drop_silent_hitnormals(hits: &mut Hitsounds, folder_files: &[String], silent: &HashSet<String>) -> Vec<usize> {
    let mut had_one = Vec::new();
    if silent.is_empty() {
        return had_one;
    }
    for index in 0..hits.moments().len() {
        let lanes: Vec<SampleIdentity> = hits.moments()[index].hits().filter(|lane| is_silent_hitnormal(lane, folder_files, silent)).cloned().collect();
        lanes.iter().for_each(|lane| hits.remove_hit(MomentId(index), lane));
        if !lanes.is_empty() {
            had_one.push(index);
        }
    }
    had_one
}

/// Compares the plan's `expected` hitsounds with the child's own, moment by moment.
fn compare(expected: &Hitsounds, moments: &[MomentReport], problems: &[SaveProblem], child: &Hitsounds, folder_files: &[String]) -> IntegrityOutcome {
    let (planned, own) = (expected.moments(), child.moments());
    if planned.len() != own.len() || planned.iter().zip(own).any(|(p, c)| p.place() != c.place() || p.time() != c.time()) {
        return IntegrityOutcome::NotChecked("The master's plan and this difficulty disagree on its objects".into());
    }
    let blocking: HashSet<(Place, u64)> =
        problems.iter().filter(|p| !problem_is_mixable(p, Placement::GreenLines)).map(|p| (p.place, p.time.ms().to_bits())).collect();
    let blocked: HashSet<Place> = blocking.iter().map(|(place, _)| *place).collect();
    let mut mixes: BTreeMap<usize, &SaveProblem> = BTreeMap::new();
    let covered_times: HashSet<u64> = moments
        .iter()
        .filter_map(|r| match r.outcome {
            MomentOutcome::Matched { target_time, .. }
            | MomentOutcome::KeptChange { target_time, .. }
            | MomentOutcome::DisplacedByLaterMoment { target_time, .. } => Some(target_time.ms().to_bits()),
            _ => None,
        })
        .collect();
    let slider_heads = blocking
        .iter()
        .filter(|(place, time)| problems.iter().any(|p| (p.place, p.time.ms().to_bits()) == (*place, *time) && p.kind == ProblemKind::BodyVolumeNeedsHead));
    let mut report = IntegrityReport { blocking: blocking.len(), blocking_slider_heads: slider_heads.count(), ..IntegrityReport::default() };
    for (i, (want, have)) in planned.iter().zip(own).enumerate() {
        let place = have.place();
        if place == Place::NoObject {
            continue;
        }
        report.child_objects += 1;
        if !covered_times.contains(&have.time().ms().to_bits()) {
            if plays_plain_hitnormal(have) {
                report.uncovered_neutral += 1;
            } else {
                report.child_only += 1;
                let remove = have.hits().cloned().collect();
                report.findings.push(Finding {
                    time: have.time(),
                    place,
                    kind: FindingKind::ChildOnly,
                    add: Vec::new(),
                    remove,
                    volume: None,
                    mixed_gains: false,
                });
            }
            continue;
        }
        report.covered += 1;
        if blocked.contains(&place) {
            report.not_checked += 1;
            continue;
        }
        if let Some(mix) = problems.iter().find(|p| p.place == place && problem_is_mixable(p, Placement::GreenLines)) {
            mixes.insert(i, mix);
            continue;
        }
        report.compared += 1;
        if let Some(finding) = diff(want, have, folder_files) {
            match finding.kind {
                FindingKind::Missing => report.missing += 1,
                FindingKind::Extra => report.extra += 1,
                FindingKind::MissingAndExtra => {
                    report.missing += 1;
                    report.extra += 1;
                }
                FindingKind::VolumeOnly => report.volume_only += 1,
                FindingKind::ChildOnly => report.child_only += 1,
            }
            report.findings.push(finding);
        }
    }
    report.pile_ups = mixes
        .into_values()
        .map(|p| PileUp {
            time: p.time,
            place: p.place,
            layers: match &p.kind {
                crate::compile::ProblemKind::NeedsSampleMix(layers) => layers.clone(),
                _ => Vec::new(),
            },
        })
        .collect();
    IntegrityOutcome::Report(report)
}

/// At most one sound, and that a hitnormal in any sample set, index or volume (8.1 M2 neutral).
fn plays_plain_hitnormal(m: &Moment) -> bool {
    let mut hits = m.hits();
    matches!((hits.next(), hits.next()), (None, _) | (Some(SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }), None))
}

/// What a lane plays, as a comparable key: the folder file (lower-cased, `/` separators) or the
/// skin sound's lookup names, so a custom index that falls back to the skin equals index 0.
fn plays_key(lane: &SampleIdentity, folder_files: &[String]) -> String {
    match resolve_one(&legacy_sample(lane), folder_files).plays {
        Plays::BeatmapFile(name) => format!("file:{}", name.replace('\\', "/").to_lowercase()),
        Plays::Skin { lookup_names } => format!("skin:{}", lookup_names.join("|")),
    }
}

/// Each sound a moment plays, by `plays_key`, with the lane naming it and its played volume.
fn sounds(m: &Moment, folder_files: &[String]) -> BTreeMap<String, (SampleIdentity, i32)> {
    m.hits().map(|lane| (plays_key(lane, folder_files), (lane.clone(), played_volume(m.hit_volume(lane))))).collect()
}

fn one_gain(sounds: &BTreeMap<String, (SampleIdentity, i32)>) -> Option<i32> {
    let mut gains = sounds.values().map(|(_, v)| *v);
    let first = gains.next()?;
    gains.all(|v| v == first).then_some(first)
}

fn diff(want: &Moment, have: &Moment, folder_files: &[String]) -> Option<Finding> {
    let (expected, current) = (sounds(want, folder_files), sounds(have, folder_files));
    let add: Vec<SampleIdentity> = expected.iter().filter(|(k, _)| !current.contains_key(*k)).map(|(_, (l, _))| l.clone()).collect();
    let remove: Vec<SampleIdentity> = current.iter().filter(|(k, _)| !expected.contains_key(*k)).map(|(_, (l, _))| l.clone()).collect();
    let finding = |kind, volume, mixed_gains, add, remove| Some(Finding { time: have.time(), place: have.place(), kind, add, remove, volume, mixed_gains });
    match (add.is_empty(), remove.is_empty()) {
        (false, true) => return finding(FindingKind::Missing, None, false, add, remove),
        (true, false) => return finding(FindingKind::Extra, None, false, add, remove),
        (false, false) => return finding(FindingKind::MissingAndExtra, None, false, add, remove),
        (true, true) => {}
    }
    if expected.iter().all(|(k, (_, v))| current[k].1 == *v) {
        return None;
    }
    match (one_gain(&current), one_gain(&expected)) {
        (Some(c), Some(e)) => finding(FindingKind::VolumeOnly, Some((c, e)), false, add, remove),
        _ => finding(FindingKind::VolumeOnly, None, true, add, remove),
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/integrity.rs"]
mod tests;
