//! P3-01 S1: Copy reports one outcome per source moment (`TargetPlan::moments`), without changing
//! which moments match.

mod common;

use common::{map, plan};
use dawsu_foundation::SongTime;
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyMode, CopyOptions, MomentOutcome, TargetPlan};

/// Each source moment's time and outcome.
fn outcomes(plan: &TargetPlan) -> Vec<(f64, MomentOutcome)> {
    plan.moments.iter().map(|m| (m.source_time.ms(), m.outcome.clone())).collect()
}

fn t(ms: f64) -> SongTime {
    SongTime::from_ms(ms)
}

const CLAP: &str = "256,192,1000,1,8,0:0:0:0:";

#[test]
fn a_copy_says_for_every_hit_of_the_source_where_it_went() {
    let result = plan(&map(CLAP), &map("100,100,1000,1,0,0:0:0:0:"), &CopyOptions::default());
    let target_place = result.expected_hitsounds.moments()[0].place();
    assert_eq!(outcomes(&result), [(1000.0, MomentOutcome::Matched { target_time: t(1000.0), target_place, distance_ms: 0.0 })], "an exact match");
    assert_eq!(result.matched, 1, "an exact match");

    let options = CopyOptions { leniency: 5.0, ..CopyOptions::default() };
    let result = plan(&map(CLAP), &map("100,100,1006,1,0,0:0:0:0:"), &options);
    assert_eq!(outcomes(&result), [(1000.0, MomentOutcome::OutsideTolerance { nearest_target: t(1006.0), distance_ms: 6.0 })], "6 ms off at a tolerance of 5");
    assert_eq!((result.matched, result.dropped.len()), (0, 1), "6 ms off at a tolerance of 5");

    let result = plan(&map(CLAP), &map(""), &CopyOptions::default());
    assert_eq!(outcomes(&result), [(1000.0, MomentOutcome::NoTarget)], "an empty target");
    assert_eq!(result.dropped.len(), 1, "an empty target");

    let source = map("256,192,998,1,8,0:0:0:0:\r\n256,192,1002,1,2,0:0:0:0:");
    let options = CopyOptions { collision_policy: CopyCollisionPolicy::LaterWins, ..CopyOptions::default() };
    let result = plan(&source, &map("100,100,1000,1,0,0:0:0:0:"), &options);
    let target_place = result.expected_hitsounds.moments()[0].place();
    assert_eq!(
        outcomes(&result),
        [
            (998.0, MomentOutcome::DisplacedByLaterMoment { target_time: t(1000.0), target_place }),
            (1002.0, MomentOutcome::Matched { target_time: t(1000.0), target_place, distance_ms: 2.0 }),
        ],
        "later one wins"
    );
    assert_eq!((result.matched, result.collisions.len()), (2, 1), "the existing counts are unchanged");

    let source = map("256,192,1500,1,0,0:0:0:30:\r\n256,192,1500,1,8,0:0:0:80:");
    let target = map("100,100,1000,2,0,L|300:100,1,200");
    let options = CopyOptions { mode: CopyMode::OverwriteOnlyDefined, copy_sample_sets: true, copy_to_slider_ticks: true, ..CopyOptions::default() };
    let result = plan(&source, &target, &options);
    let placement = result.slider_placements[0].time;
    assert_eq!(placement, t(1500.0), "two hits on a slider tick");
    let rescued = (1500.0, MomentOutcome::OnSliderBody { target_time: placement });
    assert_eq!(outcomes(&result), [rescued.clone(), rescued], "two hits on a slider tick");
    assert!(result.dropped.is_empty(), "two hits on a slider tick");

    let source = map("256,192,500,1,8,0:0:0:0:\r\n256,192,1000,1,2,0:0:0:0:\r\n256,192,3000,1,4,0:0:0:0:");
    let result = plan(&source, &map("100,100,1000,1,0,0:0:0:0:\r\n100,100,2990,1,0,0:0:0:0:"), &CopyOptions::default());
    assert_eq!(result.moments.len(), 3, "one report per hit, in the order of the source");
    let times: Vec<f64> = result.moments.iter().map(|m| m.source_time.ms()).collect();
    assert_eq!(times, [500.0, 1000.0, 3000.0], "one report per hit, in the order of the source");
    assert!(
        matches!(result.moments[0].outcome, MomentOutcome::OutsideTolerance { distance_ms, .. } if distance_ms == 500.0),
        "one report per hit, in the order of the source"
    );
    assert!(matches!(result.moments[1].outcome, MomentOutcome::Matched { .. }), "one report per hit, in the order of the source");
    assert!(
        matches!(result.moments[2].outcome, MomentOutcome::OutsideTolerance { distance_ms, .. } if distance_ms == 10.0),
        "one report per hit, in the order of the source"
    );
    assert_eq!((result.matched, result.dropped.len()), (1, 2), "one report per hit, in the order of the source");
}
