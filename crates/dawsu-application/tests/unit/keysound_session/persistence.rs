use super::*;
use crate::keysound_session::handle;
use crate::keysound_session::tests::setup_fixture;
use dawsu_test_support::Scratch;
use serde_json::json;

fn open_map(name: &str) -> (Scratch, Application) {
    let (scratch, _, app) = setup_fixture(name, "0,500,4,1,0,100,1,0", "256,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
    (scratch, app)
}

/// What a sampler with a big library stores: 17 MB of base64 text.
fn big_settings() -> String {
    "QUJD".repeat(17 * 1024 * 1024 / 4)
}

/// Without the settings in the message: they are 17 MB.
fn assert_track_has(app: &Application, settings: &str) {
    let tracks = &app.keysound.keysounds.document.tracks;
    assert_eq!(tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Lead"], "the tracks on the screen");
    assert!(tracks[0].instrument.vst3_state_b64.as_deref() == Some(settings), "the plug-in settings of the track");
}

#[test]
fn a_track_with_big_plug_in_settings_is_there_after_save_and_reopen() {
    let (scratch, mut app) = open_map("keysound-big-own");
    let settings = big_settings();
    handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    app.keysound.keysounds.document.tracks[0].instrument.vst3_state_b64 = Some(settings.clone());
    handle(&mut app, &json!({ "kind": "save_dawsuks" })).unwrap();
    let map = app.document().unwrap().path.clone();
    drop(app);

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    crate::tests::wait(&mut app);
    assert_track_has(&app, &settings);
}

#[test]
fn a_keysound_file_with_big_plug_in_settings_is_copied_in() {
    let (scratch, mut app) = open_map("keysound-big-picked");
    let settings = big_settings();
    let mut project = KeysoundProject::new("", "Mine");
    project.document.add_track("Lead", 0, false);
    project.document.tracks[0].instrument.vst3_state_b64 = Some(settings.clone());
    let file = scratch.path("mine.dawsuks");
    std::fs::write(&file, project.to_json().unwrap()).unwrap();

    let opened = handle(&mut app, &json!({ "kind": "load_dawsuks", "path": file.to_string_lossy() }));
    assert_eq!(opened.err(), None);
    assert_track_has(&app, &settings);
}
