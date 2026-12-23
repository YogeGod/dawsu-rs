//! Your changes stay (owner, 2026-12-23): Export keeps what the mapper changed in another difficulty
//! since the last Export, over any number of Exports, and copies everything else.

use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::copy::own_changes::{OwnChanges, Parts};
use dawsu_hitsounding::copy::{CopyOptions, CopyOutcome, FallbackSound, SliderEndMuteOptions, TargetOutcome, TargetPlan, copy_hitsounds};
use dawsu_hitsounding::{Decompiled, Hitsounds, Place, decompile, verify_compiled_osu};
use dawsu_osu_format::OsuFile;
use std::collections::BTreeSet;

const SKIN: &str = "0,500,4,2,0,70,1,0";
const PLAIN: [&str; 3] = ["100,100,1000,1,0,0:0:0:0:", "100,100,2000,1,0,0:0:0:0:", "100,100,3000,1,0,0:0:0:0:"];
const CLAPS: [&str; 3] = ["256,192,1000,1,8,0:0:0:0:", "256,192,2000,1,8,0:0:0:0:", "256,192,3000,1,8,0:0:0:0:"];

fn map(timing: &str, objects: &[&str]) -> OsuFile {
    let objects = objects.join("\r\n");
    OsuFile::read(format!("osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[Events]\r\n\r\n[TimingPoints]\r\n{timing}\r\n\r\n[HitObjects]\r\n{objects}\r\n").into_bytes()).file
}

fn hits(file: &OsuFile) -> Hitsounds {
    match decompile(file, &[], &|| false, &mut |_, _| {}) {
        Decompiled::Done(hits) => hits,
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

    fn own(&self) -> OwnChanges {
        let Some((last, carried)) = &self.last else { return OwnChanges::default() };
        OwnChanges::since(last, carried, &self.file, &[], &|| false).unwrap()
    }

    /// An Export of `source`, as the editor does it: what it remembers comes from the file it wrote.
    fn export(&mut self, source: &OsuFile) -> TargetPlan {
        let options = CopyOptions { own_changes: vec![self.own()], ..self.options.clone() };
        let CopyOutcome::Targets(mut outcomes) =
            copy_hitsounds(&hits(source), source, std::slice::from_ref(&self.file), &[], &options, &|| false, &mut |_, _| {})
        else {
            panic!("not planned")
        };
        let TargetOutcome::Planned(plan) = outcomes.remove(0) else { panic!("not planned") };
        assert!(plan.problems.is_empty() && plan.left_out.is_empty(), "{:?} {:?}", plan.problems, plan.left_out);
        verify_compiled_osu(&plan.file.to_bytes(), &plan.expected_hitsounds, &[]).unwrap();
        self.file = OsuFile::read(plan.file.to_bytes()).file;
        self.last = Some((self.file.clone(), plan.own_changes.clone()));
        *plan
    }

    /// The mapper changes the file, here or in osu!.
    fn edit(&mut self, from: &str, to: &str) {
        let text = String::from_utf8(self.file.to_bytes()).unwrap();
        assert_eq!(text.matches(from).count(), 1, "{from} in\n{text}");
        self.file = OsuFile::read(text.replace(from, to).into_bytes()).file;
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

#[test]
fn a_removed_clap_stays_away_in_every_later_export() {
    let source = map(SKIN, &CLAPS);
    let mut easy = Easy::new(&PLAIN);
    assert_eq!(kept(&easy.export(&source)), [0.0; 0]);
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Clap 70");
    let line = easy.line("100,100,2000,").replace(",1,8,", ",1,0,");
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    for _ in 0..3 {
        assert_eq!(kept(&easy.export(&source)), [2000.0]);
        assert_eq!(easy.at(2000.0), "Soft Normal 70");
        assert_eq!(easy.line("100,100,2000,"), line, "byte for byte");
        assert_eq!(easy.at(3000.0), "Soft Normal + Soft Clap 70");
    }
}

#[test]
fn a_new_sound_still_arrives_on_a_changed_hit() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    easy.export(&map(SKIN, &CLAPS));
    let with_whistle = map(SKIN, &[CLAPS[0], "256,192,2000,1,10,0:0:0:0:", CLAPS[2]]);
    assert_eq!(kept(&easy.export(&with_whistle)), [2000.0]);
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Whistle 70", "the whistle is new, the clap stays away");
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(easy.at(2000.0), "Soft Normal 70", "the whistle leaves again");
}

#[test]
fn untouched_hits_follow_the_open_difficulty() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,1000,1,8,", "100,100,1000,1,0,");
    let fewer = map(SKIN, &[CLAPS[0], "256,192,2000,1,0,0:0:0:0:", "256,192,3000,1,4,0:0:0:0:"]);
    assert_eq!(kept(&easy.export(&fewer)), [1000.0]);
    assert_eq!(easy.at(2000.0), "Soft Normal 70");
    assert_eq!(easy.at(3000.0), "Soft Normal + Soft Finish 70");
}

#[test]
fn an_added_sound_stays_with_and_without_a_hit_on_it() {
    let source = map(SKIN, &[CLAPS[0], CLAPS[2]]);
    let mut easy = Easy::new(&PLAIN);
    easy.export(&source);
    easy.edit("100,100,1000,1,8,", "100,100,1000,1,10,");
    easy.edit("100,100,2000,1,0,", "100,100,2000,1,4,");
    for _ in 0..3 {
        assert_eq!(kept(&easy.export(&source)), [1000.0, 2000.0]);
        assert_eq!(easy.at(1000.0), "Soft Normal + Soft Whistle + Soft Clap 70");
        assert_eq!(easy.at(2000.0), "Soft Normal + Soft Finish 70");
    }
}

#[test]
fn a_changed_volume_stays_and_the_sounds_follow() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,8,0:0:0:35:");
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Clap 35");
    let finish = map(SKIN, &[CLAPS[0], "256,192,2000,1,4,0:0:0:0:", CLAPS[2]]);
    assert_eq!(kept(&easy.export(&finish)), [2000.0]);
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Finish 35");
}

/// A volume goes with every sound, also with one that no other sound could join.
#[test]
fn a_changed_volume_does_not_keep_a_sound_file_away() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,8,0:0:0:35:");
    let kick = map(SKIN, &[CLAPS[0], "256,192,2000,1,0,0:0:0:0:kick.wav", CLAPS[2]]);
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&kick)), [2000.0]);
        assert!(easy.line("100,100,2000,").ends_with(":35:kick.wav"), "{}", easy.line("100,100,2000,"));
    }
}

/// A green line changes every hit under it.
#[test]
fn a_section_the_mapper_made_quieter_stays_quieter() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("0,500,4,2,0,70,1,0", "0,500,4,2,0,70,1,0\r\n1900,-100,4,2,0,40,0,0");
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [2000.0, 3000.0]);
        assert_eq!([easy.at(1000.0), easy.at(2000.0)], ["Soft Normal + Soft Clap 70", "Soft Normal + Soft Clap 40"]);
    }
}

#[test]
fn a_changed_sample_set_stays() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,8,3:2:0:0:");
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(easy.at(2000.0), "Soft Clap + Drum Normal 70");
}

/// osu!'s editor writes a hit in another form that plays the same.
#[test]
fn a_line_that_plays_the_same_is_no_change() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,5,8,2:2:0:70:");
    assert!(easy.own().is_empty(), "{:?}", easy.own());
    easy.export(&map(SKIN, &PLAIN));
    assert_eq!(easy.at(2000.0), "Soft Normal 70");
}

const NO_CLAP: [&str; 3] = [CLAPS[0], "256,192,2000,1,0,0:0:0:0:", CLAPS[2]];

/// Both sides agree at once, so nothing of the mapper is left to keep.
#[test]
fn a_change_that_makes_both_sides_equal_is_forgotten() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    assert_eq!(kept(&easy.export(&map(SKIN, &NO_CLAP))), [0.0; 0]);
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Clap 70");
    // Also when the mapper takes an older change back.
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,0,", "100,100,2000,1,8,");
    assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [0.0; 0]);
    easy.export(&map(SKIN, &NO_CLAP));
    assert_eq!(easy.at(2000.0), "Soft Normal 70");
}

/// Clearing hits in the open difficulty to draw them again is not a decision about the others.
#[test]
fn clearing_and_redrawing_in_the_open_difficulty_keeps_the_change() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    easy.export(&map(SKIN, &CLAPS));
    assert_eq!(kept(&easy.export(&map(SKIN, &NO_CLAP))), [0.0; 0], "nothing differs now");
    assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [2000.0]);
    assert_eq!(easy.at(2000.0), "Soft Normal 70");
}

#[test]
fn a_new_offset_moves_the_changes_along() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    easy.export(&map(SKIN, &CLAPS));
    for (from, to) in [("100,100,1000,", "100,100,1500,"), ("100,100,2000,", "100,100,2500,"), ("100,100,3000,", "100,100,3500,")] {
        easy.edit(from, to);
    }
    let later = map(SKIN, &["256,192,1500,1,8,0:0:0:0:", "256,192,2500,1,8,0:0:0:0:", "256,192,3500,1,8,0:0:0:0:"]);
    assert_eq!(kept(&easy.export(&later)), [2500.0]);
    assert_eq!([easy.at(1500.0), easy.at(2500.0)], ["Soft Normal + Soft Clap 70", "Soft Normal 70"]);
}

#[test]
fn new_and_deleted_objects_do_not_shift_the_changes() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    // One object goes and another comes, so there are as many as before.
    let first = easy.line("100,100,1000,");
    easy.edit(&format!("{first}\r\n"), "");
    let last = easy.line("100,100,3000,");
    easy.edit(&last, &format!("{last}\r\n100,100,4000,1,0,0:0:0:0:"));
    let source = map(SKIN, &[CLAPS[0], CLAPS[1], CLAPS[2], "256,192,4000,1,8,0:0:0:0:"]);
    assert_eq!(kept(&easy.export(&source)), [2000.0]);
    assert_eq!(easy.at(2000.0), "Soft Normal 70");
    assert_eq!([easy.at(3000.0), easy.at(4000.0)], ["Soft Normal + Soft Clap 70", "Soft Normal + Soft Clap 70"], "a new object gets its hit");
}

/// Every other hit has a clap, so a list that shifts by one object finds a change everywhere.
#[test]
fn as_many_objects_as_before_can_still_be_other_objects() {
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
    assert_eq!(kept(&easy.export(&refs(&source))), [0.0; 0]);
    assert_eq!([easy.at(5750.0), easy.at(6000.0)], ["Soft Normal 70", "Soft Normal + Soft Clap 70"]);
}

#[test]
fn a_new_offset_and_a_new_object_together_keep_the_changes() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    for (from, to) in [("100,100,1000,", "100,100,1012,"), ("100,100,2000,", "100,100,2012,"), ("100,100,3000,", "100,100,3012,")] {
        easy.edit(from, to);
    }
    let last = easy.line("100,100,3012,");
    easy.edit(&last, &format!("{last}\r\n100,100,4012,1,0,0:0:0:0:"));
    let source = map(SKIN, &["256,192,1012,1,8,0:0:0:0:", "256,192,2012,1,8,0:0:0:0:", "256,192,3012,1,8,0:0:0:0:", "256,192,4012,1,8,0:0:0:0:"]);
    assert_eq!(kept(&easy.export(&source)), [2012.0]);
    assert_eq!([easy.at(2012.0), easy.at(4012.0)], ["Soft Normal 70", "Soft Normal + Soft Clap 70"]);
}

/// The quieter hit at 2000 gives the next one a line of its own, which the moved object leaves.
#[test]
fn moving_an_object_is_no_change_of_its_sound() {
    let source = map(SKIN, &[CLAPS[0], "256,192,2000,1,8,0:0:0:40:", CLAPS[2]]);
    let mut easy = Easy::timed("0,500,4,2,0,70,1,0\r\n1995,-100,4,2,0,40,0,0\r\n2995,-100,4,2,0,70,0,0", &PLAIN);
    easy.export(&source);
    easy.edit("100,100,3000,", "100,100,2900,");
    assert!(easy.own().is_empty(), "{:?}", easy.own());
    // Its own change moves along.
    easy.edit("100,100,2900,1,8,", "100,100,2900,1,0,");
    let own = easy.own();
    assert_eq!(own.entries().map(|(spot, _)| spot).collect::<Vec<_>>(), [(2, 0)]);
}

#[test]
fn a_new_object_keeps_its_sound_where_no_hit_lands() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    let last = easy.line("100,100,3000,");
    easy.edit(&last, &format!("{last}\r\n100,100,4000,1,4,0:0:0:0:\r\n100,100,5000,1,4,0:0:0:0:"));
    let source = map(SKIN, &[CLAPS[0], CLAPS[1], CLAPS[2], "256,192,4000,1,8,0:0:0:0:"]);
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&source)), [5000.0]);
        assert_eq!([easy.at(4000.0), easy.at(5000.0)], ["Soft Normal + Soft Clap 70", "Soft Normal + Soft Finish 70"]);
    }
}

/// The section plays another sample number, which no single object shows.
#[test]
fn a_changed_sample_number_of_a_section_stays() {
    const SET: &str = "0,500,4,2,2,70,1,0";
    let mut easy = Easy::timed(SET, &PLAIN);
    let source = map(SET, &CLAPS);
    easy.export(&source);
    easy.edit(SET, "0,500,4,2,2,70,1,0\r\n1900,-100,4,2,3,70,0,0");
    let before = easy.file.to_bytes();
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&source)), [2000.0, 3000.0]);
        assert_eq!(easy.file.to_bytes(), before);
    }
}

/// The open difficulty takes its clap back, and the finish of the mapper stays without it.
#[test]
fn a_removed_hit_takes_its_own_sound_away_from_a_changed_object() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,12,");
    assert_eq!(kept(&easy.export(&map(SKIN, &[CLAPS[0], CLAPS[2]]))), [2000.0]);
    assert_eq!(easy.at(2000.0), "Soft Normal + Soft Finish 70");
}

/// One object has one set for its whistle, finish and clap. A mix would need a new sample, and could
/// end up as another clap.
#[test]
fn a_sound_that_needs_a_mix_beside_the_new_one_stays_alone() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &PLAIN));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,8,0:3:0:0:");
    let whistle = map(SKIN, &[CLAPS[0], "256,192,2000,1,2,0:0:0:0:", CLAPS[2]]);
    for _ in 0..2 {
        let plan = easy.export(&whistle);
        assert_eq!(kept(&plan), [2000.0]);
        assert!(plan.kept_changes[0].whole);
        assert_eq!(easy.line("100,100,2000,"), "100,100,2000,1,8,0:3:0:0:");
    }
}

#[test]
fn a_curve_takes_over_the_volume_and_leaves_the_sounds() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,0,0:0:0:35:");
    easy.edit(&easy.line("100,100,3000,"), "100,100,3000,1,8,0:0:0:35:");
    let own = easy.own().without_volumes();
    assert_eq!(own.entries().collect::<Vec<_>>(), [((1, 0), Parts::CLAP)]);
}

const SLIDER: &str = "100,100,1000,2,0,L|300:100,1,140,0|0,0:0|0:0,0:0:0:0:";

#[test]
fn slider_ends_and_the_slide_keep_their_own_changes() {
    let source = map(SKIN, &["256,192,1000,2,0,L|300:100,1,140,8|8,0:0|0:0,0:0:0:0:"]);
    let mut easy = Easy::new(&[SLIDER]);
    easy.export(&source);
    assert_eq!([easy.at(1000.0), easy.at(1500.0)], ["Soft Normal + Soft Clap 70", "Soft Normal + Soft Clap 70"]);
    // The end loses its clap and the slide gets a whistle.
    easy.edit(&easy.line("100,100,1000,"), "100,100,1000,2,2,L|300:100,1,140,8|0,0:0|0:0,0:0:0:0:");
    for _ in 0..3 {
        assert_eq!(kept(&easy.export(&source)), [1000.0, 1500.0]);
        assert_eq!([easy.at(1000.0), easy.at(1500.0)], ["Soft Normal + Soft Clap 70", "Soft Normal 70"]);
        assert!(hits(&easy.file).bodies()[0].whistle());
    }
}

/// A slider's start and its slide share a green line.
#[test]
fn a_quieter_slide_stays_when_the_start_changes_its_volume() {
    let mut easy = Easy::new(&[SLIDER]);
    easy.export(&map(SKIN, &["256,192,1000,1,8,0:0:0:0:"]));
    easy.edit("0,500,4,2,0,70,1,0", "0,500,4,2,0,70,1,0\r\n1006,-100,4,2,0,30,0,0\r\n1400,-100,4,2,0,70,0,0");
    for _ in 0..2 {
        easy.export(&map(SKIN, &["256,192,1000,1,8,0:0:0:55:"]));
        assert_eq!(easy.at(1000.0), "Soft Normal + Soft Clap 55");
        assert_eq!(hits(&easy.file).bodies()[0].volume(), 30);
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
}

#[test]
fn a_changed_hit_with_a_sound_file_stays_whole() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit(&easy.line("100,100,2000,"), "100,100,2000,1,0,0:0:0:0:kick.wav");
    let line = easy.line("100,100,2000,");
    for objects in [CLAPS, PLAIN, CLAPS] {
        assert_eq!(kept(&easy.export(&map(SKIN, &objects))), [2000.0]);
        assert_eq!(easy.line("100,100,2000,"), line);
    }
}

#[test]
fn the_first_export_can_keep_every_hitsound() {
    // A whistle, and a sample number, a volume and a set of its own. The section's number is none.
    let own = ["100,100,1000,1,2,0:0:0:0:", "100,100,3000,1,0,0:0:3:0:", "100,100,4000,1,0,0:0:0:40:", "100,100,5000,1,0,3:0:0:0:"];
    let mut easy = Easy::timed("0,500,4,2,2,70,1,0", &[own[0], PLAIN[1], own[1], own[2], own[3]]);
    let all = OwnChanges::all_hitsounds(&easy.file, &[], &|| false).unwrap();
    assert_eq!(all.entries().map(|((object, _), _)| object).collect::<Vec<_>>(), [0, 2, 3, 4]);
    // As if nothing had changed since an Export that left them all as they are.
    easy.last = Some((easy.file.clone(), all));
    let source = map("0,500,4,2,2,70,1,0", &[CLAPS[0], CLAPS[1], CLAPS[2], "256,192,4000,1,8,0:0:0:0:", "256,192,5000,1,8,0:0:0:0:"]);
    for _ in 0..2 {
        assert_eq!(kept(&easy.export(&source)), [1000.0, 3000.0, 4000.0, 5000.0]);
        for line in own {
            assert_eq!(easy.line(&line[..13]), line);
        }
        assert_eq!(easy.at(2000.0), "Soft Normal + Soft Clap 70");
    }
}

#[test]
fn a_forgotten_change_gets_the_exports_sound() {
    let mut easy = Easy::new(&PLAIN);
    easy.export(&map(SKIN, &CLAPS));
    easy.edit("100,100,1000,1,8,", "100,100,1000,1,0,");
    easy.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    let plan = easy.export(&map(SKIN, &CLAPS));
    assert!(matches!(plan.kept_changes[1].place, Place::Circle(_)));
    let (last, mut own) = easy.last.take().unwrap();
    own.forget(&easy.file, &BTreeSet::from([plan.kept_changes[1].key]));
    easy.last = Some((last, own));
    assert_eq!(kept(&easy.export(&map(SKIN, &CLAPS))), [1000.0]);
    assert_eq!([easy.at(1000.0), easy.at(2000.0)], ["Soft Normal 70", "Soft Normal + Soft Clap 70"]);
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
        let own = OwnChanges::since(&last, &OwnChanges::default(), &now, &[], &|| false).unwrap();
        println!("offset {offset}: {:?}", start.elapsed());
        assert_eq!(own.entries().map(|(spot, _)| spot).collect::<Vec<_>>(), [(2500, 0)]);
    }
}
