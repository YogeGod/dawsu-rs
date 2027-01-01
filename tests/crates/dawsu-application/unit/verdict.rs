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
fn the_result_of_a_copy_says_whether_and_why_nothing_landed() {
    use NothingLandedReason::{AllOutsideTolerance, NothingFits, TargetEmpty};
    use TargetVerdict::{NothingLanded, Ok, ReadBackFailed};
    let on_slider = |ms: i32| at(ms, MomentOutcome::OnSliderBody { target_time: SongTime::from_ms(f64::from(ms)) });
    let displaced = at(0, MomentOutcome::DisplacedByLaterMoment { target_time: SongTime::from_ms(0.0), target_place: Place::NoObject });
    for (what, moments, read_back, want) in [
        ("the written file is wrong, nothing near", vec![outside(0, 9.0)], Some(false), ReadBackFailed),
        ("the written file is wrong, a hit landed", vec![matched(0)], Some(false), ReadBackFailed),
        ("an empty target", vec![at(0, MomentOutcome::NoTarget), at(500, MomentOutcome::NoTarget)], Some(true), NothingLanded(TargetEmpty)),
        (
            "the nearest miss",
            vec![outside(0, 30.0), outside(500, 12.0), outside(1000, 250.0)],
            Some(true),
            NothingLanded(AllOutsideTolerance { nearest_ms: 12.0 }),
        ),
        ("a hit that does not fit is not an empty target", vec![does_not_fit(0), outside(500, 12.0)], Some(true), NothingLanded(NothingFits)),
        ("one does not fit, one landed", vec![does_not_fit(0), matched(500)], None, Ok),
        ("one landed", vec![matched(0)], Some(true), Ok),
        ("a later hit took its place", vec![displaced], None, Ok),
        ("all on slider bodies", vec![on_slider(0), on_slider(250)], Some(true), Ok),
        ("one landed between two misses", vec![outside(0, 40.0), matched(500), outside(1000, 7.0)], Some(true), Ok),
        ("nothing to copy", vec![], Some(true), Ok),
        ("nothing to copy, not read back", vec![], None, Ok),
    ] {
        assert_eq!(target_verdict(&moments, read_back.map(report).as_ref()), want, "{what}");
    }
}
