//! What the last finished check found for every difficulty. Made once per check, never per frame.

use super::hit_timeline::{HitTimeline, Sounds};
use super::own::Own;
use super::words;
use dawsu_application::ExportPreview;
use dawsu_application::output::HitCounts;
use dawsu_application::verdict::{NothingLandedReason, TargetVerdict};
use dawsu_hitsounding::ProblemKind;
use dawsu_hitsounding::copy::{MomentOutcome, MomentReport};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Places that keep the sound the difficulty has, for one reason.
pub(super) struct Kept {
    pub(super) text: String,
    pub(super) times: Vec<f64>,
}

/// One difficulty's result.
#[derive(Default)]
pub(super) struct Found {
    /// The file would change.
    pub(super) changes: bool,
    pub(super) hits: HitCounts,
    /// How far the nearest object is, when no hit has one near enough.
    pub(super) nearest_ms: Option<f64>,
    /// Why Export does not write it.
    pub(super) skipped: Option<String>,
    /// What the read-back check found wrong.
    pub(super) failed: Option<String>,
    pub(super) kept: Vec<Kept>,
    /// The mapper's own hitsounds in it.
    pub(super) own: Own,
    /// What the extra options did.
    pub(super) extras: Option<String>,
    pub(super) timeline: HitTimeline,
}

/// The times of the hits that do not fit, by reason. Hits at one time are one hit.
fn unfit(moments: &[MomentReport]) -> BTreeMap<String, Vec<f64>> {
    let mut by_reason: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for moment in moments.iter().filter(|moment| !moment.lanes.is_empty()) {
        if let MomentOutcome::DoesNotFit { reason, .. } = &moment.outcome {
            by_reason.entry(words::reason(reason)).or_default().push(moment.source_time.ms());
        }
    }
    by_reason
}

fn others(left_out: impl Iterator<Item = (f64, ProblemKind)>) -> BTreeMap<String, Vec<f64>> {
    let mut by_reason: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for (ms, kind) in left_out {
        by_reason.entry(words::reason(&kind)).or_default().push(ms);
    }
    by_reason
}

/// The results of the last finished check, by difficulty.
#[derive(Default)]
pub(super) struct Results {
    preview: Option<u64>,
    rows: HashMap<PathBuf, Found>,
    /// The file of the new hitsound difficulty.
    pub(super) new_difficulty: Option<PathBuf>,
}

impl Results {
    /// Takes over a new check. The old results stay until then, so the rows do not jump.
    pub(super) fn refresh(&mut self, preview: &ExportPreview, sounds: impl FnOnce() -> Sounds) {
        if self.preview == Some(preview.id) {
            return;
        }
        let plan = &preview.plan;
        let sounds = sounds();
        let verdicts: HashMap<PathBuf, TargetVerdict> = plan.target_verdicts().into_iter().collect();
        let mut rows = HashMap::new();
        for ((path, moments), (_, hits)) in plan.moments().iter().zip(plan.hit_counts()) {
            let nearest_ms = match verdicts.get(path) {
                Some(TargetVerdict::NothingLanded(NothingLandedReason::AllOutsideTolerance { nearest_ms })) => Some(*nearest_ms),
                _ => None,
            };
            let mut kept: Vec<Kept> = unfit(moments).into_iter().map(|(reason, times)| Kept { text: words::do_not_fit(times.len(), &reason), times }).collect();
            let others = others(plan.others_left_out(path).map(|problem| (problem.time.ms(), problem.kind.clone())));
            kept.extend(others.into_iter().map(|(reason, times)| Kept { text: words::others_keep(times.len(), &reason), times }));
            let file = plan.files.iter().find(|file| file.path == *path);
            let failed = file.and_then(|file| file.verification()).filter(|check| !check.passed);
            let own = plan.own.iter().find(|own| own.path == *path);
            if let Some(times) = own.map(|own| own.gave_way.iter().map(|time| time.ms()).collect::<Vec<_>>()).filter(|times| !times.is_empty()) {
                kept.push(Kept { text: words::gave_way(times.len()), times });
            }
            let counts = plan.targets.iter().find(|target| target.path == *path);
            rows.insert(
                path.clone(),
                Found {
                    hits,
                    nearest_ms,
                    failed: failed.map(super::verify_text::failure_text),
                    kept,
                    extras: counts.and_then(|target| words::extras(target.muted, target.fallback_applied, target.kept_from_silent)),
                    own: own.map(|own| Own::of(own, &sounds)).unwrap_or_default(),
                    changes: file.is_some_and(|file| file.expected.as_deref() != Some(file.file.to_bytes().as_slice())),
                    timeline: HitTimeline::of(moments, own.map_or(&[], |own| &own.kept), &sounds, words::why),
                    ..Found::default()
                },
            );
        }
        for skipped in &plan.skipped {
            let path = if skipped.new_difficulty { super::NEW_DIFFICULTY.into() } else { skipped.path.clone() };
            rows.insert(path, Found { skipped: Some(skipped.reason.clone()), ..Found::default() });
        }
        *self = Self { preview: Some(preview.id), rows, new_difficulty: plan.generated_file().map(Path::to_path_buf) };
    }

    pub(super) fn of(&self, path: &Path) -> Option<&Found> {
        self.rows.get(path)
    }
}
