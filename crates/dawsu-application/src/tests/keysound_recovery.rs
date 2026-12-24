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

    fn restore(&self) -> Application {
        let mut app = self.window();
        let offer = app.recovery_offers().unwrap().remove(0);
        app.restore_recovery(&offer.id).unwrap();
        wait(&mut app);
        app
    }

    /// The window is gone, and the next one restores its recovery copy.
    fn crash_and_restore(&self, mut app: Application) -> Application {
        app.autosave_recovery_now();
        drop(app);
        let app = self.restore();
        assert!(app.error().is_none(), "{:?}", app.error());
        app
    }

    /// The keysound file of the difficulty in dawsu!'s own folder.
    fn own_file(&self) -> PathBuf {
        crate::keysound_session::default_dawsuks_path_for(&self.scratch.path("data"), &self.map.canonicalize().unwrap())
    }

    /// osu! saves the map with one more circle.
    fn add_circle_in_osu(&self) {
        let mut bytes = std::fs::read(&self.map).unwrap();
        bytes.extend(b"256,192,5000,1,0,0:0:0:0:\r\n");
        std::fs::write(&self.map, bytes).unwrap();
    }

    fn change_copy(&self, change: impl FnOnce(&mut Value)) {
        let mut copy = self.copy();
        change(&mut copy["checkpoint"]);
        std::fs::write(&self.copies()[0], serde_json::to_vec(&copy).unwrap()).unwrap();
    }
}

/// The start of each keysound note.
fn notes(app: &Application) -> Vec<f64> {
    app.keysound.keysounds.document.tracks.iter().flat_map(|t| &t.notes).map(|n| n.start_ms).collect()
}

fn volume(app: &Application) -> i32 {
    app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).volume()
}

fn warned(app: &Application, text: &str) -> bool {
    app.warnings().iter().any(|warning| warning == text)
}

fn save(app: &mut Application) {
    app.save();
    wait(app);
    assert!(app.error().is_none(), "{:?}", app.error());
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
    desk.change_copy(|data| {
        let data = data.as_object_mut().unwrap();
        let keysounds = data.remove("keysounds").unwrap();
        data.insert("unknown_part".into(), keysounds);
    });
    let app = desk.restore();
    assert!(app.error().is_none(), "{:?}", app.error());
    assert_eq!(volume(&app), 63);
    assert!(app.has_dirty_beatmap() && app.keysound.keysounds.document.tracks.is_empty());
}

#[test]
fn keysounds_come_back_after_a_crash_when_nothing_else_changed() {
    let desk = Desk::new("keysound-crash-alone");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    save_keysounds(&mut app);
    note(&mut app, 2000.0);
    let mut app = desk.crash_and_restore(app);
    assert_eq!(notes(&app), [1000.0, 2000.0]);
    assert!(app.has_dirty_keysounds() && !app.has_dirty_beatmap());
    assert!(app.warnings().iter().all(|warning| !warning.contains("keysounds")), "{:?}", app.warnings());
    app.poll();
    assert_eq!(desk.copies().len(), 1, "the card stays until a Save, and there is no second one");
    act(&mut app, json!({ "kind": "undo" }));
    assert_eq!(notes(&app), [1000.0], "Undo shows the saved ones");
    act(&mut app, json!({ "kind": "redo" }));
    save(&mut app);
    assert!(desk.copies().is_empty() && !app.is_dirty());
    drop(app);
    assert_eq!(notes(&desk.open()), [1000.0, 2000.0]);
}

#[test]
fn hits_and_keysounds_come_back_together() {
    let desk = Desk::new("keysound-crash-both");
    let mut app = desk.open();
    hit(&mut app, 63);
    note(&mut app, 1000.0);
    let mut app = desk.crash_and_restore(app);
    assert_eq!((volume(&app), notes(&app)), (63, vec![1000.0]));
    assert!(app.has_dirty_keysounds() && app.has_dirty_beatmap());
    save_keysounds(&mut app);
    assert_eq!(desk.copies().len(), 1, "its hits are not saved yet");
    save(&mut app);
    assert!(desk.copies().is_empty());
}

/// An export with a chord leaves sample files that the session keeps. They are no unsaved work.
#[test]
fn a_copy_with_only_keysounds_opens_after_a_save_in_osu() {
    let desk = Desk::new("keysound-crash-osu-saved");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    act(&mut app, json!({ "kind": "add_note", "trackId": 1, "startMs": 1000.0, "endMs": 1200.0, "pitch": 64, "velocity": 100 }));
    act(&mut app, json!({ "kind": "export_keysounds_to_hitsounds", "format": "wav16" }));
    save(&mut app);
    note(&mut app, 2000.0);
    app.autosave_recovery_now();
    assert!(desk.copy()["checkpoint"]["pending"].as_array().is_some_and(|files| !files.is_empty()), "the chord keeps its files");
    desk.add_circle_in_osu();
    let app = desk.crash_and_restore(app);
    assert_eq!(notes(&app), [1000.0, 1000.0, 2000.0]);
    assert!(app.has_dirty_keysounds() && !app.has_dirty_beatmap());
    assert!(app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.time().ms() == 5000.0), "with the circle from osu!");
}

#[test]
fn a_copy_with_unsaved_hits_is_still_refused_after_a_save_in_osu() {
    let desk = Desk::new("keysound-crash-refused");
    let mut app = desk.open();
    hit(&mut app, 63);
    note(&mut app, 1000.0);
    app.autosave_recovery_now();
    drop(app);
    desk.add_circle_in_osu();
    let app = desk.restore();
    assert!(app.error().is_some_and(|error| error.contains("changed on disk")), "{:?}", app.error());
    assert_eq!(desk.copies().len(), 1);
}

#[test]
fn a_copy_with_only_keysounds_of_a_moved_map_says_what_to_do() {
    let desk = Desk::new("keysound-crash-moved");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    app.autosave_recovery_now();
    drop(app);
    std::fs::rename(&desk.map, desk.map.with_file_name("moved.osu")).unwrap();
    let app = desk.restore();
    assert!(app.error().is_some_and(|error| error.contains("missing or moved") && error.contains("Discard")), "{:?}", app.error());
    assert_eq!(desk.copies().len(), 1);
}

#[test]
fn keysounds_that_were_saved_again_are_one_undo_away() {
    let desk = Desk::new("keysound-crash-saved-again");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    save_keysounds(&mut app);
    note(&mut app, 2000.0);
    app.autosave_recovery_now();
    drop(app);
    let mut other = desk.open();
    note(&mut other, 3000.0);
    save_keysounds(&mut other);
    drop(other);
    let mut app = desk.restore();
    assert_eq!(notes(&app), [1000.0, 2000.0]);
    assert!(
        warned(&app, "These keysounds were saved again after this copy was made. Press Ctrl+Z in Keysounds to see the saved ones."),
        "{:?}",
        app.warnings()
    );
    act(&mut app, json!({ "kind": "undo" }));
    assert_eq!(notes(&app), [1000.0, 3000.0]);
    assert!(!app.has_dirty_keysounds());
}

#[test]
fn a_damaged_keysound_file_does_not_block_the_restored_ones() {
    let desk = Desk::new("keysound-crash-damaged");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    save_keysounds(&mut app);
    note(&mut app, 2000.0);
    app.autosave_recovery_now();
    drop(app);
    std::fs::write(desk.own_file(), b"{ damaged").unwrap();
    let mut app = desk.restore();
    assert!(warned(&app, "The keysounds saved here before could not be read. Save replaces them and keeps the old file in the backups folder."));
    save(&mut app);
    drop(app);
    assert_eq!(notes(&desk.open()), [1000.0, 2000.0]);
}

/// Both reloads keep the restored keysounds, so their Save still puts the card away.
#[test]
fn a_reload_remembers_the_copy_that_the_keysounds_came_from() {
    for by_hand in [false, true] {
        let desk = Desk::new("keysound-crash-reload");
        let mut app = desk.open();
        note(&mut app, 1000.0);
        let mut app = desk.crash_and_restore(app);
        desk.add_circle_in_osu();
        app.start_reload_from_disk("Reloaded changes from disk", by_hand);
        wait(&mut app);
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), 2, "reloaded");
        assert_eq!(notes(&app), [1000.0]);
        save(&mut app);
        app.poll();
        assert!(desk.copies().is_empty(), "by hand: {by_hand}");
    }
}

#[test]
fn a_copy_without_keysounds_leaves_the_saved_ones_alone() {
    let desk = Desk::new("keysound-copy-without");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    save_keysounds(&mut app);
    hit(&mut app, 63);
    let app = desk.crash_and_restore(app);
    assert_eq!((volume(&app), notes(&app)), (63, vec![1000.0]));
    assert!(!app.has_dirty_keysounds());
}

#[test]
fn keysounds_that_cannot_be_read_do_not_hold_up_the_rest() {
    const UNREADABLE: &str = "The keysounds in this recovery copy could not be read. The copy is kept.";
    for with_hits in [true, false] {
        let desk = Desk::new("keysound-copy-unreadable");
        let mut app = desk.open();
        note(&mut app, 1000.0);
        save_keysounds(&mut app);
        note(&mut app, 2000.0);
        if with_hits {
            hit(&mut app, 63);
        }
        app.autosave_recovery_now();
        drop(app);
        desk.change_copy(|data| data["keysounds"]["project"] = "{ damaged".into());
        let mut app = desk.restore();
        assert!(app.error().is_none() && warned(&app, UNREADABLE), "{:?} {:?}", app.error(), app.warnings());
        assert_eq!(notes(&app), [1000.0], "the saved ones");
        assert_eq!(volume(&app) == 63, with_hits);
        if !with_hits {
            hit(&mut app, 70);
            save(&mut app);
            assert_eq!(desk.copies().len(), 1, "a Save does not put away what never came back");
        }
    }
}

/// A difficulty with 40 circles, `apart` ms from each other.
fn long_map(version: &str, apart: usize) -> String {
    let circles: String = (0..40).map(|n| format!("{},100,{},1,0,0:0:0:0:\n", 10 + (n * apart) % 400, 1000 + n * apart)).collect();
    format!(
        "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:{version}\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n{circles}"
    )
}

/// osu! makes [Insane] out of [Hard] and [Hard] out of [Normal]. The saved keysounds go along, and
/// the unsaved ones of the old [Hard] never land in the new one.
#[test]
fn a_copy_with_only_keysounds_stays_out_of_another_difficulty_with_its_name() {
    for opened_first in [false, true] {
        let mut desk = Desk::new("keysound-crash-name-taken");
        let [hard, insane, normal] = ["Hard", "Insane", "Normal"].map(|name| desk.map.with_file_name(format!("song [{name}].osu")));
        std::fs::remove_file(&desk.map).unwrap();
        std::fs::write(&hard, long_map("Hard", 250)).unwrap();
        std::fs::write(&normal, long_map("Normal", 370)).unwrap();
        // Nothing but keysounds was ever saved, and neither window closed well.
        desk.map = normal.clone();
        let mut app = desk.open();
        note(&mut app, 5000.0);
        save(&mut app);
        drop(app);
        desk.map = hard.clone();
        let mut app = desk.open();
        note(&mut app, 1000.0);
        save(&mut app);
        note(&mut app, 2000.0);
        app.autosave_recovery_now();
        drop(app);
        std::fs::remove_file(&normal).unwrap();
        std::fs::write(&insane, long_map("Insane", 250)).unwrap();
        std::fs::write(&hard, long_map("Hard", 370)).unwrap();

        if opened_first {
            drop(desk.open());
        }
        let app = desk.restore();
        assert!(app.error().is_some_and(|error| error.contains("has moved")), "opened first: {opened_first}, {:?}", app.error());
        assert!(app.document().is_none());
        assert_eq!(desk.copies().len(), 1);
        drop(app);

        desk.map = insane;
        let mut app = desk.open();
        assert_eq!(notes(&app), [1000.0], "the saved ones came along");
        let file = desk.scratch.path("mine.dawsuks");
        let mut opened = dawsu_keysounding::KeysoundProject::new("", "Mine");
        opened.document.add_track("Elsewhere", 0, false);
        std::fs::write(&file, opened.to_json().unwrap()).unwrap();
        act(&mut app, json!({ "kind": "load_dawsuks", "path": file.to_string_lossy() }));
        save(&mut app);
        assert!(std::fs::read_to_string(desk.own_file()).unwrap().contains("Elsewhere"), "Save writes under the new name");
        drop(app);
        desk.map = hard;
        assert_eq!(notes(&desk.open()), [5000.0], "and the new [Hard] has those of [Normal]");
    }
}

/// dawsu! reloads by itself and finds another difficulty under this name, with keysounds of its own.
#[test]
fn a_note_drawn_during_a_reload_that_finds_another_difficulty_is_kept() {
    let mut desk = Desk::new("keysound-reload-name-taken");
    let [hard, insane, normal] = ["Hard", "Insane", "Normal"].map(|name| desk.map.with_file_name(format!("song [{name}].osu")));
    std::fs::remove_file(&desk.map).unwrap();
    std::fs::write(&hard, long_map("Hard", 250)).unwrap();
    std::fs::write(&normal, long_map("Normal", 370)).unwrap();
    desk.map = normal.clone();
    let mut app = desk.open();
    note(&mut app, 5000.0);
    save(&mut app);
    drop(app);
    desk.map = hard.clone();
    let mut app = desk.open();
    note(&mut app, 1000.0);
    save(&mut app);
    std::fs::remove_file(&normal).unwrap();
    std::fs::write(&insane, long_map("Insane", 250)).unwrap();
    std::fs::write(&hard, long_map("Hard", 370)).unwrap();
    app.start_reload_from_disk("Reloaded changes from disk", false);
    note(&mut app, 2000.0);
    wait(&mut app);
    assert_eq!(notes(&app), [1000.0, 2000.0]);
    assert!(app.has_dirty_keysounds() && app.external_osu_changed(), "{}", app.status());
}
