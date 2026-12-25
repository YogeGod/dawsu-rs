use super::*;

#[test]
fn save_and_save_check_publish_object_progress() {
    let fixture = Scratch::new("save-progress");
    let original = b"osu file format v14\n[General]\nMode:0\n[HitObjects]\n256,192,1000,1,0,0:0:0:50:\n256,192,2000,1,0,0:0:0:60:\n";
    for check_only in [true, false] {
        let path = fixture.path(if check_only { "checked.osu" } else { "saved.osu" });
        std::fs::write(&path, original).unwrap();
        let mut app = Application::headless();
        open(&mut app, path.clone());
        app.doc_session.document.as_mut().unwrap().composer.apply("Change both objects", |hits| {
            hits.set_volume(dawsu_hitsounding::MomentId(0), 75);
            hits.set_volume(dawsu_hitsounding::MomentId(1), 80);
        });
        if check_only {
            app.review_save();
        } else {
            app.save_with_backups(fixture.path("backups"));
        }
        assert!(app.jobs.busy);
        let progress = app.jobs.job_progress.as_ref().expect("Save should track object progress");
        let result = app.jobs.jobs.as_ref().unwrap().recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(matches!(result, JobResult::SaveCheck { result: Ok(_), .. } | JobResult::Save { result: Ok(_), .. }));
        assert_eq!(*progress.current.lock().unwrap(), Some((2, 2)));
        assert_eq!(std::fs::read(path).unwrap() == original, check_only);
    }
}

#[test]
fn review_progress_reaches_status_while_worker_is_active() {
    let fixture = Scratch::new("review-progress");
    let path = fixture.path("map.osu");
    std::fs::write(&path, b"osu file format v14\n[General]\nMode:0\n[HitObjects]\n").unwrap();
    let mut app = Application::headless();
    open(&mut app, path);
    let (release, wait) = mpsc::channel();
    let (reported, ready) = mpsc::channel();
    app.review_job(move |_, _, _, progress| {
        progress(2, 5);
        reported.send(()).unwrap();
        wait.recv().unwrap();
        Err("test complete".into())
    });
    ready.recv_timeout(Duration::from_secs(3)).unwrap();
    app.poll();
    assert!(app.jobs.busy);
    assert!(app.shell.status.contains("2 / 5"), "{}", app.shell.status);
    release.send(()).unwrap();
}

#[test]
fn regenerate_checks_owned_output_reuses_mix_and_backs_up_replacement() {
    let fixture = Scratch::new("checked-regenerate");
    let source = fixture.path("source.osu");
    let projects = fixture.path("sessions");
    let backups = fixture.path("backups");
    let body = b"osu file format v14\n[General]\nMode:0\n[Metadata]\nArtist:Artist\nTitle:Song\nCreator:Mapper\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:50:one.wav\n300,192,1000,1,0,0:0:0:80:two.wav\n";
    std::fs::write(&source, body).unwrap();
    for (name, amplitude) in [("one.wav", 8192_i16), ("two.wav", 16384)] {
        let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
        wav.extend(amplitude.to_le_bytes());
        std::fs::write(fixture.path(name), wav).unwrap();
    }
    let wait = |app: &mut Application| {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let mut app = Application::headless();
    app.doc_session.project_root = Some(projects.clone());
    open(&mut app, source.clone());
    app.generate();
    wait(&mut app);
    let review = app.save_export.output_review.as_ref().unwrap();
    let target = review.files[0].path.clone();
    let mix = review.mix_paths().next().unwrap().to_path_buf();
    assert!(!target.exists() && !mix.exists());
    app.apply_output_in(backups.clone());
    wait(&mut app);
    assert!(app.shell.error.is_none());
    let initial = std::fs::read(&target).unwrap();
    let rendered = std::fs::read(&mix).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(projects);
    open(&mut app, source.clone());
    app.doc_session.document.as_mut().unwrap().composer.add(1500.0, SampleIdentity::File("one.wav".into()), 60, 1.0);
    app.generate();
    wait(&mut app);
    let replacement = app.save_export.output_review.as_ref().unwrap_or_else(|| panic!("{:?}", app.shell.error));
    assert_eq!(replacement.files[0].expected.as_deref(), Some(initial.as_slice()));
    assert_eq!(replacement.mix_paths().collect::<Vec<_>>(), [mix.as_path()]);
    assert_eq!(std::fs::read(&target).unwrap(), initial);
    app.apply_output_in(backups.clone());
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_ne!(std::fs::read(&target).unwrap(), initial);
    assert_eq!(std::fs::read(&mix).unwrap(), rendered);
    let backup_dir = std::fs::read_dir(&backups).unwrap().next().unwrap().unwrap().path();
    let backup = std::fs::read_dir(backup_dir).unwrap().next().unwrap().unwrap().path();
    assert_eq!(std::fs::read(backup).unwrap(), initial);
    std::fs::write(&target, b"Another editor changed the output").unwrap();
    app.generate();
    wait(&mut app);
    assert!(app.save_export.output_review.is_none());
    assert!(app.shell.error.as_deref().unwrap().contains("changed since Generate"));
    assert_eq!(std::fs::read(&target).unwrap(), b"Another editor changed the output");
    assert_eq!(std::fs::read(&source).unwrap(), body);
}

#[test]
fn generate_uses_legacy_rule_to_pair_incompatible_roles_after_reopen() {
    let fixture = Scratch::new("generate-paired-preset");
    let map = fixture.path("Artist - Song (Mapper) [Hard].osu");
    let body =
        b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:2:50:\n";
    std::fs::write(&map, body).unwrap();
    let mut layers = Vec::new();
    for (name, amplitude) in [("normal-hitnormal2.wav", 8192_i16), ("soft-hitclap3.wav", 4096), ("drum-hitfinish4.wav", 16384)] {
        let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
        wav.extend(amplitude.to_le_bytes());
        std::fs::write(fixture.path(name), &wav).unwrap();
        let hash = dawsu_foundation::digest::sha256_hex(&wav).to_ascii_uppercase();
        layers.push(format!("hit:BeatmapFile:{name}@{hash}@balance:1"));
    }
    layers.sort();
    let key = serde_json::to_string(&layers).unwrap();
    let mut settings = ExportSettings { pair_samples: true, ..ExportSettings::default() };
    settings.rules.insert(key, "soft-hitwhistle".into());
    let path = fixture.path("merge-preset.json");
    let export = serde_json::to_vec_pretty(&settings).unwrap();
    std::fs::write(&path, &export).unwrap();
    let loaded = ExportSettings::read_file(&path).unwrap();
    assert_eq!(loaded, settings);
    let mut app = Application::headless();
    app.doc_session.project_root = Some(fixture.path("projects"));
    open(&mut app, map.clone());
    app.set_export_settings(loaded).unwrap();
    app.save_session().unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(fixture.path("projects"));
    open(&mut app, map.clone());
    assert_eq!(app.document().unwrap().export_settings(), Some(&settings));
    let d = app.doc_session.document.as_mut().unwrap();
    for (set, sound, index) in [(SampleSet::Soft, Hitsound::Clap, 3), (SampleSet::Drum, Hitsound::Finish, 4)] {
        d.composer.add(1000.0, SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(index) }, 50, 1.0);
    }
    app.generate();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let plan = app.save_export.output_review.as_ref().unwrap_or_else(|| panic!("{:?}", app.shell.error));
    let names = plan.mix_paths().map(|path| path.file_name().unwrap().to_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(names, ["normal-hitnormal5.wav", "soft-hitfinish5.wav", "soft-hitclap5.wav"]);
    assert!(plan.mix_paths().all(|path| !path.exists()));
    assert!(!plan.files[0].path.exists());
    let target = plan.files[0].path.clone();
    app.apply_output_in(fixture.path("backups"));
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let reopened = Document::read(&target).unwrap();
    let moment = &reopened.composer.hitsounds().moments()[0];
    assert_eq!(moment.volume(), 100);
    assert_eq!(moment.hits().count(), 3);
    for (file, amplitude) in names.iter().zip([0.125, 0.25, 0.0625]) {
        // The one-frame mix, padded with silence to 25 ms (osu! ranking, 2026-12-10).
        let samples = dawsu_audio::decode(&fixture.path(file)).unwrap().samples.to_vec();
        assert_eq!(samples[..2], [amplitude; 2]);
        assert!(samples.len() >= 2 * 1200 && samples[2..].iter().all(|s| *s == 0.0), "{}", samples.len());
    }
    app.generate();
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let replacement = app.save_export.output_review.as_ref().unwrap_or_else(|| panic!("{:?}", app.shell.error));
    assert_eq!(replacement.mix_paths().map(|path| path.file_name().unwrap().to_str().unwrap()).collect::<Vec<_>>(), names);
    assert_eq!(std::fs::read(&map).unwrap(), body);
    assert_eq!(std::fs::read(&path).unwrap(), export);
}

#[test]
fn bookmark_commands_navigate_imported_and_new_bookmarks_per_difficulty() {
    let fixture = Scratch::new("bookmark-commands");
    let first = fixture.path("first.osu");
    let second = fixture.path("second.osu");
    let map = include_str!("../../../tests/project-fixture.osu");
    let original = map.replace("[Metadata]", "[Editor]\nBookmarks: 100,500\n[Metadata]");
    std::fs::write(&first, &original).unwrap();
    std::fs::write(&second, map).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(fixture.path("projects"));
    open(&mut app, first.clone());

    app.seek(0.0);
    app.command("nextBookmark");
    assert_eq!(app.position_ms(), 100.0, "next bookmark should navigate to the first map bookmark");
    // The Inspector's pick follows the step: the editor names the bookmark it jumped to, once.
    assert_eq!(app.editor_view.bookmark_step.take(), Some(100.0));
    app.seek(1500.0);
    app.command("nextBookmark");
    assert_eq!(app.editor_view.bookmark_step, None, "a step with no bookmark to go to names none");
    app.seek(750.0);
    app.command("addBookmark");
    app.command("previousBookmark");
    assert_eq!(app.position_ms(), 500.0);
    app.command("nextBookmark");
    assert_eq!(app.position_ms(), 750.0);
    app.rename_bookmark(750.0, "Chorus".into()).unwrap();
    app.seek(1250.0);
    app.add_bookmark(Some("Break".into())).unwrap();
    open(&mut app, second.clone());
    app.seek(0.0);
    app.command("nextBookmark");
    assert_eq!(app.position_ms(), 0.0);
    open(&mut app, first.clone());
    let marks = app.document().unwrap().bookmarks();
    assert_eq!(marks[2].label.as_deref(), Some("Chorus"));
    assert_eq!(marks[3].label.as_deref(), Some("Break"));
    app.seek(500.0);
    app.command("nextBookmark");
    assert_eq!(app.position_ms(), 750.0);
    app.rename_bookmark(750.0, " ".into()).unwrap();
    assert_eq!(app.document().unwrap().bookmarks()[2].label, None);
    app.command("removeBookmark");
    for time in [100.0, 500.0, 1250.0] {
        app.remove_bookmark(time).unwrap();
    }
    open(&mut app, first.clone());
    assert!(app.document().unwrap().bookmarks().is_empty(), "the saved empty list overrides imported marks");
    assert_eq!(std::fs::read(&first).unwrap(), original.as_bytes());
    assert_eq!(std::fs::read(&second).unwrap(), map.as_bytes());
}

#[test]
fn add_lane_registers_a_new_sample_before_the_watcher_runs() {
    let fixture = Scratch::new("add-lane-immediate");
    let path = fixture.path("first.osu");
    let map = b"osu file format v14\n[General]\nAudioFilename: song.wav\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    std::fs::write(&path, map).unwrap();
    let mut app = Application::headless();
    open(&mut app, path.clone());
    let path = path.canonicalize().unwrap();
    let lane = SampleIdentity::File("late.WAV".into());
    std::fs::write(fixture.path("late.WAV"), wav).unwrap();
    std::fs::write(fixture.path("song.wav"), wav).unwrap();
    assert!(!app.document().unwrap().composer.lanes.contains(&lane));
    assert!(app.scan_lane_add_candidates(&path).unwrap().contains(&lane));
    // No poll occurs between copy and explicit Add.
    app.show_lane(&path, &lane).unwrap();
    let doc = app.document().unwrap();
    assert_eq!(doc.composer.lanes[app.editor_view.active_lane], lane);
    assert!(app.playback.samples.contains_key(&lane));
    assert!(!app.is_dirty());
    assert!(!app.scan_lane_add_candidates(&path).unwrap().contains(&lane));
    app.command("undo");
    assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden(&lane));
    assert!(app.scan_lane_add_candidates(&path).unwrap().contains(&lane));
    app.command("redo");
    assert!(!app.document().unwrap().composer.hitsounds().is_lane_hidden(&lane));
    assert_eq!(std::fs::read(&path).unwrap(), map);
    assert_eq!(std::fs::read(fixture.path("late.WAV")).unwrap(), wav);
}

#[test]
fn a_hitsounds_diff_with_no_project_opens_in_hs_mode_with_grid_snap() {
    // A fresh install (or another PC) has no project for the mapper's [Hitsounds] diff: it is
    // still a Hitsounds diff, not a gameplay diff whose objects bound where hits can go.
    for (version, hs) in [("Hitsounds", true), ("hitsounds 2", true), ("Hitsounds Extra", false), ("HitsoundsX", false), ("Insane", false)] {
        let fixture = Scratch::new("hs-diff-no-project");
        let path = fixture.path("map.osu");
        let map = format!("osu file format v14\n[Metadata]\nVersion:{version}\n[TimingPoints]\n0,500,4,1,0,80,1,0\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n");
        std::fs::write(&path, map).unwrap();
        wav(&fixture.path("soft-hitwhistle2.wav"), 1000);
        let mut app = Application::headless();
        app.doc_session.project_root = Some(fixture.path("projects"));
        open(&mut app, path);
        let doc = app.document().unwrap();
        assert_eq!(doc.hs_mode, hs, "{version}");
        // Grid snap is the default on every first open (owner, 2026-12-12).
        assert_eq!(doc.composer.snap_mode, dawsu_editor::tempo::SnapMode::Grid, "{version}");
        let visible: Vec<_> = doc
            .composer
            .hitsounds()
            .lanes()
            .iter()
            .filter(|l| !doc.composer.hitsounds().is_lane_hidden(&l.identity))
            .map(|l| crate::lane_name(&l.identity))
            .collect();
        assert_eq!(visible, vec!["normal-hitnormal", "normal-hitclap"], "{version}: only the lanes with hits");
    }
}

#[test]
fn fresh_gameplay_diff_opens_with_grid_snap_and_used_lanes_only_and_persists_overrides() {
    let fixture = Scratch::new("task1-path3-defaults");
    let path = fixture.path("map.osu");
    let map = b"osu file format v14\n[TimingPoints]\n0,500,4,1,0,80,1,0\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";
    std::fs::write(&path, map).unwrap();
    let projects = fixture.path("projects");
    let mut app = Application::headless();
    app.doc_session.project_root = Some(projects);
    open(&mut app, path.clone());

    let doc = app.document().unwrap();
    assert_eq!(doc.composer.snap_mode, dawsu_editor::tempo::SnapMode::Grid, "Grid snap is the default on a first open");
    let visible: Vec<_> = doc
        .composer
        .hitsounds()
        .lanes()
        .iter()
        .filter(|l| !doc.composer.hitsounds().is_lane_hidden(&l.identity))
        .map(|l| crate::lane_name(&l.identity))
        .collect();
    assert_eq!(visible, vec!["normal-hitnormal", "normal-hitclap"]);

    // Switch to Objects snap and unhide every lane, then save session and reopen:
    // both Objects snap and the empty hidden_lanes list must persist.
    let doc = app.doc_session.document.as_mut().unwrap();
    doc.composer.snap_mode = dawsu_editor::tempo::SnapMode::Objects;
    doc.composer.history.update_external(|hits| {
        hits.restore_hidden_lanes(std::iter::empty());
    });
    app.save_session().unwrap();

    open(&mut app, path.clone());
    let doc = app.document().unwrap();
    assert_eq!(doc.composer.snap_mode, dawsu_editor::tempo::SnapMode::Objects);
    assert_eq!(doc.composer.hitsounds().hidden_lanes().count(), 0);
}

#[test]
fn live_reload_preserves_unsaved_snap_mode_and_unhidden_lanes() {
    let fixture = Scratch::new("task1-live-reload-preserve");
    let path = fixture.path("map.osu");
    let map_v1 = b"osu file format v14\n[TimingPoints]\n0,500,4,1,0,80,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    let map_v2 = b"osu file format v14\n[TimingPoints]\n0,500,4,1,0,80,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";
    std::fs::write(&path, map_v1).unwrap();
    let projects = fixture.path("projects");
    let mut app = Application::headless();
    app.doc_session.project_root = Some(projects);
    open(&mut app, path.clone());

    // Change snap_mode to Objects and unhide all lanes without saving the session first.
    {
        let doc = app.doc_session.document.as_mut().unwrap();
        doc.composer.snap_mode = dawsu_editor::tempo::SnapMode::Objects;
        doc.composer.snap_enabled = false;
        doc.composer.history.update_external(|hits| {
            hits.restore_hidden_lanes(std::iter::empty());
        });
    }

    // External tool updates .osu on disk; trigger a live reload.
    std::fs::write(&path, map_v2).unwrap();
    app.reload_from_disk();
    wait(&mut app);

    let doc = app.document().unwrap();
    assert_eq!(doc.composer.hitsounds().moments().len(), 2);
    assert_eq!(doc.composer.snap_mode, dawsu_editor::tempo::SnapMode::Objects);
    assert!(!doc.composer.snap_enabled);
    assert_eq!(doc.composer.hitsounds().hidden_lanes().count(), 0);
}

#[test]
fn deleting_a_lane_preserves_its_file_and_supports_undo_reopen_and_add() {
    let fixture = Scratch::new("delete-lane");
    let path = fixture.path("first.osu");
    let other = fixture.path("second.osu");
    let sample = fixture.path("soft-hitclap.wav");
    let original = b"osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,2,1,75,1,0\r\n[HitObjects]\r\n256,192,1000,1,8,0:0:0:75:\r\n256,192,2000,1,0,0:0:0:50:\r\n";
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    std::fs::write(&sample, wav).unwrap();
    std::fs::write(&path, original).unwrap();
    std::fs::write(&other, original).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(fixture.path("projects"));
    open(&mut app, path.clone());
    let path = path.canonicalize().unwrap();
    let lane = dawsu_hitsounding::rules::read_sample_file_name("soft-hitclap.wav").unwrap();
    let protected = app.document().unwrap().composer.hitsounds().moments()[1].hits().next().unwrap().clone();
    app.set_normal_protection(true);
    let revision = app.document().unwrap().composer.history.version();
    assert!(app.delete_lane(&path, &protected, revision).is_err());
    assert!(app.delete_lane(&path, &lane, revision + 1).is_err());
    assert!(!app.is_dirty());

    app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|row| row == &lane).unwrap();
    let hidden = |app: &Application| app.document().unwrap().composer.hitsounds().is_lane_hidden(&lane);
    let has_hit = |app: &Application| app.document().unwrap().composer.hitsounds().moments()[0].has_hit(&lane);
    app.delete_lane(&path, &lane, revision).unwrap();
    assert!(hidden(&app));
    assert!(!has_hit(&app));
    assert_ne!(app.document().unwrap().composer.lanes[app.editor_view.active_lane], lane);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    // Simulates a watcher payload that arrives after Delete, including after a later rescan.
    app.register_added_samples(vec![("soft-hitclap.wav".into(), dawsu_audio::decode(&sample).unwrap())]);
    assert!(hidden(&app));
    app.command("undo");
    assert!(!hidden(&app) && has_hit(&app));
    app.command("redo");
    assert!(hidden(&app) && !has_hit(&app));

    app.save_with_backups(fixture.path("backups"));
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(!app.is_dirty());
    open(&mut app, other.clone());
    assert!(!hidden(&app) && has_hit(&app));
    open(&mut app, path.clone());
    assert!(hidden(&app) && !has_hit(&app));
    assert!(app.lane_add_candidates().contains(&lane));
    app.show_lane(&path, &lane).unwrap();
    assert!(!hidden(&app) && !has_hit(&app));
    assert_eq!(app.document().unwrap().composer.lanes[app.editor_view.active_lane], lane);
    assert!(!app.is_dirty(), "showing an empty lane never dirties the map");
    app.command("undo");
    assert!(hidden(&app));
    app.command("redo");
    assert!(!hidden(&app));
    assert_eq!(std::fs::read(sample).unwrap(), wav);
    assert_eq!(std::fs::read(other).unwrap(), original);
}

#[test]
fn lane_layout_is_read_per_difficulty_without_writing_the_map() {
    let fixture = Scratch::new("lane-layout");
    let path = fixture.path("first.osu");
    let other = fixture.path("second.osu");
    let original = include_bytes!("../../../tests/project-fixture.osu");
    std::fs::write(&path, original).unwrap();
    std::fs::write(&other, original).unwrap();
    let projects = fixture.path("projects");
    let mut app = Application::headless();
    app.doc_session.project_root = Some(projects.clone());
    let mut project = project::Project::load(&projects, None, &path.canonicalize().unwrap()).unwrap();
    let settings = project::SessionSettings {
        lane_layout: Some(project::LaneLayout {
            folder_order: vec!["drum".into(), "normal".into(), "soft".into()],
            collapsed_folders: ["normal".into()].into(),
            collapsed_families: ["soft-hitclap".into()].into(),
            lane_colours: Default::default(),
            ..Default::default()
        }),
        ..Default::default()
    };
    project.save(settings.clone()).unwrap();
    open(&mut app, path.clone());
    assert_eq!(app.document().unwrap().lane_layout(), settings.lane_layout.as_ref());
    let updated = LaneLayout {
        folder_order: vec!["soft".into(), "drum".into(), "normal".into()],
        collapsed_folders: ["drum".into()].into(),
        collapsed_families: ["normal-hitfinish".into()].into(),
        lane_colours: [("Skin|normal-hitclap".into(), "#e65420".into())].into(),
        folder_colours: Default::default(),
        lane_names: [("Skin|normal-hitclap".into(), "Backup snare".into())].into(),
        lane_order: vec!["Skin|normal-hitclap".into(), "Skin|normal-hitnormal".into()],
        plain_list: false,
    };
    app.set_lane_layout(updated.clone()).unwrap();
    app.save_session().unwrap();
    open(&mut app, other);
    assert!(app.document().unwrap().lane_layout().is_none());
    app.save_session().unwrap();
    open(&mut app, path.clone());
    assert_eq!(app.document().unwrap().lane_layout(), Some(&updated));
    assert_eq!(std::fs::read(path).unwrap().as_slice(), original);
}

#[test]
fn explicit_play_start_keeps_the_return_point_when_seeking() {
    let fixture = Scratch::new("play-start");
    let path = fixture.path("test.osu");
    std::fs::write(&path, include_bytes!("../../../tests/project-fixture.osu")).unwrap();
    let mut app = Application::headless();
    app.doc_session.document = Some(Document::read(&path).unwrap());
    app.seek(700.0);
    app.play_pause_from(Some(500.0));
    assert_eq!(app.position_ms(), 500.0);
    assert_eq!(app.playback.return_position, 500.0);
    app.seek(850.0);
    assert_eq!(app.playback.return_position, 500.0);
    app.play_pause_from(None);
    assert_eq!(app.playback.return_position, 850.0);
}

#[test]
fn replacing_a_lane_keeps_the_slot_and_saves_a_playable_new_backing_sample() {
    let scratch = Scratch::new("lane-replacement");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("test.osu");
    let sibling = folder.join("other.osu");
    let original_hit = "256,192,1000,1,0,1:1:1:67:";
    let unrelated_hit = "320,192,1250,1,8,2:2:0:91:";
    let source = include_str!("../../../tests/project-fixture.osu").replace("256,192,1000,1,8,0:0:0:0:", &format!("{original_hit}\n{unrelated_hit}"));
    let sibling_bytes = source.replace(original_hit, "256,192,1000,1,0,1:1:3:67:");
    std::fs::write(&map, &source).unwrap();
    std::fs::write(&sibling, &sibling_bytes).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";
    let mut quieter = wav.to_vec();
    *quieter.last_mut().unwrap() = 0x20;
    let external = scratch.path("replacement.wav");
    let backing = folder.join("normal-hitnormal4.wav");
    std::fs::write(&external, &quieter).unwrap();
    for name in ["normal-hitnormal.wav", "normal-hitnormal2.wav"] {
        std::fs::write(folder.join(name), wav).unwrap();
    }

    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    let old = dawsu_hitsounding::rules::read_sample_file_name("normal-hitnormal.wav").unwrap();
    let new = dawsu_hitsounding::rules::read_sample_file_name("normal-hitnormal4.wav").unwrap();
    app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &old).unwrap();
    let map_key = app.document().unwrap().path.clone();
    assert!(app.replace_lane_sample(&sibling, &old, &external).is_err());
    assert!(app.replace_lane_sample(&map_key, &new, &external).is_err());
    assert!(!backing.exists());
    app.replace_lane_sample(&map_key, &old, &external).unwrap();
    let composer = &app.document().unwrap().composer;
    assert_eq!(composer.lanes[app.editor_view.active_lane], new);
    assert_eq!(composer.hitsounds().lane_slot(&new), Some(&old));
    assert!(composer.hitsounds().moments()[0].hits().any(|sample| sample == &new));
    assert_eq!(composer.hitsounds().moments()[0].volume(), 67);
    assert!(app.is_dirty());
    assert_eq!(app.clip_for_lane(&new).unwrap().samples[0], 0.25);
    // The new backing sample is a pending file until a Save plays it.
    assert!(!backing.exists());
    assert_eq!(app.document().unwrap().pending.get("normal-hitnormal4.wav").map(|file| std::fs::read(&file.path).unwrap()), Some(quieter.clone()));
    assert_eq!(std::fs::read(&map).unwrap(), source.as_bytes());

    app.command("undo");
    let composer = &app.document().unwrap().composer;
    assert_eq!(composer.lanes[app.editor_view.active_lane], old);
    assert!(composer.hitsounds().moments()[0].hits().any(|sample| sample == &old));
    assert!(composer.hitsounds().lane_slot(&new).is_none());
    assert!(!app.is_dirty());
    app.command("redo");
    assert_eq!(app.document().unwrap().composer.lanes[app.editor_view.active_lane], new);

    app.save_with_backups(scratch.path("backups"));
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(!app.is_dirty());
    let saved = std::fs::read(&map).unwrap();
    assert!(saved.windows(unrelated_hit.len()).any(|window| window == unrelated_hit.as_bytes()));
    assert_eq!(std::fs::read(&sibling).unwrap(), sibling_bytes.as_bytes());
    assert_eq!(std::fs::read(&external).unwrap(), quieter);
    assert_eq!(std::fs::read(folder.join("normal-hitnormal.wav")).unwrap(), wav);
    // The Save wrote the new backing sample because the difficulty plays it.
    assert_eq!(std::fs::read(&backing).unwrap(), quieter);

    let mut reopened = Application::headless();
    reopened.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut reopened, map);
    let hits = reopened.document().unwrap().composer.hitsounds();
    assert_eq!(hits.lane_slot(&new), Some(&old));
    assert!(hits.moments()[0].hits().any(|sample| sample == &new));
    assert_eq!(reopened.clip_for_lane(&new).unwrap().samples[0], 0.25);
}

#[test]
#[allow(clippy::disallowed_methods)]
fn add_numbered_layers_skips_reserved_indexes_and_preserves_mapset_files() {
    let scratch = Scratch::new("numbered-layers");
    let folder = scratch.path("mapset");
    let defaults = scratch.path("skin");
    for directory in [&folder, &defaults] {
        std::fs::create_dir(directory).unwrap();
    }
    let map = folder.join("test.osu");
    let sibling = folder.join("other.osu");
    let original = include_bytes!("../../../tests/project-fixture.osu");
    let other = include_str!("../../../tests/project-fixture.osu").replace("256,192,1000,1,8,0:0:0:0:", "256,192,1000,1,8,1:2:3:50:");
    std::fs::write(&map, original).unwrap();
    std::fs::write(&sibling, &other).unwrap();
    let tone = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    let occupied = folder.join("SOFT-HITCLAP2.wav");
    std::fs::write(&occupied, tone).unwrap();
    std::fs::write(folder.join("drum-hitfinish7.wav"), tone).unwrap();
    let default_file = defaults.join("soft-hitclap.wav");
    std::fs::write(&default_file, tone).unwrap();

    let mut app = Application::headless();
    app.shell.preferences.default_samples = defaults;
    open(&mut app, map.clone());
    let family = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(0) };
    app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &family).unwrap();
    let before = dawsu_osu_format::list_folder(&folder).unwrap();
    app.command("addNumberedLayer");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    // A new layer is a pending file: the mapset holds nothing new until a Save plays it.
    let first = folder.join("soft-hitclap8.wav");
    assert!(!first.exists());
    assert_eq!(app.document().unwrap().pending.get("soft-hitclap8.wav").map(|file| std::fs::read(&file.path).unwrap()), Some(tone.to_vec()));

    let mut quieter = tone.to_vec();
    *quieter.last_mut().unwrap() = 0x20;
    std::fs::write(&default_file, &quieter).unwrap();
    app.command("addNumberedLayer");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    // The next layer takes the next index, though the first is not on disk.
    assert!(!folder.join("soft-hitclap9.wav").exists());
    assert!(app.document().unwrap().pending.get("soft-hitclap9.wav").is_some());
    assert_eq!(dawsu_osu_format::list_folder(&folder).unwrap(), before);
    assert_eq!(std::fs::read(&occupied).unwrap(), tone);
    assert_eq!(std::fs::read(&map).unwrap(), original);
    assert_eq!(std::fs::read_to_string(&sibling).unwrap(), other);
    assert!(!app.is_dirty());
    let first_lane = dawsu_hitsounding::rules::read_sample_file_name("soft-hitclap8.wav").unwrap();
    let second_lane = dawsu_hitsounding::rules::read_sample_file_name("soft-hitclap9.wav").unwrap();
    {
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.add(1000.0, first_lane.clone(), 100, 0.0);
        composer.add(1500.0, second_lane.clone(), 80, 0.0);
    }
    assert_eq!(app.clip_for_lane(&first_lane).unwrap().samples, [0.5]);
    assert_eq!(app.clip_for_lane(&second_lane).unwrap().samples, [0.25]);
    let cues = app.scheduled_sounds(app.document().unwrap());
    assert!(cues.iter().any(|c| c.at_ms == 1000.0 && c.clip.samples == [0.5]));
    assert!(cues.iter().any(|c| c.at_ms == 1500.0 && c.clip.samples == [0.25]));
}
