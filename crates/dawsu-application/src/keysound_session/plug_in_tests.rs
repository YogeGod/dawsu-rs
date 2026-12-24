//! Keysound tracks with a plug-in host that answers: a script in the place of the real one. It is a Windows script.
#![cfg(windows)]

use super::*;
use crate::vst3::{Vst3Manager, Vst3PluginInfo, Vst3ScanReport};
use dawsu_keysounding::KeysoundProject;
use dawsu_keysounding::generate::SampleManifestEntry;
use dawsu_test_support::Scratch;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const ID: &str = "00112233445566778899AABBCCDDEEFF";
/// The sound of the file, and the one that a plug-in starts with (`REVG`).
const SOUND: &str = "Qg==";
/// The ID of another plug-in, and a sound that is only in the plug-in's own window yet.
const OTHER: &str = "FFEEDDCCBBAA99887766554433221100";
const KNOB: &str = "S05PQg==";

/// Says what it is started with in `host.log`, waits for the file `go`, and keeps the sound it gets.
const HOST: &str = "@echo off
setlocal enabledelayedexpansion
echo %*>>\"%~dp0host.log\"
set \"sound=REVG\"
:gate
if not exist \"%~dp0go\" (
ping -n 1 127.0.0.1 >nul
goto gate
)
echo READY\tFake\t4
:next
set \"line=\"
set /p line=
if not defined line exit
for /f \"tokens=1,2,3 delims=\t\" %%i in (\"!line!\") do (
if \"%%j\"==\"QUIT\" exit
if \"%%j\"==\"SETSTATE\" set \"sound=%%k\"
if \"%%j\"==\"GETSTATE\" (echo %%i\tSTATE\t!sound!) else (echo %%i\tOK)
)
goto next
";

struct Desk {
    scratch: Scratch,
    app: Application,
}

impl Desk {
    fn new(name: &str) -> Self {
        let (scratch, _, mut app) =
            super::tests::setup_fixture(name, "0,500,4,1,0,100,1,0", "256,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
        let host = scratch.path("host.cmd");
        std::fs::write(&host, HOST.replace('\n', "\r\n")).unwrap();
        app.plugins.vst3 = Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(host);
        // The tests beside this one can run in the same process, where two plug-ins never share a number.
        static DESKS: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..DESKS.fetch_add(1, Ordering::Relaxed) * 20 {
            app.plugins.vst3.next_shm_name();
        }
        Self { scratch, app }
    }

    fn plug_in(&self) -> PathBuf {
        self.scratch.path("Vital.vst3")
    }

    /// The plug-ins may answer from now on.
    fn go(&self) {
        std::fs::write(self.scratch.path("go"), b"").unwrap();
    }

    fn started(&self) -> usize {
        std::fs::read_to_string(self.scratch.path("host.log")).map_or(0, |log| log.lines().count())
    }

    /// The plug-in is in the list of dawsu!, as after a scan or a pick by hand.
    fn list_plug_in(&mut self) {
        let path = self.plug_in();
        let found = Vst3PluginInfo { path: path.clone(), uid: ID.into(), name: "Vital".into(), vendor: String::new(), is_instrument: true, is_effect: false };
        let report = Vst3ScanReport { discovered_paths: vec![path], plugins: vec![found], skipped: vec![], blocked: vec![], sidecar_available: true };
        self.app.plugins.vst3.apply_scan_result(&report, Default::default(), false);
    }

    /// Opens a file with this many tracks that play the plug-in with [`SOUND`].
    fn open_file(&mut self, tracks: usize) {
        let mut project = KeysoundProject::new("", "Mine");
        for _ in 0..tracks {
            project.document.add_track("Lead", 0, false);
            let instrument = &mut project.document.tracks.last_mut().unwrap().instrument;
            instrument.name = "Vital (vst3-3)".into();
            instrument.soundfont_path = Some(r"D:\Elsewhere\Vital.vst3".into());
            instrument.vst3_plugin_uid = Some(ID.into());
            instrument.vst3_state_b64 = Some(SOUND.into());
        }
        let file = self.scratch.path("mine.dawsuks");
        std::fs::write(&file, project.to_json().unwrap()).unwrap();
        handle(&mut self.app, &json!({ "kind": "load_dawsuks", "path": file.to_string_lossy() })).unwrap();
    }

    fn until(&mut self, what: &str, done: impl Fn(&Application) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(14);
        while !done(&self.app) {
            self.app.poll();
            assert!(Instant::now() < deadline, "{what}: {} {:?}", self.app.status(), self.app.error());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The plug-in of the first track, in dawsu!'s list of those that run.
    fn instance(&self) -> Option<String> {
        self.app.keysound.keysound_history.track_instances.get(&1).cloned()
    }

    /// Picks this plug-in for the first track by hand.
    fn pick(&mut self, file: &str, id: &str) {
        let before = self.instance();
        self.app.spawn_keysounds_load_vst3(1, self.scratch.path(file), Some(id.into()), file.into()).unwrap();
        self.until(file, |app| app.keysound.keysound_history.track_instances.get(&1).is_some_and(|now| Some(now) != before.as_ref()));
    }

    /// The mapper turns a knob in the window of the first track's plug-in.
    fn turn_knob(&mut self, sound: &str) {
        let instance = self.instance().unwrap();
        self.app.plugins.vst3.set_plugin_state(&instance, sound).unwrap();
    }

    /// The plug-in that plays the first track, with its sound.
    fn plays(&mut self) -> (String, String) {
        self.until("the plug-in", |app| running(app) == 1);
        let instance = self.instance().unwrap();
        let (path, _) = self.app.plugins.vst3.instance_info(&instance).unwrap();
        (path.file_name().unwrap().to_string_lossy().into_owned(), self.app.plugins.vst3.get_plugin_state(&instance).unwrap())
    }

    /// A step of the first track: a click in the menu, Undo or Redo.
    fn act(&mut self, kind: &str) {
        handle(&mut self.app, &json!({ "kind": kind, "trackId": 1 })).unwrap();
    }

    fn sounds(&self) -> Vec<&str> {
        self.app.keysound.keysounds.document.tracks.iter().filter_map(|t| t.instrument.vst3_state_b64.as_deref()).collect()
    }
}

fn running(app: &Application) -> usize {
    app.keysound.keysound_history.track_instances.len()
}

/// A picture that is really a program must not reach the plug-in host, whoever put it on the track.
#[test]
fn a_file_that_is_no_plug_in_never_reaches_the_host() {
    let mut desk = Desk::new("plug-in-disguise");
    desk.go();
    let picture = desk.scratch.path("bg.png");
    std::fs::write(&picture, b"MZ").unwrap();
    handle(&mut desk.app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    let app = &mut desk.app;
    app.keysound.keysounds.document.tracks[0].instrument.soundfont_path = Some(picture.to_string_lossy().into_owned());

    handle(app, &json!({ "kind": "preview_note", "trackId": 1, "pitch": 60 })).unwrap();
    assert!(app.jobs.async_jobs.keysounds_preview_rx.is_none(), "the preview starts nothing");
    let entry = SampleManifestEntry {
        filename: "ks.wav".into(),
        track_id: 1,
        instrument: app.keysound.keysounds.document.tracks[0].instrument.clone(),
        pitch: 60,
        chord_pitches: vec![60],
        velocity: 100,
        duration_ms: 100.0,
        usage_count: 1,
    };
    let manifest = [entry];
    let job = prepare_keysound_render_job(app, &manifest).unwrap();
    assert!(matches!(job.track_targets[&1].1, render::PreparedKeysoundTrack::Synth), "a bounce plays the built-in synth");
    let clips = render_manifest_clips(app, &manifest, &Default::default()).unwrap();
    assert!(!clips[0].is_empty());
    assert_eq!(desk.started(), 0);
}

#[test]
fn a_missing_plug_in_is_named_without_dawsu_s_own_number() {
    let mut desk = Desk::new("plug-in-name");
    desk.open_file(2);
    let end = " dawsu! did not find: Vital. Their settings stay on the tracks. Scan VST3 in the instrument menu looks for plug-ins again.";
    assert!(desk.app.status().ends_with(end), "{}", desk.app.status());
}

#[test]
fn a_plug_in_picked_by_hand_keeps_the_sound_of_the_file_and_serves_the_other_tracks() {
    let mut desk = Desk::new("plug-in-picked");
    desk.go();
    desk.open_file(2);
    desk.list_plug_in();
    assert_eq!(running(&desk.app), 0);
    let path = desk.plug_in();
    desk.app.spawn_keysounds_load_vst3(1, path.clone(), Some(ID.into()), "Vital".into()).unwrap();
    desk.until("both tracks", |app| running(app) == 2);
    desk.app.remember_vst3_instruments();
    assert_eq!(desk.sounds(), [SOUND, SOUND], "the plug-ins play the sound of the file");
    let paths: Vec<_> = desk.app.keysound.keysounds.document.tracks.iter().map(|t| t.instrument.soundfont_path.clone().unwrap()).collect();
    assert_eq!(paths, [path.to_string_lossy(), path.to_string_lossy()]);

    // Picked once more while it runs, it starts anew.
    desk.app.spawn_keysounds_load_vst3(1, path, Some(ID.into()), "Vital".into()).unwrap();
    desk.until("the second pick", |app| app.keysound.keysounds.document.tracks[0].instrument.vst3_state_b64.as_deref() == Some("REVG"));
}

/// Opening a file and then Ctrl+S is the normal way, and a big plug-in takes longer than that.
#[test]
fn a_slow_plug_in_survives_a_save_and_a_reload() {
    for picked in [false, true] {
        let mut desk = Desk::new("plug-in-slow");
        if picked {
            handle(&mut desk.app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
            let path = desk.plug_in();
            desk.app.spawn_keysounds_load_vst3(1, path, Some(ID.into()), "Vital".into()).unwrap();
        } else {
            desk.list_plug_in();
            desk.open_file(1);
        }
        let app = &mut desk.app;
        app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 63));
        let generation = app.document_generation();
        app.save();
        desk.until("the Save", |app| !app.is_busy());
        assert!(desk.app.document_generation() != generation && !desk.app.has_dirty_beatmap(), "{:?}", desk.app.error());
        desk.app.start_reload_from_disk("Reloaded changes from disk", true);
        desk.until("the reload", |app| !app.is_busy());
        assert_eq!(running(&desk.app), 0, "it still loads");
        desk.go();
        desk.until("the plug-in", |app| running(app) == 1);
    }
}

fn is(file: &str, sound: &str) -> (String, String) {
    (file.into(), sound.into())
}

#[test]
fn undo_of_a_wrong_pick_brings_back_the_plug_in_before_with_its_sound() {
    // Also when it is the same plug-in, which starts anew.
    for (file, id) in [("Serum.vst3", OTHER), ("Vital.vst3", ID)] {
        let mut desk = Desk::new("plug-in-undo-pick");
        desk.go();
        desk.list_plug_in();
        desk.open_file(1);
        assert_eq!(desk.plays(), is("Vital.vst3", SOUND));
        desk.turn_knob(KNOB);
        desk.pick(file, id);
        assert_eq!(desk.plays(), is(file, "REVG"));
        desk.turn_knob("TkVX");

        desk.act("undo");
        // As a Save does, before the plug-in is back.
        desk.app.remember_vst3_instruments();
        assert_eq!(desk.sounds(), [KNOB], "{file}");
        assert_eq!(desk.plays(), is("Vital.vst3", KNOB));
        desk.app.remember_vst3_instruments();
        assert_eq!(desk.sounds(), [KNOB], "{file}");

        desk.act("redo");
        assert_eq!(desk.plays(), is(file, "TkVX"));
    }
}

#[test]
fn after_a_wrong_pick_and_undo_the_right_plug_in_still_gets_the_sound_of_the_file() {
    let mut desk = Desk::new("plug-in-undo-missing");
    desk.go();
    desk.open_file(1);
    desk.pick("Serum.vst3", OTHER);
    desk.act("undo");
    assert_eq!(running(&desk.app), 0, "the one that is missing does not start");
    desk.pick("Vital.vst3", ID);
    assert_eq!(desk.plays(), is("Vital.vst3", SOUND));
}

#[test]
fn undo_of_clear_or_delete_starts_the_plug_in_again_and_redo_stops_it() {
    for kind in ["clear_instrument", "delete_track"] {
        let mut desk = Desk::new("plug-in-undo-clear");
        desk.go();
        desk.list_plug_in();
        desk.open_file(1);
        assert_eq!(desk.plays(), is("Vital.vst3", SOUND));
        desk.turn_knob(KNOB);
        desk.act(kind);
        assert_eq!(running(&desk.app), 0, "{kind}");
        desk.act("undo");
        assert_eq!(desk.plays(), is("Vital.vst3", KNOB), "{kind}");
        desk.act("redo");
        assert_eq!(running(&desk.app), 0, "{kind}");
        desk.app.remember_vst3_instruments();
        assert!(desk.sounds().is_empty(), "{kind}");
    }
}

/// The step before the scan only has the plug-in's name, but it is the same plug-in.
#[test]
fn undo_of_a_note_from_before_the_scan_leaves_the_plug_in_running() {
    let mut desk = Desk::new("plug-in-undo-scan");
    desk.go();
    desk.open_file(1);
    handle(&mut desk.app, &json!({ "kind": "add_note", "trackId": 1, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 })).unwrap();
    desk.list_plug_in();
    desk.app.find_project_plugins();
    assert_eq!(desk.plays(), is("Vital.vst3", SOUND));
    desk.turn_knob(KNOB);
    let instance = desk.instance();
    for kind in ["undo", "redo"] {
        desk.act(kind);
        assert_eq!(desk.instance(), instance, "{kind}");
        assert_eq!(desk.plays(), is("Vital.vst3", KNOB), "{kind}");
        let path = desk.app.keysound.keysounds.document.tracks[0].instrument.soundfont_path.clone();
        assert_eq!(path.as_deref(), Some(&*desk.plug_in().to_string_lossy()), "{kind}");
    }
}
