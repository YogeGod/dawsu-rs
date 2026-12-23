//! Honest per-target Export verdict (P3-01 S2): did any source moment land in this target, and
//! did its read-back pass? The summary card is green only when every included target is `Ok`.

use crate::output::{FileVerificationReport, WritePlan};
use dawsu_hitsounding::copy::{MomentOutcome, MomentReport};
use std::path::PathBuf;

/// Why no source moment landed in a target.
#[derive(Clone, Debug, PartialEq)]
pub enum NothingLandedReason {
    /// The target difficulty has no hit objects to land on.
    TargetEmpty,
    /// Every source moment missed Match within; `nearest_ms` is the smallest miss distance.
    AllOutsideTolerance { nearest_ms: f64 },
    /// No source moment that has an object fits on it.
    NothingFits,
}

/// One target's Export verdict, highest precedence first.
#[derive(Clone, Debug, PartialEq)]
pub enum TargetVerdict {
    ReadBackFailed,
    Refused,
    NotCopied,
    NothingLanded(NothingLandedReason),
    Ok,
}

/// Precedence: ReadBackFailed > Refused > NotCopied > NothingLanded > Ok. A moment has landed when
/// it is Matched, displaced by a later moment, or placed on a slider body. An empty `moments`
/// (the source has no moments, or Copy hitsounds is off) is `Ok`: there was nothing to copy.
pub fn target_verdict(moments: &[MomentReport], refused: bool, copied: bool, verification: Option<&FileVerificationReport>) -> TargetVerdict {
    if verification.is_some_and(|v| !v.passed) {
        return TargetVerdict::ReadBackFailed;
    }
    if refused {
        return TargetVerdict::Refused;
    }
    if !copied {
        return TargetVerdict::NotCopied;
    }
    let landed = moments.iter().any(|m| {
        matches!(
            m.outcome,
            MomentOutcome::Matched { .. }
                | MomentOutcome::KeptChange { .. }
                | MomentOutcome::DisplacedByLaterMoment { .. }
                | MomentOutcome::OnSliderBody { .. }
        )
    });
    if moments.is_empty() || landed {
        return TargetVerdict::Ok;
    }
    if moments.iter().any(|m| matches!(m.outcome, MomentOutcome::DoesNotFit { .. })) {
        return TargetVerdict::NothingLanded(NothingLandedReason::NothingFits);
    }
    let nearest = moments
        .iter()
        .filter_map(|m| match m.outcome {
            MomentOutcome::OutsideTolerance { distance_ms, .. } => Some(distance_ms),
            _ => None,
        })
        .reduce(f64::min);
    TargetVerdict::NothingLanded(match nearest {
        Some(nearest_ms) => NothingLandedReason::AllOutsideTolerance { nearest_ms },
        None => NothingLandedReason::TargetEmpty,
    })
}

impl WritePlan {
    /// The verdict per planned difficulty, the new hitsound difficulty first. Refused and not-copied
    /// targets never reach a plan (`skipped` lists them), so only read-back, nothing-landed and Ok
    /// show up.
    pub fn target_verdicts(&self) -> Vec<(PathBuf, TargetVerdict)> {
        self.moments
            .iter()
            .map(|(path, moments)| {
                let verification = self.files.iter().find(|f| f.path == *path).and_then(|f| f.verification());
                (path.clone(), target_verdict(moments, false, true, verification))
            })
            .collect()
    }
}

/// One target's moments as Export's review list groups them (P3-01 S3), each group in source time
/// order. Q3: a moment displaced by a later one landed, but sits in its own Overridden group.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MomentGroups {
    /// Has an object that cannot hold it, so the object keeps its sound.
    pub does_not_fit: Vec<MomentReport>,
    /// Outside Match within, or the target has no hit objects.
    pub unmatched: Vec<MomentReport>,
    pub overridden: Vec<MomentReport>,
    pub on_slider_body: Vec<MomentReport>,
    pub matched: Vec<MomentReport>,
}

pub fn group_moments(moments: &[MomentReport]) -> MomentGroups {
    let mut groups = MomentGroups::default();
    for moment in moments {
        let group = match moment.outcome {
            MomentOutcome::DoesNotFit { .. } => &mut groups.does_not_fit,
            MomentOutcome::OutsideTolerance { .. } | MomentOutcome::NoTarget => &mut groups.unmatched,
            MomentOutcome::DisplacedByLaterMoment { .. } => &mut groups.overridden,
            MomentOutcome::OnSliderBody { .. } => &mut groups.on_slider_body,
            MomentOutcome::Matched { .. } | MomentOutcome::KeptChange { .. } => &mut groups.matched,
        };
        group.push(moment.clone());
    }
    for group in [&mut groups.does_not_fit, &mut groups.unmatched, &mut groups.overridden, &mut groups.on_slider_body, &mut groups.matched] {
        group.sort_by(|a, b| a.source_time.ms().total_cmp(&b.source_time.ms()));
    }
    groups
}

impl WritePlan {
    /// The review list's groups per planned difficulty, the new hitsound difficulty first. Callers
    /// build it once per preview.
    pub fn moment_groups(&self) -> Vec<(PathBuf, MomentGroups)> {
        self.moments.iter().map(|(path, moments)| (path.clone(), group_moments(moments))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::SongTime;
    use dawsu_hitsounding::{Place, ProblemKind};

    fn at(ms: i32, outcome: MomentOutcome) -> MomentReport {
        MomentReport { source_time: SongTime::from_ms(f64::from(ms)), lanes: Vec::new(), outcome }
    }
    fn matched(ms: i32) -> MomentReport {
        at(ms, MomentOutcome::Matched { target_time: SongTime::from_ms(f64::from(ms)), target_place: Place::NoObject, distance_ms: 0.0 })
    }
    fn does_not_fit(ms: i32) -> MomentReport {
        let target_time = SongTime::from_ms(f64::from(ms));
        at(ms, MomentOutcome::DoesNotFit { target_time, target_place: Place::NoObject, reason: ProblemKind::LookupWindowTaken })
    }
    fn outside(ms: i32, distance_ms: f64) -> MomentReport {
        at(ms, MomentOutcome::OutsideTolerance { nearest_target: SongTime::from_ms(f64::from(ms)), distance_ms })
    }
    fn report(passed: bool) -> FileVerificationReport {
        FileVerificationReport { passed, ..Default::default() }
    }

    #[test]
    fn read_back_failure_beats_every_other_verdict() {
        let failed = report(false);
        assert_eq!(target_verdict(&[outside(0, 9.0)], true, false, Some(&failed)), TargetVerdict::ReadBackFailed);
        assert_eq!(target_verdict(&[matched(0)], false, true, Some(&failed)), TargetVerdict::ReadBackFailed);
    }

    #[test]
    fn refused_beats_not_copied_and_nothing_landed() {
        let passed = report(true);
        assert_eq!(target_verdict(&[outside(0, 9.0)], true, false, Some(&passed)), TargetVerdict::Refused);
        assert_eq!(target_verdict(&[matched(0)], true, true, None), TargetVerdict::Refused);
    }

    #[test]
    fn not_copied_beats_nothing_landed() {
        assert_eq!(target_verdict(&[outside(0, 9.0)], false, false, None), TargetVerdict::NotCopied);
        assert_eq!(target_verdict(&[matched(0)], false, false, Some(&report(true))), TargetVerdict::NotCopied);
    }

    #[test]
    fn an_empty_target_lands_nothing_even_when_read_back_passes() {
        let moments = [at(0, MomentOutcome::NoTarget), at(500, MomentOutcome::NoTarget)];
        assert_eq!(target_verdict(&moments, false, true, Some(&report(true))), TargetVerdict::NothingLanded(NothingLandedReason::TargetEmpty));
    }

    #[test]
    fn all_outside_tolerance_reports_the_nearest_miss() {
        let moments = [outside(0, 30.0), outside(500, 12.0), outside(1000, 250.0)];
        assert_eq!(
            target_verdict(&moments, false, true, Some(&report(true))),
            TargetVerdict::NothingLanded(NothingLandedReason::AllOutsideTolerance { nearest_ms: 12.0 })
        );
    }

    #[test]
    fn a_target_where_nothing_fits_is_not_called_empty() {
        let moments = [does_not_fit(0), outside(500, 12.0)];
        assert_eq!(target_verdict(&moments, false, true, Some(&report(true))), TargetVerdict::NothingLanded(NothingLandedReason::NothingFits));
        assert_eq!(target_verdict(&[does_not_fit(0), matched(500)], false, true, None), TargetVerdict::Ok);
    }

    #[test]
    fn landed_moments_give_ok() {
        assert_eq!(target_verdict(&[matched(0)], false, true, Some(&report(true))), TargetVerdict::Ok);
        let displaced = at(0, MomentOutcome::DisplacedByLaterMoment { target_time: SongTime::from_ms(0.0), target_place: Place::NoObject });
        assert_eq!(target_verdict(&[displaced], false, true, None), TargetVerdict::Ok);
    }

    #[test]
    fn all_moments_on_slider_bodies_give_ok() {
        let moments = [
            at(0, MomentOutcome::OnSliderBody { target_time: SongTime::from_ms(0.0) }),
            at(250, MomentOutcome::OnSliderBody { target_time: SongTime::from_ms(250.0) }),
        ];
        assert_eq!(target_verdict(&moments, false, true, Some(&report(true))), TargetVerdict::Ok);
    }

    #[test]
    fn a_mix_of_landed_and_outside_tolerance_gives_ok() {
        let moments = [outside(0, 40.0), matched(500), outside(1000, 7.0)];
        assert_eq!(target_verdict(&moments, false, true, Some(&report(true))), TargetVerdict::Ok);
    }

    fn times(group: &[MomentReport]) -> Vec<f64> {
        group.iter().map(|m| m.source_time.ms()).collect()
    }

    #[test]
    fn group_moments_puts_each_outcome_in_its_group() {
        let displaced = at(250, MomentOutcome::DisplacedByLaterMoment { target_time: SongTime::from_ms(260.0), target_place: Place::NoObject });
        let body = at(750, MomentOutcome::OnSliderBody { target_time: SongTime::from_ms(750.0) });
        let moments = [matched(0), displaced.clone(), outside(500, 6.0), does_not_fit(600), body.clone(), at(1000, MomentOutcome::NoTarget), matched(1250)];
        let groups = group_moments(&moments);
        assert_eq!(times(&groups.does_not_fit), [600.0]);
        assert_eq!(times(&groups.unmatched), [500.0, 1000.0]);
        assert_eq!(groups.overridden, [displaced]);
        assert_eq!(groups.on_slider_body, [body]);
        assert_eq!(times(&groups.matched), [0.0, 1250.0]);
    }

    #[test]
    fn group_moments_sorts_each_group_by_source_time() {
        let moments = [outside(900, 7.0), matched(600), at(100, MomentOutcome::NoTarget), outside(400, 9.0), matched(300)];
        let groups = group_moments(&moments);
        assert_eq!(times(&groups.unmatched), [100.0, 400.0, 900.0]);
        assert_eq!(times(&groups.matched), [300.0, 600.0]);
        assert!(groups.overridden.is_empty() && groups.on_slider_body.is_empty());
    }

    #[test]
    fn group_moments_of_nothing_is_empty() {
        assert_eq!(group_moments(&[]), MomentGroups::default());
    }

    #[test]
    fn no_moments_means_nothing_to_copy_and_is_ok() {
        assert_eq!(target_verdict(&[], false, true, Some(&report(true))), TargetVerdict::Ok);
        assert_eq!(target_verdict(&[], false, true, None), TargetVerdict::Ok);
    }
}
