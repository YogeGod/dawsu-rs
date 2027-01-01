//! Your changes stay (owner, 2026-12-23): Export keeps what the mapper changed in another difficulty
//! since the last Export, over any number of Exports, and copies everything else.

mod common;

use common::dec as hits;
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::copy::own_changes::{OwnChanges, Parts, Since};
use dawsu_hitsounding::copy::{CopyMode, CopyOptions, CopyOutcome, FallbackSound, SliderEndMuteOptions, TargetOutcome, TargetPlan, copy_hitsounds};
use dawsu_hitsounding::{Place, verify_compiled_osu};
use dawsu_osu_format::OsuFile;
use std::collections::BTreeSet;

const SKIN: &str = "0,500,4,2,0,70,1,0";
const PLAIN: [&str; 3] = ["100,100,1000,1,0,0:0:0:0:", "100,100,2000,1,0,0:0:0:0:", "100,100,3000,1,0,0:0:0:0:"];
const CLAPS: [&str; 3] = ["256,192,1000,1,8,0:0:0:0:", "256,192,2000,1,8,0:0:0:0:", "256,192,3000,1,8,0:0:0:0:"];

fn map(timing: &str, objects: &[&str]) -> OsuFile {
    let objects = objects.join("\r\n");
    OsuFile::read(format!("osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[Events]\r\n\r\n[TimingPoints]\r\n{timing}\r\n\r\n[HitObjects]\r\n{objects}\r\n").into_bytes()).file
}

fn changes(last: &OsuFile, carried: &OwnChanges, now: &OsuFile) -> OwnChanges {
    match OwnChanges::since(last, carried, now, &[], &|| false) {
        Since::Changes(changes) => changes,
        other => panic!("{other:?}"),
    }
}

/// The other difficulty, with what Export remembers about it.
struct Easy {
    file: OsuFile,
    last: Option<(OsuFile, OwnChanges)>,
    options: CopyOptions,
}

impl Easy {
    fn new(objects: &[&str]) -> Easy {
        Easy::timed(SKIN, objects)
    }

    fn timed(timing: &str, objects: &[&str]) -> Easy {
        Easy { file: map(timing, objects), last: None, options: CopyOptions { leave_out: true, ..CopyOptions::default() } }
    }

    /// As Export to osu!, which leaves an object alone where the project has no hit.
    fn defined(objects: &[&str]) -> Easy {
        let mut easy = Easy::new(objects);
        easy.options.mode = CopyMode::OverwriteOnlyDefined;
        easy
    }

    fn own(&self) -> OwnChanges {
        let Some((last, carried)) = &self.last else { return OwnChanges::default() };
        changes(last, carried, &self.file)
    }

    /// An Export of `source`, as the editor does it: what it remembers comes from the file it wrote.
    fn export(&mut self, source: &OsuFile) -> TargetPlan {
        let plan = self.plan(source);
        assert!(plan.problems.is_empty() && plan.left_out.is_empty(), "{:?} {:?}", plan.problems, plan.left_out);
        verify_compiled_osu(&plan.file.to_bytes(), &plan.expected_hitsounds, &[]).unwrap();
        self.file = OsuFile::read(plan.file.to_bytes()).file;
        self.last = Some((self.file.clone(), plan.own_changes.clone()));
        plan
    }

    fn plan(&self, source: &OsuFile) -> TargetPlan {
        let options = CopyOptions { own_changes: vec![self.own()], ..self.options.clone() };
        let CopyOutcome::Targets(mut outcomes) =
            copy_hitsounds(&hits(source), source, std::slice::from_ref(&self.file), &[], &options, &|| false, &mut |_, _| {})
        else {
            panic!("not planned")
        };
        let TargetOutcome::Planned(plan) = outcomes.remove(0) else { panic!("not planned") };
        *plan
    }

    /// The mapper changes the file, here or in osu!.
    fn edit(&mut self, from: &str, to: &str) {
        let text = String::from_utf8(self.file.to_bytes()).unwrap();
        assert_eq!(text.matches(from).count(), 1, "{from} in\n{text}");
        self.file = OsuFile::read(text.replace(from, to).into_bytes()).file;
    }

    fn slide(&self) -> (bool, i32) {
        let body = hits(&self.file).bodies()[0].clone();
        (body.whistle(), body.volume())
    }

    fn line(&self, start: &str) -> String {
        let text = String::from_utf8(self.file.to_bytes()).unwrap();
        text.lines().find(|line| line.starts_with(start)).unwrap_or_else(|| panic!("no line {start} in\n{text}")).to_owned()
    }

    /// What the hit at `ms` plays, such as `Soft Normal + Soft Clap 70`.
    fn at(&self, ms: f64) -> String {
        let hits = hits(&self.file);
        let moment = hits.moments().iter().find(|moment| (moment.time().ms() - ms).abs() < 1.0).unwrap_or_else(|| panic!("no hit at {ms}"));
        let name = |lane: &SampleIdentity| match lane {
            SampleIdentity::Standard { set, sound: Sound::Hit(sound), .. } => format!("{set:?} {sound:?}"),
            other => format!("{other:?}"),
        };
        format!("{} {}", moment.hits().map(name).collect::<Vec<_>>().join(" + "), moment.volume())
    }
}

fn kept(plan: &TargetPlan) -> Vec<f64> {
    plan.kept_changes.iter().map(|change| change.time.ms()).collect()
}

fn gave_way(plan: &TargetPlan) -> Vec<f64> {
    plan.gave_way.iter().filter(|new| new.lost).map(|new| new.time.ms()).collect()
}

#[test]
fn a_sound_the_mapper_removed_or_added_stays_in_every_later_export() {
    let source = map(SKIN, &CLAPS);
    let mut easy = Easy::new(&PLAIN);
    assert_eq!(kept(&easy.export(&source)), [0.0; 0], "the clap stays away, the others get theirs");
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Clap 70", "the clap stays away, the others get theirs");
    let line = easy.line("100,100,2000,").replace(",1,8,", ",1,0,");
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    for _ in 0..3 {
        assert_eq!(kept(&easy.export(&source)), [2000.0], "the clap stays away, the others get theirs");
        assert_eq!(easy.at(2000.0), "Soft Normal 70", "the clap stays away, the others get theirs");
        assert_eq!(easy.line("100,100,2000,"), line, "byte for byte");
        assert_eq!(easy.at(3000.0), "Soft Normal + Soft Clap 70", "the clap stays away, the others get theirs");
    }

    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    easy.export(&map(SKIN, &CLAPS));
    let with_whistle = map(SKIN, &[CLAPS[0], "256,192,2000,1,10,0:0:0:0:", CLAPS[2]]);
    assert_eq!(kept(&easy.export(&with_whistle)), [2000.0], "only the changed hit is kept");
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Whistle 70", "the whistle is new, the clap stays away");
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(easy.at(2000.0), "Soft Normal 70", "the whistle leaves again");

    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,1000,1,8,", "100,100,1000,1,0,");
    let fewer = map(SKIN, &[CLAPS[0], "256,192,2000,1,0,0:0:0:0:", "256,192,3000,1,4,0:0:0:0:"]);
    assert_eq!(kept(&easy.export(&fewer)), [1000.0], "untouched hits follow the open difficulty");
    assert_eq!(easy.at(2000.0), "Soft Normal 70", "untouched hits follow the open difficulty");
    assert_eq!(easy.at(3000.0), "Soft Normal + Soft Finish 70", "untouched hits follow the open difficulty");

    let source = map(SKIN, &[CLAPS[0], CLAPS[2]]);
    let mut easy = Easy::new(&PLAIN);
    easy.export(&source);
    easy.edit("100,100,1000,1,8,", "100,100,1000,1,10,");
    easy.edit("100,100,2000,1,0,", "100,100,2000,1,4,");
    for _ in 0..3 {
        assert_eq!(kept(&easy.export(&source)), [1000.0, 2000.0], "added sounds stay");
        assert_eq!(easy.at(1000.0), "Soft Normal + Soft Whistle + Soft Clap 70", "added sounds stay");
        assert_eq!(easy.at(2000.0), "Soft Normal + Soft Finish 70", "added sounds stay");
    }
}

#[test]
fn a_changed_volume_or_sample_set_stays_and_the_sounds_follow() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,8,0:0:0:35:");
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Clap 35", "the volume stays, the sounds follow");
    let finish = map(SKIN, &[CLAPS[0], "256,192,2000,1,4,0:0:0:0:", CLAPS[2]]);
    assert_eq!(kept(&easy.export(&finish)), [2000.0], "the volume stays, the sounds follow");
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Finish 35", "the volume stays, the sounds follow");

    // A volume goes with every sound, also with one that no other sound could join.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,8,0:0:0:35:");
    let kick = map(SKIN, &[CLAPS[0], "256,192,2000,1,0,0:0:0:0:kick.wav", CLAPS[2]]);
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&kick)), [2000.0]);
        assert!(easy.line("100,100,2000,").ends_with(":35:kick.wav"), "{}", easy.line("100,100,2000,"));
    }

    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,8,3:2:0:0:");
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(easy.at(2000.0), "Soft Clap + Drum Normal 70", "the set stays");

    // With Copy volumes off the volumes are not compared, so nothing is known about them.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,8,0:0:0:35:");
    easy.options.copy_volumes = false;
    easy.export(&map(SKIN, &CLAPS));
    easy.options.copy_volumes = true;
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Clap 35", "an export without volumes in between");

    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,0,0:0:0:35:");
    easy.edit(&easy.line("100,100,3000,"), "100,100,3000,1,8,0:0:0:35:");
    let own = easy.own().without_volumes();
    assert_eq!(own.entries().collect::<Vec<_>>(), [((1, 0), Parts::CLAP)], "a curve takes over the volume");
}

#[test]
fn a_section_the_mapper_changed_with_green_lines_stays() {
    // A green line changes every hit under it.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("0,500,4,2,0,70,1,0", "0,500,4,2,0,70,1,0\r\n1900,-100,4,2,0,40,0,0");
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [2000.0, 3000.0], "a quieter section");
        assert_eq!([easy.at(1000.0), easy.at(2000.0)], ["Soft Normal + Soft Clap 70", "Soft Normal + Soft Clap 40"], "a quieter section");
    }

    // The slide goes with its start: made as loud on both sides, it follows again.
    let mut easy = Easy::new(&[SLIDER, PLAIN[1], PLAIN[2]]);
    let source = |volume: u32| map(&format!("0,500,4,2,0,{volume},1,0"), &["256,192,1000,2,0,L|300:100,1,140,8|0,0:0|0:0,0:0:0:0:", CLAPS[1], CLAPS[2]]);
    easy.export(&source(70));
    easy.edit("0,500,4,2,0,70,1,0", "0,500,4,2,0,50,1,0");
    assert_eq!(kept(&easy.export(&source(50))), [0.0; 0], "quieter on both sides");
    assert_eq!(kept(&easy.export(&source(40))), [0.0; 0], "quieter on both sides");
    assert_eq!((easy.at(1000.0).as_str(), easy.slide()), ("Soft Normal + Soft Clap 40", (false, 40)), "quieter on both sides");

    // The section plays another sample number, which no single object shows.
    const SET: &str = "0,500,4,2,2,70,1,0";
    let mut easy = Easy::timed(SET, &PLAIN);
    let source = map(SET, &CLAPS);
    easy.export(&source);
    easy.edit(SET, "0,500,4,2,2,70,1,0\r\n1900,-100,4,2,3,70,0,0");
    let before = easy.file.to_bytes();
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&source)), [2000.0, 3000.0], "another sample number");
        assert_eq!(easy.file.to_bytes(), before, "another sample number");
    }

    // A new offset must not hide a change of the lines.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.file = map("12,500,4,2,0,70,1,0\r\n1912,-100,4,2,0,40,0,0", &["100,100,1012,1,8,0:0:0:0:", "100,100,2012,1,8,0:0:0:0:", "100,100,3012,1,8,0:0:0:0:"]);
    assert_eq!(easy.own().entries().collect::<Vec<_>>(), [((1, 0), Parts::VOLUME), ((2, 0), Parts::VOLUME)], "a new offset and a quieter section");
}

#[test]
fn what_plays_the_same_on_both_sides_is_no_change() {
    // osu!'s editor writes a hit in another form that plays the same.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,5,8,2:2:0:70:");
    assert!(easy.own().is_empty(), "{:?}", easy.own());
    easy.export(&map(SKIN, &PLAIN));
    assert_eq!(easy.at(2000.0), "Soft Normal 70");

    // Both sides agree at once, so nothing of the mapper is left to keep.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    assert_eq!(kept(&easy.export(&map(SKIN, &NO_CLAP))), [0.0; 0], "both sides agree, so nothing is kept");
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Clap 70", "both sides agree, so nothing is kept");
    // Also when the mapper takes an older change back.
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,0,", "100,100,2000,1,8,");
    assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [0.0; 0], "both sides agree, so nothing is kept");
    easy.export(&map(SKIN, &NO_CLAP));
    assert_eq!(easy.at(2000.0), "Soft Normal 70", "both sides agree, so nothing is kept");

    // Clearing hits in the open difficulty to draw them again is not a decision about the others.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(kept(&easy.export(&map(SKIN, &NO_CLAP))), [0.0; 0], "nothing differs now");
    assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [2000.0], "cleared and drawn again");
    assert_eq!(easy.at(2000.0), "Soft Normal 70", "cleared and drawn again");
}

const NO_CLAP: [&str; 3] = [CLAPS[0], "256,192,2000,1,0,0:0:0:0:", CLAPS[2]];

#[test]
fn changes_stay_on_their_objects_after_a_new_offset_and_new_or_deleted_objects() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    easy.export(&map(SKIN, &CLAPS));
    for (from, to) in [("100,100,1000,", "100,100,1500,"), ("100,100,2000,", "100,100,2500,"), ("100,100,3000,", "100,100,3500,")] {
        easy.edit(from, to);
    }
    let later = map(SKIN, &["256,192,1500,1,8,0:0:0:0:", "256,192,2500,1,8,0:0:0:0:", "256,192,3500,1,8,0:0:0:0:"]);
    assert_eq!(kept(&easy.export(&later)), [2500.0], "a new offset");
    assert_eq!([easy.at(1500.0), easy.at(2500.0)], ["Soft Normal + Soft Clap 70", "Soft Normal 70"], "a new offset");

    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    // One object goes and another comes, so there are as many as before.
    let first = easy.line("100,100,1000,");
    easy.edit(&format!("{first}\r\n"), "");
    let last = easy.line("100,100,3000,");
    easy.edit(&last, &format!("{last}\r\n100,100,4000,1,0,0:0:0:0:"));
    let source = map(SKIN, &[CLAPS[0], CLAPS[1], CLAPS[2], "256,192,4000,1,8,0:0:0:0:"]);
    assert_eq!(kept(&easy.export(&source)), [2000.0], "one object went and another came");
    assert_eq!(easy.at(2000.0), "Soft Normal 70", "one object went and another came");
    assert_eq!([easy.at(3000.0), easy.at(4000.0)], ["Soft Normal + Soft Clap 70", "Soft Normal + Soft Clap 70"], "a new object gets its hit");

    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    for (from, to) in [("100,100,1000,", "100,100,1012,"), ("100,100,2000,", "100,100,2012,"), ("100,100,3000,", "100,100,3012,")] {
        easy.edit(from, to);
    }
    let last = easy.line("100,100,3012,");
    easy.edit(&last, &format!("{last}\r\n100,100,4012,1,0,0:0:0:0:"));
    let source = map(SKIN, &["256,192,1012,1,8,0:0:0:0:", "256,192,2012,1,8,0:0:0:0:", "256,192,3012,1,8,0:0:0:0:", "256,192,4012,1,8,0:0:0:0:"]);
    assert_eq!(kept(&easy.export(&source)), [2012.0], "a new offset and a new object");
    assert_eq!([easy.at(2012.0), easy.at(4012.0)], ["Soft Normal 70", "Soft Normal + Soft Clap 70"], "a new offset and a new object");
}

#[test]
fn a_list_of_other_objects_is_not_taken_for_changes() {
    // Every other hit has a clap, so a list that shifts by one object finds a change everywhere.
    let object = |i: usize, sound: u8| format!("{},100,{},1,{sound},0:0:0:0:", 100 + i % 7, 1000 + 250 * i);
    let plain: Vec<String> = (0..20).map(|i| object(i, 0)).collect();
    let source: Vec<String> = (0..21).map(|i| object(i, if i % 2 == 0 { 8 } else { 0 })).collect();
    let refs = |objects: &[String]| map(SKIN, &objects.iter().map(String::as_str).collect::<Vec<_>>());
    let mut easy = Easy { file: refs(&plain), ..Easy::new(&PLAIN) };
    easy.export(&refs(&source));
    let first = easy.line("100,100,1000,");
    easy.edit(&format!("{first}\r\n"), "");
    let last = easy.line("105,100,5750,");
    easy.edit(&last, &format!("{last}\r\n106,100,6000,1,0,0:0:0:0:"));
    assert_eq!(kept(&easy.export(&refs(&source))), [0.0; 0], "the list moved by one object");
    assert_eq!([easy.at(5750.0), easy.at(6000.0)], ["Soft Normal 70", "Soft Normal + Soft Clap 70"], "the list moved by one object");

    // A guest mapper sends a new version: what Export wrote says nothing about it.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    let (last, own) = easy.last.clone().unwrap();
    let other = map(SKIN, &["10,10,1250,1,2,0:0:0:0:", "20,10,2250,1,0,0:0:0:0:", PLAIN[2]]);
    assert_eq!(OwnChanges::since(&last, &own, &other, &[], &|| false), Since::OtherObjects, "another difficulty");
}

#[test]
fn moving_an_object_is_no_change_of_its_sound() {
    // The quieter hit at 2000 gives the next one a line of its own, which the moved object leaves.
    let source = map(SKIN, &[CLAPS[0], "256,192,2000,1,8,0:0:0:40:", CLAPS[2]]);
    let mut easy = Easy::timed("0,500,4,2,0,70,1,0\r\n1995,-100,4,2,0,40,0,0\r\n2995,-100,4,2,0,70,0,0", &PLAIN);
    easy.export(&source);
    easy.edit("100,100,3000,", "100,100,2900,");
    assert!(easy.own().is_empty(), "{:?}", easy.own());
    // Its own change moves along.
    easy.edit("100,100,2900,1,8,", "100,100,2900,1,0,");
    assert_eq!(easy.own().entries().collect::<Vec<_>>(), [((2, 0), Parts::CLAP)], "the clap alone, not the volume of its new place");

    // All of them look for their partner between the same neighbours.
    let object = |i: usize, ms: usize, sound: u8| format!("{},100,{ms},1,{sound},0:0:0:0:", 100 + 20 * (i % 5));
    let file = |objects: Vec<String>| map(SKIN, &objects.iter().map(String::as_str).collect::<Vec<_>>());
    for (count, shift) in [(5, 4), (2, 125)] {
        let mut easy = Easy { file: file((0..20).map(|i| object(i, 1000 + 500 * i, 0)).collect()), ..Easy::new(&PLAIN) };
        easy.export(&file((0..20).map(|i| object(i, 1000 + 500 * i, 8)).collect()));
        let moved = |i: usize| (8..8 + count).contains(&i);
        easy.file = file((0..20).map(|i| object(i, 1000 + 500 * i + if moved(i) { shift } else { 0 }, if moved(i) { 0 } else { 8 })).collect());
        assert_eq!(
            easy.own().entries().collect::<Vec<_>>(),
            (8..8 + count).map(|i| ((i, 0), Parts::CLAP)).collect::<Vec<_>>(),
            "{count} objects by {shift} ms"
        );
    }

    // The ends of sliders and spinners read the line at their own time.
    const LINES: &str = "0,500,4,2,0,70,1,0\r\n1990,-100,4,2,0,40,0,0\r\n2500,-100,4,2,0,70,0,0\r\n4490,-100,4,2,0,40,0,0";
    let slider = |length: u32| format!("100,100,1000,2,0,L|400:100,1,{length},0|0,0:0|0:0,0:0:0:0:");
    let mut easy = Easy::timed(LINES, &[&slider(280), "256,192,3000,12,0,4500,0:0:0:0:"]);
    assert_eq!([easy.at(2000.0), easy.at(4500.0)], ["Soft Normal 40"; 2]);
    let source = map(LINES, &[&slider(280), "256,192,3000,12,0,4500,0:0:0:0:"]);
    easy.export(&source);
    easy.edit(",1,280,", ",1,140,");
    easy.edit(",12,0,4500,", ",12,0,4000,");
    assert_eq!([easy.at(1500.0), easy.at(4000.0)], ["Soft Normal 70"; 2]);
    assert!(easy.own().is_empty(), "{:?}", easy.own());
    easy.export(&map(LINES, &["256,192,1500,1,8,0:0:0:55:", "256,192,4000,1,8,0:0:0:55:"]));
    assert_eq!([easy.at(1500.0), easy.at(4000.0)], ["Soft Normal + Soft Clap 55"; 2]);

    // A part of the map that moves by a whole beat lands on the times of its own old objects.
    let object = |i: usize, ms: usize, sound: u8| format!("{},100,{ms},1,{sound},0:0:0:0:", 100 + 20 * i);
    let file = |objects: Vec<String>| map(SKIN, &objects.iter().map(String::as_str).collect::<Vec<_>>());
    let clap = |i: usize| if i.is_multiple_of(2) { 8 } else { 0 };
    let source = file((0..24).map(|i| object(i, 1000 + 500 * i, clap(i))).collect());
    let mut easy = Easy { file: file((0..20).map(|i| object(i, 1000 + 500 * i, 0)).collect()), ..Easy::new(&PLAIN) };
    easy.export(&source);
    easy.file = file((0..20).map(|i| object(i, 1000 + 500 * i + if i >= 12 { 500 } else { 0 }, clap(i))).collect());
    assert!(easy.own().is_empty(), "{:?}", easy.own());
    easy.export(&source);
    assert_eq!([easy.at(7500.0), easy.at(8000.0)], ["Soft Normal 70", "Soft Normal + Soft Clap 70"], "the claps are on their beats again");
}

#[test]
fn a_circle_that_becomes_a_slider_or_moves_on_the_screen_keeps_its_change() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,2,0,L|200:100,1,70");
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [2000.0], "a circle that became a slider");
        assert_eq!(easy.at(2000.0), "Soft Normal 70", "a circle that became a slider");
    }

    // osu! plays a whistle on the slide too, which no circle has.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &[CLAPS[0]]));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,2,2,L|200:100,1,70,0|0,0:0|0:0,0:0:0:0:");
    for _ in 0..2 {
        easy.export(&map(SKIN, &[CLAPS[0]]));
        assert_eq!((easy.at(2000.0).as_str(), easy.slide().0), ("Soft Normal 70", true), "its slide keeps the whistle");
    }

    // The other objects tell the offset, so one that also moved on the screen is still the same.
    for moved in ["300,300,2012,1,0,0:0:0:0:", "100,100,2012,2,0,L|200:100,1,70,0|0,0:0|0:0,0:0:0:0:"] {
        let mut easy = Easy::new(&PLAIN);
        easy.export(&map(SKIN, &CLAPS));
        easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
        easy.export(&map(SKIN, &CLAPS));
        easy.file = map(SKIN, &["100,100,1012,1,8,0:0:0:0:", moved, "100,100,3012,1,8,0:0:0:0:"]);
        let source = map(SKIN, &["256,192,1012,1,8,0:0:0:0:", "256,192,2012,1,8,0:0:0:0:", "256,192,3012,1,8,0:0:0:0:"]);
        assert_eq!(kept(&easy.export(&source)), [2012.0], "{moved}");
        assert_eq!(easy.at(2012.0), "Soft Normal 70", "{moved}");
    }
}

/// Jumps between two places, flipped at the same times: most objects are where the one before was.
#[test]
fn jumps_that_swap_places_keep_their_times() {
    let jumps = |places: [u32; 2], sounds: [u8; 4]| {
        let jump = |i: usize| format!("{},100,{},1,{},0:0:0:0:", places[i % 2], 1000 + 250 * i, sounds[i]);
        map(SKIN, &(0..4).map(jump).chain(["100,300,4000,1,0,0:0:0:0:".into()]).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>())
    };
    let source = jumps([100, 400], [0, 8, 0, 8]);
    let mut easy = Easy { file: jumps([100, 400], [0; 4]), ..Easy::new(&PLAIN) };
    easy.export(&source);
    easy.file = jumps([100, 400], [0, 0, 0, 8]);
    easy.export(&source);
    easy.file = jumps([400, 100], [0, 0, 0, 8]);
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&source)), [1250.0]);
        assert_eq!([easy.at(1250.0), easy.at(1750.0)], ["Soft Normal 70", "Soft Normal + Soft Clap 70"]);
    }
}

#[test]
fn a_new_object_keeps_its_sound_until_a_hit_lands_on_it() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    let last = easy.line("100,100,3000,");
    easy.edit(&last, &format!("{last}\r\n100,100,4000,1,4,0:0:0:0:\r\n100,100,5000,1,4,0:0:0:0:"));
    let source = map(SKIN, &[CLAPS[0], CLAPS[1], CLAPS[2], "256,192,4000,1,8,0:0:0:0:"]);
    for told in [vec![4000.0], vec![]] {
        let plan = easy.export(&source);
        assert_eq!(kept(&plan), [5000.0], "no hit lands on the one at 5000");
        assert_eq!(gave_way(&plan), told, "the finish at 4000 is gone, which is said once");
        assert_eq!([easy.at(4000.0), easy.at(5000.0)], ["Soft Normal + Soft Clap 70", "Soft Normal + Soft Finish 70"], "no hit lands on the one at 5000");
    }

    // The hit needs a sample file for two claps, which the object gets later.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    let last = easy.line("100,100,3000,");
    easy.edit(&last, &format!("{last}\r\n100,100,4000,1,4,0:0:0:0:\r\n100,100,5000,1,8,0:0:0:0:"));
    let twice = |ms: u32| format!("256,192,{ms},1,8,0:0:0:0:\r\n300,192,{ms},1,8,0:0:0:0:");
    let plan = easy.plan(&map(SKIN, &[CLAPS[0], CLAPS[1], CLAPS[2], &twice(4000), &twice(5000)]));
    assert_eq!(plan.problems.len(), 2, "both need a mix");
    assert_eq!(gave_way(&plan), [4000.0], "the clap at 5000 is in the mix");

    // osu! reads the hit at 3000 where the line at 3005 is, so a skin sound has no place there.
    let mut easy = Easy::timed("0,500,4,2,2,70,1,0\r\n3005,-100,4,2,2,70,0,0", &PLAIN[..2]);
    let source = map(SKIN, &CLAPS);
    easy.export(&source);
    let last = easy.line("100,100,2000,");
    easy.edit(&last, &format!("{last}\r\n100,100,3000,1,4,0:0:0:0:"));
    let plan = easy.plan(&source);
    assert_eq!(plan.left_out.iter().map(|problem| problem.time.ms()).collect::<Vec<_>>(), [3000.0], "the hit that does not fit");
    assert_eq!((gave_way(&plan), kept(&plan)), (vec![], vec![]), "it is listed as a hit that does not fit");
    assert_eq!(plan.own_changes.entries().collect::<Vec<_>>(), [((2, 0), Parts::FINISH)], "the hit that does not fit");

    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    let last = easy.line("100,100,3000,");
    easy.edit(&last, &format!("{last}\r\n100,100,4000,2,2,L|300:100,1,140,0|0,0:0|0:0,0:0:0:0:"));
    for _ in 0..2 {
        easy.export(&map(SKIN, &CLAPS));
        assert!(hits(&easy.file).bodies()[0].whistle(), "a new slider keeps its slide");
    }
}

#[test]
fn a_changed_object_keeps_its_sounds_beside_what_the_export_adds_or_takes_away() {
    // The open difficulty takes its clap back, and the finish of the mapper stays without it.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,12,");
    assert_eq!(kept(&easy.export(&map(SKIN, &[CLAPS[0], CLAPS[2]]))), [2000.0], "the clap goes, the finish of the mapper stays");
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Finish 70", "the clap goes, the finish of the mapper stays");

    // One object has one set for its whistle, finish and clap. A mix would need a new sample, and could
    // end up as another clap.
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &PLAIN));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,8,0:3:0:0:");
    let whistle = map(SKIN, &[CLAPS[0], "256,192,2000,1,2,0:0:0:0:", CLAPS[2]]);
    for _ in 0..2 {
        let plan = easy.export(&whistle);
        assert_eq!(kept(&plan), [2000.0], "a clap of another set stays alone");
        assert!(plan.kept_changes[0].whole, "a clap of another set stays alone");
        assert_eq!(easy.line("100,100,2000,"), "100,100,2000,1,8,0:3:0:0:", "a clap of another set stays alone");
    }

    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,0,0:0:0:0:kick.wav");
    let line = easy.line("100,100,2000,");
    for objects in [CLAPS, PLAIN, CLAPS] {
        assert_eq!(kept(&easy.export(&map(SKIN, &objects))), [2000.0], "a sound file stays alone");
        assert_eq!(easy.line("100,100,2000,"), line, "a sound file stays alone");
    }

    let mut easy = Easy::defined(&PLAIN);
    let source = map(SKIN, &[CLAPS[0], CLAPS[2]]);
    easy.export(&source);
    easy.edit("100,100,2000,1,0,0:0:0:0:", "100,100,2000,1,4,0:0:0:35:");
    let before = easy.file.to_bytes();
    for _ in 0..2 {
        let plan = easy.export(&source);
        assert_eq!(kept(&plan), [0.0; 0], "the open difficulty asks for nothing there");
        assert_eq!(easy.file.to_bytes(), before, "the object stays as it is");
        assert_eq!(plan.own_changes.entries().count(), 1, "it is still known to be the mapper's");
    }
    assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [2000.0], "the object stays as it is");
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Finish + Soft Clap 35", "the object stays as it is");

    let mut easy = Easy::defined(&PLAIN);
    let source = map(SKIN, &CLAPS);
    easy.export(&source);
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    let quieter = map(SKIN, &["256,192,1000,1,8,0:0:0:40:", CLAPS[1], CLAPS[2]]);
    for source in [&source, &quieter, &quieter] {
        assert_eq!(kept(&easy.export(source)), [2000.0], "an export of defined hits only");
        assert_eq!(easy.at(2000.0), "Soft Normal 70", "an export of defined hits only");
    }
    assert_eq!(easy.at(1000.0), "Soft Normal + Soft Clap 40", "the rest arrives");
}

const SLIDER: &str = "100,100,1000,2,0,L|300:100,1,140,0|0,0:0|0:0,0:0:0:0:";

#[test]
fn slider_ends_and_the_slide_keep_their_own_changes() {
    let source = map(SKIN, &["256,192,1000,2,0,L|300:100,1,140,8|8,0:0|0:0,0:0:0:0:"]);
    for mut easy in [Easy::new(&[SLIDER]), Easy::defined(&[SLIDER])] {
        let mode = easy.options.mode;
        easy.export(&source);
        assert_eq!([easy.at(1000.0), easy.at(1500.0)], ["Soft Normal + Soft Clap 70", "Soft Normal + Soft Clap 70"], "{mode:?}");
        // The end loses its clap and the slide gets a whistle.
        easy.edit(&easy.line("100,100,1000,"), "100,100,1000,2,2,L|300:100,1,140,8|0,0:0|0:0,0:0:0:0:");
        for _ in 0..3 {
            assert_eq!(kept(&easy.export(&source)), [1000.0, 1500.0], "{mode:?}");
            assert_eq!([easy.at(1000.0), easy.at(1500.0)], ["Soft Normal + Soft Clap 70", "Soft Normal 70"], "{mode:?}");
            assert!(hits(&easy.file).bodies()[0].whistle(), "{mode:?}");
        }
    }

    // A slider's start and its slide share a green line.
    let mut easy = Easy::new(&[SLIDER]);
    easy.export(&map(SKIN, &["256,192,1000,1,8,0:0:0:0:"]));
    easy.edit("0,500,4,2,0,70,1,0", "0,500,4,2,0,70,1,0\r\n1006,-100,4,2,0,30,0,0\r\n1400,-100,4,2,0,70,0,0");
    for _ in 0..2 {
        easy.export(&map(SKIN, &["256,192,1000,1,8,0:0:0:55:"]));
        assert_eq!(easy.at(1000.0), "Soft Normal + Soft Clap 55", "the start follows, the slide stays quieter");
        assert_eq!(hits(&easy.file).bodies()[0].volume(), 30, "the start follows, the slide stays quieter");
    }

    // An Export where nothing asks for another slide says nothing about it.
    let quiet = "0,500,4,2,0,70,1,0\r\n1006,-100,4,2,0,30,0,0\r\n1400,-100,4,2,0,70,0,0";
    for copy_volumes in [true, false] {
        let mut easy = Easy::new(&[SLIDER]);
        easy.export(&map(SKIN, &[CLAPS[0]]));
        easy.edit("0,500,4,2,0,70,1,0", quiet);
        easy.options.copy_volumes = copy_volumes;
        easy.export(&map(SKIN, &[CLAPS[0]]));
        easy.options.copy_volumes = true;
        assert_eq!(kept(&easy.export(&map(SKIN, &["256,192,1000,1,8,0:0:0:55:"]))), [1000.0], "an export in between");
        assert_eq!((easy.at(1000.0).as_str(), easy.slide()), ("Soft Normal + Soft Clap 55", (false, 30)), "an export in between");
    }
    // A whistle on the slide, and the hit on its start goes away and comes back.
    let mut easy = Easy::new(&[SLIDER, PLAIN[1]]);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,1000,"), "100,100,1000,2,2,L|300:100,1,140,8|0,0:0|0:0,0:0:0:0:");
    for objects in [&CLAPS[..], &CLAPS[1..], &CLAPS[..]] {
        easy.export(&map(SKIN, objects));
        assert_eq!(easy.slide(), (true, 70), "an export in between");
    }
}

/// The slide is as its start again, so it follows the open difficulty again.
#[test]
fn a_slide_the_mapper_changes_back_is_no_change() {
    const QUIET: &str = "0,500,4,2,0,70,1,0\r\n1006,-100,4,2,0,30,0,0\r\n1400,-100,4,2,0,70,0,0";
    let plain = "100,100,1000,2,0,L|300:100,1,140,8|0,0:0|0:0,0:0:0:0:";
    for whistle in [false, true] {
        let mut easy = Easy::new(&[SLIDER]);
        let source = map(SKIN, &[CLAPS[0]]);
        easy.export(&source);
        if whistle {
            easy.edit(&easy.line("100,100,1000,"), &plain.replace(",2,0,L", ",2,2,L"));
        } else {
            easy.edit("0,500,4,2,0,70,1,0", QUIET);
        }
        easy.export(&source);
        assert_eq!(easy.slide(), if whistle { (true, 70) } else { (false, 30) });
        easy.file = map(SKIN, &[plain]);
        assert_eq!(kept(&easy.export(&source)), [0.0; 0]);
        assert_eq!(kept(&easy.export(&map(SKIN, &["256,192,1000,1,8,0:0:0:55:"]))), [0.0; 0]);
        assert_eq!(easy.slide(), (false, 55));
    }
}

#[test]
fn an_end_the_mapper_gave_a_sound_or_a_volume_is_not_muted_again() {
    // The end was muted by Export, and the mapper takes the green line away.
    let source = map(SKIN, &[CLAPS[0]]);
    for copy_volumes in [true, false] {
        let mut easy = Easy::new(&[SLIDER]);
        easy.options.slider_end_mute = SliderEndMuteOptions { enabled: true, ..SliderEndMuteOptions::default() };
        easy.export(&source);
        assert_eq!(easy.at(1500.0), "Soft Normal 5", "the end the mapper made loud");
        let green: String = String::from_utf8(easy.file.to_bytes()).unwrap().lines().find(|line| line.contains(",5,0,0")).unwrap().into();
        easy.edit(&green, &green.replace(",5,0,0", ",70,0,0"));
        easy.options.copy_volumes = copy_volumes;
        for _ in 0..3 {
            assert_eq!(kept(&easy.export(&source)), [1500.0], "the end the mapper made loud");
            assert_eq!(easy.at(1500.0), "Soft Normal 70", "the end the mapper made loud");
        }
    }

    // Only an empty end is muted. A new slider has a finish on its end, which no hit lands on.
    for copy_volumes in [true, false] {
        let mut easy = Easy::new(&PLAIN);
        easy.options.slider_end_mute = SliderEndMuteOptions { enabled: true, ..SliderEndMuteOptions::default() };
        easy.export(&map(SKIN, &CLAPS));
        let last = easy.line("100,100,3000,");
        easy.edit(&last, &format!("{last}\r\n100,100,4000,2,0,L|300:100,1,140,0|4,0:0|0:0,0:0:0:0:"));
        easy.options.copy_volumes = copy_volumes;
        for _ in 0..3 {
            assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [4500.0], "the end with a finish");
            assert_eq!(easy.at(4500.0), "Soft Normal + Soft Finish 70", "the end with a finish");
        }
    }
}

#[test]
fn muted_ends_and_the_fallback_sound_leave_changes_alone() {
    let source = map(SKIN, &["256,192,1000,1,8,0:0:0:0:"]);
    let mut easy = Easy::new(&[SLIDER, "100,100,3000,1,0,0:0:0:0:"]);
    easy.options.slider_end_mute = SliderEndMuteOptions { enabled: true, ..SliderEndMuteOptions::default() };
    easy.options.fallback_sound = Some(FallbackSound::new(SampleSet::Drum, Hitsound::Normal, 60));
    easy.export(&source);
    assert_eq!([easy.at(1500.0), easy.at(3000.0)], ["Soft Normal 5", "Drum Normal 60"]);
    easy.edit(&easy.line("100,100,3000,"), "100,100,3000,1,0,2:0:0:80:");
    let green: String = String::from_utf8(easy.file.to_bytes()).unwrap().lines().find(|line| line.contains(",5,0,0")).unwrap().into();
    easy.edit(&green, &green.replace(",5,0,0", ",45,0,0"));
    for _ in 0..2 {
        easy.export(&source);
        assert_eq!([easy.at(1500.0), easy.at(3000.0)], ["Soft Normal 45", "Soft Normal 80"]);
    }
    // A volume alone leaves the fallback sound in its place.
    let mut easy = Easy { options: easy.options.clone(), ..Easy::new(&[SLIDER, "100,100,3000,1,0,0:0:0:0:"]) };
    easy.export(&source);
    let hit = easy.line("100,100,3000,");
    easy.edit(&hit, &hit.replace(":60:", ":80:"));
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&source)), [3000.0]);
        assert_eq!(easy.at(3000.0), "Drum Normal 80");
    }

    // Muting takes the last end alone, so a reverse still has the fallback sound.
    let mut easy = Easy::new(&["100,100,1000,2,0,L|300:100,2,140,0|0|0,0:0|0:0|0:0,0:0:0:0:"]);
    easy.options.slider_end_mute = SliderEndMuteOptions { enabled: true, ..SliderEndMuteOptions::default() };
    easy.options.fallback_sound = Some(FallbackSound::new(SampleSet::Drum, Hitsound::Normal, 60));
    let source = map(SKIN, &[CLAPS[0]]);
    easy.export(&source);
    assert_eq!(easy.at(1500.0), "Drum Normal 60", "a quieter reverse arrow");
    let green: String = String::from_utf8(easy.file.to_bytes()).unwrap().lines().find(|line| line.contains(",60,0,0")).unwrap().into();
    easy.edit(&green, &green.replace(",60,0,0", ",45,0,0"));
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&source)), [1500.0], "a quieter reverse arrow");
        assert_eq!(easy.at(1500.0), "Drum Normal 45", "a quieter reverse arrow");
    }
}

#[test]
fn the_first_export_can_keep_every_hitsound() {
    // A whistle, and a sample number, a volume and a set of its own. The section's number is none.
    let own = ["100,100,1000,1,2,0:0:0:0:", "100,100,3000,1,0,0:0:3:0:", "100,100,4000,1,0,0:0:0:40:", "100,100,5000,1,0,3:0:0:0:"];
    let mut easy = Easy::timed("0,500,4,2,2,70,1,0", &[own[0], PLAIN[1], own[1], own[2], own[3]]);
    let all = OwnChanges::all_hitsounds(&easy.file, &[], &|| false);
    assert_eq!(all.entries().map(|((object, _), _)| object).collect::<Vec<_>>(), [0, 2, 3, 4], "hitsounds on the objects");
    // As if nothing had changed since an Export that left them all as they are.
    easy.last = Some((easy.file.clone(), all));
    let source = map("0,500,4,2,2,70,1,0", &[CLAPS[0], CLAPS[1], CLAPS[2], "256,192,4000,1,8,0:0:0:0:", "256,192,5000,1,8,0:0:0:0:"]);
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&source)), [1000.0, 3000.0, 4000.0, 5000.0], "hitsounds on the objects");
        for line in own {
            assert_eq!(easy.line(&line[..13]), line, "hitsounds on the objects");
        }
        assert_eq!(easy.at(2000.0), "Soft Normal + Soft Clap 70", "hitsounds on the objects");
    }

    // Green lines hitsound a difficulty too: a quiet part, and a part with another set.
    let lines = "0,500,4,2,0,70,1,0\r\n3900,-100,4,2,0,40,0,0\r\n4900,-100,4,3,0,70,0,0\r\n5900,-100,4,2,0,70,0,0";
    let plain = |ms: u32| format!("100,100,{ms},1,0,0:0:0:0:");
    let objects: Vec<String> = [1000, 2000, 3000, 4000, 5000, 6000].map(plain).to_vec();
    let mut easy = Easy::timed(lines, &objects.iter().map(String::as_str).collect::<Vec<_>>());
    let all = OwnChanges::all_hitsounds(&easy.file, &[], &|| false);
    assert_eq!(all.entries().collect::<Vec<_>>(), [((3, 0), Parts::VOLUME), ((4, 0), Parts::NORMAL)], "hitsounds of green lines");
    easy.last = Some((easy.file.clone(), all));
    let claps: Vec<String> = objects.iter().map(|line| line.replace(",1,0,", ",1,8,")).collect();
    let source = map(SKIN, &claps.iter().map(String::as_str).collect::<Vec<_>>());
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&source)), [4000.0, 5000.0], "hitsounds of green lines");
        assert_eq!(
            [easy.at(3000.0), easy.at(4000.0), easy.at(5000.0)],
            ["Soft Normal + Soft Clap 70", "Soft Normal + Soft Clap 40", "Soft Clap + Drum Normal 70"],
            "hitsounds of green lines"
        );
    }

    // The slide belongs to the start of its slider.
    let mut easy = Easy::new(&["100,100,1000,2,0,L|300:100,1,140,8|0,0:0|0:0,0:0:0:0:", PLAIN[1], PLAIN[2]]);
    easy.last = Some((easy.file.clone(), OwnChanges::all_hitsounds(&easy.file, &[], &|| false)));
    easy.export(&map(SKIN, &["256,192,1000,2,2,L|300:100,1,140,4|0,0:0|0:0,0:0:0:0:"]));
    assert_eq!(easy.at(1000.0), "Soft Normal + Soft Clap 70", "a slider and its slide");
    assert!(!hits(&easy.file).bodies()[0].whistle(), "a slider and its slide");
}

#[test]
fn a_change_the_mapper_lets_go_gets_the_sound_of_the_export() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,1000,1,8,", "100,100,1000,1,0,");
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    let plan = easy.export(&map(SKIN, &CLAPS));
    assert!(matches!(plan.kept_changes[1].place, Place::Circle(_)), "only the change at 2000 was let go");
    let (last, mut own) = easy.last.take().unwrap();
    own.forget(&easy.file, &BTreeSet::from([plan.kept_changes[1].key]));
    easy.last = Some((last, own));
    assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [1000.0], "only the change at 2000 was let go");
    assert_eq!([easy.at(1000.0), easy.at(2000.0)], ["Soft Normal 70", "Soft Normal + Soft Clap 70"], "only the change at 2000 was let go");

    let mut easy = Easy::new(&["100,100,1000,1,0,0:0:0:0:", "300,100,1000,1,0,0:0:0:0:"]);
    let source = map(SKIN, &["100,100,1000,1,8,0:0:0:0:", "300,100,1000,1,8,0:0:0:0:"]);
    easy.export(&source);
    easy.edit("100,100,1000,1,8,", "100,100,1000,1,0,");
    easy.edit("300,100,1000,1,8,", "300,100,1000,1,0,");
    let plan = easy.export(&source);
    assert_eq!(kept(&plan), [1000.0, 1000.0], "two objects at one time");
    let (last, mut own) = easy.last.take().unwrap();
    own.forget(&easy.file, &BTreeSet::from([plan.kept_changes[1].key]));
    easy.last = Some((last, own));
    easy.export(&source);
    let sounds = |line: &str| easy.line(line).split(',').nth(4).unwrap().to_owned();
    assert_eq!([sounds("100,100,1000,"), sounds("300,100,1000,")], ["0", "8"], "two objects at one time");
}

#[test]
fn changes_are_saved_as_numbers_and_unknown_ones_are_refused() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    let own = easy.own();
    assert_eq!(own.entries().map(|(spot, parts)| (spot, parts.bits())).collect::<Vec<_>>(), [((1, 0), Parts::CLAP.bits())]);
    let read = own.entries().map(|(spot, parts)| (spot, Parts::from_bits(parts.bits()).unwrap()));
    assert!(OwnChanges::from_entries(read).entries().eq(own.entries()));
    assert_eq!(Parts::from_bits(128), None);
}

/// Finding the changes of a long difficulty must not be felt in the Export window, also when a new
/// offset moved every object. Run with `--release -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn five_thousand_objects_are_quick_to_compare() {
    let objects = |offset: usize| (0..5000).map(|i| format!("{},100,{},1,8,0:0:0:0:", i % 500, 1000 + offset + 90 * i)).collect::<Vec<_>>();
    let file = |objects: &[String]| map(SKIN, &objects.iter().map(String::as_str).collect::<Vec<_>>());
    let last = file(&objects(0));
    for offset in [0, 12] {
        let mut now = objects(offset);
        now[2500] = now[2500].replace(",1,8,", ",1,0,");
        let now = file(&now);
        let start = std::time::Instant::now();
        let own = changes(&last, &OwnChanges::default(), &now);
        println!("offset {offset}: {:?}", start.elapsed());
        assert_eq!(own.entries().map(|(spot, _)| spot).collect::<Vec<_>>(), [(2500, 0)]);
    }
}
