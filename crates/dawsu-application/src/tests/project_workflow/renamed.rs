//! osu! gives a difficulty another file name, and the lanes, layers and hits are there when it
//! opens under the new one.

use super::drum_round_trip::{fixture, voices};
use super::*;
use crate::MovedAnswer;
use std::fs;

const AWAY: &str = "300,50,9000,1,0,0:0:0:0:\n";

/// Twelve layered hits: enough circles to tell the difficulty by.
fn clicks() -> String {
    (0..12).map(|n| format!("{0},Snare,100\n{0},Ride Bow,{1}\n", 1000 + 500 * n, 30 + n)).collect()
}

fn cold(scratch: &Scratch, path: &Path) -> Application {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.to_path_buf());
    app
}

fn close(mut app: Application) {
    app.save_session().unwrap();
    app.close_document();
    wait(&mut app);
}

/// The fixture saved with its layers, and closed. The difficulty is `test [HS].osu`.
fn saved(scratch: &Scratch) -> (PathBuf, Vec<(i64, String, i32)>) {
    let (mut app, path) = fixture(scratch, &clicks(), false);
    let expected = voices(&app);
    save_through_summary(&mut app, scratch.path("data/backups"));
    close(app);
    (path, expected)
}

/// osu! saves the difficulty with one circle more under another name.
fn renamed(path: &Path, version: &str) -> PathBuf {
    let text = fs::read_to_string(path).unwrap().replace("Version:HS", &format!("Version:{version}")) + AWAY;
    let new = path.with_file_name(format!("test [{version}].osu"));
    fs::write(&new, text).unwrap();
    fs::remove_file(path).unwrap();
    new
}

fn before_the_new_circle(app: &Application) -> Vec<(i64, String, i32)> {
    voices(app).into_iter().filter(|voice| voice.0 < 9000).collect()
}

fn session(scratch: &Scratch, path: &Path) -> PathBuf {
    let folder = path.parent().unwrap().canonicalize().unwrap();
    project::Project::files(&scratch.path("data/projects"), &folder.join(path.file_name().unwrap())).swap_remove(0)
}

#[test]
fn layers_come_back_after_a_rename_that_also_changed_the_map() {
    let scratch = Scratch::new("renamed-layers");
    let (path, expected) = saved(&scratch);
    let new = renamed(&path, "Hitsounds");
    let bytes = fs::read(&new).unwrap();
    let mut app = cold(&scratch, &new);
    assert_eq!(before_the_new_circle(&app), expected, "{:?}", app.warnings());
    assert!(app.take_notices().iter().any(|note| note.body.starts_with("It was called [HS] before.")));
    assert_eq!(fs::read(&new).unwrap(), bytes);
    assert!(!session(&scratch, &path).exists() && session(&scratch, &new).exists());
}

#[test]
fn the_sounds_of_a_renamed_difficulty_stay_when_another_one_is_saved_first() {
    let scratch = Scratch::new("renamed-other-first");
    let (path, expected) = saved(&scratch);
    let sounds = |folder: &Path| {
        let mut names: Vec<_> = fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name()).filter(|name| name.to_string_lossy().ends_with(".wav")).collect();
        names.sort();
        names
    };
    let before = sounds(path.parent().unwrap());
    let new = renamed(&path, "Hitsounds");
    let mut other = cold(&scratch, &path.with_file_name("test [Hard].osu"));
    other.doc_session.document.as_mut().unwrap().composer.apply("Louder", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 44));
    save_through_summary(&mut other, scratch.path("data/backups"));
    close(other);
    assert!(before.iter().all(|name| sounds(path.parent().unwrap()).contains(name)));
    assert_eq!(before_the_new_circle(&cold(&scratch, &new)), expected);
}

#[test]
fn the_sounds_stay_when_the_rename_happens_while_another_one_is_open() {
    let scratch = Scratch::new("renamed-while-other-open");
    let (path, expected) = saved(&scratch);
    let mut other = cold(&scratch, &path.with_file_name("test [Hard].osu"));
    let new = renamed(&path, "Hitsounds");
    let folder = path.parent().unwrap().canonicalize().unwrap();
    assert_eq!(crate::project_file::moved::gone_difficulties(&scratch.path("data/projects"), &scratch.path("data"), &folder), [folder.join("test [HS].osu")]);
    // A clean-up keeps what the work under the old name still uses.
    let used = crate::sweep::project_texts(Some(&scratch.path("data/projects")), &scratch.path("data"), &folder, Some(&folder.join("test [Hard].osu")));
    assert!(used.iter().any(|text| text.contains("standard|soft-hitclap20.wav")));
    other.doc_session.document.as_mut().unwrap().composer.apply("Louder", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 44));
    save_through_summary(&mut other, scratch.path("data/backups"));
    close(other);
    assert_eq!(before_the_new_circle(&cold(&scratch, &new)), expected);
}

#[test]
fn the_open_difficulty_opens_under_its_new_name_while_the_view_moves() {
    let scratch = Scratch::new("renamed-while-open");
    let (path, expected) = saved(&scratch);
    let mut app = cold(&scratch, &path);
    let new = renamed(&path, "Hitsounds");
    app.request_open(new.clone());
    app.editor_view.zoom = 0.77;
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(before_the_new_circle(&app), expected);
    assert!(!session(&scratch, &path).exists(), "the old name does not come back");
    let recent = &app.preferences().recent;
    assert!(recent.len() == 1 && recent[0].ends_with("test [Hitsounds].osu"), "{recent:?}");
}

/// One object proves nothing, so dawsu! asks.
fn unsure(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let folder = scratch.path("mapset");
    fs::create_dir(&folder).unwrap();
    let (old, new) = (folder.join("a [Hard].osu"), folder.join("a [Insane].osu"));
    fs::write(&old, LEFT_OUT_INDEXED_MAP).unwrap();
    let mut app = cold(scratch, &old);
    app.set_song_offset(-77.);
    close(app);
    let text = fs::read_to_string(&old).unwrap() + "100,100,2000,1,0,0:0:0:0:\r\n";
    fs::write(&new, text).unwrap();
    fs::remove_file(&old).unwrap();
    (old, new)
}

#[test]
fn yes_brings_the_work_along() {
    let scratch = Scratch::new("renamed-yes");
    let (old, new) = unsure(&scratch);
    let mut app = cold(&scratch, &new);
    assert!(app.document().is_none(), "it asks first");
    assert_eq!(app.moved_question().unwrap().answers(), ["Yes, it was [Hard]"]);
    app.answer_moved_question(MovedAnswer::Yes(0));
    wait(&mut app);
    assert_eq!((app.document().is_some(), app.song_offset(), app.moved_question()), (true, -77., None));
    assert!(!session(&scratch, &old).exists());
}

#[test]
fn start_new_leaves_the_old_work_and_does_not_ask_again() {
    let scratch = Scratch::new("renamed-new");
    let (old, new) = unsure(&scratch);
    let mut app = cold(&scratch, &new);
    app.answer_moved_question(MovedAnswer::New);
    wait(&mut app);
    assert!(app.document().is_some() && app.song_offset() != -77.);
    assert!(session(&scratch, &old).exists());
    // Ended by force: nothing is saved on the way out.
    drop(app);
    let again = cold(&scratch, &new);
    assert!(again.document().is_some() && again.moved_question().is_none());
}

#[test]
fn cancel_keeps_the_open_difficulty() {
    let scratch = Scratch::new("renamed-cancel");
    let (old, new) = unsure(&scratch);
    let other = scratch.path("other.osu");
    fs::write(&other, SLIDER_MAP).unwrap();
    let mut app = cold(&scratch, &other);
    open(&mut app, new.clone());
    assert!(app.moved_question().is_some());
    app.answer_moved_question(MovedAnswer::Cancel);
    wait(&mut app);
    assert!(app.moved_question().is_none() && app.document().unwrap().path.ends_with("other.osu"));
    assert!(session(&scratch, &old).exists() && !session(&scratch, &new).exists());
}
