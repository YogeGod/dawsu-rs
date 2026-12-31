//! Deleting a difficulty that dawsu! made in an open project: only the project's copy goes.

use super::*;
use crate::project::HsStarterMode;

fn make(app: &mut Application) -> PathBuf {
    let before = app.document().unwrap().path.clone();
    app.begin_create_hitsound_diff(before.with_file_name("hard.osu"), HsStarterMode::Default12).unwrap();
    poll_until(app, "the new difficulty", |app| !app.is_mapset_busy() && app.document().is_some_and(|d| d.path != before));
    settle(app);
    app.document().unwrap().path.clone()
}

fn delete(app: &mut Application, path: &Path) {
    app.preview_difficulty_delete(path.to_path_buf()).unwrap();
    settle(app);
    assert_eq!(app.difficulty_to_delete().unwrap().project.as_deref(), Some("Thrash.dawsuhs"));
    app.delete_difficulty().unwrap();
    settle(app);
    assert!(!path.exists());
}

fn save(app: &mut Application) {
    app.save();
    settle(app);
    assert!(!app.is_dirty(), "{}", app.status());
}

#[test]
fn a_project_keeps_a_deleted_difficulty_until_it_is_saved() {
    let desk = Desk::new("open-project-delete");
    let osu = desk.scratch.path("Songs");
    let mut app = desk.project();
    // osu! has a difficulty of the same name, which has nothing to do with the project's.
    let hs = make(&mut app);
    let twin = desk.map.with_file_name(hs.file_name().unwrap());
    std::fs::write(&twin, MAP).unwrap();
    save(&mut app);
    let (songs, file) = (tree(&osu), std::fs::read(&desk.target).unwrap());

    delete(&mut app, &hs);
    assert_eq!(app.project_file(), Some(desk.target.as_path()), "the project stays open");
    app.check_project_now();
    assert!(app.project_unsaved());
    assert_eq!(std::fs::read(&desk.target).unwrap(), file, "the project file waits for Save");
    save(&mut app);
    assert_eq!(tree(&osu), songs, "osu!'s folder stays as it was");

    // After a restart it is still gone, and a new one can have its name.
    drop(app);
    let mut app = desk.open(&desk.target);
    let folder = app.document().unwrap().path.parent().unwrap().to_path_buf();
    let name = hs.file_name().unwrap();
    assert!(!folder.join(name).exists());
    assert_eq!(make(&mut app).file_name(), Some(name));
    assert_eq!(tree(&osu), songs);
}

#[test]
fn a_reopened_project_still_knows_which_difficulty_dawsu_made() {
    let desk = Desk::new("open-project-delete-reopened");
    let mut app = desk.project();
    let name = make(&mut app).file_name().unwrap().to_owned();
    save(&mut app);
    drop(app);

    // Also on another computer, which has only the file.
    let mut app = Application::headless_with_projects(desk.scratch.path("other-data"));
    app.request_open(desk.target.clone());
    settle(&mut app);
    let folder = app.document().unwrap().path.parent().unwrap().to_path_buf();
    // The ones that came from osu! stay.
    app.preview_difficulty_delete(folder.join("easy.osu")).unwrap();
    wait(&mut app);
    assert!(app.error().unwrap().contains("can't prove") && app.difficulty_to_delete().is_none());
    app.clear_error();
    delete(&mut app, &folder.join(&name));
    save(&mut app);
    drop(app);
    let app = desk.open(&desk.target);
    assert!(!app.document().unwrap().path.with_file_name(&name).exists());
}
