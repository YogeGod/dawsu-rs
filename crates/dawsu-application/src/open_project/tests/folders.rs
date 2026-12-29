//! Empty sample folders and difficulties dawsu! made, in an open project.

use super::*;
use crate::media_pool::{MediaLocation, MediaPoolCache};
use crate::media_pool_folders::{FolderPlace, NewFolderJob, new_folder_block};
use crate::original_snapshot::{record_map, snapshot_dir};

fn folder(app: &Application) -> PathBuf {
    app.document().unwrap().path.parent().unwrap().to_path_buf()
}

fn unsaved_on_disk(app: &Application) -> bool {
    let state = app.doc_session.project_file.as_ref().unwrap().folder.path().join("state.json");
    let state: serde_json::Value = serde_json::from_slice(&std::fs::read(state).unwrap()).unwrap();
    state["unsaved"].as_bool().unwrap()
}

/// New folder in the open project, as the sample browser makes it.
fn new_folder(app: &mut Application, desk: &Desk, parent: &str, name: &str) -> Result<String, String> {
    let place = FolderPlace::now(app, &MediaLocation::Mapset).unwrap();
    let job = NewFolderJob::start(app, &place, parent.into(), name.into(), MediaPoolCache::new(desk.scratch.path("cache")))?;
    assert!(app.project_unsaved() && unsaved_on_disk(app), "before the folder is made, so a crash loses nothing");
    let mut made = None;
    until(app, "the folder", |_| {
        made = made.take().or_else(|| job.try_take());
        made.is_some()
    });
    made.unwrap()
}

/// Waits until dawsu! compared the project with its file.
fn compared(app: &mut Application) {
    until(app, "the comparison", |app| !app.project_check_waits());
}

fn save(app: &mut Application) {
    app.save();
    settle(app);
    assert!(!app.is_dirty(), "{}", app.status());
}

fn on_another_computer(desk: &Desk) -> Application {
    let mut there = Application::headless_with_projects(desk.scratch.path("other-computer"));
    there.request_open(desk.target.clone());
    settle(&mut there);
    there
}

#[test]
fn a_new_folder_is_work_that_the_project_keeps() {
    let desk = Desk::new("open-project-folders");
    std::fs::create_dir_all(desk.map.with_file_name("spare")).unwrap();
    let mut app = desk.project();
    assert!(folder(&app).join("spare").is_dir(), "Save project as takes an empty folder along");
    assert_eq!(new_folder_block(&app, &MediaLocation::Mapset), None);

    assert_eq!(new_folder(&mut app, &desk, "", "Kicks"), Ok("Kicks".into()));
    assert_eq!(new_folder(&mut app, &desk, "Kicks", "Deep"), Ok("Kicks/Deep".into()));
    compared(&mut app);
    assert!(app.is_dirty() && unsaved_on_disk(&app));
    assert!(!desk.map.with_file_name("Kicks").exists(), "nothing in osu!");
    save(&mut app);
    compared(&mut app);
    assert!(!app.is_dirty());
    drop(app);

    let mut there = on_another_computer(&desk);
    assert!(folder(&there).join("Kicks").join("Deep").is_dir() && folder(&there).join("spare").is_dir());
    assert!(!there.is_dirty(), "opening is no change");
    std::fs::remove_dir(folder(&there).join("Kicks").join("Deep")).unwrap();
    there.check_project_now();
    assert!(there.is_dirty(), "an empty folder that is gone is a change");
}

#[test]
fn a_folder_that_was_not_made_leaves_the_project_saved() {
    let desk = Desk::new("open-project-folder-taken");
    std::fs::create_dir_all(desk.map.with_file_name("Kicks")).unwrap();
    let mut app = desk.project();
    assert!(new_folder(&mut app, &desk, "", "kicks").is_err());
    compared(&mut app);
    assert!(!app.is_dirty() && !unsaved_on_disk(&app));
}

#[test]
fn the_project_stays_unsaved_while_a_folder_is_being_made() {
    let desk = Desk::new("open-project-folder-running");
    let mut app = desk.project();
    let making = app.project_folder_starts().unwrap().unwrap();
    app.check_project_now();
    app.poll();
    assert!(app.is_dirty() && app.project_check_waits(), "closing now asks first");
    std::fs::create_dir(folder(&app).join("Late")).unwrap();
    drop(making);
    compared(&mut app);
    assert!(app.is_dirty());
}

#[test]
fn a_task_that_writes_the_mapset_blocks_new_folder() {
    let desk = Desk::new("open-project-folder-busy");
    let mut app = desk.project();
    app.jobs.busy = true;
    assert!(new_folder_block(&app, &MediaLocation::Mapset).is_some());
    let place = FolderPlace::now(&app, &MediaLocation::Mapset).unwrap();
    let pool = MediaPoolCache::new(desk.scratch.path("cache"));
    assert!(NewFolderJob::start(&mut app, &place, String::new(), "Kicks".into(), pool).is_err());
    app.jobs.busy = false;
    assert!(!app.project_unsaved() && !folder(&app).join("Kicks").exists());
}

#[test]
fn a_difficulty_dawsu_made_is_known_after_save_as_save_and_reopen() {
    let desk = Desk::new("open-project-created");
    let created = |data: &Path, folder: &Path| -> BTreeMap<String, String> {
        std::fs::read(snapshot_dir(data, folder).join("created.json")).map(|bytes| serde_json::from_slice(&bytes).unwrap()).unwrap_or_default()
    };
    let hash = |path: &Path| dawsu_foundation::digest::sha256_hex(&std::fs::read(path).unwrap());
    let data = desk.scratch.path("data");
    // The first opening copies the originals.
    let mut app = desk.open(&desk.map);
    until(&mut app, "the first copy", |app| app.has_original_snapshot());
    drop(app);
    let made = desk.map.with_file_name("Hitsounds.osu");
    std::fs::write(&made, MAP.replace("Hard", "Hitsounds")).unwrap();
    record_map(&data, &made, true).unwrap();
    let in_osu = created(&data, made.parent().unwrap());

    let mut app = desk.project();
    assert_eq!(created(&data, &folder(&app)), in_osu);
    let copy = folder(&app).join("Hitsounds.osu");
    app.request_open(copy.clone());
    settle(&mut app);
    add_clap(&mut app);
    app.save();
    settle(&mut app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        settle(&mut app);
    }
    assert!(!app.is_dirty(), "{}", app.status());
    assert_ne!(hash(&copy), hash(&made));
    drop(app);

    let there = on_another_computer(&desk);
    let record = created(&desk.scratch.path("other-computer"), &folder(&there));
    assert_eq!(record, BTreeMap::from([("Hitsounds.osu".to_owned(), hash(&copy))]), "as it was saved, and no other difficulty");
    assert_eq!(created(&data, made.parent().unwrap()), in_osu, "the map in osu! keeps its own");
}
