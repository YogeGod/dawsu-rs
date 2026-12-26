//! Keysound tracks with a plug-in host that answers: a script in the place of the real one. It is a Windows script.
#![cfg(windows)]

use super::*;
use crate::bounce_plan::vst3_pack::{PackExportSettings, PackRequest, PackRow, plan_pack};
use crate::drum_vst::DrumVstLiveHandle;
use crate::vst3::{Vst3Manager, Vst3PluginInfo, Vst3ScanReport};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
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
/// A message and its line end can come one after the other, so only many empty lines are the end.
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
set \"empty=0\"
:next
set \"line=\"
set /p line=
if not defined line (
set /a empty+=1
if !empty! gtr 20 exit
goto next
)
set \"empty=0\"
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

    /// Changes a line of the pretend host for this test.
    fn teach(&self, line: &str, new: &str) {
        let host = self.scratch.path("host.cmd");
        let script = std::fs::read_to_string(&host).unwrap();
        assert!(script.contains(line), "{line}");
        std::fs::write(&host, script.replace(line, new)).unwrap();
    }

    /// The plug-in does not hand over its settings.
    fn keep_settings_back(&self) {
        self.teach("echo %%i\tSTATE\t!sound!", "echo %%i\tERROR\tbusy");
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
        let deadline = Instant::now() + Duration::from_secs(60);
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
        let path = self.scratch.path("kit.sfz");
        handle(&mut self.app, &json!({ "kind": kind, "trackId": 1, "path": path.to_string_lossy() })).unwrap();
    }

    fn draw_note(&mut self, start_ms: f64) {
        let note = json!({ "kind": "add_note", "trackId": 1, "startMs": start_ms, "endMs": start_ms + 200.0, "pitch": 60, "velocity": 100 });
        handle(&mut self.app, &note).unwrap();
    }

    fn notes(&self) -> usize {
        self.app.keysound.keysounds.document.tracks[0].notes.len()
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
    for kind in ["clear_instrument", "load_soundfont", "delete_track"] {
        let mut desk = Desk::new("plug-in-undo-clear");
        std::fs::write(desk.scratch.path("kit.sfz"), "<region> sample=a.wav").unwrap();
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

/// A big plug-in takes seconds to come. Ctrl+Z right after the wrong pick means the pick.
#[test]
fn undo_while_a_picked_plug_in_loads_takes_back_the_pick_and_not_a_note() {
    let mut desk = Desk::new("plug-in-undo-loading");
    handle(&mut desk.app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    desk.draw_note(1000.0);
    let path = desk.plug_in();
    desk.app.spawn_keysounds_load_vst3(1, path, Some(ID.into()), "Vital".into()).unwrap();
    desk.draw_note(2000.0);
    desk.act("undo");
    assert_eq!((desk.notes(), desk.app.poll_keysounds_vst3_load()), (1, None), "drawn after the pick, so it goes first");
    desk.app.take_notices();
    desk.act("undo");
    let said: Vec<_> = desk.app.take_notices().into_iter().map(|notice| notice.body).collect();
    assert_eq!((desk.notes(), said), (1, vec!["Stopped loading Vital.".to_string()]));
    assert!(matches!(desk.app.poll_keysounds_vst3_load(), Some(Ok(_))), "whoever waits for it hears no error");
    assert!(desk.app.poll_keysounds_vst3_load().is_some(), "nothing loads any more");

    desk.act("undo");
    desk.act("redo");
    assert_eq!(desk.notes(), 1, "Redo still has the note");
}

/// What is picked inside a plug-in is no step: Undo of a note leaves it alone, also while the plug-in is not back yet.
#[test]
fn undo_of_a_note_keeps_the_sound_of_a_plug_in_that_still_loads() {
    let mut desk = Desk::new("plug-in-undo-sound");
    desk.go();
    desk.list_plug_in();
    desk.open_file(1);
    assert_eq!(desk.plays(), is("Vital.vst3", SOUND));
    handle(&mut desk.app, &json!({ "kind": "save_dawsuks" })).unwrap();
    desk.draw_note(1000.0);
    desk.turn_knob(KNOB);
    desk.act("delete_track");
    std::fs::remove_file(desk.scratch.path("go")).unwrap();
    desk.act("undo");
    assert_eq!((running(&desk.app), desk.sounds()), (0, vec![KNOB]));
    desk.act("undo");
    assert_eq!((desk.notes(), desk.sounds()), (0, vec![KNOB]));
    assert!(desk.app.has_dirty_keysounds(), "the saved file has the sound from before");
    desk.act("redo");
    desk.act("undo");
    assert!(desk.app.has_dirty_keysounds(), "the second time, too");
    desk.go();
    assert_eq!(desk.plays(), is("Vital.vst3", KNOB));
}

#[test]
fn a_track_that_comes_back_leaves_the_sound_of_one_that_still_loads() {
    let mut desk = Desk::new("plug-in-undo-two");
    desk.go();
    desk.list_plug_in();
    desk.open_file(2);
    desk.until("both tracks", |app| running(app) == 2);
    desk.act("delete_track");
    let second = desk.app.keysound.keysound_history.track_instances[&2].clone();
    desk.app.plugins.vst3.set_plugin_state(&second, KNOB).unwrap();
    handle(&mut desk.app, &json!({ "kind": "delete_track", "trackId": 2 })).unwrap();
    std::fs::remove_file(desk.scratch.path("go")).unwrap();
    desk.act("undo");
    desk.act("undo");
    desk.go();
    desk.until("both tracks again", |app| running(app) == 2);
    desk.app.remember_vst3_instruments();
    assert_eq!(desk.sounds(), [SOUND, KNOB]);
}

/// Two quick clicks on the piano: each one needs its own file until it is read.
#[test]
fn two_previews_of_a_plug_in_never_share_a_folder() {
    let mut desk = Desk::new("plug-in-two-previews");
    let line = "if \"%%j\"==\"SETSTATE\"";
    desk.teach(line, &format!("if \"%%j\"==\"RENDER\" echo %%k>>\"%~dp0render.log\"\r\n{line}"));
    desk.go();
    handle(&mut desk.app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    let path = desk.plug_in();
    desk.app.keysound.keysounds.document.tracks[0].instrument.soundfont_path = Some(path.to_string_lossy().into_owned());

    let log = desk.scratch.path("render.log");
    let rendered = || std::fs::read_to_string(&log).unwrap_or_default();
    for (clicks, pitch) in [(1, 60), (2, 64)] {
        handle(&mut desk.app, &json!({ "kind": "preview_note", "trackId": 1, "pitch": pitch })).unwrap();
        desk.until("the preview", |_| rendered().matches('\n').count() == clicks);
    }
    let files = rendered();
    let folders: Vec<_> = files.lines().map(|file| Path::new(file).parent().unwrap()).collect();
    assert_ne!(folders[0], folders[1], "the folders of the two previews");
}

#[test]
fn a_pack_is_not_made_when_the_instrument_keeps_its_settings_back() {
    let mut desk = Desk::new("plug-in-pack-settings");
    desk.keep_settings_back();
    desk.go();
    let path = desk.plug_in();
    let vst3 = &mut desk.app.plugins.vst3;
    let id = vst3.load_instrument(path.clone(), Some(ID.into())).unwrap().id;
    let sound = vst3.take_shm(&id).unwrap().unwrap();
    let (kit, _source) = DrumVstLiveHandle::new(id, "Vital".into(), path.to_string_lossy().into_owned(), Some(ID.into()), false, Box::new(sound));
    desk.app.plugins.drum_vst = Some(kit);

    let target = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(1) };
    let kick = PackRow { name: "Kick".into(), note: Some(36), channel: 9, target: Some(target), velocity: 100, gain_db: 0.0, extra: false, piece: None };
    let folder = desk.scratch.path("pack");
    std::fs::create_dir_all(&folder).unwrap();
    let files = plan_pack(&[kick]);
    let request = PackRequest { preset_name: "My Kit".into(), folder: folder.clone(), files, replace: false, export_settings: PackExportSettings::default() };
    assert_eq!(desk.app.start_vst3_pack(request), Err("Could not read the drum instrument settings.".to_string()));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "no file is written");
}

#[test]
fn a_keysound_export_says_when_the_plug_in_keeps_its_settings_back() {
    let mut desk = Desk::new("plug-in-export-settings");
    desk.keep_settings_back();
    desk.go();
    desk.list_plug_in();
    desk.open_file(1);
    desk.until("the plug-in", |app| running(app) == 1);
    let app = &mut desk.app;
    app.plugins.vst3.warnings().take_all();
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
    let job = prepare_keysound_render_job(app, &[entry]).unwrap();
    let render::PreparedKeysoundTrack::Vst3 { saved_state, .. } = &job.track_targets[&1].1 else { panic!("the plug-in renders") };
    assert_eq!(saved_state.as_deref(), Some(SOUND), "the settings saved in the track");
    let said = app.plugins.vst3.warnings().take_all();
    assert!(said.iter().any(|warning| warning.starts_with("Vital did not hand over its settings")), "{said:?}");
}
