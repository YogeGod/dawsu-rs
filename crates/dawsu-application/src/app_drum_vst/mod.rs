mod bounce;
mod live;

pub use bounce::DrumVstBounceOutcome;
pub(crate) use bounce::{DrumVstProcessedSample, build_drum_vst_preview_json, decode_and_process_drum_outputs, reuse_matching_slots};

/// Filename prefix for editable virtual VST3 drum kit lanes (not written to disk until Bounce).
pub const VST_DRUM_LANE_PREFIX: &str = "vst-drum-";

#[cfg(test)]
mod tests {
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
    use std::time::{Duration, Instant};

    struct NullProcessor;
    impl drum_vst::DrumBlockProcessor for NullProcessor {
        fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_audio_instruments::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
            left.fill(0.0);
            right.fill(0.0);
            true
        }
    }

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
        app.request_open(osu.clone());
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline, "open job timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        (app, mapset)
    }

    fn attach_mock(app: &mut Application, routed: HashMap<SampleIdentity, u8>) {
        let (mut handle, _source) =
            drum_vst::DrumVstLiveHandle::new("vst-mock".into(), "Mock Kit".into(), "mock.vst3".into(), None, true, Box::new(NullProcessor));
        handle.set_routed_notes(routed);
        handle.set_cached_note_names(vec![(36, "Kick".into())]);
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
        attach_mock(&mut app, HashMap::from([(lane, 36)]));
        let mode = VelocityExportMode::ExactPerVolume;
        let name = app.plan_drum_vst_render(mode).unwrap().jobs[0].filename.clone();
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
        attach_mock(&mut app, HashMap::from([(lane.clone(), 36)]));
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

    fn fake_render(plan: &Vst3DrumExportPlan, dir: &Path) -> Result<Vec<BounceOutput>, String> {
        vst3::execute_vst3_drum_export_with(plan, dir, 44_100, |_events, raw_path, _opts| {
            let mut raw = Vec::new();
            for sample in [0.5_f32, -0.5, 0.25, -0.25] {
                raw.extend_from_slice(&sample.to_le_bytes());
            }
            std::fs::write(raw_path, raw).unwrap();
            Ok(false)
        })
        .map_err(|e| e.to_string())
    }

    fn row(name: &str, lane: Option<&str>, note: Option<u8>) -> DrumRow {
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
        assert!(app.close_drum_vst_editor().is_err());
        assert!(app.save_drum_vst_session_state().is_err());
        assert!(app.restore_drum_vst_state_b64("AAAA").is_err());
        assert_eq!(app.plan_drum_vst_render(VelocityExportMode::default()).unwrap_err(), "Open a difficulty first.");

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
        attach_mock(&mut app, HashMap::new());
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
        app.editor_view.drum_row_groups =
            Some(DrumRowGroups { groups: vec![vec![0, 1]], group_of_lane: HashMap::from([(0, 0), (1, 0)]), ..Default::default() });
        assert!(!app.toggle_drum_vst_lane(1).unwrap());
        let vst = app.plugins.drum_vst.as_ref().unwrap();
        assert!(vst.is_lane_vst_muted(&lanes[0]) && vst.is_lane_vst_muted(&lanes[1]));
        assert!(app.toggle_drum_vst_lane(0).unwrap());
        assert_eq!(app.toggle_drum_vst_lane(lanes.len() + 5).unwrap_err(), "That lane does not exist.");

        // The mock id is not a hosted plugin: host calls fail without panicking.
        assert!(app.drum_vst_note_names().is_err());
        assert!(app.open_drum_vst_editor().is_err());
        assert!(app.close_drum_vst_editor().is_err());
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
        app.ensure_vst_kit_lanes(&mut map, false);
        assert!(map.rows[0].lane.is_none(), "nothing is assigned unless asked");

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
            hits.lanes()
                .iter()
                .all(|l| !matches!(&l.identity, SampleIdentity::File(f) if f.starts_with(VST_DRUM_LANE_PREFIX)) || hits.is_lane_hidden(&l.identity))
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
        attach_mock(&mut app, HashMap::new());
        let empty = app
            .preview_drum_vst_render_with(VelocityExportMode::default(), bounce_plan::BounceAudioFormat::Wav16, false, |_, _, _, _| panic!("nothing to render"))
            .unwrap();
        assert_eq!(empty["samples"].as_array().map(Vec::len), Some(0));
        assert_eq!(
            app.render_drum_vst_to_wavs_with(VelocityExportMode::default(), |_, _, _, _| unreachable!()).unwrap_err(),
            "No hits found on mapped VST3 drum lanes."
        );

        hits_on(&mut app, &kick);
        attach_mock(&mut app, HashMap::from([(kick.clone(), 36)]));
        let plan = app.plan_drum_vst_render(VelocityExportMode::default()).unwrap();
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(plan.assignments.len(), 2);

        // Preview: Ogg + normalise; nothing is staged and the preview folder is removed.
        let preview = app
            .preview_drum_vst_render_with(VelocityExportMode::default(), bounce_plan::BounceAudioFormat::OggVorbis, true, |_, _, plan, dir| {
                fake_render(plan, dir)
            })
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
            .render_drum_vst_to_wavs_formatted(VelocityExportMode::default(), bounce_plan::BounceAudioFormat::Wav16, true, |_, _, plan, dir| {
                fake_render(plan, dir)
            })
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
}

#[cfg(test)]
mod osu_name_tests {
    use crate::vst3::{self, VelocityExportMode, Vst3DrumExportPlan};
    use crate::{Application, drum_vst};
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
    use dawsu_hitsounding::MomentId;
    use dawsu_test_support::Scratch;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    struct NullProcessor;
    impl drum_vst::DrumBlockProcessor for NullProcessor {
        fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_audio_instruments::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
            left.fill(0.0);
            right.fill(0.0);
            true
        }
    }

    const MAP: &[u8] =
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";

    fn lane(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
    }

    fn wait(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline, "job timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    }

    fn open(scratch: &Scratch, map: &Path) -> Application {
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.to_path_buf());
        wait(&mut app);
        app
    }

    /// Opens a copied map whose three notes are Kick (drum-hitnormal, volumes 40 and 90 when
    /// `layered`, else 40 and 40) and Kick + Snare (soft-hitclap), with a mock Drum VST3 routed to both.
    fn kick_and_snare(scratch: &Scratch, layered: bool, existing: &[(&str, &[u8])]) -> (Application, PathBuf) {
        let mapset = scratch.path("mapset");
        std::fs::create_dir_all(&mapset).unwrap();
        std::fs::write(mapset.join("Map.osu"), MAP).unwrap();
        for (name, bytes) in existing {
            std::fs::write(mapset.join(name), bytes).unwrap();
        }
        let mut app = open(scratch, &mapset.join("Map.osu"));
        let normal = lane(SampleSet::Normal, Hitsound::Normal, 0);
        let kick = lane(SampleSet::Drum, Hitsound::Normal, 0);
        let snare = lane(SampleSet::Soft, Hitsound::Clap, 0);
        let doc = app.doc_session.document.as_mut().unwrap();
        doc.composer.apply("Drum rows", |hits| {
            for (m, target, volume) in [(0, &kick, 40), (1, &kick, if layered { 90 } else { 40 }), (2, &kick, 40), (2, &snare, 40)] {
                hits.remove_hit(MomentId(m), &normal);
                hits.add_hit_with_volume(MomentId(m), target.clone(), volume);
            }
        });
        let (mut handle, _source) =
            drum_vst::DrumVstLiveHandle::new("vst-mock".into(), "Mock Kit".into(), "mock.vst3".into(), None, true, Box::new(NullProcessor));
        handle.set_routed_notes(HashMap::from([(kick, 36), (snare, 38)]));
        app.plugins.drum_vst = Some(handle);
        (app, mapset)
    }

    fn bounce(app: &mut Application) -> Vst3DrumExportPlan {
        let mode = VelocityExportMode::Tiered { max_interval: 20 };
        let (plan, _) = app
            .render_drum_vst_to_wavs_with(mode, |_, _, plan, dir| {
                vst3::execute_vst3_drum_export_with(plan, dir, 44_100, |events, raw_path, _opts| {
                    let note = events.iter().find(|e| e.status & 0xf0 == 0x90).unwrap();
                    let raw: Vec<u8> = [f32::from(note.data1) / 128., f32::from(note.data2) / 128., 0.25, -0.25].iter().flat_map(|s| s.to_le_bytes()).collect();
                    std::fs::write(raw_path, raw).unwrap();
                    Ok(false)
                })
                .map_err(|e| e.to_string())
            })
            .unwrap();
        plan
    }

    fn save(app: &mut Application, backups: PathBuf) {
        app.save_with_backups(backups);
        wait(app);
        if app.save_problem_review() {
            app.answer_save_review(true);
            wait(app);
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    }

    fn assert_on(app: &Application, moment: usize, lane: &SampleIdentity) {
        let hits = app.document().unwrap().composer.hitsounds();
        assert!(hits.moment(MomentId(moment)).has_hit(lane), "moment {moment} is not on {lane:?}");
    }

    #[test]
    fn kick_and_snare_bounce_into_drum_hitnormal_and_soft_hitclap() {
        let scratch = Scratch::new("drum-bounce-osu-names");
        let (mut app, mapset) = kick_and_snare(&scratch, false, &[]);
        let plan = bounce(&mut app);
        let mut files: Vec<&str> = plan.jobs.iter().map(|j| j.filename.as_str()).collect();
        files.sort_unstable();
        assert_eq!(files, ["drum-hitnormal.wav", "soft-hitclap.wav"]);
        assert!(!mapset.join("drum-hitnormal.wav").exists(), "nothing is written before Save");

        let kick_file = lane(SampleSet::Drum, Hitsound::Normal, 1);
        let snare_file = lane(SampleSet::Soft, Hitsound::Clap, 1);
        for (moment, lane) in [(0, &kick_file), (1, &kick_file), (2, &kick_file), (2, &snare_file)] {
            assert_on(&app, moment, lane);
        }
        assert!(app.clip_for_lane(&kick_file).is_some(), "the note plays the bounced file");
        assert!(app.shell.status.contains("Files: soft-hitclap.wav (volume 40), drum-hitnormal.wav (volume 40)."), "{}", app.shell.status);

        save(&mut app, scratch.path("backups"));
        assert!(mapset.join("drum-hitnormal.wav").is_file());
        assert!(mapset.join("soft-hitclap.wav").is_file(), "{:?}", std::fs::read_dir(&mapset).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>());
        // The saved notes point at the files: opened again, they sit on custom index 1.
        let reopened = open(&scratch, &mapset.join("Map.osu"));
        for (moment, lane) in [(0, &kick_file), (1, &kick_file), (2, &kick_file), (2, &snare_file)] {
            assert_on(&reopened, moment, lane);
        }
    }

    #[test]
    fn velocity_layers_take_their_own_index_and_existing_files_are_never_replaced() {
        let scratch = Scratch::new("drum-bounce-osu-layers");
        let existing: &[u8] = b"KNOWN_MAPSET_WAV_BYTES";
        let (mut app, mapset) = kick_and_snare(&scratch, true, &[("drum-hitnormal.wav", existing)]);
        let (_, names) = app.plan_drum_vst_render_with_osu_names(VelocityExportMode::Tiered { max_interval: 20 }).unwrap();
        let first = names.iter().find(|n| n.lane == "drum-hitnormal").unwrap();
        assert_eq!(first.skipped, ["drum-hitnormal.wav"], "the mapset file is passed over");

        bounce(&mut app);
        assert_on(&app, 0, &lane(SampleSet::Drum, Hitsound::Normal, 2));
        assert_on(&app, 1, &lane(SampleSet::Drum, Hitsound::Normal, 3));
        assert!(app.shell.status.contains("drum-hitnormal2.wav (volume 40), drum-hitnormal3.wav (volume 90)"), "{}", app.shell.status);
        save(&mut app, scratch.path("backups"));
        assert_eq!(std::fs::read(mapset.join("drum-hitnormal.wav")).unwrap(), existing);
        assert!(mapset.join("drum-hitnormal2.wav").is_file() && mapset.join("drum-hitnormal3.wav").is_file());
    }

    #[test]
    fn layered_conversion_keeps_a_free_snare_when_the_matching_index_is_taken_or_used_solo() {
        for solo in [true, false] {
            let scratch = Scratch::new("occupied-layer");
            let mut existing: Vec<(&str, &[u8])> = vec![("drum-hitnormal.wav", b"kick")];
            if !solo {
                existing.push(("soft-hitclap2.ogg", b"taken"));
            }
            let (mut app, _) = kick_and_snare(&scratch, true, &existing);
            if solo {
                app.doc_session.document.as_mut().unwrap().composer.apply("Solo snare", |h| {
                    h.remove_hit(MomentId(1), &lane(SampleSet::Drum, Hitsound::Normal, 0));
                    h.add_hit_with_volume(MomentId(1), lane(SampleSet::Soft, Hitsound::Clap, 0), 40);
                });
            }
            let plan = app.plan_drum_vst_render(VelocityExportMode::Tiered { max_interval: 20 }).unwrap();
            assert!(plan.jobs.iter().any(|j| j.filename == "soft-hitclap.wav"), "{plan:?}");
        }
    }

    #[test]
    fn occupied_conversion_review_matches_staged_files_and_protects_sibling_slots() {
        use crate::bounce_plan::BounceAudioFormat;
        use std::collections::BTreeMap;
        let scratch = Scratch::new("occupied-conversion-review");
        let sibling = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,3:0:2:0:\n";
        let original = b"occupied";
        let (mut app, root) = kick_and_snare(&scratch, true, &[("drum-hitnormal.wav", original), ("Sibling.osu", sibling)]);
        let mode = VelocityExportMode::Tiered { max_interval: 20 };
        let review =
            || app.review_drum_conversion(mode, BounceAudioFormat::Wav16, false, false).unwrap().recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        let checked = review();
        assert_eq!(checked.rows(), review().rows());
        assert_eq!(checked.rows().len(), 3);
        assert!(app.document().unwrap().pending.is_empty());
        assert!(checked.rows().iter().all(|r| r["filename"] != "drum-hitnormal2.wav"), "sibling slot claimed: {:?}", checked.rows());
        assert!(checked.rows().iter().any(|r| r["siblings"][0] == "Sibling.osu"));
        let plan = bounce(&mut app);
        let staged: BTreeMap<_, _> = app.document().unwrap().pending.files().map(|f| (f.name.clone(), std::fs::read(&f.path).unwrap())).collect();
        assert_eq!(staged.len(), checked.rows().len());
        assert_eq!(staged.values().collect::<std::collections::BTreeSet<_>>().len(), 3);
        assert!(staged.contains_key("soft-hitclap3.wav"));
        for (row, job) in checked.rows().iter().zip(&plan.jobs) {
            assert_eq!(row["filename"], job.filename);
            assert_eq!(row["pitch"], job.pitch);
            assert_eq!(row["velocity"], job.midi_velocity);
            assert_eq!(row["usageCount"], job.hit_count);
            assert!(staged.contains_key(&job.filename));
            assert!(!root.join(&job.filename).exists());
        }
        save(&mut app, scratch.path("backups"));
        assert_eq!(std::fs::read(root.join("drum-hitnormal.wav")).unwrap(), original);
        assert_eq!(std::fs::read(root.join("Sibling.osu")).unwrap(), sibling);
        assert!(!root.join("drum-hitnormal2.wav").exists());
        let wavs = || {
            std::fs::read_dir(&root)
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.extension().is_some_and(|ext| ext == "wav"))
                .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
                .collect::<BTreeMap<_, _>>()
        };
        let first = wavs();
        assert_eq!(first.len(), 4);
        let map = root.join("Map.osu");
        let saved = std::fs::read(&map).unwrap();
        save(&mut app, scratch.path("backups"));
        assert_eq!(wavs(), first);
        assert_eq!(std::fs::read(&map).unwrap(), saved);
        let mut reopened = open(&scratch, &map);
        let mut routes = HashMap::new();
        for hit in &plan.assignments {
            let slot = dawsu_hitsounding::rules::read_sample_file_name(&hit.filename).unwrap();
            let moment = reopened.document().unwrap().composer.hitsounds().moments().iter().find(|m| m.time().ms() == hit.time_ms).unwrap();
            assert!(moment.has_hit(&slot), "{slot:?} at {}", hit.time_ms);
            assert_eq!(moment.hit_volume(&slot), i32::from(hit.original_volume));
            routes.insert(slot, hit.pitch);
        }
        let (mut handle, _source) =
            drum_vst::DrumVstLiveHandle::new("vst-mock".into(), "Mock Kit".into(), "mock.vst3".into(), None, true, Box::new(NullProcessor));
        handle.set_routed_notes(routes);
        reopened.plugins.drum_vst = Some(handle);
        let repeated = bounce(&mut reopened);
        let files =
            |plan: &Vst3DrumExportPlan| plan.jobs.iter().map(|j| (j.pitch, j.midi_velocity, j.filename.clone())).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(files(&repeated), files(&plan));
        assert!(reopened.document().unwrap().pending.is_empty());
        save(&mut reopened, scratch.path("backups"));
        assert_eq!(wavs(), first);
        assert_eq!(std::fs::read(root.join("Sibling.osu")).unwrap(), sibling);
        assert_eq!(std::fs::read(&map).unwrap(), saved);
        // Same length, different audio on the independent kick layer.
        let changed = root.join("drum-hitnormal4.wav");
        let mut replacement = first["drum-hitnormal4.wav"].clone();
        *replacement.last_mut().unwrap() ^= 1;
        std::fs::write(&changed, &replacement).unwrap();
        let revised = bounce(&mut reopened);
        assert_eq!(reopened.document().unwrap().pending.files().count(), 1);
        assert_eq!(files(&revised).intersection(&files(&plan)).count(), 2);
        assert_eq!(std::fs::read(&changed).unwrap(), replacement);
        for (name, bytes) in staged {
            if name == "drum-hitnormal4.wav" {
                continue;
            }
            assert_eq!(std::fs::read(root.join(&name)).unwrap_or_else(|e| panic!("{name}: {e}")), bytes);
        }
    }
}
