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
    (scratch, app)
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
