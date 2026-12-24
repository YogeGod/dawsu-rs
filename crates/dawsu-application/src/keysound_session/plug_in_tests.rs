//! Keysound tracks with a plug-in host that answers: a script in the place of the real one. It is a Windows script.
#![cfg(windows)]

use super::*;
use crate::vst3::{Vst3Manager, Vst3PluginInfo, Vst3ScanReport};
use dawsu_keysounding::KeysoundProject;
use dawsu_keysounding::generate::SampleManifestEntry;
use dawsu_test_support::Scratch;
use std::time::{Duration, Instant};

const ID: &str = "00112233445566778899AABBCCDDEEFF";
/// The sound of the file, and the one that a plug-in starts with (`REVG`).
const SOUND: &str = "Qg==";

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
