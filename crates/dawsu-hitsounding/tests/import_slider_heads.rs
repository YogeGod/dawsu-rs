//! Import master hitsounds at slider heads (owner, 2026-12-11): when a slider head takes the
//! master's custom index and its body follows the head's volume, the one green line both read is
//! written at the head's index, as long as the body plays the same files at both indexes.

use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::integrity::{IntegrityOutcome, IntegrityReport, check, import_options};
use dawsu_hitsounding::{Compiled, Decompiled, Hitsounds, MomentId, Place, Placement, ProblemKind, SaveProblem, compile, decompile, verify_compiled_osu};
use dawsu_osu_format::OsuFile;

fn read(bytes: &[u8]) -> OsuFile {
    OsuFile::read(bytes.to_vec()).file
}

/// A soft map with one timing line at `index` and `volume`.
fn map(index: u32, volume: u32, objects: &str) -> OsuFile {
    read(format!(
        "osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,2,{index},{volume},1,0\r\n\r\n[HitObjects]\r\n{objects}\r\n"
    )
    .as_bytes())
}

/// A 714 ms slider at 1000 ms with one tick (1500 ms); `sound` is its hitsound field.
fn child(sound: u8) -> OsuFile {
    map(0, 60, &format!("100,100,1000,2,{sound},L|300:100,1,200"))
}

fn dec(file: &OsuFile, folder: &[String]) -> Hitsounds {
    match decompile(file, folder, &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => panic!("{other:?}"),
    }
}

fn comp(file: &OsuFile, h: &Hitsounds) -> (OsuFile, Vec<SaveProblem>) {
    match compile(file, h, Placement::GreenLines, &|| false, &mut |_, _| {}) {
        Compiled::Done { file, problems } => (file, problems),
        Compiled::Cancelled => panic!("cancelled"),
    }
}

fn lane(sound: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
}

fn head(h: &Hitsounds) -> MomentId {
    MomentId(h.moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: 0, .. })).unwrap())
}

/// What Import does to the child's slider: the head takes the master's index-1 hitnormal and clap
/// at 50 %, and the body follows the head's volume (copy.rs, "body follows head").
fn imported(file: &OsuFile, folder: &[String]) -> Hitsounds {
    let mut h = dec(file, folder);
    h.set_body_volume(0, 50);
    let head = head(&h);
    h.set_moment_state(head, 50, [(lane(Hitsound::Normal, 1), 50), (lane(Hitsound::Clap, 1), 50)]);
    h
}

fn body_blocked(problems: &[SaveProblem]) -> bool {
    problems.iter().any(|p| p.kind == ProblemKind::BodyVolumeNeedsHead)
}

#[test]
fn a_slider_head_taking_a_new_index_saves_with_its_body_on_one_green_line() {
    let file = child(0);
    let h = imported(&file, &[]);
    let (out, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");

    let summary = out.change_summary();
    // The slider's own line takes the head's clap (edge sounds); the rest is two green lines.
    assert_eq!((summary.green_lines_added, summary.hit_objects_changed, summary.red_lines_changed, summary.green_lines_removed), (2, 1, 0, 0), "{summary:?}");
    let added: Vec<&str> = summary.lines.iter().filter_map(|l| l.2.as_deref()).collect();
    assert_eq!(added[0], "1000,-100,4,2,1,50,0,0", "the head's index and volume, read by the head and the body: {added:?}");
    assert!(added[1].ends_with(",-100,4,2,0,60,0,0"), "the old index and volume come back after the body: {added:?}");
    assert_eq!(added[2], "100,100,1000,2,0,L|300:100,1,200,8|0", "{added:?}");
    // Untouched lines stay byte-identical: only the slider's own line changes.
    let (before, after) = (String::from_utf8(file.to_bytes()).unwrap(), String::from_utf8(out.to_bytes()).unwrap());
    let removed: Vec<&str> = before.lines().filter(|l| !after.lines().any(|a| a == *l)).collect();
    assert_eq!(removed, vec!["100,100,1000,2,0,L|300:100,1,200"]);

    let reread = dec(&read(&out.to_bytes()), &[]);
    let head = reread.moment(head(&reread));
    assert_eq!(head.hits().cloned().collect::<Vec<_>>(), vec![lane(Hitsound::Normal, 1), lane(Hitsound::Clap, 1)]);
    assert_eq!(head.volume(), 50);
    assert_eq!(reread.bodies()[0].volume(), 50);
    let tail = reread.moments().iter().find(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).unwrap();
    assert_eq!((tail.volume(), tail.hits().cloned().collect::<Vec<_>>()), (60, vec![lane(Hitsound::Normal, 0)]), "the tail keeps its sound");
    verify_compiled_osu(&out.to_bytes(), &h, &[]).expect("Save's read-back accepts the body's slide at the head's index: it plays the same file");
    // With a slide file at index 1 the same bytes play another slide: the read-back still stops it.
    let mismatch = verify_compiled_osu(&out.to_bytes(), &h, &["soft-sliderslide.wav".to_string()]).unwrap_err();
    assert!(mismatch.detail.contains("slider slide"), "{mismatch}");
}

#[test]
fn a_slide_file_at_the_head_s_index_keeps_the_body_volume_refused() {
    // soft-sliderslide.wav plays at index 1 but not at index 0: moving the body would change it.
    let folder = vec!["soft-sliderslide.wav".to_string()];
    let file = child(0);
    let (out, problems) = comp(&file, &imported(&file, &folder));
    assert!(body_blocked(&problems), "{problems:?}");
    assert_eq!(out.change_summary().green_lines_added, 0, "the head keeps its line too");
}

#[test]
fn a_tick_file_at_the_head_s_index_keeps_the_body_volume_refused() {
    let folder = vec!["soft-slidertick.wav".to_string()];
    let file = child(0);
    let (_, problems) = comp(&file, &imported(&file, &folder));
    assert!(body_blocked(&problems), "the tick reads the body's index: {problems:?}");
}

#[test]
fn a_whistle_file_at_the_head_s_index_refuses_only_when_the_body_whistles() {
    let folder = vec!["soft-sliderwhistle.wav".to_string()];
    let whistling = child(2);
    let mut h = imported(&whistling, &folder);
    let head = head(&h);
    h.set_moment_state(head, 50, [(lane(Hitsound::Normal, 1), 50), (lane(Hitsound::Whistle, 1), 50)]);
    let (_, problems) = comp(&whistling, &h);
    assert!(body_blocked(&problems), "{problems:?}");

    let quiet = child(0);
    let (_, problems) = comp(&quiet, &imported(&quiet, &folder));
    assert!(problems.is_empty(), "the slider whistle does not play, so its file does not matter: {problems:?}");
}

#[test]
fn a_head_whose_own_entry_holds_an_index_stays_refused() {
    // The head's edge entry holds index 2 itself; a green line cannot change it.
    let file = map(0, 60, "100,100,1000,2,0,L|300:100,1,200,0|0,0:0:2:0|0:0,0:0:0:0:");
    let (_, problems) = comp(&file, &imported(&file, &[]));
    assert!(body_blocked(&problems), "{problems:?}");
}

fn report(master: &OsuFile, child: &OsuFile, folder: &[String]) -> IntegrityReport {
    match check(&dec(master, folder), master, child, folder, &import_options(), &|| false) {
        IntegrityOutcome::Report(r) => r,
        other => panic!("{other:?}"),
    }
}

#[test]
fn import_can_run_on_a_child_whose_slider_head_sits_on_another_index() {
    // The recipe from the real mapsets: master line index 1 at 50 %, child line index 0 at 60 %,
    // a master clap on the child's slider head.
    let master = map(1, 50, "100,100,1000,1,8,0:0:0:0:");
    let r = report(&master, &child(0), &[]);
    assert_eq!(r.blocking, 0, "{r:?}");
    assert!(r.missing > 0 && r.import_would_change(), "{r:?}");
}

#[test]
fn a_blocked_slider_head_is_counted_as_one_slider_head() {
    let master = map(1, 50, "100,100,1000,1,8,0:0:0:0:");
    let folder = vec!["soft-sliderslide.wav".to_string()];
    let r = report(&master, &child(0), &folder);
    assert_eq!((r.blocking, r.blocking_slider_heads), (1, 1), "one slider, its head and body counted once: {r:?}");
    assert!(!r.import_would_change());
}
