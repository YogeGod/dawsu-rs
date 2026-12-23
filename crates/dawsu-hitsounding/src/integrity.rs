//! Cross-difficulty integrity (P3-03, slices S1 and S2): where a child difficulty's hitsounds differ from
//! the master's, as a dry run of Import (Copy hitsounds, master to child). Read-only diagnostics:
//! nothing here writes a file or places a hit (osu! Ranking Criteria).
//!
//! A finding is what the Import's own plan would change. `check` runs one Copy plan with the
//! caller's options (`import_options()` for the overview), decompiles the child the same way Copy
//! does, and compares, per child object moment the master covers, what each lane plays:
//! - a plan problem Copy could not render (`compile::problem_is_mixable` false) counts as
//!   `blocking`: Copy refuses the whole plan while any is left;
//! - a mixable problem is a `PileUp` (layers Copy would render into a mix), never compared;
//! - otherwise sounds the plan plays and the child does not are Missing, the reverse are Extra,
//!   and the same sounds at other gains are VolumeOnly.
//!
//! Uncovered child object moments (no master moment matched to them) are not in the plan's reach
//! under Keep unmatched hits (OD4 A), so they are never compared. They are split (8.1 M2):
//! - **neutral** when the moment plays at most one sound and that is a hitnormal (any sample set,
//!   index or volume): a plain slider tail the master leaves out. Counted only; never blocks clean;
//! - **child-only** otherwise (an addition, a custom file, or more than one sound): an Extra the
//!   Import keeps (OD3 A). It blocks clean, but Import cannot fix it (`import_would_change`).
//!
//! The clean rule (8.2 items 16-17) lives on `IntegrityReport`. Every pile-up here is unresolved;
//! the application resolves them by rendering (slice S5).

use crate::compile::{Placement, ProblemKind, SaveProblem, problem_is_mixable};
use crate::copy::{CopyMode, CopyOptions, CopyOutcome, MomentOutcome, MomentReport, TargetOutcome, copy_hitsounds};
use crate::decompile::{Decompiled, decompile};
use crate::model::{Hitsounds, Moment, Place, legacy_sample};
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
    let child = match decompile(child_file, folder_files, cancel, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        Decompiled::UnsupportedMode { mode } => return IntegrityOutcome::UnsupportedMode { mode },
        Decompiled::Cancelled => return IntegrityOutcome::Cancelled,
    };
    let targets = std::slice::from_ref(child_file);
    match copy_hitsounds(master, master_file, targets, folder_files, options, cancel, &mut |_, _| {}) {
        CopyOutcome::Targets(outcomes) => match outcomes.into_iter().next() {
            Some(TargetOutcome::Planned(plan)) => compare(&plan.expected_hitsounds, &plan.moments, &plan.problems, &child, folder_files),
            Some(TargetOutcome::UnsupportedMode { mode }) => IntegrityOutcome::UnsupportedMode { mode },
            Some(TargetOutcome::Refused(why)) => IntegrityOutcome::Refused(why),
            None => IntegrityOutcome::Refused("Copy planned no target".into()),
        },
        CopyOutcome::InvalidOptions(why) => IntegrityOutcome::Refused(why),
        CopyOutcome::Cancelled => IntegrityOutcome::Cancelled,
    }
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
mod tests {
    use super::*;
    use crate::copy::TargetPlan;
    use crate::model::MomentId;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};

    fn read(text: &str) -> OsuFile {
        OsuFile::read(text.as_bytes().to_vec()).file
    }

    fn map_mode(mode: u8, objects: &str) -> OsuFile {
        read(&format!(
            "osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\nMode: {mode}\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[Events]\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n\r\n[HitObjects]\r\n{objects}\r\n"
        ))
    }

    fn map(objects: &str) -> OsuFile {
        map_mode(0, objects)
    }

    fn dec(file: &OsuFile, folder: &[String]) -> Hitsounds {
        match decompile(file, folder, &|| false, &mut |_, _| {}) {
            Decompiled::Done(h) => h,
            other => panic!("{other:?}"),
        }
    }

    fn run_with(master: &Hitsounds, master_file: &OsuFile, child: &OsuFile, folder: &[String]) -> IntegrityOutcome {
        check(master, master_file, child, folder, &import_options(), &|| false)
    }

    fn report_with(master: &Hitsounds, master_file: &OsuFile, child: &OsuFile, folder: &[String]) -> IntegrityReport {
        match run_with(master, master_file, child, folder) {
            IntegrityOutcome::Report(r) => r,
            other => panic!("{other:?}"),
        }
    }

    fn report(master: &OsuFile, child: &OsuFile) -> IntegrityReport {
        report_with(&dec(master, &[]), master, child, &[])
    }

    fn plan(master: &Hitsounds, master_file: &OsuFile, child: &OsuFile) -> TargetPlan {
        match copy_hitsounds(master, master_file, std::slice::from_ref(child), &[], &import_options(), &|| false, &mut |_, _| {}) {
            CopyOutcome::Targets(mut t) => match t.remove(0) {
                TargetOutcome::Planned(p) => *p,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    fn std_lane(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
    }

    const PLAIN: &str = "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:";

    #[test]
    fn identical_diffs_have_no_findings() {
        let file = map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,2,2:0:0:0:\r\n100,100,3000,2,0,L|300:100,1,200,8|0,0:0|0:0,0:0:0:0:");
        let r = report(&file, &file);
        assert!(r.findings.is_empty() && r.pile_ups.is_empty(), "{r:?}");
        assert_eq!((r.missing, r.extra, r.volume_only, r.blocking, r.not_checked), (0, 0, 0, 0, 0));
        assert_eq!((r.child_objects, r.covered, r.compared), (4, 4, 4));
    }

    #[test]
    fn child_missing_a_master_clap_is_missing() {
        let master = map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let r = report(&master, &map(PLAIN));
        assert_eq!((r.missing, r.extra, r.volume_only), (1, 0, 0), "{r:?}");
        assert_eq!(r.findings.len(), 1);
        let f = &r.findings[0];
        assert_eq!((f.kind, f.time.ms()), (FindingKind::Missing, 1000.0));
        assert_eq!(f.add, vec![std_lane(SampleSet::Soft, Hitsound::Clap, 1)]);
        assert!(f.remove.is_empty());
    }

    #[test]
    fn child_extra_whistle_is_extra() {
        let child = map("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,2,0:0:0:0:");
        let r = report(&map(PLAIN), &child);
        assert_eq!((r.missing, r.extra, r.volume_only), (0, 1, 0), "{r:?}");
        let f = &r.findings[0];
        assert_eq!((f.kind, f.time.ms()), (FindingKind::Extra, 2000.0));
        assert_eq!(f.remove, vec![std_lane(SampleSet::Soft, Hitsound::Whistle, 1)]);
    }

    #[test]
    fn different_sample_set_is_one_missing_and_extra_moment() {
        let master = map("256,192,1000,1,0,1:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let r = report(&master, &map(PLAIN));
        assert_eq!(r.findings.len(), 1, "{r:?}");
        assert_eq!((r.missing, r.extra), (1, 1));
        let f = &r.findings[0];
        assert_eq!(f.kind, FindingKind::MissingAndExtra);
        assert_eq!(r.discrepancies(), 1, "one moment, counted once");
        assert_eq!(f.add, vec![std_lane(SampleSet::Normal, Hitsound::Normal, 1)]);
        assert_eq!(f.remove, vec![std_lane(SampleSet::Soft, Hitsound::Normal, 1)]);
    }

    #[test]
    fn master_moment_without_child_object_is_ignored() {
        let master = map("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,8,0:0:0:0:");
        let r = report(&master, &map(PLAIN));
        assert!(r.findings.is_empty(), "{r:?}");
        assert_eq!((r.child_objects, r.covered, r.compared), (2, 2, 2));
    }

    #[test]
    fn custom_index_falling_back_to_skin_has_no_finding() {
        let master = map("256,192,1000,1,8,0:0:2:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let child = map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let r = report(&master, &child);
        assert!(r.findings.is_empty(), "index 2 has no file, so it plays the skin's clap: {r:?}");
        // With the file in the folder, index 2 plays it, and the child's skin clap differs.
        let folder = vec!["soft-hitclap2.wav".to_string()];
        let r = report_with(&dec(&master, &folder), &master, &child, &folder);
        assert_eq!(r.findings.len(), 1, "{r:?}");
        assert_eq!(r.findings[0].kind, FindingKind::MissingAndExtra);
    }

    #[test]
    fn volume_only_difference_is_volume_only() {
        let master = map("256,192,1000,1,0,0:0:0:80:\r\n256,192,2000,1,0,0:0:0:0:");
        let child = map("256,192,1000,1,0,0:0:0:40:\r\n256,192,2000,1,0,0:0:0:0:");
        let r = report(&master, &child);
        assert_eq!((r.missing, r.extra, r.volume_only), (0, 0, 1), "{r:?}");
        let f = &r.findings[0];
        assert_eq!((f.kind, f.volume, f.mixed_gains), (FindingKind::VolumeOnly, Some((40, 80)), false));
        assert!(f.add.is_empty() && f.remove.is_empty());
    }

    #[test]
    fn per_lane_gains_show_mixed_gains() {
        // A plan with per-lane gains on one moment: compared through the plan's expected state,
        // since a file child holds one volume per moment.
        let file = map("256,192,1000,1,8,0:0:0:80:\r\n256,192,2000,1,0,0:0:0:0:");
        let master = dec(&file, &[]);
        let p = plan(&master, &file, &file);
        let mut expected = p.expected_hitsounds.clone();
        expected.set_hit_volume(MomentId(0), &std_lane(SampleSet::Soft, Hitsound::Clap, 1), 30);
        let IntegrityOutcome::Report(r) = compare(&expected, &p.moments, &p.problems, &dec(&file, &[]), &[]) else {
            panic!("not a report");
        };
        assert_eq!(r.volume_only, 1, "{r:?}");
        let f = &r.findings[0];
        assert_eq!((f.kind, f.volume, f.mixed_gains), (FindingKind::VolumeOnly, None, true));
    }

    #[test]
    fn blocking_problem_is_counted_not_compared() {
        // Node 1 of a 3.6 ms span slider asks for its own volume: its green line would be read by
        // the head and the body too, so compile refuses it (LookupWindowTaken).
        let file = map("100,100,1000,2,0,L|101:100,3,1");
        let mut master = dec(&file, &[]);
        let node1 = master.moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).unwrap();
        master.set_volume(MomentId(node1), 77);
        let r = report_with(&master, &file, &file, &[]);
        assert_eq!(r.blocking, 1, "{r:?}");
        assert_eq!(r.not_checked, 1);
        assert_eq!(r.compared + r.pile_ups.len() + r.not_checked, r.covered);
        assert!(r.findings.is_empty(), "the blocked moment is not compared: {r:?}");
        assert!(r.pile_ups.is_empty());
    }

    #[test]
    fn layered_master_on_unimported_child_is_pile_up() {
        let master = map("256,192,1000,1,0,0:0:0:0:\r\n300,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let r = report(&master, &map(PLAIN));
        assert_eq!(r.pile_ups.len(), 1, "{r:?}");
        let pile = &r.pile_ups[0];
        assert_eq!(pile.time.ms(), 1000.0);
        assert_eq!(pile.layers.len(), 3, "hitnormal twice and a clap: {pile:?}");
        assert_eq!((r.blocking, r.not_checked, r.compared), (0, 0, 1));
        assert_eq!(r.compared + r.pile_ups.len() + r.not_checked, r.covered);
        assert!(r.findings.is_empty(), "a pile-up is never compared as Missing or Extra: {r:?}");
    }

    #[test]
    fn moment_count_mismatch_gives_not_checked_never_findings() {
        let file = map(PLAIN);
        let master = dec(&map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,8,0:0:0:0:"), &[]);
        let p = plan(&master, &file, &file);
        let mut expected = p.expected_hitsounds.clone();
        expected.add_moment(SongTime::from_ms(1500.0), 100);
        let outcome = compare(&expected, &p.moments, &p.problems, &dec(&file, &[]), &[]);
        assert!(matches!(outcome, IntegrityOutcome::NotChecked(_)), "{outcome:?}");
    }

    #[test]
    fn taiko_child_is_unsupported_mode() {
        let master = map(PLAIN);
        let outcome = run_with(&dec(&master, &[]), &master, &map_mode(1, PLAIN), &[]);
        assert_eq!(outcome, IntegrityOutcome::UnsupportedMode { mode: 1 });
    }

    #[test]
    fn empty_master_has_nothing_covered() {
        let r = report(&map(""), &map(PLAIN));
        assert_eq!((r.child_objects, r.covered, r.compared), (2, 0, 0), "{r:?}");
        assert!(r.findings.is_empty());
    }

    #[test]
    fn all_outside_tolerance_has_nothing_covered() {
        let master = map("256,192,1010,1,8,0:0:0:0:\r\n256,192,2010,1,8,0:0:0:0:");
        let r = report(&master, &map(PLAIN));
        assert_eq!((r.child_objects, r.covered, r.compared), (2, 0, 0), "{r:?}");
        assert!(r.findings.is_empty());
    }

    #[test]
    fn stacked_child_objects_are_both_covered() {
        let child = map("256,192,1000,1,0,0:0:0:0:\r\n300,192,1000,1,0,0:0:0:0:");
        let r = report(&map("256,192,1000,1,0,0:0:0:0:"), &child);
        assert_eq!((r.child_objects, r.covered), (2, 2), "{r:?}");
    }

    /// A master with circles at 1000 and 3000 ms; no master moment near the slider tail (~3714 ms).
    const MASTER_NO_TAIL: &str = "256,192,1000,1,0,0:0:0:0:\r\n100,100,3000,1,0,0:0:0:0:";

    /// A child with a circle at 1000 and a slider at 3000 whose tail plays `edge`/`edge_set`.
    fn child_with_tail(edge: u8, edge_set: &str) -> OsuFile {
        map(&format!("256,192,1000,1,0,0:0:0:0:\r\n100,100,3000,2,0,L|300:100,1,200,0|{edge},0:0|{edge_set},0:0:0:0:"))
    }

    #[test]
    fn plain_uncovered_slider_tail_does_not_block_clean() {
        let r = report(&map(MASTER_NO_TAIL), &child_with_tail(0, "0:0"));
        assert_eq!((r.child_objects, r.covered, r.uncovered_neutral, r.child_only), (3, 2, 1, 0), "{r:?}");
        assert!(r.findings.is_empty());
        assert!(r.is_clean() && !r.import_would_change());
        assert_eq!(r.discrepancies(), 0);
    }

    #[test]
    fn plain_uncovered_tail_in_another_sample_set_is_neutral() {
        let child = child_with_tail(0, "1:0");
        let tail = dec(&child, &[]).moments().iter().find(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).unwrap().clone();
        assert_eq!(tail.hits().cloned().collect::<Vec<_>>(), vec![std_lane(SampleSet::Normal, Hitsound::Normal, 1)]);
        let r = report(&map(MASTER_NO_TAIL), &child);
        assert_eq!((r.uncovered_neutral, r.child_only), (1, 0), "{r:?}");
        assert!(r.is_clean(), "{r:?}");
    }

    #[test]
    fn uncovered_child_clap_is_child_only_extra() {
        let r = report(&map(MASTER_NO_TAIL), &child_with_tail(8, "0:0"));
        assert_eq!((r.uncovered_neutral, r.child_only, r.extra, r.missing), (0, 1, 0, 0), "{r:?}");
        assert_eq!(r.findings.len(), 1);
        let f = &r.findings[0];
        assert_eq!(f.kind, FindingKind::ChildOnly);
        assert!(matches!(f.place, Place::SliderNode { node: 1, .. }), "{f:?}");
        assert!(f.add.is_empty());
        assert!(f.remove.contains(&std_lane(SampleSet::Soft, Hitsound::Clap, 1)), "{f:?}");
    }

    #[test]
    fn row_with_only_child_only_extras_is_not_clean_and_import_would_not_change_it() {
        let r = report(&map(MASTER_NO_TAIL), &child_with_tail(8, "0:0"));
        assert!(!r.is_clean(), "{r:?}");
        assert!(!r.import_would_change(), "Import keeps child-only sounds: {r:?}");
        assert!(!r.nothing_to_compare());
        assert_eq!(r.discrepancies(), 1);
    }

    #[test]
    fn blocking_problem_blocks_clean() {
        let file = map("100,100,1000,2,0,L|101:100,3,1");
        let mut master = dec(&file, &[]);
        let node1 = master.moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).unwrap();
        master.set_volume(MomentId(node1), 77);
        let r = report_with(&master, &file, &file, &[]);
        assert_eq!(r.blocking, 1, "{r:?}");
        assert_eq!(r.missing + r.extra + r.child_only + r.unresolved_pile_ups(), 0, "nothing else to flag: {r:?}");
        assert!(!r.is_clean());
        assert!(!r.import_would_change(), "Copy refuses the plan while a blocking problem is left");
    }

    #[test]
    fn unresolved_pile_up_blocks_clean() {
        let master = map("256,192,1000,1,0,0:0:0:0:\r\n300,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let r = report(&master, &map(PLAIN));
        assert_eq!((r.unresolved_pile_ups(), r.missing, r.extra, r.child_only, r.blocking), (1, 0, 0, 0, 0), "{r:?}");
        assert!(!r.is_clean());
        assert!(r.import_would_change());
        assert_eq!(r.discrepancies(), 1);
    }

    #[test]
    fn volume_only_does_not_block_clean_but_import_would_change_it() {
        let master = map("256,192,1000,1,0,0:0:0:80:\r\n256,192,2000,1,0,0:0:0:0:");
        let child = map("256,192,1000,1,0,0:0:0:40:\r\n256,192,2000,1,0,0:0:0:0:");
        let r = report(&master, &child);
        assert_eq!(r.volume_only, 1, "{r:?}");
        assert!(r.is_clean());
        assert!(r.import_would_change());
        assert_eq!(r.discrepancies(), 0);
    }

    #[test]
    fn empty_master_is_nothing_to_compare_never_clean() {
        let r = report(&map(""), &map(PLAIN));
        assert!(r.nothing_to_compare(), "{r:?}");
        assert!(!r.is_clean());
        assert!(!r.import_would_change());
        assert_eq!(r.uncovered_neutral, 2, "plain circles are neutral even with nothing covered");
    }

    #[test]
    fn coverage_counts_child_objects_with_a_master_moment() {
        let r = report(&map("256,192,1000,1,8,0:0:0:0:"), &map(PLAIN));
        assert_eq!((r.child_objects, r.covered, r.uncovered_neutral, r.child_only), (2, 1, 1, 0), "{r:?}");
        assert_eq!(r.missing, 1);
        assert!(!r.is_clean() && r.import_would_change());
    }

    #[test]
    fn decompile_is_deterministic() {
        let files = [
            map("256,192,1000,1,8,0:0:0:0:\r\n100,100,3000,2,2,L|300:100,2,200,8|0|2,1:0|0:0|2:0,0:0:2:60:\r\n256,192,5000,12,4,6000,0:0:0:0:"),
            OsuFile::read(dawsu_test_support::save_pack_bytes("owner/catalyst-impetus-std.osu")).file,
        ];
        for file in &files {
            let (a, b) = (dec(file, &[]), dec(file, &[]));
            assert_eq!(a.moments().len(), b.moments().len());
            for (x, y) in a.moments().iter().zip(b.moments()) {
                assert_eq!((x.time(), x.place()), (y.time(), y.place()));
            }
        }
    }

    /// Step 0 (P3-03 S1): the problem kinds and the blocking count for the catalyst pair under
    /// `import_options()`. Run with `--ignored --nocapture`; S2 pins the number it prints.
    #[test]
    #[ignore]
    fn catalyst_import_options_problem_kinds() {
        let read_pack = |name: &str| OsuFile::read(dawsu_test_support::save_pack_bytes(name)).file;
        let master_file = read_pack("owner/catalyst-hitsound-diff.osu");
        let child_file = read_pack("owner/catalyst-impetus-std.osu");
        let master = dec(&master_file, &[]);
        let p = plan(&master, &master_file, &child_file);
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        for problem in &p.problems {
            let mixable = problem_is_mixable(problem, Placement::GreenLines);
            let name = format!("{:?}", problem.kind);
            let short = name.split('(').next().unwrap_or(&name).to_string();
            *kinds.entry(format!("{short} mixable={mixable}")).or_default() += 1;
        }
        println!("problems: {} {kinds:?} changed={} matched={}", p.problems.len(), p.changed, p.matched);
        // Copy's `changed` counts raw lane or volume changes; the check compares what plays. With an
        // empty folder listing every custom index falls back to the skin sound, so the catalyst
        // pair's index-only changes (index 0 to 2 and up) play the same and are no finding.
        let started = std::time::Instant::now();
        let r = report_with(&master, &master_file, &child_file, &[]);
        println!("check took {} ms", started.elapsed().as_millis());
        let started = std::time::Instant::now();
        dec(&child_file, &[]);
        println!("of which a child decompile takes about {} ms", started.elapsed().as_millis());
        println!(
            "blocking={} pile_ups={} not_checked={} missing={} extra={} volume_only={} compared={} covered={} child_objects={}",
            r.blocking,
            r.pile_ups.len(),
            r.not_checked,
            r.missing,
            r.extra,
            r.volume_only,
            r.compared,
            r.covered,
            r.child_objects
        );
        // With the master's custom-index files in the folder, each changed moment is a finding or
        // sits on a blocked (not checked) object.
        let mut folder: Vec<String> = master
            .moments()
            .iter()
            .flat_map(|m| m.hits().cloned().collect::<Vec<_>>())
            .filter_map(|lane| legacy_sample(&lane).legacy_lookup_names(true).into_iter().next())
            .filter(|name| name.ends_with(|c: char| c.is_ascii_digit()))
            .map(|name| format!("{name}.wav"))
            .collect();
        folder.sort();
        folder.dedup();
        let r = report_with(&master, &master_file, &child_file, &folder);
        println!(
            "with {} custom files: missing={} extra={} volume_only={} findings={} not_checked={}",
            folder.len(),
            r.missing,
            r.extra,
            r.volume_only,
            r.findings.len(),
            r.not_checked
        );
        assert_eq!(r.findings.len() + r.not_checked, p.changed, "{r:?}");
    }
}
