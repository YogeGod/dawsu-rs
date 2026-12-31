//! Unsaved keysounds in the recovery copy.

use super::*;
use serde_json::{Value, json};

const FIXTURE: &[u8] = include_bytes!("../../project-fixture.osu");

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
    bounce_keysounds(&mut app, json!({ "kind": "export_keysounds_to_hitsounds", "format": "wav16" })).unwrap();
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
    let mut other = desk.window();
    open_beside_copy(&mut other, desk.map.clone());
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

/// [Normal] with a saved keysound at 5000 ms, and [Hard] with one at 1000 ms, which is open. Also
/// the files of [Hard], [Insane] (not there yet) and [Normal].
fn open_hard_beside_normal(desk: &mut Desk) -> (Application, [PathBuf; 3]) {
    let files = ["Hard", "Insane", "Normal"].map(|name| desk.map.with_file_name(format!("song [{name}].osu")));
    let [hard, _, normal] = &files;
    std::fs::remove_file(&desk.map).unwrap();
    std::fs::write(hard, long_map("Hard", 250)).unwrap();
    std::fs::write(normal, long_map("Normal", 370)).unwrap();
    desk.map = normal.clone();
    let mut app = desk.open();
    note(&mut app, 5000.0);
    save(&mut app);
    drop(app);
    desk.map = hard.clone();
    let mut app = desk.open();
    note(&mut app, 1000.0);
    save(&mut app);
    (app, files)
}

/// osu! makes [Insane] out of [Hard] and [Hard] out of [Normal].
fn rename_in_osu([hard, insane, normal]: &[PathBuf; 3]) {
    std::fs::remove_file(normal).unwrap();
    std::fs::write(insane, long_map("Insane", 250)).unwrap();
    std::fs::write(hard, long_map("Hard", 370)).unwrap();
}

/// The saved keysounds go along, and the unsaved ones of the old [Hard] never land in the new one.
#[test]
fn a_copy_with_only_keysounds_stays_out_of_another_difficulty_with_its_name() {
    for opened_first in [false, true] {
        let mut desk = Desk::new("keysound-crash-name-taken");
        // Nothing but keysounds was ever saved, and neither window closed well.
        let (mut app, files) = open_hard_beside_normal(&mut desk);
        note(&mut app, 2000.0);
        app.autosave_recovery_now();
        drop(app);
        rename_in_osu(&files);
        let [hard, insane, _] = files;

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
    let (mut app, files) = open_hard_beside_normal(&mut desk);
    rename_in_osu(&files);
    app.start_reload_from_disk("Reloaded changes from disk", false);
    note(&mut app, 2000.0);
    wait(&mut app);
    assert_eq!(notes(&app), [1000.0, 2000.0]);
    assert!(app.has_dirty_keysounds() && app.external_osu_changed(), "{}", app.status());
}

/// Opens the map in a new window, which has to ask about its unsaved work first.
fn asked(desk: &Desk) -> Application {
    let app = desk.open();
    assert!(app.project_question().is_some() && app.document().is_none(), "{}", app.status());
    app
}

fn answer(app: &mut Application, go_on: bool) {
    app.answer_project_question(Some(go_on));
    wait(app);
    assert!(app.error().is_none(), "{:?}", app.error());
}

/// The window is gone, and only its recovery copy knows its last edits.
fn crash(mut app: Application) {
    app.autosave_recovery_now();
    drop(app);
}

#[test]
fn opening_a_map_after_a_crash_asks_and_continue_brings_the_notes_back() {
    let desk = Desk::new("keysound-ask-continue");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    let mut app = asked(&desk);
    assert!(!app.status().contains("project"), "{}", app.status());
    answer(&mut app, true);
    assert_eq!(notes(&app), [1000.0]);
    assert!(app.has_dirty_keysounds());
    save(&mut app);
    assert!(desk.copies().is_empty());
    drop(app);
    assert_eq!(notes(&desk.open()), [1000.0]);
}

#[test]
fn dropped_work_goes_to_the_archive_and_is_not_asked_about_again() {
    let desk = Desk::new("keysound-ask-drop");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    let mut app = asked(&desk);
    answer(&mut app, false);
    assert!(app.document().is_some() && notes(&app).is_empty() && !app.is_dirty());
    assert!(desk.copies().is_empty());
    assert_eq!(std::fs::read_dir(desk.scratch.path("data/recovery/archive")).unwrap().count(), 1);
    drop(app);
    let app = desk.open();
    assert!(app.project_question().is_none() && app.document().is_some());
}

#[test]
fn cancel_opens_nothing_and_keeps_the_copy() {
    let desk = Desk::new("keysound-ask-cancel");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    let mut app = asked(&desk);
    app.answer_project_question(None);
    assert!(app.document().is_none() && app.project_question().is_none() && !app.is_busy());
    assert_eq!(desk.copies().len(), 1);
    drop(app);
    drop(asked(&desk));
}

#[test]
fn unsaved_hits_ask_too() {
    let desk = Desk::new("hits-ask");
    let mut app = desk.open();
    hit(&mut app, 63);
    crash(app);
    let mut app = asked(&desk);
    answer(&mut app, true);
    assert_eq!(volume(&app), 63);
    assert!(app.has_dirty_beatmap());
}

/// The first of several maps that open together asks like one that opens alone.
#[test]
fn the_first_of_several_maps_asks_too() {
    let desk = Desk::new("keysound-ask-batch");
    let other = desk.map.with_file_name("other.osu");
    std::fs::write(&other, FIXTURE).unwrap();
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    let mut app = desk.window();
    app.request_open_many(vec![desk.map.clone(), other]);
    wait(&mut app);
    assert!(app.project_question().is_some() && app.document().is_none());
}

#[test]
fn after_the_newest_copy_the_older_one_is_asked_about() {
    let desk = Desk::new("keysound-ask-older");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    let first = desk.copies().remove(0);
    let aside = desk.scratch.path("aside.json");
    std::fs::rename(&first, &aside).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let mut app = desk.open();
    note(&mut app, 2000.0);
    crash(app);
    std::fs::rename(&aside, &first).unwrap();

    let mut app = asked(&desk);
    answer(&mut app, false);
    assert_eq!(desk.copies(), std::slice::from_ref(&first), "the newest one went first");
    assert!(app.project_question().is_some() && app.document().is_none());
    answer(&mut app, true);
    assert_eq!(notes(&app), [1000.0]);
}

/// The second copy goes on from the first. That one stays as the way back, but only until the work is
/// saved or thrown away: asked about later, it would bring older notes over the saved ones.
#[test]
fn after_two_crashes_the_end_of_the_work_puts_both_copies_away() {
    for saves in [true, false] {
        let desk = Desk::new("keysound-ask-two-crashes");
        let mut app = desk.open();
        note(&mut app, 1000.0);
        crash(app);
        let mut app = asked(&desk);
        answer(&mut app, true);
        note(&mut app, 2000.0);
        crash(app);
        assert_eq!(desk.copies().len(), 2);
        let mut app = asked(&desk);
        answer(&mut app, true);
        assert_eq!(notes(&app), [1000.0, 2000.0]);
        if saves {
            save(&mut app);
        } else {
            app.request_open(desk.map.clone());
            app.discard_and_open();
            wait(&mut app);
        }
        assert!(app.project_question().is_none() && desk.copies().is_empty(), "saves: {saves}, {:?}", desk.copies());
        drop(app);
        let app = desk.open();
        assert!(app.project_question().is_none());
        assert_eq!(notes(&app), if saves { vec![1000.0, 2000.0] } else { Vec::new() });
    }
}

/// The start screen still has it, and says there why it cannot come back.
#[test]
fn a_copy_that_no_longer_fits_is_not_asked_about() {
    let desk = Desk::new("hits-ask-changed");
    let mut app = desk.open();
    hit(&mut app, 63);
    crash(app);
    desk.add_circle_in_osu();
    let app = desk.open();
    assert!(app.project_question().is_none() && app.document().is_some());
    assert_eq!(desk.copies().len(), 1);
}

#[test]
fn a_copy_of_another_difficulty_is_not_asked_about() {
    let mut desk = Desk::new("keysound-ask-other");
    let other = desk.map.with_file_name("other.osu");
    std::fs::write(&other, FIXTURE).unwrap();
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    desk.map = other;
    let app = desk.open();
    assert!(app.project_question().is_none() && app.document().is_some());
    assert_eq!(desk.copies().len(), 1);
}

#[test]
fn reload_and_revert_never_ask_about_the_own_copy() {
    for restored in [false, true] {
        let desk = Desk::new("keysound-ask-own");
        let mut app = desk.open();
        note(&mut app, 1000.0);
        app.autosave_recovery_now();
        if restored {
            app = desk.crash_and_restore(app);
        }
        app.reload_from_disk();
        wait(&mut app);
        assert!(app.project_question().is_none() && app.error().is_none(), "restored: {restored}");
        note(&mut app, 2000.0);
        app.autosave_recovery_now();
        app.revert_document();
        wait(&mut app);
        assert!(app.project_question().is_none() && app.document().is_some(), "restored: {restored}");
    }
}

#[test]
fn opening_the_open_map_again_never_asks_about_the_own_copy() {
    let desk = Desk::new("keysound-ask-reopen");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    app.autosave_recovery_now();
    app.request_open(desk.map.clone());
    assert!(app.has_pending_open());
    app.discard_and_open();
    wait(&mut app);
    assert!(app.project_question().is_none() && notes(&app).is_empty(), "{:?}", app.error());
}

/// The copy is that of the other window, which still has the notes.
#[test]
fn a_map_open_in_another_window_does_not_ask() {
    let desk = Desk::new("keysound-ask-elsewhere");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    let mapset = desk.map.parent().unwrap().canonicalize().unwrap();
    let marks = desk.scratch.path("data/sessions").join(crate::pending::mapset_key(&mapset));
    std::fs::create_dir_all(&marks).unwrap();
    let mark = std::fs::File::create(marks.join("other-0.lock")).unwrap();
    mark.try_lock().unwrap();
    let app = desk.open();
    assert!(app.project_question().is_none() && app.document().is_some());
    drop(app);
    drop(mark);
    drop(asked(&desk));
}

#[test]
fn restored_work_thrown_away_on_purpose_does_not_come_back() {
    // Discard when opening another map.
    let desk = Desk::new("keysound-ask-discard-restored");
    let other = desk.map.with_file_name("other.osu");
    std::fs::write(&other, FIXTURE).unwrap();
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    let mut app = asked(&desk);
    answer(&mut app, true);
    app.request_open(other.clone());
    assert!(app.has_pending_open());
    app.discard_and_open();
    wait(&mut app);
    assert!(app.document().unwrap().path.ends_with("other.osu"));
    drop(app);
    let app = desk.open();
    assert!(app.project_question().is_none() && app.document().is_some() && notes(&app).is_empty(), "discarded copy must not come back");
    drop(app);

    // Cancelling the next map's question keeps the open map's restored copy safe.
    let desk = Desk::new("keysound-ask-discard-cancel-keeps");
    let other = desk.map.with_file_name("other.osu");
    std::fs::write(&other, FIXTURE).unwrap();
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    let mut other_app = desk.window();
    open(&mut other_app, other.clone());
    note(&mut other_app, 2000.0);
    crash(other_app);
    let mut app = asked(&desk);
    answer(&mut app, true);
    app.request_open(other.clone());
    app.discard_and_open();
    wait(&mut app);
    assert!(app.project_question().is_some(), "other asks about its own copy");
    app.answer_project_question(None);
    assert_eq!(notes(&app), [1000.0]);
    assert_eq!(desk.copies().len(), 2, "cancelling other must not drop the open map's copy");
    drop(app);
    drop(asked(&desk));

    // Quit without saving (drop_project_work + close_document).
    let desk = Desk::new("keysound-ask-quit-restored");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    let mut app = asked(&desk);
    answer(&mut app, true);
    app.drop_project_work();
    app.close_document();
    drop(app);
    let app = desk.open();
    assert!(app.project_question().is_none() && app.document().is_some(), "quit without saving must not ask again");
    drop(app);

    // Revert to saved difficulty.
    let desk = Desk::new("keysound-ask-revert-restored");
    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);
    let mut app = asked(&desk);
    answer(&mut app, true);
    app.revert_document();
    wait(&mut app);
    drop(app);
    let app = desk.open();
    assert!(app.project_question().is_none() && app.document().is_some(), "reverted copy must not ask again");
    drop(app);

    // Reload from disk discarding restored hits.
    let desk = Desk::new("hits-ask-reload-restored");
    let mut app = desk.open();
    hit(&mut app, 63);
    crash(app);
    let mut app = asked(&desk);
    answer(&mut app, true);
    app.reload_from_disk();
    wait(&mut app);
    drop(app);
    let app = desk.open();
    assert!(app.project_question().is_none() && app.document().is_some(), "reloaded copy must not ask again");
    drop(app);

    // Undo back to clean, then close cleanly.
    let desk = Desk::new("hits-ask-undo-restored");
    let mut app = desk.open();
    hit(&mut app, 63);
    crash(app);
    let mut app = asked(&desk);
    answer(&mut app, true);
    app.command("undo");
    assert!(!app.is_dirty());
    app.close_document();
    drop(app);
    let app = desk.open();
    assert!(app.project_question().is_none() && app.document().is_some(), "undone copy must not ask again");
}

#[test]
fn asking_about_unsaved_work_does_not_move_records_or_drop_recent_updates() {
    let desk = Desk::new("keysound-ask-before-moved");
    let other = desk.map.with_file_name("other.osu");
    let other_text = format!("{}256,192,3500,1,0,0:0:0:0:\r\n", String::from_utf8_lossy(FIXTURE).replace("Version: Hard", "Version: Other"));
    std::fs::write(&other, &other_text).unwrap();
    let mut app = desk.window();
    open(&mut app, other.clone());
    let other_canon = app.document().unwrap().path.clone();
    let projects = app.doc_session.project_root.clone().unwrap();
    app.save_session().unwrap();
    app.close_document();
    drop(app);

    let mut app = desk.open();
    note(&mut app, 1000.0);
    crash(app);

    let renamed = desk.map.with_file_name("renamed.osu");
    std::fs::rename(&other, &renamed).unwrap();
    let old_session = crate::project::Project::files(&projects, &other_canon).remove(0);
    assert!(old_session.is_file());

    let mut app = desk.window();
    app.shell.preferences.recent = vec![other_canon.clone()];
    open(&mut app, desk.map.clone());
    assert!(app.project_question().is_some() && app.document().is_none());
    assert!(old_session.is_file(), "asking must not move another difficulty's session on disk");
    app.answer_project_question(None);
    assert!(old_session.is_file(), "cancel must leave records untouched");

    open(&mut app, desk.map.clone());
    assert!(app.project_question().is_some());
    answer(&mut app, false);
    assert!(app.document().is_some());
    let renamed_canon = renamed.canonicalize().unwrap();
    assert!(
        app.preferences().recent.iter().any(|p| crate::project_file::moved::is_same_path(p, &renamed_canon)),
        "Recent must follow the renamed sibling after Drop it: {:?}",
        app.preferences().recent
    );
}

#[test]
fn reopening_the_open_map_through_another_spelling_never_asks_about_an_inflight_autosave() {
    let desk = Desk::new("keysound-ask-linked-inflight");
    let linked = desk.scratch.path("linked-mapset");
    #[cfg(windows)]
    {
        let plain = |path: &Path| path.to_string_lossy().replace('/', "\\");
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J", &plain(&linked), &plain(desk.map.parent().unwrap())]).output().unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(desk.map.parent().unwrap(), &linked).unwrap();

    let mut app = desk.open();
    note(&mut app, 1000.0);
    app.poll();
    assert!(app.recovery.autosave_job.is_some());
    let deadline = Instant::now() + Duration::from_secs(10);
    while desk.copies().is_empty() {
        assert!(Instant::now() < deadline, "timed out waiting for in-flight autosave file");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.recovery.autosave_job.is_some() && app.recovery.autosave_id.is_none());

    app.request_open(linked.join("copy.osu"));
    assert!(app.has_pending_open());
    app.discard_and_open();
    wait(&mut app);
    assert!(app.project_question().is_none() && app.document().is_some() && notes(&app).is_empty(), "{:?}", app.error());
}

#[test]
fn live_sync_auto_switch_waits_while_an_unsaved_work_question_is_open() {
    let desk = Desk::new("keysound-ask-live-sync");
    let b = desk.map.with_file_name("b.osu");
    let c = desk.map.with_file_name("c.osu");
    std::fs::write(&b, FIXTURE).unwrap();
    std::fs::write(&c, FIXTURE).unwrap();
    let mut dirty = desk.window();
    open(&mut dirty, b.clone());
    note(&mut dirty, 1000.0);
    crash(dirty);

    let mut app = desk.open();
    let open_path = app.document().unwrap().path.clone();
    app.set_live_sync_auto_switch_diff(true);
    app.plugins.live_sync.status = crate::LiveSyncStatus::MapMismatch { active_osu_path: b.clone(), display_name: "B".into() };
    app.maybe_auto_switch_live_sync_diff();
    wait(&mut app);
    assert_eq!(app.project_question().map(|q| q.file.clone()), Some(b.clone()));

    app.plugins.live_sync.status = crate::LiveSyncStatus::MapMismatch { active_osu_path: c, display_name: "C".into() };
    app.maybe_auto_switch_live_sync_diff();
    assert!(!app.is_busy(), "Live Sync must not open another map while the question is open");
    assert_eq!(app.document().unwrap().path, open_path);
    assert_eq!(app.project_question().map(|q| q.file.clone()), Some(b));
}

#[test]
fn a_copy_whose_replacement_sample_changed_on_disk_is_not_asked_about() {
    let desk = Desk::new("keysound-ask-changed-overwrite");
    let sample = desk.map.with_file_name("soft-hitclap2.wav");
    std::fs::write(&sample, wave(1000)).unwrap();
    let mut app = desk.open();
    app.doc_session.document.as_mut().unwrap().pending.replace_in_place("soft-hitclap2.wav", &wave(2000)).unwrap();
    crash(app);
    std::fs::write(&sample, wave(3000)).unwrap();

    let app = desk.open();
    assert!(app.project_question().is_none() && app.document().is_some(), "unrestorable overwrite copy must not ask");
    assert_eq!(desk.copies().len(), 1, "start screen still keeps the card");
}

/// A plug-in that finishes loading, or drums that finish rendering, can change the open map while
/// the box waits. That is asked about first, and then the box comes again.
#[test]
fn work_that_lands_while_the_box_waits_is_asked_about_first() {
    for go_on in [true, false] {
        let desk = Desk::new("keysound-ask-late-edit");
        let other = desk.map.with_file_name("other.osu");
        std::fs::write(&other, FIXTURE).unwrap();
        let mut app = desk.window();
        open(&mut app, other.clone());
        hit(&mut app, 41);
        crash(app);

        let mut app = desk.open();
        app.request_open(other.clone());
        wait(&mut app);
        assert!(app.project_question().is_some() && !app.is_dirty());
        note(&mut app, 7000.0);
        app.answer_project_question(Some(go_on));
        wait(&mut app);
        assert!(app.has_pending_open() && app.project_question().is_none(), "go on: {go_on}");
        assert_eq!(notes(&app), [7000.0]);
        assert_eq!(desk.copies().len(), 1, "the copy of the other map waits for its own answer");

        save(&mut app);
        assert!(app.project_question().is_some(), "saved, and the other map asks again");
        answer(&mut app, go_on);
        assert_eq!(volume(&app), if go_on { 41 } else { 100 });
        drop(app);
        assert_eq!(notes(&desk.open()), [7000.0]);
    }
}

/// osu! saves the open map while the box of the next one waits. The watch on the file tells that only
/// once, so it waits for the answer.
#[test]
fn a_save_in_osu_is_loaded_once_the_box_is_answered() {
    let desk = Desk::new("keysound-ask-osu-save");
    let other = desk.map.with_file_name("other.osu");
    std::fs::write(&other, FIXTURE).unwrap();
    let mut app = desk.window();
    open(&mut app, other.clone());
    hit(&mut app, 41);
    crash(app);

    let mut app = desk.open();
    app.request_open(other);
    wait(&mut app);
    app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
    desk.add_circle_in_osu();
    let is_as_on_disk = |app: &Application| app.document().unwrap().file.original_bytes() == std::fs::read(&desk.map).unwrap();
    for _ in 0..10 {
        app.poll();
        assert!(app.project_question().is_some() && !app.is_busy(), "nothing loads behind the box");
    }
    assert!(!is_as_on_disk(&app));

    app.answer_project_question(None);
    until(&mut app, "the reload", |app| !app.is_busy() && is_as_on_disk(app));
}

/// Discard is for the open that was asked for. When that one does not happen, closing without an
/// answer keeps the restored work, as it did before.
#[test]
fn an_open_that_does_not_happen_after_discard_keeps_the_restored_copy() {
    for fails in [true, false] {
        let desk = Desk::new("keysound-ask-discard-no-open");
        let other = desk.map.with_file_name("other.osu");
        if !fails {
            std::fs::write(&other, FIXTURE).unwrap();
            let mut app = desk.window();
            open(&mut app, other.clone());
            hit(&mut app, 41);
            crash(app);
        }
        let mut app = desk.open();
        note(&mut app, 1000.0);
        crash(app);
        let mut app = asked(&desk);
        answer(&mut app, true);
        let copies = desk.copies();

        app.request_open(other);
        app.discard_and_open();
        wait(&mut app);
        assert_eq!((app.error().is_some(), app.project_question().is_some()), (fails, !fails));
        app.answer_project_question(None);
        assert_eq!(notes(&app), [1000.0]);
        app.close_document();
        assert_eq!(desk.copies(), copies, "fails: {fails}");
    }
}

/// Reload from disk drops the hits and keeps the unsaved keysounds. Its timed copy is gone then, so
/// the restored one is all that a crash leaves.
#[test]
fn a_reload_that_keeps_restored_keysounds_keeps_their_copy() {
    let desk = Desk::new("keysound-ask-reload-keeps");
    let mut app = desk.open();
    hit(&mut app, 63);
    note(&mut app, 1000.0);
    crash(app);
    let mut app = asked(&desk);
    answer(&mut app, true);
    app.reload_from_disk();
    wait(&mut app);
    assert_eq!((volume(&app), notes(&app)), (100, vec![1000.0]));
    drop(app);

    let mut app = asked(&desk);
    answer(&mut app, true);
    assert_eq!(notes(&app), [1000.0]);
    save(&mut app);
    assert!(desk.copies().is_empty());
}

/// Restored work that went along to a new project is not asked about at the map again.
#[test]
fn restored_work_goes_along_to_a_new_project() {
    let desk = Desk::new("keysound-ask-save-as");
    let mut app = desk.open();
    hit(&mut app, 63);
    note(&mut app, 1000.0);
    crash(app);
    let mut app = asked(&desk);
    answer(&mut app, true);

    let taken = desk.scratch.path("Taken.dawsuhs");
    std::fs::create_dir_all(&taken).unwrap();
    app.save_project_as(taken);
    wait(&mut app);
    assert!(app.error().is_some() && app.project_file().is_none());
    assert_eq!(desk.copies().len(), 1, "nothing was saved, so the copy stays");

    app.set_error(None);
    let project = desk.scratch.path("Song.dawsuhs");
    app.save_project_as(project.clone());
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.is_saving_project() || app.is_busy() {
        assert!(Instant::now() < deadline, "{}", app.status());
        app.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(app.error().is_none(), "{:?}", app.error());
    drop(app);
    let app = desk.open();
    assert!(app.project_question().is_none() && notes(&app).is_empty());
    drop(app);
    let mut app = desk.window();
    open(&mut app, project);
    assert_eq!((volume(&app), notes(&app)), (63, vec![1000.0]));
}
