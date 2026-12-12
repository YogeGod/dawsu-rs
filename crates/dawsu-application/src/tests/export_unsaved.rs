//! Export "into the mapset" with unsaved edits writes the same target bytes as Save, then Export
//! (owner check on test build 4, 2026-12-11). Practice mapset copies in a scratch folder only.
//! A second Export after a Save is not checked here yet: it moves Export's own custom index
//! (queue task R-EXPORT-REPEAT-INDEX).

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
    let id = status.preview.expect("a finished preview").id;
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
