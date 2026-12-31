use super::*;
use crate::tests::until;
use dawsu_test_support::Scratch;
use std::fs::File;

#[test]
fn status_and_cancel_state_transitions() {
    let mut mgr = StemSeparationManager::default();
    assert_eq!(mgr.current_state(), StemSeparationJobState::Idle);
    assert!(!mgr.is_running());

    let cancel = Arc::new(AtomicBool::new(false));
    let job = Arc::new(SharedJob {
        state: Mutex::new(StemSeparationJobState::Separating { chunk: 2, total_chunks: 10 }),
        cancel: cancel.clone(),
        generation: 1,
        song_path: None,
        song_key: None,
    });
    mgr.generation = 1;
    mgr.active = Some(job);
    assert!(mgr.is_running());

    mgr.cancel();
    assert!(cancel.load(Ordering::SeqCst));
    assert_eq!(mgr.current_state(), StemSeparationJobState::Cancelled);
    assert!(!mgr.is_running());

    // Mid-chunk cancellation stops separate_stereo_chunks cleanly
    let err = separate_stereo_chunks(&vec![0.0; 3000], &vec![0.0; 3000], 1000, 750, &cancel, |l, r, _, _| Ok((l.to_vec(), r.to_vec()))).unwrap_err();
    assert_eq!(err, "Cancelled");
}

#[test]
fn song_sha256_cache_reuses_unchanged_file_and_invalidates_on_change() {
    let scratch = dawsu_test_support::Scratch::new("stem-song-hash-cache");
    let song = scratch.path("audio.mp3");
    fs::write(&song, b"first-version-of-song").unwrap();

    let mgr = StemSeparationManager::default();
    let h1 = mgr.song_sha256_hex(&song).unwrap();
    let h2 = mgr.song_sha256_hex(&song).unwrap();
    assert_eq!(h1, h2);
    assert_eq!(h1, file_sha256_hex(&song).unwrap());

    // Different size invalidates the cached hash immediately.
    fs::write(&song, b"second-longer-version-of-song-bytes").unwrap();
    let h3 = mgr.song_sha256_hex(&song).unwrap();
    assert_ne!(h1, h3);
    assert_eq!(h3, file_sha256_hex(&song).unwrap());
}

const READY: &str = "Drum stem ready. Press T to flip between Song and Drums.";

fn tone(frames: usize, freq_hz: f32) -> Vec<f32> {
    (0..frames).map(|i| (2.0 * std::f32::consts::PI * freq_hz * i as f32 / 44_100.0).sin() * 0.5).collect()
}

/// A headless editor with `map.osu` and its decoded `song.wav` open, app data under the scratch.
fn open_map_with_song(scratch: &Scratch) -> Application {
    let map = scratch.path("map.osu");
    fs::write(
        &map,
        b"osu file format v14\n[General]\nMode:0\nAudioFilename: song.wav\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
    )
    .unwrap();
    let song = tone(44_100, 2000.0);
    write_stereo_wav_atomic(&scratch.path("song.wav"), &song, &song, TARGET_SAMPLE_RATE).unwrap();
    let data_root = scratch.path("data");
    let mut app = Application::headless();
    app.doc_session.project_root = Some(data_root.join("projects"));
    app.shell.data_root = data_root;
    app.request_open(map);
    until(&mut app, "the map and its song", |app| !app.jobs.busy && !app.jobs.song_loading);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    app
}

/// What the separation thread leaves behind: a `Done` job nobody has applied yet.
fn finish_job(app: &mut Application, song_path: Option<PathBuf>, stem_path: &Path) {
    app.plugins.stem_separation.generation += 1;
    let song_key = song_path.as_deref().and_then(|p| Some((p.parent()?.to_path_buf(), p.file_name()?.to_string_lossy().into_owned())));
    app.plugins.stem_separation.active = Some(Arc::new(SharedJob {
        state: Mutex::new(StemSeparationJobState::Done { stem_path: stem_path.to_string_lossy().into_owned() }),
        cancel: Arc::new(AtomicBool::new(false)),
        generation: app.plugins.stem_separation.generation,
        song_path,
        song_key,
    }));
}

#[test]
fn stem_separation_job_progress_tracks_running_states_and_ignores_terminal_or_other_songs() {
    let scratch = Scratch::new("stem-job-progress");
    let mut app = open_map_with_song(&scratch);
    assert!(app.stem_separation_job_progress().is_none(), "idle returns None");

    let key = app.open_song_key();
    assert!(key.is_some());

    let set_state = |app: &mut Application, song_key: Option<(PathBuf, String)>, state: StemSeparationJobState| {
        app.plugins.stem_separation.generation += 1;
        app.plugins.stem_separation.active = Some(Arc::new(SharedJob {
            state: Mutex::new(state),
            cancel: Arc::new(AtomicBool::new(false)),
            generation: app.plugins.stem_separation.generation,
            song_path: None,
            song_key,
        }));
    };

    set_state(&mut app, key.clone(), StemSeparationJobState::DownloadingModel { downloaded_bytes: 50, total_bytes: Some(200) });
    let (st, pct) = app.stem_separation_job_progress().expect("downloading progress");
    assert!(st.is_running());
    assert!((pct.unwrap() - 0.25).abs() < 1e-4);

    set_state(&mut app, key.clone(), StemSeparationJobState::Separating { chunk: 3, total_chunks: 4 });
    let (_, pct) = app.stem_separation_job_progress().expect("separating progress");
    assert!((pct.unwrap() - 0.5).abs() < 1e-4);

    set_state(&mut app, key.clone(), StemSeparationJobState::DownloadingRuntime { downloaded_bytes: 0, total_bytes: None });
    let (_, pct) = app.stem_separation_job_progress().expect("indeterminate download");
    assert!(pct.is_none());

    // Terminal states revert cleanly to None.
    for terminal in [
        StemSeparationJobState::Cancelled,
        StemSeparationJobState::Failed { message: "boom".into() },
        StemSeparationJobState::Done { stem_path: "drums.wav".into() },
    ] {
        set_state(&mut app, key.clone(), terminal);
        assert!(app.stem_separation_job_progress().is_none());
    }

    // Running job for a different song does not leak into the open map.
    set_state(&mut app, Some((scratch.path("other"), "other.wav".into())), StemSeparationJobState::Separating { chunk: 2, total_chunks: 4 });
    assert!(app.stem_separation_job_progress().is_none());
}

#[test]
fn stem_separation_poll_loads_a_finished_job_for_the_open_song_without_a_status_call() {
    let scratch = Scratch::new("stem-poll-done");
    let mut app = open_map_with_song(&scratch);
    let drums = tone(88_200, 90.0);
    let stem = scratch.path("data").join("stems").join("abc-drums.wav");
    write_stereo_wav_atomic(&stem, &drums, &drums, TARGET_SAMPLE_RATE).unwrap();
    assert!(!app.build_stem_separation_status().job_matches_open_song, "no job yet");

    let song = app.open_song_path();
    assert!(song.is_some());
    finish_job(&mut app, song, &stem);
    assert!(app.build_stem_separation_status().job_matches_open_song);
    let revision = app.editor_view.view_revision;
    app.poll();
    assert!(app.editor_view.view_revision > revision);
    assert!(app.build_stem_separation_status().active_stem_loaded, "a loading stem counts as loaded");
    // A tiny WAV can finish decoding inside the same poll; otherwise it is still loading.
    if app.playback.drum_stem_loading {
        assert_eq!(app.shell.status, "Loading drum stem…");
    } else {
        assert!(app.has_drum_stem());
    }
    until(&mut app, "the drum stem", |app| !app.playback.drum_stem_loading);
    assert!(app.has_drum_stem());
    assert_eq!(app.drum_stem_path(), Some(stem.as_path()));
    assert_eq!(app.shell.status, READY);

    // The job is applied once: the next poll does not load it again.
    let generation = app.playback.drum_stem_generation;
    app.poll();
    assert_eq!(app.playback.drum_stem_generation, generation);
    assert_eq!(app.shell.status, READY);
}

#[test]
fn stem_separation_poll_leaves_a_job_for_another_song_alone() {
    let scratch = Scratch::new("stem-poll-other-song");
    let mut app = open_map_with_song(&scratch);
    let drums = tone(4_410, 90.0);
    let stem = scratch.path("other-drums.wav");
    write_stereo_wav_atomic(&stem, &drums, &drums, TARGET_SAMPLE_RATE).unwrap();
    finish_job(&mut app, Some(scratch.path("other.wav")), &stem);
    assert!(!app.build_stem_separation_status().job_matches_open_song);
    app.poll();
    assert!(!app.playback.drum_stem_loading);
    assert!(!app.has_drum_stem());
    assert_ne!(app.shell.status, "Loading drum stem…");
    // Settled once, so later polls do not resolve the song path again every tick.
    assert!(!app.plugins.stem_separation.has_unapplied_done());
}

#[test]
fn stem_separation_status_counts_a_stem_still_decoding_as_loaded() {
    let scratch = Scratch::new("stem-status-loading");
    let mut app = open_map_with_song(&scratch);
    let drums = tone(4_410, 90.0);
    let stem = scratch.path("drums.wav");
    write_stereo_wav_atomic(&stem, &drums, &drums, TARGET_SAMPLE_RATE).unwrap();
    app.load_drum_stem(stem);
    // The decode result lands only on the next poll, so this is the "Load cached drums" answer.
    assert!(!app.has_drum_stem());
    assert!(app.build_stem_separation_status().active_stem_loaded);
}

#[test]
fn stem_separation_poll_loads_nothing_when_the_open_map_has_no_song() {
    let scratch = Scratch::new("stem-poll-no-song");
    let mut app = open_map_with_song(&scratch);
    app.doc_session.document.as_mut().unwrap().path = scratch.path("elsewhere").join("map.osu");
    assert!(app.open_song_path().is_none());
    let drums = tone(4_410, 90.0);
    let stem = scratch.path("drums.wav");
    write_stereo_wav_atomic(&stem, &drums, &drums, TARGET_SAMPLE_RATE).unwrap();
    finish_job(&mut app, Some(scratch.path("song.wav")), &stem);
    app.poll();
    assert!(!app.playback.drum_stem_loading);
    assert!(!app.has_drum_stem());
}

#[test]
fn stem_separation_status_counts_the_bytes_still_to_download() {
    if std::env::var_os("ORT_DYLIB_PATH").is_some() || dawsu_stems::onnxruntime_package_entry().is_err() {
        return; // An explicit user library, or no pinned build for this platform.
    }
    let scratch = Scratch::new("stem-download-bytes");
    let mut app = Application::headless();
    app.shell.data_root = scratch.path("app_data");
    assert_eq!(app.build_stem_separation_status().download_bytes_needed, 287_015_333);

    fs::create_dir_all(models_dir(&app.shell.data_root)).unwrap();
    let (_, _, runtime_size) = dawsu_stems::onnxruntime_package_entry().unwrap();
    File::create(models_dir(&app.shell.data_root).join(onnxruntime_lib_filename())).unwrap().set_len(runtime_size).unwrap();
    assert_eq!(app.build_stem_separation_status().download_bytes_needed, 165_612_636);

    File::create(default_model_path(&app.shell.data_root)).unwrap().set_len(DEFAULT_MODEL_SIZE).unwrap();
    assert_eq!(app.build_stem_separation_status().download_bytes_needed, 0);
}
