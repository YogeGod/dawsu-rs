//! Opening a keysound file copies its tracks into the difficulty.

use super::*;
use crate::async_jobs::vst3_remember::restore_plan;
use dawsu_keysounding::KeysoundProject;
use dawsu_test_support::Scratch;

const PLUGIN: &str = "C:/VST3/Vital.vst3";

fn wait(app: &mut Application) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while app.jobs.busy {
        app.poll();
        assert!(std::time::Instant::now() < deadline, "{}", app.status());
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn fixture(name: &str) -> (Scratch, Application) {
    let (scratch, _, mut app) = super::tests::setup_fixture(name, "0,500,4,1,0,100,1,0", "256,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
    // No plug-in host here: a plug-in that starts again fails in the background.
    app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(scratch.path("no-host.exe"));
    scan_finds(&mut app, &[(PLUGIN, "VITAL")]);
    (scratch, app)
}

/// A scan ends that found the plug-ins with these paths and IDs.
fn scan_finds(app: &mut Application, plugins: &[(&str, &str)]) {
    let info = |(path, uid): &(&str, &str)| crate::vst3::Vst3PluginInfo {
        path: path.into(),
        uid: (*uid).into(),
        name: "Synth".into(),
        vendor: String::new(),
        is_instrument: true,
        is_effect: false,
    };
    let plugins: Vec<_> = plugins.iter().map(info).collect();
    let discovered_paths = plugins.iter().map(|plugin| plugin.path.clone()).collect();
    let report = crate::vst3::Vst3ScanReport { discovered_paths, plugins, skipped: vec![], blocked: vec![], sidecar_available: true };
    app.plugins.vst3.apply_scan_result(&report, Default::default(), false);
    app.find_project_plugins();
}

/// A keysound file whose tracks play these paths, each with an ID when it has one.
fn file_with_paths(scratch: &Scratch, paths: &[(&str, Option<&str>)]) -> PathBuf {
    let mut project = KeysoundProject::new("", "Mine");
    for (path, uid) in paths {
        project.document.add_track("Elsewhere", 0, false);
        let instrument = &mut project.document.tracks.last_mut().unwrap().instrument;
        instrument.name = format!("{} (vst3-3)", path.rsplit(['/', '\\']).next().unwrap());
        instrument.soundfont_path = Some((*path).into());
        instrument.vst3_plugin_uid = uid.map(Into::into);
        instrument.vst3_state_b64 = Some("Qg==".into());
    }
    let file = scratch.path("theirs.dawsuks");
    std::fs::write(&file, project.to_json().unwrap()).unwrap();
    file
}

/// The path of each track.
fn paths(app: &Application) -> Vec<&str> {
    app.keysound.keysounds.document.tracks.iter().map(|t| t.instrument.soundfont_path.as_deref().unwrap()).collect()
}

/// Another window that opens the same difficulty.
fn window(scratch: &Scratch, map: PathBuf) -> Application {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    wait(&mut app);
    assert!(app.error().is_none(), "{:?}", app.error());
    app
}

fn map(app: &Application) -> PathBuf {
    app.document().unwrap().path.clone()
}

/// The keysound file that belongs to the open difficulty.
fn own_file(app: &Application) -> PathBuf {
    default_dawsuks_path_for(&app.shell.data_root, &map(app))
}

/// A keysound file with one track. With `sound`, the track plays a plug-in with that sound.
fn keysound_file(scratch: &Scratch, name: &str, track: &str, sound: Option<&str>) -> PathBuf {
    let mut project = KeysoundProject::new("", "Mine");
    project.document.add_track(track, 0, false);
    if let Some(sound) = sound {
        give_plugin(&mut project.document, sound);
    }
    let path = scratch.path(name);
    std::fs::write(&path, project.to_json().unwrap()).unwrap();
    path
}

fn give_plugin(document: &mut KeysoundDocument, sound: &str) {
    let instrument = &mut document.tracks[0].instrument;
    instrument.soundfont_path = Some(PLUGIN.into());
    instrument.vst3_state_b64 = Some(sound.into());
}

fn open_file(app: &mut Application, path: &Path) -> Result<Value, String> {
    handle(app, &json!({ "kind": "load_dawsuks", "path": path.to_string_lossy() }))
}

fn act(app: &mut Application, kind: &str) {
    handle(app, &json!({ "kind": kind })).unwrap();
}

fn tracks(app: &Application) -> Vec<&str> {
    app.keysound.keysounds.document.tracks.iter().map(|t| t.name.as_str()).collect()
}

fn save(app: &mut Application) {
    app.save();
    wait(app);
}

#[test]
fn opened_tracks_stay_with_the_difficulty_and_the_file_does_not_change() {
    let (scratch, mut app) = fixture("keysounds-copied-in");
    let file = keysound_file(&scratch, "mine.dawsuks", "Elsewhere", None);
    let bytes = std::fs::read(&file).unwrap();
    open_file(&mut app, &file).unwrap();
    assert_eq!(app.status(), "The tracks from mine.dawsuks are in this difficulty now. Save keeps them here. mine.dawsuks itself does not change.");
    assert!(app.has_dirty_keysounds(), "they are not saved with the difficulty yet");
    act(&mut app, "add_track");
    save(&mut app);
    assert!(app.error().is_none() && !app.is_dirty(), "{:?}", app.error());
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    let map = map(&app);
    drop(app);
    let app = window(&scratch, map);
    assert_eq!(tracks(&app).len(), 2);
    assert_eq!(tracks(&app)[0], "Elsewhere");
}

#[test]
fn one_undo_brings_back_the_tracks_that_were_there() {
    let (scratch, mut app) = fixture("keysounds-copied-undo");
    handle(&mut app, &json!({ "kind": "add_track", "name": "Here" })).unwrap();
    save(&mut app);
    let file = keysound_file(&scratch, "mine.dawsuks", "Elsewhere", None);
    open_file(&mut app, &file).unwrap();
    assert!(app.status().ends_with("Ctrl+Z brings back the tracks that were here."), "{}", app.status());
    act(&mut app, "undo");
    assert_eq!(tracks(&app), ["Here"]);
    assert!(!app.has_dirty_keysounds(), "these are the saved ones");
    act(&mut app, "redo");
    assert_eq!(tracks(&app), ["Elsewhere"]);
    assert!(app.has_dirty_keysounds());
}

#[test]
fn the_plug_in_of_the_track_before_does_not_go_on() {
    let (scratch, mut app) = fixture("keysounds-copied-plugin");
    handle(&mut app, &json!({ "kind": "add_track", "name": "Here" })).unwrap();
    give_plugin(&mut app.keysound.keysounds.document, "QQ==");
    app.keysound.keysound_history.track_instances.insert(1, "vst3-running".into());
    let sound = |app: &Application| restore_plan(app).into_iter().map(|track| track.state_b64.unwrap()).collect::<Vec<_>>();
    open_file(&mut app, &keysound_file(&scratch, "mine.dawsuks", "Elsewhere", Some("Qg=="))).unwrap();
    assert!(app.keysound.keysound_history.track_instances.is_empty());
    assert_eq!(sound(&app), ["Qg=="], "it starts again with the sound of the file");
    save(&mut app);
    let saved = KeysoundProject::from_json(&std::fs::read_to_string(own_file(&app)).unwrap()).unwrap();
    assert_eq!(saved.document.tracks[0].instrument.vst3_state_b64.as_deref(), Some("Qg=="));

    app.keysound.keysound_history.track_instances.insert(1, "vst3-running".into());
    act(&mut app, "undo");
    assert_eq!(sound(&app), ["QQ=="], "Undo starts the one of the track before");
    app.keysound.keysound_history.track_instances.insert(1, "vst3-running".into());
    act(&mut app, "redo");
    assert_eq!(sound(&app), ["Qg=="]);
}

#[test]
fn undo_of_a_note_leaves_the_plug_ins_running() {
    let (scratch, mut app) = fixture("keysounds-note-undo");
    open_file(&mut app, &keysound_file(&scratch, "mine.dawsuks", "Elsewhere", Some("Qg=="))).unwrap();
    app.keysound.keysound_history.track_instances.insert(1, "vst3-running".into());
    handle(&mut app, &json!({ "kind": "add_note", "trackId": 1, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 })).unwrap();
    act(&mut app, "undo");
    act(&mut app, "redo");
    assert_eq!(app.keysound.keysound_history.track_instances.get(&1).map(String::as_str), Some("vst3-running"));
}

#[test]
fn a_plug_in_that_still_loads_does_not_land_on_the_opened_tracks() {
    let (scratch, mut app) = fixture("keysounds-copied-loading");
    handle(&mut app, &json!({ "kind": "add_track", "name": "Here" })).unwrap();
    let host = scratch.path("host.exe");
    std::fs::write(&host, b"").unwrap();
    app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(host);
    app.spawn_keysounds_load_vst3(1, scratch.path("Vital.vst3"), None, "Vital".into()).unwrap();
    open_file(&mut app, &keysound_file(&scratch, "mine.dawsuks", "Elsewhere", None)).unwrap();
    assert!(matches!(app.poll_keysounds_vst3_load(), Some(Err(_))), "nobody waits for it any more");
}

#[test]
fn opening_the_same_tracks_again_changes_nothing() {
    let (scratch, mut app) = fixture("keysounds-copied-twice");
    let file = keysound_file(&scratch, "mine.dawsuks", "Elsewhere", Some("Qg=="));
    open_file(&mut app, &file).unwrap();
    save(&mut app);
    app.keysound.keysound_history.track_instances.insert(1, "vst3-running".into());
    open_file(&mut app, &file).unwrap();
    assert!(!app.has_dirty_keysounds());
    assert_eq!(app.keysound.keysound_history.track_instances.len(), 1, "no plug-in starts again");
    assert!(!app.status().contains("Ctrl+Z"), "{}", app.status());
}

#[test]
fn opening_a_file_gets_past_a_damaged_one_of_the_difficulty() {
    let (scratch, app) = fixture("keysounds-damaged-own");
    let (map, own) = (map(&app), own_file(&app));
    drop(app);
    std::fs::create_dir_all(own.parent().unwrap()).unwrap();
    std::fs::write(&own, b"{ damaged").unwrap();
    let mut app = window(&scratch, map.clone());
    open_file(&mut app, &keysound_file(&scratch, "mine.dawsuks", "Elsewhere", None)).unwrap();
    assert!(app.status().ends_with(replace::DAMAGED), "{}", app.status());
    save(&mut app);
    assert!(app.error().is_none() && !app.has_dirty_keysounds(), "{:?}", app.error());
    assert!(backups(&scratch.path("data/backups")).iter().any(|bytes| bytes == b"{ damaged"));
    drop(app);
    assert_eq!(tracks(&window(&scratch, map)), ["Elsewhere"]);
}

#[test]
fn a_saved_copy_opens_in_another_difficulty_and_changes_nothing_here() {
    let (scratch, mut app) = fixture("keysounds-save-as");
    handle(&mut app, &json!({ "kind": "add_track", "name": "Here" })).unwrap();
    let save_as = |app: &mut Application, name: &str| handle(app, &json!({ "kind": "save_dawsuks_copy", "path": scratch.path(name).to_string_lossy() }));
    save_as(&mut app, "mine").unwrap();
    assert_eq!(app.status(), "Saved a copy of the keysounds: mine.dawsuks", "the ending is added");
    assert!(app.has_dirty_keysounds() && !own_file(&app).exists(), "Save still has to keep them with the difficulty");
    let copy = std::fs::read(scratch.path("mine.dawsuks")).unwrap();

    // The file window did not ask about a name that only got its ending here.
    handle(&mut app, &json!({ "kind": "add_track", "name": "Later" })).unwrap();
    assert!(save_as(&mut app, "mine").unwrap_err().contains("mine.dawsuks is there already."));
    assert_eq!(std::fs::read(scratch.path("mine.dawsuks")).unwrap(), copy);
    save_as(&mut app, "mine.dawsuks").unwrap();

    let easy = map(&app).with_file_name("easy.osu");
    std::fs::copy(map(&app), &easy).unwrap();
    let mut other = window(&scratch, easy);
    open_file(&mut other, &scratch.path("mine.dawsuks")).unwrap();
    assert_eq!(tracks(&other), ["Here", "Later"]);
    assert_eq!(other.keysound.keysounds.document, app.keysound.keysounds.document);
}

#[test]
fn saving_a_copy_over_the_own_file_is_a_normal_save() {
    let (_scratch, mut app) = fixture("keysounds-save-as-own");
    handle(&mut app, &json!({ "kind": "add_track", "name": "Here" })).unwrap();
    let own = own_file(&app);
    handle(&mut app, &json!({ "kind": "save_dawsuks_copy", "path": own.to_string_lossy() })).unwrap();
    assert!(own.is_file() && !app.has_dirty_keysounds());
}

/// The contents of all files in a folder and in the folders in it.
fn backups(folder: &Path) -> Vec<Vec<u8>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap().map(Result::unwrap) {
        if entry.file_type().unwrap().is_dir() {
            found.extend(backups(&entry.path()));
        } else {
            found.push(std::fs::read(entry.path()).unwrap());
        }
    }
    found
}

#[test]
fn save_does_not_write_over_the_keysounds_of_another_window() {
    let (scratch, mut app) = fixture("keysounds-two-windows");
    let mut other = window(&scratch, map(&app));
    handle(&mut other, &json!({ "kind": "add_track", "name": "Other window" })).unwrap();
    act(&mut other, "save_dawsuks");
    let theirs = std::fs::read(own_file(&app)).unwrap();
    open_file(&mut app, &keysound_file(&scratch, "mine.dawsuks", "Elsewhere", None)).unwrap();
    save(&mut app);
    let error = app.take_error().unwrap();
    assert!(error.contains("changed on disk") && error.contains("Save keysounds as…"), "{error}");
    assert!(app.has_dirty_keysounds());
    assert_eq!(tracks(&app), ["Elsewhere"]);
    assert_eq!(std::fs::read(own_file(&app)).unwrap(), theirs);
}

#[test]
fn a_keysound_file_needs_an_open_difficulty_and_no_running_export() {
    let (scratch, mut app) = fixture("keysounds-open-refused");
    let file = keysound_file(&scratch, "mine.dawsuks", "Elsewhere", None);
    let (_send, receive) = std::sync::mpsc::channel();
    app.jobs.async_jobs.keysounds_bounce = Some(receive);
    assert_eq!(open_file(&mut app, &file).unwrap_err(), "Wait for the keysound export to finish first.");
    app.jobs.async_jobs.keysounds_bounce = None;
    std::fs::write(&file, b"{ damaged").unwrap();
    assert!(open_file(&mut app, &file).is_err());
    assert!(tracks(&app).is_empty() && !app.has_dirty_keysounds());
    let mut empty = Application::headless_with_projects(scratch.path("other-data"));
    assert_eq!(open_file(&mut empty, &file).unwrap_err(), "Open a difficulty first.");
}

/// Neither a plug-in in the network nor one that was only downloaded starts. A plug-in that was
/// scanned here is found by its ID, wherever it is.
#[test]
fn a_file_from_somebody_else_starts_only_plug_ins_that_were_scanned_here() {
    let (scratch, mut app) = fixture("keysounds-foreign-plugins");
    let id = "00112233445566778899AABBCCDDEEFF";
    let here = scratch.path("VST3/Renamed.vst3").to_string_lossy().into_owned();
    scan_finds(&mut app, &[(&here, id)]);
    let foreign = [(r"\\server\share\Evil.vst3", None), (r"C:\Users\x\Downloads\Evil2.vst3", Some("EVIL")), (r"D:\VST3\Synth.vst3", Some(id))];
    open_file(&mut app, &file_with_paths(&scratch, &foreign)).unwrap();
    assert_eq!(paths(&app), ["Evil.vst3", "Evil2.vst3", &here]);
    // A plug-in host refuses a name without a folder.
    let starts: Vec<_> = restore_plan(&app).into_iter().map(|track| track.plugin_path).filter(|path| path.is_absolute()).collect();
    assert_eq!(starts, [PathBuf::from(&here)]);
    let end = " dawsu! did not find: Evil.vst3, Evil2.vst3. Their settings stay on the tracks. Scan VST3 in the instrument menu looks for plug-ins again.";
    assert!(app.status().ends_with(end), "{}", app.status());
    let kept = &app.keysound.keysounds.document.tracks[1].instrument;
    assert_eq!((kept.vst3_plugin_uid.as_deref(), kept.vst3_state_b64.as_deref()), (Some("EVIL"), Some("Qg==")));
    save(&mut app);
    let saved = std::fs::read_to_string(own_file(&app)).unwrap();
    assert!(!saved.contains("server") && !saved.contains("Downloads"), "{saved}");
}

/// The plug-in is found by a scan while the difficulty is open, and also by one at another time.
#[test]
fn a_scan_brings_back_the_plug_ins_of_an_opened_file() {
    let id = "00112233445566778899AABBCCDDEEFF";
    for reopened in [false, true] {
        let (scratch, mut app) = fixture("keysounds-scan-later");
        let here = scratch.path("VST3/Later.vst3").to_string_lossy().into_owned();
        open_file(&mut app, &file_with_paths(&scratch, &[(r"D:\VST3\Later.vst3", Some(id))])).unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": 1, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 })).unwrap();
        save(&mut app);
        assert_eq!(paths(&app), ["Later.vst3"]);
        if reopened {
            let map = map(&app);
            drop(app);
            app = Application::headless_with_projects(scratch.path("data"));
            app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(scratch.path("no-host.exe"));
            scan_finds(&mut app, &[(&here, id)]);
            app.request_open(map);
            wait(&mut app);
        } else {
            scan_finds(&mut app, &[(&here, id)]);
        }
        assert_eq!(paths(&app), [&here], "reopened: {reopened}");
        assert_eq!(restore_plan(&app)[0].state_b64.as_deref(), Some("Qg=="), "with its sound");
        assert!(!app.has_dirty_keysounds(), "that is no change of the mapper");
        if !reopened {
            act(&mut app, "undo");
            assert_eq!(paths(&app), [&here], "a step from before the scan has it, too");
        }
    }
}

#[test]
fn a_soundfont_of_an_opened_file_plays_only_from_a_drive_of_this_computer() {
    let (scratch, mut app) = fixture("keysounds-foreign-soundfonts");
    let own = scratch.path("Piano.sf2");
    std::fs::write(&own, b"soundfont").unwrap();
    let own = own.to_string_lossy().into_owned();
    let gone = scratch.path("Gone.sf2").to_string_lossy().into_owned();
    let file = file_with_paths(&scratch, &[(&own, None), (r"\\server\share\Evil.sf2", None), (&gone, None)]);
    open_file(&mut app, &file).unwrap();
    assert_eq!(paths(&app), [&own, "dawsuhs:0/Evil.sf2", "dawsuhs:0/Gone.sf2"]);
    assert!(app.status().ends_with(" dawsu! did not find: Evil.sf2, Gone.sf2. Their settings stay on the tracks."), "{}", app.status());
}

#[test]
fn a_shared_copy_does_not_say_where_the_map_is() {
    let (scratch, mut app) = fixture("keysounds-save-as-private");
    handle(&mut app, &json!({ "kind": "add_track", "name": "Here" })).unwrap();
    give_plugin(&mut app.keysound.keysounds.document, "QQ==");
    assert!(!app.keysound.keysounds.song_path.is_empty());
    for (target, kept) in [("Keysounds", "Keysounds"), (r"C:\Users\x\Songs\a.osu", "")] {
        app.keysound.keysounds.target_difficulty = target.into();
        handle(&mut app, &json!({ "kind": "save_dawsuks_copy", "path": scratch.path("mine.dawsuks").to_string_lossy() })).unwrap();
        let copy = KeysoundProject::from_json(&std::fs::read_to_string(scratch.path("mine.dawsuks")).unwrap()).unwrap();
        assert_eq!((copy.song_path.as_str(), copy.target_difficulty.as_str()), ("", kept));
        assert_eq!(copy.document.tracks[0].instrument.soundfont_path.as_deref(), Some(PLUGIN), "an older dawsu! needs it");
    }
    assert!(!app.keysound.keysounds.song_path.is_empty(), "nothing changes here");
}

/// Only a SoundFont keeps its place. Any other file that is there could be a plug-in in disguise.
#[test]
fn an_opened_file_never_names_another_file_of_this_computer() {
    let (scratch, mut app) = fixture("keysounds-foreign-file");
    // Windows drops a dot at the end, so the last one names Evil.vst3.
    for (name, spelled) in [("bg.png", "bg.png"), ("Evil.dll", "Evil.dll"), ("Evil.vst3", "Evil.vst3.")] {
        std::fs::write(scratch.path(name), b"x").unwrap();
        let path = scratch.path(spelled).to_string_lossy().into_owned();
        open_file(&mut app, &file_with_paths(&scratch, &[(&path, None)])).unwrap();
        assert!(!Path::new(paths(&app)[0]).is_absolute(), "{path}");
        assert!(app.status().contains("dawsu! did not find"), "{}", app.status());
    }
}

#[test]
fn save_gets_past_a_damaged_file_of_the_difficulty() {
    let (scratch, app) = fixture("keysounds-damaged-save");
    let (map, own) = (map(&app), own_file(&app));
    drop(app);
    std::fs::create_dir_all(own.parent().unwrap()).unwrap();
    std::fs::write(&own, b"{ damaged").unwrap();
    let mut app = window(&scratch, map.clone());
    handle(&mut app, &json!({ "kind": "add_track", "name": "Drawn" })).unwrap();
    save(&mut app);
    assert!(app.error().is_none() && !app.has_dirty_keysounds(), "{:?}", app.error());
    assert!(backups(&scratch.path("data/backups")).iter().any(|bytes| bytes == b"{ damaged"));
    drop(app);
    assert_eq!(tracks(&window(&scratch, map)), ["Drawn"]);
}

/// Another difficulty in the folder, on its way to be opened.
fn switch_begins(app: &mut Application) -> PathBuf {
    let easy = map(app).with_file_name("easy.osu");
    std::fs::copy(map(app), &easy).unwrap();
    app.request_open(easy.clone());
    assert!(app.jobs.busy);
    easy
}

#[test]
fn a_note_drawn_while_another_difficulty_loads_is_asked_about() {
    let (_scratch, mut app) = fixture("keysounds-drawn-while-loading");
    handle(&mut app, &json!({ "kind": "add_track", "name": "Here" })).unwrap();
    save(&mut app);
    let hard = map(&app);
    let easy = switch_begins(&mut app);
    handle(&mut app, &json!({ "kind": "add_note", "trackId": 1, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 })).unwrap();
    wait(&mut app);
    assert!(app.has_pending_open() && map(&app) == hard, "it asks first");
    assert_eq!(app.keysound.keysounds.document.tracks[0].notes.len(), 1);
    save(&mut app);
    assert!(map(&app).ends_with("easy.osu") && !app.has_pending_open(), "{:?} {easy:?}", app.error());
    app.request_open(hard);
    wait(&mut app);
    assert_eq!(app.keysound.keysounds.document.tracks[0].notes.len(), 1, "it was saved");
}

#[test]
fn a_plug_in_that_loaded_or_a_note_taken_back_does_not_stop_the_switch() {
    let (_scratch, mut app) = fixture("keysounds-loaded-while-loading");
    handle(&mut app, &json!({ "kind": "add_track", "name": "Here" })).unwrap();
    save(&mut app);
    switch_begins(&mut app);
    handle(&mut app, &json!({ "kind": "add_note", "trackId": 1, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 })).unwrap();
    act(&mut app, "undo");
    wait(&mut app);
    assert!(!app.has_pending_open() && map(&app).ends_with("easy.osu"), "nothing is unsaved");

    handle(&mut app, &json!({ "kind": "add_track", "name": "Here" })).unwrap();
    save(&mut app);
    let hard = map(&app).with_file_name("hard2.osu");
    std::fs::copy(map(&app), &hard).unwrap();
    app.request_open(hard);
    let before = app.keysound.keysounds.document.clone();
    give_plugin(&mut app.keysound.keysounds.document, "QQ==");
    app.keysound.keysound_history.record_loaded(before, 1);
    assert!(app.has_dirty_keysounds());
    wait(&mut app);
    assert!(!app.has_pending_open() && map(&app).ends_with("hard2.osu"));
}
