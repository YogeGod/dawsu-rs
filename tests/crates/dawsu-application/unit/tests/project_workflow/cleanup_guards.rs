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
fn a_cleanup_stops_when_the_mapset_is_opened_elsewhere_or_changes_while_it_runs() {
    static OTHER: std::sync::Mutex<Option<pending::Presence>> = std::sync::Mutex::new(None);
    fn open_elsewhere(path: &Path) {
        if path.to_string_lossy().contains("sweep-other-opens") {
            let mapset = path.parent().unwrap().canonicalize().unwrap();
            let data_root = mapset.parent().unwrap().join("data");
            *OTHER.lock().unwrap() = Some(pending::Presence::enter(&data_root, &mapset).unwrap());
        }
    }
    fn edit_other(path: &Path) {
        if path.to_string_lossy().contains("sweep-map-changed") {
            let other = path.with_file_name("other.osu");
            let text = std::fs::read_to_string(&other).unwrap();
            std::fs::write(&other, text + "\n").unwrap();
        }
    }
    type Change = (&'static str, fn(&Path));
    let changes: [Change; 2] = [("sweep-other-opens", open_elsewhere), ("sweep-map-changed", edit_other)];
    for (what, change) in changes {
        let scratch = Scratch::new(what);
        let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
        std::fs::write(folder.join("other.osu"), include_str!("../../../project-fixture.osu").replace("Version:Hard", "Version:Other")).unwrap();
        unused_file(&app, &folder);
        app.doc_session.document.as_mut().unwrap().composer.apply("Edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 80));
        let _turn = sweep::HOOK_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *sweep::BEFORE_MOVE.lock().unwrap() = Some(change);
        save_through_summary(&mut app, scratch.path("backups"));
        *sweep::BEFORE_MOVE.lock().unwrap() = None;
        assert_eq!(OTHER.lock().unwrap().is_some(), what == "sweep-other-opens", "the hook ran");
        assert!(folder.join("normal-hitclap7.wav").exists(), "{what}: nothing moves");
        assert!(ledger(&app).iter().any(|name| name == "normal-hitclap7.wav"), "{what}: still dawsu!'s, tried again later");
        *OTHER.lock().unwrap() = None;
        app.close_document();
        assert!(!folder.join("normal-hitclap7.wav").exists(), "{what}: the next cleanup takes it out");
    }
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
fn a_save_that_is_refused_or_fails_leaves_the_mapset_as_it_was() {
    let refused = |app: &mut Application, scratch: &Scratch, map: &Path, folder: &Path| {
        let before = (mapset(folder), std::fs::read(map).unwrap());
        app.save_with_backups(scratch.path("backups"));
        wait(app);
        let error = app.shell.error.clone().expect("refused");
        assert_eq!((mapset(folder), std::fs::read(map).unwrap()), before, "{error}");
        error
    };
    // A mix plays the new sample, and without a project nothing would keep it.
    let scratch = Scratch::new("pending-kept-no-project");
    let (mut app, map, folder) = two_layers(&scratch, false);
    app.doc_session.document.as_mut().unwrap().composer.apply("Mix", |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), hitnormal(2));
        hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &hitnormal(2), 40);
    });
    let error = refused(&mut app, &scratch, &map, &folder);
    assert!(error.contains("normal-hitnormal2.wav"), "{error}");

    // Another difficulty uses the new sample's index by now.
    let scratch = Scratch::new("pending-index-taken");
    let (mut app, map, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    std::fs::write(folder.join("other.osu"), include_str!("../../../project-fixture.osu").replace("0,500,4,1,0,100,1,0", "0,500,4,1,2,100,1,0")).unwrap();
    let error = refused(&mut app, &scratch, &map, &folder);
    assert!(error.contains("2") && error.contains("other.osu"), "{error}");
    assert!(!folder.join("normal-hitnormal2.wav").exists());

    // The backup folder is a file, so the `.osu` write fails after the samples are written.
    let scratch = Scratch::new("pending-write-fails");
    let (mut app, map, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    std::fs::write(scratch.path("backups"), b"not a folder").unwrap();
    refused(&mut app, &scratch, &map, &folder);
    assert!(app.document().unwrap().pending.get("normal-hitnormal2.wav").is_some());
}

#[test]
fn a_pending_name_must_be_a_bare_file_name() {
    let scratch = Scratch::new("pending-bare-names");
    let mut pending = pending::Pending::for_mapset(&scratch.path("data"), &scratch.path("mapset"));
    for name in ["../x.wav", "a/b.wav", "a\\b.wav", "C:x.wav", "..", ""] {
        assert!(pending.add(name, TONE).is_err(), "{name}");
        assert!(pending.restore_with_overwrite(name, &dawsu_foundation::digest::sha256_hex(TONE), false).is_err(), "{name}");
    }
    assert!(pending.add("normal-hitnormal2.wav", TONE).is_ok());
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
    back_to_skin(&mut app);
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
fn a_save_finds_checks_and_writes_the_new_samples_the_map_plays() {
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
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE);
    assert!(!folder.join("normal-hitnormal3.wav").exists());

    // Sounds that only a slider's body plays count too.
    let map = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:2\n[TimingPoints]\n0,500,4,1,2,70,1,0\n[HitObjects]\n100,100,1000,2,2,L|300:100,1,280\n";
    let file = OsuFile::read(map.to_vec()).file;
    let mut pending = pending::Pending::for_mapset(&scratch.path("slider-data"), &scratch.path("slider-mapset"));
    pending.add("normal-slidertick2.wav", TONE).unwrap();
    pending.add("normal-sliderwhistle2.wav", TONE).unwrap();
    let folder = vec!["normal-slidertick2.wav".to_string(), "normal-sliderwhistle2.wav".to_string()];
    let Decompiled::Done(hits) = decompile(&file, &folder, &|| false, &mut |_, _| {}) else { panic!() };
    let needed: Vec<_> = pending::needed(&hits, &pending, &[]).into_iter().map(|file| file.name).collect();
    assert_eq!(needed, ["normal-slidertick2.wav", "normal-sliderwhistle2.wav"]);
}
