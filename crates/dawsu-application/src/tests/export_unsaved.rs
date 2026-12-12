//! Export "into the mapset" with unsaved edits writes the same target bytes as Save, then Export
//! (owner check on test build 4, 2026-12-11). Practice mapset copies in a scratch folder only.
//! A repeat Export, with or without a Save between, changes nothing (queue task
//! R-EXPORT-REPEAT-INDEX).

use super::*;

/// The `[Normal].osu` target of the open practice mapset.
fn normal_target(app: &Application) -> PathBuf {
    let targets = app.export_targets();
    assert_eq!(targets.len(), 1, "{targets:?}");
    let normal = targets[0].clone();
    assert!(normal.to_string_lossy().ends_with(crate::practice::NORMAL_FILENAME), "{normal:?}");
    normal
}

/// A fresh practice mapset in its own scratch folder, opened on `[Hard]`, with a drum clap added
/// to the first circle (1000 ms) and not saved.
fn edited(name: &str) -> (Scratch, Application, PathBuf) {
    let scratch = Scratch::new(name);
    let hard = crate::practice::materialize_practice_mapset_in(&scratch.path("songs"), None, Duration::from_secs(3600)).unwrap();
    let mut app = Application::headless();
    let data = scratch.path("data");
    app.data_root = data.clone();
    app.project_root = Some(data.join("projects"));
    open(&mut app, hard.clone());
    let first = app.document().unwrap().composer.hitsounds().moments().iter().position(|m| m.time().ms().round() as i64 == 1000).expect("a moment at 1000 ms");
    app.document
        .as_mut()
        .unwrap()
        .composer
        .history
        .apply("Add clap", true, |hits| {
            hits.add_hit(dawsu_hitsounding::MomentId(first), skin(SampleSet::Drum, Hitsound::Clap));
            Ok::<_, ()>(())
        })
        .unwrap();
    assert!(app.is_dirty());
    (scratch, app, hard)
}

/// One Export into `[Normal]` with the default options: preview until current, then write with
/// backups in the scratch folder.
fn export_into_normal(scratch: &Scratch, app: &mut Application) {
    export_into_normal_with(scratch, app, false);
}

/// `export_into_normal`, with every default copy the review lists written when `write_copies`.
fn export_into_normal_with(scratch: &Scratch, app: &mut Application, write_copies: bool) {
    let options = crate::ExportOptions { targets: vec![normal_target(app)], ..crate::ExportOptions::default() };
    for _ in 0..20 {
        app.request_export_preview(options.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.export_status().running || app.export_status().waiting {
            app.poll();
            assert!(Instant::now() < deadline, "preview did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        if !app.export_status().stale {
            break;
        }
    }
    let status = app.export_status();
    assert_eq!(status.error, None);
    let preview = status.preview.expect("a finished preview");
    let (id, copies) = (preview.id, preview.default_copies.iter().map(|copy| copy.file_name.clone()).collect::<Vec<_>>());
    for name in copies.iter().filter(|_| write_copies) {
        app.choose_default_copy(Some(name), true);
    }
    app.run_export_in(id, scratch.path("export-backups")).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.busy {
        app.poll();
        assert!(Instant::now() < deadline, "export did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(app.export_status().write_error, None);
}

#[test]
fn export_with_unsaved_edits_writes_the_same_target_as_save_then_export() {
    // Export before Save: the unsaved clap reaches [Normal]; [Hard] on disk stays as it was.
    let (unsaved, mut app, hard) = edited("export-unsaved-before-save");
    let normal = normal_target(&app);
    let hard_before = std::fs::read(&hard).unwrap();
    let normal_before = std::fs::read(&normal).unwrap();
    export_into_normal(&unsaved, &mut app);
    let from_unsaved = std::fs::read(&normal).unwrap();
    assert_ne!(from_unsaved, normal_before, "Export wrote the clap into [Normal]");
    assert_eq!(std::fs::read(&hard).unwrap(), hard_before, "Export never saves the source");
    assert!(app.is_dirty(), "the edit is still unsaved");

    // Save first, then Export, on a fresh copy: the same [Normal] bytes as Export before Save.
    let (saved, mut app, saved_hard) = edited("export-unsaved-after-save");
    save_through_summary(&mut app, saved.path("save-backups"));
    assert!(!app.is_dirty());
    assert_ne!(std::fs::read(&saved_hard).unwrap(), hard_before, "Save wrote the clap into [Hard]");
    export_into_normal(&saved, &mut app);
    assert!(std::fs::read(normal_target(&app)).unwrap() == from_unsaved, "Export before Save and Save-then-Export differ");
}

/// The sample files in the mapset folder, with their bytes.
fn folder_samples(root: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(root)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| [".wav", ".ogg", ".mp3"].iter().any(|ext| name.to_ascii_lowercase().ends_with(ext)))
        .map(|name| (name.clone(), std::fs::read(root.join(&name)).unwrap()))
        .collect()
}

/// Export into `[Normal]`, maybe Save, then Export again: the second Export leaves `[Normal]` and
/// every sample file in the folder as the first left them.
fn assert_repeat_export_changes_nothing(name: &str, save_between: bool) {
    let (scratch, mut app, hard) = edited(name);
    let normal = normal_target(&app);
    let root = hard.parent().unwrap().to_path_buf();
    export_into_normal(&scratch, &mut app);
    if save_between {
        save_through_summary(&mut app, scratch.path("save-backups"));
        assert!(!app.is_dirty());
    }
    let normal_before = std::fs::read(&normal).unwrap();
    let samples_before = folder_samples(&root);
    export_into_normal(&scratch, &mut app);
    let samples_after = folder_samples(&root);
    assert_eq!(samples_after.keys().collect::<Vec<_>>(), samples_before.keys().collect::<Vec<_>>(), "the second Export changed the sample files");
    assert!(samples_after == samples_before, "the second Export changed a sample file's bytes");
    assert!(std::fs::read(&normal).unwrap() == normal_before, "the second Export changed [Normal]");
}

#[test]
fn save_then_export_again_leaves_normal_and_its_samples_unchanged() {
    assert_repeat_export_changes_nothing("export-repeat-after-save", true);
}

#[test]
fn export_again_without_save_leaves_normal_and_its_samples_unchanged() {
    assert_repeat_export_changes_nothing("export-repeat-no-save", false);
}

#[test]
fn a_repeat_export_can_write_the_left_out_copy_on_its_own_index() {
    let (scratch, app, hard) = edited("export-repeat-write-copy");
    assert_repeat_export_writes_the_copy(scratch, app, hard);
}

/// The first Export leaves the drum clap copy out; the second writes it, once, on the same index.
fn assert_repeat_export_writes_the_copy(scratch: Scratch, mut app: Application, hard: PathBuf) {
    let normal = normal_target(&app);
    let root = hard.parent().unwrap().to_path_buf();
    export_into_normal(&scratch, &mut app);
    let normal_before = std::fs::read(&normal).unwrap();
    let before = folder_samples(&root);
    export_into_normal_with(&scratch, &mut app, true);
    let after = folder_samples(&root);
    let added: Vec<_> = after.keys().filter(|name| !before.contains_key(*name)).collect();
    assert_eq!(added.len(), 1, "one copy written: {added:?}");
    let index = added[0].trim_start_matches("drum-hitclap").trim_end_matches(".wav");
    assert!(before.contains_key(&format!("drum-hitnormal{index}.wav")), "the copy joins the earlier index: {added:?}");
    assert!(before.iter().all(|(name, bytes)| after.get(name) == Some(bytes)), "every earlier file is kept");
    assert!(std::fs::read(&normal).unwrap() == normal_before, "[Normal] keeps its index");
}
