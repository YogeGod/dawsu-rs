//! P3-04 S3a: the playback target, the overview solo and the listen job
//! (`mapset_overview/playback_target.rs`).

use super::wav;
use crate::app_playback::cue_schedule::build_cues;
use crate::mapset_overview::{DiffSummary, ListeningTo, PlaybackTarget, RowSource, RowStatus, resolve_target};
use crate::*;
use dawsu_audio::ScheduledSound;
use dawsu_test_support::Scratch;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

// ---------------------------------------------------------------------------------------------
// The resolver (pure)

fn summary(path: &str, status: RowStatus) -> DiffSummary {
    DiffSummary {
        path: PathBuf::from(path),
        version: Path::new(path).file_stem().unwrap().to_string_lossy().into_owned(),
        creator: String::new(),
        mode: 0,
        status,
        is_hs: false,
        hits: Vec::new(),
        sounds: Default::default(),
        stamp: None,
        revision: 1,
        source: RowSource::Disk,
        stale: false,
    }
}

fn rows() -> Vec<DiffSummary> {
    vec![
        summary("/maps/song/Open.osu", RowStatus::Ready),
        summary("/maps/song/Hard.osu", RowStatus::Ready),
        summary("/maps/song/Taiko.osu", RowStatus::UnsupportedMode { mode: 1 }),
        summary("/maps/song/Broken.osu", RowStatus::Unreadable { msg: "bad".into() }),
    ]
}

const OPEN: &str = "/maps/song/Open.osu";
const HARD: &str = "/maps/song/Hard.osu";

fn soloed(path: &str) -> PlaybackTarget {
    PlaybackTarget::Soloed(PathBuf::from(path))
}

#[test]
fn no_solo_plays_open_difficulty() {
    assert_eq!(resolve_target(&rows(), Some(Path::new(OPEN)), None, false, true), PlaybackTarget::Open);
}

#[test]
fn solo_on_ready_row_wins() {
    let open = Some(Path::new(OPEN));
    assert_eq!(resolve_target(&rows(), open, Some(Path::new(HARD)), false, true), soloed(HARD));
    assert_eq!(resolve_target(&rows(), open, Some(Path::new(OPEN)), false, true), soloed(OPEN));
}

#[test]
fn solo_on_unreadable_or_missing_row_falls_back_to_open() {
    let open = Some(Path::new(OPEN));
    for path in ["/maps/song/Broken.osu", "/maps/song/Taiko.osu", "/maps/song/Gone.osu", "/elsewhere/Hard.osu"] {
        assert_eq!(resolve_target(&rows(), open, Some(Path::new(path)), false, true), PlaybackTarget::Open, "{path}");
    }
}

#[test]
fn keys_mode_ignores_solo() {
    let open = Some(Path::new(OPEN));
    assert_eq!(resolve_target(&rows(), open, Some(Path::new(HARD)), true, true), PlaybackTarget::Open);
}

#[test]
fn hidden_overview_resolves_to_open() {
    let open = Some(Path::new(OPEN));
    assert_eq!(resolve_target(&rows(), open, Some(Path::new(HARD)), false, false), PlaybackTarget::Open);
}

#[test]
fn solo_path_with_unc_prefix_or_other_case_matches_row() {
    if cfg!(windows) {
        let rows = vec![summary(r"C:\Maps\Song\Hard.osu", RowStatus::Ready)];
        let row = soloed(r"C:\Maps\Song\Hard.osu");
        for asked in [r"\\?\C:\Maps\Song\Hard.osu", r"c:\maps\song\HARD.OSU", r"\\?\C:/Maps/Song/hard.osu"] {
            assert_eq!(resolve_target(&rows, None, Some(Path::new(asked)), false, true), row, "{asked}");
        }
        // The row may be the canonical (`\\?\`) form too.
        let rows = vec![summary(r"\\?\C:\Maps\Song\Hard.osu", RowStatus::Ready)];
        let found = resolve_target(&rows, None, Some(Path::new(r"C:\maps\song\hard.osu")), false, true);
        assert_eq!(found, soloed(r"\\?\C:\Maps\Song\Hard.osu"));
    } else {
        let rows = vec![summary("/maps/song/Hard.osu", RowStatus::Ready)];
        assert_eq!(resolve_target(&rows, None, Some(Path::new("/maps/song/Hard.osu")), false, true), soloed(HARD));
    }
}

#[test]
fn resolver_has_no_side_effects() {
    let before = rows();
    let after = before.clone();
    let open = Some(Path::new(OPEN));
    for (asked, keys, visible) in [(HARD, false, true), ("/maps/song/Taiko.osu", false, true), (HARD, true, true), (HARD, false, false)] {
        let first = resolve_target(&after, open, Some(Path::new(asked)), keys, visible);
        assert_eq!(resolve_target(&after, open, Some(Path::new(asked)), keys, visible), first, "same input, same answer");
    }
    assert_eq!(after, before, "rows unchanged");

    // Through the application: playing cues resolves the target without touching the state.
    let s = Fixture::new("overview-playback-resolver-pure");
    let mut app = s.app;
    let hard = row_path(&app, "Hard");
    app.set_overview_solo(Some(hard.clone())).unwrap();
    wait_listen(&mut app);
    let revision = app.editor_view.view_revision;
    let rows_before = app.mapset_overview().clone();
    app.keysound.keysounds_playback = true;
    let _ = app.playback_cues(app.document().unwrap());
    app.keysound.keysounds_playback = false;
    let _ = app.playback_cues(app.document().unwrap());
    assert_eq!(app.editor_view.view_revision, revision);
    assert_eq!(app.mapset_overview(), &rows_before);
    assert_eq!(app.overview_solo(), Some(hard.as_path()));
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard));
}

// ---------------------------------------------------------------------------------------------
// The application: a mapset folder with an open difficulty, two closed ones and a taiko one.

fn diff(version: &str, mode: u8, objects: &str) -> String {
    format!(
        "osu file format v14\n[General]\nMode:{mode}\nSampleSet:Normal\n[Metadata]\nVersion:{version}\nCreator:m\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n{objects}"
    )
}

fn circles(times: &[(u32, u8)]) -> String {
    times.iter().map(|(t, hs)| format!("256,192,{t},1,{hs},0:0:0:0:\n")).collect()
}

const OPEN_TIMES: [f64; 2] = [1000.0, 2000.0];
const HARD_TIMES: [f64; 3] = [500.0, 1500.0, 1500.0];
const INSANE_TIMES: [f64; 3] = [700.0, 1700.0, 2700.0];

struct Fixture {
    _scratch: Scratch,
    folder: PathBuf,
    app: Application,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let folder = scratch.path("mapset");
        let defaults = scratch.path("defaults");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&defaults).unwrap();
        wav(&defaults.join("normal-hitnormal.wav"), 1000);
        wav(&defaults.join("normal-hitclap.wav"), 3000);
        let write = |file: &str, text: String| std::fs::write(folder.join(file), text).unwrap();
        write("Song (m) [Open].osu", diff("Open", 0, &circles(&[(1000, 0), (2000, 0)])));
        // Hard has a clap lane the open difficulty does not have.
        write("Song (m) [Hard].osu", diff("Hard", 0, &circles(&[(500, 0), (1500, 8)])));
        write("Song (m) [Insane].osu", diff("Insane", 0, &circles(&[(700, 0), (1700, 0), (2700, 0)])));
        write("Song (m) [Taiko].osu", diff("Taiko", 1, &circles(&[(100, 0)])));
        let mut app = Application::headless();
        // As in osu!lazer, which plays each hit at its own volume.
        app.shell.preferences.listen_as_lazer = true;
        app.update_preferences(|p| p.default_samples = defaults.clone());
        super::open(&mut app, folder.join("Song (m) [Open].osu"));
        app.request_mapset_overview(true, None);
        poll_until(&mut app, "the overview rows", |a| !a.mapset_overview_in_flight() && a.mapset_overview().rows.len() == 4);
        Self { _scratch: scratch, folder, app }
    }
}

fn poll_until(app: &mut Application, what: &str, mut done: impl FnMut(&mut Application) -> bool) {
    for _ in 0..5000 {
        app.poll();
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for {what}");
}

fn wait_listen(app: &mut Application) {
    poll_until(app, "the listen job", |a| !a.jobs.async_jobs.mapset_overview.playback.job_running());
}

fn hold(app: &mut Application, on: bool) {
    app.jobs.async_jobs.mapset_overview.playback.hold.store(on, SeqCst);
}

fn row_path(app: &Application, version: &str) -> PathBuf {
    app.mapset_overview().rows.iter().find(|r| r.version == version).unwrap_or_else(|| panic!("no row {version}")).path.clone()
}

fn cues(app: &Application) -> (Vec<ScheduledSound>, Vec<drum_vst::DrumMidiCue>) {
    app.playback_cues(app.document().unwrap())
}

fn times(app: &Application) -> Vec<f64> {
    cues(app).0.iter().map(|s| s.at_ms).collect()
}

fn open_gains(app: &Application) -> Vec<f32> {
    cues(app).0.iter().map(|s| s.gain).collect()
}

fn set_open_volume(app: &mut Application, volume: i32) {
    let d = app.doc_session.document.as_mut().unwrap();
    d.composer
        .history
        .apply("Volume", true, |hits| {
            hits.set_volume(dawsu_hitsounding::MomentId(0), volume);
            Ok::<_, ()>(())
        })
        .unwrap();
    app.sync_audio();
}

fn normal() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(0) }
}

fn clap() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(0) }
}

#[test]
fn solo_on_path_outside_rows_is_refused_without_io() {
    let s = Fixture::new("overview-playback-outside");
    let mut app = s.app;
    let elsewhere = s.folder.parent().unwrap().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let outside = elsewhere.join("Song (m) [Hard].osu");
    std::fs::write(&outside, diff("Hard", 0, &circles(&[(500, 0)]))).unwrap();
    let revision = app.editor_view.view_revision;
    for path in [outside, s.folder.join("Song (m) [Gone].osu")] {
        let err = app.set_overview_solo(Some(path)).unwrap_err();
        assert!(err.contains("is not a difficulty of this mapset"), "{err}");
    }
    assert!(!app.mapset_overview_in_flight(), "no job started");
    assert_eq!(app.overview_solo(), None);
    assert_eq!(app.playback_target(), PlaybackTarget::Open);
    assert_eq!(app.editor_view.view_revision, revision);
}

#[test]
fn solo_on_unsupported_mode_row_is_refused() {
    let s = Fixture::new("overview-playback-taiko");
    let mut app = s.app;
    let taiko = row_path(&app, "Taiko");
    let err = app.set_overview_solo(Some(taiko)).unwrap_err();
    assert_eq!(err, "Taiko can't be played: osu!taiko difficulties are not supported");
    assert!(!app.mapset_overview_in_flight());
    assert_eq!(app.overview_solo(), None);
    assert_eq!(times(&app), OPEN_TIMES);
}

#[test]
fn soloing_closed_diff_loads_only_its_cues() {
    let s = Fixture::new("overview-playback-closed-cues");
    let mut app = s.app;
    assert_eq!(times(&app), OPEN_TIMES);
    let hard = row_path(&app, "Hard");
    app.set_overview_solo(Some(hard.clone())).unwrap();
    wait_listen(&mut app);
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard));
    assert_eq!(times(&app), HARD_TIMES, "only Hard's cues, none of the open difficulty's");
    let closed = app.jobs.async_jobs.mapset_overview.playback.closed.as_ref().unwrap();
    assert!(closed.clips.contains_key(&clap()), "the closed-only clap lane has its own clip");
    assert!(Arc::ptr_eq(&closed.clips[&normal()], &app.playback.samples[&normal()]), "the open clip is reused");
    assert!(app.overview_listen_job_time().is_some());
}

#[test]
fn soloing_closed_diff_routes_vst_midi_from_closed_only() {
    struct Silent;
    impl drum_vst::DrumBlockProcessor for Silent {
        fn process_block(&mut self, _: f64, _: &[dawsu_audio_instruments::ShmEvent], l: &mut [f32], r: &mut [f32]) -> bool {
            l.fill(0.0);
            r.fill(0.0);
            true
        }
    }
    let s = Fixture::new("overview-playback-vst");
    let mut app = s.app;
    let (mut handle, _source) =
        drum_vst::DrumVstLiveHandle::new("vst-test".into(), "Test Drum Kit".into(), "test-kit.vst3".into(), None, true, Box::new(Silent));
    handle.set_routed_notes(HashMap::from([(normal(), 36), (clap(), 38)]));
    app.plugins.drum_vst = Some(handle);
    let at = |midi: &[drum_vst::DrumMidiCue]| midi.iter().map(|c| (c.at_ms, c.note)).collect::<Vec<_>>();
    assert_eq!(at(&cues(&app).1), [(1000.0, 36), (2000.0, 36)]);

    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    wait_listen(&mut app);
    let (sounds, midi) = cues(&app);
    assert!(sounds.is_empty(), "every lane is routed to the drum VST");
    assert_eq!(at(&midi), [(500.0, 36), (1500.0, 36), (1500.0, 38)], "MIDI from the closed difficulty only");
}

#[test]
fn previous_target_plays_until_soloed_diff_is_ready() {
    let s = Fixture::new("overview-playback-previous");
    let mut app = s.app;
    hold(&mut app, true);
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    for _ in 0..5 {
        app.poll();
    }
    assert_eq!(app.playback_target(), PlaybackTarget::Open);
    assert_eq!(times(&app), OPEN_TIMES, "the open difficulty plays while Hard loads");
    hold(&mut app, false);
    wait_listen(&mut app);
    assert_eq!(times(&app), HARD_TIMES);
}

#[test]
fn solo_switch_b_to_c_during_load_keeps_b_until_c_ready() {
    let s = Fixture::new("overview-playback-b-to-c");
    let mut app = s.app;
    let (hard, insane) = (row_path(&app, "Hard"), row_path(&app, "Insane"));
    app.set_overview_solo(Some(hard.clone())).unwrap();
    wait_listen(&mut app);
    hold(&mut app, true);
    app.set_overview_solo(Some(insane.clone())).unwrap();
    app.poll();
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard.clone()));
    assert_eq!(times(&app), HARD_TIMES, "Hard plays until Insane is ready");
    assert_eq!(app.listening_to(), Some(ListeningTo { path: hard, version: "Hard".into(), loading: true }));
    hold(&mut app, false);
    wait_listen(&mut app);
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(insane));
    assert_eq!(times(&app), INSANE_TIMES);
}

#[test]
fn edit_of_open_diff_while_closed_loading_keeps_previous_target() {
    let s = Fixture::new("overview-playback-edit-loading");
    let mut app = s.app;
    hold(&mut app, true);
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    set_open_volume(&mut app, 30);
    assert_eq!(app.playback_target(), PlaybackTarget::Open);
    assert_eq!(times(&app), OPEN_TIMES);
    assert_eq!(open_gains(&app)[0], 0.3, "the open difficulty's edit is heard while Hard loads");
    assert!(app.listening_to().unwrap().loading);
    hold(&mut app, false);
    wait_listen(&mut app);
    assert_eq!(times(&app), HARD_TIMES);
}

#[test]
fn edit_of_open_diff_while_closed_soloed_keeps_closed_cues() {
    let s = Fixture::new("overview-playback-edit-soloed");
    let mut app = s.app;
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    wait_listen(&mut app);
    set_open_volume(&mut app, 30);
    assert_eq!(times(&app), HARD_TIMES, "an edit of the open difficulty keeps the closed cues");
    assert!(open_gains(&app).iter().all(|g| *g == 1.0));
}

#[test]
fn unsolo_returns_to_open_difficulty_with_unsaved_edits() {
    let s = Fixture::new("overview-playback-unsolo");
    let mut app = s.app;
    set_open_volume(&mut app, 30);
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    wait_listen(&mut app);
    assert_eq!(times(&app), HARD_TIMES);
    app.set_overview_solo(None).unwrap();
    assert_eq!(app.playback_target(), PlaybackTarget::Open);
    assert_eq!(times(&app), OPEN_TIMES);
    assert_eq!(open_gains(&app), [0.3, 1.0], "the unsaved edit is heard");
    assert_eq!(app.listening_to(), None);
}

#[test]
fn soloing_open_diff_uses_memory_not_disk() {
    let s = Fixture::new("overview-playback-solo-open");
    let mut app = s.app;
    set_open_volume(&mut app, 30);
    let open = app.document().unwrap().path.clone();
    let revision = app.editor_view.view_revision;
    app.set_overview_solo(Some(open.clone())).unwrap();
    assert!(!app.mapset_overview_in_flight(), "no job reads the open difficulty");
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(row_path(&app, "Open")));
    assert!(app.editor_view.view_revision > revision);
    assert_eq!(open_gains(&app), [0.3, 1.0], "cues come from memory with the unsaved edit");
    assert_eq!(app.listening_to(), None);
}

#[test]
fn listen_job_never_writes_samples_or_sets_busy() {
    let s = Fixture::new("overview-playback-no-samples");
    let mut app = s.app;
    let before: Vec<(SampleIdentity, usize)> = app.playback.samples.iter().map(|(k, v)| (k.clone(), Arc::as_ptr(v) as usize)).collect();
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    assert!(!app.jobs.busy && !app.is_busy());
    poll_until(&mut app, "the listen job", |a| {
        assert!(!a.jobs.busy && !a.is_busy(), "a listen job never sets busy");
        !a.jobs.async_jobs.mapset_overview.playback.job_running()
    });
    let mut after: Vec<(SampleIdentity, usize)> = app.playback.samples.iter().map(|(k, v)| (k.clone(), Arc::as_ptr(v) as usize)).collect();
    let mut before = before;
    before.sort_by_key(|(k, _)| format!("{k:?}"));
    after.sort_by_key(|(k, _)| format!("{k:?}"));
    assert_eq!(after, before);
}

#[test]
fn listen_job_reads_nothing_on_ui_thread() {
    let s = Fixture::new("overview-playback-worker-read");
    let mut app = s.app;
    hold(&mut app, true);
    app.set_overview_solo(Some(row_path(&app, "Insane"))).unwrap();
    // The file changes after the solo call returned: only a read on the worker can see it.
    std::fs::write(s.folder.join("Song (m) [Insane].osu"), diff("Insane", 0, &circles(&[(900, 0)]))).unwrap();
    hold(&mut app, false);
    wait_listen(&mut app);
    assert_eq!(times(&app), [900.0]);
}

#[test]
fn listen_job_reports_in_flight_but_not_busy() {
    let s = Fixture::new("overview-playback-in-flight");
    let mut app = s.app;
    hold(&mut app, true);
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    app.poll();
    assert!(app.mapset_overview_in_flight(), "native repaints while Loading shows");
    assert!(!app.is_busy());
    hold(&mut app, false);
    wait_listen(&mut app);
    assert!(!app.mapset_overview_in_flight());
}

#[test]
fn stale_listen_job_is_dropped_after_new_solo() {
    let s = Fixture::new("overview-playback-stale");
    let mut app = s.app;
    let (hard, insane) = (row_path(&app, "Hard"), row_path(&app, "Insane"));
    hold(&mut app, true);
    app.set_overview_solo(Some(hard)).unwrap();
    let first = app.jobs.async_jobs.mapset_overview.playback.job_generation;
    app.set_overview_solo(Some(insane.clone())).unwrap();
    assert!(app.jobs.async_jobs.mapset_overview.playback.job_generation > first);
    hold(&mut app, false);
    wait_listen(&mut app);
    for _ in 0..20 {
        app.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(insane.clone()));
    assert_eq!(app.jobs.async_jobs.mapset_overview.playback.closed.as_ref().unwrap().path, insane);
    assert_eq!(times(&app), INSANE_TIMES);
}

#[test]
fn job_delivery_bumps_view_revision() {
    let s = Fixture::new("overview-playback-revision");
    let mut app = s.app;
    hold(&mut app, true);
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    app.poll();
    let revision = app.editor_view.view_revision;
    hold(&mut app, false);
    wait_listen(&mut app);
    assert!(app.editor_view.view_revision > revision);
}

#[test]
fn label_reports_applied_target_and_loading_flag() {
    let s = Fixture::new("overview-playback-label");
    let mut app = s.app;
    let open = app.document().unwrap().path.clone();
    let hard = row_path(&app, "Hard");
    hold(&mut app, true);
    app.set_overview_solo(Some(hard.clone())).unwrap();
    let label = app.listening_to().unwrap();
    assert!(label.loading);
    assert_eq!((label.path, label.version.as_str()), (open, "Open"), "the applied (open) difficulty is heard");
    hold(&mut app, false);
    wait_listen(&mut app);
    assert_eq!(app.listening_to(), Some(ListeningTo { path: hard, version: "Hard".into(), loading: false }));
}

#[test]
fn listening_to_is_none_for_open_target_and_names_soloed_diff() {
    let s = Fixture::new("overview-playback-listening-to");
    let mut app = s.app;
    assert_eq!(app.listening_to(), None);
    let open = app.document().unwrap().path.clone();
    app.set_overview_solo(Some(open)).unwrap();
    assert_eq!(app.listening_to(), None);
    app.set_overview_solo(Some(row_path(&app, "Insane"))).unwrap();
    wait_listen(&mut app);
    assert_eq!(app.listening_to().unwrap().version, "Insane");
    app.set_overview_solo(None).unwrap();
    assert_eq!(app.listening_to(), None);
}

#[test]
fn editor_lane_solo_silences_closed_only_lanes() {
    let s = Fixture::new("overview-playback-lane-solo");
    let mut app = s.app;
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    wait_listen(&mut app);
    assert_eq!(times(&app), HARD_TIMES);
    app.playback.solo.push(normal());
    assert_eq!(times(&app), [500.0, 1500.0], "the clap lane only Hard has is silenced by the editor solo");
}

#[test]
fn pending_override_is_not_reused_for_closed_diff() {
    let s = Fixture::new("overview-playback-pending");
    let mut app = s.app;
    // Both the open difficulty and Hard play the mapset's own normal-hitnormal2.wav (index 2).
    wav(&s.folder.join("normal-hitnormal2.wav"), 1000);
    let custom = circles(&[(500, 0)]).replace("0:0:0:0:", "1:0:2:0:");
    std::fs::write(s.folder.join("Song (m) [Hard].osu"), diff("Hard", 0, &custom)).unwrap();
    std::fs::write(s.folder.join("Song (m) [Open].osu"), diff("Open", 0, &custom)).unwrap();
    let open = app.document().unwrap().path.clone();
    super::open(&mut app, open.clone());
    // A mapset file plays as its file name.
    let index2 = SampleIdentity::File("normal-hitnormal2.wav".into());
    let sentinel = Arc::new(AudioClip { samples: vec![0.25], channels: 1, sample_rate: 48_000 });
    app.playback.samples.insert(index2.clone(), sentinel.clone());
    let hard = row_path(&app, "Hard");

    // Without a pending file the open clip is reused.
    app.set_overview_solo(Some(hard.clone())).unwrap();
    wait_listen(&mut app);
    let clip = app.jobs.async_jobs.mapset_overview.playback.closed.as_ref().unwrap().clips[&index2].clone();
    assert!(Arc::ptr_eq(&clip, &sentinel));

    // A pending file overrides that name in the open document: Hard plays the saved file.
    let kept = s.folder.parent().unwrap().join("pending-normal-hitnormal2.wav");
    wav(&kept, 9000);
    app.doc_session.document.as_mut().unwrap().pending.adopt(crate::pending::PendingFile {
        name: "normal-hitnormal2.wav".into(),
        sha256: "test".into(),
        path: kept,
        overwrite: false,
        recovered_before: None,
    });
    app.set_overview_solo(None).unwrap();
    app.jobs.async_jobs.mapset_overview.playback.closed = None;
    app.set_overview_solo(Some(hard)).unwrap();
    wait_listen(&mut app);
    let clip = app.jobs.async_jobs.mapset_overview.playback.closed.as_ref().unwrap().clips[&index2].clone();
    assert!(!Arc::ptr_eq(&clip, &sentinel), "an identity the open Pending overrides is not reused");
    let expected = 1000.0 / 32768.0;
    assert!((clip.samples[0] - expected).abs() < 1e-3, "decoded from the mapset folder, not the pending copy: {}", clip.samples[0]);
}

#[test]
fn read_only_listen_leaves_osu_bytes_unchanged() {
    let s = Fixture::new("overview-playback-read-only");
    let mut app = s.app;
    let file = s.folder.join("Song (m) [Hard].osu");
    let bytes = std::fs::read(&file).unwrap();
    let mtime = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(30));
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    wait_listen(&mut app);
    app.set_overview_solo(None).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), mtime);
}

// ---------------------------------------------------------------------------------------------
// The cue builder seen from a closed difficulty (S2 review follow-ups)

#[test]
fn build_cues_appends_open_keysounds_for_any_hits() {
    let s = Fixture::new("overview-playback-keysounds");
    let mut app = s.app;
    app.set_keysounds_playback(true);
    let track = app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    let track = track["activeTrackId"].as_u64().unwrap();
    app.keysounds_action(&serde_json::json!({
        "kind": "add_note", "trackId": track, "startMs": 300.0, "endMs": 600.0, "pitch": 60, "velocity": 100
    }))
    .unwrap();
    // Pinned: build_cues adds the open document's keysounds whatever hits it is given.
    let other = s.folder.parent().unwrap().join("Empty.osu");
    std::fs::write(&other, diff("Empty", 0, "")).unwrap();
    let other = Document::read(&other).unwrap();
    crate::keysound_ops::settle_cue_clips(&app);
    let (sounds, _) = build_cues(&app, other.composer.hitsounds(), &[], |_| None);
    assert_eq!(sounds.iter().map(|s| s.at_ms).collect::<Vec<_>>(), [300.0]);

    // So in Keysounds mode a solo resolves to the open difficulty: closed hits never play with
    // the open document's keysounds.
    app.set_keysounds_playback(false);
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    wait_listen(&mut app);
    assert_eq!(times(&app), HARD_TIMES);
    app.set_keysounds_playback(true);
    crate::keysound_ops::settle_cue_clips(&app);
    assert_eq!(times(&app), [300.0, 1000.0, 2000.0], "open hits and keysounds only");
}

#[test]
fn build_cues_filters_routed_vst_lane_by_listen_mute_and_lane_mute_not_gain() {
    struct Silent;
    impl drum_vst::DrumBlockProcessor for Silent {
        fn process_block(&mut self, _: f64, _: &[dawsu_audio_instruments::ShmEvent], l: &mut [f32], r: &mut [f32]) -> bool {
            l.fill(0.0);
            r.fill(0.0);
            true
        }
    }
    let s = Fixture::new("overview-playback-vst-filters");
    let mut app = s.app;
    let (mut handle, _source) = drum_vst::DrumVstLiveHandle::new("vst".into(), "Kit".into(), "kit.vst3".into(), None, true, Box::new(Silent));
    handle.set_routed_notes(HashMap::from([(normal(), 36), (clap(), 38)]));
    app.plugins.drum_vst = Some(handle);
    let hard = Document::read(&s.folder.join("Song (m) [Hard].osu")).unwrap();
    let hits = hard.composer.hitsounds();
    let midi = |app: &Application, muted: &[dawsu_editor_composer::HitKey]| {
        build_cues(app, hits, muted, |_| None).1.iter().map(|c| (c.at_ms, c.note, c.velocity)).collect::<Vec<_>>()
    };
    let full = drum_vst::gain_to_midi_velocity(1.0);
    assert_eq!(midi(&app, &[]), [(500.0, 36, full), (1500.0, 36, full), (1500.0, 38, full)]);

    // A listen-muted hit sends no note; the other hits of that lane still do.
    let muted = [dawsu_editor_composer::HitKey { moment: 0, lane: normal() }];
    assert_eq!(midi(&app, &muted), [(1500.0, 36, full), (1500.0, 38, full)]);

    // The lane's Mixer fader leaves the velocity alone.
    app.set_lane_gain(clap(), 0.5);
    assert_eq!(midi(&app, &[]), [(500.0, 36, full), (1500.0, 36, full), (1500.0, 38, full)]);

    // A muted lane sends nothing.
    app.playback.muted.push(clap());
    assert_eq!(midi(&app, &[]), [(500.0, 36, full), (1500.0, 36, full)]);
}

#[test]
fn soloed_row_briefly_missing_keeps_playing_applied_closed_cues() {
    let s = Fixture::new("overview-playback-row-missing");
    let mut app = s.app;
    let (open, hard) = (app.document().unwrap().path.clone(), row_path(&app, "Hard"));
    app.set_overview_solo(Some(hard.clone())).unwrap();
    wait_listen(&mut app);
    // Hold overview re-runs: opening Hard and then Open drops Hard's row until a re-run publishes.
    app.jobs.async_jobs.mapset_overview.permits.store(0, SeqCst);
    super::open(&mut app, hard.clone());
    super::open(&mut app, open);
    app.poll();
    assert!(app.mapset_overview().rows.iter().all(|r| r.path != hard), "Hard's row is missing");
    assert_eq!(times(&app), HARD_TIMES, "cues come from applied, not from the rows");
    app.jobs.async_jobs.mapset_overview.permits.store(usize::MAX, SeqCst);
}

// ---------------------------------------------------------------------------------------------
// P3-04 S3b: the solo lifecycle and the Export preview guard (plan § 8.1 MJ1, MJ2; § 8.2 item 17).

const HARD2_TIMES: [f64; 4] = [500.0, 1500.0, 1500.0, 2500.0];

fn hard2() -> String {
    diff("Hard", 0, &circles(&[(500, 0), (1500, 8), (2500, 0)]))
}

/// Rewrites a difficulty on disk; NTFS needs at least 30 ms between mtimes.
fn rewrite(path: &Path, text: String) {
    std::thread::sleep(Duration::from_millis(40));
    std::fs::write(path, text).unwrap();
}

/// Waits until no overview job and no listen job runs.
fn settle(app: &mut Application) {
    poll_until(app, "the overview to settle", |a| !a.jobs.async_jobs.mapset_overview.is_active() && !a.jobs.async_jobs.mapset_overview.playback.job_running());
}

fn jobs_started(app: &Application) -> usize {
    app.jobs.async_jobs.mapset_overview.playback.jobs_started
}

fn has_closed(app: &Application) -> bool {
    app.jobs.async_jobs.mapset_overview.playback.closed.is_some()
}

/// Marks the loaded schedule; `synced` is true once `sync_audio` ran again.
fn mark_schedule(app: &mut Application) {
    app.playback.cached_version = u64::MAX;
}

fn synced(app: &Application) -> bool {
    app.playback.cached_version != u64::MAX
}

/// Drives overview frames without `Application::poll` (which resyncs on any version change).
fn wait_listen_frames(app: &mut Application) {
    for _ in 0..5000 {
        app.request_mapset_overview(true, None);
        if !app.jobs.async_jobs.mapset_overview.playback.job_running() {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for the listen job");
}

fn solo_and_wait(app: &mut Application, version: &str) -> PathBuf {
    let path = row_path(app, version);
    app.set_overview_solo(Some(path.clone())).unwrap();
    wait_listen(app);
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(path.clone()));
    path
}

#[test]
fn solo_survives_opening_then_leaving_the_soloed_diff() {
    // Solo then open: Hard is soloed, opened (memory) and left again.
    let s = Fixture::new("overview-playback-survive-solo-first");
    let mut app = s.app;
    let open = app.document().unwrap().path.clone();
    let hard = solo_and_wait(&mut app, "Hard");
    super::open(&mut app, hard.clone());
    settle(&mut app);
    assert_eq!(app.overview_solo(), Some(hard.as_path()));
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard.clone()));
    assert_eq!(times(&app), HARD_TIMES, "the open soloed difficulty plays from memory");
    super::open(&mut app, open.clone());
    settle(&mut app);
    assert_eq!(app.overview_solo(), Some(hard.as_path()), "leaving the soloed difficulty keeps the solo");
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard.clone()));
    assert_eq!(times(&app), HARD_TIMES);
    assert!(app.warnings().iter().all(|w| !w.contains("can't be played")), "{:?}", app.warnings());

    // Open then solo: the open difficulty is soloed, then another one is opened.
    let s = Fixture::new("overview-playback-survive-open-first");
    let mut app = s.app;
    let (open, hard) = (app.document().unwrap().path.clone(), row_path(&app, "Hard"));
    app.set_overview_solo(Some(open.clone())).unwrap();
    assert!(!has_closed(&app));
    super::open(&mut app, hard.clone());
    assert_eq!(app.overview_solo(), Some(open.as_path()));
    settle(&mut app);
    assert_eq!(app.overview_solo(), Some(open.as_path()), "the solo stays on the left difficulty");
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(open.clone()));
    assert_eq!(times(&app), OPEN_TIMES, "its saved cues play after the listen job");
    assert_eq!(app.listening_to().map(|l| (l.version, l.loading)), Some(("Open".into(), false)));
    assert_eq!(jobs_started(&app), 1, "one read of the left difficulty");
}

#[test]
fn hidden_panel_clear_is_noop_after_first_frame() {
    let s = Fixture::new("overview-playback-hidden-noop");
    let mut app = s.app;
    solo_and_wait(&mut app, "Hard");
    let mut syncs = 0;
    for _ in 0..5 {
        mark_schedule(&mut app);
        app.request_mapset_overview(false, None);
        syncs += usize::from(synced(&app));
    }
    assert_eq!(syncs, 1, "one reload across 5 hidden frames");
    assert_eq!(app.overview_solo(), None);
}

#[test]
fn failed_export_preview_does_not_set_flag() {
    let s = Fixture::new("overview-playback-export-fail");
    let mut app = s.app;
    let taiko = row_path(&app, "Taiko");
    assert!(app.listen_export_target(&taiko).is_err(), "a taiko target can't be previewed");
    assert!(app.listen_export_target(&s.folder.join("Song (m) [Gone].osu")).is_err());
    assert!(!app.overview_export_preview());
    app.listen_export_target(&row_path(&app, "Insane")).unwrap();
    assert!(app.overview_export_preview());
}

#[test]
fn freshness_reruns_once_per_row_revision_not_per_publish() {
    let s = Fixture::new("overview-playback-freshness");
    let mut app = s.app;
    app.jobs.async_jobs.mapset_overview.debounce = Duration::ZERO;
    let hard = solo_and_wait(&mut app, "Hard");
    let before = jobs_started(&app);
    rewrite(&hard, hard2());
    for i in 0..5 {
        let revision = app.mapset_overview().revision;
        set_open_volume(&mut app, 10 + i);
        app.rerun_mapset_overview();
        poll_until(&mut app, "the publish", |a| a.mapset_overview().revision > revision);
        settle(&mut app);
    }
    assert_eq!(jobs_started(&app) - before, 1, "only Hard's new row revision starts a listen job");
    assert_eq!(times(&app), HARD2_TIMES);
}

#[test]
fn soloed_row_new_revision_reloads_its_cues() {
    let s = Fixture::new("overview-playback-new-revision");
    let mut app = s.app;
    let hard = solo_and_wait(&mut app, "Hard");
    rewrite(&hard, hard2());
    hold(&mut app, true);
    app.rerun_mapset_overview();
    poll_until(&mut app, "the re-run", |a| a.jobs.async_jobs.mapset_overview.playback.job_running());
    assert_eq!(times(&app), HARD_TIMES, "the old cues play until the re-run delivers");
    assert_eq!(app.listening_to().map(|l| l.loading), Some(false));
    hold(&mut app, false);
    wait_listen(&mut app);
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard));
    assert_eq!(times(&app), HARD2_TIMES);
}

#[test]
fn soloed_file_deleted_clears_solo_and_says_why() {
    let s = Fixture::new("overview-playback-deleted");
    let mut app = s.app;
    let insane = solo_and_wait(&mut app, "Insane");
    std::fs::remove_file(&insane).unwrap();
    app.rerun_mapset_overview();
    poll_until(&mut app, "the clear", |a| a.overview_solo().is_none());
    assert_eq!(app.playback_target(), PlaybackTarget::Open);
    assert!(!has_closed(&app));
    assert_eq!(times(&app), OPEN_TIMES);
    assert!(app.warnings().iter().any(|w| w == "Insane can't be played: the file is no longer in the mapset folder"), "{:?}", app.warnings());
}

#[test]
fn soloed_row_not_ready_clears_solo() {
    let s = Fixture::new("overview-playback-not-ready");
    let mut app = s.app;
    let hard = solo_and_wait(&mut app, "Hard");
    rewrite(&hard, diff("Hard", 1, &circles(&[(500, 0)])));
    app.rerun_mapset_overview();
    poll_until(&mut app, "the clear", |a| a.overview_solo().is_none());
    assert_eq!(app.playback_target(), PlaybackTarget::Open);
    assert_eq!(times(&app), OPEN_TIMES);
    assert!(app.warnings().iter().any(|w| w == "Hard can't be played: osu!taiko difficulties are not supported"), "{:?}", app.warnings());
}

#[test]
fn hiding_overview_clears_solo() {
    let s = Fixture::new("overview-playback-hide");
    let mut app = s.app;
    solo_and_wait(&mut app, "Hard");
    app.request_mapset_overview(false, None);
    assert_eq!(app.overview_solo(), None);
    assert_eq!(app.playback_target(), PlaybackTarget::Open);
    assert!(!has_closed(&app));
    assert_eq!(times(&app), OPEN_TIMES);
    assert_eq!(app.listening_to(), None);
}

#[test]
fn keys_mode_entry_clears_solo() {
    let s = Fixture::new("overview-playback-keys");
    let mut app = s.app;
    solo_and_wait(&mut app, "Hard");
    app.set_keysounds_playback(true);
    assert_eq!(app.overview_solo(), None);
    assert_eq!(app.playback_target(), PlaybackTarget::Open);
    assert!(!has_closed(&app));
    app.set_keysounds_playback(false);
    assert_eq!(app.overview_solo(), None, "leaving Keysounds mode does not bring the solo back");
}

/// A second mapset next to the fixture's.
fn other_mapset(folder: &Path) -> PathBuf {
    let other = folder.parent().unwrap().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let map = other.join("Other (m) [Easy].osu");
    std::fs::write(&map, diff("Easy", 0, &circles(&[(300, 0)]))).unwrap();
    map
}

#[test]
fn folder_change_clears_solo_and_drops_cache() {
    let s = Fixture::new("overview-playback-folder");
    let mut app = s.app;
    solo_and_wait(&mut app, "Hard");
    app.jobs.async_jobs.mapset_overview.playback.export_preview = true;
    super::open(&mut app, other_mapset(&s.folder));
    app.poll();
    assert_eq!(app.overview_solo(), None);
    assert_eq!(app.playback_target(), PlaybackTarget::Open);
    assert!(!has_closed(&app), "the old folder's cues are dropped");
    assert!(!app.overview_export_preview(), "a reset also clears the Export preview flag");
    assert_eq!(times(&app), [300.0]);
}

#[test]
fn folder_change_cancels_inflight_listen_job() {
    let s = Fixture::new("overview-playback-folder-inflight");
    let mut app = s.app;
    hold(&mut app, true);
    app.set_overview_solo(Some(row_path(&app, "Hard"))).unwrap();
    let generation = app.jobs.async_jobs.mapset_overview.playback.job_generation;
    super::open(&mut app, other_mapset(&s.folder));
    app.poll();
    assert!(!app.jobs.async_jobs.mapset_overview.playback.job_running());
    assert!(app.jobs.async_jobs.mapset_overview.playback.job_generation > generation);
    assert_eq!(app.overview_solo(), None);
    hold(&mut app, false);
    for _ in 0..20 {
        app.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(app.playback_target(), PlaybackTarget::Open);
    assert!(!has_closed(&app));
}

#[test]
fn opening_another_diff_while_soloed_keeps_closed_cues_complete() {
    let s = Fixture::new("overview-playback-open-other");
    let mut app = s.app;
    let hard = solo_and_wait(&mut app, "Hard");
    let before = jobs_started(&app);
    let insane = row_path(&app, "Insane");
    super::open(&mut app, insane);
    settle(&mut app);
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard));
    assert_eq!(times(&app), HARD_TIMES, "every Hard cue still has its clip");
    assert!(app.jobs.async_jobs.mapset_overview.playback.closed.as_ref().unwrap().clips.contains_key(&clap()));
    assert_eq!(jobs_started(&app), before, "an unchanged row is not read again");
}

#[test]
fn listen_job_finishing_during_export_preview_does_not_replace_it() {
    let s = Fixture::new("overview-playback-export-guard");
    let mut app = s.app;
    let (insane, hard) = (row_path(&app, "Insane"), row_path(&app, "Hard"));
    app.listen_export_target(&insane).unwrap();
    assert!(app.overview_export_preview());
    mark_schedule(&mut app);
    app.set_overview_solo(Some(hard.clone())).unwrap();
    wait_listen_frames(&mut app);
    assert!(!synced(&app), "neither the solo nor the delivery reloads the preview's cues");
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard), "the delivery is kept for later");
}

#[test]
fn stop_export_listen_restores_target_cues_and_clears_flag() {
    let s = Fixture::new("overview-playback-export-stop");
    let mut app = s.app;
    solo_and_wait(&mut app, "Hard");
    app.listen_export_target(&row_path(&app, "Insane")).unwrap();
    mark_schedule(&mut app);
    app.stop_export_listen();
    assert!(!app.overview_export_preview());
    assert!(synced(&app), "the target's cues are loaded again");
    assert_eq!(times(&app), HARD_TIMES);
}

#[test]
fn solo_applies_after_export_preview_ends_by_itself() {
    let s = Fixture::new("overview-playback-export-ends");
    let mut app = s.app;
    let (insane, hard) = (row_path(&app, "Insane"), row_path(&app, "Hard"));
    app.listen_export_target(&insane).unwrap();
    app.set_overview_solo(Some(hard.clone())).unwrap();
    wait_listen_frames(&mut app);
    // Native calls this when the preview stops by itself (`apps/native/src/export.rs`).
    mark_schedule(&mut app);
    app.stop_export_listen();
    assert!(synced(&app));
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard));
    assert_eq!(times(&app), HARD_TIMES);
    mark_schedule(&mut app);
    app.set_overview_solo(None).unwrap();
    assert!(synced(&app), "solo changes reload again once the preview ended");
}
