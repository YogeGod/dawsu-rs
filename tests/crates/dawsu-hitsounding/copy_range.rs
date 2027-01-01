//! Export of one section: `CopyOptions::range` changes only what sounds from its first time up to, not
//! including, its second. Everything else plays as before.

mod common;

use common::{dec, map, map_with, plan, read};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_hitsounding::copy::own_changes::{OwnChanges, Parts};
use dawsu_hitsounding::copy::{
    CopyCollisionPolicy, CopyMode, CopyOptions, CopyOutcome, FallbackSound, MomentOutcome, SliderEndMuteOptions, TargetOutcome, TargetPlan, copy_hitsounds,
};
use dawsu_hitsounding::verify_compiled_osu;
use dawsu_osu_format::OsuFile;

fn section(from: f64, to: f64) -> CopyOptions {
    CopyOptions { range: Some((from, to)), leave_out: true, ..CopyOptions::default() }
}

fn defined(from: f64, to: f64) -> CopyOptions {
    CopyOptions { mode: CopyMode::OverwriteOnlyDefined, ..section(from, to) }
}

fn circles(times: &[f64], sound: u32) -> String {
    times.iter().map(|ms| format!("100,100,{ms},1,{sound},0:0:0:0:")).collect::<Vec<_>>().join("\r\n")
}

/// The start of each line that differs, up to the time of the object.
fn changed_lines(before: &OsuFile, after: &OsuFile) -> Vec<String> {
    let [before, after] = [before, after].map(|file| String::from_utf8(file.to_bytes()).unwrap());
    let old: Vec<&str> = before.lines().collect();
    after.lines().filter(|line| !old.contains(line)).map(|line| line.split(',').nth(2).unwrap_or(line).to_owned()).collect()
}

/// Everything that sounds: hits, slider ticks, and the slide of each slider.
fn plays(file: &OsuFile) -> Vec<(f64, String)> {
    let hits = dec(file);
    let mut all: Vec<_> = hits.moments().iter().map(|m| (m.time().ms(), format!("{:?} {}", m.hits().collect::<Vec<_>>(), m.volume()))).collect();
    for body in hits.bodies() {
        all.push((body.start().ms(), format!("slide {:?}", body.state())));
        all.extend(body.tick_events().map(|(time, lane, volume)| (time.ms(), format!("tick {lane:?} {volume}"))));
    }
    all
}

/// Plans, reads the file back, and checks that everything outside the section plays as before.
fn checked(source: &OsuFile, target: &OsuFile, options: &CopyOptions) -> TargetPlan {
    let plan = plan(source, target, options);
    verify_compiled_osu(&plan.file.to_bytes(), &plan.expected_hitsounds, &[]).unwrap();
    let (from, to) = options.range.unwrap();
    let outside = |file: &OsuFile| plays(file).into_iter().filter(|(time, _)| *time < from || *time >= to).collect::<Vec<_>>();
    assert_eq!(outside(&plan.file), outside(target));
    plan
}

fn volume_at(file: &OsuFile, ms: f64) -> i32 {
    dec(file).moments().iter().find(|m| m.time().ms() == ms).unwrap().volume()
}

fn has_clap(file: &OsuFile, ms: f64) -> bool {
    let clap = |lane: &SampleIdentity| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. });
    dec(file).moments().iter().filter(|m| m.time().ms() == ms).any(|m| m.hits().any(clap))
}

fn outcome(source: &OsuFile, target: &OsuFile, options: &CopyOptions) -> CopyOutcome {
    copy_hitsounds(&dec(source), source, std::slice::from_ref(target), &[], options, &|| false, &mut |_, _| {})
}

#[test]
fn a_section_changes_only_the_hits_from_its_first_time_up_to_its_last() {
    let source = map("100,100,1000,6,0,L|660:100,2,560,8|2|4,0:0|0:0|0:0,0:0:0:0:\r\n100,100,6000,1,8,0:0:0:30:");
    let target = map("100,100,1000,6,2,L|660:100,2,560\r\n100,100,6000,1,0,0:0:0:0:\r\n100,100,7000,1,2,0:0:0:0:");
    let whole = plan(&source, &target, &CopyOptions { leave_out: true, ..CopyOptions::default() });
    let all = plan(&source, &target, &section(0.0, 100_000.0));
    assert_eq!(all.file.to_bytes(), whole.file.to_bytes(), "a section of the whole song is the whole song");
    assert_eq!((all.moments, all.changed, all.matched), (whole.moments, whole.changed, whole.matched), "a section of the whole song is the whole song");

    let times = [999.5, 1000.0, 1500.0, 1999.5, 2000.0];
    let (source, target) = (map(&circles(&times, 8)), map(&circles(&times, 2)));
    for mode in [CopyMode::OverwriteEverything, CopyMode::OverwriteOnlyDefined] {
        let plan = checked(&source, &target, &CopyOptions { mode, ..section(1000.0, 2000.0) });
        assert_eq!(changed_lines(&target, &plan.file), ["1000", "1500", "1999.5"], "the first time is in, the last is out");
        assert_eq!((plan.moments.len(), plan.matched, plan.changed, plan.dropped.len()), (3, 3, 3, 0), "hits outside are not counted");
    }

    // Without the section, 999 is nearer to 1000 than 1004 and 2001 nearer to 1999 than 1995.
    let source = map(&circles(&[1000.0, 1995.0, 2001.0], 8));
    let target = map(&circles(&[999.0, 1004.0, 1999.0, 2003.0], 2));
    let plan = checked(&source, &target, &section(1000.0, 2000.0));
    assert_eq!([999.0, 1004.0, 1999.0, 2003.0].map(|ms| has_clap(&plan.file, ms)), [false, true, true, false], "a nearer hit outside takes no part");
    let later = CopyOptions { collision_policy: CopyCollisionPolicy::LaterWins, ..section(1000.0, 2000.0) };
    let plan = checked(&source, &target, &later);
    assert!(plan.collisions.is_empty() && has_clap(&plan.file, 1999.0), "a nearer hit outside takes no part");

    let (source, target) = (map(&circles(&[1000.0], 8)), map(&circles(&[999.0], 0)));
    let plan = checked(&source, &target, &section(1000.0, 2000.0));
    assert_eq!(plan.file.to_bytes(), target.to_bytes(), "the only object is outside");
    assert_eq!((plan.moments.len(), plan.dropped.len(), plan.changed), (1, 1, 0), "the only object is outside");
    assert_eq!(plan.moments[0].outcome, MomentOutcome::NoTarget, "the only object is outside");

    // Times in a file before version 5 play 24 ms later. Hits still match by the times in the files.
    let timing = "0,500,4,2,1,60,1,0";
    let source = map(&circles(&[1000.0, 1010.0], 8));
    let target = map_with("osu file format v3", "Normal", timing, &circles(&[1000.0, 1010.0], 0));
    let plan = checked(&source, &target, &section(1000.0, 1030.0));
    assert_eq!(changed_lines(&target, &plan.file), ["1000"], "an old file is cut at the time it plays");
    let (old, new) = (map_with("osu file format v3", "Normal", timing, &circles(&[1000.0, 1010.0], 8)), map(&circles(&[1000.0, 1010.0], 0)));
    let plan = checked(&old, &new, &section(1000.0, 1030.0));
    assert_eq!(changed_lines(&new, &plan.file), ["1000"], "an old file is cut at the time it plays");

    let (source, target) = (map(&circles(&[1500.0, 2000.0], 8)), map("256,192,1000,12,2,2000,0:0:0:0:"));
    assert_eq!(checked(&source, &target, &section(1000.0, 2000.0)).file.to_bytes(), target.to_bytes(), "a spinner counts when it ends");
    assert!(has_clap(&checked(&source, &target, &section(1500.0, 2001.0)).file, 2000.0), "a spinner counts when it ends");
}

/// Starts at 1000, turns at 3000 and ends at 5000, with a tick every 500 ms.
const LONG: &str = "100,100,1000,6,2,L|660:100,2,560";

#[test]
fn a_section_changes_each_part_of_a_slider_at_its_own_time() {
    // A start that gets another volume leaves the volume of a slide that goes on after the section.
    let source = map("100,100,1000,6,8,L|660:100,1,560,8|0,0:0|0:0,0:0:0:0:");
    let source = read(&String::from_utf8(source.to_bytes()).unwrap().replace("0,500,4,2,1,60,1,0", "0,500,4,2,1,25,1,0").into_bytes());
    let target = map("100,100,1000,6,2,L|660:100,1,560");
    let plan = plan(&source, &target, &section(900.0, 2000.0));
    assert_eq!(volume_at(&plan.file, 1000.0), 25, "only the start of a slide that goes on");
    assert!(has_clap(&plan.file, 1000.0), "only the start of a slide that goes on");
    let (before, after) = (dec(&target), dec(&plan.file));
    assert_eq!(after.bodies()[0].state(), before.bodies()[0].state(), "only the start of a slide that goes on");
    assert_eq!(volume_at(&plan.file, 3000.0), 60, "only the start of a slide that goes on");

    let source = map("256,192,1000,1,8,0:0:0:30:\r\n256,192,3000,1,8,0:0:0:30:\r\n256,192,5000,1,8,0:0:0:30:");
    let target = map(LONG);
    for (from, to, inside) in [(900.0, 3000.0, 1000.0), (2900.0, 3600.0, 3000.0), (3000.0, 5000.0, 3000.0), (4900.0, 5001.0, 5000.0)] {
        let plan = checked(&source, &target, &section(from, to));
        assert!(plan.left_out.is_empty() && plan.problems.is_empty(), "{:?}", plan.left_out);
        for ms in [1000.0, 3000.0, 5000.0] {
            assert_eq!((has_clap(&plan.file, ms), volume_at(&plan.file, ms)), if ms == inside { (true, 30) } else { (false, 60) }, "{ms} of {from} to {to}");
        }
    }

    // The turn plays quieter, and the ticks after it only as far as the section goes.
    let source = map("256,192,3000,1,8,0:0:0:30:");
    let plan = checked(&source, &map(LONG), &section(2900.0, 4000.0));
    let hits = dec(&plan.file);
    let ticks: Vec<_> = hits.bodies()[0].tick_events().map(|(time, _, volume)| (time.ms(), volume)).filter(|(time, _)| *time > 3000.0).collect();
    assert_eq!(ticks, [(3500.0, 30), (4000.0, 60), (4500.0, 60)], "ticks after the section keep their volume");

    let slider = |sound: u32| map(&format!("100,100,1000,6,{sound},L|240:100,1,140,0|0,0:0|0:0,0:0:0:0:"));
    let (plain, whistle) = (slider(0), slider(2));
    for (range, changes) in [((1000.0, 1500.0), true), ((1000.0, 1499.0), false), ((1000.5, 1600.0), false)] {
        for (source, target) in [(&plain, &whistle), (&whistle, &plain)] {
            let plan = checked_slide(source, target, range);
            let slide = |file: &OsuFile| dec(file).bodies()[0].whistle();
            assert_eq!(slide(&plan.file), if changes { slide(source) } else { slide(target) }, "{range:?}");
        }
    }
}

/// The slide counts from its start, so [`checked`] would ask for the one that starts at 1000 alone.
fn checked_slide(source: &OsuFile, target: &OsuFile, range: (f64, f64)) -> TargetPlan {
    let plan = plan(source, target, &section(range.0, range.1));
    verify_compiled_osu(&plan.file.to_bytes(), &plan.expected_hitsounds, &[]).unwrap();
    plan
}

#[test]
fn overwrite_fallback_and_mute_stay_inside() {
    // Sliders of 500 ms whose ends no hit lands on, and circles without a hit.
    let slider = |ms: u32| format!("100,100,{ms},2,0,L|240:100,1,140");
    let target = map(&[slider(1000), circles(&[1750.0], 2), slider(2000), circles(&[2750.0], 2), slider(3000), circles(&[3750.0], 2)].join("\r\n"));
    let source = map(&circles(&[1000.0, 2000.0, 3000.0], 8));
    let cleared = checked(&source, &target, &section(2000.0, 3000.0));
    assert_eq!(changed_lines(&target, &cleared.file), ["2000", "2750"]);
    let fallback = FallbackSound::new(dawsu_foundation::SampleSet::Soft, Hitsound::Finish, 45);
    let filled = checked(&source, &target, &CopyOptions { fallback_sound: Some(fallback), ..section(2000.0, 3000.0) });
    assert_eq!(filled.fallback_applied, 2);
    assert_eq!([1500.0, 1750.0, 2500.0, 2750.0, 3500.0, 3750.0].map(|ms| volume_at(&filled.file, ms)), [60, 60, 45, 45, 60, 60]);
    let shared = SliderEndMuteOptions { enabled: true, ..SliderEndMuteOptions::default() };
    let old = CopyOptions { mute_slider_ends: true, muted_divisors: vec![1], ..section(2000.0, 3000.0) };
    for options in [CopyOptions { slider_end_mute: shared, ..section(2000.0, 3000.0) }, old] {
        let muted = checked(&source, &target, &options);
        assert_eq!(muted.muted, 1);
        assert_eq!([1500.0, 2500.0, 3500.0].map(|ms| volume_at(&muted.file, ms)), [60, 5, 60]);
    }
}

#[test]
fn a_section_without_hits_or_without_length_is_refused() {
    let (source, target) = (map(&circles(&[500.0, 2000.0], 8)), map(&circles(&[1000.0], 2)));
    let CopyOutcome::Targets(outcomes) = outcome(&source, &target, &section(1000.0, 2000.0)) else { panic!("not planned") };
    assert!(matches!(&outcomes[0], TargetOutcome::Refused(why) if why.contains("no hits")), "{:?}", outcomes[0]);

    let one = map(&circles(&[1000.0], 8));
    for (from, to) in [(2000.0, 1000.0), (1000.0, 1000.0), (f64::NAN, 1000.0), (0.0, f64::INFINITY)] {
        assert!(matches!(outcome(&one, &one, &section(from, to)), CopyOutcome::InvalidOptions(_)), "{from} to {to}");
    }
}

#[test]
fn nothing_is_written_that_would_reach_past_the_section() {
    // A second slider ticks right after the section, inside the reach of the line that the end needs.
    let source = map("256,192,2000,1,8,0:0:0:30:");
    let target = map("100,100,1002,2,0,L|660:100,1,560\r\n100,100,1500,2,0,L|240:100,1,140");
    let at = |leave_out| plan(&source, &target, &CopyOptions { leave_out, ..defined(1900.0, 2001.0) });
    let (left_out, kept) = (at(true), at(false));
    assert_eq!((left_out.left_out.len(), left_out.problems.len()), (1, 0), "a tick right after the section");
    assert_eq!((kept.left_out.len(), kept.problems.len()), (0, 1), "a tick right after the section");
    for plan in [left_out, kept] {
        assert_eq!(plays(&plan.file), plays(&target), "a tick right after the section");
    }

    let source = map(&circles(&[1999.0], 8));
    let target = map("100,100,1000,2,0,L|660:100,1,560");
    let options = |to| CopyOptions { copy_to_slider_ticks: true, ..defined(1500.0, to) };
    let (out, inside) = (plan(&source, &target, &options(2000.0)), plan(&source, &target, &options(2001.0)));
    assert_eq!((out.slider_placements.len(), out.dropped.len()), (0, 1), "a leftover hit takes no tick outside");
    assert_eq!((inside.slider_placements.len(), inside.dropped.len()), (1, 0), "a leftover hit takes no tick outside");

    // The end of the slider needs a timing line that would also change the circle half a ms later.
    let source = map("256,192,2000,1,8,0:0:0:30:");
    let target = map("100,100,1500,2,0,L|240:100,1,140\r\n100,100,2000.5,1,0,0:0:0:0:");
    let plan = checked(&source, &target, &defined(1000.0, 2000.5));
    assert_eq!(plan.left_out.iter().map(|problem| problem.time.ms()).collect::<Vec<_>>(), [2000.0], "a circle half a ms after the section");
    assert_eq!(plan.file.to_bytes(), target.to_bytes(), "a circle half a ms after the section");
}

#[test]
fn storyboard_sounds_outside_stay_and_none_is_added_there() {
    let with = |header: &str, sound: u32, name: &str| {
        let mut file = map_with(header, "Normal", "0,500,4,2,1,60,1,0", &circles(&[1500.0], sound));
        for ms in [999.5, 1000.0, 1990.0, 2000.0] {
            file.insert_storyboard_sample(&format!("Sample,{ms},0,\"{name}\",70"));
        }
        read(&file.to_bytes())
    };
    let events = |target: &OsuFile| {
        let options = CopyOptions { copy_storyboarded_samples: true, ..section(1000.0, 2000.0) };
        let plan = plan(&with("osu file format v14", 8, "new.wav"), target, &options);
        let mut events: Vec<_> = plan.file.storyboard_samples().into_iter().map(|event| (event.time, event.path)).collect();
        events.sort_by(|a, b| a.partial_cmp(b).unwrap());
        events
    };
    let list = |events: &[(f64, &str)]| events.iter().map(|(ms, name)| (*ms, name.to_string())).collect::<Vec<_>>();
    assert_eq!(events(&with("osu file format v14", 0, "old.wav")), list(&[(999.5, "old.wav"), (1000.0, "new.wav"), (1990.0, "new.wav"), (2000.0, "old.wav")]));
    // 24 ms later 1990 is outside, so it is left alone in an old file.
    assert_eq!(events(&with("osu file format v3", 0, "old.wav")), list(&[(999.5, "old.wav"), (1000.0, "new.wav"), (1990.0, "old.wav"), (2000.0, "old.wav")]));
}

fn entries(own: &OwnChanges) -> Vec<((usize, usize), u8)> {
    own.entries().map(|(spot, parts)| (spot, parts.bits())).collect()
}

#[test]
fn changes_of_the_mapper_outside_the_section_are_kept_for_later() {
    // Two parts of one object can be on both sides: the start is inside, and the slide goes on.
    let now = map(&[&circles(&[500.0], 0), LONG, &circles(&[6000.0], 0)].join("\r\n"));
    let start = Parts::from_bits(Parts::CLAP.bits() | Parts::BODY_SOUNDS.bits() | Parts::BODY_VOLUME.bits()).unwrap();
    let slide = Parts::BODY_SOUNDS.bits() | Parts::BODY_VOLUME.bits();
    // Object 9 is not in the file.
    let own = OwnChanges::from_entries([
        ((0, 0), Parts::CLAP),
        ((1, 0), start),
        ((1, 1), Parts::VOLUME),
        ((1, 2), Parts::WHISTLE),
        ((2, 0), Parts::NORMAL),
        ((9, 0), Parts::NORMAL),
    ]);
    let (mut inside, outside) = own.clone().split_range(&now, (1000.0, 4500.0));
    assert_eq!(entries(&inside), [((1, 0), Parts::CLAP.bits()), ((1, 1), Parts::VOLUME.bits())]);
    assert_eq!(entries(&outside), [((0, 0), 8), ((1, 0), slide), ((1, 2), 2), ((2, 0), 1), ((9, 0), 1)]);
    inside.merge_outside(outside);
    assert_eq!(inside, own);
    let (inside, _) = own.split_range(&now, (1000.0, 5000.0));
    assert_eq!(entries(&inside)[0], ((1, 0), start.bits()));

    let times = [1000.0, 2000.0, 3000.0];
    let (source, target) = (map(&circles(&times, 8)), map(&circles(&times, 2)));
    let own = OwnChanges::from_entries([0, 1, 2].map(|object| ((object, 0), Parts::CLAP)));
    let plan = checked(&source, &target, &CopyOptions { own_changes: vec![own.clone()], ..section(2000.0, 3000.0) });
    assert_eq!(plan.kept_changes.iter().map(|change| change.time.ms()).collect::<Vec<_>>(), [2000.0], "only the change inside is used and shown");
    assert!(!has_clap(&plan.file, 2000.0), "only the change inside is used and shown");
    assert_eq!(plan.own_changes, own, "only the change inside is used and shown");
}
