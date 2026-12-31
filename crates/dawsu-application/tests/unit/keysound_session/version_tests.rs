//! Keysound files of a newer dawsu!, and files that cannot be read, are never written over.

use super::guard::{NEWER, UNREADABLE_TARGET};
use super::*;
use crate::tests::wait;
use dawsu_keysounding::KeysoundProject;
use dawsu_test_support::Scratch;

/// Nothing but the version is known about a newer file.
const FUTURE: &[u8] = br#"{"version": 99, "tracks": "somewhere else"}"#;

struct Desk {
    scratch: Scratch,
    map: PathBuf,
}

impl Desk {
    /// A difficulty whose own keysound file holds `own`.
    fn new(name: &str, own: &[u8]) -> Self {
        let (scratch, _, app) = super::tests::setup_fixture(name, "0,500,4,1,0,100,1,0", "256,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
        let map = app.document().unwrap().path.clone();
        drop(app);
        let desk = Self { scratch, map };
        std::fs::create_dir_all(desk.own().parent().unwrap()).unwrap();
        std::fs::write(desk.own(), own).unwrap();
        desk
    }

    fn own(&self) -> PathBuf {
        default_dawsuks_path_for(&self.scratch.path("data"), &self.map)
    }

    fn open(&self) -> Application {
        let mut app = Application::headless_with_projects(self.scratch.path("data"));
        app.request_open(self.map.clone());
        wait(&mut app);
        assert!(app.error().is_none(), "{:?}", app.error());
        app
    }

    /// A keysound file with one track, elsewhere.
    fn elsewhere(&self) -> PathBuf {
        let mut project = KeysoundProject::new("", "Mine");
        project.document.add_track("Elsewhere", 0, false);
        let path = self.scratch.path("mine.dawsuks");
        std::fs::write(&path, project.to_json().unwrap()).unwrap();
        path
    }
}

fn act(app: &mut Application, kind: &str, path: &Path) -> Result<Value, String> {
    handle(app, &json!({ "kind": kind, "name": "Drawn", "path": path.to_string_lossy(), "overwrite": true }))
}

fn warnings(app: &Application, text: &str) -> usize {
    app.warnings().iter().filter(|warning| *warning == text).count()
}

#[test]
fn newer_keysounds_of_the_difficulty_are_named_and_stay() {
    let desk = Desk::new("keysounds-newer-own", FUTURE);
    let mut app = desk.open();
    assert_eq!(warnings(&app, NEWER), 1, "{:?}", app.warnings());
    assert!(!app.has_dirty_keysounds());

    act(&mut app, "add_track", Path::new("")).unwrap();
    app.save();
    wait(&mut app);
    assert_eq!(app.take_error().as_deref(), Some(NEWER));
    assert!(app.has_dirty_keysounds(), "the new track is still open");
    let own = desk.own();
    assert_eq!(act(&mut app, "save_dawsuks", &own).unwrap_err(), NEWER, "also when asked to write over it");
    assert_eq!(act(&mut app, "save_dawsuks_copy", &own).unwrap_err(), NEWER);
    act(&mut app, "load_dawsuks", &desk.elsewhere()).unwrap();
    assert!(!app.status().contains("could not be read"), "{}", app.status());
    app.save();
    wait(&mut app);
    assert_eq!(app.take_error().as_deref(), Some(NEWER));
    assert_eq!(std::fs::read(&own).unwrap(), FUTURE);

    act(&mut app, "save_dawsuks_copy", &desk.scratch.path("copy.dawsuks")).unwrap();
    let copy = std::fs::read_to_string(desk.scratch.path("copy.dawsuks")).unwrap();
    assert_eq!(KeysoundProject::from_json(&copy).unwrap().document.tracks[0].name, "Elsewhere", "a copy elsewhere keeps the work");
}

/// Another window, of a newer dawsu!, saved these keysounds after they were opened here.
#[test]
fn keysounds_that_a_newer_dawsu_saved_meanwhile_stay() {
    let own = KeysoundProject::new("", "Keysounds").to_json().unwrap();
    let desk = Desk::new("keysounds-newer-meanwhile", own.as_bytes());
    let mut app = desk.open();
    act(&mut app, "add_track", Path::new("")).unwrap();
    std::fs::write(desk.own(), FUTURE).unwrap();
    app.save();
    wait(&mut app);
    assert_eq!(app.take_error().as_deref(), Some(NEWER));
    assert!(app.has_dirty_keysounds());
    assert_eq!(std::fs::read(desk.own()).unwrap(), FUTURE);
}

#[test]
fn a_restored_recovery_copy_does_not_write_over_newer_keysounds() {
    let own = KeysoundProject::new("", "Keysounds").to_json().unwrap();
    let desk = Desk::new("keysounds-newer-recovery", own.as_bytes());
    let mut app = desk.open();
    act(&mut app, "add_track", Path::new("")).unwrap();
    app.autosave_recovery_now();
    drop(app);
    std::fs::write(desk.own(), FUTURE).unwrap();
    let mut app = Application::headless_with_projects(desk.scratch.path("data"));
    let offer = app.recovery_offers().unwrap().remove(0);
    app.restore_recovery(&offer.id).unwrap();
    wait(&mut app);
    assert_eq!(app.keysound.keysounds.document.tracks[0].name, "Drawn");
    assert_eq!(warnings(&app, NEWER), 1, "{:?}", app.warnings());
    app.save();
    wait(&mut app);
    assert_eq!(app.take_error().as_deref(), Some(NEWER));
    assert_eq!(std::fs::read(desk.own()).unwrap(), FUTURE);
    assert_eq!(app.recovery_offers().unwrap().len(), 1, "the copy stays until the work is saved");
}

#[test]
fn a_picked_file_that_is_newer_or_unreadable_is_not_replaced() {
    let own = KeysoundProject::new("", "Keysounds").to_json().unwrap();
    let desk = Desk::new("keysounds-newer-picked", own.as_bytes());
    let mut app = desk.open();
    act(&mut app, "add_track", Path::new("")).unwrap();
    let picked = desk.scratch.path("theirs.dawsuks");
    for (bytes, start) in [(FUTURE, "theirs.dawsuks was saved by a newer dawsu!."), (b"{ damaged", UNREADABLE_TARGET), (b"\xff\xfe", UNREADABLE_TARGET)] {
        std::fs::write(&picked, bytes).unwrap();
        for kind in ["save_dawsuks_copy", "save_dawsuks"] {
            let error = act(&mut app, kind, &picked).unwrap_err();
            assert!(error.contains(start), "{kind}: {error}");
            assert_eq!(std::fs::read(&picked).unwrap(), bytes, "{kind}");
        }
    }
    std::fs::write(&picked, FUTURE).unwrap();
    let error = act(&mut app, "load_dawsuks", &picked).unwrap_err();
    assert_eq!(error, "theirs.dawsuks was saved by a newer dawsu!. Update dawsu! to open it.");
    assert_eq!(app.keysound.keysounds.document.tracks[0].name, "Drawn", "the open tracks stay");
    // Some file windows make the empty file first.
    std::fs::write(&picked, b"").unwrap();
    act(&mut app, "save_dawsuks_copy", &picked).unwrap();
}

#[test]
fn damaged_keysounds_are_named_when_the_difficulty_opens() {
    let desk = Desk::new("keysounds-damaged-named", b"{ damaged");
    let app = desk.open();
    assert_eq!(warnings(&app, replace::DAMAGED), 1, "{:?}", app.warnings());
    assert_eq!(std::fs::read(desk.own()).unwrap(), b"{ damaged", "opening changes nothing");
}

#[test]
fn performance_survives_copy_undo_recovery_and_cold_reopen() {
    let own = KeysoundProject::new("", "Keysounds").to_json().unwrap();
    let desk = Desk::new("performance-reopen", own.as_bytes());
    let mut app = desk.open();
    let mut project = KeysoundProject::new("", "Keysounds");
    let track_id = project.document.add_track("Strings", 0, false);
    project.document.styles.push(dawsu_keysounding::performance::StyleSpan { track_id, start_ms: 100., end_ms: 500. });
    let file = desk.scratch.path("strings.dawsuks");
    std::fs::write(&file, project.to_json().unwrap()).unwrap();
    act(&mut app, "load_dawsuks", &file).unwrap();
    let copy = desk.scratch.path("copy.dawsuks");
    act(&mut app, "save_dawsuks_copy", &copy).unwrap();
    let copied = KeysoundProject::from_json(&std::fs::read_to_string(copy).unwrap()).unwrap();
    assert_eq!(copied.version, 2);
    assert_eq!(copied.document, project.document);
    assert_eq!(std::fs::read_to_string(desk.own()).unwrap(), own);
    act(&mut app, "undo", &file).unwrap();
    assert_eq!(app.keysound.keysounds.to_json().unwrap(), own);
    act(&mut app, "redo", &file).unwrap();
    app.autosave_recovery_now();
    drop(app);
    let mut app = Application::headless_with_projects(desk.scratch.path("data"));
    let offer = app.recovery_offers().unwrap().remove(0);
    app.restore_recovery(&offer.id).unwrap();
    wait(&mut app);
    assert_eq!(app.keysound.keysounds.document, project.document);
    app.save();
    wait(&mut app);
    assert!(app.error().is_none(), "{:?}", app.error());
    drop(app);
    let reopened = desk.open();
    assert_eq!(reopened.keysound.keysounds.version, 2);
    assert_eq!(reopened.keysound.keysounds.document, project.document);
}

#[test]
fn read_only_target_preserves_the_previous_standalone_file_and_the_unsaved_edit() {
    let own = KeysoundProject::new("", "Keysounds").to_json().unwrap();
    let desk = Desk::new("performance-backup-fails", own.as_bytes());
    let mut app = desk.open();
    act(&mut app, "add_track", Path::new("")).unwrap();
    let original = std::fs::metadata(desk.own()).unwrap().permissions();
    let mut locked = original.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(desk.own(), locked).unwrap();
    let result = act(&mut app, "save_dawsuks", &desk.own());
    std::fs::set_permissions(desk.own(), original).unwrap();
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(desk.own()).unwrap(), own);
    assert!(app.has_dirty_keysounds());
}

#[test]
fn a_newer_recovery_payload_stays_available_and_leaves_the_open_document_alone() {
    let own = KeysoundProject::new("", "Keysounds").to_json().unwrap();
    let desk = Desk::new("performance-future-recovery", own.as_bytes());
    let mut app = desk.open();
    act(&mut app, "add_track", Path::new("")).unwrap();
    let before = app.keysound.keysounds.clone();
    let saved = serde_json::from_value(json!({"project": std::str::from_utf8(FUTURE).unwrap(), "saved": null})).unwrap();
    assert!(!restore_unsaved_keysounds(&mut app, &saved));
    assert!(app.warnings().iter().any(|message| message.contains("recovery copy") && message.contains("newer dawsu!")));
    assert_eq!(app.keysound.keysounds, before);
}
