//! Unsaved keysounds in the recovery copy.

use super::*;
use serde_json::{Value, json};

const FIXTURE: &[u8] = include_bytes!("../../tests/project-fixture.osu");

struct Desk {
    scratch: Scratch,
    map: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let map = folder.join("copy.osu");
        std::fs::write(&map, FIXTURE).unwrap();
        Self { scratch, map }
    }

    fn window(&self) -> Application {
        Application::headless_with_projects(self.scratch.path("data"))
    }

    fn open(&self) -> Application {
        let mut app = self.window();
        open(&mut app, self.map.clone());
        app
    }

    /// The recovery copies that the start screen offers.
    fn copies(&self) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(self.scratch.path("data/recovery")) else { return Vec::new() };
        entries.map(|entry| entry.unwrap().path()).filter(|path| path.is_file()).collect()
    }

    /// The only recovery copy.
    fn copy(&self) -> Value {
        let copies = self.copies();
        assert_eq!(copies.len(), 1, "{copies:?}");
        serde_json::from_slice(&std::fs::read(&copies[0]).unwrap()).unwrap()
    }
}

fn act(app: &mut Application, payload: Value) {
    app.keysounds_action(&payload).unwrap();
}

/// Draws a keysound note, on a new track when there is none.
fn note(app: &mut Application, start_ms: f64) {
    if app.keysound.keysounds.document.tracks.is_empty() {
        act(app, json!({ "kind": "add_track", "name": "Lead" }));
    }
    act(app, json!({ "kind": "add_note", "trackId": 1, "startMs": start_ms, "endMs": start_ms + 200.0, "pitch": 60, "velocity": 100 }));
}

fn hit(app: &mut Application, volume: i32) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), volume));
}

fn save_keysounds(app: &mut Application) {
    crate::keysound_session::save_dawsuks_to(app, None, false).unwrap();
}

#[test]
fn one_changed_note_alone_makes_a_copy() {
    let desk = Desk::new("keysound-copy-alone");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    save_keysounds(&mut app);
    app.autosave_recovery_now();
    assert!(desk.copies().is_empty(), "nothing is unsaved");

    note(&mut app, 2000.0);
    app.autosave_recovery_now();
    app.autosave_recovery_now();
    let text = desk.copy()["checkpoint"]["keysounds"]["project"].as_str().unwrap().to_owned();
    assert_eq!(dawsu_keysounding::KeysoundProject::from_json(&text).unwrap(), app.keysound.keysounds);
    note(&mut app, 3000.0);
    app.autosave_recovery_now();
    assert!(desk.copy()["checkpoint"]["keysounds"]["project"].as_str().unwrap().contains("3000.0"), "a newer copy takes the place of the old one");

    act(&mut app, json!({ "kind": "undo" }));
    act(&mut app, json!({ "kind": "undo" }));
    app.poll();
    assert!(desk.copies().is_empty(), "Undo went back to the saved keysounds");
    note(&mut app, 2000.0);
    app.autosave_recovery_now();
    assert_eq!(desk.copies().len(), 1);
    save_keysounds(&mut app);
    app.poll();
    assert!(desk.copies().is_empty());
}

#[test]
fn saved_keysounds_leave_the_next_copy() {
    let desk = Desk::new("keysound-copy-saved");
    let mut app = desk.open();
    hit(&mut app, 63);
    note(&mut app, 1000.0);
    app.autosave_recovery_now();
    assert!(desk.copy()["checkpoint"]["keysounds"].is_object());
    save_keysounds(&mut app);
    app.autosave_recovery_now();
    assert!(desk.copy()["checkpoint"].get("keysounds").is_none(), "only the hits are unsaved now");
}

/// An older dawsu! reads past the keysounds, as this one does with a part that it does not know.
#[test]
fn a_reader_that_does_not_know_the_keysounds_still_gets_the_hits() {
    let desk = Desk::new("keysound-copy-older");
    let mut app = desk.open();
    hit(&mut app, 63);
    note(&mut app, 1000.0);
    app.autosave_recovery_now();
    drop(app);
    let mut copy = desk.copy();
    let data = copy["checkpoint"].as_object_mut().unwrap();
    let keysounds = data.remove("keysounds").unwrap();
    data.insert("unknown_part".into(), keysounds);
    std::fs::write(&desk.copies()[0], serde_json::to_vec(&copy).unwrap()).unwrap();
    let mut app = desk.window();
    let offer = app.recovery_offers().unwrap().remove(0);
    app.restore_recovery(&offer.id).unwrap();
    wait(&mut app);
    assert!(app.error().is_none(), "{:?}", app.error());
    assert_eq!(app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).volume(), 63);
    assert!(app.has_dirty_beatmap() && app.keysound.keysounds.document.tracks.is_empty());
}
