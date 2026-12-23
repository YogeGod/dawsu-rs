//! Export the rest (owner, 2026-12-22): a hit that does not fit a target is left out, the target
//! keeps what it plays there now, and every other hit is still copied.

use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyMode, CopyOptions, CopyOutcome, MomentOutcome, TargetOutcome, TargetPlan, copy_hitsounds};
use dawsu_hitsounding::{Compiled, Decompiled, Hitsounds, Place, Placement, ProblemKind, compile, decompile, verify_compiled_osu};
use dawsu_osu_format::OsuFile;

/// A timing line with custom index 2, so a skin sound needs a green line of its own on every
/// circle. The one at 3000 has no room for it: the mapper's own line sits where osu! reads it.
const CROWDED: &str = "0,500,4,2,2,70,1,0\r\n3005,-100,4,2,2,70,0,0";
const SKIN: &str = "0,500,4,2,0,70,1,0";

fn map(timing: &str, objects: &[&str]) -> OsuFile {
    let objects = objects.join("\r\n");
    OsuFile::read(format!("osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[Events]\r\n\r\n[TimingPoints]\r\n{timing}\r\n\r\n[HitObjects]\r\n{objects}\r\n").into_bytes()).file
}

fn dec(file: &OsuFile) -> Hitsounds {
    dec_in(file, &[])
}

fn dec_in(file: &OsuFile, folder: &[String]) -> Hitsounds {
    match decompile(file, folder, &|| false, &mut |_, _| {}) {
        Decompiled::Done(hits) => hits,
        other => panic!("{other:?}"),
    }
}

fn leaving_out() -> CopyOptions {
    CopyOptions { leave_out: true, ..CopyOptions::default() }
}

fn plan(source: &OsuFile, target: &OsuFile, options: &CopyOptions) -> TargetPlan {
    plan_in(source, target, &[], options)
}

fn plan_in(source: &OsuFile, target: &OsuFile, folder: &[String], options: &CopyOptions) -> TargetPlan {
    match copy_hitsounds(&dec_in(source, folder), source, std::slice::from_ref(target), folder, options, &|| false, &mut |_, _| {}) {
        CopyOutcome::Targets(mut outcomes) => match outcomes.remove(0) {
            TargetOutcome::Planned(plan) => *plan,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn line(file: &OsuFile, start: &str) -> Vec<u8> {
    file.lines().map(|line| line.content().to_vec()).find(|line| line.starts_with(start.as_bytes())).unwrap_or_else(|| panic!("no line {start}"))
}

/// The times of the left-out objects, after the checks that hold for every plan: what the plan says
/// the target plays is what a compile of it writes, and what its bytes read back as.
fn left_out(plan: &TargetPlan, target: &OsuFile) -> Vec<f64> {
    assert!(plan.problems.is_empty(), "{:?}", plan.problems);
    let Compiled::Done { file, problems } = compile(target, &plan.expected_hitsounds, Placement::GreenLines, &|| false, &mut |_, _| {}) else {
        panic!("cancelled")
    };
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(String::from_utf8(file.to_bytes()), String::from_utf8(plan.file.to_bytes()));
    verify_compiled_osu(&plan.file.to_bytes(), &plan.expected_hitsounds, &[]).unwrap();
    plan.left_out.iter().map(|problem| problem.time.ms()).collect()
}

/// Per source hit: whether it does not fit.
fn does_not_fit(plan: &TargetPlan) -> Vec<bool> {
    plan.moments.iter().map(|moment| matches!(moment.outcome, MomentOutcome::DoesNotFit { .. })).collect()
}

#[test]
fn a_circle_without_room_keeps_its_line_and_the_others_are_written() {
    let source = map(SKIN, &["256,192,1000,1,8,0:0:0:0:", "256,192,3000,1,8,0:0:0:0:", "256,192,4000,1,8,0:0:0:0:"]);
    let target = map(CROWDED, &["100,100,1000,1,0,0:0:0:0:", "100,100,3000,1,2,0:0:0:0:", "100,100,4000,1,0,0:0:0:0:"]);

    let refused = plan(&source, &target, &CopyOptions::default());
    assert_eq!(refused.problems.len(), 1, "without the option the hit stays a problem: {:?}", refused.problems);
    assert!(refused.left_out.is_empty());

    let plan = plan(&source, &target, &leaving_out());
    assert_eq!(left_out(&plan, &target), [3000.0]);
    assert_eq!(line(&plan.file, "100,100,3000,"), line(&target, "100,100,3000,"));
    let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
    let whistle = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(2) };
    let plays: Vec<_> = dec(&plan.file).moments().iter().map(|m| (m.has_hit(&clap), m.has_hit(&whistle))).collect();
    assert_eq!(plays, [(true, false), (false, true), (true, false)]);
    assert_eq!(does_not_fit(&plan), [false, true, false]);
    let MomentOutcome::DoesNotFit { target_time, target_place, reason } = &plan.moments[1].outcome else { panic!() };
    assert_eq!((target_time.ms(), reason), (3000.0, &ProblemKind::LookupWindowTaken));
    assert_eq!(*target_place, plan.expected_hitsounds.moments()[1].place());
    assert_eq!(plan.changed, 2, "only the written hits count as changed");
}

#[test]
fn every_source_hit_of_a_left_out_object_is_marked() {
    let source = map(SKIN, &["256,192,2999,1,8,0:0:0:0:", "256,192,3001,1,8,0:0:0:0:", "256,192,4000,1,8,0:0:0:0:"]);
    let target = map(CROWDED, &["100,100,3000,1,0,0:0:0:0:", "100,100,4000,1,0,0:0:0:0:"]);
    let plan = plan(&source, &target, &leaving_out());
    assert_eq!(left_out(&plan, &target), [3000.0], "one object");
    assert_eq!(does_not_fit(&plan), [true, true, false], "two hits");
}

#[test]
fn of_two_objects_at_one_time_only_the_one_without_room_is_left_out() {
    // The second circle asks for index 5 on its own line, which needs no green line.
    let source = map(SKIN, &["256,192,3000,1,8,0:0:0:0:", "256,192,3000,1,8,0:0:5:0:"]);
    let target = map(CROWDED, &["100,100,3000,1,0,0:0:0:0:", "200,100,3000,1,0,0:0:0:0:"]);
    let plan = plan(&source, &target, &leaving_out());
    assert_eq!(left_out(&plan, &target), [3000.0]);
    assert_eq!(does_not_fit(&plan), [true, false]);
    assert_eq!(line(&plan.file, "100,100,3000,"), line(&target, "100,100,3000,"));
    assert_eq!(line(&plan.file, "200,100,3000,"), b"200,100,3000,1,8,2:0:5:0:");
}

#[test]
fn a_target_where_nothing_fits_stays_as_it_is() {
    let source = map(SKIN, &["256,192,3000,1,8,0:0:0:0:"]);
    let target = map(CROWDED, &["100,100,3000,1,0,0:0:0:0:"]);
    let plan = plan(&source, &target, &leaving_out());
    assert_eq!(left_out(&plan, &target), [3000.0]);
    assert_eq!(does_not_fit(&plan), [true]);
    assert_eq!((plan.changed, plan.matched), (0, 1));
    assert_eq!(plan.file.to_bytes(), target.original_bytes());
}

#[test]
fn an_object_without_a_source_hit_is_left_out_too() {
    // Under Overwrite everything the circle at 3000 gets the source's plain hitnormal.
    let source = map(SKIN, &["256,192,1000,1,8,0:0:0:0:"]);
    let target = map(CROWDED, &["100,100,1000,1,0,0:0:0:0:", "100,100,3000,1,2,0:0:0:0:"]);
    let plan = plan(&source, &target, &leaving_out());
    assert_eq!(left_out(&plan, &target), [3000.0]);
    assert_eq!(does_not_fit(&plan), [false], "no source hit was meant for it");
    assert_eq!(line(&plan.file, "100,100,3000,"), line(&target, "100,100,3000,"));
}

#[test]
fn a_hit_that_needs_a_mix_is_not_left_out() {
    // Two volumes at one time: a sample mix can write them.
    let source = map(SKIN, &["256,192,1000,1,8,0:0:0:40:", "300,192,1000,1,8,0:0:0:80:", "256,192,3000,1,8,0:0:0:0:"]);
    let target = map(CROWDED, &["100,100,1000,1,0,0:0:0:0:", "100,100,3000,1,0,0:0:0:0:"]);
    let plan = plan(&source, &target, &leaving_out());
    let [mix] = plan.problems.as_slice() else { panic!("{:?}", plan.problems) };
    assert!(matches!((&mix.kind, mix.place), (ProblemKind::NeedsSampleMix(layers), Place::Circle(_)) if !layers.is_empty()), "{mix:?}");
    assert_eq!(plan.left_out.iter().map(|p| p.time.ms()).collect::<Vec<_>>(), [3000.0]);
}

/// Export leaves a hit out later when its mix has no room: the target then keeps what it plays
/// there, and the rest is written as if the hit was never asked for.
#[test]
fn a_mix_that_does_not_fit_is_left_out_afterwards() {
    let source = map(SKIN, &["256,192,1000,1,8,0:0:0:40:", "300,192,1000,1,8,0:0:0:80:", "256,192,4000,1,8,0:0:0:0:"]);
    let target = map(CROWDED, &["100,100,1000,1,2,0:0:0:0:", "100,100,4000,1,0,0:0:0:0:"]);
    let options = leaving_out();
    let mut plan = plan(&source, &target, &options);
    let mixes = plan.problems.clone();
    assert_eq!(mixes.len(), 1);
    assert!(plan.leave_out(&source, &target, &[], &options, &mixes, &|| false));
    assert_eq!(left_out(&plan, &target), [1000.0]);
    assert_eq!(does_not_fit(&plan), [true, true, false]);
    assert_eq!(line(&plan.file, "100,100,1000,"), line(&target, "100,100,1000,"));
    assert_eq!(plan.changed, 1);
}

#[test]
fn a_report_has_the_sounds_of_its_hit() {
    let source = map(SKIN, &["256,192,1000,1,8,0:0:0:0:"]);
    let plan = plan(&source, &source, &leaving_out());
    let sounds: Vec<_> = dec(&source).moments()[0].hits().cloned().collect();
    assert_eq!(sounds.len(), 2);
    assert_eq!(plan.moments[0].lanes, sounds);
}

/// A slider with a slide file at the target's number 2, in a source that plays at number 1: one
/// green line cannot hold the start's number and the slide's. The slide gets a line of its own.
#[test]
fn a_slider_with_its_own_slide_sound_takes_the_hit_on_its_start() {
    let folder = SLIDE.map(String::from).to_vec();
    let source = map("0,500,4,2,1,70,1,0", &["256,192,1000,1,8,0:0:0:0:"]);
    let target = map("0,500,4,2,2,40,1,0", &["100,100,1000,2,0,L|300:100,1,200"]);
    let refused = plan_in(&source, &target, &folder, &CopyOptions::default());
    assert!(refused.problems.iter().any(|problem| problem.kind == ProblemKind::BodyVolumeNeedsHead), "{:?}", refused.problems);

    let plan = plan_in(&source, &target, &folder, &leaving_out());
    assert!(plan.problems.is_empty() && plan.left_out.is_empty(), "{:?} {:?}", plan.problems, plan.left_out);
    verify_compiled_osu(&plan.file.to_bytes(), &plan.expected_hitsounds, &folder).unwrap();
    let (before, after) = (dec_in(&target, &folder), dec_in(&plan.file, &folder));
    let start = &after.moments()[0];
    let sounds: Vec<_> = start.hits().cloned().collect();
    let soft = |role| SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(role), index: CustomIndex::new(1) };
    assert_eq!((sounds, start.volume()), (vec![soft(Hitsound::Normal), soft(Hitsound::Clap)], 70));
    let (was, body) = (&before.bodies()[0], &after.bodies()[0]);
    assert_eq!((body.slide(), body.tick(), body.volume()), (was.slide(), was.tick(), 70), "the slide keeps its own sounds, at the hit's volume");
}

const SLIDE: [&str; 4] = ["soft-hitclap.wav", "soft-sliderslide.wav", "soft-sliderslide2.wav", "soft-slidertick2.wav"];

/// The slide's own line sits just after the start. Kiai goes on, and the reverse arrow, the end and
/// the object right after the slider play what they played.
#[test]
fn the_slide_s_own_line_changes_nothing_else() {
    let folder = SLIDE.map(String::from).to_vec();
    let source = map("0,500,4,2,1,70,1,0", &["256,192,1000,1,8,0:0:0:0:"]);
    let target = map("0,500,4,2,2,40,1,1", &["100,100,1000,2,0,L|300:100,2,70", "200,100,1510,1,0,0:0:0:0:"]);
    let options = CopyOptions { mode: CopyMode::OverwriteOnlyDefined, ..leaving_out() };
    let plan = plan_in(&source, &target, &folder, &options);
    assert!(plan.problems.is_empty() && plan.left_out.is_empty(), "{:?} {:?}", plan.problems, plan.left_out);
    verify_compiled_osu(&plan.file.to_bytes(), &plan.expected_hitsounds, &folder).unwrap();
    let plays =
        |file: &OsuFile| dec_in(file, &folder).moments().iter().map(|m| (m.time().ms(), m.hits().cloned().collect::<Vec<_>>(), m.volume())).collect::<Vec<_>>();
    let (before, after) = (plays(&target), plays(&plan.file));
    assert_eq!(before.iter().map(|(time, ..)| *time).collect::<Vec<_>>(), [1000.0, 1250.0, 1500.0, 1510.0]);
    assert_ne!(before[0], after[0]);
    assert_eq!(before[1..], after[1..]);
    let lines = plan.file.timing_points();
    assert!(lines.len() > 2 && lines.iter().all(|line| line.effects() == Some(1)), "{lines:?}");
}

/// A circle that would read the slide's line needs the old volume, so the hit is left out. A few ms
/// later there is room to go back to it first.
#[test]
fn a_slide_s_own_line_never_reaches_the_next_object() {
    let folder = SLIDE.map(String::from).to_vec();
    let source = map("0,500,4,2,1,70,1,0", &["256,192,1000,1,8,0:0:0:0:"]);
    let options = CopyOptions { mode: CopyMode::OverwriteOnlyDefined, ..leaving_out() };
    for (time, left_out) in [(1001, vec![1000.0]), (1006, vec![])] {
        let circle = format!("200,100,{time},1,0,0:0:0:0:");
        let target = map("0,500,4,2,2,40,1,0", &["100,100,1000,2,0,L|300:100,1,70", &circle]);
        let plan = plan_in(&source, &target, &folder, &options);
        assert!(plan.problems.is_empty(), "{:?}", plan.problems);
        assert_eq!(plan.left_out.iter().map(|problem| problem.time.ms()).collect::<Vec<_>>(), left_out);
        verify_compiled_osu(&plan.file.to_bytes(), &plan.expected_hitsounds, &folder).unwrap();
        assert_eq!(plan.file.to_bytes() == target.original_bytes(), !left_out.is_empty());
        let circle = |file: &OsuFile| {
            dec_in(file, &folder).moments().iter().filter(|m| m.time().ms() == time as f64).map(|m| (m.volume(), m.hits().count())).collect::<Vec<_>>()
        };
        assert_eq!(circle(&plan.file), circle(&target));
    }
}

/// The start's own green line has no room, but the slider's whistle needs none.
#[test]
fn a_slider_start_without_room_still_gives_the_slider_its_whistle() {
    let source = map(SKIN, &["100,100,3000,2,2,L|300:100,1,200,8|0,0:0|0:0,0:0:0:0:"]);
    let target = map(&CROWDED.replace(",70,", ",40,"), &["100,100,3000,2,0,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:"]);
    let plan = plan(&source, &target, &leaving_out());
    assert_eq!(left_out(&plan, &target), [3000.0]);
    let (before, after) = (dec(&target), dec(&plan.file));
    assert_eq!(after.moments()[0].hits().collect::<Vec<_>>(), before.moments()[0].hits().collect::<Vec<_>>());
    let (was, body) = (&before.bodies()[0], &after.bodies()[0]);
    assert_eq!((was.whistle(), body.whistle(), body.volume()), (false, true, was.volume()));
}

/// Later one wins: the hit that was replaced on an object without room does not count as copied.
#[test]
fn a_replaced_hit_of_a_left_out_object_is_marked_too() {
    let source = map(SKIN, &["256,192,2998,1,8,0:0:0:0:", "256,192,3002,1,8,0:0:0:0:", "256,192,3998,1,2,0:0:0:0:", "256,192,4000,1,8,0:0:0:0:"]);
    let target = map(CROWDED, &["100,100,3000,1,0,0:0:0:0:", "100,100,4000,1,0,0:0:0:0:"]);
    let options = CopyOptions { collision_policy: CopyCollisionPolicy::LaterWins, ..leaving_out() };
    let plan = plan(&source, &target, &options);
    assert_eq!(left_out(&plan, &target), [3000.0]);
    assert_eq!(does_not_fit(&plan), [true, true, false, false]);
    assert!(matches!(plan.moments[2].outcome, MomentOutcome::DisplacedByLaterMoment { .. }));
}
