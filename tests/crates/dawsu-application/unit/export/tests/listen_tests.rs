//! Listen in the Export window plays a difficulty as Export would write it, before anything is
//! written: its new mixes, blank hitnormals, pending files and the default copies the mapper chose.

use super::left_out_tests::{SKIN, Set, difficulty, set};
use super::*;
use dawsu_audio::{AudioClip, ScheduledSound, Shape};
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
use dawsu_hitsounding::MomentId;

const CIRCLE: &str = "100,100,1000,1,0,0:0:0:0:";

fn lane(set: SampleSet, role: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(role), index: CustomIndex::new(index) }
}

/// Every skin hit sound gets a clip of its own that no file has, so a sound that falls back to the
/// skin shows.
fn mark_skin(app: &mut Application) {
    let mut value = -0.5;
    for set in [SampleSet::Normal, SampleSet::Soft, SampleSet::Drum] {
        for role in [Hitsound::Normal, Hitsound::Whistle, Hitsound::Finish, Hitsound::Clap] {
            value -= 0.01;
            app.playback.samples.insert(lane(set, role, 0), Arc::new(AudioClip { samples: vec![value; 8], channels: 1, sample_rate: 48_000 }));
        }
    }
}

fn skin_clip(app: &Application, set: SampleSet, role: Hitsound) -> Vec<f32> {
    app.playback.samples[&lane(set, role, 0)].samples.clone()
}

fn sounds(app: &Application, target: &Path) -> Vec<ScheduledSound> {
    app.export_target_cues(target).unwrap().0
}

/// The samples up to the last one that is not silent. A blank file has none.
fn audible(clip: &AudioClip) -> &[f32] {
    let end = clip.samples.iter().rposition(|sample| *sample != 0.0).map_or(0, |last| last + 1);
    &clip.samples[..end]
}

#[derive(Debug, PartialEq)]
struct Heard {
    at_ms: f64,
    end_ms: Option<f64>,
    gain: f32,
    shape: Shape,
    /// Channels and sample rate, `None` for a blank.
    format: Option<(usize, u32)>,
    samples: Vec<f32>,
}

fn heard(app: &Application, target: &Path) -> Vec<Heard> {
    let one = |sound: ScheduledSound| {
        let samples = audible(&sound.clip).to_vec();
        let format = (!samples.is_empty()).then_some((sound.clip.channels, sound.clip.sample_rate));
        Heard { at_ms: sound.at_ms, end_ms: sound.end_ms, gain: sound.gain, shape: sound.shape, format, samples }
    };
    sounds(app, target).into_iter().map(one).collect()
}

/// Listen before the write equals Listen on the written difficulty. Gives back what it plays.
fn same_after_the_write(app: &mut Application, target: &Path) -> Vec<Heard> {
    let bytes = std::fs::read(target).unwrap();
    let before = heard(app, target);
    assert!(!before.is_empty());
    assert_eq!(std::fs::read(target).unwrap(), bytes, "Listen writes nothing");
    let id = app.export_status().preview.expect("a finished preview").id;
    app.run_export(id).unwrap();
    wait_main(app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(app.export_status().write_error, None);
    assert!(app.export_status().preview.is_none(), "now the file on disk plays");
    assert_ne!(std::fs::read(target).unwrap(), bytes);
    assert_eq!(before, heard(app, target));
    before
}

/// One hit of `drawn` at 70 %, exported to a circle, with the skin marked.
fn drawn(name: &str, drawn: &[SampleIdentity], files: &[&str]) -> Set {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,0,0:0:0:0:"]);
    let mut set = set(name, &source, &[("hard", difficulty(0, "Hard", SKIN, &[CIRCLE]))], files);
    set.app.doc_session.document.as_mut().unwrap().composer.apply("One hit", |hits| {
        hits.set_moment_state(MomentId(0), 70, drawn.iter().map(|sound| (sound.clone(), 70)));
    });
    mark_skin(&mut set.app);
    set.preview();
    set.plan();
    set
}

#[test]
fn new_mixes_blanks_and_the_new_difficulty_play_from_the_plan_before_they_are_written() {
    let (scratch, mut app) = mixed_preview("listen-new-mix");
    app.save_export.output_review = None;
    mark_skin(&mut app);
    let target = scratch.path("target.osu").canonicalize().unwrap();
    let plan = &app.export_status().preview.unwrap().plan;
    let (mix, waves) = (plan.mix_clip(0).unwrap(), plan.mix_paths().map(PathBuf::from).collect::<Vec<_>>());
    assert!(waves.iter().all(|wave| !wave.exists()));
    let before = same_after_the_write(&mut app, &target);
    assert!(before.iter().any(|sound| sound.at_ms == 1000.0 && sound.samples == audible(&mix)), "{before:?}");
    assert!(waves.iter().all(|wave| wave.exists()), "the export publishes its mixes");

    // A numbered mix plays at the volume of the hit.
    let normals = [lane(SampleSet::Soft, Hitsound::Normal, 5), lane(SampleSet::Drum, Hitsound::Normal, 5)];
    let mut set = drawn("listen-numbered-mix", &normals, &["soft-hitnormal5.wav", "drum-hitnormal5.wav"]);
    let target = set.targets[0].clone();
    let mix = set.plan().mix_clip(0).expect("the two hitnormals make a new file");
    let before = same_after_the_write(&mut set.app, &target);
    let [hit] = before.as_slice() else { panic!("one file: {before:?}") };
    assert_eq!(hit.samples, audible(&mix));

    // The blank silences the hitnormal osu! plays by itself. Without it in the list, the skin's
    // hitnormal was heard under the clap.
    let clap = lane(SampleSet::Soft, Hitsound::Clap, 5);
    let mut set = drawn("listen-blank", std::slice::from_ref(&clap), &["soft-hitclap5.wav"]);
    let target = set.targets[0].clone();
    let blank = set.scratch.path("soft-hitnormal5.wav");
    assert!(set.plan().mixes.iter().any(|mix| mix.path.ends_with("soft-hitnormal5.wav") && mix.is_blank_hitnormal()));
    assert!(!blank.exists());
    let before = same_after_the_write(&mut set.app, &target);
    assert!(blank.exists());
    let (silent, loud): (Vec<_>, Vec<_>) = before.iter().partition(|sound| sound.samples.is_empty());
    assert_eq!((silent.len(), loud.len()), (1, 1), "{before:?}");
    let file = &set.app.playback.samples[&SampleIdentity::File("soft-hitclap5.wav".into())];
    assert_eq!(loud[0].samples, audible(file), "the clap file");

    // The new hitsound difficulty is only in the plan.
    let (_scratch, source, _, _) = mixed_mapset("listen-base");
    let mut app = opened(&source);
    mark_skin(&mut app);
    app.request_export_preview(with_base(&[], false)).unwrap();
    wait_preview(&mut app);
    assert_eq!(app.export_status().error, None);
    let plan = &app.export_status().preview.unwrap().plan;
    let (path, mix) = (plan.files[0].path.clone(), plan.mix_clip(0).unwrap());
    assert!(!path.exists());
    assert!(heard(&app, &path).iter().any(|sound| sound.samples == audible(&mix)));
}

#[test]
fn a_pending_sound_plays_from_the_plan() {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,0,0:0:0:0:"]);
    let mut set = set("listen-pending", &source, &[("hard", difficulty(0, "Hard", SKIN, &[CIRCLE]))], &[]);
    let bytes = dawsu_export::mixdown::encode_wav16(&[0.375; 4096]).unwrap();
    let clip = dawsu_audio::decode_bytes(bytes.clone(), Some("wav")).unwrap();
    let document = set.app.doc_session.document.as_mut().unwrap();
    document.pending.add("fresh.wav", &bytes).unwrap();
    set.app.register_samples(vec![("fresh.wav".into(), clip)], false);
    set.app.doc_session.document.as_mut().unwrap().composer.apply("One hit", |hits| {
        hits.set_moment_state(MomentId(0), 70, [(SampleIdentity::File("fresh.wav".into()), 70)]);
    });
    mark_skin(&mut set.app);
    set.preview();
    let target = set.targets[0].clone();
    assert_eq!(set.plan().pending_names(), ["fresh.wav"]);
    assert!(!set.app.document().unwrap().files.contains(&"fresh.wav".to_string()), "not in the mapset yet");
    // Listen plays the bytes the plan writes, whatever the editor holds under that name.
    let fresh = SampleIdentity::File("fresh.wav".into());
    let editors = set.app.playback.samples.remove(&fresh).unwrap();
    let drawn = audible(&editors).to_vec();
    let from_plan = heard(&set.app, &target);
    set.app.playback.samples.insert(fresh, editors);
    let before = same_after_the_write(&mut set.app, &target);
    assert_eq!(from_plan, before);
    let [hit] = before.as_slice() else { panic!("one file: {before:?}") };
    assert_eq!(hit.samples, drawn);
}

#[test]
fn cycle_after_a_whole_export_keeps_the_omitted_default_copy_out() {
    let sounds = [lane(SampleSet::Soft, Hitsound::Normal, 5), lane(SampleSet::Soft, Hitsound::Clap, 1)];
    let mut set = drawn("listen-cycle-default-copy", &sounds, &["soft-hitnormal5.wav"]);
    let target = set.targets[0].clone();
    let preview = set.app.export_status().preview.unwrap();
    assert_eq!(preview.default_copies.len(), 1);
    let copy = set.scratch.path(&preview.default_copies[0].file_name);
    let before = same_after_the_write(&mut set.app, &target);
    assert!(!copy.exists());
    set.app.set_locators(950.0, 1050.0, false);
    let options =
        ExportOptions { targets: vec![target.clone()], copy: CopyOptions { range: Some((950.0, 1050.0)), ..Default::default() }, ..Default::default() };
    let id = set.preview_with(options);
    set.plan();
    set.write(id);
    assert_eq!(heard(&set.app, &target), before);
    assert!(!copy.exists());
}

/// A custom hitnormal with osu!'s own clap: the clap's copy is written only when chosen. Listen
/// follows the choice without another check.
#[test]
fn a_default_copy_plays_only_while_it_is_chosen() {
    let sounds = [lane(SampleSet::Soft, Hitsound::Normal, 5), lane(SampleSet::Soft, Hitsound::Clap, 1)];
    for write in [false, true] {
        let mut set = drawn(&format!("listen-default-copy-{write}"), &sounds, &["soft-hitnormal5.wav"]);
        let target = set.targets[0].clone();
        let preview = set.app.export_status().preview.unwrap();
        let [copy] = preview.default_copies.as_slice() else { panic!("one copy: {:?}", preview.default_copies) };
        let name = copy.file_name.clone();
        let copied = audible(&preview.held_copies[0].clip()).to_vec();
        let skin = skin_clip(&set.app, SampleSet::Soft, Hitsound::Clap);
        let plays = |app: &Application, samples: &[f32]| heard(app, &target).iter().any(|sound| sound.samples == samples);
        assert!(plays(&set.app, &skin) && !plays(&set.app, &copied), "left out at first");
        set.app.choose_default_copy(Some(&name), true);
        assert!(plays(&set.app, &copied) && !plays(&set.app, &skin), "chosen");
        // A failed Hitsound-only write gives the plan back with the copy in it.
        let preview = set.app.save_export.export.preview.as_mut().unwrap();
        crate::default_copies::put_back(&mut preview.plan, &preview.held_copies, &preview.write_copies);
        set.app.choose_default_copy(Some(&name), false);
        assert!(plays(&set.app, &skin) && !plays(&set.app, &copied), "left out again");
        set.app.choose_default_copy(Some(&name), write);
        same_after_the_write(&mut set.app, &target);
        assert_eq!(set.scratch.path(&name).exists(), write);
    }
}

#[test]
fn an_edit_plays_after_a_new_check_and_other_difficulties_as_they_are_on_disk() {
    let clap = lane(SampleSet::Soft, Hitsound::Clap, 5);
    let mut set = drawn("listen-stale", std::slice::from_ref(&clap), &["soft-hitclap5.wav"]);
    let target = set.targets[0].clone();
    let first = heard(&set.app, &target);
    set.app.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_hit_volume(MomentId(0), &clap, 30));
    assert!(set.app.export_status().stale);
    let error = set.app.listen_export_target(&target).unwrap_err();
    assert!(error.contains("changed since the last check"), "{error}");
    assert!(!set.app.jobs.async_jobs.mapset_overview.playback.export_preview);
    set.preview();
    assert_ne!(heard(&set.app, &target), first, "the new check plays the edit");

    // A difficulty Export does not write plays as it is on disk, with and without a check.
    let (_scratch, source, target, other) = mixed_mapset("listen-unplanned");
    let mut app = opened(&source);
    mark_skin(&mut app);
    let on_disk = heard(&app, &other);
    let [hit] = on_disk.as_slice() else { panic!("one hit: {on_disk:?}") };
    assert_eq!(hit.samples, skin_clip(&app, SampleSet::Normal, Hitsound::Normal));
    app.request_export_preview(options(&[target])).unwrap();
    wait_preview(&mut app);
    assert_eq!(app.export_status().error, None);
    assert_eq!(heard(&app, &other), on_disk);
    edit(&mut app);
    assert!(app.export_status().stale);
    assert_eq!(heard(&app, &other), on_disk, "an old check does not matter to it");

    // A difficulty whose sounds follow the song speed keeps that, also when the open one does not.
    let source = difficulty(0, "Hard", SKIN, &[CIRCLE]);
    let other = difficulty(0, "Easy", SKIN, &[CIRCLE]).replace("Mode:0", "Mode:0\nSamplesMatchPlaybackRate: 1");
    let mut set = self::set("match-samples-listen", &source, &[("easy", other)], &[]);
    assert!(!set.app.samples_match_playback_rate());
    assert!(set.app.export_target_audio(&set.targets[0]).unwrap().1);
    set.preview();
    assert!(set.app.export_target_audio(&set.targets[0]).unwrap().1);
    assert!(!set.app.samples_match_playback_rate());
}

/// The files are read on the check's worker, once, and only for the window: Listen shares them, and
/// the check of a Save that also exports reads none.
#[test]
fn only_the_check_of_the_window_reads_the_new_files() {
    let (scratch, app) = mixed_preview("listen-worker");
    let target = scratch.path("target.osu").canonicalize().unwrap();
    let preview = app.export_status().preview.unwrap();
    assert_eq!(preview.clips.len(), preview.plan.mixes.len());
    let clips: Vec<_> = preview.clips.values().cloned().collect();
    let [first, again] = [sounds(&app, &target), sounds(&app, &target)];
    assert!(first.iter().any(|sound| clips.iter().any(|clip| Arc::ptr_eq(clip, &sound.clip))));
    assert!(first.iter().zip(&again).all(|(a, b)| Arc::ptr_eq(&a.clip, &b.clip)));

    let options = ExportOptions { targets: vec![target], ..ExportOptions::default() };
    let source = output::Source::from_document(app.document().unwrap());
    let worker = app.export_check(source, &options).start();
    let (plan, _, _, _, _, _, clips) = worker.receive.recv().unwrap().0.unwrap();
    assert!(!plan.mixes.is_empty() && clips.is_empty());

    // A cancelled check stops before the next file.
    let plan = &app.export_status().preview.unwrap().plan;
    let asked = std::cell::Cell::new(0);
    let cancel = || {
        asked.set(asked.get() + 1);
        true
    };
    assert!(super::super::check::staged_clips(plan, &[], &cancel).is_err());
    assert_eq!(asked.get(), 1);
}
