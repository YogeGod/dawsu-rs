// ------------------------------------------------------------ links: mixes, kept links, left-out moments

fn set_with_volumes(name: &str, members: &[(&str, i16, i32)]) -> String {
    let members = members
        .iter()
        .enumerate()
        .map(|(i, (lane, frame, volume))| SetMember {
            id: format!("aaaaaaaa-0000-4000-8000-{i:012}"),
            original_key: format!("BeatmapFile|{lane}"),
            lane: SetLane { source: SetSource::File, name: lane.to_string(), missing: false, kept: Kept::default() },
            slot: lane.trim_end_matches(".wav").to_string(),
            volume: *volume,
            audio: wav(*frame),
            kept: Kept::default(),
        })
        .collect();
    write_dawsuset(&SoundSet { id: SET_ID.into(), name: name.into(), members, library_id: None, kept: Kept::default() }).unwrap()
}

fn sounds_at(app: &Application, moment: usize) -> Vec<(String, i32)> {
    let m = app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(moment));
    m.hits().map(|l| (crate::lane_name(l), m.hit_volume(l))).collect()
}

#[test]
fn a_set_saved_as_a_mix_reopens_with_its_sounds_and_a_link_whose_hits_changed_is_kept_until_they_come_back() {
    let f = fixture("links-mixed");
    std::fs::write(&f.set, set_with_volumes("Kick and clap", &[("drum-hitnormal.wav", 8000, 60), ("drum-hitclap.wav", 4000, 30)])).unwrap();
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    // The set's copies are mix sources: they stay in dawsu!'s data folder.
    assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap3.wav", "drum-hitnormal3.wav"], "the hitnormal and clap merged at one index");
    // Saving again with nothing changed writes no project record and keeps no new backup.
    let (project, backups) = (project_bytes(&f), walk(&f.scratch.path("projects")).len());
    save(&mut app, &f);
    assert_eq!((project_bytes(&f), walk(&f.scratch.path("projects")).len()), (project, backups));
    let reopened = reopen(&f);
    assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
    assert_eq!(sounds_at(&reopened, 0), [("drum-hitnormal2".to_string(), 60), ("drum-hitclap2".to_string(), 30)]);
    // A copied sample changed (its kept copy in dawsu!'s data folder): gain recovery can't put
    // the sounds back, so neither can the link.
    let clap = reopened.document().unwrap().pending.get("drum-hitclap2.wav").unwrap().path.clone();
    let original = std::fs::read(&clap).unwrap();
    std::fs::write(&clap, wav(1)).unwrap();
    let mut changed = reopen(&f);
    assert!(links(&changed).is_empty());
    assert!(changed.shell.warnings.iter().any(|w| w.contains("Link not restored")), "{:?}", changed.shell.warnings);
    // The next Save must preserve the link and its source recovery record together.
    let before = project_bytes(&f);
    changed.save_with_backups(f.scratch.path("backups"));
    wait(&mut changed);
    assert!(changed.shell.error.as_deref().is_some_and(|e| e.contains("protect editable hits")));
    assert_eq!(project_bytes(&f), before);
    let record = serde_json::to_value(changed.doc_session.project.as_ref().unwrap().settings.sound_sets.as_ref().unwrap()).unwrap();
    assert_eq!(record["current"]["placements"].as_array().map(Vec::len), Some(1), "{record}");
    assert!(reopen(&f).shell.warnings.iter().any(|w| w.contains("Link not restored")), "still named on the next open");
    std::fs::write(&clap, original).unwrap();
    let recovered = reopen(&f);
    assert_eq!(links(&recovered), links(&reopened));
    assert_eq!(sounds_at(&recovered, 0), sounds_at(&reopened, 0));
}

#[test]
fn a_set_saved_only_as_mix_sources_is_reused_after_reopen() {
    let f = fixture("links-mixed-reuse");
    std::fs::write(&f.set, set_with_volumes("Kick and clap", &[("drum-hitnormal.wav", 8000, 60), ("drum-hitclap.wav", 4000, 30)])).unwrap();
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap3.wav", "drum-hitnormal3.wav"]);
    let mut reopened = reopen(&f);
    settle(&mut reopened);
    let id = reopened.document().unwrap().composer.hitsounds().placements()[0].id;
    reopened.set_sound_set_placement_gain(id, 50).unwrap();
    assert!(reopened.shell.error.is_none(), "{:?}", reopened.shell.error);
    let names: Vec<_> = sounds_at(&reopened, 0).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["drum-hitnormal2", "drum-hitclap2"], "the kept copies are reused, not copied again");
    assert_eq!(reopened.document().unwrap().pending.files().count(), 2);
}

#[test]
fn a_set_written_natively_saves_no_gain_recovery() {
    let f = fixture("links-native-no-recovery");
    // At the map's own volume, so no hit has a volume of its own either.
    std::fs::write(&f.set, set_text_at("Kick and clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)], 70)).unwrap();
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    let bytes = std::fs::read(&f.map).unwrap();
    let settings = &app.doc_session.project.as_ref().unwrap().settings;
    assert!(!settings.gain_recovery.as_ref().is_some_and(|r| r.has_authored_for(&bytes)), "nothing to recover");
    assert!(settings.sound_sets.as_ref().is_some_and(|l| !l.is_empty()));
}

#[test]
fn without_a_project_a_placement_is_refused_by_name() {
    // On the circle, and beside every object.
    for time in [1000.0, 1500.0] {
        let f = fixture("links-no-project");
        let mut app = app(&f);
        let map = open(&mut app, &f.map);
        app.seek(time);
        app.place_sound_set_file(&map, &f.set).unwrap();
        app.doc_session.project = None;
        app.save_with_backups(f.scratch.path("backups"));
        wait(&mut app);
        let error = app.shell.error.as_deref();
        assert!(error.is_some_and(|e| e.contains("Saved hit links need a writable editor project")), "at {time} ms: {error:?}");
        assert_eq!(std::fs::read(&f.map).unwrap(), MAP, "at {time} ms");
    }
}

/// A circle and a slider, with a green line 3 ms after the slider's tail: it sits inside the
/// 6 ms a green line for the tail would need (ADR 0042 point 4).
const CROWDED_TAIL_MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n2505,-100,4,1,0,70,0,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n100,100,2000,2,0,L|200:100,1,140\r\n";

/// HS mode; a set placed on a slider tail that also has a soft clap. Beside the set's drum
/// sounds that needs a mix with an index of its own, and the green line for it has no room
/// before the next timing line, so Save leaves the tail out (F052).
fn left_out_placement(name: &str) -> (Fixture, Application, Vec<(String, i32)>) {
    let f = fixture(name);
    std::fs::write(&f.map, CROWDED_TAIL_MAP).unwrap();
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.set_hs_mode(true);
    let tail = app
        .document()
        .unwrap()
        .composer
        .hitsounds()
        .moments()
        .iter()
        .position(|m| matches!(m.place(), dawsu_hitsounding::Place::SliderNode { node: 1, .. }))
        .unwrap();
    let time = app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(tail)).time().ms();
    app.seek(time);
    app.place_sound_set_file(&map, &f.set).unwrap();
    assert_eq!(app.document().unwrap().composer.hitsounds().placements()[0].moment.0, tail);
    app.doc_session.document.as_mut().unwrap().composer.apply("Soft clap", |h| {
        h.add_hit(dawsu_hitsounding::MomentId(tail), skin_lane("soft-hitclap"));
    });
    let drawn = sounds_at(&app, tail);
    save(&mut app, &f);
    assert!(!app.document().unwrap().left_out.is_empty(), "the tail is left out");
    (f, app, drawn)
}

#[test]
fn a_placement_on_a_moment_save_leaves_out_comes_back_with_the_moment() {
    let (f, app, drawn) = left_out_placement("links-left-out");
    let tail = app.document().unwrap().composer.hitsounds().placements()[0].moment.0;
    let reopened = reopen(&f);
    assert_eq!(sounds_at(&reopened, tail), drawn);
    assert_eq!(links(&reopened), [(tail, SET_ID.to_string())], "{:?}", reopened.shell.warnings);
}

#[test]
fn a_recovery_copy_after_a_save_that_left_the_placement_out_restores_the_drawn_link() {
    let (f, mut app, drawn) = left_out_placement("links-left-out-recovery");
    let tail = app.document().unwrap().composer.hitsounds().placements()[0].moment.0;
    app.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 33));
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let copy: serde_json::Value =
        serde_json::from_slice(&std::fs::read(crate::recovery::pending_path(&f.scratch.path("data"), &offer.id).unwrap()).unwrap()).unwrap();
    assert!(copy["checkpoint"]["last_save"]["drawn"]["placements"].as_array().is_some_and(|p| p.len() == 1), "the drawn hits carry the link");
    let mut restored = Application::with_data_root(f.scratch.path("data"));
    restored.shell.error = None;
    restored.playback.audio = None;
    restored.doc_session.project_root = app.doc_session.project_root.clone();
    restored.shell.preferences.default_samples = app.shell.preferences.default_samples.clone();
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    restored.command("undo");
    // A recovery copy keeps no volumes of single hits, so only the sounds are compared.
    let names = |sounds: Vec<(String, i32)>| sounds.into_iter().map(|s| s.0).collect::<Vec<_>>();
    assert_eq!(names(sounds_at(&restored, tail)), names(drawn), "undo returns to the hits as drawn at that Save");
    assert_eq!(links(&restored), [(tail, SET_ID.to_string())]);
}

#[test]
fn a_failed_record_write_names_every_record_it_held() {
    assert_eq!(crate::unfinished_record(true, false, false), "Gain recovery could not be finalized.");
    assert_eq!(crate::unfinished_record(false, true, false), "Left-out moments could not be recorded.");
    assert_eq!(crate::unfinished_record(true, true, false), "Gain recovery and left-out moments could not be recorded.");
    assert_eq!(crate::unfinished_record(false, false, true), "Saved hit links could not be recorded.");
    assert_eq!(crate::unfinished_record(true, true, true), "Gain recovery, left-out moments and saved hit links could not be recorded.");
}

#[test]
fn a_set_mixed_at_one_volume_reopens_with_its_sounds_and_link() {
    let f = fixture("links-mixed-one-volume");
    // Claps from two banks at the map's volume: one object can't play both, so Save mixes them.
    std::fs::write(&f.set, set_text_at("Claps", &[("drum-hitclap.wav", 4000), ("soft-hitclap.wav", 3000)], 70)).unwrap();
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    let placed = sounds_at(&app, 0);
    assert!(!app.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).has_hit_volume_overrides());
    let before = mapset_files(&f);
    save(&mut app, &f);
    assert_eq!(mapset_files(&f).len(), before.len() + 2, "a hitnormal and one clap file: {:?}", mapset_files(&f));
    let reopened = reopen(&f);
    assert_eq!(sounds_at(&reopened, 0), placed, "{:?}", reopened.shell.warnings);
    assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
}

#[test]
fn a_kept_link_never_lands_on_another_object_that_now_has_its_ordinal() {
    for hit_changed in [false, true] {
        let f = placed_then_changed("links-kept-ordinal", None);
        // Another program puts a circle playing the set's sounds before it.
        let text = String::from_utf8(std::fs::read(&f.map).unwrap()).unwrap();
        let own = "256,192,1000,1,8,3:0:2:60:";
        assert!(text.contains(own), "{text}");
        let now = if hit_changed { "256,192,1000,1,0,2:0:0:60:" } else { own };
        std::fs::write(&f.map, text.replace(own, &format!("256,192,500,1,8,3:0:2:60:\n{now}"))).unwrap();
        let on_its_own_hit = |app: &Application| {
            let hits = app.document().unwrap().composer.hitsounds();
            hits.placements().iter().map(|p| hits.moment(p.moment).time().ms()).collect::<Vec<_>>()
        };
        let mut changed = reopen(&f);
        assert_eq!(on_its_own_hit(&changed), if hit_changed { vec![] } else { vec![1000.0] });
        changed.doc_session.document.as_mut().unwrap().composer.apply("Edit", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 59));
        save(&mut changed, &f);
        assert_eq!(on_its_own_hit(&reopen(&f)), if hit_changed { vec![] } else { vec![1000.0] });
    }
}

// ------------------------------------------------------------ step 3: update, keep, gain, reset, unlink

fn library_set(f: &Fixture) -> PathBuf {
    f.scratch.path("library").join(LIBRARY_FOLDER).join("Kick and clap.dawsuset")
}

/// Places the fixture's set on the circle, saves, and changes the library's copy to `text`.
fn placed_then_changed(name: &str, text: Option<String>) -> Fixture {
    let f = fixture(name);
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    if let Some(text) = text {
        std::fs::write(library_set(&f), text).unwrap();
    }
    f
}

fn louder() -> String {
    set_text_at("Kick and clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)], 80)
}

/// Waits for the open-time check, which waits for the library index's background read.
fn settle(app: &mut Application) {
    until(app, "the library index", |app| !app.save_export.sound_set_check_pending);
}

fn prompt(app: &mut Application) -> Option<(String, usize)> {
    settle(app);
    app.sound_set_prompts().first().map(|p| (p.name.clone(), p.placements))
}

#[test]
fn an_older_version_asks_on_open_and_update_re_renders_every_placement_as_one_undo_step() {
    let f = placed_then_changed("update-volumes", Some(louder()));
    let files = mapset_files(&f);
    let mut app = reopen(&f);
    assert_eq!(prompt(&mut app), Some(("Kick and clap".to_string(), 1)));
    assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [60, 60], "nothing changes before Update");
    let at = app.document().unwrap().composer.history.position();
    app.answer_sound_set_prompt(SET_ID, true).unwrap();
    assert!(app.sound_set_prompts().is_empty());
    assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [80, 80]);
    let composer = &app.document().unwrap().composer;
    assert_eq!(composer.history.position(), at + 1);
    assert_eq!(composer.history.steps().last().copied(), Some("Update saved hit Kick and clap"));
    assert_eq!(mapset_files(&f), files, "only volumes changed: the snapshot is reused");
    app.command("undo");
    assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [60, 60], "undo takes the update back");
    app.command("redo");
    save(&mut app, &f);
    let mut reopened = reopen(&f);
    assert_eq!(prompt(&mut reopened), None, "the saved placement uses the new version");
    assert_eq!(sounds_at(&reopened, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [80, 80]);
    let digest = sha256_hex(&std::fs::read(library_set(&f)).unwrap());
    assert_eq!(reopened.document().unwrap().composer.hitsounds().placements()[0].set_digest, digest);
}

#[test]
fn blocked_project_cannot_keep_a_library_update_from_the_fallback_view() {
    let f = placed_then_changed("blocked-update", Some(louder()));
    let mut app = reopen(&f);
    assert!(prompt(&mut app).is_some());
    let before = project_bytes(&f);
    app.doc_session.document.as_mut().unwrap().project_save_block = Some("Restore the missing sample".into());
    let result = app.answer_sound_set_prompt(SET_ID, false);
    assert_eq!(project_bytes(&f), before);
    assert!(result.is_err());
    app.ask_about_set_versions();
    assert_eq!(prompt(&mut app), None);
    assert!(app.session_settings(None, None, None, None).is_none());
    assert_eq!(project_bytes(&f), before);
    assert!(prompt(&mut reopen(&f)).is_some());
}

#[test]
fn keep_then_reopen_asks_again_only_for_a_newer_version() {
    let f = placed_then_changed("update-keep", Some(louder()));
    let (files, osu) = (mapset_files(&f), std::fs::read(&f.map).unwrap());
    let mut app = reopen(&f);
    assert!(prompt(&mut app).is_some());
    app.poll();
    let version = app.document().unwrap().composer.history.version();
    app.answer_sound_set_prompt(SET_ID, false).unwrap();
    app.poll();
    assert_eq!(app.document().unwrap().composer.history.version(), version, "Keep leaves the document alone");
    assert!(app.sound_set_prompts().is_empty());
    assert!(!app.is_dirty(), "Keep is no edit");
    assert_eq!((mapset_files(&f), std::fs::read(&f.map).unwrap()), (files.clone(), osu), "Keep writes no mapset file");
    assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [60, 60]);
    drop(app);
    let mut again = reopen(&f);
    assert_eq!(prompt(&mut again), None, "the kept version doesn't ask again");
    // A Save that rewrites the difficulty keeps the choice too.
    let osu = std::fs::read(&f.map).unwrap();
    again.doc_session.document.as_mut().unwrap().composer.apply("Edit", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 59));
    save(&mut again, &f);
    assert_ne!(std::fs::read(&f.map).unwrap(), osu);
    assert_eq!(prompt(&mut reopen(&f)), None);
    std::fs::write(library_set(&f), set_text_at("Kick and clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)], 90)).unwrap();
    assert_eq!(prompt(&mut reopen(&f)), Some(("Kick and clap".to_string(), 1)), "a newer version asks again");
}

#[test]
fn changed_audio_gets_a_new_index_and_no_file_is_overwritten() {
    let f = placed_then_changed("update-audio", Some(set_text("Kick and clap", &[("drum-hitnormal.wav", 9000), ("drum-hitclap.wav", 4000)])));
    let mut app = reopen(&f);
    assert_eq!(prompt(&mut app), Some(("Kick and clap".to_string(), 1)));
    assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "drum-hitnormal2.wav"], "nothing is written before Update");
    app.answer_sound_set_prompt(SET_ID, true).unwrap();
    assert_eq!(
        editor_files(&app, &f),
        ["a.osu", "drum-hitclap2.wav", "drum-hitclap3.wav", "drum-hitnormal2.wav", "drum-hitnormal3.wav"],
        "the whole set at a new index"
    );
    assert_eq!(mapset_files(&f), ["a.osu", "drum-hitclap2.wav", "drum-hitnormal2.wav"], "nothing is written before Save");
    assert_eq!(std::fs::read(f.map.with_file_name("drum-hitnormal2.wav")).unwrap(), wav(8000), "the old file stays as it was");
    assert_eq!(bytes_of(&app, &f, "drum-hitnormal3.wav"), wav(9000));
    assert_eq!(sounds_at(&app, 0).iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["drum-hitnormal3", "drum-hitclap3"], "the hits moved to the new files");
    // Playback finds the new files.
    let sounds = app.scheduled_sounds(app.document().unwrap());
    assert_eq!(sounds.iter().filter(|s| s.at_ms == 1000.0).count(), 2);
    save(&mut app, &f);
    let mut reopened = reopen(&f);
    assert_eq!(prompt(&mut reopened), None);
    assert_eq!(links(&reopened), [(0, SET_ID.to_string())]);
}

#[test]
fn a_set_not_in_the_library_is_frozen_listed_by_id_and_can_still_be_unlinked() {
    let f = placed_then_changed("update-missing", None);
    std::fs::remove_file(library_set(&f)).unwrap();
    let mut app = reopen(&f);
    assert_eq!(prompt(&mut app), None, "a missing set never asks");
    let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
    let view = app.sound_set_placement(id).unwrap();
    assert_eq!((view.name.as_deref(), view.set_id.as_str(), view.frozen.as_deref(), view.edited, view.sounds), (None, SET_ID, Some("Not in library"), 0, 2));
    let version = app.document().unwrap().composer.history.version();
    assert!(app.set_sound_set_placement_gain(id, 50).unwrap_err().contains("Not in library"));
    assert!(app.update_sound_set(SET_ID).is_err());
    assert_eq!(app.document().unwrap().composer.history.version(), version, "frozen: nothing changes");
    let library = listed(&app);
    assert_eq!(
        library.sets.iter().map(|s| (s.id.as_str(), s.name.as_str(), s.in_map, s.missing)).collect::<Vec<_>>(),
        [(SET_ID, "", true, true)],
        "listed in this map by its id, never as its name"
    );
    app.unlink_sound_set_placement(id).unwrap();
    assert!(links(&app).is_empty());
    assert_eq!(sounds_at(&app, 0).len(), 2, "the hits stay");
}

#[test]
fn set_volume_and_reset_edits_each_take_one_undo_step_and_keep_through_save() {
    let f = placed_then_changed("placement-gain", None);
    let mut app = reopen(&f);
    let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
    assert_eq!(app.sound_set_placement(id).unwrap().frozen, None);
    app.set_sound_set_placement_gain(id, 50).unwrap();
    assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [30, 30]);
    let clap = app.document().unwrap().composer.hitsounds().placements()[0].applied[1].lane.clone();
    app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &clap, 90));
    let view = app.sound_set_placement(id).unwrap();
    assert_eq!((view.edited, view.sounds, view.gain), (1, 2, 50));
    let at = app.document().unwrap().composer.history.position();
    app.reset_sound_set_placement(id).unwrap();
    assert_eq!(app.document().unwrap().composer.history.position(), at + 1);
    assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [30, 30]);
    save(&mut app, &f);
    let reopened = reopen(&f);
    let p = &reopened.document().unwrap().composer.hitsounds().placements()[0];
    assert_eq!((p.gain, p.applied.iter().map(|a| a.volume).collect::<Vec<_>>()), (50, vec![30, 30]));
}

#[test]
fn a_set_saved_as_a_mix_reopens_unedited_and_updates() {
    let f = fixture("update-mixed");
    std::fs::write(&f.set, set_with_volumes("Kick and clap", &[("drum-hitnormal.wav", 8000, 60), ("drum-hitclap.wav", 4000, 30)])).unwrap();
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    std::fs::write(library_set(&f), set_with_volumes("Kick and clap", &[("drum-hitnormal.wav", 8000, 70), ("drum-hitclap.wav", 4000, 40)])).unwrap();
    let mut app = reopen(&f);
    let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
    assert_eq!(app.sound_set_placement(id).unwrap().edited, 0, "the mix reopens as placed");
    assert_eq!(prompt(&mut app), Some(("Kick and clap".to_string(), 1)));
    app.answer_sound_set_prompt(SET_ID, true).unwrap();
    assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [70, 40]);
}

// ------------------------------------------------------------ step 3 review fixes

fn lane_of(name: &str) -> SampleIdentity {
    dawsu_hitsounding::rules::read_sample_file_name(name).unwrap()
}

#[test]
fn d6b_the_moved_hitnormal_is_recorded_survives_a_recovery_copy_and_moves_with_an_update_to_a_new_index() {
    let f = additions_fixture("d6b-update");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    let p = app.document().unwrap().composer.hitsounds().placements()[0].clone();
    assert!(p.applied.iter().any(|a| a.member_id == MOMENT_HITNORMAL && a.lane == lane_of("soft-hitnormal2.wav") && a.added), "{:?}", p.applied);
    // A recovery copy carries the recorded hitnormal.
    let restored = restored_from_recovery(&mut app, &f);
    assert_eq!(restored.document().unwrap().composer.hitsounds().placements()[0].applied, p.applied);
    // New audio in the library: the set and its moved hitnormal go to index 3 together.
    save(&mut app, &f);
    std::fs::write(f.scratch.path("library").join(LIBRARY_FOLDER).join("Clap.dawsuset"), set_text_at("Clap", &[("drum-hitclap.wav", 4100)], 70)).unwrap();
    let mut app = reopen(&f);
    assert_eq!(prompt(&mut app), Some(("Clap".to_string(), 1)));
    let at = app.document().unwrap().composer.history.position();
    app.answer_sound_set_prompt(SET_ID, true).unwrap();
    assert_eq!(app.document().unwrap().composer.history.position(), at + 1, "one undo step");
    assert_eq!(editor_files(&app, &f), ["a.osu", "drum-hitclap2.wav", "drum-hitclap3.wav", "soft-hitnormal.wav", "soft-hitnormal2.wav", "soft-hitnormal3.wav"]);
    assert_eq!(bytes_of(&app, &f, "soft-hitnormal3.wav"), wav(500));
    assert_eq!(sounds_at(&app, 0), [("soft-hitnormal3".to_string(), 70), ("drum-hitclap3".to_string(), 70)], "the object still saves as plain hitsounds");
}

#[test]
fn a_volume_below_5_percent_is_refused() {
    let f = placed_then_changed("gain-floor", None);
    let mut app = reopen(&f);
    settle(&mut app);
    let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
    let version = app.document().unwrap().composer.history.version();
    assert_eq!(app.set_sound_set_placement_gain(id, 4).unwrap_err(), "Volume must be at least 5%.");
    assert_eq!(app.document().unwrap().composer.history.version(), version);
    app.set_sound_set_placement_gain(id, 5).unwrap();
    assert_eq!(sounds_at(&app, 0).iter().map(|s| s.1).collect::<Vec<_>>(), [5, 5], "60% of 5 is 3, played at 5");
    assert_eq!(app.shell.status, "Kick and clap set to 5%.");
}

#[test]
fn the_question_stays_until_update_succeeds() {
    let f = placed_then_changed("update-fails", Some(louder()));
    let mut app = reopen(&f);
    assert!(prompt(&mut app).is_some());
    std::fs::write(library_set(&f), "not a set").unwrap();
    assert!(app.answer_sound_set_prompt(SET_ID, true).is_err());
    assert_eq!(app.sound_set_prompts().len(), 1, "still asked");
}

#[test]
fn the_question_names_edited_sounds_that_keep_their_own_files() {
    let f = placed_then_changed("update-edited", None);
    let mut app = reopen(&f);
    let clap = lane_of("drum-hitclap2.wav");
    app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &clap, 20));
    save(&mut app, &f);
    std::fs::write(library_set(&f), louder()).unwrap();
    let mut volumes = reopen(&f);
    settle(&mut volumes);
    assert_eq!(volumes.sound_set_prompts()[0].edited_keep_files, 0, "the same files: nothing to say");
    std::fs::write(library_set(&f), set_text("Kick and clap", &[("drum-hitnormal.wav", 9000), ("drum-hitclap.wav", 4000)])).unwrap();
    let mut audio = reopen(&f);
    settle(&mut audio);
    assert_eq!(audio.sound_set_prompts()[0].edited_keep_files, 1);
}

#[test]
fn set_volume_that_copies_the_set_again_moves_every_placement() {
    let f = fixture("gain-moves-all");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    app.seek(1500.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    // The snapshot's clap file is changed by another program, so it can't be used.
    std::fs::write(f.map.with_file_name("drum-hitclap2.wav"), wav(1)).unwrap();
    let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
    settle(&mut app);
    let at = app.document().unwrap().composer.history.position();
    app.set_sound_set_placement_gain(id, 50).unwrap();
    assert_eq!(app.document().unwrap().composer.history.position(), at + 1);
    let hits = app.document().unwrap().composer.hitsounds();
    for p in hits.placements() {
        assert!(hits.moment(p.moment).has_hit(&lane_of("drum-hitclap3.wav")), "every placement plays the new files");
    }
    assert_eq!(hits.placements().iter().map(|p| p.gain).collect::<Vec<_>>(), [50, 100]);
}

#[test]
fn a_set_is_called_missing_only_when_it_is() {
    let f = placed_then_changed("not-missing", None);
    let mut app = reopen(&f);
    settle(&mut app);
    let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
    app.shell.preferences.hitsound_library = None;
    assert_eq!(app.sound_set_placement(id).unwrap().frozen.as_deref(), Some("Choose the hitsound library folder."));
    app.shell.preferences.hitsound_library = Some(f.scratch.path("library"));
    std::fs::write(f.scratch.path("library").join(LIBRARY_FOLDER).join("broken.dawsuset"), "{}").unwrap();
    std::fs::remove_file(library_set(&f)).unwrap();
    listed(&app);
    assert_eq!(app.sound_set_placement(id).unwrap().frozen.as_deref(), Some("Could not read broken.dawsuset."));
}

// ------------------------------------------------------------ step 3 re-review fixes

fn clap_library_file(f: &Fixture) -> PathBuf {
    f.scratch.path("library").join(LIBRARY_FOLDER).join("Clap.dawsuset")
}

#[test]
fn an_update_keeps_a_hand_edited_moved_hitnormal_and_says_so() {
    let f = additions_fixture("update-own-hitnormal");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    let moved = lane_of("soft-hitnormal2.wav");
    app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &moved, 40));
    std::fs::write(clap_library_file(&f), set_text_at("Clap", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)], 70)).unwrap();
    listed(&app);
    app.update_sound_set(SET_ID).unwrap();
    let sounds = sounds_at(&app, 0);
    assert!(sounds.contains(&("soft-hitnormal2".to_string(), 40)), "{sounds:?}");
    assert!(!sounds.iter().any(|s| s.0.starts_with("drum-hitnormal")), "{sounds:?}");
    assert!(app.shell.status.contains("Kept your own hitnormal at 00:01.000."), "{}", app.shell.status);
}

#[test]
fn an_update_gives_moved_hitnormals_with_different_sounds_in_one_bank_their_own_files() {
    let f = additions_fixture("update-two-hitnormals");
    std::fs::write(
        &f.map,
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,2,1,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:5:0:\n",
    )
    .unwrap();
    std::fs::write(f.map.with_file_name("soft-hitnormal5.wav"), wav(600)).unwrap();
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    app.seek(1500.0);
    listed(&app);
    app.place_sound_set_file(&map, &f.set).unwrap();
    assert_eq!(app.document().unwrap().composer.hitsounds().placements().len(), 2);
    std::fs::write(clap_library_file(&f), set_text_at("Clap", &[("drum-hitclap.wav", 4100)], 70)).unwrap();
    listed(&app);
    app.update_sound_set(SET_ID).unwrap();
    let hits = app.document().unwrap().composer.hitsounds();
    let normals: Vec<String> = hits
        .placements()
        .iter()
        .map(|p| {
            let a = p.applied.iter().find(|a| a.member_id == MOMENT_HITNORMAL).unwrap();
            assert!(hits.moment(p.moment).has_hit(&a.lane));
            crate::lane_name(&a.lane)
        })
        .collect();
    assert_ne!(normals[0], normals[1], "{normals:?}");
    for (name, frame) in normals.iter().zip([500, 600]) {
        assert_eq!(bytes_of(&app, &f, &format!("{name}.wav")), wav(frame), "{name}");
    }
}

#[test]
fn saving_a_selection_leaves_silent_sounds_out() {
    let (f, mut app, map) = selection_fixture("save-set-silent");
    let whistle = skin_lane("soft-hitwhistle");
    app.doc_session.document.as_mut().unwrap().composer.apply("Silence", |h| h.set_hit_volume(dawsu_hitsounding::MomentId(0), &whistle, 0));
    app.save_sound_set_from_selection(&map, "Quiet").unwrap();
    assert_eq!(saved(&f, "Quiet").members.len(), 2);
    assert!(app.shell.status.ends_with("Left out 1 silent sound."), "{}", app.shell.status);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.apply("Silence all", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 0));
    assert!(matches!(app.save_sound_set_from_selection(&map, "Nothing"), Err(SaveSetError::Refused(why)) if why.contains("silent")));
}

#[test]
fn the_question_key_changes_on_open_but_not_on_save() {
    let f = fixture("prompt-open-key");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    let first = app.sound_set_prompt_open();
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    save(&mut app, &f);
    assert_eq!(app.sound_set_prompt_open(), first, "Save is no new open");
    open(&mut app, &f.map);
    assert_ne!(app.sound_set_prompt_open(), first);
}

#[test]
fn placing_waits_for_the_library_to_be_read() {
    let f = fixture("place-reading");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    let folder = f.scratch.path("library").join(LIBRARY_FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::copy(&f.set, folder.join("Kick and clap.dawsuset")).unwrap();
    app.seek(1000.0);
    assert_eq!(app.place_library_sound_set(&map, SET_ID).unwrap_err(), "Still reading the saved hits. Try again.");
    listed(&app);
    app.place_library_sound_set(&map, SET_ID).unwrap();
}

#[test]
fn placing_a_saved_hit_twice_at_the_same_time_says_so() {
    let f = fixture("place-twice");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    write_library_set(&f, "Kick and clap.dawsuset", SET_ID, "Kick and clap", 2);
    listed(&app);
    app.seek(1000.0);
    let steps = |app: &Application| app.document().unwrap().composer.history.position();
    let before = steps(&app);
    app.place_library_sound_set(&map, SET_ID).unwrap();
    assert_eq!(app.place_library_sound_set(&map, SET_ID), Err("\"Kick and clap\" is already placed here.".to_string()));
    assert_eq!(steps(&app), before + 1, "one step to undo");
}

#[test]
fn a_second_copy_still_being_read_keeps_the_set_unsure() {
    let f = placed_then_changed("duplicate-reading", None);
    let mut app = reopen(&f);
    settle(&mut app);
    let id = app.document().unwrap().composer.hitsounds().placements()[0].id;
    assert_eq!(app.sound_set_placement(id).unwrap().frozen, None);
    std::fs::copy(library_set(&f), f.scratch.path("library").join(LIBRARY_FOLDER).join("copy.dawsuset")).unwrap();
    assert_eq!(app.sound_set_placement(id).unwrap().frozen.as_deref(), Some("Still reading the saved hits."));
}

#[test]
fn set_volume_that_copies_the_set_again_leaves_placements_kept_on_an_older_version() {
    let f = fixture("gain-leaves-kept");
    let mut app = app(&f);
    let map = open(&mut app, &f.map);
    app.seek(1000.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    app.seek(1500.0);
    app.place_sound_set_file(&map, &f.set).unwrap();
    let placements = app.document().unwrap().composer.hitsounds().placements().to_vec();
    let kept = placements[1].clone();
    let hits: Vec<_> = kept.applied.iter().map(|a| (a.member_id.clone(), a.lane.clone(), a.volume)).collect();
    app.doc_session.document.as_mut().unwrap().composer.apply("Older", |h| {
        h.update_placement(kept.id, "an older version", kept.gain, &hits);
    });
    std::fs::write(f.map.with_file_name("drum-hitclap2.wav"), wav(1)).unwrap();
    settle(&mut app);
    app.set_sound_set_placement_gain(placements[0].id, 50).unwrap();
    let hits = app.document().unwrap().composer.hitsounds();
    let older = hits.placements().iter().find(|p| p.id == kept.id).unwrap();
    assert!(hits.moment(older.moment).has_hit(&lane_of("drum-hitclap2.wav")), "the kept placement stays on its files");
    assert_eq!(older.set_digest, "an older version");
}
