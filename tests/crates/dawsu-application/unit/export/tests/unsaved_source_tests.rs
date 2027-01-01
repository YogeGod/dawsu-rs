//! The Save that a finished Export offers for the open difficulty.

use super::*;
use dawsu_foundation::safe_write::{backups, write_new};

const CHANGED: &str = "The difficulty changed after that Export. Save it with Ctrl+S.";

/// An edit that the difficulty's own file gets on Save.
fn quieter(app: &mut Application) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Change volume", |hits| {
        hits.set_volume(dawsu_hitsounding::MomentId(0), 40);
    });
}

fn preview(app: &mut Application, options: ExportOptions) -> u64 {
    let id = app.request_export_preview(options).unwrap();
    wait_preview(app);
    assert_eq!(app.export_status().error, None);
    id
}

/// An edited difficulty that was just exported into `set.target`, and the id of that write.
fn exported(set: &Mapset) -> (Application, u64) {
    let mut app = opened(&set.source);
    quieter(&mut app);
    let id = preview(&mut app, options(std::slice::from_ref(&set.target)));
    let write = app.run_export(id).unwrap();
    assert_eq!(app.unsaved_after_export(), None, "nothing is written yet");
    wait_main(&mut app);
    assert_eq!(app.shell.error, None);
    (app, write)
}

#[test]
fn a_finished_export_offers_one_save_of_the_difficulty_it_came_from() {
    let set = mapset("unsaved-source-save");
    let (mut app, write) = exported(&set);
    let folder = app.backups_folder();
    let source = std::fs::read(&set.source).unwrap();
    let unsaved = app.unsaved_after_export().expect("the edit is not saved");
    assert_eq!((unsaved.write_id, unsaved.source, unsaved.also_exports, unsaved.busy), (write, set.source.clone(), false, false));
    let target = std::fs::read(&set.target).unwrap();
    assert_eq!((backups(&set.source, &folder).len(), backups(&set.target, &folder).len()), (0, 1));

    assert_eq!(app.save_after_export(write + 1, false), Err(CHANGED), "another write");
    app.set_busy_for_test(true);
    assert!(app.unsaved_after_export().unwrap().busy);
    assert!(app.save_after_export(write, false).unwrap_err().starts_with("Wait"));
    app.set_busy_for_test(false);
    app.set_export_on_save(true);
    assert!(app.unsaved_after_export().unwrap().also_exports);
    assert!(app.save_after_export(write, false).unwrap_err().starts_with("What Save does has changed"));
    assert_eq!(std::fs::read(&set.source).unwrap(), source, "a refused click writes nothing");
    app.set_export_on_save(false);

    app.save_after_export(write, false).unwrap();
    assert_eq!(app.save_after_export(write, false), Err(CHANGED), "a second click");
    wait_main(&mut app);
    assert!(!app.is_dirty() && app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_ne!(std::fs::read(&set.source).unwrap(), source);
    assert_eq!((backups(&set.source, &folder).len(), backups(&set.target, &folder).len()), (1, 1));
    assert_eq!(std::fs::read(&set.target).unwrap(), target);
    assert_eq!(app.unsaved_after_export(), None);
}

#[test]
fn a_later_edit_or_another_open_ends_the_offer() {
    let set = mapset("unsaved-source-later");
    let (mut app, write) = exported(&set);
    app.doc_session.document.as_mut().unwrap().composer.add(1700.0, SampleIdentity::File("far.wav".into()), 60, 1.0);
    assert_eq!((app.unsaved_after_export(), app.save_after_export(write, false)), (None, Err(CHANGED)));

    // The same file again, with the same edit.
    let set = mapset("unsaved-source-reopened");
    let (mut app, write) = exported(&set);
    let version = app.document().unwrap().composer.history.version();
    app.doc_session.document.as_mut().unwrap().composer.mark_saved();
    reopen(&mut app, &set.source);
    quieter(&mut app);
    assert_eq!(app.document().unwrap().composer.history.version(), version);
    assert!(app.has_dirty_beatmap());
    assert_eq!((app.unsaved_after_export(), app.save_after_export(write, false)), (None, Err(CHANGED)));
}

#[test]
fn a_saved_difficulty_and_a_failed_or_other_export_offer_nothing() {
    let set = mapset("unsaved-source-clean");
    let mut app = opened(&set.source);
    let id = preview(&mut app, options(std::slice::from_ref(&set.target)));
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert_eq!(app.unsaved_after_export(), None, "there is nothing to save");

    // A write that fails also ends the offer of the one before it.
    let set = mapset("unsaved-source-failed");
    let (mut app, _) = exported(&set);
    assert!(app.unsaved_after_export().is_some());
    let id = preview(&mut app, options(std::slice::from_ref(&set.target)));
    write_new(&set.target, b"changed").unwrap();
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.export_status().write_error.is_some());
    assert_eq!(app.unsaved_after_export(), None);

    // A folder of its own says nothing about the mapset.
    let set = mapset("unsaved-source-folder");
    let elsewhere = Scratch::new("unsaved-source-elsewhere");
    let mut app = opened(&set.source);
    quieter(&mut app);
    let folder = ExportOptions {
        write_mode: ExportWriteMode::HitsoundOnly,
        hitsound_only_dir: Some(elsewhere.path("only")),
        ..options(std::slice::from_ref(&set.target))
    };
    let id = preview(&mut app, folder);
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.export_status().written.is_some(), "{:?}", app.export_status().write_error);
    assert_eq!(app.unsaved_after_export(), None);
}

/// Closing the window during the write leaves the result to the message, which can offer it too.
#[test]
fn the_offer_survives_a_closed_window_and_an_export_with_nothing_new() {
    let set = mapset("unsaved-source-closed");
    let mut app = opened(&set.source);
    quieter(&mut app);
    let id = preview(&mut app, options(std::slice::from_ref(&set.target)));
    let write = app.run_export(id).unwrap();
    app.cancel_export_preview();
    wait_main(&mut app);
    assert_eq!(app.unsaved_after_export().map(|unsaved| unsaved.write_id), Some(write));

    let id = preview(&mut app, options(std::slice::from_ref(&set.target)));
    let again = app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.status().starts_with("Nothing new to export."), "{}", app.status());
    assert_eq!(app.unsaved_after_export().map(|unsaved| unsaved.write_id), Some(again));
}

/// Every hit of the open difficulty is counted once for each difficulty. Objects that no hit is
/// meant for are not among them, and a stack of sounds is one hit.
#[test]
fn the_five_outcomes_add_up_to_the_hits_of_the_open_difficulty() {
    let set = mapset("unsaved-source-totals");
    let text = MAP.replace("DIFF", "Source").replace("EVENTS", "");
    write_new(&set.source, format!("{text}256,192,2000,1,10,0:0:0:0:\n256,192,3000,1,0,0:0:0:0:\n256,192,4000,1,0,0:0:0:0:\n").as_bytes()).unwrap();
    let target = MAP.replace("DIFF", "Target").replace("EVENTS", "");
    write_new(&set.target, format!("{target}100,100,3000,1,0,0:0:0:0:\n100,100,3500,1,2,0:0:0:0:\n").as_bytes()).unwrap();
    let mut app = opened(&set.source);
    preview(&mut app, ExportOptions { base: true, ..options(std::slice::from_ref(&set.target)) });
    let hits = app.document().unwrap().composer.hitsounds().moments().iter().filter(|moment| moment.hits().next().is_some()).count();
    assert_eq!(hits, 4);
    let counts = app.export_status().preview.unwrap().plan.hit_counts();
    assert_eq!(counts.len(), 2);
    for (path, counts) in counts {
        assert_eq!(counts.total(), hits, "{path:?} {counts:?}");
        assert_eq!(counts.no_object, if path == set.target { 2 } else { 0 }, "{path:?} {counts:?}");
    }
}

/// What else there is to say survives the Save: what the clean-up moved, and an older error.
#[test]
fn the_save_after_an_export_writes_over_no_other_message() {
    for refused in [false, true] {
        let set = mapset("unsaved-source-messages");
        let mut app = opened(&set.source);
        quieter(&mut app);
        let id = preview(&mut app, options(std::slice::from_ref(&set.target)));
        app.run_export_and_save(id).unwrap();
        poll_until(&mut app, "the write", |app| app.export_status().written.is_some());
        app.cancel_export_preview();
        let (send, receive) = mpsc::channel();
        send.send(crate::export_manifest::StaleCleanupReport { moved_to_removed: vec!["old.wav".into()], error: (!refused).then(|| "it broke.".into()) })
            .unwrap();
        (app.save_export.export.cleanup_work, app.save_export.export.cleanup_job) = (None, Some(receive));
        if refused {
            app.shell.error = Some("An older problem.".into());
            let text = std::fs::read_to_string(&set.source).unwrap();
            write_new(&set.source, format!("{text}256,192,9000,1,0,0:0:0:0:\n").as_bytes()).unwrap();
        }
        until(&mut app, "the Save", |app| !app.is_busy() && !app.saves_after_export());
        assert!(app.status().contains("Export archived old.wav to removed-samples."), "{}", app.status());
        if refused {
            let error = app.error().unwrap_or_default();
            assert!(error.contains("An older problem.") && error.contains("is not saved: This difficulty changed on disk"), "{error}");
        } else {
            assert!(app.status().ends_with(" Then it stopped: it broke. Saved [Source]."), "{}", app.status());
            assert_eq!(app.error(), None, "one message, not two");
        }
    }
}
