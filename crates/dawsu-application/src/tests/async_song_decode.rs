use super::{open, stored, until};
use crate::*;
use dawsu_test_support::{Scratch, wav16};

fn test_wav(frames: u32) -> Vec<u8> {
    let ramp: Vec<i16> = (0..frames).map(|i| (((i % 100) as f32 / 100.0) * 16_000.0) as i16).collect();
    wav16(48_000, 1, &ramp)
}

/// Waits for a map that opens already. It has to open without an error.
fn wait_open(app: &mut Application) {
    super::wait(app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

fn wait_song(app: &mut Application) {
    until(app, "the song", |app| !app.jobs.song_loading);
}

fn wait_drum_vst(app: &mut Application) {
    until(app, "the drum VST3", |app| !app.plugins.drum_vst_loading);
}

#[test]
fn document_is_open_and_editable_before_song_ready_and_pending_play_starts_on_arrival() {
    let scratch = Scratch::new("async-song-ready");
    let map = scratch.path("Map.osu");
    std::fs::write(&map, ONE_HIT_MAP).unwrap();
    // 4 seconds of audio so song duration (4000 ms) exceeds document duration (3000 ms).
    std::fs::write(scratch.path("song.wav"), test_wav(48_000 * 4)).unwrap();

    let hold = Arc::new(AtomicBool::new(true));
    let mut app = Application::headless();
    app.jobs.song_decode_hold = Some(hold.clone());
    open(&mut app, map);

    assert!(app.document().is_some());
    assert!(!app.jobs.busy);
    assert!(app.jobs.song_loading);
    assert!(app.playback.song.is_none());
    assert!(app.playback.waveform.is_empty());
    assert_eq!(app.duration_ms(), 3000.0);

    // Edits work immediately while the song is still decoding.
    let hit_lane = app.document().unwrap().composer.hitsounds().moments()[0].hits().next().unwrap().clone();
    app.select_hit(HitKey { moment: 0, lane: hit_lane }, false);
    app.selection_volume(55, false);
    assert!(app.is_dirty());
    assert_eq!(app.document().unwrap().composer.hitsounds().moments()[0].volume(), 55);

    // Pressing Play while song_loading queues playback rather than starting out of sync.
    app.play_pause_from(Some(250.0));
    assert!(app.jobs.pending_play_on_song);
    assert_eq!(app.playback.started_play_count, 0);
    assert_eq!(app.shell.status, "Loading song…");
    assert_eq!(app.position_ms(), 250.0);

    let rev_before = app.waveform_revision();
    hold.store(false, Ordering::Relaxed);
    wait_song(&mut app);

    assert!(!app.jobs.song_loading);
    assert!(app.playback.song.is_some());
    assert!(!app.playback.waveform.is_empty());
    assert!(app.waveform_revision() > rev_before);
    assert!(!app.jobs.pending_play_on_song);
    assert_eq!(app.playback.started_play_count, 1);
    assert!((app.duration_ms() - 4000.0).abs() < 1.0);
    assert!((app.editor_view.locator_right - 4000.0).abs() < 1.0);
    assert!(app.is_dirty());
}

#[test]
fn opening_a_second_map_cancels_first_decode_and_drops_late_song_ready() {
    let scratch = Scratch::new("async-song-generation");
    let first = scratch.path("First.osu");
    let second = scratch.path("Second.osu");
    std::fs::write(
        &first,
        b"osu file format v14\n[General]\nMode:0\nAudioFilename: song1.wav\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
    )
    .unwrap();
    std::fs::write(
        &second,
        b"osu file format v14\n[General]\nMode:0\nAudioFilename: song2.wav\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
    )
    .unwrap();
    std::fs::write(scratch.path("song1.wav"), test_wav(48_000)).unwrap();
    std::fs::write(scratch.path("song2.wav"), test_wav(48_000 * 2)).unwrap();

    let hold = Arc::new(AtomicBool::new(true));
    let mut app = Application::headless();
    app.jobs.song_decode_hold = Some(hold.clone());
    open(&mut app, first);
    let gen1 = app.document_generation();
    let first_cancel = app.jobs.song_cancel.clone();
    assert!(!first_cancel.load(Ordering::Relaxed));

    // Release hold as we switch to the second difficulty.
    hold.store(false, Ordering::Relaxed);
    app.request_open(second);
    assert!(first_cancel.load(Ordering::Relaxed), "switching maps cancels old song decode");
    wait_open(&mut app);
    wait_song(&mut app);

    let gen2 = app.document_generation();
    assert_ne!(gen1, gen2);
    let second_wf_len = app.playback.waveform.len();
    let second_rev = app.waveform_revision();
    assert!(app.active_wave_levels().is_some_and(|l| (l.duration_ms - 2000.0).abs() < 1.0), "the worker built the min/max/RMS levels");
    assert!((app.duration_ms() - 2000.0).abs() < 1.0);

    // Inject a stale SongReady from the first generation and ensure it is dropped cleanly.
    app.jobs.pending_play_on_song = false;
    let stale_clip = Arc::new(AudioClip { samples: vec![0.5; 48_000 * 5], channels: 1, sample_rate: 48_000 });
    app.apply_song_job_result(JobResult::SongReady {
        generation: gen1,
        song: Some(stale_clip.clone()),
        waveform: vec![WaveBin { peak: 0.9, low: 0.1, mid: 0.2, high: 0.3, amp_l: 0.9, amp_r: 0.9, true_peak: 0.9 }; 3],
        levels: None,
        warning: Some("stale warning".into()),
    });
    assert_eq!(app.playback.waveform.len(), second_wf_len);
    assert!(app.active_wave_levels().is_some(), "a stale result keeps the levels");
    assert_eq!(app.waveform_revision(), second_rev);
    assert!(!Arc::ptr_eq(app.playback.song.as_ref().unwrap(), &stale_clip));
    assert!(app.shell.warnings.is_empty());
}

#[test]
fn play_from_while_song_loading_waits_and_stop_clears_pending_play() {
    let scratch = Scratch::new("async-song-stop");
    let map = scratch.path("Map.osu");
    std::fs::write(&map, ONE_HIT_MAP).unwrap();
    std::fs::write(scratch.path("song.wav"), test_wav(48_000 * 2)).unwrap();

    let hold = Arc::new(AtomicBool::new(true));
    let mut app = Application::headless();
    app.jobs.song_decode_hold = Some(hold.clone());
    open(&mut app, map);

    app.play_from(400.0);
    assert!(app.jobs.pending_play_on_song);
    assert_eq!(app.shell.status, "Loading song…");
    app.stop();
    assert!(!app.jobs.pending_play_on_song);

    hold.store(false, Ordering::Relaxed);
    wait_song(&mut app);
    assert_eq!(app.playback.started_play_count, 0);
    assert_eq!(app.shell.status, "Difficulty loaded");
}

#[test]
fn cancelling_a_job_leaves_the_song_that_still_loads_alone() {
    let scratch = Scratch::new("async-song-cancel-job");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("Map.osu");
    std::fs::write(&map, ONE_HIT_MAP).unwrap();
    std::fs::write(folder.join("song.wav"), test_wav(48_000 * 2)).unwrap();
    let hold = Arc::new(AtomicBool::new(true));
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open_map(&mut app, &map, Some(hold.clone()));
    app.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 55));
    app.play_pause_from(Some(250.0));

    // The Save cannot write before it is cancelled.
    let guard = original_snapshot::lock(&app.shell.data_root, &folder).unwrap();
    app.save();
    assert!(app.jobs.busy && app.jobs.song_loading);
    app.cancel_job();
    drop(guard);
    super::wait(&mut app);
    assert!(app.shell.error.as_deref().is_some_and(|error| error.contains("cancelled")), "{:?}", app.shell.error);
    assert_eq!(std::fs::read(&map).unwrap(), ONE_HIT_MAP, "the Save is cancelled");

    hold.store(false, Ordering::Relaxed);
    wait_song(&mut app);
    assert!(app.playback.song.is_some(), "the song still arrives");
    assert_eq!(app.playback.started_play_count, 1, "and plays, because Play waited for it");
}

#[test]
fn cancel_ends_the_loading_of_the_song_when_no_job_runs() {
    let scratch = Scratch::new("async-song-cancel-song");
    let map = scratch.path("Map.osu");
    std::fs::write(&map, ONE_HIT_MAP).unwrap();
    std::fs::write(scratch.path("song.wav"), test_wav(48_000)).unwrap();
    let mut app = Application::headless();
    open_map(&mut app, &map, Some(Arc::new(AtomicBool::new(true))));
    app.play_from(400.0);
    let loading = app.jobs.song_cancel.clone();
    assert!(app.jobs.song_loading && !app.jobs.busy);
    app.cancel_job();
    assert!(loading.load(Ordering::Relaxed), "the decoding stops");
    assert!(!app.jobs.song_loading && !app.jobs.pending_play_on_song);
    app.poll();
    assert!(app.playback.song.is_none());
    assert_eq!(app.playback.started_play_count, 0);
}

#[test]
fn failed_drum_vst_load_and_restore_preserve_saved_session_and_preset() {
    let scratch = Scratch::new("vst-session-safety");
    let map = scratch.path("Map.osu");
    let root = scratch.path("sessions");
    std::fs::write(&map, include_bytes!("../../tests/project-fixture.osu")).unwrap();
    let canonical = map.canonicalize().unwrap();

    let saved_vst =
        project::DrumVstSession { plugin_path: "missing.vst3".into(), plugin_uid: Some("uid-1".into()), enabled: true, state_b64: Some("abc".into()) };
    let mut proj = project::Project::load(&root, None, &canonical).unwrap();
    proj.save(project::SessionSettings { drum_vst: Some(saved_vst.clone()), ..proj.settings.clone() }).unwrap();

    let mut app = Application::headless();
    app.doc_session.project_root = Some(root.clone());
    open(&mut app, map.clone());
    assert!(app.plugins.drum_vst.is_none());
    assert_eq!(project::Project::load(&root, None, &canonical).unwrap().settings.drum_vst, Some(saved_vst.clone()));

    // A failing replacement load must not wipe the saved Drum VST3 choice or preset.
    let generation = app.spawn_load_drum_vst(PathBuf::from("other-missing.vst3"), None);
    wait_drum_vst(&mut app);
    assert_eq!(app.plugins.drum_vst_generation, generation);
    let failed = app.jobs.async_jobs.drum_vst_load_result.clone();
    assert!(matches!(failed, Some(Err(_))), "it was tried: {failed:?}");
    assert_eq!(app.poll_drum_vst_load(generation), failed);
    assert_eq!(project::Project::load(&root, None, &canonical).unwrap().settings.drum_vst, Some(saved_vst.clone()));

    // Saving other session changes while the Drum VST3 is unavailable keeps it intact.
    app.save_session().unwrap();
    assert_eq!(project::Project::load(&root, None, &canonical).unwrap().settings.drum_vst, Some(saved_vst.clone()));

    // Explicit unload still clears the saved Drum VST3 session.
    app.unload_drum_vst();
    assert!(project::Project::load(&root, None, &canonical).unwrap().settings.drum_vst.is_none());
}

/// Saves a drum kit that is no real plug-in, with these settings, in the project of `map`.
fn save_dummy_kit(scratch: &Scratch, projects: &Path, map: &Path, state_b64: Option<&str>) -> project::DrumVstSession {
    let plugin_path = scratch.path("DummyKit.vst3");
    std::fs::write(&plugin_path, b"dummy vst3").unwrap();
    let saved_vst = project::DrumVstSession {
        plugin_path: plugin_path.to_string_lossy().into_owned(),
        plugin_uid: Some("uid-kit-1".into()),
        enabled: true,
        state_b64: state_b64.map(Into::into),
    };
    let mut proj = project::Project::load(projects, None, map).unwrap();
    let mut settings = proj.settings.clone();
    settings.drum_vst = Some(saved_vst.clone());
    proj.save(settings).unwrap();
    saved_vst
}

#[test]
fn opening_map_with_saved_drum_vst_is_nonblocking_and_preserves_session_on_error() {
    let scratch = Scratch::new("async-drum-vst-open");
    let projects = scratch.path("projects");
    let map = scratch.path("Map.osu");
    std::fs::write(&map, NO_SONG_MAP).unwrap();
    let saved_vst = save_dummy_kit(&scratch, &projects, &map, Some("AQID"));

    let hold = Arc::new(AtomicBool::new(true));
    let mut app = Application::headless();
    app.doc_session.project_root = Some(projects.clone());
    app.plugins.vst3 = vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(scratch.path("missing-dawsu-vst3-host.exe"));
    app.plugins.drum_vst_restore_hold = Some(hold.clone());
    open(&mut app, map.clone());

    // Map opens immediately and is editable while the sidecar restore is still running.
    assert!(app.document().is_some());
    assert!(!app.jobs.busy);
    assert!(app.plugins.drum_vst_loading);
    assert!(app.plugins.drum_vst.is_none());
    assert!(app.shell.status.contains("Loading drum kit…"), "unexpected status while loading drum kit: {}", app.shell.status);

    let hit_lane = app.document().unwrap().composer.hitsounds().moments()[0].hits().next().unwrap().clone();
    app.select_hit(HitKey { moment: 0, lane: hit_lane }, false);
    app.selection_volume(60, false);
    assert!(app.is_dirty());

    // Saving while loading must not lose the saved Drum VST3 session.
    app.save_session().unwrap();
    assert_eq!(stored(&app).drum_vst.as_ref(), Some(&saved_vst));

    // Let the background restore finish (fails cleanly because sidecar isn't built in unit test).
    hold.store(false, Ordering::Relaxed);
    wait_drum_vst(&mut app);
    assert!(!app.plugins.drum_vst_loading);
    assert!(app.shell.status.contains("Drum VST3 unavailable:"), "unexpected status after unavailable VST3: {}", app.shell.status);
    app.save_session().unwrap();
    assert_eq!(stored(&app).drum_vst.as_ref(), Some(&saved_vst));

    // Missing plugin path reports unavailable immediately without spawning a background thread.
    std::fs::remove_file(&saved_vst.plugin_path).unwrap();
    let mut reopened = Application::headless();
    reopened.doc_session.project_root = Some(projects);
    open(&mut reopened, map);
    assert!(!reopened.plugins.drum_vst_loading);
    assert!(reopened.shell.status.contains("Drum VST3 unavailable:"), "unexpected status for missing plugin file: {}", reopened.shell.status);
    assert!(reopened.shell.status.starts_with("Difficulty loaded"), "expected base status before note, got: {:?}", reopened.shell.status);
    reopened.save_session().unwrap();
    assert_eq!(stored(&reopened).drum_vst.as_ref(), Some(&saved_vst));
}

#[test]
fn opening_second_map_cancels_first_drum_vst_restore_and_drops_stale_ready() {
    let scratch = Scratch::new("async-drum-vst-gen");
    let projects = scratch.path("projects");
    let first = scratch.path("First.osu");
    let second = scratch.path("Second.osu");
    std::fs::write(&first, NO_SONG_MAP).unwrap();
    std::fs::write(&second, NO_SONG_MAP).unwrap();
    let saved_vst = save_dummy_kit(&scratch, &projects, &first, None);

    let hold = Arc::new(AtomicBool::new(true));
    let mut app = Application::headless();
    app.doc_session.project_root = Some(projects);
    app.plugins.vst3 = vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(scratch.path("missing-dawsu-vst3-host.exe"));
    app.plugins.drum_vst_restore_hold = Some(hold.clone());

    open(&mut app, first);
    let gen1 = app.document_generation();
    let first_cancel = app.plugins.drum_vst_cancel.clone();
    assert!(app.plugins.drum_vst_loading);
    assert!(!first_cancel.load(Ordering::Relaxed));

    // Switch to the second map (which has no saved VST3).
    hold.store(false, Ordering::Relaxed);
    app.request_open(second);
    assert!(first_cancel.load(Ordering::Relaxed), "switching maps cancels old drum VST3 restore");
    wait_open(&mut app);
    wait_drum_vst(&mut app);

    let gen2 = app.document_generation();
    assert_ne!(gen1, gen2);
    assert!(!app.plugins.drum_vst_loading);
    assert!(app.plugins.drum_vst.is_none());
    let status_before = app.shell.status.clone();

    // Inject a stale DrumVstReady for gen1 and verify it is ignored cleanly.
    app.apply_drum_vst_job_result(JobResult::DrumVstReady {
        generation: gen1,
        saved: saved_vst,
        note_names: Vec::new(),
        result: Err("stale vst error".into()),
    });
    assert_eq!(app.shell.status, status_before);
    assert!(!app.plugins.drum_vst_loading);
    assert!(app.plugins.drum_vst.is_none());
    assert!(app.plugins.drum_vst_saved.is_none());
}

const ONE_HIT_MAP: &[u8] =
    b"osu file format v14\n[General]\nMode:0\nAudioFilename: song.wav\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
const NO_SONG_MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

fn open_map(app: &mut Application, path: &std::path::Path, hold: Option<Arc<AtomicBool>>) {
    app.jobs.song_decode_hold = hold;
    open(app, path);
}

#[test]
fn reversed_cycle_survives_reload() {
    let scratch = Scratch::new("reversed-cycle-reload");
    let (map, other) = (scratch.path("Map.osu"), scratch.path("Other.osu"));
    std::fs::write(&map, NO_SONG_MAP).unwrap();
    std::fs::write(&other, NO_SONG_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open_map(&mut app, &map, None);
    // R before L: a skip range over 500..2500, cycle on.
    app.set_locators(2500.0, 500.0, true);
    open_map(&mut app, &other, None);
    open_map(&mut app, &map, None);
    assert_eq!((app.editor_view.locator_left, app.editor_view.locator_right, app.editor_view.cycle), (2500.0, 500.0, true));
}

#[test]
fn reversed_cycle_survives_async_reload() {
    let scratch = Scratch::new("reversed-cycle-async-reload");
    let (map, other) = (scratch.path("Map.osu"), scratch.path("Other.osu"));
    std::fs::write(&map, ONE_HIT_MAP).unwrap();
    std::fs::write(&other, NO_SONG_MAP).unwrap();
    // 4 s of audio; the document alone is 3000 ms long (last hit at 1000 ms + 2000 ms).
    std::fs::write(scratch.path("song.wav"), test_wav(48_000 * 4)).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open_map(&mut app, &map, None);
    wait_song(&mut app);
    // Skip the outro: L sits past the document's provisional 3000 ms length.
    app.set_locators(3800.0, 500.0, true);
    open_map(&mut app, &other, None);

    let hold = Arc::new(AtomicBool::new(true));
    open_map(&mut app, &map, Some(hold.clone()));
    assert!(app.jobs.song_loading);
    hold.store(false, Ordering::Relaxed);
    wait_song(&mut app);
    assert_eq!((app.editor_view.locator_left, app.editor_view.locator_right, app.editor_view.cycle), (3800.0, 500.0, true));

    // The restored values are what the next session save writes back.
    open_map(&mut app, &other, None);
    open_map(&mut app, &map, None);
    wait_song(&mut app);
    assert_eq!((app.editor_view.locator_left, app.editor_view.locator_right, app.editor_view.cycle), (3800.0, 500.0, true));
}
