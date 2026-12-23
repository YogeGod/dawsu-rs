//! P3-01 S1: Copy reports one outcome per source moment (`TargetPlan::moments`), without changing
//! which moments match.

use dawsu_foundation::SongTime;
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyMode, CopyOptions, CopyOutcome, MomentOutcome, TargetOutcome, TargetPlan, copy_hitsounds};
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
use dawsu_osu_format::OsuFile;

fn map(objects: &str) -> OsuFile {
    OsuFile::read(format!("osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[Events]\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n\r\n[HitObjects]\r\n{objects}\r\n").into_bytes()).file
}

fn plan(source: &OsuFile, target: &OsuFile, options: &CopyOptions) -> TargetPlan {
    let Decompiled::Done(hits) = decompile(source, &[], &|| false, &mut |_, _| {}) else { panic!("source") };
    let hits: Hitsounds = hits;
    let CopyOutcome::Targets(mut outcomes) = copy_hitsounds(&hits, source, std::slice::from_ref(target), &[], options, &|| false, &mut |_, _| {}) else {
        panic!("copy refused")
    };
    match outcomes.remove(0) {
        TargetOutcome::Planned(plan) => *plan,
        other => panic!("{other:?}"),
    }
}

/// Each source moment's time and outcome.
fn outcomes(plan: &TargetPlan) -> Vec<(f64, MomentOutcome)> {
    plan.moments.iter().map(|m| (m.source_time.ms(), m.outcome.clone())).collect()
}

fn t(ms: f64) -> SongTime {
    SongTime::from_ms(ms)
}

const CLAP: &str = "256,192,1000,1,8,0:0:0:0:";

#[test]
fn an_exact_match_is_matched_at_distance_zero() {
    let result = plan(&map(CLAP), &map("100,100,1000,1,0,0:0:0:0:"), &CopyOptions::default());
    let target_place = result.expected_hitsounds.moments()[0].place();
    assert_eq!(outcomes(&result), [(1000.0, MomentOutcome::Matched { target_time: t(1000.0), target_place, distance_ms: 0.0 })]);
    assert_eq!(result.matched, 1);
}

#[test]
fn six_ms_off_at_tolerance_five_is_outside_tolerance_by_six() {
    let options = CopyOptions { leniency: 5.0, ..CopyOptions::default() };
    let result = plan(&map(CLAP), &map("100,100,1006,1,0,0:0:0:0:"), &options);
    assert_eq!(outcomes(&result), [(1000.0, MomentOutcome::OutsideTolerance { nearest_target: t(1006.0), distance_ms: 6.0 })]);
    assert_eq!((result.matched, result.dropped.len()), (0, 1));
}

#[test]
fn an_empty_target_gives_no_target() {
    let result = plan(&map(CLAP), &map(""), &CopyOptions::default());
    assert_eq!(outcomes(&result), [(1000.0, MomentOutcome::NoTarget)]);
    assert_eq!(result.dropped.len(), 1);
}

#[test]
fn under_later_wins_the_earlier_moment_is_displaced() {
    let source = map("256,192,998,1,8,0:0:0:0:\r\n256,192,1002,1,2,0:0:0:0:");
    let options = CopyOptions { collision_policy: CopyCollisionPolicy::LaterWins, ..CopyOptions::default() };
    let result = plan(&source, &map("100,100,1000,1,0,0:0:0:0:"), &options);
    let target_place = result.expected_hitsounds.moments()[0].place();
    assert_eq!(
        outcomes(&result),
        [
            (998.0, MomentOutcome::DisplacedByLaterMoment { target_time: t(1000.0), target_place }),
            (1002.0, MomentOutcome::Matched { target_time: t(1000.0), target_place, distance_ms: 2.0 }),
        ]
    );
    assert_eq!((result.matched, result.collisions.len()), (2, 1), "the existing counts are unchanged");
}

#[test]
fn a_moment_rescued_onto_a_slider_tick_is_on_the_slider_body_at_its_placement_time() {
    let source = map("256,192,1500,1,0,0:0:0:30:\r\n256,192,1500,1,8,0:0:0:80:");
    let target = map("100,100,1000,2,0,L|300:100,1,200");
    let options = CopyOptions { mode: CopyMode::OverwriteOnlyDefined, copy_sample_sets: true, copy_to_slider_ticks: true, ..CopyOptions::default() };
    let result = plan(&source, &target, &options);
    let placement = result.slider_placements[0].time;
    assert_eq!(placement, t(1500.0));
    let rescued = (1500.0, MomentOutcome::OnSliderBody { target_time: placement });
    assert_eq!(outcomes(&result), [rescued.clone(), rescued]);
    assert!(result.dropped.is_empty());
}

#[test]
fn every_source_moment_gets_one_report_in_source_order() {
    let source = map("256,192,500,1,8,0:0:0:0:\r\n256,192,1000,1,2,0:0:0:0:\r\n256,192,3000,1,4,0:0:0:0:");
    let result = plan(&source, &map("100,100,1000,1,0,0:0:0:0:\r\n100,100,2990,1,0,0:0:0:0:"), &CopyOptions::default());
    assert_eq!(result.moments.len(), 3);
    let times: Vec<f64> = result.moments.iter().map(|m| m.source_time.ms()).collect();
    assert_eq!(times, [500.0, 1000.0, 3000.0]);
    assert!(matches!(result.moments[0].outcome, MomentOutcome::OutsideTolerance { distance_ms, .. } if distance_ms == 500.0));
    assert!(matches!(result.moments[1].outcome, MomentOutcome::Matched { .. }));
    assert!(matches!(result.moments[2].outcome, MomentOutcome::OutsideTolerance { distance_ms, .. } if distance_ms == 10.0));
    assert_eq!((result.matched, result.dropped.len()), (1, 2));
}

#[test]
fn with_hitsounds_off_there_are_no_reports() {
    let options = CopyOptions { copy_hitsounds: false, ..CopyOptions::default() };
    let result = plan(&map(CLAP), &map("100,100,1000,1,0,0:0:0:0:"), &options);
    assert!(result.moments.is_empty());
}
