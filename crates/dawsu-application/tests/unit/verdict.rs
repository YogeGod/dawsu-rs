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
    assert_eq!(target_verdict(&[outside(0, 9.0)], Some(&failed)), TargetVerdict::ReadBackFailed);
    assert_eq!(target_verdict(&[matched(0)], Some(&failed)), TargetVerdict::ReadBackFailed);
}

#[test]
fn an_empty_target_lands_nothing_even_when_read_back_passes() {
    let moments = [at(0, MomentOutcome::NoTarget), at(500, MomentOutcome::NoTarget)];
    assert_eq!(target_verdict(&moments, Some(&report(true))), TargetVerdict::NothingLanded(NothingLandedReason::TargetEmpty));
}

#[test]
fn all_outside_tolerance_reports_the_nearest_miss() {
    let moments = [outside(0, 30.0), outside(500, 12.0), outside(1000, 250.0)];
    assert_eq!(target_verdict(&moments, Some(&report(true))), TargetVerdict::NothingLanded(NothingLandedReason::AllOutsideTolerance { nearest_ms: 12.0 }));
}

#[test]
fn a_target_where_nothing_fits_is_not_called_empty() {
    let moments = [does_not_fit(0), outside(500, 12.0)];
    assert_eq!(target_verdict(&moments, Some(&report(true))), TargetVerdict::NothingLanded(NothingLandedReason::NothingFits));
    assert_eq!(target_verdict(&[does_not_fit(0), matched(500)], None), TargetVerdict::Ok);
}

#[test]
fn landed_moments_give_ok() {
    assert_eq!(target_verdict(&[matched(0)], Some(&report(true))), TargetVerdict::Ok);
    let displaced = at(0, MomentOutcome::DisplacedByLaterMoment { target_time: SongTime::from_ms(0.0), target_place: Place::NoObject });
    assert_eq!(target_verdict(&[displaced], None), TargetVerdict::Ok);
}

#[test]
fn all_moments_on_slider_bodies_give_ok() {
    let moments = [
        at(0, MomentOutcome::OnSliderBody { target_time: SongTime::from_ms(0.0) }),
        at(250, MomentOutcome::OnSliderBody { target_time: SongTime::from_ms(250.0) }),
    ];
    assert_eq!(target_verdict(&moments, Some(&report(true))), TargetVerdict::Ok);
}

#[test]
fn a_mix_of_landed_and_outside_tolerance_gives_ok() {
    let moments = [outside(0, 40.0), matched(500), outside(1000, 7.0)];
    assert_eq!(target_verdict(&moments, Some(&report(true))), TargetVerdict::Ok);
}

#[test]
fn no_moments_means_nothing_to_copy_and_is_ok() {
    assert_eq!(target_verdict(&[], Some(&report(true))), TargetVerdict::Ok);
    assert_eq!(target_verdict(&[], None), TargetVerdict::Ok);
}
