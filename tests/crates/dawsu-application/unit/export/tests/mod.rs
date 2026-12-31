use super::*;
use crate::tests::{SilentProcessor, poll_until, until};
use dawsu_foundation::SampleIdentity;
use dawsu_test_support::{Scratch, data_beside, wav16};

const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:DIFF\n\n[Events]\nEVENTS\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

struct Mapset {
    scratch: Scratch,
    source: PathBuf,
    target: PathBuf,
    target_bytes: String,
}

fn mapset(name: &str) -> Mapset {
    let scratch = Scratch::new(name);
    let source = scratch.path("Source.osu");
    let target = scratch.path("Target.osu");
    std::fs::write(&source, MAP.replace("DIFF", "Source").replace("EVENTS", "Sample,1005,0,\"near.wav\",70\nSample,1200,0,\"far.wav\",60")).unwrap();
    let target_bytes = MAP.replace("DIFF", "Target").replace("EVENTS", "Sample,1400,0,\"target.wav\",80");
    std::fs::write(&target, &target_bytes).unwrap();
    let source = source.canonicalize().unwrap();
    let target = target.canonicalize().unwrap();
    Mapset { scratch, source, target, target_bytes }
}

fn opened(source: &std::path::Path) -> Application {
    let mut app = Application::headless();
    // Backups and receipts stay in the fixture, never in the real data folder.
    let data = data_beside(source.parent().unwrap());
    app.shell.data_root = data.clone();
    app.doc_session.project_root = Some(data.join("projects"));
    app.request_open(source.to_path_buf());
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    app
}

mod choke_tests;
mod cycle_tests;
mod hitsound_only_tests;
mod last_export_tests;
mod left_out_tests;
mod listen_cycle;
mod listen_tests;
mod osz_tests;
mod sample_notes_tests;
mod slider_start_tests;
mod timed_choke_tests;
mod transaction_tests;
mod unsaved_source_tests;

fn wait_main(app: &mut Application) {
    // A Direct write's clean-up reports after the write, from its worker.
    until(app, "the main job", |app| !app.jobs.busy && !app.save_export.export.cleaning_up());
}

fn wait_preview(app: &mut Application) {
    poll_until(app, "the preview", |app| !app.export_status().running && !app.export_status().waiting);
}

/// Waits until every audio file a write left in the mapset is in the document's file list.
/// A reviewed write marks its own mixes as published, so this usually returns at once; it
/// guards against a file the folder watch still has to take in.
fn settle_folder_watch(app: &mut Application) {
    until(app, "the folder watch to take in the written files", |app| {
        let document = app.doc_session.document.as_ref().unwrap();
        let root = document.path.parent().unwrap();
        !std::fs::read_dir(root).unwrap().flatten().filter(|entry| entry.file_type().is_ok_and(|t| t.is_file())).any(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            [".wav", ".ogg", ".mp3"].iter().any(|ext| name.to_ascii_lowercase().ends_with(ext)) && document.files.binary_search(&name).is_err()
        })
    });
}

fn save(app: &mut Application) {
    app.save();
    wait_main(app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        wait_main(app);
    }
    assert!(app.shell.error.is_none() && !app.is_dirty(), "{:?}", app.shell.error);
}

fn reopen(app: &mut Application, path: &std::path::Path) {
    app.request_open(path.to_path_buf());
    wait_main(app);
    assert_eq!(app.document().unwrap().path, path);
}

fn edit(app: &mut Application) {
    app.doc_session.document.as_mut().unwrap().composer.add(1500.0, SampleIdentity::File("far.wav".into()), 60, 1.0);
}

/// Edits until the history version is back at `version`, as after the same number of steps.
fn edit_to(app: &mut Application, version: u64) {
    let mut time = 1700.0;
    loop {
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let now = composer.history.version();
        if now >= version {
            break;
        }
        // An added hit takes two steps, Undo one.
        if version - now == 1 && composer.history.can_undo() {
            composer.history.undo();
        } else {
            composer.add(time, SampleIdentity::File("far.wav".into()), 60, 1.0);
            time += 100.0;
        }
    }
    assert_eq!(app.document().unwrap().composer.history.version(), version);
}

fn options(targets: &[PathBuf]) -> ExportOptions {
    ExportOptions {
        targets: targets.to_vec(),
        copy: CopyOptions { leniency: 5.0, copy_storyboarded_samples: true, ..CopyOptions::default() },
        ..ExportOptions::default()
    }
}

fn plan_parts(plan: &output::WritePlan) -> impl PartialEq + std::fmt::Debug {
    (
        plan.label.clone(),
        plan.source.clone(),
        plan.version,
        plan.details.clone(),
        plan.mix_paths().map(PathBuf::from).collect::<Vec<_>>(),
        (0..plan.mixes.len()).map(|index| plan.mix_clip(index).unwrap().samples).collect::<Vec<_>>(),
        plan.files.iter().map(|file| (file.path.clone(), file.file.to_bytes(), file.expected.clone())).collect::<Vec<_>>(),
    )
}

fn problem_parts(problems: &[OutputProblem]) -> Vec<(PathBuf, PathBuf, String, String)> {
    problems.iter().map(|problem| (problem.target.clone(), problem.timeline.clone(), problem.time.to_string(), problem.message.clone())).collect()
}

/// The preview plans the same writes, sample mixes and problems as the editor's Copy.
fn assert_parity(source: &std::path::Path, options: ExportOptions) -> Application {
    let mut app = opened(source);
    let defaults = source.parent().unwrap().join("defaults");
    std::fs::create_dir_all(&defaults).unwrap();
    app.shell.preferences.default_samples = defaults;
    let id = app.request_export_preview(options.clone()).unwrap();
    wait_preview(&mut app);
    app.copy_hitsounds(options.targets.clone(), options.copy.clone());
    wait_main(&mut app);
    let status = app.export_status();
    assert_eq!(status.error, None);
    let preview = status.preview.expect("a finished preview");
    assert_eq!((preview.id, preview.origin), (id, PreviewOrigin::Export));
    assert!(!status.stale);
    let copy = app.save_export.output_review.as_ref().unwrap_or_else(|| panic!("{:?}", app.shell.error));
    assert_eq!(plan_parts(&preview.plan), plan_parts(copy));
    assert_eq!(problem_parts(status.problems), problem_parts(&app.save_export.output_problems));
    assert!(!preview.plan.details.is_empty());
    assert_ne!(Some(preview.plan.files[0].file.to_bytes()), preview.plan.files[0].expected, "the preview changes the target");
    app
}

fn mixed_preview(name: &str) -> (Scratch, Application) {
    // Two samples at one moment need a mix in the target (tests/copy_mixes.rs).
    let (scratch, source, target, _) = mixed_mapset(name);
    let app = assert_parity(&source, ExportOptions { targets: vec![target], ..ExportOptions::default() });
    (scratch, app)
}

#[test]
fn export_preview_stages_the_same_sample_mixes_as_copy() {
    let (_scratch, mut app) = mixed_preview("export-parity-mix");
    let preview = app.export_status().preview.unwrap();
    assert!(!preview.plan.mixes.is_empty());
    let (id, waves) = (preview.id, preview.plan.mix_paths().map(PathBuf::from).collect::<Vec<_>>());
    assert!(waves.iter().all(|wave| !wave.exists()));
    app.save_export.output_review = None;
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(waves.iter().all(|wave| wave.exists()), "the export publishes its mixes");
}

#[test]
fn export_preview_never_uses_main_job_error_or_review() {
    let set = mapset("export-apart");
    let mut app = opened(&set.source);
    app.shell.status = "untouched".into();
    app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    assert!(!app.jobs.busy);
    assert!(app.jobs.jobs.is_none());
    wait_preview(&mut app);
    assert!(app.export_status().preview.is_some());
    assert!(app.save_export.output_review.is_none());
    assert_eq!(app.shell.status, "untouched");

    app.request_export_preview(options(&[])).unwrap();
    wait_preview(&mut app);
    let status = app.export_status();
    assert_eq!(status.error, None, "every difficulty left out is a choice, not an error");
    assert!(status.preview.is_none());
    assert!(app.shell.error.is_none());
    assert!(app.save_export.output_problems.is_empty());
}

#[test]
fn export_preview_waits_for_main_job_and_close_cancels_it() {
    let set = mapset("export-wait");
    let mut app = opened(&set.source);
    app.jobs.busy = true;
    app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    app.poll_export();
    let status = app.export_status();
    assert!(status.waiting && !status.running);
    assert_eq!(status.error, None);
    app.jobs.busy = false;
    app.poll_export();
    assert!(app.export_status().running || app.export_status().preview.is_some());
    app.cancel_export_preview();
    let status = app.export_status();
    assert!(!status.running && !status.waiting);
    app.poll_export();
    assert!(app.export_status().preview.is_none());

    app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    app.cancel_job();
    wait_preview(&mut app);
    assert!(app.export_status().preview.is_some());
    app.cancel_export_preview();
    let status = app.export_status();
    assert!(status.preview.is_none() && status.problems.is_empty());
}

#[test]
fn export_runs_only_the_latest_preview_of_the_current_edit() {
    let set = mapset("export-run");
    let backups = set.scratch.path("backups");
    let mut app = opened(&set.source);
    let first = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    assert!(app.run_export_in(first + 1, backups.clone()).is_err());

    let second = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    assert!(second > first);
    assert!(app.run_export_in(first, backups.clone()).is_err());
    wait_preview(&mut app);
    assert!(app.run_export_in(first, backups.clone()).is_err());

    app.doc_session.document.as_mut().unwrap().composer.add(1500.0, SampleIdentity::File("far.wav".into()), 60, 1.0);
    assert!(app.export_status().stale);
    assert!(app.run_export_in(second, backups.clone()).is_err());
    assert_eq!(std::fs::read_to_string(&set.target).unwrap(), set.target_bytes);

    let third = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    app.run_export_in(third, backups.clone()).unwrap();
    assert!(app.save_export.output_review.is_none());
    assert!(app.export_status().preview.is_none());
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let written = std::fs::read_to_string(&set.target).unwrap();
    assert!(written.contains("Sample,1200,0,\"far.wav\",60"), "{written}");
    assert!(app.run_export_in(third, backups).is_err());
}

#[test]
fn waiting_options_are_dropped_when_another_difficulty_opens() {
    let set = mapset("export-switch");
    let mut app = opened(&set.source);
    app.jobs.busy = true;
    app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    app.jobs.busy = false;
    app.request_open(set.target.clone());
    wait_main(&mut app);
    wait_preview(&mut app);
    let status = app.export_status();
    assert!(status.preview.is_none() && !status.waiting && !status.running);
    assert_eq!(status.error, None);
    assert!(app.shell.error.is_none());
}

#[test]
fn export_refuses_a_preview_of_another_difficulty() {
    let set = mapset("export-other-map");
    let mut app = opened(&set.source);
    let id = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    let version = app.export_status().preview.unwrap().plan.version;
    app.request_open(set.target.clone());
    wait_main(&mut app);
    assert_eq!(app.document().unwrap().path, set.target);
    assert_eq!(app.document().unwrap().composer.history.version(), version);
    assert!(app.export_status().preview.is_none());
    assert!(app.run_export_in(id, set.scratch.path("backups")).is_err());
    assert_eq!(std::fs::read_to_string(&set.target).unwrap(), set.target_bytes);
}

#[test]
fn reopening_or_reverting_the_same_difficulty_refuses_an_older_preview() {
    let set = mapset("export-reload");
    let backups = set.scratch.path("backups");
    let mut app = opened(&set.source);
    edit_to(&mut app, 4);
    let version = app.document().unwrap().composer.history.version();
    let id = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    app.copy_hitsounds(vec![set.target.clone()], options(&[]).copy);
    wait_main(&mut app);
    assert!(app.save_export.output_review.is_some());
    save(&mut app);
    reopen(&mut app, &set.target);
    reopen(&mut app, &set.source);
    edit_to(&mut app, version);
    assert!(app.run_export_in(id, backups.clone()).is_err());
    assert!(app.save_export.output_review.is_none(), "main's old review does not survive a reload");
    app.apply_output_in(backups.clone());
    wait_main(&mut app);
    assert_eq!(std::fs::read_to_string(&set.target).unwrap(), set.target_bytes);

    let id = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    let version = app.document().unwrap().composer.history.version();
    app.doc_session.revert_requested = true;
    app.confirm_revert();
    wait_main(&mut app);
    edit_to(&mut app, version);
    assert!(app.run_export_in(id, backups).is_err());
    assert_eq!(std::fs::read_to_string(&set.target).unwrap(), set.target_bytes);
}

#[test]
fn saving_the_difficulty_refuses_a_preview_made_before_the_save() {
    let set = mapset("export-save");
    let mut app = opened(&set.source);
    edit(&mut app);
    let id = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    save(&mut app);
    assert!(app.run_export_in(id, set.scratch.path("backups")).is_err());
    assert_eq!(std::fs::read_to_string(&set.target).unwrap(), set.target_bytes);
}

#[test]
fn export_preview_counts_each_target_as_copy_planned_it() {
    let set = mapset("export-counts");
    let app = assert_parity(&set.source, options(std::slice::from_ref(&set.target)));
    let preview = app.export_status().preview.unwrap();
    assert_eq!(preview.plan.mixes.len(), 0);
    assert_eq!(preview.plan.targets.len(), 1);
    let counts = &preview.plan.targets[0];
    assert_eq!(counts.path, set.target);
    // The same numbers Copy's review line shows.
    let line = format!("Target.osu: {} matched, {} unmatched source moments", counts.matched, counts.unmatched);
    assert_eq!(preview.plan.details[0], line);
    assert_eq!((counts.collisions, counts.kept_from_silent, counts.muted), (0, 0, 0));
}

#[test]
fn direct_manifest_save_failure_rolls_back_the_difficulty() {
    let set = mapset("export-manifest-save-fail");
    let mut app = opened(&set.source);
    let mut choices = options(std::slice::from_ref(&set.target));
    choices.auto_cleanup_stale = false;
    let id = app.request_export_preview(choices).unwrap();
    wait_preview(&mut app);
    std::fs::write(app.shell.data_root.join("fail-manifest-commit"), b"blocked").unwrap();
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert_eq!(app.export_status().write_error, Some("Injected manifest persistence failure"));
    assert_eq!(std::fs::read(&set.target).unwrap(), set.target_bytes.as_bytes());
    assert!(app.export_status().cleanup.is_none());
}
#[test]
fn corrupt_manifest_refuses_preview_and_preserves_its_bytes() {
    let set = mapset("export-invalid-manifest");
    let mut app = opened(&set.source);
    let path = export_manifest::manifest_path(&app.shell.data_root, set.source.parent().unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"{").unwrap();
    app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    assert!(app.export_status().error.is_some());
    assert_eq!(std::fs::read(path).unwrap(), b"{");
}
#[test]
fn a_failed_export_write_reports_to_export_not_main() {
    let set = mapset("export-write-error");
    let mut app = opened(&set.source);
    let id = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    // Another program changes the target after the preview: the write refuses.
    std::fs::write(&set.target, set.target_bytes.replace("Target", "Changed")).unwrap();
    app.run_export_in(id, set.scratch.path("backups")).unwrap();
    assert!(app.export_status().writing);
    wait_main(&mut app);
    let status = app.export_status();
    assert!(!status.writing);
    assert!(status.write_error.is_some_and(|error| error.contains("folder changed in the meantime")), "{:?}", status.write_error);
    assert_eq!(status.written, None);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);

    // A new preview keeps the write result until the next write.
    app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    assert!(app.export_status().write_error.is_some());
    wait_preview(&mut app);
    let id = app.export_status().preview.unwrap().id;
    app.run_export_in(id, set.scratch.path("backups")).unwrap();
    assert_eq!(app.export_status().write_error, None);
    wait_main(&mut app);
    assert_eq!(app.export_status().written, Some(1));
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

#[test]
fn a_write_still_running_when_export_closes_reports_to_main() {
    let set = mapset("export-write-closed");
    let mut app = opened(&set.source);
    let id = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    std::fs::write(&set.target, "changed").unwrap();
    app.run_export_in(id, set.scratch.path("backups")).unwrap();
    app.cancel_export_preview();
    wait_main(&mut app);
    assert!(app.export_status().write_error.is_none());
    assert!(app.shell.error.as_deref().is_some_and(|error| error.contains("folder changed in the meantime")), "{:?}", app.shell.error);
}

#[test]
fn export_choices_are_kept_per_map_with_the_session() {
    let set = mapset("export-choices");
    let mut app = opened(&set.source);
    assert_eq!(app.document().unwrap().export_choices(), None);
    let mut chosen = options(&[]);
    chosen.copy.leniency = 3.0;
    chosen.copy.copy_volumes = false;
    app.request_export_preview(chosen).unwrap();
    let expected = ExportChoices { left_out: vec!["Target.osu".into()], match_within: 3.0, copy_volumes: false, ..ExportChoices::default() };
    assert_eq!(app.document().unwrap().export_choices(), Some(&expected));
    wait_preview(&mut app);
    app.save_session().unwrap();

    let mut app = opened(&set.source);
    assert_eq!(app.document().unwrap().export_choices(), Some(&expected));
    app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    assert_eq!(app.document().unwrap().export_choices().unwrap().left_out, Vec::<String>::new());
}

#[test]
fn a_session_without_export_choices_still_loads() {
    let old: crate::project::SessionSettings = serde_json::from_str(r#"{"song_offset":0.0,"view_start":0.0}"#).unwrap();
    assert_eq!(old.export_choices, None);
    let json = serde_json::to_value(&old).unwrap();
    assert!(json.get("export_choices").is_none(), "an unset field is not written");
}

#[test]
fn export_refuses_a_target_outside_the_mapset_list() {
    let set = mapset("export-foreign-target");
    let mut app = opened(&set.source);
    let elsewhere = set.scratch.path("elsewhere.osu");
    std::fs::write(&elsewhere, &set.target_bytes).unwrap();
    for target in [set.source.clone(), elsewhere.canonicalize().unwrap()] {
        let error = app.request_export_preview(options(&[target])).unwrap_err();
        assert_eq!(error, "Export writes only into the other difficulties of this mapset.");
    }
    assert_eq!(app.document().unwrap().export_choices(), None, "a refused request stores nothing");
    assert!(!app.export_status().running && !app.export_status().waiting);
}

#[test]
fn every_difficulty_left_out_stores_the_choice_without_a_preview() {
    let set = mapset("export-all-left-out");
    let mut app = opened(&set.source);
    app.request_export_preview(options(&[])).unwrap();
    let status = app.export_status();
    assert!(!status.running && !status.waiting && status.preview.is_none() && status.error.is_none());
    assert_eq!(app.document().unwrap().export_choices().unwrap().left_out, ["Target.osu"]);
}

#[test]
fn switching_hitsounding_mode_makes_the_preview_stale() {
    let set = mapset("export-hs-mode");
    let mut app = opened(&set.source);
    let id = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    assert!(!app.export_status().stale);
    app.doc_session.document.as_mut().unwrap().hs_mode ^= true;
    assert!(app.export_status().stale);
    assert!(app.run_export_in(id, set.scratch.path("backups")).is_err());
}

#[test]
fn each_export_write_has_its_own_id() {
    let set = mapset("export-write-id");
    let mut app = opened(&set.source);
    assert_eq!(app.export_status().write_id, None);
    let id = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    let first = app.run_export_in(id, set.scratch.path("backups")).unwrap();
    assert_eq!(app.export_status().write_id, Some(first));
    wait_main(&mut app);
    let id = app.request_export_preview(options(std::slice::from_ref(&set.target))).unwrap();
    wait_preview(&mut app);
    let second = app.run_export_in(id, set.scratch.path("backups")).unwrap();
    assert!(second > first);
    assert_eq!(app.export_status().write_id, Some(second));
}

/// IDEA-9 (P3-04 R16 MJ4): the Export preview plays the target's drum VST hits, as normal
/// playback does, and Stop gives the drum VST the open difficulty's hits back.
#[test]
fn export_preview_sends_the_target_hits_to_the_drum_vst() {
    use crate::drum_vst::{DrumMidiCue, DrumVstLiveHandle};
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    let set = mapset("export-preview-drum-vst");
    // The open difficulty has a whistle at 1000 ms; the target has one at 4000 ms and a
    // plain hit at 4500 ms.
    let source = std::fs::read_to_string(&set.source).unwrap().replace(",1000,1,0,", ",1000,1,2,");
    std::fs::write(&set.source, source).unwrap();
    let target = set.target_bytes.replace("256,192,1000,1,0,0:0:0:0:", "256,192,4000,1,2,0:0:0:0:\n256,192,4500,1,0,0:0:0:0:");
    std::fs::write(&set.target, target).unwrap();
    let mut app = opened(&set.source);
    let std_lane = |sound| SampleIdentity::Standard { set: SampleSet::Normal, sound, index: CustomIndex::new(0) };
    let (whistle, normal) = (std_lane(Sound::Hit(Hitsound::Whistle)), std_lane(Sound::Hit(Hitsound::Normal)));
    for id in [&whistle, &normal] {
        app.playback.samples.insert(id.clone(), Arc::new(dawsu_audio::AudioClip { samples: vec![0.5], channels: 1, sample_rate: 48_000 }));
    }
    let (mut handle, _source) = DrumVstLiveHandle::new("vst".into(), "Kit".into(), "kit.vst3".into(), None, true, Box::new(SilentProcessor));
    handle.set_routed_notes(std::collections::HashMap::from([(whistle.clone(), 42)]));
    app.plugins.drum_vst = Some(handle);
    app.sync_audio();
    let vst_times = |app: &Application| -> Vec<f64> { app.plugins.drum_vst.as_ref().unwrap().scheduled_cues().iter().map(|c| c.at_ms).collect() };
    assert_eq!(vst_times(&app), [1000.0], "the open difficulty's whistle goes to the drum VST");

    app.listen_export_target(&set.target).unwrap();
    let expected = [DrumMidiCue { at_ms: 4000.0, note: 42, velocity: 127 }];
    assert_eq!(app.plugins.drum_vst.as_ref().unwrap().scheduled_cues(), expected, "the preview plays the target's VST hits");
    let (sounds, midi) = app.export_target_cues(&set.target).unwrap();
    assert_eq!(midi, expected);
    assert_eq!(sounds.iter().map(|s| s.at_ms).collect::<Vec<_>>(), [4000.0, 4500.0], "the routed whistle is MIDI, not audio");
    let whistle_clip = app.playback.samples.get(&whistle).unwrap();
    assert!(!sounds.iter().any(|s| Arc::ptr_eq(&s.clip, whistle_clip)));
    // The preview sounds like the written file: an editor lane mute and gain do not apply.
    app.playback.muted.push(normal.clone());
    app.set_lane_gain(whistle.clone(), 0.5);
    let (sounds, midi) = app.export_target_cues(&set.target).unwrap();
    assert_eq!(sounds.iter().map(|s| (s.at_ms, s.gain)).collect::<Vec<_>>(), [(4000.0, 0.8), (4500.0, 0.8)]);
    assert_eq!(midi, expected);
    app.playback.muted.clear();

    app.stop_export_listen();
    assert_eq!(vst_times(&app), [1000.0], "Stop gives the drum VST the open difficulty back");
}

#[test]
fn export_targets_leave_out_the_source_and_the_generate_output() {
    let set = mapset("export-targets");
    // Generate names its output from the artist and title.
    let source = std::fs::read_to_string(&set.source).unwrap().replace("Version:Source", "Artist:Artist\nTitle:Title\nCreator:Mapper\nVersion:Source");
    std::fs::write(&set.source, source).unwrap();
    let mut app = opened(&set.source);
    app.generate();
    wait_main(&mut app);
    let generated = app.save_export.output_review.as_ref().unwrap_or_else(|| panic!("{:?}", app.shell.error)).files[0].path.clone();
    app.apply_output_in(set.scratch.path("backups"));
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(app.document().unwrap().difficulties.contains(&generated));
    assert_eq!(app.export_targets(), std::slice::from_ref(&set.target));
}

// Slice 2: the base hitsound difficulty (Generate) in the same write as Copy.

const MIXED: &str = "osu file format v14\n[General]\nMode:0\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:VERSION\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n";

/// A source with two samples at one moment, so Generate and Copy both need a sample mix,
/// and two other difficulties.
fn mixed_mapset(name: &str) -> (Scratch, PathBuf, PathBuf, PathBuf) {
    let scratch = Scratch::new(name);
    let source = scratch.path("source.osu");
    std::fs::write(&source, format!("{}256,192,1000,1,0,0:0:0:40:one.wav\n300,192,1000,1,0,0:0:0:80:two.wav\n", MIXED.replace("VERSION", "Source"))).unwrap();
    for target in ["target", "other"] {
        std::fs::write(scratch.path(&format!("{target}.osu")), format!("{}100,100,1000,1,0,0:0:0:0:\n", MIXED.replace("VERSION", target))).unwrap();
    }
    for (name, value) in [("one.wav", 8192), ("two.wav", 16384)] {
        std::fs::write(scratch.path(name), wav16(48_000, 1, &[value; 2])).unwrap();
    }
    let canonical = |name: &str| scratch.path(name).canonicalize().unwrap();
    let (source, target, other) = (canonical("source.osu"), canonical("target.osu"), canonical("other.osu"));
    (scratch, source, target, other)
}

/// Generate written, then Copy written, as the editor's two old buttons do, without the
/// editor's polling in between (it would add the new WAVs as samples to the source).
fn generate_then_copy(source: &std::path::Path, target: PathBuf, copy: &CopyOptions, slider_audio: bool) {
    let app = opened(source);
    let snapshot = output::Source::from_document(app.document().unwrap());
    let defaults = app.shell.preferences.default_samples.clone();
    let backups = app.shell.data_root.join("backups");
    let generate = output::generate_report_with_options_and_format(
        &snapshot,
        &defaults,
        None,
        app.doc_session.project_root.as_deref(),
        slider_audio,
        false,
        crate::MixFormat::Wav16,
        Some(&[]),
        &|| false,
        &mut Vec::new(),
        &mut |_, _| {},
    )
    .unwrap();
    generate.apply(&backups, &|| false).unwrap();
    crate::generate_receipt::record(&generate).unwrap();
    let copy = output::copy_report(&snapshot, &defaults, &[target], copy, &|| false, &mut Vec::new(), &mut |_, _| {}).unwrap();
    copy.apply(&backups, &|| false).unwrap();
}

fn with_base(targets: &[PathBuf], slider_audio: bool) -> ExportOptions {
    ExportOptions { base: true, slider_audio, ..options(targets) }
}

/// Every file in the mapset folder by name, without the editor's data folder.
fn folder_files(root: &std::path::Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| (path.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&path).unwrap()))
        .collect()
}

fn wavs(root: &std::path::Path) -> Vec<String> {
    folder_files(root).into_keys().filter(|name| name.starts_with("dawsu-mix-")).collect()
}

fn run_preview(app: &mut Application, options: ExportOptions) {
    // The editor adds new WAVs in the mapset folder as samples about once a second, which
    // makes a preview stale as it would in the window. Preview again until one is current.
    for _ in 0..20 {
        app.request_export_preview(options.clone()).unwrap();
        wait_preview(app);
        if !app.export_status().stale {
            break;
        }
    }
    let status = app.export_status();
    assert_eq!(status.error, None);
    let id = status.preview.expect("a finished preview").id;
    let backups = app.shell.data_root.join("backups");
    app.run_export_in(id, backups).unwrap();
    wait_main(app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(app.export_status().write_error, None);
}

#[test]
fn base_only_export_plans_the_same_writes_as_generate() {
    let (_scratch, source, _, _) = mixed_mapset("export-base-parity");
    let mut app = opened(&source);
    let id = app.request_export_preview(with_base(&[], true)).unwrap();
    wait_preview(&mut app);
    app.generate_with_options(true, false);
    wait_main(&mut app);
    let status = app.export_status();
    assert_eq!(status.error, None);
    let preview = status.preview.expect("a base-only preview");
    assert_eq!(preview.id, id);
    let generate = app.save_export.output_review.as_ref().unwrap_or_else(|| panic!("{:?}", app.shell.error));
    assert_eq!(plan_parts(&preview.plan), plan_parts(generate));
    assert_eq!(problem_parts(status.problems), problem_parts(&app.save_export.output_problems));
    assert!(preview.plan.includes_slider_audio());
    assert!(!preview.plan.mixes.is_empty(), "the fixture needs a sample mix");
    assert_eq!(preview.plan.generated_file(), Some(preview.plan.files[0].path.as_path()));
}

#[test]
fn the_new_hitsound_difficulty_follows_its_own_volume_curve() {
    use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};
    let (_scratch, source, _, _) = mixed_mapset("export-base-own-curve");
    let mut app = opened(&source);
    run_preview(&mut app, with_base(&[], false));
    let generated = crate::generate_receipt::output_path(app.doc_session.project_root.as_deref().unwrap(), &source).unwrap();
    let plain = std::fs::read(&generated).unwrap();
    let name = generated.file_name().unwrap().to_string_lossy().into_owned();
    app.shared_base_set_volume_envelope(None, VolumeEnvelope::new(vec![VolumePoint { time_ms: 0, volume: 50, curve: CurveKind::Step }])).unwrap();
    app.shared_base_set_volume_envelope(Some(&name), VolumeEnvelope::default()).unwrap();
    run_preview(&mut app, ExportOptions { apply_volume_envelope: true, ..with_base(&[], false) });
    assert!(std::fs::read(&generated).unwrap() == plain, "its curve is cleared, so the curve for all does not reach it");
}

#[test]
fn base_and_targets_write_as_generate_then_copy_and_leave_out_the_rest() {
    let (_export_set, source, target, other) = mixed_mapset("export-base-copy");
    let other_bytes = std::fs::read(&other).unwrap();
    let mut app = opened(&source);
    run_preview(&mut app, with_base(std::slice::from_ref(&target), false));
    let exported = folder_files(source.parent().unwrap());

    let (_set, reference, reference_target, _) = mixed_mapset("export-base-copy-reference");
    generate_then_copy(&reference, reference_target, &options(&[]).copy, false);

    assert_eq!(exported, folder_files(reference.parent().unwrap()));
    assert_eq!(exported["other.osu"], other_bytes, "a left-out difficulty is not touched");
    assert_eq!(wavs(source.parent().unwrap()).len(), 2, "Generate and Copy each wrote their mix");
}

#[test]
fn the_receipt_lists_only_the_base_and_its_mixes_and_re_export_adds_no_wav() {
    let (_scratch, source, target, _) = mixed_mapset("export-base-receipt");
    let mut app = opened(&source);
    app.request_export_preview(with_base(std::slice::from_ref(&target), false)).unwrap();
    wait_preview(&mut app);
    let plan = &app.export_status().preview.unwrap().plan;
    let generated = plan.generated_file().unwrap().to_path_buf();
    let (base_mixes, copy_mixes) = plan.mixes.split_at(plan.generated.as_ref().unwrap().1);
    let (base_names, copy_names) = (mix_names(base_mixes), mix_names(copy_mixes));
    assert!(!base_names.is_empty() && !copy_names.is_empty());
    run_preview(&mut app, with_base(std::slice::from_ref(&target), false));

    let projects = app.doc_session.project_root.clone().unwrap();
    let receipt: serde_json::Value = serde_json::from_slice(&std::fs::read(crate::generate_receipt::path(&projects, &source)).unwrap()).unwrap();
    assert_eq!(receipt["file_name"], generated.file_name().unwrap().to_string_lossy().as_ref());
    assert_eq!(receipt["mixes"], serde_json::json!(base_names), "Copy's mixes are not Generate's");
    let targets = app.export_targets();
    assert_eq!(targets.len(), 2, "the base difficulty is never a target");
    assert!(targets.iter().all(|path| path.file_name() != generated.file_name()));

    let before = wavs(source.parent().unwrap());
    app.request_export_preview(with_base(std::slice::from_ref(&target), false)).unwrap();
    wait_preview(&mut app);
    let plan = &app.export_status().preview.unwrap().plan;
    assert!(plan.mixes.iter().all(|mix| mix.is_reused()), "every mix is already on disk");
    run_preview(&mut app, with_base(&[target], false));
    assert_eq!(wavs(source.parent().unwrap()), before);
}

#[test]
fn a_failed_export_write_rolls_back_the_base_difficulty_too() {
    let (scratch, source, target, _) = mixed_mapset("export-base-rollback");
    let target_bytes = std::fs::read(&target).unwrap();
    let app = opened(&source);
    let plan = output::export_report(
        &output::Source::from_document(app.document().unwrap()),
        &output::ExportConfig {
            defaults: std::path::Path::new(""),
            settings: None,
            projects: app.doc_session.project_root.as_deref(),
            options: &with_base(std::slice::from_ref(&target), false),
        },
        &|| false,
        &mut Vec::new(),
        &mut |_, _| {},
    )
    .unwrap();
    let generated = plan.generated_file().unwrap().to_path_buf();
    let waves = plan.mix_paths().map(PathBuf::from).collect::<Vec<_>>();
    assert_eq!(waves.len(), 2);
    // The write stops once the base difficulty is on disk, before Copy's target.
    let error = plan.apply(&scratch.path("backups"), &|| generated.exists()).unwrap_err();
    assert!(error.contains("Previous targets were restored"), "{error}");
    assert!(!generated.exists());
    assert!(waves.iter().all(|wave| !wave.exists()));
    assert_eq!(std::fs::read(&target).unwrap(), target_bytes);
    assert!(!crate::generate_receipt::path(app.doc_session.project_root.as_deref().unwrap(), &source).exists());
}

#[test]
fn export_refuses_the_base_difficulty_as_a_copy_target() {
    let (_scratch, source, target, _) = mixed_mapset("export-base-twice");
    let mut app = opened(&source);
    run_preview(&mut app, with_base(&[target], false));
    let generated = crate::generate_receipt::output_path(app.doc_session.project_root.as_deref().unwrap(), &source).unwrap();
    let generated = generated.canonicalize().unwrap();
    let error = output::export_report(
        &output::Source::from_document(app.document().unwrap()),
        &output::ExportConfig {
            defaults: std::path::Path::new(""),
            settings: None,
            projects: app.doc_session.project_root.as_deref(),
            options: &with_base(&[generated], false),
        },
        &|| false,
        &mut Vec::new(),
        &mut |_, _| {},
    )
    .err()
    .unwrap();
    assert_eq!(error, "The base hitsound difficulty cannot also be a Copy target.");
}

#[test]
fn merge_settings_changed_in_the_editor_make_the_preview_stale() {
    let (_scratch, source, _, _) = mixed_mapset("export-base-settings");
    let mut app = opened(&source);
    let id = app.request_export_preview(with_base(&[], false)).unwrap();
    wait_preview(&mut app);
    assert!(!app.export_status().stale);
    let settings = crate::ExportSettings { pair_samples: true, ..crate::ExportSettings::default() };
    app.set_export_settings(settings.clone()).unwrap();
    assert!(app.export_status().stale);
    let backups = app.shell.data_root.join("backups");
    assert!(app.run_export_in(id, backups).is_err());

    // Copy does not use merge settings yet, so a Copy-only preview stays current.
    let (_scratch, source, target, _) = mixed_mapset("export-copy-settings");
    let mut app = opened(&source);
    app.request_export_preview(options(&[target])).unwrap();
    wait_preview(&mut app);
    app.set_export_settings(settings).unwrap();
    assert!(!app.export_status().stale);
    edit(&mut app);
    assert!(app.export_status().stale);
}

#[test]
fn the_base_choice_is_kept_and_older_choices_read_it_as_off() {
    let (_scratch, source, target, _) = mixed_mapset("export-base-choice");
    let mut app = opened(&source);
    app.request_export_preview(with_base(&[target], true)).unwrap();
    let choices = app.document().unwrap().export_choices().unwrap();
    assert!(choices.base && choices.slider_audio);
    let old: ExportChoices = serde_json::from_str(r#"{"left_out":[],"match_within":5.0,"copy_volumes":true}"#).unwrap();
    assert!(!old.base && !old.slider_audio && !old.slider_end_mute.enabled);
    assert_eq!(old.mix_format, crate::MixFormat::Wav16);
    let roundtrip: ExportChoices = serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
    assert_eq!(roundtrip.mix_format, crate::MixFormat::Wav16);
}

/// The sample index files Generate stages under merge settings, after `already` and from `start`.
fn indexed_mixes(source: &std::path::Path, already: &[crate::mixes::StagedMix], start: u32) -> Vec<crate::mixes::StagedMix> {
    let document = crate::Document::read(source).unwrap();
    let hits = document.composer.hitsounds();
    let dawsu_hitsounding::generate::GenerateOutcome::Planned { file, problems, .. } =
        dawsu_hitsounding::generate::generate(hits, &document.file, "source.osu", &[], &|| false, &mut |_, _| {})
    else {
        panic!("Generate planned nothing");
    };
    let settings = crate::ExportSettings::default();
    crate::mixes::stage_in_file(
        hits,
        file,
        &problems,
        source.parent().unwrap(),
        already,
        Some(&settings),
        &[],
        start,
        crate::MixFormat::Wav16,
        &crate::pending::Pending::default(),
        &|| false,
    )
    .unwrap()
    .1
    .staged
}

fn mix_names(mixes: &[crate::mixes::StagedMix]) -> Vec<String> {
    mixes.iter().map(|mix| mix.path.file_name().unwrap().to_string_lossy().into_owned()).collect()
}

/// The names of the mixes the finished preview writes or reuses.
fn previewed_names(app: &Application) -> Vec<String> {
    mix_names(&app.export_status().preview.unwrap().plan.mixes)
}

#[test]
fn merge_settings_mixes_skip_indexes_staged_earlier_and_honour_the_start_index() {
    let (_scratch, source, _, _) = mixed_mapset("export-indexes");
    let first = indexed_mixes(&source, &[], 2);
    assert!(!first.is_empty() && mix_names(&first).iter().all(|name| name.ends_with("2.wav")), "{:?}", mix_names(&first));
    let second = indexed_mixes(&source, &first, 2);
    assert!(mix_names(&second).iter().all(|name| name.ends_with("3.wav")), "{:?}", mix_names(&second));
    let custom = indexed_mixes(&source, &[], 7);
    assert!(mix_names(&custom).iter().all(|name| name.ends_with("7.wav")), "{:?}", mix_names(&custom));
    let both = first.into_iter().chain(second).collect::<Vec<_>>();
    let published = crate::mixes::publish(&both, None, &|| false).unwrap();
    drop(published);
}

/// A source slider whose tick plays soft-slidertick.wav, and a source circle on that tick
/// with the same file: Generate's slider audio and Copy's timed tick sound render the same WAV.
fn timed_mapset(name: &str) -> (Scratch, PathBuf, PathBuf) {
    let scratch = Scratch::new(name);
    let header = "osu file format v14\n[General]\nMode:0\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:VERSION\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,2,1,100,1,0\n[HitObjects]\n";
    let slider = "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n";
    std::fs::write(scratch.path("source.osu"), format!("{}{slider}256,192,1500,1,0,0:0:0:0:soft-slidertick.wav\n", header.replace("VERSION", "Source")))
        .unwrap();
    std::fs::write(scratch.path("target.osu"), format!("{}{slider}", header.replace("VERSION", "Target"))).unwrap();
    for (name, value) in [("soft-slidertick.wav", 8192), ("soft-sliderslide.wav", 4096)] {
        std::fs::write(scratch.path(name), wav16(48_000, 1, &[value; 2])).unwrap();
    }
    let canonical = |name: &str| scratch.path(name).canonicalize().unwrap();
    let (source, target) = (canonical("source.osu"), canonical("target.osu"));
    (scratch, source, target)
}

fn timed_copy() -> CopyOptions {
    CopyOptions {
        mode: dawsu_hitsounding::copy::CopyMode::OverwriteOnlyDefined,
        copy_to_slider_ticks: true,
        copy_to_slider_slides: true,
        ..CopyOptions::default()
    }
}

#[test]
fn copy_never_points_a_target_at_a_wav_generate_owns() {
    let (_scratch, source, target) = timed_mapset("export-timed-owned");
    let mut app = opened(&source);
    let options = ExportOptions { targets: vec![target.clone()], copy: timed_copy(), base: true, slider_audio: true, ..ExportOptions::default() };
    app.request_export_preview(options.clone()).unwrap();
    wait_preview(&mut app);
    let status = app.export_status();
    assert_eq!(status.error, None);
    let plan = &status.preview.unwrap().plan;
    let count = plan.generated.as_ref().unwrap().1;
    let target_file = &plan.files.iter().find(|file| file.path == target).unwrap().file;
    let used = target_file.storyboard_samples().into_iter().map(|event| event.path).collect::<Vec<_>>();
    let generated = mix_names(&plan.mixes[..count]);
    assert!(!used.is_empty());
    assert!(used.iter().all(|name| !generated.contains(name)), "{used:?} uses {generated:?}");

    run_preview(&mut app, options);
    let exported = folder_files(source.parent().unwrap());
    let (_set, reference, reference_target) = timed_mapset("export-timed-owned-reference");
    generate_then_copy(&reference, reference_target, &timed_copy(), true);
    assert_eq!(exported, folder_files(reference.parent().unwrap()));
}

/// Every .wav in the mapset folder with its bytes.
fn wav_files(root: &std::path::Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    folder_files(root).into_iter().filter(|(name, _)| name.ends_with(".wav")).collect()
}

fn index_of(name: &str) -> u32 {
    let stem = name.strip_suffix(".wav").unwrap();
    stem[stem.trim_end_matches(|c: char| c.is_ascii_digit()).len()..].parse().unwrap()
}

#[test]
fn with_merge_settings_base_and_copy_never_share_an_index_and_re_export_adds_none() {
    // Generate mixes the circle under merge settings (indexed); Copy mixes a slider tail (indexed).
    let scratch = Scratch::new("export-merge-indexes");
    let header = MIXED.replace("[TimingPoints]", "[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]");
    let source = scratch.path("source.osu");
    std::fs::write(&source, format!("{}256,192,1500,1,0,0:0:0:40:one.wav\n300,192,1500,1,0,0:0:0:80:two.wav\n", header.replace("VERSION", "Source"))).unwrap();
    let target = scratch.path("target.osu");
    std::fs::write(&target, format!("{}256,192,1000,2,0,L|396:192,1,140,0|0,1:0|1:0,1:0:0:0:\n", header.replace("VERSION", "Target"))).unwrap();
    for (name, value) in [("one.wav", 8192_i16), ("two.wav", 16384)] {
        let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x04\0\0\0".to_vec();
        for _ in 0..2 {
            wav.extend(value.to_le_bytes());
        }
        std::fs::write(scratch.path(name), wav).unwrap();
    }
    let (source, target) = (source.canonicalize().unwrap(), target.canonicalize().unwrap());
    let root = source.parent().unwrap().to_path_buf();
    let mut app = opened(&source);
    app.set_export_settings(crate::ExportSettings::default()).unwrap();
    let copy = |start_index| CopyOptions { mode: dawsu_hitsounding::copy::CopyMode::OverwriteOnlyDefined, start_index, ..CopyOptions::default() };
    let export =
        |start_index| ExportOptions { targets: vec![target.clone()], copy: copy(start_index), base: true, slider_audio: false, ..ExportOptions::default() };

    // A custom start index is honoured where it is free.
    app.request_export_preview(export(10)).unwrap();
    wait_preview(&mut app);
    assert_eq!(app.export_status().error, None);
    let plan = &app.export_status().preview.unwrap().plan;
    let count = plan.generated.as_ref().unwrap().1;
    let copy_names = mix_names(&plan.mixes[count..]);
    assert_eq!(copy_names.iter().map(|name| index_of(name)).collect::<Vec<_>>(), [10], "{copy_names:?}");

    // Start 2 is Generate's: Copy takes the next free index, and no index holds two WAVs.
    let before = wav_files(&root);
    app.request_export_preview(export(2)).unwrap();
    wait_preview(&mut app);
    let plan = &app.export_status().preview.unwrap().plan;
    let count = plan.generated.as_ref().unwrap().1;
    let (base_names, copy_names) = (mix_names(&plan.mixes[..count]), mix_names(&plan.mixes[count..]));
    let indexes = |names: &[String]| names.iter().map(|name| index_of(name)).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(indexes(&base_names), [2].into(), "{base_names:?}");
    assert_eq!(indexes(&copy_names), [3].into(), "{copy_names:?}");
    run_preview(&mut app, export(2));
    let written = wav_files(&root);
    assert_eq!(written.len(), before.len() + base_names.len() + copy_names.len(), "one file per staged mix");

    let projects = app.doc_session.project_root.clone().unwrap();
    let receipt: serde_json::Value = serde_json::from_slice(&std::fs::read(crate::generate_receipt::path(&projects, &source)).unwrap()).unwrap();
    assert_eq!(receipt["mixes"], serde_json::json!(base_names), "only the base difficulty's mixes");

    app.request_export_preview(export(2)).unwrap();
    wait_preview(&mut app);
    assert!(app.export_status().preview.unwrap().plan.mixes.iter().all(|mix| mix.is_reused()));
    run_preview(&mut app, export(2));
    assert_eq!(wav_files(&root), written, "re-export adds and changes no WAV");
}

/// Asks for a base-only preview and answers its refusal; nothing in the mapset changes.
fn base_refusal(app: &mut Application) -> String {
    let root = app.document().unwrap().path.parent().unwrap().to_path_buf();
    let before = folder_files(&root);
    app.request_export_preview(with_base(&[], false)).unwrap();
    wait_preview(app);
    let status = app.export_status();
    assert!(status.preview.is_none());
    let error = status.error.expect("Generate refused").to_owned();
    assert_eq!(folder_files(&root), before, "nothing is written");
    error
}

#[test]
fn a_foreign_hitsounds_difficulty_refuses_the_base() {
    let (scratch, source, _, _) = mixed_mapset("export-base-foreign");
    std::fs::write(scratch.path("theirs.osu"), format!("{}100,100,1000,1,0,0:0:0:0:\n", MIXED.replace("VERSION", "Hitsounds"))).unwrap();
    let mut app = opened(&source);
    assert_eq!(base_refusal(&mut app), "A difficulty in this mapset is already called \"Hitsounds\". Rename it, then generate again.");
}

#[test]
fn a_source_called_hitsounds_refuses_the_base() {
    let (scratch, _, _, _) = mixed_mapset("export-base-source-hitsounds");
    let source = scratch.path("Artist - Title (Mapper) [Hitsounds].osu");
    std::fs::write(&source, format!("{}256,192,1000,1,0,0:0:0:40:one.wav\n", MIXED.replace("VERSION", "Hitsounds"))).unwrap();
    let mut app = opened(&source.canonicalize().unwrap());
    assert_eq!(base_refusal(&mut app), "A difficulty already has the Generate output name. Only an earlier output tracked by this editor can be replaced.");
}

#[test]
fn a_base_difficulty_edited_outside_is_kept() {
    let (_scratch, source, _, _) = mixed_mapset("export-base-edited");
    let mut app = opened(&source);
    run_preview(&mut app, with_base(&[], false));
    let generated = crate::generate_receipt::output_path(app.doc_session.project_root.as_deref().unwrap(), &source).unwrap();
    let edited = std::fs::read_to_string(&generated).unwrap().replace("Version:Hitsounds", "Version:Hitsounds\nTags:edited");
    std::fs::write(&generated, &edited).unwrap();
    assert_eq!(base_refusal(&mut app), "The output changed since Generate. The existing difficulty was kept.");
    assert_eq!(std::fs::read_to_string(&generated).unwrap(), edited);
}

include!("output_and_cleanup.rs");
