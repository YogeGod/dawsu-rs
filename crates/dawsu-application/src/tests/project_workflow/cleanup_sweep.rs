use super::*;

#[test]
fn a_file_changed_after_its_check_stays_in_the_mapset_as_changed() {
    let scratch = Scratch::new("sweep-changed-before-move");
    let (mut app, _, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    fn edit(path: &Path) {
        if path.to_string_lossy().contains("sweep-changed-before-move") {
            std::fs::write(path, b"edited while dawsu! checked it").unwrap();
        }
    }
    mix_with_skin(&mut app);
    let _turn = sweep::HOOK_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *sweep::BEFORE_MOVE.lock().unwrap() = Some(edit);
    save_through_summary(&mut app, scratch.path("backups"));
    *sweep::BEFORE_MOVE.lock().unwrap() = None;
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), b"edited while dawsu! checked it");
    let names: Vec<_> = mapset(&folder);
    assert!(names.iter().all(|name| !name.contains("dawsu-moving")), "{names:?}");
    assert!(!ledger(&app).iter().any(|name| name == "normal-hitnormal2.wav"), "no longer dawsu!'s file");
}

#[test]
fn a_file_a_stopped_cleanup_left_aside_comes_back_under_its_name() {
    let scratch = Scratch::new("sweep-stopped-move");
    let (mut app, _, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    std::fs::rename(folder.join("normal-hitnormal2.wav"), folder.join(".normal-hitnormal2.wav.dawsu-moving")).unwrap();
    assert!(mapset(&folder).iter().any(|name| name.ends_with(".dawsu-moving")), "the listing shows dot-names");
    app.close_document();
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE);
    assert!(!mapset(&folder).iter().any(|name| name.ends_with(".dawsu-moving")));
}

#[test]
fn a_file_only_a_lane_names_goes_to_removed_samples_not_pending() {
    let scratch = Scratch::new("sweep-lane-only");
    let (mut app, map, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    let mut bytes = TONE.to_vec();
    *bytes.last_mut().unwrap() = 0x61;
    std::fs::write(folder.join("normal-hitclap7.wav"), &bytes).unwrap();
    let sha256 = dawsu_foundation::digest::sha256_hex(&bytes);
    app.document().unwrap().pending.ledger().unwrap().add(&[pending::PendingSample { name: "normal-hitclap7.wav".into(), sha256: sha256.clone() }]).unwrap();
    // Closed while another session holds the mapset, so nothing is cleaned up yet.
    let other = pending::Presence::enter(&app.shell.data_root, &folder.canonicalize().unwrap()).unwrap();
    app.close_document();
    drop(other);
    open(&mut app, map);
    assert!(
        app.document()
            .unwrap()
            .composer
            .hitsounds()
            .lanes()
            .iter()
            .any(|lane| matches!(&lane.source, dawsu_hitsounding::LaneSource::File(name) if name == "normal-hitclap7.wav")),
        "it has a lane"
    );
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(!folder.join("normal-hitclap7.wav").exists());
    assert_eq!(std::fs::read(app.shell.data_root.join("removed-samples").join(format!("{sha256}.wav"))).unwrap(), bytes);
    assert!(app.document().unwrap().pending.get("normal-hitclap7.wav").is_none(), "not a pending file");
    assert!(!app.document().unwrap().pending.claimed_names().contains("normal-hitclap7.wav"), "no claim");
    assert!(!app.shell.data_root.join("pending-samples").join(format!("{sha256}.wav")).exists());
}

#[test]
fn a_file_a_hit_plays_comes_back_when_the_cleanup_stops_before_the_project_lists_it() {
    let scratch = Scratch::new("sweep-stopped-before-listing");
    let (mut app, map, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    let other = pending::Presence::enter(&app.shell.data_root, &folder.canonicalize().unwrap()).unwrap();
    app.doc_session.document.as_mut().unwrap().composer.apply("Mix", |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), hitnormal(0));
        hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &hitnormal(2), 40);
    });
    save_through_summary(&mut app, scratch.path("backups"));
    drop(other);
    assert!(folder.join("normal-hitnormal2.wav").exists(), "kept while the other session was open");
    // The job runs, and dawsu! stops before the editor thread applies what it did.
    app.start_sweep(false);
    let _ = app.jobs.sweep.take().unwrap().recv().unwrap();
    assert!(!folder.join("normal-hitnormal2.wav").exists(), "moved aside, waiting for the project");
    let (data_root, project_root) = (app.shell.data_root.clone(), app.doc_session.project_root.clone());
    drop(app);
    let mut second = Application::headless();
    second.shell.data_root = data_root;
    second.doc_session.project_root = project_root;
    second.shell.preferences.default_samples = scratch.path("skin");
    open(&mut second, map);
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE, "back under its name");
    assert!(ledger(&second).iter().any(|name| name == "normal-hitnormal2.wav"), "still dawsu!'s");
    assert_eq!(
        second.document().unwrap().composer.hitsounds().lane(&hitnormal(2)).map(|lane| &lane.source),
        Some(&dawsu_hitsounding::LaneSource::File("normal-hitnormal2.wav".into())),
        "its lane plays the file, not the skin"
    );
    second.doc_session.document.as_mut().unwrap().composer.apply("Mix", |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), hitnormal(2));
        hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &hitnormal(2), 40);
    });
    save_through_summary(&mut second, scratch.path("backups"));
    let document = second.document().unwrap();
    assert!(
        folder.join("normal-hitnormal2.wav").exists() || document.pending.get("normal-hitnormal2.wav").is_some(),
        "a hit plays it, so it never goes to removed-samples"
    );
}

#[test]
fn a_file_only_undo_plays_stays_in_the_mapset_and_goes_to_removed_samples_at_close() {
    let scratch = Scratch::new("sweep-undo-only");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    back_to_skin(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE, "Undo can still play it");
    let copy = format!("{}.wav", dawsu_foundation::digest::sha256_hex(TONE));
    assert!(app.document().unwrap().pending.get("normal-hitnormal2.wav").is_none(), "it never left for the data folder");
    let (data_root, project_root) = (app.shell.data_root.clone(), app.doc_session.project_root.clone());
    app.save_session().unwrap();
    app.close_document();
    assert!(!folder.join("normal-hitnormal2.wav").exists());
    pending::prune_kept_copies(&data_root, project_root.as_deref(), Duration::ZERO);
    assert_eq!(std::fs::read(data_root.join("removed-samples").join(&copy)).unwrap(), TONE, "kept, never deleted");
}

#[test]
fn a_file_left_aside_by_a_crash_is_never_replaced_by_the_next_move() {
    let scratch = Scratch::new("sweep-aside-taken");
    let (mut app, _, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    let aside = folder.join(".normal-hitnormal2.wav.dawsu-moving");
    std::fs::write(&aside, b"bytes a crash left aside").unwrap();
    back_to_skin(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&aside).unwrap(), b"bytes a crash left aside");
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE, "it can't move aside, so it stays");
}

#[test]
fn a_damaged_copy_in_removed_samples_is_replaced_before_the_file_leaves() {
    let scratch = Scratch::new("sweep-damaged-trash");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    let other = pending::Presence::enter(&app.shell.data_root, &folder.canonicalize().unwrap()).unwrap();
    back_to_skin(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    drop(other);
    let kept = app.shell.data_root.join("removed-samples").join(format!("{}.wav", dawsu_foundation::digest::sha256_hex(TONE)));
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    std::fs::write(&kept, b"damaged").unwrap();
    app.close_document();
    assert!(!folder.join("normal-hitnormal2.wav").exists());
    assert_eq!(std::fs::read(&kept).unwrap(), TONE, "removed-samples holds the file's bytes");
    let damaged: Vec<_> = std::fs::read_dir(kept.parent().unwrap())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".damaged-"))
        .map(|e| std::fs::read(e.path()).unwrap())
        .collect();
    assert_eq!(damaged, [b"damaged".to_vec()], "the damaged copy is kept aside, not overwritten");
}

#[test]
fn a_file_with_no_hits_left_goes_to_removed_samples_at_close() {
    let scratch = Scratch::new("sweep-trash-at-close");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    // Another session keeps the file in the mapset through this Save.
    let other = pending::Presence::enter(&app.shell.data_root, &folder.canonicalize().unwrap()).unwrap();
    back_to_skin(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(folder.join("normal-hitnormal2.wav").exists());
    drop(other);
    let data_root = app.shell.data_root.clone();
    app.close_document();
    let kept = data_root.join("removed-samples").join(format!("{}.wav", dawsu_foundation::digest::sha256_hex(TONE)));
    assert_eq!(std::fs::read(kept).unwrap(), TONE);
    assert!(!folder.join("normal-hitnormal2.wav").exists());
}

#[test]
fn a_difficulty_that_cant_be_read_stops_the_cleanup_and_says_so() {
    let scratch = Scratch::new("sweep-unreadable");
    let (mut app, _, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    std::fs::write(folder.join("broken.osu"), "osu file format v14\n[TimingPoints]\nnot a timing point\n").unwrap();
    back_to_skin(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(folder.join("normal-hitnormal2.wav").exists());
    assert!(app.shell.status.contains("No unused sample files were removed") && app.shell.status.contains("broken.osu"), "{}", app.shell.status);
}

#[test]
fn the_project_lists_a_kept_mix_source_even_when_nothing_moved() {
    let scratch = Scratch::new("sweep-lists-needed");
    let (mut app, _, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    app.doc_session.document.as_mut().unwrap().composer.apply("Mix", |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), hitnormal(0));
        hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &hitnormal(2), 40);
    });
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(!folder.join("normal-hitnormal2.wav").exists(), "a mix plays it now");
    // Read through the open document's path: open stores it in its full form, which on
    // Windows can differ from `map` (a short 8.3 temp folder name such as RUNNER~1).
    let listed = |app: &Application| stored(app).pending_samples.unwrap_or_default().into_iter().map(|file| file.name).collect::<Vec<_>>();
    assert_eq!(listed(&app), ["normal-hitnormal2.wav"]);
    // The list is lost; the next Save with nothing to move lists it again.
    let mut project = app.doc_session.project.clone().unwrap();
    let mut settings = project.settings.clone();
    settings.pending_samples = None;
    project.save(settings).unwrap();
    app.doc_session.project = Some(project);
    app.doc_session.document.as_mut().unwrap().composer.apply("Edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 90));
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(listed(&app), ["normal-hitnormal2.wav"]);
}

#[test]
fn two_windows_writing_the_ledger_at_once_keep_each_others_entries() {
    let scratch = Scratch::new("ledger-two-windows");
    let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
    let threads: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|window| {
            let ledger = pending::Pending::for_mapset(&data, &mapset).ledger().unwrap();
            std::thread::spawn(move || {
                for n in 0..40 {
                    let name = format!("{window}-{n}.wav");
                    ledger.add(&[pending::PendingSample { name: name.clone(), sha256: "0".repeat(64) }]).unwrap();
                    if n % 4 == 3 {
                        ledger.remove(&[name]).unwrap();
                    }
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    let ledger = pending::Pending::for_mapset(&data, &mapset).ledger().unwrap();
    assert_eq!(ledger.entries().unwrap().len(), 60);
}

#[test]
fn a_session_lock_still_being_made_is_left_alone() {
    let scratch = Scratch::new("presence-being-made");
    let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
    let me = pending::Presence::enter(&data, &mapset).unwrap();
    // Another window's lock file before it locked it: that window is live, and its file stays.
    let folder = data.join("sessions").join(pending::mapset_key(&mapset));
    let making = folder.join("99999-0.lock.tmp");
    std::fs::write(&making, b"").unwrap();
    assert!(me.others_live());
    assert!(making.exists());
    // One left by a crash a while ago is removed and doesn't count.
    std::fs::File::options().write(true).open(&making).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(120)).unwrap();
    assert!(!me.others_live());
    assert!(!making.exists());
    let other = pending::Presence::enter(&data, &mapset).unwrap();
    assert!(me.others_live());
    let names: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(names.iter().filter(|name| name.ends_with(".lock")).count() == 2, "{names:?}");
    drop(other);
}

#[test]
fn a_session_that_cannot_be_recorded_does_not_open() {
    let scratch = Scratch::new("presence-fails");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("test.osu");
    std::fs::write(&map, include_str!("../../../tests/project-fixture.osu")).unwrap();
    let mut app = Application::headless();
    app.shell.data_root = scratch.path("data");
    std::fs::create_dir_all(&app.shell.data_root).unwrap();
    // A file where the sessions folder belongs.
    std::fs::write(app.shell.data_root.join("sessions"), b"").unwrap();
    app.open_now(OpenSource::Map(map));
    wait(&mut app);
    assert!(app.document().is_none());
    assert!(app.shell.error.as_deref().is_some_and(|error| error.contains("session")), "{:?}", app.shell.error);
}

#[test]
fn kept_copies_no_record_names_are_pruned() {
    let scratch = Scratch::new("prune-kept-copies");
    let (data, projects) = (scratch.path("data"), scratch.path("projects"));
    let samples = data.join("pending-samples");
    std::fs::create_dir_all(&samples).unwrap();
    let sha = |n: u8| format!("{n:064x}");
    for n in 1..=6 {
        std::fs::write(samples.join(format!("{}.wav", sha(n))), [n]).unwrap();
    }
    let write = |path: PathBuf, text: String| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(projects.join("p.json"), format!("{{\"settings\":{{\"pending_samples\":[{{\"name\":\"a.wav\",\"sha256\":\"{}\"}}]}}}}", sha(1)));
    write(data.join("recovery").join("c.json"), format!("{{\"pending\":[{{\"sha256\":\"{}\"}}]}}", sha(2)));
    write(data.join("recovery").join("archive").join("old.json"), format!("{{\"pending\":[{{\"sha256\":\"{}\"}}]}}", sha(3)));
    write(data.join("created-samples").join("k.json"), format!("{{\"files\":[{{\"sha256\":\"{}\"}}]}}", sha(4)));
    write(data.join("pending-names").join("k").join("normal-hitnormal2.wav"), sha(5));
    let removed = pending::prune_kept_copies(&data, Some(&projects), Duration::ZERO);
    assert_eq!(removed, 1);
    for n in 1..=5 {
        assert!(samples.join(format!("{}.wav", sha(n))).exists(), "{n} is named by a record");
    }
    assert!(!samples.join(format!("{}.wav", sha(6))).exists());
    assert_eq!(std::fs::read(data.join("removed-samples").join(format!("{}.wav", sha(6)))).unwrap(), [6], "kept in removed-samples");
    // Without a project folder nothing is known to be unnamed.
    std::fs::write(samples.join(format!("{}.wav", sha(7))), [7]).unwrap();
    assert_eq!(pending::prune_kept_copies(&data, None, Duration::ZERO), 0);
    // A copy younger than the age limit may belong to a window still making its claim.
    assert_eq!(pending::prune_kept_copies(&data, Some(&projects), Duration::from_secs(3600)), 0);
}

#[test]
fn removed_samples_keep_thirty_days_and_a_size_limit_oldest_first() {
    let scratch = Scratch::new("cap-removed-samples");
    let data = scratch.path("data");
    let folder = data.join("removed-samples");
    std::fs::create_dir_all(&folder).unwrap();
    let day = Duration::from_secs(24 * 3600);
    let now = std::time::SystemTime::now();
    for (name, age, size) in [("old.wav", 31, 10), ("a.wav", 3, 40), ("b.wav", 2, 40), ("c.wav", 1, 40)] {
        let path = folder.join(name);
        std::fs::write(&path, vec![0; size]).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(now - day * age).unwrap();
    }
    assert_eq!(pending::cap_removed_samples(&data, day * 30, 100), 2);
    let mut left: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left, ["b.wav", "c.wav"]);
}

#[test]
fn a_reused_copy_in_removed_samples_counts_from_its_latest_removal() {
    let scratch = Scratch::new("removed-reuse-date");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    let kept = app.shell.data_root.join("removed-samples").join(format!("{}.wav", dawsu_foundation::digest::sha256_hex(TONE)));
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    std::fs::write(&kept, TONE).unwrap();
    std::fs::File::options().write(true).open(&kept).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(31 * 24 * 3600)).unwrap();
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    let other = pending::Presence::enter(&app.shell.data_root, &folder.canonicalize().unwrap()).unwrap();
    back_to_skin(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    drop(other);
    let data_root = app.shell.data_root.clone();
    app.close_document();
    wait(&mut app);
    assert!(!folder.join("normal-hitnormal2.wav").exists());
    pending::cap_removed_samples(&data_root, Duration::from_secs(30 * 24 * 3600), u64::MAX);
    assert_eq!(std::fs::read(&kept).unwrap(), TONE, "removed today, kept for 30 days from today");
}

#[test]
fn adding_a_kept_copy_that_is_already_there_refreshes_its_date() {
    let scratch = Scratch::new("pending-copy-date");
    let mut pending = pending::Pending::for_mapset(&scratch.path("data"), &scratch.path("mapset"));
    let copy = scratch.path("data").join("pending-samples").join(format!("{}.wav", dawsu_foundation::digest::sha256_hex(TONE)));
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::write(&copy, TONE).unwrap();
    std::fs::File::options().write(true).open(&copy).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(7200)).unwrap();
    pending.add("normal-hitnormal2.wav", TONE).unwrap();
    let age = std::fs::metadata(&copy).unwrap().modified().unwrap().elapsed().unwrap();
    assert!(age < Duration::from_secs(60), "{age:?}");
}

#[test]
fn a_ledger_that_cant_be_read_stops_the_cleanup_and_says_so() {
    let scratch = Scratch::new("ledger-unreadable");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    let path = app.shell.data_root.join("created-samples").join(format!("{}.json", pending::mapset_key(&folder.canonicalize().unwrap())));
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    app.close_document();
    wait(&mut app);
    assert!(folder.join("normal-hitnormal2.wav").exists() || app.shell.status.contains("ledger"), "{}", app.shell.status);
    let ledger = pending::Pending::for_mapset(&scratch.path("data"), &folder.canonicalize().unwrap()).ledger().unwrap();
    assert!(ledger.entries().is_err());
    assert!(ledger.add(&[pending::PendingSample { name: "x.wav".into(), sha256: "0".repeat(64) }]).is_err());
}

#[test]
fn a_second_corrupt_ledger_is_kept_aside_beside_the_first() {
    let scratch = Scratch::new("ledger-corrupt-twice");
    // Its own data folder: the shared headless one is per process id, which Windows reuses, so an
    // aside copy an earlier run left there would be counted too.
    let (app, _, _) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    let ledger = app.document().unwrap().pending.ledger().unwrap();
    let path = app.shell.data_root.join("created-samples").join(format!("{}.json", pending::mapset_key(app.document().unwrap().path.parent().unwrap())));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    for text in [&b"{ first"[..], b"{ second"] {
        std::fs::write(&path, text).unwrap();
        assert!(ledger.entries().unwrap().is_empty());
    }
    let key = pending::mapset_key(app.document().unwrap().path.parent().unwrap());
    let mut aside: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with(&key) && name.contains("corrupt")
        })
        .map(|e| std::fs::read(e.path()).unwrap())
        .collect();
    aside.sort();
    assert_eq!(aside, [b"{ first".to_vec(), b"{ second".to_vec()]);
}

#[test]
fn an_old_mix_no_ledger_lists_is_cleaned_up_when_nothing_plays_it() {
    let mix = |tag: &str| {
        let bytes = format!("old mix {tag}").into_bytes();
        (format!("dawsu-mix-{}-1.wav", dawsu_foundation::digest::sha256_hex(&bytes)), bytes)
    };
    let scratch = Scratch::new("sweep-old-mixes");
    let (mut app, _, folder) = two_layers(&scratch, true);
    let (unused, unused_bytes) = mix("unused");
    let (other, other_bytes) = mix("other difficulty");
    let (mania, mania_bytes) = mix("mania");
    let (story, story_bytes) = mix("storyboard");
    let (copied, copied_bytes) = mix("recovery copy");
    let (changed, _) = mix("changed");
    for (name, bytes) in [(&unused, &unused_bytes), (&other, &other_bytes), (&mania, &mania_bytes), (&story, &story_bytes), (&copied, &copied_bytes)] {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    std::fs::write(folder.join(&changed), b"edited by the mapper").unwrap();
    // An old numbered file no ledger lists stays, played or not.
    std::fs::write(folder.join("normal-hitnormal7.wav"), TONE).unwrap();
    let fixture = include_str!("../../../tests/project-fixture.osu");
    std::fs::write(folder.join("other.osu"), fixture.replace("Version:Hard", "Version:Other").replace("0:0:0:0:", &format!("0:0:0:0:{other}"))).unwrap();
    std::fs::write(
        folder.join("mania.osu"),
        fixture.replace("Mode:0", "Mode:3").replace("Version:Hard", "Version:Mania").replace("0:0:0:0:", &format!("0:0:0:0:{mania}")),
    )
    .unwrap();
    std::fs::write(
        folder.join("Artist - Title (Mapper).osb"),
        format!(
            "[Events]
Sample,0,0,\"{story}\",100
"
        ),
    )
    .unwrap();
    // A stopped session's recovery copy lists it as one of its pending files.
    let mut crashed = Application::headless();
    crashed.shell.data_root = app.shell.data_root.clone();
    crashed.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut crashed, folder.join("other.osu"));
    crashed.doc_session.document.as_mut().unwrap().pending.add(&copied, &copied_bytes).unwrap();
    crashed.doc_session.document.as_mut().unwrap().composer.apply("Edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 80));
    crashed.poll();
    crashed.write_recovery_copy().unwrap().unwrap();
    drop(crashed);

    // While another session has the mapset open, nothing leaves.
    let live = pending::Presence::enter(&app.shell.data_root, &folder.canonicalize().unwrap()).unwrap();
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(folder.join(&unused).exists(), "another session is open");
    drop(live);

    app.doc_session.document.as_mut().unwrap().composer.apply("Louder", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 90));
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(!folder.join(&unused).exists(), "the unused old mix left the mapset");
    let kept = app.shell.data_root.join("removed-samples").join(format!("{}.wav", dawsu_foundation::digest::sha256_hex(&unused_bytes)));
    assert_eq!(std::fs::read(kept).unwrap(), unused_bytes, "kept in removed-samples");
    for (name, why) in [
        (&other, "another difficulty plays it"),
        (&mania, "a mania difficulty plays it"),
        (&story, "the storyboard plays it"),
        (&copied, "a recovery copy lists it"),
        (&changed, "its bytes are not the ones its name gives"),
    ] {
        assert!(folder.join(name).exists(), "{why}");
    }
    assert_eq!(std::fs::read(folder.join("normal-hitnormal7.wav")).unwrap(), TONE, "old numbered files stay");
    assert!(ledger(&app).iter().all(|name| !name.starts_with("dawsu-mix-")), "{:?}", ledger(&app));
}

#[test]
fn a_file_a_crashed_sessions_recovery_copy_plays_stays_in_the_mapset() {
    let scratch = Scratch::new("sweep-recovery-copy");
    let (mut crashed, map, folder) = two_layers(&scratch, true);
    use_layer_2(&mut crashed);
    save_through_summary(&mut crashed, scratch.path("backups"));
    crashed.doc_session.document.as_mut().unwrap().composer.apply("Edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 80));
    crashed.poll();
    crashed.write_recovery_copy().unwrap().unwrap();
    drop(crashed);
    let mut second = Application::headless();
    second.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut second, map);
    back_to_skin(&mut second);
    save_through_summary(&mut second, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE, "the recovery copy still plays it");
}

#[test]
fn a_recovery_copy_that_cant_be_read_stops_the_cleanup_and_is_named() {
    let scratch = Scratch::new("sweep-unreadable-copy");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    std::fs::create_dir_all(app.shell.data_root.join("recovery")).unwrap();
    std::fs::write(app.shell.data_root.join("recovery").join("broken-copy.json"), b"not json").unwrap();
    back_to_skin(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE, "the copy could play it");
    assert!(app.shell.status.contains("No unused sample files were removed") && app.shell.status.contains("broken-copy.json"), "{}", app.shell.status);
}

#[test]
fn a_cleanup_stops_when_a_difficulty_changes_while_it_runs() {
    let scratch = Scratch::new("sweep-map-changed");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    std::fs::write(folder.join("other.osu"), include_str!("../../../tests/project-fixture.osu").replace("Version:Hard", "Version:Other")).unwrap();
    unused_file(&app, &folder);
    fn edit_other(path: &Path) {
        if path.to_string_lossy().contains("sweep-map-changed") {
            let other = path.with_file_name("other.osu");
            let text = std::fs::read_to_string(&other).unwrap();
            std::fs::write(&other, text + "\n").unwrap();
        }
    }
    app.doc_session.document.as_mut().unwrap().composer.apply("Edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 80));
    let _turn = sweep::HOOK_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *sweep::BEFORE_MOVE.lock().unwrap() = Some(edit_other);
    save_through_summary(&mut app, scratch.path("backups"));
    *sweep::BEFORE_MOVE.lock().unwrap() = None;
    assert!(folder.join("normal-hitclap7.wav").exists(), "other.osu changed, so nothing moves");
    assert!(ledger(&app).iter().any(|name| name == "normal-hitclap7.wav"), "still dawsu!'s, tried again later");
    app.close_document();
    assert!(!folder.join("normal-hitclap7.wav").exists(), "the next cleanup takes it out");
}

#[test]
fn a_file_only_a_recovery_copys_lane_names_leaves_the_mapset() {
    let scratch = Scratch::new("sweep-recovery-lane-only");
    let (mut crashed, map, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    let (bytes, sha256) = unused_file(&crashed, &folder);
    // Reopened while another session holds the mapset, so the file gets a lane and stays.
    let other = pending::Presence::enter(&crashed.shell.data_root, &folder.canonicalize().unwrap()).unwrap();
    crashed.close_document();
    open(&mut crashed, map.clone());
    drop(other);
    assert!(
        crashed
            .document()
            .unwrap()
            .composer
            .hitsounds()
            .lanes()
            .iter()
            .any(|lane| matches!(&lane.source, dawsu_hitsounding::LaneSource::File(name) if name == "normal-hitclap7.wav")),
        "it has a lane"
    );
    crashed.doc_session.document.as_mut().unwrap().composer.apply("Edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 80));
    crashed.poll();
    crashed.write_recovery_copy().unwrap().unwrap();
    let (data_root, project_root) = (crashed.shell.data_root.clone(), crashed.doc_session.project_root.clone());
    drop(crashed);
    let mut second = Application::headless();
    second.shell.data_root = data_root;
    second.doc_session.project_root = project_root;
    second.shell.preferences.default_samples = scratch.path("skin");
    open(&mut second, map);
    second.doc_session.document.as_mut().unwrap().composer.apply("Edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 70));
    // The copy is still there when the cleanup runs, and its lane names the file.
    let copies: Vec<String> = std::fs::read_dir(second.shell.data_root.join("recovery"))
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
        .collect();
    assert!(copies.iter().any(|copy| copy.contains("normal-hitclap7.wav")), "the copy names the file");
    save_through_summary(&mut second, scratch.path("backups"));
    assert!(!folder.join("normal-hitclap7.wav").exists(), "a lane with no hit keeps nothing, in a copy too");
    assert_eq!(std::fs::read(second.shell.data_root.join("removed-samples").join(format!("{sha256}.wav"))).unwrap(), bytes);
}

#[test]
fn a_recovery_copy_that_cant_be_read_frees_no_claim() {
    let scratch = Scratch::new("claims-unreadable-copy");
    let (app, map, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    let claimed = claims(&app, &folder);
    assert_eq!(claimed.len(), 2);
    let (data_root, project_root) = (app.shell.data_root.clone(), app.doc_session.project_root.clone());
    std::fs::create_dir_all(data_root.join("recovery")).unwrap();
    std::fs::write(data_root.join("recovery").join("broken-copy.json"), b"not json").unwrap();
    // A crash: the claims stay, and the next open can't tell whether the copy needs them.
    drop(app);
    let mut next = Application::create(Preferences::default(), false, None, None, false, data_root.clone());
    next.doc_session.project_root = project_root.clone();
    open(&mut next, map.clone());
    assert_eq!(claims(&next, &folder), claimed, "at open");
    // Its own unused layer 3 keeps its claim at close too.
    next.close_document();
    let closing = Scratch::new("claims-unreadable-copy-close");
    let (mut third, _, folder) = two_layers_in(&closing, true, Some(closing.path("data")));
    std::fs::create_dir_all(third.shell.data_root.join("recovery")).unwrap();
    std::fs::write(third.shell.data_root.join("recovery").join("broken-copy.json"), b"not json").unwrap();
    third.close_document();
    assert_eq!(claims(&third, &folder), ["normal-hitnormal2.wav", "normal-hitnormal3.wav"], "at close");
}
