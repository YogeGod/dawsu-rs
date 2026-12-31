//! Export the rest (owner, 2026-12-22): a hit that does not fit keeps the sound the difficulty has,
//! a difficulty that cannot take hits is skipped, and everything else is written.

use super::*;
use crate::output::HitCounts;
use dawsu_foundation::safe_write::write_new;
use dawsu_hitsounding::copy::MomentOutcome;

/// A difficulty of `objects` under `timing`, with one beat of 500 ms as 100 osu! pixels.
pub(super) fn difficulty(mode: u8, version: &str, timing: &str, objects: &[&str]) -> String {
    format!(
        "osu file format v14\n\n[General]\nMode:{mode}\nSampleSet: Soft\n\n[Metadata]\nTitle:Title\nArtist:Artist\nCreator:Mapper\nVersion:{version}\n\n[Difficulty]\nCircleSize:4\nSliderMultiplier:1\nSliderTickRate:1\n\n[Events]\n\n[TimingPoints]\n{timing}\n\n[HitObjects]\n{}\n",
        objects.join("\n")
    )
}

pub(super) const SKIN: &str = "0,500,4,2,0,70,1,0";
/// Skin sounds need a green line under custom index 2, and the mapper's own line at 3005 ms sits
/// where osu! reads the hit at 3000.
const CROWDED: &str = "0,500,4,2,2,70,1,0\n3005,-100,4,2,2,70,0,0";

pub(super) struct Set {
    pub(super) scratch: Scratch,
    pub(super) app: Application,
    pub(super) targets: Vec<PathBuf>,
}

/// Opens `source` beside `targets` (file stem and text), with a sound for each name in `sounds`.
pub(super) fn set(name: &str, source: &str, targets: &[(&str, String)], sounds: &[&str]) -> Set {
    let scratch = Scratch::new(name);
    let write = |file: &str, bytes: &[u8]| {
        let path = scratch.path(file);
        write_new(&path, bytes).unwrap();
        path.canonicalize().unwrap()
    };
    for (i, sound) in sounds.iter().enumerate() {
        write(sound, &dawsu_export::mixdown::encode_wav16(&[0.125 * (i + 1) as f32; 4096]).unwrap());
    }
    let targets = targets.iter().map(|(stem, text)| write(&format!("{stem}.osu"), text.as_bytes())).collect();
    let app = opened(&write("source.osu", source.as_bytes()));
    Set { scratch, app, targets }
}

impl Set {
    /// Makes a sound file unreadable.
    fn damage(&self, name: &str) {
        write_new(&self.scratch.path(name), b"not a sound").unwrap();
    }

    pub(super) fn text(&self, target: usize) -> String {
        std::fs::read_to_string(&self.targets[target]).unwrap()
    }

    pub(super) fn preview(&mut self) -> u64 {
        self.preview_with(ExportOptions { targets: self.targets.clone(), ..ExportOptions::default() })
    }

    pub(super) fn preview_with(&mut self, options: ExportOptions) -> u64 {
        let id = self.app.request_export_preview(options).unwrap();
        wait_preview(&mut self.app);
        id
    }

    pub(super) fn plan(&self) -> &output::WritePlan {
        let status = self.app.export_status();
        assert_eq!(status.error, None, "{:?}", problem_parts(status.problems));
        let plan = &status.preview.expect("a finished preview").plan;
        assert!(plan.verification.passed, "{:?}", plan.verification.first_error);
        plan
    }

    pub(super) fn counts(&self) -> Vec<HitCounts> {
        self.plan().hit_counts().into_iter().map(|(_, counts)| counts).collect()
    }

    /// The times of the listed hits that keep their sound.
    fn listed(&self) -> Vec<f64> {
        self.app.export_status().problems.iter().map(|problem| problem.time).collect()
    }

    pub(super) fn write(&mut self, id: u64) {
        self.app.run_export(id).unwrap();
        wait_main(&mut self.app);
        assert_eq!(self.app.export_status().write_error, None);
        assert!(self.app.shell.error.is_none(), "{:?}", self.app.shell.error);
    }
}

pub(super) fn line<'t>(text: &'t str, start: &str) -> &'t str {
    text.lines().find(|line| line.starts_with(start)).unwrap_or_else(|| panic!("no line {start} in {text}"))
}

fn fits(written: usize) -> HitCounts {
    HitCounts { written, ..HitCounts::default() }
}

#[test]
fn a_hit_without_room_keeps_its_sound_and_the_rest_is_written() {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,8,0:0:0:0:", "256,192,3000,1,8,0:0:0:0:", "256,192,4000,1,8,0:0:0:0:"]);
    let target = difficulty(0, "Hard", CROWDED, &["100,100,1000,1,0,0:0:0:0:", "100,100,3000,1,2,0:0:0:0:", "100,100,4000,1,0,0:0:0:0:"]);
    let mut set = set("export-left-out", &source, &[("hard", target.clone())], &[]);
    let id = set.preview();
    assert_eq!(set.counts(), [HitCounts { left_out: 1, ..fits(2) }]);
    assert_eq!(set.listed(), [3000.0]);
    set.write(id);
    let written = set.text(0);
    assert_eq!(line(&written, "100,100,3000,"), line(&target, "100,100,3000,"), "byte for byte");
    for hit in ["100,100,1000,", "100,100,4000,"] {
        assert_eq!(line(&written, hit).split(',').nth(4), Some("8"), "{written}");
    }

    // A second Export changes nothing.
    let id = set.preview();
    assert_eq!(set.counts(), [HitCounts { left_out: 1, ..fits(2) }]);
    set.write(id);
    assert_eq!(set.text(0), written);
}

/// The check compares a left-out hit with what the difficulty played before.
#[test]
fn a_changed_left_out_hit_fails_the_check() {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,8,0:0:0:0:", "256,192,3000,1,8,0:0:0:0:"]);
    let target = difficulty(0, "Hard", CROWDED, &["100,100,1000,1,0,0:0:0:0:", "100,100,3000,1,2,0:0:0:0:"]);
    let mut set = set("export-left-out-check", &source, &[("hard", target)], &[]);
    set.preview();
    set.plan();
    let snapshot = output::Source::from_document(set.app.doc_session.document.as_ref().unwrap());
    let plan = &mut set.app.save_export.export.preview.as_mut().unwrap().plan;
    let changed = String::from_utf8(plan.files[0].file.to_bytes()).unwrap().replace("100,100,3000,1,2,", "100,100,3000,1,4,");
    plan.files[0].replace_file(dawsu_osu_format::OsuFile::read(changed.into_bytes()).file);
    let checked = plan.verify_and_finalize(&snapshot, &Default::default(), false);
    assert!(!checked.passed);
    assert_eq!(checked.files[0].failure_time_ms, Some(3000.0));
}

/// Two sounds at two volumes need a mix, and a mix on a slider's end needs a green line. The
/// mapper's line at 1505 ms leaves no room for it, which shows only once the mix is placed.
fn crowded_slider_end(name: &str) -> Set {
    let hits =
        ["256,192,1000,1,4,2:2:0:70:", "256,192,1500,1,0,2:0:3:40:", "300,192,1500,1,0,3:0:4:80:", "256,192,2500,1,0,2:0:3:40:", "300,192,2500,1,0,3:0:4:80:"];
    let source = difficulty(0, "HS", SKIN, &hits);
    let timing = "0,500,4,2,0,70,1,0\n1505,-100,4,2,0,55,0,0";
    let target = difficulty(0, "Hard", timing, &["100,100,1000,2,0,L|200:100,1,100,0|2,2:0|2:0,2:0:0:0:", "100,100,2500,1,0,0:0:0:0:"]);
    set(name, &source, &[("hard", target)], &["soft-hitnormal3.wav", "drum-hitnormal4.wav"])
}

#[test]
fn a_mix_without_room_is_left_out_and_leaves_no_file() {
    let mut set = crowded_slider_end("export-mix-no-room");
    let before = set.text(0);
    let id = set.preview();
    assert_eq!(set.counts(), [HitCounts { left_out: 2, ..fits(3) }], "two hits are meant for the slider's end");
    assert_eq!(set.listed(), [1500.0]);
    let names: Vec<_> = set.plan().mix_paths().map(|path| path.file_name().unwrap().to_owned()).collect();
    assert_eq!(names.len(), 1, "only the circle's mix: {names:?}");
    set.write(id);
    let slider = |text: &str| line(text, "100,100,1000,").split(',').map(str::to_owned).collect::<Vec<_>>();
    let (before, after) = (slider(&before), slider(&set.text(0)));
    assert_eq!(after[8], "4|2", "the start has its finish, the end keeps its whistle");
    assert_eq!(after[9].split('|').nth(1), before[9].split('|').nth(1));
    let sounds = std::fs::read_dir(set.scratch.path("")).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|e| e == "wav")).count();
    assert_eq!(sounds, 3, "the two sounds of the mapset and one mix");
}

/// A left-out hit can play the skin through a number that has no file. No new file may take it.
#[test]
fn no_new_file_takes_the_number_a_left_out_hit_plays_the_skin_with() {
    // Export's own numbers start at 100, and the skin whistle at 3000 plays through 100.
    let hits = ["256,192,1000,1,0,2:0:3:40:", "300,192,1000,1,8,3:0:4:80:", "256,192,3000,1,8,0:0:0:0:"];
    let source = difficulty(0, "HS", SKIN, &hits);
    let timing = "0,500,4,2,100,70,1,0\n3005,-100,4,2,100,70,0,0";
    let target = difficulty(0, "Hard", timing, &["100,100,1000,1,0,0:0:0:0:", "100,100,3000,1,2,0:0:0:0:"]);
    let mut set = set("export-left-out-number", &source, &[("hard", target)], &["soft-hitnormal3.wav", "drum-hitclap4.wav"]);
    set.preview();
    assert_eq!(set.listed(), [3000.0]);
    let names: Vec<_> = set.plan().mix_paths().map(|path| path.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert!(!names.is_empty() && names.iter().all(|name| !name.ends_with("100.wav")), "{names:?}");
}

#[test]
fn a_hit_whose_sound_file_is_gone_is_left_out() {
    let hits = ["256,192,1000,1,0,2:0:3:40:", "300,192,1000,1,0,3:0:4:80:", "256,192,2000,1,8,0:0:0:0:"];
    let target = difficulty(0, "Hard", SKIN, &["100,100,1000,1,2,0:0:0:0:", "100,100,2000,1,0,0:0:0:0:"]);
    let sounds = ["soft-hitnormal3.wav", "drum-hitnormal4.wav"];
    let mut set = set("export-sound-gone", &difficulty(0, "HS", SKIN, &hits), &[("hard", target.clone())], &sounds);
    set.damage("drum-hitnormal4.wav");
    let id = set.preview();
    assert_eq!(set.counts(), [HitCounts { left_out: 2, ..fits(1) }]);
    let problems = set.app.export_status().problems;
    assert_eq!(problems.len(), 1);
    assert!(problems[0].message.contains("drum-hitnormal4"), "{}", problems[0].message);
    set.write(id);
    assert_eq!(line(&set.text(0), "100,100,1000,"), line(&target, "100,100,1000,"));
}

#[test]
fn a_difficulty_where_nothing_fits_says_so() {
    use crate::verdict::{NothingLandedReason, TargetVerdict};
    let source = difficulty(0, "HS", SKIN, &["256,192,3000,1,8,0:0:0:0:"]);
    let target = difficulty(0, "Hard", CROWDED, &["100,100,3000,1,2,0:0:0:0:"]);
    let mut set = set("export-nothing-fits", &source, &[("hard", target.clone())], &[]);
    let id = set.preview();
    assert_eq!(set.counts(), [HitCounts { left_out: 1, ..fits(0) }]);
    let verdicts: Vec<_> = set.plan().target_verdicts().into_iter().map(|(_, verdict)| verdict).collect();
    assert_eq!(verdicts, [TargetVerdict::NothingLanded(NothingLandedReason::NothingFits)]);
    set.write(id);
    assert_eq!(set.text(0), target);
}

/// An object without a source hit gets the source's plain hitnormal, which can lack room too.
#[test]
fn an_object_without_a_source_hit_is_counted_apart() {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,8,0:0:0:0:", "256,192,9000,1,8,0:0:0:0:"]);
    let target = difficulty(0, "Hard", CROWDED, &["100,100,1000,1,0,0:0:0:0:", "100,100,3000,1,2,0:0:0:0:"]);
    let mut set = set("export-left-out-other", &source, &[("hard", target)], &[]);
    set.preview();
    assert_eq!(set.counts(), [HitCounts { no_object: 1, others_left_out: 1, ..fits(1) }]);
}

#[test]
fn a_mania_difficulty_is_skipped_with_its_reason() {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,8,0:0:0:0:"]);
    let mania = difficulty(3, "4K", SKIN, &["64,192,1000,1,0,0:0:0:0:"]);
    let hard = difficulty(0, "Hard", SKIN, &["100,100,1000,1,0,0:0:0:0:"]);
    let mut set = set("export-skip-mania", &source, &[("mania", mania.clone()), ("hard", hard)], &[]);
    let id = set.preview();
    let plan = set.plan();
    assert_eq!(plan.files.iter().map(|file| &file.path).collect::<Vec<_>>(), [&set.targets[1]]);
    let [skipped] = plan.skipped.as_slice() else { panic!("{:?}", plan.skipped) };
    assert_eq!(skipped.path, set.targets[0]);
    assert!(skipped.reason.contains("osu!mania"), "{}", skipped.reason);
    set.write(id);
    assert_eq!(set.text(0), mania);
    assert_eq!(line(&set.text(1), "100,100,1000,").split(',').nth(4), Some("8"));
}

#[test]
fn only_a_mania_difficulty_leaves_nothing_to_export() {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,8,0:0:0:0:"]);
    let mut set = set("export-only-mania", &source, &[("mania", difficulty(3, "4K", SKIN, &["64,192,1000,1,0,0:0:0:0:"]))], &[]);
    set.preview();
    let status = set.app.export_status();
    assert!(status.preview.is_none());
    assert!(status.error.is_some_and(|error| error.contains("mania.osu") && error.contains("osu!mania")), "{:?}", status.error);
}

/// dawsu! cannot know which sample numbers a damaged difficulty uses, so nothing is written.
#[test]
fn a_damaged_difficulty_stops_the_export_and_is_named() {
    let hits = ["256,192,1000,1,0,2:0:3:40:", "300,192,1000,1,8,3:0:4:80:"];
    let target = difficulty(0, "Hard", SKIN, &["100,100,1000,1,0,0:0:0:0:"]);
    let damaged = difficulty(0, "Old", "0,not a number", &["100,100,1000,1,0,0:0:0:0:"]);
    let sounds = ["soft-hitnormal3.wav", "drum-hitclap4.wav"];
    let mut set = set("export-damaged", &difficulty(0, "HS", SKIN, &hits), &[("hard", target), ("old", damaged)], &sounds);
    let only_hard = ExportOptions { targets: set.targets[..1].to_vec(), ..ExportOptions::default() };
    set.preview_with(only_hard);
    let status = set.app.export_status();
    assert!(status.preview.is_none());
    assert!(status.error.is_some_and(|error| error.contains("old.osu")), "{:?}", status.error);
}

/// `[Hitsounds]` has only circles of its own, so a hit that does not fit gets no circle there.
#[test]
fn a_new_hitsound_difficulty_leaves_out_a_hit_that_does_not_fit() {
    // Two hitnormals at 3000 need a mix, and the file of one of them is gone.
    let hits = ["256,192,1000,1,8,0:0:0:0:", "256,192,3000,1,0,2:0:3:40:", "300,192,3000,1,0,3:0:4:80:"];
    let hard = difficulty(0, "Hard", SKIN, &["100,100,1000,1,0,0:0:0:0:", "100,100,2000,1,0,0:0:0:0:"]);
    let sounds = ["soft-hitnormal3.wav", "drum-hitnormal4.wav"];
    let mut set = set("export-base-left-out", &difficulty(0, "HS", SKIN, &hits), &[("hard", hard)], &sounds);
    set.damage("drum-hitnormal4.wav");
    let id = set.preview_with(ExportOptions { targets: set.targets.clone(), base: true, ..ExportOptions::default() });
    let plan = set.plan();
    let base = plan.generated_file().unwrap().to_path_buf();
    let counts = plan.hit_counts();
    assert_eq!(counts, [(base.clone(), HitCounts { left_out: 2, ..fits(1) }), (set.targets[0].clone(), HitCounts { no_object: 2, ..fits(1) })]);
    // It never had a sound there, so none is kept.
    assert_eq!(output::Exported::of(plan, 0).notes(), ["2 of 4 hits.", "2 are not in [Hitsounds]."]);
    let (_, moments) = plan.moments.iter().find(|(path, _)| *path == base).unwrap();
    assert!(matches!(moments[1].outcome, MomentOutcome::DoesNotFit { target_time, .. } if target_time.ms() == 3000.0), "{moments:?}");
    set.write(id);
    let written = std::fs::read_to_string(&base).unwrap();
    assert!(written.contains("256,192,1000,1,8,") && !written.contains("256,192,3000,"), "{written}");
    assert_eq!(line(&set.text(0), "100,100,1000,").split(',').nth(4), Some("8"));
}

/// The mixer finds a sound the open difficulty does not have in the target, so nothing is missing.
#[test]
fn a_hitnormal_only_the_target_has_is_mixed() {
    let source = difficulty(0, "HS", "0,500,4,1,0,70,1,0", &["256,192,1000,1,0,0:0:0:0:"]).replace("SampleSet: Soft", "SampleSet: Normal");
    let hard = difficulty(0, "Hard", SKIN, &["100,100,1000,1,0,0:0:0:0:"]);
    let mut set = set("export-target-sound", &source, &[("hard", hard)], &[]);
    let soft = |sound| SampleIdentity::Standard {
        set: dawsu_foundation::SampleSet::Soft,
        sound: dawsu_foundation::Sound::Hit(sound),
        index: dawsu_foundation::CustomIndex::new(0),
    };
    set.app.doc_session.document.as_mut().unwrap().composer.apply("Clap", |hits| {
        hits.set_moment_state(dawsu_hitsounding::MomentId(0), 70, [(soft(dawsu_foundation::Hitsound::Clap), 40)]);
    });
    set.preview();
    assert_eq!(set.counts(), [fits(1)], "{:?}", set.listed());
}

/// A lone custom clap needs a blank hitnormal beside it and no mix, so nothing has to read it.
#[test]
fn a_sound_dawsu_cannot_read_is_still_exported_beside_a_blank() {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,0,0:0:0:0:", "256,192,2000,1,0,0:0:0:0:"]);
    let hard = difficulty(0, "Hard", SKIN, &["100,100,1000,1,0,0:0:0:0:", "100,100,2000,1,0,0:0:0:0:"]);
    let mut set = set("export-unread-blank", &source, &[("hard", hard)], &["soft-hitclap5.wav", "drum-hitclap6.wav"]);
    let lane = |name| dawsu_hitsounding::rules::read_sample_file_name(name).unwrap();
    set.app.doc_session.document.as_mut().unwrap().composer.apply("Claps", |hits| {
        hits.set_moment_state(dawsu_hitsounding::MomentId(0), 70, [(lane("soft-hitclap5.wav"), 70)]);
        // Two sounds of different numbers: this one needs a mix of both.
        hits.set_moment_state(dawsu_hitsounding::MomentId(1), 70, [(lane("soft-hitclap5.wav"), 70), (lane("drum-hitclap6.wav"), 70)]);
    });
    set.damage("soft-hitclap5.wav");
    set.preview();
    assert_eq!((set.counts(), set.listed()), (vec![HitCounts { left_out: 1, ..fits(1) }], vec![2000.0]));
}

/// The check compares every hit without a mix with what was drawn, also when others have one: a
/// green line that changes a left-out neighbour is found.
#[test]
fn a_wrong_volume_beside_a_mix_fails_the_check() {
    let hits = ["256,192,1000,1,0,2:0:3:40:", "300,192,1000,1,8,3:0:4:80:", "256,192,3000,1,8,0:0:0:0:"];
    let target = difficulty(0, "Hard", CROWDED, &["100,100,1000,1,0,0:0:0:0:", "100,100,3000,1,2,0:0:0:0:"]);
    let mut set = set("export-mix-neighbour", &difficulty(0, "HS", SKIN, &hits), &[("hard", target)], &["soft-hitnormal3.wav", "drum-hitclap4.wav"]);
    set.preview();
    assert_eq!(set.counts(), [HitCounts { left_out: 1, ..fits(2) }]);
    assert!(!set.plan().mixes.is_empty());
    let snapshot = output::Source::from_document(set.app.doc_session.document.as_ref().unwrap());
    let plan = &mut set.app.save_export.export.preview.as_mut().unwrap().plan;
    let text = String::from_utf8(plan.files[0].file.to_bytes()).unwrap();
    assert_eq!(text.matches("3005,-100,4,2,2,70,0,0").count(), 1, "{text}");
    plan.files[0].replace_file(dawsu_osu_format::OsuFile::read(text.replace("3005,-100,4,2,2,70,0,0", "3005,-100,4,2,2,50,0,0").into_bytes()).file);
    let checked = plan.verify_and_finalize(&snapshot, &Default::default(), false);
    assert!(!checked.passed);
    assert_eq!(checked.files[0].failure_time_ms, Some(3000.0));
}

/// Under Later one wins the earlier hit gives way. It is not one the difficulty gets.
#[test]
fn a_hit_that_gave_way_is_not_counted_as_written() {
    let source =
        difficulty(0, "HS", SKIN, &["256,192,998,1,8,0:0:0:0:", "256,192,1002,1,2,0:0:0:0:", "256,192,2998,1,8,0:0:0:0:", "256,192,3002,1,8,0:0:0:0:"]);
    let target = difficulty(0, "Hard", CROWDED, &["100,100,1000,1,0,0:0:0:0:", "100,100,3000,1,2,0:0:0:0:"]);
    let mut set = set("export-later-wins", &source, &[("hard", target)], &[]);
    let copy = dawsu_hitsounding::copy::CopyOptions {
        collision_policy: dawsu_hitsounding::copy::CopyCollisionPolicy::LaterWins,
        ..dawsu_hitsounding::copy::CopyOptions::default()
    };
    set.preview_with(ExportOptions { targets: set.targets.clone(), copy, ..ExportOptions::default() });
    assert_eq!(set.counts(), [HitCounts { replaced: 1, left_out: 2, ..fits(1) }]);
}
