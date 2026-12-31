use super::*;

#[test]
fn the_open_difficulty_matches_in_any_case() {
    let open = Path::new("C:/Songs/Map/Artist - Song (Me) [Keysounds].osu");
    assert!(crate::keysound_ops::same_file_name(open, Path::new("C:/Songs/Map/artist - song (me) [keysounds].osu")));
    assert!(!crate::keysound_ops::same_file_name(open, Path::new("C:/Songs/Map/Artist - Song (Me) [Hard].osu")));
}
use crate::tests::{SilentProcessor, open, poll_until};
use crate::{ColorSchemePreference, Preferences};
use dawsu_editor_composer::VolumeScope;
use dawsu_foundation::SampleIdentity;
use dawsu_test_support::Scratch;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

const MINIMAL_MAP: &str = "\
osu file format v14

[General]
Mode: 0

[Metadata]
Title: Async Test
Artist: Tester
Creator: Mapper
Version: Normal

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,0,1,0,0:0:0:0:
256,192,500,1,0,0:0:0:0:
";

fn opened(app: &mut Application) {
    poll_until(app, "the difficulty", |app| app.document().is_some() && !app.is_busy());
}

fn finish_jobs(app: &mut Application) {
    poll_until(app, "the background jobs", |app| !app.has_active_background_jobs());
}

/// The map with a pretend plug-in host that cannot start.
fn open_with_dummy_host(scratch: &Scratch) -> Application {
    let map = scratch.path("Normal.osu");
    std::fs::write(&map, MINIMAL_MAP).unwrap();
    let dummy_host = scratch.path("dummy-vst3-host.exe");
    std::fs::write(&dummy_host, b"").unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(dummy_host);
    app.open_now(crate::OpenSource::Map(map));
    opened(&mut app);
    app
}

/// A drum plug-in that plays this lane with note 36. Its source has to live as long.
fn silent_kit(lane: &SampleIdentity) -> (crate::drum_vst::DrumVstLiveHandle, crate::drum_vst::DrumVstLiveSource) {
    let (mut kit, source) = crate::drum_vst::DrumVstLiveHandle::new("id".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(SilentProcessor));
    kit.set_routed_notes([(lane.clone(), 36)].into());
    (kit, source)
}

/// A Save gives the document a new generation, but the difficulty and its effects stay.
#[test]
fn an_effect_that_loads_during_a_save_is_kept_and_one_that_loads_during_a_close_is_not() {
    let scratch = Scratch::new("fx-load-save");
    let map = scratch.path("map.osu");
    std::fs::write(&map, MINIMAL_MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    opened(&mut app);
    let slot: FxSlotConfig = serde_json::from_str(r#"{"slot_id":"fx-1","plugin_path":"C:/Gone.vst3","name":"Gone"}"#).unwrap();
    for closes in [false, true] {
        let saved = MixerFxSession { strips: [("master".to_owned(), vec![slot.clone()])].into() };
        let loading = app.begin_mixer_fx_restore_session(Some(saved));
        let (send, recv) = mpsc::channel();
        app.jobs.async_jobs.mixer_fx_restore.push(recv);
        let (_adding, added) = mpsc::channel();
        app.jobs.async_jobs.mixer_fx_add = Some(added);
        let seq = app.jobs.async_jobs.mixer_fx_load_seq;
        if closes {
            app.unload_all_mixer_fx();
        } else {
            app.doc_session.document_generation += 1;
        }
        let loaded = send.send(MixerFxRestoreWorkerOutput { seq, outcomes: vec![(loading[0].clone(), Err("the file is gone".into()))] });
        app.poll();
        assert_eq!(loaded.is_err(), closes);
        assert_eq!(app.jobs.async_jobs.is_adding_mixer_fx(), !closes, "the next difficulty can add effects at once");
        assert_eq!(app.ensure_no_effect_loads().is_err(), !closes, "a bounce waits for the effect that is being added");
        assert_eq!(app.start_mixer_write().unwrap_err().starts_with("Wait until the effect is loaded"), !closes, "so does the list of new versions");
        if !closes {
            assert_eq!(app.mixer_fx_snapshot().strips["master"][0].unavailable_reason.as_deref(), Some("the file is gone"), "the load counts");
        }
    }
}

#[test]
fn cached_drum_take_commits_without_reopening_the_instrument() {
    check_cached_take(false);
}

#[test]
fn cached_drum_take_rejects_replaced_audio_after_preview() {
    check_cached_take(true);
}

fn check_cached_take(replace: bool) {
    let scratch = Scratch::new("late-preview");
    let path = scratch.path("map.osu");
    let existing = scratch.path("normal-hitnormal3.wav");
    let pcm = vec![0.31; 2048];
    let bytes = crate::bounce_plan::encode_wav16_stereo(&pcm, 44100);
    if replace {
        std::fs::write(&existing, &bytes).unwrap();
        std::fs::write(&path, MINIMAL_MAP.replace("0:0:0:0:", "1:0:3:0:")).unwrap();
    } else {
        std::fs::write(&path, MINIMAL_MAP).unwrap();
    }
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path);
    let lane = app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).hits().next().unwrap().clone();
    let (kit, _source) = silent_kit(&lane);
    app.plugins.drum_vst = Some(kit);
    let mode = VelocityExportMode::ExactPerVolume;
    let format = BounceAudioFormat::Wav16;
    let review = app.review_drum_conversion(mode, BounceAudioFormat::OggVorbis, true, true).unwrap().recv().unwrap().unwrap();
    assert_eq!(review.rows().len(), 1);
    assert_eq!(review.max_wav_bytes(), 1_920_044);
    assert!(review.rows()[0]["filename"].as_str().unwrap().ends_with(".ogg"));
    assert_eq!(review.rows()[0]["pitch"], 36);
    app.plugins.drum_vst.as_ref().unwrap().set_choke_groups([(36, 2)].into());
    assert!(app.preview_reviewed_drums(review).unwrap_err().contains("changed"));
    let (plan, hit_sources) = app.plan_drum_vst_render_with_sources(mode).unwrap();
    assert_eq!(plan.jobs.len(), 1);
    let name = plan.jobs[0].filename.clone();
    let mut staged_samples = vec![DrumVstProcessedSample {
        reused: false,
        name: name.clone(),
        bytes: bytes.clone(),
        clip: Arc::new(dawsu_audio::AudioClip { samples: pcm, channels: 2, sample_rate: 44100 }),
    }];
    let mut outputs = vec![BounceOutput { path: scratch.path(&name), frames: 1024, sample_rate: 44100, peak: 0.31, truncated: false }];
    let revision = DrumRevision::capture(&app).unwrap();
    let (send, recv) = mpsc::channel();
    app.jobs.async_jobs.drum_vst_bounce = Some(recv);
    let original = plan.clone();
    let mut plan = plan;
    let inputs = app.drum_render_inputs().unwrap();
    crate::app_drum_vst::reuse_matching_slots(&inputs.root, &inputs.pending, &hit_sources, &mut plan, &mut outputs, &mut staged_samples).unwrap();
    let name = plan.jobs[0].filename.clone();
    let payload = build_drum_vst_preview_json(&plan, 0, &staged_samples);
    assert_eq!(payload["samples"][0]["reused"], replace);
    if replace {
        assert_eq!(payload["bouncedBytes"], 0);
        let mut changed = bytes.clone();
        *changed.last_mut().unwrap() ^= 1;
        std::fs::write(&existing, changed).unwrap();
    }
    let take = Box::new(DrumTake {
        revision: revision.clone(),
        state: None,
        settings: (mode, format, true, true),
        original,
        plan,
        outputs,
        hit_sources,
        staged_samples,
    });
    send.send(Ok(DrumVstBounceWorkerDone::Preview { revision, payload, take: Some(take) })).unwrap();
    app.poll_async_jobs();
    assert!(app.take_drum_vst_bounce_result().unwrap().is_ok());
    assert_eq!(app.drum_take_clip(&name).unwrap().samples[0], 0.31);
    assert!(app.spawn_drum_vst_bounce(mode, format, false, true, false).is_err());
    app.spawn_drum_vst_bounce(mode, format, true, true, false).unwrap();
    poll_until(&mut app, "the drum bounce", |app| app.jobs.async_jobs.drum_vst_bounce_result.is_some());
    if replace {
        assert!(app.take_drum_vst_bounce_result().unwrap().unwrap_err().contains("normal-hitnormal3.wav changed"));
        assert!(app.document().unwrap().pending.is_empty());
        assert_ne!(std::fs::read(existing).unwrap(), bytes);
        return;
    }
    assert!(matches!(app.take_drum_vst_bounce_result(), Some(Ok(DrumVstBounceOutcome::Rendered { .. }))));
    assert_eq!(std::fs::read(&app.document().unwrap().pending.get(&name).unwrap().path).unwrap(), bytes);
}

#[test]
fn delayed_drum_preview_rejects_edits_and_rerouting_on_same_map() {
    let scratch = Scratch::new("late-preview");
    let path = scratch.path("map.osu");
    std::fs::write(&path, MINIMAL_MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path);
    let lane = app.document().unwrap().composer.lanes[0].clone();
    let (kit, _source) = silent_kit(&lane);
    app.plugins.drum_vst = Some(kit);
    for case in ["unchanged", "edit", "routing", "mute", "choke", "kit"] {
        let revision = DrumRevision::capture(&app).unwrap();
        let (send, receive) = mpsc::channel();
        app.jobs.async_jobs.drum_vst_bounce = Some(receive);
        let kit = app.plugins.drum_vst.as_mut().unwrap();
        match case {
            "edit" => {
                app.doc_session.document.as_mut().unwrap().composer.apply("gain", |hits| {
                    hits.set_volume(dawsu_hitsounding::MomentId(0), 40);
                });
            }
            "routing" => kit.set_routed_notes([(lane.clone(), 38)].into()),
            "mute" => kit.set_lane_vst_muted(&lane, true),
            "choke" => kit.set_choke_groups([(38, 1)].into()),
            "kit" => app.doc_session.document.as_mut().unwrap().drum_map_json = Some("{}".into()),
            _ => {}
        }
        send.send(Ok(DrumVstBounceWorkerDone::Preview { revision, payload: json!({}), take: None })).unwrap();
        app.poll_async_jobs();
        assert_eq!(app.take_drum_vst_bounce_result().unwrap().is_ok(), case == "unchanged", "{case}");
    }
}

#[test]
fn legacy_v13_preferences_deserialize_defaults_and_new_setters_roundtrip() {
    let legacy_json = r#"{
            "recent": [],
            "songs_folder": "",
            "default_samples": "",
            "device": null,
            "song_gain": 0.7,
            "song_muted": false,
            "master_gain": 0.2,
            "audition": true,
            "follow": false,
            "return_on_stop": true,
            "show_browser": true,
            "show_inspector": true,
            "show_controller": true,
            "used_only": false,
            "lane_names": true,
            "object_lines": false,
            "classic_browser": false,
            "theme": 0,
            "key_preset": "DAW",
            "key_overrides": {},
            "protect_hitnormals": false,
            "clean_redundant_greenlines": false
        }"#;
    let prefs: Preferences = serde_json::from_str(legacy_json).expect("legacy prefs");
    assert_eq!(prefs.ui_scale_pct, 100);
    assert_eq!(prefs.color_scheme, None);
    assert_eq!(prefs.midi_input_port, None);
    assert!(!prefs.setup_checklist_dismissed);
    assert!(!prefs.practice_tried);
    assert_eq!(prefs.preview_skin, None);
    assert_eq!(prefs.autosave_interval_secs, 30, "a missing field is the 30 s default, not Off");

    let mut app = Application::headless();
    let mut custom = BTreeMap::new();
    custom.insert("accent".to_string(), [210.0, 80.0, 90.0]);
    let scheme = Some(ColorSchemePreference { preset: Some("midnight".into()), custom_hsb: custom });
    app.update_preferences(|prefs| {
        prefs.ui_scale_pct = 90;
        prefs.color_scheme = scheme.clone();
        prefs.setup_checklist_dismissed = true;
        prefs.practice_tried = true;
        prefs.preview_skin = Some("classic".into());
    });
    app.set_midi_input_port(Some("Launchpad".into()));
    app.set_autosave_interval_secs(999);
    assert_eq!(app.preferences().autosave_interval_secs, 120);
    app.set_autosave_interval_secs(5);
    assert_eq!(app.preferences().autosave_interval_secs, 15);

    let roundtrip: Preferences = serde_json::from_str(&serde_json::to_string(app.preferences()).unwrap()).unwrap();
    assert_eq!(roundtrip.ui_scale_pct, 90);
    assert_eq!(roundtrip.color_scheme, scheme);
    assert_eq!(roundtrip.midi_input_port.as_deref(), Some("Launchpad"));
    assert!(roundtrip.setup_checklist_dismissed);
    assert!(roundtrip.practice_tried);
    assert_eq!(roundtrip.preview_skin.as_deref(), Some("classic"));
    assert_eq!(roundtrip.autosave_interval_secs, 15);
}

#[test]
fn view_state_token_bumps_when_persist_preferences_is_false_across_audited_mutators() {
    let scratch = Scratch::new("slice0-view-token");
    let map = scratch.path("Normal.osu");
    std::fs::write(&map, MINIMAL_MAP).unwrap();

    let mut app = Application::headless();
    app.open_now(crate::OpenSource::Map(map.clone()));
    opened(&mut app);

    macro_rules! assert_token_bumps {
        ($label:literal, $op:expr) => {{
            let before = app.view_state_token();
            $op;
            let after = app.view_state_token();
            assert_ne!(before, after, "ViewStateToken did not bump after {}", $label);
        }};
    }

    assert_token_bumps!("save_preferences(!persist)", app.save_preferences());
    assert_token_bumps!("set_normal_protection", app.set_normal_protection(true));
    assert_token_bumps!("set_reload_osu_after_save", app.set_reload_osu_after_save(true));
    assert_token_bumps!("set_auto_check_updates", app.set_auto_check_updates(false));
    assert_token_bumps!("set_autosave_interval_secs", app.set_autosave_interval_secs(15));
    let kick = crate::SelectionVolumeScope::SelectedLanes(BTreeSet::from([SampleIdentity::File("kick.wav".into())]));
    assert_token_bumps!("set_selection_volume_scope", app.set_selection_volume_scope(kick).unwrap());
    assert_token_bumps!("set_export_settings", app.set_export_settings(crate::ExportSettings::default()).unwrap());
    assert_token_bumps!("keysound_history.mark_saved", app.keysound.keysound_history.mark_saved(scratch.path("p.dawsuks"), vec![1, 2]));
    let t1 = app.keysounds_add_track("Lead", None);
    let t2 = app.keysounds_add_track("Pad", None);
    assert_ne!(t1, t2);
    assert_token_bumps!("keysounds_action select_track", crate::keysound_session::handle(&mut app, &json!({ "kind": "select_track", "trackId": t2 })).unwrap());

    app.set_song_loading_for_test(true);
    assert_token_bumps!("play_pause_from(song_loading)", app.play_pause_from(Some(10.0)));
    assert_token_bumps!("play_from(song_loading)", app.play_from(20.0));
    app.set_song_loading_for_test(false);

    assert_token_bumps!("close_document", app.close_document());
    let _ = VolumeScope::All;
}

#[test]
fn a_drum_vst_that_never_loaded_does_not_become_the_sessions_one() {
    let scratch = Scratch::new("slice0-drum-vst-load-fail");
    let map = scratch.path("Normal.osu");
    std::fs::write(&map, MINIMAL_MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.open_now(crate::OpenSource::Map(map));
    opened(&mut app);
    assert!(app.plugins.drum_vst_saved.is_none());

    app.spawn_load_drum_vst(scratch.path("missing.vst3"), None);
    assert!(app.has_active_background_jobs());
    finish_jobs(&mut app);
    assert!(app.drum_vst().is_none());
    assert!(app.plugins.drum_vst_saved.is_none(), "a plug-in that never loaded must not become the session's drum VST3");
    assert!(!app.jobs.async_jobs.drum_vst_write_session_on_attach);
}

#[test]
fn has_active_background_jobs_reports_accurately() {
    let mut app = Application::headless();
    assert!(!app.has_active_background_jobs());

    app.set_busy_for_test(true);
    assert!(app.has_active_background_jobs());
    app.set_busy_for_test(false);
    assert!(!app.has_active_background_jobs());

    app.set_song_loading_for_test(true);
    assert!(app.has_active_background_jobs());
    app.set_song_loading_for_test(false);
    assert!(!app.has_active_background_jobs());
}

/// PL-FINDING-11: each file-writing job keeps the window open, while `is_busy` stays narrow.
#[test]
fn has_disk_write_in_flight_counts_bounces() {
    let mut app = Application::headless();
    assert!(!app.has_disk_write_in_flight());

    let (_drum_send, drum_recv) = mpsc::channel();
    app.jobs.async_jobs.drum_vst_bounce = Some(drum_recv);
    assert!(app.has_disk_write_in_flight(), "Drum VST3 bounce writes renders");
    assert!(!app.is_busy());
    app.jobs.async_jobs.drum_vst_bounce = None;

    let (_keys_send, keys_recv) = mpsc::channel();
    app.jobs.async_jobs.keysounds_bounce = Some(keys_recv);
    assert!(app.has_disk_write_in_flight(), "keysound bounce writes WAVs into the mapset");
    assert!(!app.is_busy());
    app.jobs.async_jobs.keysounds_bounce = None;

    assert!(!app.has_disk_write_in_flight());
}

#[test]
fn nonblocking_vst3_scan_keysounds_bounce_cancel_and_close() {
    let scratch = Scratch::new("slice0-async-jobs");
    let empty_vst_dir = scratch.path("vst3-empty");
    std::fs::create_dir_all(&empty_vst_dir).unwrap();
    std::fs::write(scratch.path("kick.wav"), crate::bounce_plan::encode_wav16_stereo(&[0.25, 0.25, -0.25, -0.25], 44_100)).unwrap();
    let map = scratch.path("Normal.osu");
    std::fs::write(
        &map,
        "\
osu file format v14

[General]
Mode: 0

[Metadata]
Title: Async Test
Artist: Tester
Creator: Mapper
Version: Normal

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,0,1,0,0:0:0:0:kick.wav
",
    )
    .unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.open_now(crate::OpenSource::Map(map.clone()));
    opened(&mut app);
    app.reset_fresh_open_for_tests();
    let map_canonical = app.document().unwrap().path.clone();

    // 1. Non-blocking VST3 scan
    app.set_drum_vst_search_dirs(vec![empty_vst_dir]);
    app.spawn_vst3_scan(false);
    assert!(app.has_active_background_jobs());
    finish_jobs(&mut app);
    let scan = app.take_vst3_scan_result().expect("scan result").expect("ok");
    assert!(scan.plugins.is_empty());
    // A second caller that started the same scan polls after the first took the result.
    let again = app.poll_vst3_scan().expect("no scan runs, so the cached list answers").expect("ok");
    assert!(again.plugins.is_empty());
    app.spawn_vst3_scan(false);
    assert!(app.poll_vst3_scan().is_none(), "a running scan has no answer yet");
    finish_jobs(&mut app);
    assert!(app.poll_vst3_scan().expect("finished").is_ok());

    // 2. Non-blocking keysounds preview & immediate cancellation
    let tid = app.keysounds_add_track("Piano", None);
    crate::keysound_session::handle(
        &mut app,
        &json!({
            "kind": "add_note",
            "trackId": tid,
            "startMs": 0.0,
            "endMs": 200.0,
            "pitch": 60,
            "velocity": 100
        }),
    )
    .unwrap();
    app.spawn_keysounds_bounce(json!({}), true).unwrap();
    assert!(app.has_active_background_jobs());
    finish_jobs(&mut app);
    let preview = app.take_keysounds_bounce_result().expect("preview result").expect("preview ok");
    assert!(preview.get("bouncePreview").is_some());
    // The preview names the `[Keysounds]` file Commit writes and says whether it is there
    // (PL-FINDING-48), so the dialog never repeats the naming rule.
    let target = &preview["bouncePreview"]["targetFile"];
    let target_name = target["name"].as_str().expect("the preview names its target file").to_string();
    assert!(target_name.ends_with("[Keysounds].osu"), "{target_name}");
    assert_eq!((target["exists"].as_bool(), target["isOpen"].as_bool()), (Some(false), Some(false)));
    let target_path = map_canonical.with_file_name(&target_name);
    std::fs::copy(&map_canonical, &target_path).unwrap();
    app.spawn_keysounds_bounce(json!({}), true).unwrap();
    finish_jobs(&mut app);
    let again = app.take_keysounds_bounce_result().expect("preview result").expect("preview ok");
    assert_eq!(again["bouncePreview"]["targetFile"]["exists"], json!(true), "a [Keysounds] file already there");
    std::fs::remove_file(&target_path).unwrap();

    // A second bounce while one runs is refused: both share `bounce_cancel`, so starting
    // another would un-cancel the first and drop its result.
    app.spawn_keysounds_bounce(json!({}), true).unwrap();
    let second = app.spawn_keysounds_bounce(json!({}), true);
    assert!(second.is_err(), "a second bounce must be refused while one runs");
    app.keysound.bounce_cancel.cancel();
    assert!(app.spawn_keysounds_bounce(json!({}), true).is_err());
    assert!(app.keysound.bounce_cancel.is_cancelled(), "a refused spawn leaves the cancel standing");
    finish_jobs(&mut app);
    let _ = app.take_keysounds_bounce_result().expect("first bounce result");

    app.spawn_keysounds_bounce(json!({}), false).unwrap();
    app.keysound.bounce_cancel.cancel();
    finish_jobs(&mut app);
    let cancelled = app.take_keysounds_bounce_result().expect("cancelled bounce").unwrap_err();
    assert!(cancelled.contains("cancelled"));

    // 3. Non-blocking close_document_nonblocking
    app.close_document_nonblocking();
    assert!(app.document().is_none());
    finish_jobs(&mut app);
}

#[test]
fn open_restores_persisted_mixer_fx_nonblockingly_and_reports_unavailable_without_hanging() {
    let scratch = Scratch::new("slice0-mixer-fx-open-restore");
    let projects = scratch.path("projects");
    let map = scratch.path("Normal.osu");
    std::fs::write(&map, MINIMAL_MAP).unwrap();

    let missing_vst = scratch.path("missing-reverb.vst3");
    let mut proj = crate::project::Project::load(&projects, None, &map).unwrap();
    let mut settings = proj.settings.clone();
    let mut session = MixerFxSession::default();
    session.strips.insert(
        "master".into(),
        vec![FxSlotConfig {
            slot_id: "fx-1".into(),
            plugin_path: missing_vst.to_string_lossy().into_owned(),
            plugin_uid: None,
            name: "Missing Reverb".into(),
            bypassed: false,
            wet_dry: 1.0,
            active_bank: crate::mixer_fx::AbBank::A,
            state_a_b64: None,
            state_b_b64: None,
            pinned: false,
        }],
    );
    settings.mixer_fx = Some(session);
    proj.save(settings).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.doc_session.project_root = Some(projects.clone());
    app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(scratch.path("missing-dawsu-vst3-host.exe"));

    app.open_now(crate::OpenSource::Map(map.clone()));
    opened(&mut app);
    finish_jobs(&mut app);

    let snap = app.mixer_fx_snapshot();
    let slots = snap.strips.get("master").expect("master slot restored");
    assert_eq!(slots.len(), 1);
    assert!(!slots[0].available);
    assert!(
        slots[0].unavailable_reason.as_deref().is_some_and(|r| !r.is_empty() && r != "Not initialized"),
        "unexpected reason: {:?}",
        slots[0].unavailable_reason
    );
    app.close_document_nonblocking();
    finish_jobs(&mut app);

    // Also test async worker restore path when `host_executable` exists on disk.
    let dummy_host = scratch.path("dummy-restore-host.exe");
    std::fs::write(&dummy_host, b"").unwrap();
    let mut async_app = Application::headless_with_projects(scratch.path("data2"));
    async_app.doc_session.project_root = Some(projects);
    async_app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(dummy_host);
    async_app.open_now(crate::OpenSource::Map(map));
    opened(&mut async_app);
    finish_jobs(&mut async_app);
    let snap2 = async_app.mixer_fx_snapshot();
    let slots2 = snap2.strips.get("master").expect("worker restore slot");
    assert_eq!(slots2.len(), 1);
    assert!(!slots2[0].available);
    assert!(
        slots2[0].unavailable_reason.as_deref().is_some_and(|r| !r.is_empty() && r != "Not initialized"),
        "unexpected worker reason: {:?}",
        slots2[0].unavailable_reason
    );
}

#[test]
fn async_mixer_fx_add_insert_single_flight_and_missing_plugin_error() {
    let scratch = Scratch::new("slice0-mixer-fx-add-async");
    let mut app = open_with_dummy_host(&scratch);

    let missing = scratch.path("missing-eq.vst3").to_string_lossy().into_owned();
    app.spawn_mixer_fx_add_insert("master", missing.clone(), None, Some("EQ".into())).unwrap();
    assert!(app.has_active_background_jobs());
    assert!(
        app.spawn_mixer_fx_add_insert("master", missing, None, Some("EQ2".into())).is_err(),
        "concurrent mixer FX add must be refused while one is in flight"
    );
    finish_jobs(&mut app);
    let err = app.take_mixer_fx_job_result().expect("mixer FX add outcome").unwrap_err();
    assert!(!err.is_empty());
}

#[test]
fn task04_guards_sweep_keysounds_vst3_drum_bounce_scan_and_keymap() {
    let scratch = Scratch::new("slice0-task04-guards");
    let mut app = open_with_dummy_host(&scratch);

    // 1. keymap_mut bumps ViewStateToken
    let before = app.view_state_token();
    let _ = app.keymap_mut();
    assert_ne!(before, app.view_state_token());

    // 2. Non-preview spawn_keysounds_bounce refuses active sweep immediately without blocking
    //    and leaves a standing bounce_cancel untouched.
    let (sweep_tx, sweep_rx) = mpsc::channel();
    app.jobs.sweep = Some(sweep_rx);
    app.keysound.bounce_cancel.cancel();
    let t0 = Instant::now();
    let refused = app.spawn_keysounds_bounce(json!({}), false);
    assert!(refused.is_err(), "must refuse while sweep is running");
    assert!(t0.elapsed() < Duration::from_secs(1), "must not block waiting on sweep");
    assert!(app.keysound.bounce_cancel.is_cancelled());
    drop(sweep_tx);
    app.jobs.sweep = None;
    app.keysound.bounce_cancel.reset();

    // 3. spawn_drum_vst_bounce refuses missing drum instrument and concurrent keysounds bounce
    assert!(app.spawn_drum_vst_bounce(VelocityExportMode::ExactPerVolume, BounceAudioFormat::Wav16, true, true, true).is_err());
    let (bounce_tx, bounce_rx) = mpsc::channel();
    app.jobs.async_jobs.keysounds_bounce = Some(bounce_rx);
    assert!(app.spawn_drum_vst_bounce(VelocityExportMode::ExactPerVolume, BounceAudioFormat::Wav16, true, true, true).is_err());
    drop(bounce_tx);
    app.jobs.async_jobs.keysounds_bounce = None;

    // 4. spawn_keysounds_load_vst3 validates track, blocks concurrent loads, and settles error
    assert!(app.spawn_keysounds_load_vst3(999_999, scratch.path("missing.vst3"), None, "Missing".into()).is_err());
    let tid = app.keysounds_add_track("Lead", None);
    app.spawn_keysounds_load_vst3(tid, scratch.path("missing.vst3"), None, "Missing".into()).unwrap();
    assert!(app.spawn_keysounds_load_vst3(tid, scratch.path("missing2.vst3"), None, "Missing2".into()).is_err());
    finish_jobs(&mut app);
    let err = app.jobs.async_jobs.keysounds_vst3_load_result.take().expect("keysounds vst3 load result").unwrap_err();
    assert!(!err.is_empty());

    // 5. spawn_vst3_scan skips when a scan is already active
    let (scan_tx, scan_rx) = mpsc::channel();
    app.jobs.async_jobs.vst3_scan = Some(scan_rx);
    app.spawn_vst3_scan(false);
    assert!(
        scan_tx
            .send(Ok((
                Vst3ScanReport { discovered_paths: Vec::new(), plugins: Vec::new(), skipped: Vec::new(), blocked: Vec::new(), sidecar_available: false },
                Vst3Blacklist::default(),
                false
            )))
            .is_ok(),
        "existing scan channel must remain intact when duplicate spawn_vst3_scan is ignored"
    );
    finish_jobs(&mut app);
    assert!(app.take_vst3_scan_result().is_some());

    // 6. poll_keysounds_vst3_load transitions pending -> settled -> cancelled
    app.spawn_keysounds_load_vst3(tid, scratch.path("missing-ks-poll.vst3"), None, "MissingKs".into()).unwrap();
    finish_jobs(&mut app);
    let ks_err = app.poll_keysounds_vst3_load().expect("settled keysounds load result").unwrap_err();
    assert!(!ks_err.is_empty());
    assert_eq!(
        app.poll_keysounds_vst3_load(),
        Some(Err("Keysounds VST3 load was cancelled.".into())),
        "second poll with no active load must report cancelled instead of hanging"
    );

    // 7. poll_drum_vst_load tracks monotonic generation, settled errors, and document switches
    let gen1 = app.spawn_load_drum_vst(scratch.path("missing-drum.vst3"), None);
    let gen2 = app.spawn_load_drum_vst(scratch.path("missing-drum-2.vst3"), None);
    assert!(gen2 != gen1);
    assert!(app.poll_drum_vst_load(gen1).is_some_and(|r| r.is_err()), "superseded generation must settle immediately with an error");
    poll_until(&mut app, "the drum VST3", |a| !a.is_drum_vst_loading());
    let drum_err = app.poll_drum_vst_load(gen2).expect("settled drum load result").unwrap_err();
    assert!(!drum_err.is_empty());

    // A settled Ok result from Doc #1 must never leak across opening Doc #2, even if
    // document_generation catches up to the old drum_vst_generation.
    let gen3 = app.spawn_load_drum_vst(scratch.path("missing-drum-3.vst3"), None);
    poll_until(&mut app, "the drum VST3", |a| !a.is_drum_vst_loading());
    app.jobs.async_jobs.drum_vst_load_result = Some(Ok(()));
    let map2 = scratch.path("map2.osu");
    std::fs::write(&map2, MINIMAL_MAP).unwrap();
    app.open_now(crate::OpenSource::Map(map2.clone()));
    poll_until(&mut app, "the second map", |a| !a.is_busy() && a.document().and_then(|d| d.path.file_name()) == map2.file_name());
    assert!(
        app.poll_drum_vst_load(gen3).is_some_and(|r| r.is_err()),
        "opening a new map must advance drum_vst_generation monotonically and clear stale results"
    );
}
