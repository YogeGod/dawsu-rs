use super::bounce::clean_vst_drum_hit_name;
use super::*;
use crate::drum_view::DrumRowGroups;
use crate::vst3::{self, BounceOutput, VelocityExportMode, Vst3DrumExportPlan, plan_vst3_drum_export};
use crate::{Application, JobResult, bounce_plan, drum_vst, project};
use dawsu_audio::AudioClip;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::MomentId;
use dawsu_hitsounding::drums::{DrumMap, DrumRow};
use dawsu_test_support::Scratch;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const MAP: &[u8] =
    b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n";

fn normal() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) }
}

fn open_map(scratch: &Scratch) -> (Application, PathBuf) {
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(&mapset).unwrap();
    let osu = mapset.join("Map.osu");
    std::fs::write(&osu, MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    crate::tests::open(&mut app, osu);
    (app, mapset)
}

pub(super) fn attach_mock(app: &mut Application, routed: HashMap<SampleIdentity, u8>, note_names: &[(u8, &str)]) {
    let (mut handle, _source) =
        drum_vst::DrumVstLiveHandle::new("vst-mock".into(), "Mock Kit".into(), "mock.vst3".into(), None, true, Box::new(crate::tests::SilentProcessor));
    handle.set_routed_notes(routed);
    handle.set_cached_note_names(note_names.iter().map(|&(note, name)| (note, name.into())).collect());
    app.plugins.drum_vst = Some(handle);
}

/// Moves both map hits from the hitnormal onto `lane` at volume 73.
fn hits_on(app: &mut Application, lane: &SampleIdentity) {
    let doc = app.doc_session.document.as_mut().unwrap();
    doc.composer.apply("Use lane", |hits| {
        for m in [MomentId(0), MomentId(1)] {
            hits.remove_hit(m, &normal());
            hits.add_hit_with_volume(m, lane.clone(), 73);
        }
    });
}

#[test]
fn render_avoids_a_custom_hit_even_when_its_sample_is_missing() {
    let scratch = Scratch::new("occupied-missing-sample");
    let (mut app, _) = open_map(&scratch);
    let lane = SampleIdentity::File("vst-drum-036-kick.wav".into());
    hits_on(&mut app, &lane);
    attach_mock(&mut app, HashMap::from([(lane, 36)]), &[(36, "Kick")]);
    let mode = VelocityExportMode::ExactPerVolume;
    let name = app.plan_drum_vst_render_with_sources(mode).unwrap().0.jobs[0].filename.clone();
    let other = SampleIdentity::File(name.clone());
    app.doc_session.document.as_mut().unwrap().composer.apply("Add missing sample", |hits| {
        hits.add_hit_with_volume(MomentId(0), other.clone(), 42);
    });
    let (plan, _) = app.render_drum_vst_to_wavs_with(mode, |_, _, plan, dir| fake_render(plan, dir)).unwrap();
    assert_ne!(plan.jobs[0].filename, name);
    let first = app.document().unwrap().composer.hitsounds().moment(MomentId(0));
    assert_eq!(first.hits().count(), 2);
    assert_eq!(first.hit_volume(&other), 42);
}

#[test]
fn recorded_strength_survives_preview_conversion_and_undo() {
    let scratch = Scratch::new("recorded-strength");
    let (mut app, _) = open_map(&scratch);
    let lane = SampleIdentity::File("vst-drum-036-kick.wav".into());
    hits_on(&mut app, &lane);
    attach_mock(&mut app, HashMap::from([(lane.clone(), 36)]), &[(36, "Kick")]);
    app.doc_session.document.as_mut().unwrap().composer.apply("Capture strengths", |hits| {
        for (index, velocity) in [68, 69].into_iter().enumerate() {
            assert!(hits.set_strike(MomentId(index), &lane, dawsu_hitsounding::model::DrumStrike { velocity, row_id: Some("kick".into()) }));
        }
    });
    let original = dawsu_editor_composer::HitKey { moment: 1, lane: lane.clone() };
    app.doc_session.document.as_mut().unwrap().composer.selected.replace([original.clone()]);
    let mode = VelocityExportMode::ExactPerVolume;
    let check = |plan: &Vst3DrumExportPlan| {
        assert_eq!(plan.jobs.len(), 2);
        assert_eq!(plan.assignments.iter().map(|a| (a.pitch, a.midi_velocity, a.original_volume)).collect::<Vec<_>>(), [(36, 68, 73), (36, 69, 73)]);
    };
    let preview = app
        .preview_drum_vst_render_with(mode, bounce_plan::BounceAudioFormat::Wav16, false, |_, _, plan, dir| {
            check(plan);
            fake_render(plan, dir)
        })
        .unwrap();
    assert_eq!(preview["samples"].as_array().unwrap().len(), 2);
    app.render_drum_vst_to_wavs_with(mode, |_, _, plan, dir| {
        check(plan);
        fake_render(plan, dir)
    })
    .unwrap();
    let names: Vec<_> = app.document().unwrap().pending.files().map(|file| file.name.clone()).collect();
    assert_eq!(names.len(), 2);
    let converted = app.document().unwrap().composer.selected.primary().cloned().unwrap();
    assert_ne!(original, converted);
    for undo in [true, false] {
        if undo {
            app.undo_with_layout().unwrap();
        } else {
            let path = app.document().unwrap().path.parent().unwrap().join(&names[1]);
            std::fs::write(&path, b"someone else").unwrap();
            assert!(app.redo_with_layout().is_err());
            assert_eq!(std::fs::read(&path).unwrap(), b"someone else");
            assert!(app.document().unwrap().pending.is_empty());
            std::fs::remove_file(path).unwrap();
            app.redo_with_layout().unwrap();
        }
        for name in &names {
            assert_eq!(app.document().unwrap().pending.get(name).is_some(), !undo, "pending {name}");
            assert_eq!(app.playback.samples.contains_key(&SampleIdentity::File(name.clone())), !undo, "playback {name}");
        }
        let composer = &app.document().unwrap().composer;
        assert_eq!(composer.selected.primary(), Some(if undo { &original } else { &converted }));
        assert_eq!(app.drum_vst().unwrap().routed_note_for(&lane), Some(36));
        for (index, velocity) in [68, 69].into_iter().enumerate() {
            let moment = composer.hitsounds().moment(MomentId(index));
            let target = moment.hits().next().unwrap();
            assert_eq!(target == &lane, undo);
            assert_eq!(moment.hit_volume(target), 73);
            assert_eq!(moment.strike(target).unwrap().velocity, velocity);
        }
    }
    let end = app.document().unwrap().composer.history.position();
    app.go_to_history(end - 1);
    assert!(app.document().unwrap().pending.is_empty());
    app.go_to_history(end);
    assert_eq!(app.document().unwrap().pending.files().count(), 2);
}

pub(crate) fn fake_render(plan: &Vst3DrumExportPlan, dir: &Path) -> Result<Vec<BounceOutput>, String> {
    vst3::execute_vst3_drum_export_with_options(plan, dir, 44_100, true, None, |_events, raw_path, _opts| {
        let mut raw = Vec::new();
        for sample in [0.5_f32, -0.5, 0.25, -0.25] {
            raw.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(raw_path, raw).unwrap();
        Ok(false)
    })
    .map_err(|e| e.to_string())
}

pub(crate) fn row(name: &str, lane: Option<&str>, note: Option<u8>) -> DrumRow {
    DrumRow {
        id: name.into(),
        name: name.into(),
        lane: lane.map(str::to_owned),
        slot: None,
        midi_note: note,
        choke_group: None,
        input_note: None,
        midi_channel: None,
        strength: None,
        input_velocity: None,
        snap_divisor: None,
        muted: false,
        piece: None,
        kind: dawsu_hitsounding::drums::DrumKind::from_name(name),
        color: None,
    }
}

fn kit(rows: Vec<DrumRow>) -> DrumMap {
    DrumMap { id: "kit".into(), name: "Kit".into(), rows, audio: Vec::new() }
}

#[test]
fn hit_names_and_slugs_are_cleaned() {
    assert_eq!(clean_vst_drum_hit_name("vst-drum-024-kick.wav"), "kick");
    assert_eq!(clean_vst_drum_hit_name("vst-drum-snare.ogg"), "snare");
    assert_eq!(clean_vst_drum_hit_name("vst-drum-ride-bell.mp3"), "ride-bell");
    assert_eq!(clean_vst_drum_hit_name("vst-drum-024-"), "024-");
    assert_eq!(clean_vst_drum_hit_name("kick.wav"), "kick.wav");
}

#[test]
fn calls_without_document_or_instrument_fail_cleanly() {
    let scratch = Scratch::new("drum-vst-no-doc");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    assert_eq!(app.saved_drum_map(), (None, None));
    app.set_saved_drum_map(Some("{}".into()), Some(true));
    assert_eq!(app.saved_drum_map(), (None, None));
    app.ensure_vst_kit_lanes(&mut kit(vec![row("Kick", None, Some(36))]), true);
    app.ensure_virtual_lanes_for_existing_rows(&kit(Vec::new()));
    assert!(app.drum_vst_attached_id().is_none());
    assert!(app.drum_vst_plugin_name().is_none());
    assert!(app.cached_drum_vst_note_names().is_empty());
    assert_eq!(app.toggle_drum_vst_lane(0).unwrap_err(), "Open a difficulty first.");
    assert_eq!(app.drum_vst_note_names().unwrap_err(), "Load a Drum VST3 instrument first.");
    assert!(app.open_drum_vst_editor().is_err());
    assert!(app.save_drum_vst_session_state().is_err());
    assert!(app.restore_drum_vst_state_b64("AAAA").is_err());
    assert_eq!(app.plan_drum_vst_render_with_sources(VelocityExportMode::default()).unwrap_err(), "Open a difficulty first.");

    // No instrument: routing and choke updates are no-ops; ON/OFF still saves quietly.
    let rev = app.editor_view.view_revision;
    app.set_drum_vst_routing(HashMap::from([(normal(), 36)]));
    assert_eq!(app.editor_view.view_revision, rev);
    app.set_drum_vst_choke_groups(HashMap::from([(42, 1)]));
    app.set_drum_vst_enabled(false);
    app.set_drum_vst_search_dirs(vec![scratch.path("plugins")]);
    assert_eq!(app.drum_vst_search_dirs(), [scratch.path("plugins")]);
    app.set_vst3_always_on_top(true);
    assert!(app.shell.preferences.vst3_always_on_top);
    app.set_main_window_hwnd(0);
    app.on_window_focus_changed(true);
}

#[test]
fn loading_status_text_is_cleared_or_replaced_with_the_error() {
    let scratch = Scratch::new("drum-vst-status");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.shell.status = "Opened map (Loading drum kit…)".into();
    app.clear_drum_vst_loading_status();
    assert_eq!(app.shell.status, "Opened map");
    app.shell.status = "Loading drum kit…".into();
    app.clear_drum_vst_loading_status();
    assert_eq!(app.shell.status, "Difficulty loaded");

    app.shell.status = "Opened map (Loading drum kit…)".into();
    app.set_drum_vst_unavailable_status("boom");
    assert_eq!(app.shell.status, "Opened map (Drum VST3 unavailable: boom)");
    app.shell.status = "Loading drum kit…".into();
    app.set_drum_vst_unavailable_status("boom");
    assert_eq!(app.shell.status, "Difficulty loaded (Drum VST3 unavailable: boom)");
    app.shell.status = "Saved".into();
    app.set_drum_vst_unavailable_status("boom");
    assert_eq!(app.shell.status, "Drum VST3 unavailable: boom");
}

#[test]
fn failed_load_results_keep_restore_session_but_not_explicit_load() {
    let scratch = Scratch::new("drum-vst-job-result");
    let (mut app, _) = open_map(&scratch);
    let saved = project::DrumVstSession { plugin_path: "missing.vst3".into(), plugin_uid: None, enabled: true, state_b64: None };
    let failed = |generation, saved: &project::DrumVstSession| JobResult::DrumVstReady {
        generation,
        saved: saved.clone(),
        note_names: Vec::new(),
        result: Err("no host".into()),
    };

    // Restore (not explicit): the saved session is kept for a retry.
    app.plugins.drum_vst_generation = 7;
    app.plugins.drum_vst_loading = true;
    app.apply_drum_vst_job_result(failed(7, &saved));
    assert!(!app.plugins.drum_vst_loading);
    assert_eq!(app.plugins.drum_vst_saved.as_ref().map(|s| s.plugin_path.as_str()), Some("missing.vst3"));
    assert!(app.shell.status.contains("Drum VST3 unavailable: no host"), "{}", app.shell.status);
    assert_eq!(app.jobs.async_jobs.drum_vst_load_result, Some(Err("no host".into())));

    // Explicit load: the saved session is left alone.
    app.plugins.drum_vst_saved = None;
    app.jobs.async_jobs.drum_vst_write_session_on_attach = true;
    app.apply_drum_vst_job_result(failed(7, &saved));
    assert!(app.plugins.drum_vst_saved.is_none());
    assert!(!app.jobs.async_jobs.drum_vst_write_session_on_attach);

    // A stale generation changes nothing.
    app.jobs.async_jobs.drum_vst_load_result = None;
    app.apply_drum_vst_job_result(failed(6, &saved));
    assert!(app.jobs.async_jobs.drum_vst_load_result.is_none());

    // The difficulty closed before the job finished.
    app.doc_session.document = None;
    app.plugins.drum_vst_loading = true;
    app.apply_drum_vst_job_result(failed(7, &saved));
    assert!(!app.plugins.drum_vst_loading);
    assert_eq!(app.jobs.async_jobs.drum_vst_load_result, Some(Err("Difficulty closed before Drum VST3 finished loading.".into())));
}

#[test]
fn cancelled_background_load_reports_cancelled_without_a_plugin_host() {
    let scratch = Scratch::new("drum-vst-spawn-cancel");
    let (mut app, _) = open_map(&scratch);
    let hold = Arc::new(AtomicBool::new(true));
    app.plugins.drum_vst_restore_hold = Some(hold.clone());
    let generation = app.spawn_load_drum_vst(PathBuf::from("missing.vst3"), None);
    assert!(app.plugins.drum_vst_loading);
    assert!(app.jobs.async_jobs.drum_vst_write_session_on_attach);
    // A restore supersedes the explicit load: the first job is cancelled.
    app.spawn_drum_vst_restore(project::DrumVstSession { plugin_path: "missing.vst3".into(), plugin_uid: None, enabled: true, state_b64: None });
    assert_eq!(app.plugins.drum_vst_generation, generation.wrapping_add(1));
    app.plugins.drum_vst_cancel.store(true, Ordering::Relaxed);
    let result = app.plugins.drum_vst_job.take().unwrap().recv_timeout(Duration::from_secs(10)).expect("cancelled job still reports");
    let JobResult::DrumVstReady { generation: got, result: ref r, .. } = result else {
        panic!("expected a drum VST result");
    };
    assert_eq!(got, app.plugins.drum_vst_generation);
    assert_eq!(r.as_ref().err().map(String::as_str), Some("cancelled"));
    app.apply_drum_vst_job_result(result);
    assert!(app.plugins.drum_vst_saved.is_some(), "a failed restore keeps the session");
    assert!(app.plugins.drum_vst.is_none());
}

#[test]
fn mock_instrument_routing_lane_toggles_and_unload() {
    let scratch = Scratch::new("drum-vst-mock-routing");
    let (mut app, _) = open_map(&scratch);
    attach_mock(&mut app, HashMap::new(), &[(36, "Kick")]);
    assert_eq!(app.drum_vst_attached_id(), Some("vst-mock"));
    assert_eq!(app.drum_vst_plugin_name(), Some("Mock Kit"));
    assert_eq!(app.cached_drum_vst_note_names(), [(36, "Kick".to_string())]);

    let rev = app.editor_view.view_revision;
    app.set_drum_vst_routing(HashMap::from([(normal(), 36)]));
    assert!(app.editor_view.view_revision > rev);
    let rev = app.editor_view.view_revision;
    app.set_drum_vst_routing(HashMap::from([(normal(), 36)]));
    assert_eq!(app.editor_view.view_revision, rev, "unchanged routing does not bump the view");
    app.set_drum_vst_choke_groups(HashMap::from([(42, 1), (46, 1)]));
    app.set_drum_vst_enabled(false);
    app.set_drum_vst_enabled(true);

    // Single lane toggles on its own; a merged drum row toggles all members together.
    let lanes = app.document().unwrap().composer.lanes.clone();
    assert!(lanes.len() >= 2);
    assert!(!app.toggle_drum_vst_lane(0).unwrap());
    assert!(app.toggle_drum_vst_lane(0).unwrap());
    app.editor_view.drum_row_groups = Some(DrumRowGroups { groups: vec![vec![0, 1]], group_of_lane: HashMap::from([(0, 0), (1, 0)]), ..Default::default() });
    assert!(!app.toggle_drum_vst_lane(1).unwrap());
    let vst = app.plugins.drum_vst.as_ref().unwrap();
    assert!(vst.is_lane_vst_muted(&lanes[0]) && vst.is_lane_vst_muted(&lanes[1]));
    assert!(app.toggle_drum_vst_lane(0).unwrap());
    assert_eq!(app.toggle_drum_vst_lane(lanes.len() + 5).unwrap_err(), "That lane does not exist.");

    // The mock id is not a hosted plugin: host calls fail without panicking.
    assert!(app.drum_vst_note_names().is_err());
    assert!(app.open_drum_vst_editor().is_err());
    assert!(app.save_drum_vst_session_state().is_err());
    assert!(app.restore_drum_vst_state_b64("AAAA").is_err());

    let generation = app.plugins.drum_vst_generation;
    app.unload_drum_vst();
    assert!(app.plugins.drum_vst.is_none());
    assert!(app.plugins.drum_vst_saved.is_none());
    assert!(!app.plugins.drum_vst_loading);
    assert_eq!(app.plugins.drum_vst_generation, generation.wrapping_add(1));
    assert_eq!(app.toggle_drum_vst_lane(0).unwrap_err(), "Load a Drum VST3 instrument first.");
}

#[test]
fn kit_rows_go_on_osu_lanes_and_old_virtual_lanes_are_hidden() {
    let scratch = Scratch::new("drum-vst-kit-lanes");
    let (mut app, _) = open_map(&scratch);
    app.set_saved_drum_map(Some("{\"rows\":[]}".into()), Some(true));
    assert_eq!(app.saved_drum_map(), (Some("{\"rows\":[]}"), Some(true)));
    app.set_saved_drum_map(Some("{\"rows\":[]}".into()), Some(true));

    let mut map = kit(vec![
        row("Kick", None, Some(36)),
        row("Kick", None, Some(36)),
        row("Snare", Some("BeatmapFile|vst-drum-038-snare.wav"), Some(38)),
        row("Clap", Some("BeatmapFile|clap.wav"), Some(39)),
        row("Silent", None, None),
    ]);

    // Owner 2026-12-08: no vst-drum-* lane is made; each row takes its osu! hitsound.
    app.ensure_vst_kit_lanes(&mut map, true);
    assert_eq!(map.rows[0].lane.as_deref(), Some("Skin|drum-hitnormal"));
    assert_eq!(map.rows[1].lane.as_deref(), Some("Skin|drum-hitnormal2"));
    assert_eq!(map.rows[2].lane.as_deref(), Some("Skin|soft-hitclap"));
    assert_eq!(map.rows[3].lane.as_deref(), Some("BeatmapFile|clap.wav"), "a row on a real file keeps it");
    assert!(map.rows[4].lane.is_none());
    let snare = SampleIdentity::File("vst-drum-038-snare.wav".into());
    let hits = app.document().unwrap().composer.hitsounds();
    assert!(
        hits.lanes().iter().all(|l| !matches!(&l.identity, SampleIdentity::File(f) if f.starts_with(VST_DRUM_LANE_PREFIX)) || hits.is_lane_hidden(&l.identity))
    );
    assert!(!app.document().unwrap().composer.lanes.contains(&snare) || hits.is_lane_hidden(&snare));

    // Reopening a saved map re-registers only virtual BeatmapFile lanes.
    let tom = SampleIdentity::File("vst-drum-045-tom.wav".into());
    app.ensure_virtual_lanes_for_existing_rows(&kit(vec![
        row("Tom", Some("BeatmapFile|vst-drum-045-tom.wav"), Some(45)),
        row("Clap", Some("BeatmapFile|clap.wav"), Some(39)),
        row("Std", Some("Standard|normal"), Some(40)),
        row("None", None, Some(41)),
    ]));
    let lanes = &app.document().unwrap().composer.lanes;
    assert!(lanes.contains(&tom));
    assert!(!lanes.contains(&SampleIdentity::File("clap.wav".into())));
}

#[test]
fn render_preview_and_bake_with_a_stub_renderer() {
    let scratch = Scratch::new("drum-vst-render");
    let (mut app, _) = open_map(&scratch);
    let kick = SampleIdentity::File("vst-drum-036-kick.wav".into());

    // Not routed yet: the plan is empty, the preview reports nothing, the bake refuses.
    attach_mock(&mut app, HashMap::new(), &[(36, "Kick")]);
    let empty = app
        .preview_drum_vst_render_with(VelocityExportMode::default(), bounce_plan::BounceAudioFormat::Wav16, false, |_, _, _, _| panic!("nothing to render"))
        .unwrap();
    assert_eq!(empty["samples"].as_array().map(Vec::len), Some(0));
    assert_eq!(
        app.render_drum_vst_to_wavs_with(VelocityExportMode::default(), |_, _, _, _| unreachable!()).unwrap_err(),
        "No hits found on mapped VST3 drum lanes."
    );

    hits_on(&mut app, &kick);
    attach_mock(&mut app, HashMap::from([(kick.clone(), 36)]), &[(36, "Kick")]);
    let (plan, _) = app.plan_drum_vst_render_with_sources(VelocityExportMode::default()).unwrap();
    assert_eq!(plan.jobs.len(), 1);
    assert_eq!(plan.assignments.len(), 2);

    // Preview: Ogg + normalise; nothing is staged and the preview folder is removed.
    let preview = app
        .preview_drum_vst_render_with(VelocityExportMode::default(), bounce_plan::BounceAudioFormat::OggVorbis, true, |_, _, plan, dir| fake_render(plan, dir))
        .unwrap();
    let samples = preview["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 1);
    assert!(samples[0]["filename"].as_str().unwrap().ends_with(".ogg"));
    assert_eq!(samples[0]["usageCount"], 2);
    assert!(preview["bouncedBytes"].as_u64().unwrap() > 0);
    assert!(app.document().unwrap().pending.get(samples[0]["filename"].as_str().unwrap()).is_none());
    assert!(!app.shell.data_root.join("renders").join(format!("preview-{}", std::process::id())).exists());

    // A busy app refuses to bake.
    app.jobs.busy = true;
    assert!(app.render_drum_vst_to_wavs_with(VelocityExportMode::default(), |_, _, _, _| unreachable!()).is_err());
    app.jobs.busy = false;

    // Bake: WAV + normalise, hits switch lanes in one Undo step and the virtual lane hides.
    let before = app.document().unwrap().composer.history.position();
    let (plan, outputs) = app
        .render_drum_vst_to_wavs_formatted(VelocityExportMode::default(), bounce_plan::BounceAudioFormat::Wav16, true, |_, _, plan, dir| fake_render(plan, dir))
        .unwrap();
    assert_eq!(outputs.len(), 1);
    let baked = SampleIdentity::File(plan.jobs[0].filename.clone());
    {
        let doc = app.document().unwrap();
        assert!(doc.pending.get(&plan.jobs[0].filename).is_some());
        assert_eq!(doc.composer.history.position(), before + 1);
        let m0 = doc.composer.hitsounds().moment(MomentId(0));
        assert!(m0.has_hit(&baked) && !m0.has_hit(&kick));
        assert_eq!(m0.hit_volume(&baked), 73);
        assert!(doc.composer.hitsounds().is_lane_hidden(&kick));
    }
    assert!(app.shell.status.starts_with("Staged 1 VST3 drum WAV file and switched 2 mapped hits"));
    assert!(app.doc_session.document.as_mut().unwrap().composer.history.undo());
    assert!(app.document().unwrap().composer.hitsounds().moment(MomentId(0)).has_hit(&kick));
}

#[test]
fn the_status_after_an_ogg_commit_says_ogg() {
    let scratch = Scratch::new("drum-vst-ogg-status");
    let (mut app, _) = open_map(&scratch);
    let kick = SampleIdentity::File("vst-drum-036-kick.wav".into());
    hits_on(&mut app, &kick);
    attach_mock(&mut app, HashMap::from([(kick, 36)]), &[(36, "Kick")]);
    app.render_drum_vst_to_wavs_formatted(VelocityExportMode::default(), bounce_plan::BounceAudioFormat::OggVorbis, true, |_, _, plan, dir| {
        fake_render(plan, dir)
    })
    .unwrap();
    assert!(app.shell.status.starts_with("Staged 1 VST3 drum OGG file and switched 2 mapped hits"), "{}", app.shell.status);
}

#[test]
fn processing_rendered_outputs_handles_errors_cancel_and_preview_json() {
    let scratch = Scratch::new("drum-vst-process");
    let mut plan = plan_vst3_drum_export(&[], VelocityExportMode::default());
    // Missing file: the read error is reported.
    let mut missing = vec![BounceOutput { path: scratch.path("gone.wav"), frames: 0, sample_rate: 44_100, peak: 0.0, truncated: false }];
    let err = decode_and_process_drum_outputs(&mut missing, &mut plan, bounce_plan::BounceAudioFormat::Wav16, false, None, None).err().unwrap();
    assert!(err.contains("Reading rendered WAV gone.wav"), "{err}");

    // A cancelled token stops before reading.
    let cancel = bounce_plan::BounceCancelToken::new();
    cancel.cancel();
    let err =
        decode_and_process_drum_outputs(&mut missing, &mut plan, bounce_plan::BounceAudioFormat::Wav16, false, Some(&scratch.path("nodir")), Some(&cancel))
            .err()
            .unwrap();
    assert_eq!(err, "Render cancelled.");

    // The silence an instrument plays before the hit is cut, in both formats; the hit stays.
    let hit: Vec<f32> = (0..4_000).flat_map(|i| [0.5 - i as f32 / 8_000.0; 2]).collect();
    for format in [bounce_plan::BounceAudioFormat::Wav16, bounce_plan::BounceAudioFormat::OggVorbis] {
        let path = scratch.path("late.wav");
        std::fs::write(&path, bounce_plan::encode_wav16_stereo(&[vec![0.0; 600], hit.clone()].concat(), 44_100)).unwrap();
        let mut late = vec![BounceOutput { path, frames: 4_300, sample_rate: 44_100, peak: 0.5, truncated: false }];
        let samples = decode_and_process_drum_outputs(&mut late, &mut plan, format, false, None, None).unwrap();
        assert_eq!(samples[0].clip.samples.len(), hit.len());
        if matches!(format, bounce_plan::BounceAudioFormat::Wav16) {
            assert_eq!(samples[0].bytes.len(), 44 + hit.len() * 2);
        }
    }

    // Preview JSON falls back to defaults for samples without a plan job and flags silence.
    let silent = DrumVstProcessedSample {
        reused: false,
        name: "quiet.wav".into(),
        bytes: vec![0; 10],
        clip: Arc::new(AudioClip { samples: vec![0.0; 88_200], channels: 2, sample_rate: 44_100 }),
    };
    let json = build_drum_vst_preview_json(&plan, 5, &[silent]);
    assert_eq!(json["baseBytes"], 5);
    assert_eq!(json["bouncedBytes"], 10);
    let s = &json["samples"][0];
    assert_eq!(s["durationMs"], 1000);
    assert_eq!(s["silent"], true);
    assert_eq!(s["peakDbfs"], -120.0);
    assert_eq!(s["usageCount"], 1);
    assert_eq!(s["pitch"], 36);
    assert_eq!(s["velocity"], 100);
}
