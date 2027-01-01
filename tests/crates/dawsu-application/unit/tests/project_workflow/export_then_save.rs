//! Export saves the open difficulty too (owner, 2027-01-01): one click, one message, one backup of
//! each changed file, and nothing is left to ask about.

use super::*;
use serde_json::json;

/// Clicks Export with every other difficulty on.
fn export(app: &mut Application) -> u64 {
    app.request_export_preview(crate::ExportOptions { targets: app.export_targets(), ..Default::default() }).unwrap();
    until(app, "the check", |app| !app.export_status().running && !app.export_status().waiting);
    let id = app.export_status().preview.expect("a finished check").id;
    app.run_export_and_save(id).unwrap()
}

fn done(app: &mut Application) {
    until(app, "the export and the Save", |app| !app.is_busy() && !app.saves_after_export() && !app.exports_after_save());
}

/// As in `questioned`: a line of the mapper leaves no room for a skin clap at 3000 in [HS].
fn crowded(name: &str) -> Set {
    let set = set(name);
    let crowded = HEAD.replace("NAME", "HS").replace("0,500,4,2,0,80,1,0\n", "0,500,4,2,2,80,1,0\n3005,-100,4,2,2,80,0,0\n");
    fs::write(set.path("HS"), format!("{crowded}{CIRCLES}")).unwrap();
    set
}

fn draw_what_does_not_fit(app: &mut Application) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Skin", |hits| {
        let skin = |sound| skin(SampleSet::Soft, sound);
        hits.set_moment_state(MomentId(2), 80, [(skin(Hitsound::Normal), 80), (skin(Hitsound::Clap), 80)]);
    });
}

#[test]
fn one_export_saves_the_open_difficulty_and_another_one_opens_without_a_question() {
    // What is unsaved: hits, keysounds or both, and "Also export" in the Save menu.
    for (hits, keysounds, also) in [(true, false, false), (false, true, false), (true, true, true)] {
        let case = format!("hits {hits}, keysounds {keysounds}, also export {also}");
        let set = set("export-then-save");
        let mut app = set.open();
        app.set_export_on_save(also);
        set.draw(&mut app, 0);
        if !hits {
            // They are saved, and the other difficulties do not have them yet.
            app.save();
            settle(&mut app);
        }
        if keysounds {
            crate::keysound_session::handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        }
        let (own, messages) = (set.backups("HS"), app.beatmap_save_revision());
        export(&mut app);
        assert!(app.saves_after_export());
        // The window closes as soon as the write is good.
        until(&mut app, "the write", |app| app.export_status().written.is_some());
        app.cancel_export_preview();
        done(&mut app);
        assert_eq!((app.error(), app.is_dirty()), (None, false), "{case}");
        let text = "Exported to 2 difficulties. Saved [HS].";
        assert!(app.status().starts_with(text), "{case}: {}", app.status());
        if hits {
            assert_eq!(app.beatmap_save_outcome(), Some(&BeatmapSaveOutcome::Clean(app.status().into())), "{case}: one message");
            assert_eq!(app.beatmap_save_revision(), messages + 1, "{case}");
        }
        assert_eq!([set.claps("Easy"), set.claps("HS"), set.claps("Hard")], [[1000], [1000], [1000]], "{case}");
        assert_eq!([set.backups("Easy"), set.backups("HS") - own, set.backups("Hard")], [1, usize::from(hits), 1], "{case}: one backup each");

        let files = ["Easy", "HS", "Hard"].map(|name| set.bytes(name));
        app.request_open(set.path("Easy"));
        assert!(!app.has_pending_open(), "{case}: opening another difficulty asks nothing");
        wait(&mut app);
        app.request_open(set.path("HS"));
        wait(&mut app);
        assert_eq!((app.is_dirty(), app.keysound.keysounds.document.tracks.iter().any(|track| track.name == "Lead")), (false, keysounds), "{case}");
        assert_eq!(["Easy", "HS", "Hard"].map(|name| set.bytes(name)), files, "{case}: nothing changes when it is opened again");
    }
}

/// The export is done. The message says so and why the Save did not go through, and offers it again.
#[test]
fn an_export_stays_when_the_save_after_it_is_cancelled_or_refused() {
    for cancelled in [true, false] {
        let set = crowded("export-then-no-save");
        let mut app = set.open();
        set.draw(&mut app, 0);
        if cancelled {
            app.set_export_on_save(true);
            draw_what_does_not_fit(&mut app);
        }
        let write = export(&mut app);
        until(&mut app, "the write", |app| app.export_status().written.is_some());
        assert_eq!(app.unsaved_after_export(), None, "no offer while the Save still comes");
        let mut own = set.bytes("HS");
        if cancelled {
            until(&mut app, "the question", |app| app.save_review_pending());
            assert!(!app.saves_after_export(), "the mapper can look at the hits first");
            app.answer_save_review(false);
        } else {
            own.extend(b"256,192,4000,1,0,0:0:0:0:\n");
            fs::write(set.path("HS"), &own).unwrap();
        }
        done(&mut app);
        let why = if cancelled { "you cancelled the Save." } else { "This difficulty changed on disk" };
        assert_eq!(app.error(), None, "one message, not two");
        assert!(app.status().starts_with("Exported to 2 difficulties."), "{}", app.status());
        assert!(app.status().contains(&format!("[HS] is not saved: {why}")), "{}", app.status());
        assert_eq!((set.claps("Hard"), set.bytes("HS"), app.is_dirty()), (vec![1000], own, true));
        let offer = app.unsaved_after_export().expect("the message can save it");
        assert_eq!((offer.write_id, offer.busy), (write, false));
        if cancelled {
            app.save_after_export(write, true).unwrap();
            until(&mut app, "the question again", |app| app.save_review_pending());
        }
    }
}

/// Answering the question of the Save goes on with it, and "Also export" has nothing to do again.
#[test]
fn the_save_after_an_export_goes_on_after_its_question() {
    for asks_again in [None, Some("Live Sync"), Some("Ctrl+S")] {
        let set = crowded("export-then-answer");
        let mut app = set.opened();
        set.draw(&mut app, 0);
        draw_what_does_not_fit(&mut app);
        export(&mut app);
        until(&mut app, "the question", |app| app.save_review_pending());
        if let Some(by) = asks_again {
            // Another Save meanwhile asks the same question again.
            if by == "Live Sync" {
                app.save_for_live_sync()
            } else {
                app.save()
            }
            wait(&mut app);
            assert!(app.save_review_pending());
        }
        app.answer_save_review(true);
        while app.is_busy() || app.saves_after_export() {
            assert!(!app.exports_after_save(), "the other difficulties are written already");
            app.poll();
        }
        assert_eq!(app.error(), None);
        assert!(app.status().starts_with("Exported to 2 difficulties. Saved [HS].") && app.status().contains("left out"), "{}", app.status());
        assert_eq!([set.backups("Easy"), set.backups("HS"), set.backups("Hard")], [1, 1, 1], "{asks_again:?}");
    }
}

/// The thread that writes is gone. The window can close, and another difficulty opens.
#[test]
fn an_export_that_stops_says_so_and_holds_nothing_up() {
    let set = set("export-then-stops");
    let mut app = set.open();
    set.draw(&mut app, 0);
    export(&mut app);
    let (send, receive) = std::sync::mpsc::channel();
    drop(send);
    let writes = app.jobs.jobs.replace(receive).unwrap();
    app.poll();
    assert!(!app.saves_after_export());
    assert_eq!((app.export_status().write_error, app.error()), (Some("The write stopped unexpectedly."), None), "the Export window tells it");
    assert!(app.is_dirty() && !app.is_mapset_busy());
    // The folder is free again before the scratch goes.
    let _ = writes.recv_timeout(Duration::from_secs(60));
}

/// A sound that lands in the map folder meanwhile is no edit.
#[test]
fn a_sample_copied_in_during_the_export_does_not_stop_the_save() {
    let set = set("export-then-sample");
    let mut app = set.open();
    set.draw(&mut app, 0);
    export(&mut app);
    until(&mut app, "the write", |app| app.export_status().written.is_some());
    wav(&set.dir.join("new.wav"), 4096);
    let clip = dawsu_audio::decode(&set.dir.join("new.wav")).unwrap();
    app.register_added_samples(vec![("new.wav".into(), clip)]);
    done(&mut app);
    assert_eq!((app.error(), app.is_dirty(), set.claps("HS")), (None, false, vec![1000]), "{}", app.status());
}
