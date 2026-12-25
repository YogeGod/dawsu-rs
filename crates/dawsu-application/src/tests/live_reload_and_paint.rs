#[cfg(test)]
mod live_osu_reload_tests {
    use crate::*;
    use dawsu_test_support::Scratch;
    use std::time::Duration;

    const BASE_MAP: &str = concat!(
        "osu file format v14\n",
        "[General]\n",
        "Mode:0\n",
        "SampleSet:Normal\n",
        "[Metadata]\n",
        "Version:Hard\n",
        "[TimingPoints]\n",
        "0,500,4,1,0,100,1,0\n",
        "[HitObjects]\n",
        "256,192,1000,1,0,0:0:0:0:\n",
    );

    fn wait_busy(app: &mut Application) {
        for _ in 0..2000 {
            app.poll();
            if !app.jobs.busy {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for background job");
    }

    fn make_app(scratch: &Scratch) -> Application {
        Application::create(Preferences::default(), false, None, None, false, scratch.path("data"))
    }

    #[test]
    fn clean_document_auto_reloads_on_external_osu_edit_and_preserves_view_and_playhead() {
        let scratch = Scratch::new("live-osu-reload-clean");
        let path = scratch.path("Artist - Song (Mapper) [Hard].osu");
        std::fs::write(&path, BASE_MAP).unwrap();

        let mut app = make_app(&scratch);
        app.open_now(OpenSource::Map(path.clone()));
        wait_busy(&mut app);

        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), 1);
        assert!(!app.is_dirty());

        // Set custom view and playhead state before external edit.
        app.editor_view.zoom = 0.42;
        app.editor_view.row_height = 44.0;
        app.set_view_start(250.0);
        app.seek(600.0);
        app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::from_millis(15));

        // Simulate osu! saving a new hitobject at 2000 ms.
        let updated = format!("{BASE_MAP}300,200,2000,1,0,0:0:0:0:\n");
        std::fs::write(&path, &updated).unwrap();

        // First poll starts debounce; should not reload immediately.
        app.poll();
        assert!(!app.jobs.busy, "watcher should debounce before reloading");
        assert!(!app.doc_session.external_osu_changed);

        // Wait past debounce window, then poll -> triggers clean auto-reload.
        std::thread::sleep(Duration::from_millis(25));
        app.poll();
        assert!(app.jobs.busy, "clean document should automatically start reloading");
        wait_busy(&mut app);

        assert!(!app.doc_session.external_osu_changed);
        assert_eq!(app.shell.status, "Reloaded changes from disk");
        let doc = app.document().unwrap();
        assert_eq!(doc.composer.hitsounds().moments().len(), 2);
        assert!((app.editor_view.zoom - 0.42).abs() < 1e-6);
        assert!((app.editor_view.row_height - 44.0).abs() < 1e-4);
        assert!((doc.composer.view_start - 250.0).abs() < 1e-6);
        assert!((app.position_ms() - 600.0).abs() < 1e-6);
    }

    #[test]
    fn an_automatic_reload_keeps_the_offset_and_the_bookmarks() {
        let scratch = Scratch::new("reload-keeps-session");
        let path = scratch.path("m [Hard].osu");
        std::fs::write(&path, BASE_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(OpenSource::Map(path.clone()));
        wait_busy(&mut app);
        app.set_song_offset(-77.0);
        app.add_bookmark_at(500.0, None).unwrap();
        app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::from_millis(15));
        std::fs::write(&path, format!("{BASE_MAP}300,200,2000,1,0,0:0:0:0:\n")).unwrap();
        app.poll();
        std::thread::sleep(Duration::from_millis(40));
        app.poll();
        wait_busy(&mut app);
        assert_eq!(app.shell.status, "Reloaded changes from disk");
        assert_eq!((app.song_offset(), app.document().unwrap().bookmarks().len()), (-77.0, 1));
    }

    #[test]
    fn reload_from_disk_does_not_store_the_edits_it_throws_away() {
        let scratch = Scratch::new("reload-discards");
        let path = scratch.path("m [Hard].osu");
        std::fs::write(&path, BASE_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(OpenSource::Map(path.clone()));
        wait_busy(&mut app);
        app.save_session().unwrap();
        let session = app.doc_session.project.as_ref().unwrap().path().to_owned();
        let before = std::fs::read(&session).unwrap();
        app.add_bookmark_at(500.0, None).unwrap();
        app.doc_session.document.as_mut().unwrap().composer.apply("Discarded", |hits| {
            hits.set_volume(dawsu_hitsounding::MomentId(0), 33);
        });
        app.reload_from_disk();
        wait_busy(&mut app);
        assert!(!app.is_dirty());
        assert_eq!(std::fs::read(&session).unwrap(), before, "a reload that throws edits away stores nothing");
    }

    #[test]
    fn a_session_that_cannot_be_saved_does_not_stop_the_automatic_reload() {
        let scratch = Scratch::new("reload-session-fails");
        let path = scratch.path("m [Hard].osu");
        std::fs::write(&path, BASE_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(OpenSource::Map(path.clone()));
        wait_busy(&mut app);
        app.save_session().unwrap();
        // Another window wrote the session meanwhile.
        let session = app.doc_session.project.as_ref().unwrap().path().to_owned();
        let theirs = [std::fs::read(&session).unwrap(), b"\n".to_vec()].concat();
        std::fs::write(&session, &theirs).unwrap();
        app.set_song_offset(-77.0);
        std::fs::write(&path, format!("{BASE_MAP}300,200,2000,1,0,0:0:0:0:\n")).unwrap();
        app.start_reload_from_disk("Reloaded changes from disk", false);
        wait_busy(&mut app);
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), 2, "the new version is open");
        assert!(app.warnings().iter().any(|w| w.contains("could not be saved before the reload")), "{:?}", app.warnings());
        assert_eq!(std::fs::read(&session).unwrap(), theirs);
    }

    /// Polls until the open file counts as gone, and what follows from that is done.
    fn wait_until_gone_is_told(app: &mut Application) {
        app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
        app.poll();
        app.doc_session.osu_watch.was_gone_for_long();
        // It is told once, whatever follows.
        for _ in 0..20 {
            wait_busy(app);
        }
    }

    /// The map open in dawsu!, with an offset of its own, and the name osu! gives it.
    fn renamed_map(scratch: &Scratch) -> (Application, std::path::PathBuf, std::path::PathBuf) {
        let folder = scratch.path("Songs/1 Artist - Song");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Artist - Song (Mapper) [Hard].osu");
        std::fs::write(&path, BASE_MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(OpenSource::Map(path.clone()));
        wait_busy(&mut app);
        app.set_song_offset(-77.0);
        (app, path, folder.join("Artist - Song (Mapper) [Insane].osu"))
    }

    #[test]
    fn a_difficulty_that_osu_renamed_opens_by_itself() {
        let scratch = Scratch::new("live-osu-renamed-clean");
        let (mut app, path, new) = renamed_map(&scratch);
        std::fs::rename(&path, &new).unwrap();
        wait_until_gone_is_told(&mut app);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        assert_eq!(app.document().unwrap().path, new.canonicalize().unwrap());
        assert_eq!(app.song_offset(), -77.0);
        assert!(app.take_notices().iter().any(|note| note.title == "Found this difficulty's earlier work"));
    }

    #[test]
    fn a_recording_goes_on_when_osu_renames_the_difficulty() {
        let scratch = Scratch::new("live-osu-renamed-recording");
        let (mut app, path, new) = renamed_map(&scratch);
        let pitch = *crate::midi_record::build_pitch_to_lane_map(&app.document().unwrap().composer, None).keys().min().unwrap();
        app.toggle_midi_recording(None, None, None).unwrap();
        let note = dawsu_audio_instruments::MidiInputEvent::NoteOn { channel: 0, pitch, velocity: 100 };
        app.keysound.midi_recorder.record_event(1125.0, note);
        std::fs::rename(&path, &new).unwrap();
        wait_until_gone_is_told(&mut app);
        assert_eq!(app.document().unwrap().path, new.canonicalize().unwrap());
        assert!(!app.has_pending_open() && !app.is_dirty(), "{:?}", app.error());
        assert_eq!(app.toggle_midi_recording(None, None, None).unwrap().committed_notes, 1, "in the same difficulty");
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), 2);
    }

    #[test]
    fn unsaved_hits_stay_open_when_osu_renames_the_difficulty() {
        let scratch = Scratch::new("live-osu-renamed-dirty");
        let (mut app, path, new) = renamed_map(&scratch);
        app.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 33));
        std::fs::rename(&path, &new).unwrap();
        wait_until_gone_is_told(&mut app);
        assert!(app.document().unwrap().path.ends_with("Artist - Song (Mapper) [Hard].osu") && app.is_dirty());
        let notices = app.take_notices();
        assert!(notices.len() == 1 && notices[0].title == "[Hard] is gone" && notices[0].stays, "{notices:?}");
        app.save();
        wait_busy(&mut app);
        assert_eq!(app.error(), Some("The file of this difficulty is gone, so Save cannot write it. Your hits are still open here."));
        assert!(app.is_dirty() && !path.exists());
    }

    #[test]
    fn unsaved_keysounds_alone_get_their_own_help_and_come_along() {
        let scratch = Scratch::new("live-osu-renamed-keysounds");
        let (mut app, path, new) = renamed_map(&scratch);
        app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        std::fs::rename(&path, &new).unwrap();
        wait_until_gone_is_told(&mut app);
        let notices = app.take_notices();
        let body = "osu! renamed or deleted it. Your unsaved keysounds are still open here. Save them, then open the renamed difficulty.";
        assert_eq!(notices.iter().map(|n| n.body.as_str()).collect::<Vec<_>>(), [body]);
        app.save();
        wait_busy(&mut app);
        assert!(app.error().is_none() && !app.has_dirty_keysounds(), "{:?}", app.error());
        app.request_open(new);
        wait_busy(&mut app);
        assert_eq!(app.keysound.keysounds.document.tracks.len(), 1, "the help is true");
    }

    #[test]
    fn a_folder_that_is_gone_gives_no_error_and_no_search() {
        let scratch = Scratch::new("live-osu-folder-gone");
        let (mut app, path, _) = renamed_map(&scratch);
        // Windows refuses while another program, such as the antivirus, still reads a file in it.
        dawsu_foundation::safe_write::rename_waiting(path.parent().unwrap(), &scratch.path("Songs/moved")).unwrap();
        wait_until_gone_is_told(&mut app);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        assert_eq!(app.shell.status, "This map's folder was moved or removed.");
        assert!(app.take_notices().is_empty() && app.document().is_some());
    }

    #[test]
    fn a_difficulty_that_was_deleted_says_so() {
        let scratch = Scratch::new("live-osu-deleted");
        let (mut app, path, _) = renamed_map(&scratch);
        std::fs::remove_file(&path).unwrap();
        wait_until_gone_is_told(&mut app);
        assert_eq!(app.error(), Some("[Hard] is not in its folder any more. Open another difficulty to go on."));
        assert!(app.document().is_some());
    }

    #[test]
    fn dirty_document_keeps_edits_on_external_osu_change_and_supports_keep_and_reload() {
        let scratch = Scratch::new("live-osu-reload-dirty");
        let path = scratch.path("Artist - Song (Mapper) [Hard].osu");
        std::fs::write(&path, BASE_MAP).unwrap();

        let mut app = make_app(&scratch);
        app.open_now(OpenSource::Map(path.clone()));
        wait_busy(&mut app);

        // Make an unsaved hitsound edit (add Clap at moment 0).
        let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(0) };
        app.doc_session
            .document
            .as_mut()
            .unwrap()
            .composer
            .history
            .apply("Add hit", true, |hits| {
                hits.add_hit(dawsu_hitsounding::MomentId(0), clap.clone());
                Ok::<_, ()>(())
            })
            .unwrap();
        assert!(app.is_dirty());

        app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);

        // External edit #1: add hitobject at 2000 ms.
        let updated1 = format!("{BASE_MAP}300,200,2000,1,0,0:0:0:0:\n");
        std::fs::write(&path, &updated1).unwrap();
        app.poll();

        assert!(!app.jobs.busy, "dirty document must NOT auto-reload");
        assert!(app.doc_session.external_osu_changed);
        assert!(app.is_dirty(), "unsaved edits must remain intact");
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), 1, "external file must not overwrite dirty document");
        assert!(app.document().unwrap().composer.hitsounds().moments()[0].has_hit(&clap), "mapper's unsaved Clap hit must still be present");

        // Choose "Keep my edits": the edit goes onto the new version, and the notice goes away.
        app.keep_my_edits();
        for _ in 0..2000 {
            app.poll();
            if !app.doc_session.external_osu_changed {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.doc_session.external_osu_changed);
        assert!(app.is_dirty());
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), 2);
        assert!(app.document().unwrap().composer.hitsounds().moments()[0].has_hit(&clap));
        app.poll();
        assert!(!app.doc_session.external_osu_changed, "the version that was kept must not re-alert on subsequent polls");

        // External edit #2: add hitobject at 3000 ms -> alerts again.
        let updated2 = format!("{updated1}320,210,3000,1,0,0:0:0:0:\n");
        std::fs::write(&path, &updated2).unwrap();
        app.poll();
        assert!(app.doc_session.external_osu_changed);
        assert!(!app.jobs.busy);

        // Choose "Reload from disk": reloads cleanly and clears dirty state.
        app.reload_from_disk();
        assert!(app.jobs.busy);
        wait_busy(&mut app);

        assert!(!app.doc_session.external_osu_changed);
        assert!(!app.is_dirty());
        assert_eq!(app.shell.status, "Reloaded changes from disk");
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), 3);
    }

    fn edited_map(scratch: &Scratch) -> Application {
        let path = scratch.path("Artist - Song (Mapper) [Hard].osu");
        std::fs::write(&path, BASE_MAP).unwrap();

        let mut app = make_app(scratch);
        app.open_now(OpenSource::Map(path.clone()));
        wait_busy(&mut app);

        let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(0) };
        app.doc_session
            .document
            .as_mut()
            .unwrap()
            .composer
            .history
            .apply("Add hit", true, |hits| {
                hits.add_hit(dawsu_hitsounding::MomentId(0), clap);
                Ok::<_, ()>(())
            })
            .unwrap();
        assert!(app.is_dirty());

        app
    }

    #[test]
    fn t9_previous_generation_cannot_clean_reopened_map() {
        let scratch = Scratch::new("save-reopened");
        let mut app = edited_map(&scratch);
        app.save();
        app.doc_session.document_generation += 1;
        wait_busy(&mut app);
        assert!(app.is_dirty());
        assert_eq!(app.beatmap_save_revision(), 0);
        assert!(app.jobs.sweep.is_none());
    }

    #[test]
    fn t9_save_outcomes() {
        for case in ["clean", "gain", "settings", "keysound", "archive", "both", "combined", "failure", "stale", "wrong_path", "opening"] {
            let scratch = Scratch::new(&format!("save-{case}"));
            let mut app = edited_map(&scratch);
            if case == "settings" {
                app.doc_session.project = Some(project::Project::load(&scratch.path("projects"), None, &app.document().unwrap().path).unwrap());
            }
            app.save();
            // Intercept the real worker response before polling to exercise post-write failures.
            let mut response = app.jobs.jobs.take().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
            let JobResult::Save { job, result } = &mut response else { panic!("expected save") };
            let report = result.as_mut().unwrap();
            assert!(report.wrote_beatmap);
            if matches!(case, "gain" | "combined") {
                report.gain_recovery_warning = Some("gain failed".into());
            }
            if matches!(case, "keysound" | "both" | "combined") {
                job.keysound = Some((scratch.path("keys.dawsuks"), u64::MAX));
            }
            if matches!(case, "archive" | "both" | "combined") {
                app.recovery.restored_recovery = Some("missing".into());
            }
            match case {
                "settings" => {
                    let path = job.project.as_ref().unwrap().path();
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(path, b"external edit").unwrap();
                    job.settings.as_mut().unwrap().drum_map_json = Some("changed".into());
                }
                "failure" => *result = Err("write failed".into()),
                "stale" => {
                    app.doc_session.document.as_mut().unwrap().composer.apply("Newer edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 55));
                }
                "wrong_path" => job.path = scratch.path("other.osu"),
                "opening" => app.shell.pending_open = Some(scratch.path("next.osu")),
                _ => {}
            }
            let (send, recv) = std::sync::mpsc::channel();
            send.send(response).unwrap();
            app.jobs.jobs = Some(recv);
            let before = app.view_state_token();
            app.poll();
            assert_ne!(before, app.view_state_token(), "{case}");
            let early = matches!(case, "gain" | "settings" | "combined" | "failure" | "wrong_path");
            assert_eq!(app.is_dirty(), early || case == "stale", "dirty {case}");
            // Opening the next map drains the sweep synchronously.
            assert_eq!(app.jobs.sweep.is_some(), !early && case != "opening", "sweep {case}");
            if case == "stale" {
                assert_eq!(app.shell.status, "Saved the earlier revision. Newer edits are still open.");
            }
            if matches!(case, "stale" | "wrong_path" | "failure") {
                assert_eq!(app.beatmap_save_revision(), 0, "{case}");
                assert!(app.beatmap_save_outcome().is_none());
            } else {
                assert_eq!(app.beatmap_save_revision(), 1, "{case}");
                if matches!(case, "clean" | "opening") {
                    assert_eq!(app.beatmap_save_outcome(), Some(&BeatmapSaveOutcome::Clean("Saved with backup".into())));
                } else {
                    let Some(BeatmapSaveOutcome::Warning(message)) = app.beatmap_save_outcome() else { panic!("{case}") };
                    assert_eq!(Some(message), app.shell.error.as_ref());
                    assert!(message.contains("Difficulty saved."));
                    assert_eq!(message.contains("Keysound project was not saved"), matches!(case, "keysound" | "both" | "combined"));
                    assert_eq!(message.contains("Could not archive"), matches!(case, "archive" | "both" | "combined"));
                    assert_eq!(message.contains("gain failed"), matches!(case, "gain" | "combined"));
                    assert_eq!(message.contains("Saving session settings"), case == "settings");
                    let outcome = app.beatmap_save_outcome().cloned();
                    app.clear_error();
                    assert_eq!(app.beatmap_save_outcome(), outcome.as_ref());
                }
            }
            wait_busy(&mut app);
        }
    }

    #[test]
    fn saving_from_dawsu_does_not_trigger_external_osu_change() {
        let scratch = Scratch::new("live-osu-reload-own-save");
        let mut app = edited_map(&scratch);
        app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
        app.save();
        wait_busy(&mut app);

        assert!(!app.is_dirty());
        assert!(!app.doc_session.external_osu_changed);
        assert_eq!(app.shell.status, "Saved with backup");

        // Poll repeatedly after our own save: must NOT trigger reload or external_osu_changed.
        for _ in 0..5 {
            app.poll();
            assert!(!app.jobs.busy);
            assert!(!app.doc_session.external_osu_changed);
            assert_eq!(app.shell.status, "Saved with backup");
        }
    }

    #[test]
    fn live_reload_reconciles_selected_lanes_and_volume_scope() {
        let scratch = Scratch::new("live-osu-reload-lane-selection");
        let path = scratch.path("Artist - Song (Mapper) [Hard].osu");
        // Map with Normal HitNormal + custom index 2 HitClap (bits = 8, index = 2) at 1000 ms.
        let with_custom = concat!(
            "osu file format v14\n",
            "[General]\n",
            "Mode:0\n",
            "SampleSet:Normal\n",
            "[Metadata]\n",
            "Version:Hard\n",
            "[TimingPoints]\n",
            "0,500,4,1,0,100,1,0\n",
            "[HitObjects]\n",
            "256,192,1000,1,0,0:0:0:0:\n",
            "256,192,2000,1,8,0:0:2:0:\n",
        );
        std::fs::write(&path, with_custom).unwrap();

        let mut app = make_app(&scratch);
        app.open_now(OpenSource::Map(path.clone()));
        wait_busy(&mut app);
        app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);

        let normal = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(0) };
        let custom_clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(2) };
        let shown = app.document().unwrap().composer.lanes.clone();
        assert!(shown.contains(&normal) && shown.contains(&custom_clap), "{shown:?}");

        // Case 1: Two lanes selected; external reload removes custom_clap -> Normal survives and scope shrinks to Normal only.
        app.select_lane(std::slice::from_ref(&normal), crate::lane_selection::LaneClick::Plain, &shown);
        app.select_lane(std::slice::from_ref(&custom_clap), crate::lane_selection::LaneClick::Toggle, &shown);
        app.set_selection_volume_scope(crate::SelectionVolumeScope::SelectedLanes(app.selected_lane_slots())).unwrap();
        assert_eq!(app.selected_lanes().len(), 2);

        std::thread::sleep(Duration::from_millis(35));
        std::fs::write(&path, BASE_MAP).unwrap();
        app.poll();
        wait_busy(&mut app);

        assert_eq!(app.selected_lanes(), vec![normal.clone()], "surviving lane stays selected");
        assert_eq!(
            app.editor_view.selection_volume_scope,
            crate::SelectionVolumeScope::SelectedLanes(std::collections::BTreeSet::from([normal.clone()])),
            "vanished lane must be pruned from SelectedLanes scope"
        );

        // Case 2: Only custom_clap is selected; external reload removes custom_clap -> zero selected lanes, scope resets to SelectedHits.
        std::thread::sleep(Duration::from_millis(35));
        std::fs::write(&path, with_custom).unwrap();
        app.poll();
        wait_busy(&mut app);

        let shown = app.document().unwrap().composer.lanes.clone();
        app.select_lane(std::slice::from_ref(&custom_clap), crate::lane_selection::LaneClick::Plain, &shown);
        app.set_selection_volume_scope(crate::SelectionVolumeScope::SelectedLanes(app.selected_lane_slots())).unwrap();
        assert_eq!(app.selected_lanes(), vec![custom_clap.clone()]);

        std::thread::sleep(Duration::from_millis(35));
        std::fs::write(&path, BASE_MAP).unwrap();
        app.poll();
        wait_busy(&mut app);

        assert!(app.selected_lanes().is_empty(), "vanished lane must be cleared");
        assert_eq!(app.editor_view.selection_volume_scope, crate::SelectionVolumeScope::SelectedHits, "empty SelectedLanes scope must reset to SelectedHits");

        // Case 3: Hit-selection-only SelectedLanes (no header lanes selected) -> reload resets to SelectedHits.
        app.set_selection_volume_scope(crate::SelectionVolumeScope::SelectedLanes(std::collections::BTreeSet::from([normal.clone()]))).unwrap();
        assert!(app.selected_lanes().is_empty());
        assert!(matches!(app.editor_view.selection_volume_scope, crate::SelectionVolumeScope::SelectedLanes(_)));

        std::thread::sleep(Duration::from_millis(35));
        std::fs::write(&path, with_custom).unwrap();
        app.poll();
        wait_busy(&mut app);

        assert!(app.selected_lanes().is_empty());
        assert_eq!(
            app.editor_view.selection_volume_scope,
            crate::SelectionVolumeScope::SelectedHits,
            "hit-selection-only SelectedLanes must reset to SelectedHits on reload"
        );
    }
}

#[cfg(test)]
mod draw_paint_stroke_tests {
    use crate::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn paint_hits_on_lane_places_snapped_steps_skips_occupied_respects_volume_and_undoes_in_one_step() {
        let scratch = Scratch::new("paint-draw-stroke");
        let path = scratch.path("test.osu");
        // 120 BPM (500 ms per beat) => 1/4 beat step = 125 ms.
        // Existing circle at 1000 ms (normal-hitnormal at vol 100) and another at 1500 ms.
        std::fs::write(
            &path,
            "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n",
        )
        .unwrap();
        let mut app = Application::headless();
        app.request_open(path);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "open job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);

        let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(0) };
        // Ensure clap lane exists and pre-place one clap at 1250 ms at volume 90.
        let clap_row = {
            let c = &mut app.doc_session.document.as_mut().unwrap().composer;
            c.add(1250.0, clap.clone(), 90, 5.0);
            if !c.lanes.contains(&clap) {
                c.lanes.push(clap.clone());
            }
            c.lanes.iter().position(|l| l == &clap).unwrap()
        };
        let history_before = app.document().unwrap().composer.history.position();

        // Set 1/4 beat snap in Grid mode and insert_volume = 65.
        app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
        app.set_insert_volume(65);

        // Paint from 1000 ms to 1500 ms => steps 1000, 1125, 1250 (occupied), 1375, 1500.
        let placed = app.paint_hits_on_lane(clap_row, 1000.0, 1500.0);
        assert_eq!(placed, 4, "should place 4 new hits and skip occupied 1250 ms");

        let c = &app.document().unwrap().composer;
        assert_eq!(c.history.position(), history_before + 1, "entire painted stroke must be a single undo step");
        let mut clap_hits: Vec<(f64, i32)> =
            c.hitsounds().moments().iter().filter(|m| m.has_hit(&clap)).map(|m| (m.time().ms(), m.hit_volume(&clap))).collect();
        clap_hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(
            clap_hits,
            vec![
                (1000.0, 65),
                (1125.0, 65),
                (1250.0, 90), // pre-existing hit kept its volume
                (1375.0, 65),
                (1500.0, 65),
            ]
        );

        // Single undo removes all 4 painted hits and leaves only the pre-existing 1250 ms hit.
        app.doc_session.document.as_mut().unwrap().composer.undo();
        let after_undo: Vec<(f64, i32)> =
            app.document().unwrap().composer.hitsounds().moments().iter().filter(|m| m.has_hit(&clap)).map(|m| (m.time().ms(), m.hit_volume(&clap))).collect();
        assert_eq!(after_undo, vec![(1250.0, 90)]);

        // Objects snap mode paints only at object times (1000 ms and 1500 ms).
        app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Objects);
        app.set_insert_volume(72);
        let placed_obj = app.paint_hits_on_lane(clap_row, 990.0, 1510.0);
        assert_eq!(placed_obj, 2);
        let mut obj_hits: Vec<(f64, i32)> =
            app.document().unwrap().composer.hitsounds().moments().iter().filter(|m| m.has_hit(&clap)).map(|m| (m.time().ms(), m.hit_volume(&clap))).collect();
        obj_hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(obj_hits, vec![(1000.0, 72), (1250.0, 90), (1500.0, 72)]);

        // Undo objects stroke, then verify reverse drag and 512-step cap.
        app.doc_session.document.as_mut().unwrap().composer.undo();
        app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::GridRelative);
        app.set_insert_volume(55);
        // Dragging backwards across 100,000 ms (800 steps) must be capped at 512 steps.
        let placed_capped = app.paint_hits_on_lane(clap_row, 100_000.0, 0.0);
        assert!(placed_capped <= dawsu_editor_composer::MAX_PAINT_STROKE_STEPS, "placed {placed_capped} hits, exceeding cap");
        assert_eq!(placed_capped, dawsu_editor_composer::MAX_PAINT_STROKE_STEPS);
    }
}
