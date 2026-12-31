//! Per-target Export verdict: did any source moment land in this target, and did its read-back
//! pass? The summary card is green only when every included target is `Ok`.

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
    NothingLanded(NothingLandedReason),
    Ok,
}

/// Precedence: ReadBackFailed > NothingLanded > Ok. A moment has landed when
/// it is Matched, displaced by a later moment, or placed on a slider body. An empty `moments`
/// (the source has no moments, or Copy hitsounds is off) is `Ok`: there was nothing to copy.
pub fn target_verdict(moments: &[MomentReport], verification: Option<&FileVerificationReport>) -> TargetVerdict {
    if verification.is_some_and(|v| !v.passed) {
        return TargetVerdict::ReadBackFailed;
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
                (path.clone(), target_verdict(moments, verification))
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/verdict.rs"]
mod tests;
