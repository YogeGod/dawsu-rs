use super::*;

#[test]
fn close_waits_at_most_the_limit_and_the_cleanup_keeps_the_mapset_marked_open() {
    let scratch = Scratch::new("sweep-slow-close");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    unused_file(&app, &folder);
    fn slow(path: &Path) {
        if path.to_string_lossy().contains("sweep-slow-close") {
            std::thread::sleep(Duration::from_millis(1500));
        }
    }
    app.jobs.sweep_wait = Duration::from_millis(100);
    let _turn = sweep::HOOK_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *sweep::BEFORE_MOVE.lock().unwrap() = Some(slow);
    let started = Instant::now();
    app.close_document();
    assert!(started.elapsed() < Duration::from_millis(1000), "{:?}", started.elapsed());
    assert!(app.shell.status.contains("Unused sample cleanup is still finishing in the background"), "{}", app.shell.status);
    let other = pending::Presence::enter(&app.shell.data_root, &folder.canonicalize().unwrap()).unwrap();
    assert!(other.others_live(), "the cleanup keeps the mapset marked open");
    drop(other);
    let again = Instant::now();
    app.poll_sweep(true);
    assert!(again.elapsed() < Duration::from_millis(50), "a job already given up on is not waited for again: {:?}", again.elapsed());
    finish_sweep(&mut app);
    *sweep::BEFORE_MOVE.lock().unwrap() = None;
    assert!(!folder.join("normal-hitclap7.wav").exists(), "it still finishes");
    assert!(!app.shell.status.contains("still finishing"), "{}", app.shell.status);
    let probe = pending::Presence::enter(&app.shell.data_root, &folder.canonicalize().unwrap()).unwrap();
    assert!(!probe.others_live(), "and the mapset is free again");
}

#[test]
fn a_file_waiting_to_leave_stays_when_open_stops_waiting_for_the_cleanup() {
    let scratch = Scratch::new("sweep-slow-open");
    let (mut app, map, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    fn slow(path: &Path) {
        if path.to_string_lossy().contains("sweep-slow-open") {
            std::thread::sleep(Duration::from_millis(1000));
        }
    }
    // A mix plays layer 2 now, so this Save's cleanup moves it out; the map opens right after.
    mix_with_skin(&mut app);
    app.request_open(map);
    app.jobs.sweep_wait = Duration::from_millis(100);
    let _turn = sweep::HOOK_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *sweep::BEFORE_MOVE.lock().unwrap() = Some(slow);
    let opens = app.doc_session.opens;
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(app.doc_session.opens, opens + 1, "opened while the cleanup still ran");
    assert!(app.jobs.sweep.is_some(), "the job is still running");
    assert!(app.shell.status.contains("Unused sample cleanup is still finishing in the background"), "{}", app.shell.status);
    finish_sweep(&mut app);
    *sweep::BEFORE_MOVE.lock().unwrap() = None;
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE, "back under its name");
    assert!(!mapset(&folder).iter().any(|name| name.ends_with(".dawsu-moving")));
    assert!(ledger(&app).iter().any(|name| name == "normal-hitnormal2.wav"), "still dawsu!'s; the next Save tries again");
    assert!(!app.shell.status.contains("still finishing"), "{}", app.shell.status);
}

#[test]
fn when_the_next_map_fails_to_open_the_cleanup_finishes_for_the_map_still_open() {
    let scratch = Scratch::new("sweep-open-fails");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    fn slow(path: &Path) {
        if path.to_string_lossy().contains("sweep-open-fails") {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    mix_with_skin(&mut app);
    app.request_open(scratch.path("missing").join("gone.osu"));
    app.jobs.sweep_wait = Duration::from_millis(100);
    let _turn = sweep::HOOK_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *sweep::BEFORE_MOVE.lock().unwrap() = Some(slow);
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.take().is_some(), "the open failed");
    finish_sweep(&mut app);
    *sweep::BEFORE_MOVE.lock().unwrap() = None;
    assert!(!folder.join("normal-hitnormal2.wav").exists(), "the same map is still open, so the file leaves as planned");
    assert!(app.document().unwrap().pending.get("normal-hitnormal2.wav").is_some(), "as a pending file");
}

#[test]
fn a_cleanup_stops_when_another_session_opens_the_mapset_while_it_runs() {
    static OTHER: std::sync::Mutex<Option<pending::Presence>> = std::sync::Mutex::new(None);
    fn open_elsewhere(path: &Path) {
        if path.to_string_lossy().contains("sweep-other-opens") {
            let mapset = path.parent().unwrap().canonicalize().unwrap();
            let data_root = mapset.parent().unwrap().join("data");
            *OTHER.lock().unwrap() = Some(pending::Presence::enter(&data_root, &mapset).unwrap());
        }
    }
    let scratch = Scratch::new("sweep-other-opens");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    unused_file(&app, &folder);
    app.doc_session.document.as_mut().unwrap().composer.apply("Edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 80));
    let _turn = sweep::HOOK_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *sweep::BEFORE_MOVE.lock().unwrap() = Some(open_elsewhere);
    save_through_summary(&mut app, scratch.path("backups"));
    *sweep::BEFORE_MOVE.lock().unwrap() = None;
    assert!(OTHER.lock().unwrap().is_some(), "the hook ran");
    assert!(folder.join("normal-hitclap7.wav").exists(), "another session opened the mapset, so nothing moves");
    *OTHER.lock().unwrap() = None;
    app.close_document();
    assert!(!folder.join("normal-hitclap7.wav").exists(), "the next cleanup takes it out");
}

#[test]
fn an_old_mix_nothing_plays_goes_to_dawsus_removed_samples_folder() {
    let scratch = Scratch::new("sweep-trash");
    let (mut app, _, folder) = two_layers(&scratch, true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Mix", |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), hitnormal(2));
        hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &hitnormal(2), 40);
    });
    let before = mapset(&folder);
    save_through_summary(&mut app, scratch.path("backups"));
    let first: Vec<_> = mapset(&folder).into_iter().filter(|name| !before.contains(name)).collect();
    assert!(!first.is_empty());
    let bytes: Vec<_> = first.iter().map(|name| std::fs::read(folder.join(name)).unwrap()).collect();
    app.doc_session.document.as_mut().unwrap().composer.apply("Louder", |hits| hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &hitnormal(2), 70));
    save_through_summary(&mut app, scratch.path("backups"));
    for (name, bytes) in first.iter().zip(&bytes) {
        assert!(!folder.join(name).exists(), "{name} left the mapset");
        let kept = app.shell.data_root.join("removed-samples").join(format!("{}.wav", dawsu_foundation::digest::sha256_hex(bytes)));
        assert_eq!(&std::fs::read(kept).unwrap(), bytes, "{name} is kept in removed-samples");
    }
}

#[test]
fn nothing_is_cleaned_up_while_another_session_has_the_mapset_open() {
    let scratch = Scratch::new("sweep-live");
    let (mut app, _, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    let other = pending::Presence::enter(&app.shell.data_root, &folder.canonicalize().unwrap()).unwrap();
    back_to_skin(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(folder.join("normal-hitnormal2.wav").exists());
    drop(other);
}

#[test]
fn a_file_changed_before_the_cleanup_is_left_alone_and_no_longer_dawsus() {
    let scratch = Scratch::new("sweep-changed");
    let (mut app, _, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    std::fs::write(folder.join("normal-hitnormal2.wav"), b"edited by the mapper").unwrap();
    back_to_skin(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), b"edited by the mapper");
    assert!(ledger(&app).is_empty());
}

#[test]
fn a_save_with_nothing_to_save_and_a_save_of_an_earlier_revision_both_clean_up() {
    let scratch = Scratch::new("sweep-nothing-and-earlier");
    let (mut app, _, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(folder.join("normal-hitnormal2.wav").exists(), "still played");
    mix_with_skin(&mut app);
    app.save_with_backups(scratch.path("backups"));
    // A newer edit arrives while the Save runs.
    app.doc_session.document.as_mut().unwrap().composer.apply("Newer", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 90));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(app.shell.status.starts_with("Saved the earlier revision"), "{}", app.shell.status);
    assert!(!folder.join("normal-hitnormal2.wav").exists());
    assert_eq!(app.clip_for_lane(&hitnormal(2)).unwrap().samples, [0.5], "still playable from the data folder");
}

#[test]
fn a_corrupt_ledger_is_kept_aside_and_a_new_one_started() {
    let scratch = Scratch::new("ledger-corrupt");
    // Its own data folder: the shared headless one is per process id, which Windows reuses, so an
    // aside copy an earlier run left there would be counted too.
    let (mut app, _, _) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    let path = app.shell.data_root.join("created-samples").join(format!("{}.json", pending::mapset_key(app.document().unwrap().path.parent().unwrap())));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"{ not json").unwrap();
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(ledger(&app), ["normal-hitnormal2.wav"]);
    let key = pending::mapset_key(app.document().unwrap().path.parent().unwrap());
    let aside: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with(&key) && name.contains("corrupt")
        })
        .collect();
    assert_eq!(aside.len(), 1);
    assert_eq!(std::fs::read(aside[0].path()).unwrap(), b"{ not json");
}

#[test]
fn without_a_project_save_refuses_to_leave_a_new_sample_out() {
    let scratch = Scratch::new("pending-kept-no-project");
    let (mut app, map, folder) = two_layers(&scratch, false);
    app.doc_session.document.as_mut().unwrap().composer.apply("Mix", |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), hitnormal(2));
        hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &hitnormal(2), 40);
    });
    let before = (mapset(&folder), std::fs::read(&map).unwrap());
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    let error = app.shell.error.clone().expect("refused");
    assert!(error.contains("normal-hitnormal2.wav"), "{error}");
    assert_eq!((mapset(&folder), std::fs::read(&map).unwrap()), before);
}

#[test]
fn a_pending_index_another_difficulty_now_uses_refuses_save() {
    let scratch = Scratch::new("pending-index-taken");
    let (mut app, map, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    std::fs::write(folder.join("other.osu"), include_str!("../../../tests/project-fixture.osu").replace("0,500,4,1,0,100,1,0", "0,500,4,1,2,100,1,0")).unwrap();
    let before = std::fs::read(&map).unwrap();
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    let error = app.shell.error.clone().expect("refused");
    assert!(error.contains("2") && error.contains("other.osu"), "{error}");
    assert_eq!(std::fs::read(&map).unwrap(), before);
    assert!(!folder.join("normal-hitnormal2.wav").exists());
}

#[test]
fn a_pending_name_must_be_a_bare_file_name() {
    let scratch = Scratch::new("pending-bare-names");
    let mut pending = pending::Pending::for_mapset(&scratch.path("data"), &scratch.path("mapset"));
    for name in ["../x.wav", "a/b.wav", "a\\b.wav", "C:x.wav", "..", ""] {
        assert!(pending.add(name, TONE).is_err(), "{name}");
        assert!(pending.restore(name, &dawsu_foundation::digest::sha256_hex(TONE)).is_err(), "{name}");
    }
    assert!(pending.add("normal-hitnormal2.wav", TONE).is_ok());
}

#[test]
fn slider_tick_and_whistle_lanes_on_pending_files_are_kept() {
    let scratch = Scratch::new("pending-slider-lanes");
    let map = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:2\n[TimingPoints]\n0,500,4,1,2,70,1,0\n[HitObjects]\n100,100,1000,2,2,L|300:100,1,280\n";
    let file = OsuFile::read(map.to_vec()).file;
    let mut pending = pending::Pending::for_mapset(&scratch.path("data"), &scratch.path("mapset"));
    pending.add("normal-slidertick2.wav", TONE).unwrap();
    pending.add("normal-sliderwhistle2.wav", TONE).unwrap();
    let folder = vec!["normal-slidertick2.wav".to_string(), "normal-sliderwhistle2.wav".to_string()];
    let Decompiled::Done(hits) = decompile(&file, &folder, &|| false, &mut |_, _| {}) else { panic!() };
    let needed: Vec<_> = pending::needed(&hits, &pending, &[]).into_iter().map(|file| file.name).collect();
    assert_eq!(needed, ["normal-slidertick2.wav", "normal-sliderwhistle2.wav"]);
}

#[test]
fn a_sample_file_dawsu_made_that_nothing_plays_leaves_the_mapset_and_others_stay() {
    let scratch = Scratch::new("pending-sweep");
    let (mut app, map, folder) = two_layers(&scratch, true);
    // Files the sweep must leave alone: one dawsu! never made, one with a dawsu!-style name
    // it didn't make, one a mania difficulty plays and one a storyboard plays (both listed
    // as dawsu!'s).
    let canaries =
        [("keep.wav", b"mapper".to_vec()), ("normal-hitnormal5.wav", b"older".to_vec()), ("soft-hitclap6.wav", TONE.to_vec()), ("sb.wav", TONE.to_vec())];
    for (name, bytes) in &canaries {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    std::fs::write(
        folder.join("mania.osu"),
        "osu file format v14\n[General]\nMode:3\n[TimingPoints]\n0,500,4,2,6,100,1,0\n[HitObjects]\n64,192,1000,1,8,0:0:0:0:\n",
    )
    .unwrap();
    std::fs::write(folder.join("story.osb"), "[Events]\nSample,0,0,\"sb.wav\",100\n").unwrap();
    app.document()
        .unwrap()
        .pending
        .ledger()
        .unwrap()
        .add(&[
            pending::PendingSample { name: "soft-hitclap6.wav".into(), sha256: dawsu_foundation::digest::sha256_hex(TONE) },
            pending::PendingSample { name: "sb.wav".into(), sha256: dawsu_foundation::digest::sha256_hex(TONE) },
        ])
        .unwrap();
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(folder.join("normal-hitnormal2.wav").exists());
    // The layer's hit goes, but an undo state still plays its file: it stays in the mapset
    // until close (Yoge, 2026-11-21).
    app.doc_session.document.as_mut().unwrap().composer.apply("Back to the skin", |hits| {
        let circle = dawsu_hitsounding::MomentId(0);
        hits.remove_hit(circle, &hitnormal(2));
        hits.add_hit(circle, hitnormal(0));
    });
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE, "an undo state plays it");
    assert!(!app.shell.status.contains("Removed"), "{}", app.shell.status);
    assert!(app.document().unwrap().pending.get("normal-hitnormal2.wav").is_none(), "it never went to pending-samples");
    // Undo brings the hit back, playing from the mapset, and Save keeps it.
    app.command("undo");
    assert_eq!(app.clip_for_lane(&hitnormal(2)).unwrap().samples, [0.5]);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE);
    app.command("redo");
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE, "Undo can still bring it back");
    // Close is strict: the undo history goes, so the file goes to removed-samples.
    app.close_document();
    assert!(!folder.join("normal-hitnormal2.wav").exists());
    let kept = app.shell.data_root.join("removed-samples").join(format!("{}.wav", dawsu_foundation::digest::sha256_hex(TONE)));
    assert_eq!(std::fs::read(kept).unwrap(), TONE, "kept in removed-samples");
    for (name, bytes) in &canaries {
        assert_eq!(&std::fs::read(folder.join(name)).unwrap(), bytes, "{name}");
    }
    let _ = map;
}

#[test]
fn a_failed_output_write_removes_the_pending_files_it_wrote() {
    let scratch = Scratch::new("pending-output-fails");
    let (mut app, _, folder) = two_layers(&scratch, false);
    use_layer_2(&mut app);
    app.generate();
    wait(&mut app);
    std::fs::write(scratch.path("backups"), b"not a folder").unwrap();
    // The generated difficulty's name is taken just before the write, so it fails.
    let target = app.save_export.output_review.as_ref().unwrap().files[0].path.clone();
    std::fs::write(&target, b"taken").unwrap();
    app.apply_output_in(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_some());
    assert!(!folder.join("normal-hitnormal2.wav").exists());
    assert!(app.document().unwrap().pending.get("normal-hitnormal2.wav").is_some());
}

#[test]
fn a_failed_osu_write_removes_the_pending_files_it_wrote() {
    let scratch = Scratch::new("pending-write-fails");
    let (mut app, map, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    let before = (mapset(&folder), std::fs::read(&map).unwrap());
    // The backup folder is a file, so the `.osu` write fails after the samples are written.
    std::fs::write(scratch.path("backups"), b"not a folder").unwrap();
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_some());
    assert_eq!((mapset(&folder), std::fs::read(&map).unwrap()), before);
    assert!(app.document().unwrap().pending.get("normal-hitnormal2.wav").is_some());
}

#[test]
fn a_save_without_a_project_writes_the_pending_file_it_plays() {
    let scratch = Scratch::new("pending-no-project");
    let (mut app, _, folder) = two_layers(&scratch, false);
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE);
    assert!(!folder.join("normal-hitnormal3.wav").exists());
}

#[test]
fn the_written_file_check_refuses_a_pending_file_the_save_missed() {
    let scratch = Scratch::new("pending-guard");
    let (mut app, _, folder) = two_layers(&scratch, false);
    use_layer_2(&mut app);
    let document = app.document().unwrap();
    let out = compile_snapshot(document, document.composer.hitsounds(), false, false, &|| false).unwrap().0;
    let editor = pending::listing(&folder, &document.pending).unwrap();
    let used = pending::used(&out, &folder, &document.pending, &[]).unwrap();
    assert_eq!(used.iter().map(|(name, _, _)| name.as_str()).collect::<Vec<_>>(), ["normal-hitnormal2.wav"]);
    assert!(pending::check_written(&out, &folder, &["normal-hitnormal2.wav".into()], &editor, &document.pending).is_ok());
    let error = pending::check_written(&out, &folder, &[], &editor, &document.pending).unwrap_err();
    assert!(error.contains("normal-hitnormal2.wav"), "{error}");
}

/// Closing a map removes the folder of its marks when it is empty. A map that opens at that moment
/// makes the same folder, and "nothing was opened" was the answer now and then.
#[test]
fn a_map_opens_while_another_window_closes_it() {
    let scratch = Scratch::new("open-while-closing");
    let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| (0..300).for_each(|_| drop(pending::Presence::enter(&data, &mapset).unwrap())));
        }
    });
}
