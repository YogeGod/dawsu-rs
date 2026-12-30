//! A cycle Export never changes a sound outside its range, in any difficulty of the mapset.

use super::*;
use crate::output::{OwnHits, Source, copy};
use dawsu_foundation::safe_write::write_new;
use dawsu_hitsounding::copy::CopyOptions;
use dawsu_test_support::Scratch;

const RANGE: Range = (2000.0, 3000.0);
const PLAIN: &str = "100,100,1000,1,0,0:0:0:0:\n100,100,2000,1,0,0:0:0:0:\n100,100,3000,1,0,0:0:0:0:";
const CLAPS: &str = "256,192,1000,1,8,0:0:0:0:\n256,192,2000,1,8,0:0:0:0:\n256,192,3000,1,8,0:0:0:0:";
/// One hit in the range that plays number 5, and one after it that does too.
const FIVES: &str = "100,100,2000,1,8,2:2:5:70:\n100,100,3000,1,8,2:2:5:70:";
const LINE: &str = "0,500,4,2,0,70,1,0";

fn map(mode: u8, version: &str, events: &str, timing: &str, objects: &str) -> String {
    format!(
        "osu file format v14\n\n[General]\nMode:{mode}\nSampleSet: Soft\n\n[Metadata]\nVersion:{version}\n\n[Difficulty]\nSliderMultiplier:1\nSliderTickRate:1\n\n[Events]\n{events}\n\n[TimingPoints]\n{timing}\n\n[HitObjects]\n{objects}\n"
    )
}

fn plain(objects: &str) -> String {
    map(0, "Easy", "", LINE, objects)
}

fn wave(level: i16) -> Vec<u8> {
    dawsu_test_support::wav16(48_000, 1, &[level; 64])
}

struct Set {
    scratch: Scratch,
    source: Source,
    target: PathBuf,
}

/// A mapset with the claps open, `target` to export into, and `files` beside them.
fn set(name: &str, target: &str, files: &[(&str, Vec<u8>)]) -> Set {
    let scratch = Scratch::new(name);
    let write = |name: &str, bytes: &[u8]| {
        write_new(&scratch.path(name), bytes).unwrap();
        scratch.path(name).canonicalize().unwrap()
    };
    files.iter().for_each(|(name, bytes)| drop(write(name, bytes)));
    let target = write("easy.osu", target.as_bytes());
    let source = write("hs.osu", map(0, "HS", "", LINE, CLAPS).as_bytes());
    let source = Source::from_document(&crate::Document::read(&source).unwrap());
    Set { scratch, source, target }
}

impl Set {
    fn section(&self) -> WritePlan {
        copy(&self.source, std::slice::from_ref(&self.target), &CopyOptions { range: Some(RANGE), ..CopyOptions::default() }, &|| false).unwrap()
    }

    /// A plan for the range that would write `text` instead of what it found.
    fn plan(&self, text: &str) -> WritePlan {
        let mut plan = self.section();
        (plan.mixes, plan.pending) = Default::default();
        plan.files[0].replace_file(OsuFile::from_bytes(text.as_bytes().to_vec()));
        plan
    }

    fn mix(&self, name: &str, bytes: Vec<u8>, overwrite: bool) -> StagedMix {
        StagedMix::pending_with_overwrite(self.target.parent().unwrap(), name, bytes, overwrite)
    }

    /// Every way to write refuses `plan` and leaves the difficulty alone.
    fn refused(&self, plan: &WritePlan, why: &str) {
        let before = std::fs::read(&self.target).unwrap();
        let error = plan.verify_cycle(&[]).expect_err(why);
        assert!(error.contains(why), "{error}");
        assert!(!error.contains(r"\\?\"), "{error}");
        for isolated in [true, false] {
            assert_eq!(plan.verify_planned_files_for_export(isolated).unwrap_err(), error);
        }
        assert_eq!(plan.apply(&self.scratch.path("backups"), &|| false).unwrap_err(), error);
        assert_eq!(std::fs::read(&self.target).unwrap(), before);
    }
}

#[test]
fn lazer_layers_a_clap_on_the_named_circle_at_the_excluded_end() {
    let text = plain("100,100,2000,1,8,2:2:2:70:\n100,100,3000,1,8,2:2:2:70:rim.wav");
    let set = set("cycle-lazer-named", &text, &[("soft-hitclap2.wav", wave(100)), ("rim.wav", wave(200))]);
    let mut plan = set.plan(&text);
    plan.pending.push(set.mix("soft-hitclap2.wav", wave(300), true));
    set.refused(&plan, "3000 ms");
}

#[test]
fn the_section_is_written_and_the_end_marker_belongs_to_the_next_one() {
    let set = set("cycle-guard-section", &plain(PLAIN), &[]);
    let plan = set.section();
    assert_eq!(plan.cycle, Some(RANGE));
    assert_eq!(plan.verify_cycle(&[]), Ok(()));
    plan.apply(&set.scratch.path("backups"), &|| false).unwrap();
    let text = std::fs::read_to_string(&set.target).unwrap();
    let kinds: Vec<_> = text.lines().filter_map(|line| line.strip_prefix("100,100,")?.split(',').nth(2)).collect();
    assert_eq!(kinds, ["0", "8", "0"]);
}

#[test]
fn a_hit_before_the_section_or_on_its_end_cannot_change() {
    let set = set("cycle-guard-tamper", &plain(PLAIN), &[]);
    for (ms, volume) in [(1000, 0), (3000, 0), (3000, 40)] {
        let changed = if volume == 0 { format!("100,100,{ms},1,8,0:0:0:0:") } else { format!("100,100,{ms},1,0,0:0:0:{volume}:") };
        let text = plain(PLAIN).replace(&format!("100,100,{ms},1,0,0:0:0:0:"), &changed);
        set.refused(&set.plan(&text), &format!("Easy at {ms} ms"));
    }
    let mut whole = set.plan(&plain(&PLAIN.replace(",1,0,", ",1,8,")));
    assert!(whole.verify_cycle(&[]).is_err());
    whole.cycle = None;
    assert_eq!(whole.verify_cycle(&[]), Ok(()), "the whole song has no outside");
}

/// The slider starts in the section, and its ticks and slide go on after it.
#[test]
fn a_timing_line_may_not_reach_what_plays_after_the_section() {
    let slider = "100,100,1500,2,0,L|900:100,1,800";
    let set = set("cycle-guard-lines", &plain(slider), &[("soft-sliderslide3.wav", wave(900))]);
    let with = |lines: &str| set.plan(&map(0, "Easy", "", &format!("{LINE}\n{lines}"), slider));
    // One line changes the rest of the slider; the second puts the first sound back in time.
    set.refused(&with("2100,-100,4,2,0,30,0,0"), "outside the cycle range");
    set.refused(&with("2100,-100,4,2,0,30,0,0\n3400,-100,4,2,0,70,0,0"), "Easy at 3000 ms");
    set.refused(&with("2100,-100,4,2,3,70,0,0"), "soft-sliderslide3");
    assert_eq!(with("2100,-100,4,2,3,30,0,0\n2900,-100,4,2,0,70,0,0").verify_cycle(&[]), Ok(()));
    // A timing line that changes the speed moves the end of the slider.
    assert!(with("1400,-50,4,2,0,70,0,0").verify_cycle(&[]).is_err());
}

/// The turn at 2500 needs a new sample, and the ticks from 3000 on follow it on the same slider.
#[test]
fn a_mix_on_a_turn_does_not_reach_the_ticks_after_the_section() {
    let slider = map(0, "Easy", "", "0,500,4,2,0,40,1,0", "100,100,1000,2,0,L|400:100,2,300");
    let files = [("soft-hitnormal3.wav", wave(100)), ("soft-hitclap3.wav", wave(200)), ("drum-hitclap4.wav", wave(300))];
    let mut set = set("cycle-guard-mixed-turn", &slider, &files);
    let hs = map(0, "HS", "", LINE, "256,192,2500,1,8,2:2:3:70:");
    write_new(&set.source.path, hs.as_bytes()).unwrap();
    set.source = Source::from_document(&crate::Document::read(&set.source.path).unwrap());
    let clap = dawsu_hitsounding::rules::read_sample_file_name("drum-hitclap4.wav").unwrap();
    set.source.hits.add_hit(dawsu_hitsounding::MomentId(0), clap);
    let plan = set.section();
    assert!(!plan.mixes.is_empty(), "the turn has a mix of its own");
    assert_eq!(plan.verify_cycle(&[]), Ok(()));
    let ticks = |file: &OsuFile| -> Vec<_> {
        let hits = hits_of(file, &plan.folder_listing_after_writes()).unwrap();
        hits.bodies()[0].tick_events().map(|(at, _, volume)| (at.ms(), volume)).collect()
    };
    assert_eq!(ticks(&plan.files[0].file), ticks(&OsuFile::from_bytes(slider.into_bytes())));
    plan.apply(&set.scratch.path("backups"), &|| false).unwrap();
}

/// Less than 10 ms of a long slide lies before the section, and still counts.
#[test]
fn a_short_part_of_a_slide_outside_counts() {
    let file = OsuFile::from_bytes(plain("100,100,1995,2,0,L|900:100,1,800").into_bytes());
    let parts: Vec<_> = slides(&hits_of(&file, &[]).unwrap(), Some(RANGE)).iter().map(|part| (part.from, part.to)).collect();
    assert_eq!(parts, [(1995.0, 2000.0), (3000.0, 5995.0)]);
}

#[test]
fn a_file_that_also_plays_outside_keeps_its_bytes() {
    let files = [("soft-hitclap5.wav", wave(100)), ("soft-hitnormal5.wav", wave(200))];
    let set = set("cycle-guard-shared", &plain(FIVES), &files);
    let with = |mix: StagedMix| {
        let mut plan = set.plan(&plain(FIVES));
        plan.mixes.push(mix);
        plan
    };
    set.refused(&with(set.mix("soft-hitclap5.wav", wave(300), true)), "soft-hitclap5.wav would also change Easy at 3000 ms");
    assert_eq!(with(set.mix("soft-hitclap5.wav", wave(100), true)).verify_cycle(&[]), Ok(()), "the same bytes");
    assert_eq!(with(set.mix("soft-hitclap6.wav", wave(300), false)).verify_cycle(&[]), Ok(()), "a number nobody plays");

    // osu! takes the .wav before an .ogg that is there already.
    let ogg = self::set("cycle-guard-ending", &plain(FIVES), &[("soft-hitclap5.ogg", wave(100)), files[1].clone()]);
    let mut plan = ogg.plan(&plain(FIVES));
    plan.mixes.push(ogg.mix("soft-hitclap5.wav", wave(300), false));
    ogg.refused(&plan, "soft-hitclap5.wav would also change");

    // Another number may stand for the same sound.
    let same =
        self::set("cycle-guard-same", &plain(FIVES), &[files.as_slice(), &[("soft-hitclap7.wav", wave(100)), ("soft-hitnormal7.wav", wave(200))]].concat());
    assert_eq!(same.plan(&plain(&FIVES.replace(":5:", ":7:"))).verify_cycle(&[]), Ok(()));
}

#[test]
fn a_replaced_sound_waits_for_the_save_of_the_open_difficulty() {
    let files = [("soft-hitclap5.wav", wave(100)), ("soft-hitnormal5.wav", wave(200))];
    let set = set("cycle-guard-pending", &plain(FIVES), &files);
    let mut plan = set.plan(&plain(FIVES));
    plan.pending.push(set.mix("soft-hitclap5.wav", wave(300), true));
    set.refused(&plan, "Save the open difficulty first");

    // Played only after the section, it is not part of this Export.
    let after = plain("100,100,2000,1,0,0:0:0:0:\n100,100,3000,1,8,2:2:5:70:");
    let mut set = self::set("cycle-guard-pending-after", &after, &files);
    let root = set.target.parent().unwrap().to_owned();
    let mut pending = Pending::for_mapset(&set.scratch.path("data"), &root);
    pending.replace_in_place("soft-hitclap5.wav", &wave(300)).unwrap();
    set.source.pending = pending;
    let plan = set.section();
    assert!(plan.pending.is_empty());
    assert_eq!(plan.verify_cycle(&[]), Ok(()));
}

/// A difficulty that is switched off has no part that may change, also one of another mode.
#[test]
fn the_other_difficulties_keep_every_sound() {
    let files = [("soft-hitclap5.wav", wave(100)), ("soft-hitnormal5.wav", wave(200))];
    let inside = "100,100,2000,1,8,2:2:5:70:";
    for (mode, objects) in [(0, inside), (3, inside)] {
        let other = map(mode, "Other", "", LINE, objects).into_bytes();
        let set = set(&format!("cycle-guard-other-{mode}"), &plain(inside), &[files.as_slice(), &[("other.osu", other)]].concat());
        let mut plan = set.plan(&plain(inside));
        assert_eq!(plan.verify_cycle(&[]), Ok(()));
        plan.mixes.push(set.mix("soft-hitclap5.wav", wave(300), true));
        set.refused(&plan, "soft-hitclap5.wav would also change Other");
    }
}

/// The hit after the section plays the skin, because an earlier Export left the copy out.
#[test]
fn a_default_copy_is_checked_before_and_after_the_choice() {
    let set = set("cycle-guard-copies", &plain(FIVES), &[("soft-hitnormal5.wav", wave(200))]);
    let mut plan = set.plan(&plain(FIVES));
    let mut held = set.mix("soft-hitclap5.wav", wave(300), false);
    held.default_copy = Some(crate::default_copies::Mark { sounds: Vec::new(), reason: None, kind: crate::default_copies::Kind::Hit });
    assert_eq!(plan.verify_cycle(&[]), Ok(()), "left out");
    let held = [held];
    assert!(plan.verify_cycle(&held).unwrap_err().contains("Leave it out under Default sound copies"));
    crate::default_copies::put_back(&mut plan, &held, &BTreeSet::from(["soft-hitclap5.wav".to_owned()]));
    set.refused(&plan, "Leave it out under Default sound copies");
}

#[test]
fn the_mixer_does_not_go_back_to_a_number_that_plays_the_skin_outside() {
    let set = set("cycle-guard-numbers", &plain(FIVES), &[("soft-hitnormal5.wav", wave(200))]);
    let root = set.target.parent().unwrap();
    let targets = std::slice::from_ref(&set.target);
    assert_eq!(taken_numbers(root, targets, RANGE).unwrap(), BTreeSet::from([5]));
    assert_eq!(taken_numbers(root, targets, (2000.0, 3001.0)).unwrap(), BTreeSet::new(), "nothing outside plays it");
    assert_eq!(taken_numbers(root, &[], RANGE).unwrap(), BTreeSet::from([5]), "all of a difficulty that is not written");
    let file = OsuFile::from_bytes(map(0, "Easy", "", "0,500,4,2,5,70,1,0\n2500,-100,4,2,6,70,0,0", FIVES).into_bytes());
    let left = OsuFile::from_bytes(without_numbers(&file, &BTreeSet::from([5])));
    assert!(left.hit_objects().is_empty());
    assert_eq!(left.timing_points().iter().map(|point| point.sample_index()).collect::<Vec<_>>(), [Some(0), Some(6)]);
}

#[test]
fn timed_sounds_outside_stay() {
    let events = "Sample,1000,0,\"boom.wav\",80\nSample,2500,0,\"boom.wav\",80";
    let text = map(0, "Easy", events, LINE, PLAIN);
    let set = set("cycle-guard-timed", &text, &[("boom.wav", wave(100))]);
    assert_eq!(set.plan(&text.replace("Sample,2500,0,\"boom.wav\",80", "")).verify_cycle(&[]), Ok(()));
    set.refused(&set.plan(&text.replace("Sample,1000,0,\"boom.wav\",80", "")), "Easy at 1000 ms");
    let mut plan = set.plan(&text);
    plan.mixes.push(set.mix("boom.wav", wave(300), true));
    set.refused(&plan, "boom.wav would also change Easy at 1000 ms");

    // A storyboard plays in each difficulty.
    let shared = [("boom.wav", wave(100)), ("a.osb", b"[Events]\nSample,1000,0,\"boom.wav\",80\n".to_vec())];
    let set = self::set("cycle-guard-storyboard", &plain(PLAIN), &shared);
    let mut plan = set.plan(&plain(PLAIN));
    plan.mixes.push(set.mix("boom.wav", wave(300), true));
    set.refused(&plan, "boom.wav would also change");
}

#[test]
fn a_difficulty_that_changed_since_the_check_is_refused_also_for_a_folder() {
    let set = set("cycle-guard-stale", &plain(PLAIN), &[]);
    let plan = set.section();
    write_new(&set.target, plain(CLAPS).as_bytes()).unwrap();
    assert!(plan.verify_planned_files_for_export(true).unwrap_err().contains("changed since the last check"));
}

#[test]
fn a_new_hitsound_difficulty_is_no_part_of_a_section() {
    let set = set("cycle-guard-base", &plain(PLAIN), &[]);
    let options = crate::ExportOptions {
        base: true,
        targets: vec![set.target.clone()],
        copy: CopyOptions { range: Some(RANGE), ..CopyOptions::default() },
        ..Default::default()
    };
    let config = crate::output::ExportConfig { defaults: Path::new(""), settings: None, projects: None, options: &options };
    let error = crate::output::export_report(&set.source, &config, &|| false, &mut Vec::new(), &mut |_, _| {}).err().expect("refused");
    assert!(error.contains("Choose Whole song"), "{error}");
}

#[test]
fn a_target_without_a_record_gets_none() {
    let set = set("cycle-guard-record", &plain(PLAIN), &[]);
    let mut plan = set.section();
    assert!(!plan.own[0].skip_record && !OwnHits::default().skip_record);
    assert_eq!(plan.records().unwrap().len(), 1);
    plan.own[0].skip_record = true;
    assert!(plan.records().unwrap().is_empty());
}
