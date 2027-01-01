//! Export… inside a project: it copies to the other difficulties in the working folder, which is
//! unsaved work until the next Save. The map in osu! stays as it is.

use super::*;
use crate::{ExportOptions, ExportWriteMode};

fn easy(app: &Application) -> PathBuf {
    app.document().unwrap().path.with_file_name("easy.osu")
}

/// The check of an Export to Easy, as the window asks for it.
fn check(app: &mut Application, write_mode: ExportWriteMode) -> u64 {
    let target = app.export_targets().into_iter().find(|path| path.ends_with("easy.osu")).unwrap();
    let id = app.request_export_preview(ExportOptions { targets: vec![target], write_mode, ..Default::default() }).unwrap();
    poll_until(app, "the check", |app| !app.export_status().running && !app.export_status().waiting);
    assert_eq!(app.export_status().error, None);
    id
}

fn export(app: &mut Application) {
    let id = check(app, ExportWriteMode::Direct);
    app.run_export(id).unwrap();
    settle(app);
    assert_eq!(app.export_status().write_error, None);
}

fn save(app: &mut Application) {
    app.save();
    settle(app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        settle(app);
    }
    assert!(!app.is_dirty(), "{}", app.status());
}

fn state_file(app: &Application) -> PathBuf {
    app.doc_session.project_file.as_ref().unwrap().folder.path().join("state.json")
}

/// Whether the working folder says that it has unsaved work, which is all that a crash leaves.
fn unsaved_on_disk(app: &Application) -> bool {
    let state: serde_json::Value = serde_json::from_slice(&std::fs::read(state_file(app)).unwrap()).unwrap();
    state["unsaved"].as_bool().unwrap()
}

/// The difficulties and sounds in the folder of `map`.
fn files(map: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = tree(map.parent().unwrap());
    files.retain(|path, _| path.extension().is_some_and(|ending| ending == "osu" || ending == "wav"));
    files.into_iter().map(|(path, bytes)| (path.file_name().unwrap().to_string_lossy().into_owned(), bytes)).collect()
}

#[test]
fn a_kit_edit_or_a_silent_pick_in_a_project_survives_an_immediate_stop() {
    use crate::drum_view::{DrumMapAction, DrumView};
    let desk = Desk::new("working-project-drum-session");
    let mut app = desk.project();
    let path = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &path, DrumMapAction::NewMap).unwrap();
    save(&mut app);
    assert!(!unsaved_on_disk(&app));
    let before = app.view_state_token();
    drums.move_setup_rows(&mut app, &path, &[(0, 3), (0, 3)]).unwrap();
    assert!(app.project_unsaved() && unsaved_on_disk(&app), "group reorder");
    assert!(app.view_state_token() != before);
    save(&mut app);
    assert!(!unsaved_on_disk(&app));
    app.pick_silent_kick_snare_toms(&drums).unwrap();
    assert!(app.project_unsaved() && unsaved_on_disk(&app), "silent drums");
}

#[test]
fn changing_only_a_closed_difficultys_defaults_marks_the_project_as_unsaved() {
    use crate::drum_view::{DrumMapAction, DrumView};
    let desk = Desk::new("working-project-sibling-defaults");
    let mut app = desk.project();
    let hard = app.document().unwrap().path.clone();
    let sibling = easy(&app);
    app.request_open(sibling.clone());
    settle(&mut app);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &sibling, DrumMapAction::NewMap).unwrap();
    app.request_open(hard);
    settle(&mut app);
    drums.sync_on_document_open(&mut app);
    app.set_drum_sound_default("kick", "soft-hitwhistle").unwrap();
    save(&mut app);
    assert!(!unsaved_on_disk(&app));
    let before = app.view_state_token();
    assert_eq!(drums.apply_sound_defaults_to_other_difficulties(&mut app, true), Ok(1));
    assert!(app.project_unsaved() && unsaved_on_disk(&app));
    assert!(app.view_state_token() != before);
}

#[test]
fn an_export_in_a_project_is_unsaved_work_until_the_next_save() {
    let desk = Desk::new("open-project-export");
    let mut app = desk.project();
    add_clap(&mut app);
    save(&mut app);
    let (osu, before) = (tree(desk.map.parent().unwrap()), std::fs::read(easy(&app)).unwrap());

    let id = check(&mut app, ExportWriteMode::Direct);
    app.run_export(id).unwrap();
    assert!(unsaved_on_disk(&app), "before the write, so a crash in the middle of it loses nothing");
    settle(&mut app);
    assert_eq!(app.export_status().write_error, None);
    let after = std::fs::read(easy(&app)).unwrap();
    assert_ne!(after, before);
    let outside = Desk::new("open-project-export-map");
    let mut in_map = outside.open(&outside.map);
    add_clap(&mut in_map);
    save(&mut in_map);
    export(&mut in_map);
    let map = files(&in_map.document().unwrap().path);
    assert_ne!(map["easy.osu"], MAP.replace("Hard", "Easy").into_bytes());
    assert_eq!(files(&app.document().unwrap().path), map, "an Export writes the same in a project as in a map");
    assert!(app.is_dirty(), "Easy is not in the file yet");
    app.check_project_now();
    assert!(app.is_dirty() && unsaved_on_disk(&app));
    assert_eq!(tree(desk.map.parent().unwrap()), osu, "the map in osu! is only written by Export to osu!");

    save(&mut app);
    assert!(!unsaved_on_disk(&app));
    let ours = files(&app.document().unwrap().path);
    drop(app);
    // The file alone has it.
    let mut there = Application::headless_with_projects(desk.scratch.path("other-computer"));
    there.request_open(desk.target.clone());
    settle(&mut there);
    assert_eq!(std::fs::read(easy(&there)).unwrap(), after);
    assert_eq!(files(&there.document().unwrap().path), ours);
    assert!(!there.is_dirty());
    assert_eq!(tree(desk.map.parent().unwrap()), osu);
}

/// Export in the window ends with the normal Save of the project, also when only the other
/// difficulties changed.
#[test]
fn an_export_in_a_project_is_in_the_project_file_without_a_second_click() {
    for only_others in [true, false] {
        let desk = Desk::new("open-project-export-saves");
        let mut app = desk.project();
        add_clap(&mut app);
        if only_others {
            save(&mut app);
        }
        let osu = tree(desk.map.parent().unwrap());
        let id = check(&mut app, ExportWriteMode::Direct);
        app.run_export_and_save(id).unwrap();
        settle(&mut app);
        assert!(!app.is_dirty() && !unsaved_on_disk(&app), "{}", app.status());
        assert_eq!(app.status(), "Exported to 1 difficulty. 1 default sound left out. Saved Thrash.dawsuhs.");
        assert_eq!(tree(desk.map.parent().unwrap()), osu, "the map in osu! is only written by Export to osu!");
        app.request_open(easy(&app));
        assert!(!app.has_pending_open(), "opening another difficulty asks nothing");
        settle(&mut app);
        assert!(!app.is_dirty());
        let ours = files(&app.document().unwrap().path);
        assert_ne!(ours["easy.osu"], MAP.replace("Hard", "Easy").into_bytes());
        assert_ne!(ours["hard.osu"], MAP.as_bytes());
        drop(app);

        // The file alone has both difficulties.
        let mut there = Application::headless_with_projects(desk.scratch.path("other-computer"));
        there.request_open(desk.target.clone());
        settle(&mut there);
        assert!(!there.is_dirty());
        assert_eq!(files(&there.document().unwrap().path), ours);
    }
}

#[test]
fn a_crash_after_an_export_offers_it_again() {
    let desk = Desk::new("open-project-export-crash");
    let mut app = desk.project();
    add_clap(&mut app);
    save(&mut app);
    export(&mut app);
    let after = std::fs::read(easy(&app)).unwrap();
    drop(app);
    let mut app = desk.window();
    app.request_open(desk.target.clone());
    poll_until(&mut app, "the question", |app| app.project_question().is_some());
    app.answer_project_question(Some(true));
    settle(&mut app);
    assert_eq!(std::fs::read(easy(&app)).unwrap(), after);
    assert!(app.is_dirty());
}

#[test]
fn only_a_choice_or_a_write_of_export_is_unsaved_work() {
    let desk = Desk::new("open-project-export-look");
    let mut app = desk.project();
    check(&mut app, ExportWriteMode::Direct);
    app.cancel_export_preview();
    app.check_project_now();
    assert!(!app.is_dirty(), "nothing was chosen or written");
    app.request_export_preview(ExportOptions::default()).unwrap();
    app.check_project_now();
    assert!(app.is_dirty(), "Easy is switched off");

    // A check that read the folder before the write does not call it saved.
    let desk = Desk::new("open-project-export-late-check");
    let mut app = desk.project();
    let (send, receive) = mpsc::channel();
    let project = app.doc_session.project_file.as_mut().unwrap();
    let as_packed = project.packed.clone().unwrap();
    project.check.running = Some(receive);
    app.project_save_starts().unwrap();
    // The worker read the folder before the write, and answers after it.
    let _ = send.send(as_packed);
    app.poll();
    assert!(app.project_unsaved() && unsaved_on_disk(&app));
}

#[test]
fn an_export_that_cannot_be_noted_down_writes_nothing() {
    let desk = Desk::new("open-project-export-no-note");
    let mut app = desk.project();
    add_clap(&mut app);
    save(&mut app);
    let before = files(&app.document().unwrap().path);
    let id = check(&mut app, ExportWriteMode::Direct);
    // An earlier write of the note failed, so only this window knows of the unsaved work.
    app.doc_session.project_file.as_mut().unwrap().state.unsaved = true;
    let (state, aside) = (state_file(&app), desk.scratch.path("state.json"));
    std::fs::rename(&state, &aside).unwrap();
    std::fs::create_dir(&state).unwrap();
    app.run_export(id).unwrap();
    wait(&mut app);
    let error = app.export_status().write_error.unwrap_or_default().to_owned();
    assert!(error.contains("Writing the project's state"), "{error:?}");
    assert_eq!(files(&app.document().unwrap().path), before);

    std::fs::remove_dir(&state).unwrap();
    std::fs::rename(&aside, &state).unwrap();
    app.set_error(None);
    export(&mut app);
    assert!(unsaved_on_disk(&app), "it is written down this time");
    assert_ne!(files(&app.document().unwrap().path), before);
}

/// Every working folder ends in `map`, so its name cannot be the name of the folder.
#[test]
fn each_project_has_its_own_hitsound_only_folder() {
    let desk = Desk::new("open-project-export-hitsound-only");
    let targets = ["Projects/Thrash.dawsuhs", "Other/Thrash.dawsuhs"].map(|target| desk.scratch.path(target));
    std::fs::create_dir_all(desk.scratch.path("Other")).unwrap();
    let osu = tree(desk.map.parent().unwrap());
    let folders = targets.map(|target| {
        let mut app = desk.open(&desk.map);
        app.save_project_as(target);
        settle(&mut app);
        add_clap(&mut app);
        let id = check(&mut app, ExportWriteMode::HitsoundOnly);
        app.run_export(id).unwrap();
        settle(&mut app);
        assert_eq!(app.export_status().write_error, None);
        let folder = app.last_hitsound_only_export().unwrap().to_path_buf();
        assert_eq!(app.project_hitsound_only_folder().unwrap().canonicalize().unwrap(), folder.canonicalize().unwrap(), "as the window says");
        assert!(folder.file_name().unwrap().to_str().unwrap().starts_with("Thrash ("), "{folder:?}");
        assert!(folder.join("easy.osu").is_file());
        folder
    });
    assert_ne!(folders[0], folders[1]);
    assert_eq!(tree(desk.map.parent().unwrap()), osu);
}

/// With only keysounds unsaved there is one message, the one of the project.
#[test]
fn an_export_in_a_project_with_new_keysounds_gives_one_message() {
    let desk = Desk::new("open-project-export-keysounds");
    let mut app = desk.project();
    add_clap(&mut app);
    save(&mut app);
    crate::keysound_session::handle(&mut app, &serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    let id = check(&mut app, ExportWriteMode::Direct);
    app.run_export_and_save(id).unwrap();
    until(&mut app, "the project", |app| {
        assert!(!app.status().starts_with("Saved Keysound project"), "{}", app.status());
        !app.is_busy() && !app.saves_after_export()
    });
    assert!(app.status().starts_with("Exported to ") && app.status().ends_with(" Saved Thrash.dawsuhs."), "{}", app.status());
    assert!(!app.is_dirty());
}
