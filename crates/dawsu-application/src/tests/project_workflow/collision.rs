use super::*;
use dawsu_hitsounding::model::DrumStrike;
use std::fs;

fn fresh(root: &Path) -> Application {
    let mut app = Application::headless_with_projects(root.join("data"));
    app.shell.preferences.hitsound_library = Some(root.join("library"));
    open(&mut app, root.join("map/a.osu"));
    app
}

fn fixture(root: &Path) -> Application {
    let dir = root.join("map");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.osu"), include_bytes!("../../../tests/project-fixture.osu")).unwrap();
    wav(&dir.join("a.wav"), 4096);
    let mut app = fresh(root);
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Repeated lane", |hits| {
        for (time, volume, velocity) in [(10000., 80, 68), (10000.25, 40, 69)] {
            let lane = SampleIdentity::File("a.wav".into());
            let id = hits.add_moment(dawsu_foundation::SongTime::from_ms(time), volume);
            hits.add_hit_with_volume(id, lane.clone(), volume);
            assert!(hits.set_strike(id, &lane, DrumStrike { velocity, row_id: Some(format!("row-{velocity}")) }));
        }
    });
    app
}

fn check(app: &Application, second: i32) {
    check_strength(app, second, 69);
}

fn check_strength(app: &Application, second: i32, velocity: u8) {
    let doc = app.document().unwrap();
    assert!(doc.project_save_block.is_none(), "{:?}", doc.project_save_block);
    assert!(doc.hs_mode);
    assert!(app.warnings().iter().any(|w| w == crate::gain_recovery::DOWNGRADE_WARNING));
    let hits = doc.composer.hitsounds();
    let mut events = Vec::new();
    for m in hits.moments().iter().filter(|m| m.time().ms() >= 10000.) {
        for lane in m.hits() {
            assert_eq!(lane, &SampleIdentity::File("a.wav".into()));
            let strike = m.strike(lane).unwrap();
            assert_eq!(strike.row_id, Some(format!("row-{}", strike.velocity)));
            events.push((m.time().ms(), m.hit_volume(lane), strike.velocity));
        }
    }
    assert_eq!(events, [(10000., 80, 68), (10000.25, second, velocity)]);
    assert_eq!(doc.file.hit_objects().len(), 2);
}

#[test]
fn collision_same_lane_restart_edit_and_switch() {
    let tmp = Scratch::new("source-repeat");
    let root = tmp.dir();
    let mut app = fixture(root);
    save_through_summary(&mut app, root.join("backups"));
    let map = root.join("map/a.osu");
    let original = fs::read(&map).unwrap();
    let project = app.doc_session.project.as_ref().unwrap().path().to_owned();
    let data: serde_json::Value = serde_json::from_slice(&fs::read(&project).unwrap()).unwrap();
    assert_eq!(data["version"], 2);
    let archive = project.parent().unwrap().join("source-moments");
    let mut archived = 0;
    for file in fs::read_dir(root.join("map")).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")) {
        let bytes = fs::read(file).unwrap();
        assert_eq!(fs::read(archive.join(dawsu_foundation::digest::sha256_hex(&bytes))).unwrap(), bytes);
        archived += 1;
    }
    assert_eq!(archived, 2);
    let copies = fs::read_dir(&archive).unwrap();
    assert!(copies.flatten().any(|e| fs::read(e.path().join("map.osu")).is_ok_and(|bytes| bytes == original) && e.path().join("project.json").is_file()));
    for _ in 0..2 {
        app = fresh(root);
        check(&app, 40);
        save_through_summary(&mut app, root.join("backups"));
        assert_eq!(fs::read(&map).unwrap(), original);
    }
    for other in [root.join("map/sibling.osu"), root.join("other.osu")] {
        fs::write(&other, include_bytes!("../../../tests/project-fixture.osu")).unwrap();
        open(&mut app, other);
        open(&mut app, map.clone());
        check(&app, 40);
    }
    app.doc_session.document.as_mut().unwrap().composer.apply("Only second", |hits| {
        let i = hits.moments().iter().position(|m| m.time().ms() == 10000.25).unwrap();
        hits.set_hit_volume(dawsu_hitsounding::MomentId(i), &SampleIdentity::File("a.wav".into()), 27);
    });
    save_through_summary(&mut app, root.join("backups"));
    check(&fresh(root), 27);
}

#[test]
fn collision_survives_a_crash_after_reopening() {
    let tmp = Scratch::new("source-repeat-crash");
    let root = tmp.dir();
    let mut app = fixture(root);
    save_through_summary(&mut app, root.join("backups"));
    let map = fs::read(root.join("map/a.osu")).unwrap();
    app = fresh(root);
    app.doc_session.document.as_mut().unwrap().composer.apply("Only second", |hits| {
        let i = hits.moments().iter().position(|m| m.time().ms() == 10000.25).unwrap();
        hits.set_hit_volume(dawsu_hitsounding::MomentId(i), &SampleIdentity::File("a.wav".into()), 27);
    });
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    drop(app);
    let mut app = Application::headless_with_projects(root.join("data"));
    app.restore_recovery(&offer.id).unwrap();
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    check(&app, 27);
    app.command("undo");
    check(&app, 40);
    app.command("redo");
    save_through_summary(&mut app, root.join("backups"));
    check(&app, 27);
    assert_ne!(fs::read(root.join("map/a.osu")).unwrap(), map);
    check(&fresh(root), 27);
}

#[test]
fn collision_invalid_recovery_protects_files() {
    let tmp = Scratch::new("source-invalid");
    let root = tmp.dir();
    let mut app = fixture(root);
    save_through_summary(&mut app, root.join("backups"));
    let project = app.doc_session.project.as_ref().unwrap().path().to_owned();
    let original = fs::read(&project).unwrap();
    drop(app);
    let sample = root.join("map/a.wav");
    let sound = fs::read(&sample).unwrap();
    let map = root.join("map/a.osu");
    let chart = fs::read(&map).unwrap();
    for case in ["missing", "changed", "ambiguous", "time", "external"] {
        let mut data: serde_json::Value = serde_json::from_slice(&original).unwrap();
        let moments = data["settings"]["gain_recovery"]["current"]["moments"].as_array_mut().unwrap();
        match case {
            "missing" => fs::remove_file(&sample).unwrap(),
            "changed" => wav(&sample, 5000),
            "ambiguous" => moments.push(moments[0].clone()),
            "time" => moments[0]["source_moments"][1]["time_bits"] = serde_json::json!(10001f64.to_bits()),
            // osu! moved the shared circle, so nothing says which hits are its own.
            _ => {
                let text = String::from_utf8(chart.clone()).unwrap();
                assert!(text.contains("256,192,10000,"), "{text}");
                fs::write(&map, text.replace("256,192,10000,", "256,192,10040,")).unwrap();
            }
        }
        let bytes = serde_json::to_vec(&data).unwrap();
        fs::write(&project, &bytes).unwrap();
        let before = fs::read(&map).unwrap();
        let mut failed = fresh(root);
        assert!(failed.document().unwrap().project_save_block.is_some(), "{case}");
        failed.save_with_backups(root.join("backups"));
        wait(&mut failed);
        assert!(failed.error().is_some());
        assert_eq!(fs::read(&map).unwrap(), before);
        assert_eq!(fs::read(&project).unwrap(), bytes);
        drop(failed);
        fs::write(&project, &original).unwrap();
        fs::write(&sample, &sound).unwrap();
        fs::write(&map, &chart).unwrap();
        check(&fresh(root), 40);
    }
}

#[test]
fn collision_opens_and_saves_after_a_change_elsewhere_in_osu() {
    for with_times in [true, false] {
        let tmp = Scratch::new("source-elsewhere");
        let root = tmp.dir();
        let mut app = fixture(root);
        save_through_summary(&mut app, root.join("backups"));
        let project = app.doc_session.project.as_ref().unwrap().path().to_owned();
        drop(app);
        if !with_times {
            forget_circle_times(&project);
        }
        let map = root.join("map/a.osu");
        let chart = fs::read(&map).unwrap();
        fs::write(&map, [chart.as_slice(), b"\n"].concat()).unwrap();
        let changed = fs::read(&map).unwrap();
        let mut app = fresh(root);
        check(&app, 40);
        assert_eq!(fs::read(&map).unwrap(), changed);
        save_through_summary(&mut app, root.join("backups"));
        check(&app, 40);
        check(&fresh(root), 40);
    }
}

#[test]
fn collision_interrupted_publication() {
    if let Some(dir) = std::env::var_os("DAWSU_COLLISION_CHILD") {
        let root = PathBuf::from(dir);
        let mut app = fixture(&root);
        app.set_hs_mode(false);
        app.doc_session.document.as_mut().unwrap().composer.apply("Previous loose value", |hits| {
            let i = hits.moments().iter().position(|m| m.time().ms() == 10000.25).unwrap();
            hits.set_hit_volume(dawsu_hitsounding::MomentId(i), &SampleIdentity::File("a.wav".into()), 31);
        });
        save_through_summary(&mut app, root.join("backups"));
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(app.doc_session.project.as_ref().unwrap().path()).unwrap()).unwrap()["version"], 1);
        app.doc_session.document.as_mut().unwrap().composer.apply("New loose value", |hits| {
            let i = hits.moments().iter().position(|m| m.time().ms() == 10000.25).unwrap();
            hits.set_hit_volume(dawsu_hitsounding::MomentId(i), &SampleIdentity::File("a.wav".into()), 40);
        });
        app.set_hs_mode(true);
        crate::tests::STOP_SAVE_AT.set(std::env::var("DAWSU_COLLISION_STOP").unwrap()).unwrap();
        save_through_summary(&mut app, root.join("backups"));
        panic!("missed checkpoint");
    }
    for point in ["before-commit", "after-commit"] {
        let tmp = Scratch::new("source-interrupt");
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env("DAWSU_COLLISION_CHILD", tmp.dir())
            .env("DAWSU_COLLISION_STOP", point)
            .status()
            .unwrap();
        assert_eq!(result.code(), Some(73));
        check(&fresh(tmp.dir()), 40);
    }
}

#[test]
fn collision_export_plays_both_sources_once() {
    let tmp = Scratch::new("source-export");
    let root = tmp.dir();
    let mut app = fixture(root);
    let target = root.join("map/target.osu");
    fs::write(&target, include_str!("../../../tests/project-fixture.osu").replace("Version:Hard", "Version:Target").replace(",1000,", ",10000,")).unwrap();
    save_through_summary(&mut app, root.join("backups"));
    let mut app = fresh(root);
    check(&app, 40);
    app.request_export_preview(crate::ExportOptions { targets: vec![target.canonicalize().unwrap()], ..Default::default() }).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.export_status().running || app.export_status().waiting {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let status = app.export_status();
    assert_eq!(status.error, None);
    app.run_export_in(status.preview.unwrap().id, root.join("backups")).unwrap();
    wait(&mut app);
    assert_eq!(app.export_status().write_error, None);
    let mut imported = Application::headless();
    open(&mut imported, target);
    let cues = imported.playback_cues(imported.document().unwrap()).0;
    let peak: f32 = cues.iter().map(|cue| cue.clip.samples[0] * cue.gain).sum();
    assert!((peak - 4096.0 / 32768.0 * 1.2).abs() < 0.0001, "export peak {peak} across {} cues", cues.len());
}

#[test]
fn collision_archive_matches_unlinked_project() {
    let tmp = Scratch::new("source-unlink");
    let root = tmp.dir();
    let mut app = fixture(root);
    let set = root.join("kick.dawsuset");
    fs::write(&set, crate::sound_sets::tests::set_text("Kick", &[("drum-hitnormal.wav", 8000), ("drum-hitclap.wav", 4000)])).unwrap();
    let map = app.document().unwrap().path.clone();
    app.seek(1000.);
    app.place_sound_set_file(&map, &set).unwrap();
    save_through_summary(&mut app, root.join("backups"));
    let chart = fs::read(&map).unwrap();
    assert_eq!(fresh(root).document().unwrap().composer.hitsounds().placements().len(), 1);
    let project = app.doc_session.project.as_ref().unwrap().path().to_owned();
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let id = composer.hitsounds().placements()[0].id;
    composer.unlink_placement(id);
    composer.apply("Change only the MIDI strength", |hits| {
        let i = hits.moments().iter().position(|m| m.time().ms() == 10000.25).unwrap();
        assert!(hits.set_strike(
            dawsu_hitsounding::MomentId(i),
            &SampleIdentity::File("a.wav".into()),
            DrumStrike { velocity: 71, row_id: Some("row-71".into()) }
        ));
    });
    save_through_summary(&mut app, root.join("backups"));
    drop(app);
    assert_eq!(fs::read(&map).unwrap(), chart);
    let verify = || {
        let loaded = fresh(root);
        check_strength(&loaded, 40, 71);
        let hits = loaded.document().unwrap().composer.hitsounds();
        assert!(hits.placements().is_empty(), "removed link returned");
        let m = hits.moments().iter().find(|m| m.time().ms() == 10000.25).unwrap();
        assert_eq!(m.strike(&SampleIdentity::File("a.wav".into())).unwrap().velocity, 71);
    };
    verify();
    let pair = fs::read_dir(project.parent().unwrap().join("source-moments"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|dir| fs::read_to_string(dir.join("project.json")).is_ok_and(|s| s.contains("row-71")))
        .unwrap();
    assert_eq!(fs::read(pair.join("map.osu")).unwrap(), chart);
    fs::copy(pair.join("project.json"), project).unwrap();
    verify();
}
