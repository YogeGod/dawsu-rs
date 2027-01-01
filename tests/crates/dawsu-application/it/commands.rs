use dawsu_application::Application;
use dawsu_editor::keys::{Key, KeyChord, Mods};

fn open_fixture(app: &mut Application, scratch: &dawsu_test_support::Scratch) {
    let map = scratch.path("Test.osu");
    std::fs::write(&map, include_bytes!("../project-fixture.osu")).unwrap();
    app.request_open(map);
    crate::poll_until_idle(app);
    assert!(app.document().is_some());
}

#[test]
fn keys_ask_for_their_window_and_undo_without_a_map_does_nothing() {
    let mut app = Application::headless();
    app.key(KeyChord::new(Key::O, Mods::CTRL));
    assert_eq!(app.requests().len(), 1);
    app.command("undo");
    assert!(!app.is_dirty());

    let scratch = dawsu_test_support::Scratch::new("legacy-window-keys");
    let mut app = Application::headless();
    open_fixture(&mut app, &scratch);
    for (key, mods, request) in [(Key::F, Mods::CTRL, "filter"), (Key::N, Mods::CTRL, "newDiff"), (Key::O, Mods::CTRL | Mods::SHIFT, "openFolder")] {
        app.key(KeyChord::new(key, mods));
        assert_eq!(app.requested_edit(), Some(request));
        app.cancel_timeline_edit();
    }
}

#[test]
fn imported_legacy_archive_library_and_export_keys_route_to_their_actions() {
    let scratch = dawsu_test_support::Scratch::new("legacy-output-keys");
    let keys = scratch.path("Legacy.dawsukeys");
    std::fs::write(&keys, br#"{"version":1,"keys":{"importOsz":["None+F6"],"openHitsoundFolder":["None+F7"],"reviewOutput":["None+F8"]}}"#).unwrap();
    let mut app = Application::headless();
    app.import_shortcuts(&keys).unwrap();
    for (key, request) in [(Key::F6, "importOsz"), (Key::F7, "openHitsoundFolder")] {
        app.key(KeyChord::new(key, Mods::NONE));
        assert_eq!(app.requested_edit(), Some(request));
        app.cancel_timeline_edit();
    }
    app.key(KeyChord::new(Key::F8, Mods::NONE));
    assert!(app.requested_edit().is_none(), "export settings need an open difficulty");

    open_fixture(&mut app, &scratch);
    app.key(KeyChord::new(Key::F8, Mods::NONE));
    assert_eq!(app.requested_edit(), Some("reviewOutput"));
}
