use super::*;

#[test]
fn sample_added_to_open_map_is_playable_without_losing_edits_or_redo() {
    let scratch = Scratch::new("sample-watch");
    let map = scratch.path("test.osu");
    let original = include_bytes!("../../../tests/project-fixture.osu");
    std::fs::write(&map, original).unwrap();
    let mut app = Application::headless();
    open(&mut app, map.clone());

    let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(0) };
    {
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.add(1500.0, clap.clone(), 80, 0.0);
        composer.add(2000.0, clap, 80, 0.0);
        composer.undo();
    }
    let name = "soft-hitfinish2.wav";
    let wave = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    std::fs::write(scratch.path(name), wave).unwrap();
    let lane = dawsu_hitsounding::rules::read_sample_file_name(name).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.clip_for_lane(&lane).is_none() {
        app.poll();
        assert!(Instant::now() < deadline, "new sample did not become playable");
        std::thread::sleep(Duration::from_millis(10));
    }
    let document = app.document().unwrap();
    assert!(document.files.iter().any(|file| file == name));
    assert!(document.composer.lanes.contains(&lane));
    assert!(document.composer.dirty());
    assert!(document.composer.history.can_redo());
    assert_eq!(document.composer.history.steps(), ["Draw hit", "Draw hit"]);

    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.redo();
    assert!(composer.hitsounds().lane(&lane).is_some());
    assert!(composer.hitsounds().moments().iter().any(|m| m.time().ms() == 2000.0));
    composer.add(1000.0, lane, 100, 0.0);
    let document = app.document().unwrap();
    let cues = app.scheduled_sounds(document);
    assert!(cues.iter().any(|cue| cue.at_ms == 1000.0 && cue.clip.samples == [0.5]));
    assert_eq!(std::fs::read(map).unwrap(), original);
}

#[test]
fn repeating_an_endpoint_shortcut_seeks_to_the_song_boundary() {
    use dawsu_editor::keys::{Key, Mods};
    let scratch = Scratch::new("endpoint-shortcuts");
    let map = scratch.path("Hard.osu");
    let original = b"osu file format v14\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";
    std::fs::write(&map, original).unwrap();
    let mut app = Application::headless();
    open(&mut app, map.clone());
    let press = |app: &mut Application, key| app.key(KeyChord::new(key, Mods::NONE));
    press(&mut app, Key::Z);
    assert_eq!(app.position_ms(), 1000.0);
    press(&mut app, Key::Z);
    assert_eq!(app.position_ms(), 0.0);
    press(&mut app, Key::V);
    assert_eq!(app.position_ms(), 2000.0);
    press(&mut app, Key::V);
    assert_eq!(app.position_ms(), 4000.0);
    assert!(!app.is_dirty());

    let lane = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(0) };
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.add(800.0, lane.clone(), 40, 0.0);
    composer.add(2200.0, lane, 60, 0.0);
    press(&mut app, Key::Z);
    assert_eq!(app.position_ms(), 800.0);
    app.playback.last_endpoint_jump = Some((true, Instant::now() - Duration::from_millis(401)));
    press(&mut app, Key::Z);
    assert_eq!(app.position_ms(), 800.0);
    press(&mut app, Key::V);
    assert_eq!(app.position_ms(), 2200.0, "changing direction starts a fresh jump");
    assert_eq!(std::fs::read(map).unwrap(), original);
}

#[test]
fn grid_alignment_shortcuts_shift_the_whole_selection_in_one_undo_step() {
    use dawsu_editor::keys::{Key, Mods};
    use dawsu_editor::tempo::SnapMode;

    let scratch = Scratch::new("grid-alignment");
    let map = scratch.path("Hard.osu");
    let original = b"osu file format v14\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n1150,360,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1200,1,0,0:0:0:0:\n256,192,1318,1,0,0:0:0:0:\n";
    std::fs::write(&map, original).unwrap();
    for (mode, next, previous) in [
        (SnapMode::Grid, [1150.0, 1320.0], [1125.0, 1295.0]),
        (SnapMode::GridRelative, [1150.0, 1320.0], [1125.0, 1295.0]),
        (SnapMode::Objects, [1200.0, 1370.0], [1000.0, 1170.0]),
    ] {
        let mut app = Application::headless();
        app.choose_key_preset("DAW");
        open(&mut app, map.clone());
        let lane = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(0) };
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.snap_mode = mode;
        composer.spacing = SnapSpacing::new(1, 4).unwrap();
        composer.add(1300.0, lane.clone(), 70, 0.0);
        composer.add(1130.0, lane.clone(), 40, 0.0);
        let moments = composer.hitsounds().moments();
        let selected: Vec<_> =
            moments.iter().enumerate().filter(|(_, moment)| moment.has_hit(&lane)).map(|(moment, _)| HitKey { moment, lane: lane.clone() }).collect();
        composer.selected.replace(selected);
        let state = |app: &Application| {
            let mut values: Vec<_> = app
                .document()
                .unwrap()
                .composer
                .hitsounds()
                .moments()
                .iter()
                .filter(|moment| moment.has_hit(&lane))
                .map(|moment| (moment.time().ms(), moment.hit_volume(&lane)))
                .collect();
            values.sort_by(|a, b| a.0.total_cmp(&b.0));
            values
        };
        let expected = |times: [f64; 2]| vec![(times[0], 40), (times[1], 70)];
        app.seek(500.0);
        app.key(KeyChord::new(Key::Space, Mods::ALT));
        assert_eq!(app.position_ms(), 1130.0);
        let mods = Mods::CTRL.union(Mods::ALT);
        app.key(KeyChord::new(Key::Right, mods));
        assert_eq!(state(&app), expected(next), "{mode:?}");
        app.key(KeyChord::new(Key::Left, mods));
        assert_eq!(state(&app), expected(previous), "{mode:?}");
        if mode == SnapMode::Objects {
            app.key(KeyChord::new(Key::Left, mods));
            assert_eq!(state(&app), expected(previous), "there is no earlier object");
        }
        app.command("undo");
        assert_eq!(state(&app), expected(next));
        app.command("undo");
        assert_eq!(state(&app), expected([1130.0, 1300.0]));
        assert_eq!(std::fs::read(&map).unwrap(), original);
    }
}

#[test]
fn transport_plays_numbered_map_additions_alongside_default_hitnormal() {
    let dir = Scratch::new("addition-playback");
    let folder = dir.path("mapset");
    let defaults = dir.path("skin");
    for path in [&folder, &defaults] {
        std::fs::create_dir(path).unwrap();
    }
    let map = folder.join("test.osu");
    let fixture = include_str!("../../../tests/project-fixture.osu").replace("256,192,1000,1,8,0:0:0:0:", "256,192,1000,1,14,1:2:2:50:");
    std::fs::write(&map, &fixture).unwrap();
    let header = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
    for (path, amplitude) in [
        (defaults.join("normal-hitnormal.wav"), 4096i16),
        (folder.join("soft-hitwhistle2.wav"), 8192),
        (folder.join("soft-hitfinish2.wav"), 12288),
        (folder.join("soft-hitclap2.wav"), 16384),
    ] {
        let mut wav = header.to_vec();
        wav.extend(amplitude.to_le_bytes());
        std::fs::write(path, wav).unwrap();
    }
    let loaded = load(&map, &defaults, &std::env::temp_dir().join("dawsu-headless"), &AtomicBool::new(false), None, None, None).unwrap();
    let mut app = Application::headless();
    app.doc_session.document = Some(loaded.document);
    app.playback.samples = loaded.samples;
    let mix = |app: &Application| {
        let mut mixer = dawsu_audio::Mixer::new(48_000);
        mixer.song = app.playback.song.clone();
        mixer.song_gain = app.playback_song_gain();
        mixer.cues = app.scheduled_sounds(app.document().unwrap());
        mixer.seek(1000.0);
        mixer.playing = true;
        let mut frame = [0.0];
        mixer.render(&mut frame, 1);
        (mixer.cues.len(), (frame[0] * 10_000.0).round() / 10_000.0)
    };
    // At 50%, a hitnormal plays at 40%, a whistle and a clap at 42% and a finish at 50%.
    assert_eq!(mix(&app), (4, 0.5525));
    let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(2) };
    let clip = app.clip_for_lane(&clap).unwrap();
    assert_eq!(clip.samples[0], 0.5);
    app.doc_session.document.as_mut().unwrap().composer.listen_muted.push(HitKey { moment: 0, lane: clap.clone() });
    assert_eq!(mix(&app), (3, 0.3425));

    app.doc_session.document.as_mut().unwrap().composer.listen_muted.clear();
    app.playback.song = Some(Arc::new(AudioClip { samples: vec![0.25; 48_002], channels: 1, sample_rate: 48_000 }));
    app.shell.preferences.song_gain = 1.0;
    assert_eq!(mix(&app), (4, 0.8025));
    app.set_song_solo(true);
    assert_eq!(mix(&app), (0, 0.25));
    app.solo(clap.clone());
    assert_eq!(mix(&app), (1, 0.46));
    app.shell.preferences.song_muted = true;
    assert_eq!(mix(&app), (1, 0.21), "explicit song mute takes priority");
    app.shell.preferences.song_muted = false;
    app.set_song_solo(false);
    assert_eq!(mix(&app), (1, 0.21), "lane solo suppresses the unsoloed song");
    app.solo(clap);
    assert_eq!(mix(&app), (4, 0.8025));
    assert!(!app.is_dirty());
    assert_eq!(std::fs::read(map).unwrap(), fixture.as_bytes());
}

#[test]
fn time_signatures_change_editor_bars_without_resnapping_or_writing_map_bytes() {
    let scratch = Scratch::new("editor-meter");
    let map = scratch.path("Hard.osu");
    let sessions = scratch.path("sessions");
    let original = b"osu file format v14\r\n\r\n[General]\r\nMode:0\r\n\r\n[TimingPoints]\r\n0,500,4,1,1,100,1,0\r\n4000,250,4,1,1,100,1,0\r\n\r\n[HitObjects]\r\n256,192,2000,1,0,0:0:0:0:\r\n";
    std::fs::write(&map, original).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(sessions.clone());
    open(&mut app, map.clone());
    app.set_time_signatures(vec![EditorTimeSignature { bar: 2, numerator: 7, denominator: 8 }]).unwrap();
    let document = app.document().unwrap();
    let point = SongTime::from_ms(3750.0);
    let (bar, meter) = document.editor_bar_at(point);
    assert_eq!((bar.bar, bar.beat, meter), (3, 1, (7, 8)));
    let (bar_at_red, red_meter) = document.editor_bar_at(SongTime::from_ms(4000.0));
    assert_eq!((bar_at_red.bar, bar_at_red.beat, red_meter), (4, 1, (7, 8)));
    assert_eq!(document.composer.tempo.snap(point, SnapSpacing::new(1, 1).unwrap()).ms(), 4000.0);
    assert!(!app.is_dirty());
    app.save_session().unwrap();
    let mut reopened = Application::headless();
    reopened.doc_session.project_root = Some(sessions);
    open(&mut reopened, map.clone());
    assert_eq!(reopened.document().unwrap().editor_bar_at(point), (bar, meter));
    assert_eq!(std::fs::read(&map).unwrap(), original);
}

#[test]
fn hs_mode_is_restored_per_difficulty_without_writing_map_bytes() {
    let fixture = Scratch::new("hs-mode-state");
    let a = fixture.path("Hard.osu");
    let b = fixture.path("Easy.osu");
    let original = include_bytes!("../../../tests/project-fixture.osu");
    for path in [&a, &b] {
        std::fs::write(path, original).unwrap();
    }
    let mut app = Application::headless();
    app.doc_session.project_root = Some(fixture.path("sessions"));
    open(&mut app, a.clone());
    app.set_hs_mode(true);
    assert!(!app.is_dirty());
    open(&mut app, b.clone());
    assert!(!app.document().unwrap().hs_mode);
    open(&mut app, a.clone());
    assert!(app.document().unwrap().hs_mode);
    app.set_hs_mode(false);
    app.save_session().unwrap();
    let mut reopened = Application::headless();
    reopened.doc_session.project_root = app.doc_session.project_root.clone();
    open(&mut reopened, a.clone());
    assert!(!reopened.document().unwrap().hs_mode);
    for path in [a, b] {
        assert_eq!(std::fs::read(path).unwrap(), original);
    }
}

#[test]
fn new_hitsound_difficulty_opens_with_hs_mode_enabled_by_default() {
    let fixture = Scratch::new("new-diff-hs-mode");
    let source_path = fixture.path("Artist - Title [Hard].osu");
    let original = include_bytes!("../../../tests/project-fixture.osu");
    std::fs::write(&source_path, original).unwrap();
    let sessions = fixture.path("sessions");

    let mut app = Application::headless();
    app.doc_session.project_root = Some(sessions.clone());
    open(&mut app, source_path);
    assert!(!app.document().unwrap().hs_mode);

    app.new_diff("Hitsounds".into());
    let wait = |app: &mut Application| {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    };
    wait(&mut app);
    let plan = app.save_export.output_review.as_ref().expect("new_diff prepares write plan");
    let created = plan.files[0].path.clone();
    app.apply_output();
    wait(&mut app);
    assert!(created.exists());

    let mut reopened = Application::headless();
    reopened.doc_session.project_root = Some(sessions);
    open(&mut reopened, created);
    assert!(reopened.document().unwrap().hs_mode, "new hitsound difficulty should open with hitsounding mode enabled by default");
}

#[test]
fn reopened_hs_ownership_removes_only_created_circles_and_survives_undo() {
    let scratch = Scratch::new("hs-circle-ownership");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("test.osu");
    let original = include_bytes!("../../../tests/project-fixture.osu");
    std::fs::write(&map, original).unwrap();
    let lane = SampleIdentity::File("voice.wav".into());
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    std::fs::write(folder.join("voice.wav"), wav).unwrap();

    let launch = || {
        let mut app = Application::headless();
        app.doc_session.project_root = Some(scratch.path("projects"));
        open(&mut app, map.clone());
        app
    };
    let wait = |app: &mut Application| {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    };
    let save = |app: &mut Application| {
        app.save_with_backups(scratch.path("backups"));
        wait(app);
    };
    let mut app = launch();
    app.set_hs_mode(true);
    // It rounds to the original, also centered circle's file time.
    app.doc_session.document.as_mut().unwrap().composer.add(1000.25, lane.clone(), 67, 0.0);
    save(&mut app);
    let saved = std::fs::read(&map).unwrap();
    assert_eq!(app.document().unwrap().file.hit_objects().len(), 2);

    let erase = |app: &mut Application| {
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let id = composer.hitsounds().moments().iter().position(|m| m.has_hit(&lane)).unwrap();
        composer.apply("Erase owned hit", |hits| hits.remove_hit(dawsu_hitsounding::MomentId(id), &lane));
    };
    let mut reopened = launch();
    erase(&mut reopened);
    let doc = reopened.document().unwrap();
    let (reviewed, problems, _) =
        compile_for_save(&doc.compile_base, doc.composer.hitsounds(), true, &doc.owned_hs_circles, true, &|| false, &mut |_, _| {}).unwrap();
    assert!(problems.is_empty());
    assert_eq!(reviewed.to_bytes(), original);
    assert_eq!(std::fs::read(&map).unwrap(), saved);
    save(&mut reopened);
    assert_eq!(std::fs::read(&map).unwrap(), original);
    reopened.command("undo");
    save(&mut reopened);
    assert_eq!(std::fs::read(&map).unwrap(), saved);

    let mut external = saved.clone();
    external.extend(b"// This map was edited elsewhere\n");
    std::fs::write(&map, &external).unwrap();
    let mut stale = launch();
    erase(&mut stale);
    stale.save_with_backups(scratch.path("backups"));
    let deadline = Instant::now() + Duration::from_secs(60);
    while stale.jobs.busy {
        stale.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The circle is not provably HS mode's, and the compiler cannot encode an empty gameplay
    // circle: Save leaves it out with its old hit, lists it, and writes the rest.
    assert!(stale.shell.error.is_none(), "{:?}", stale.shell.error);
    assert!(stale.save_problem_review());
    let problems = stale.output_problems();
    assert_eq!(problems.len(), 1);
    assert!(!problems[0].message.contains("sample mix"), "{}", problems[0].message);
    stale.answer_save_review(true);
    wait(&mut stale);
    assert!(stale.shell.error.is_none(), "{:?}", stale.shell.error);
    assert!(!stale.is_dirty());
    assert_eq!(std::fs::read(&map).unwrap(), external);
    assert_eq!(stale.document().unwrap().file.hit_objects().len(), 2);
    assert_eq!(std::fs::read(folder.join("voice.wav")).unwrap(), wav);
}

#[test]
fn hs_save_mix_reopens_without_duplicate_project_hits() {
    let scratch = Scratch::new("hs-save-mix");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    let original = include_bytes!("../../../tests/project-fixture.osu");
    std::fs::write(&map, original).unwrap();
    let wave_header = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x04\0\0\0";
    for (name, frames) in [("normal-hitnormal2.wav", [8192i16, 0]), ("soft-hitclap3.wav", [0, 8192i16])] {
        let mut wav = wave_header.to_vec();
        wav.extend(frames.iter().flat_map(|value| value.to_le_bytes()));
        std::fs::write(folder.join(name), wav).unwrap();
    }
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    // Distinct unanchored moments round to one file time, with two different gains.
    composer.add(10_000.0, SampleIdentity::File("normal-hitnormal2.wav".into()), 80, 0.0);
    composer.add(10_000.25, SampleIdentity::File("soft-hitclap3.wav".into()), 40, 0.0);
    // Save the loose hits once so the HS save must clear the now-materialised project rows.
    let save = |app: &mut Application| {
        app.save_with_backups(scratch.path("backups"));
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    };
    save(&mut app);
    assert_eq!(std::fs::read(&map).unwrap(), original);
    app.set_hs_mode(true);
    save(&mut app);
    assert!(!app.is_dirty());
    let saved = std::fs::read(&map).unwrap();
    assert!(saved.starts_with(original));
    let restart = |app: &mut Application| {
        app.doc_session.project_root = Some(scratch.path("projects"));
        open(app, map.clone());
    };
    let mut reopened = Application::headless();
    restart(&mut reopened);
    let check = |app: &Application| {
        let moments = app.document().unwrap().composer.hitsounds().moments();
        let hits = moments
            .iter()
            .filter(|m| m.time().ms() >= 10_000.)
            .flat_map(|m| m.hits().map(move |lane| (m.time().ms(), lane.clone(), m.hit_volume(lane))))
            .collect::<Vec<_>>();
        assert_eq!(
            hits,
            [(10000., SampleIdentity::File("normal-hitnormal2.wav".into()), 80), (10000.25, SampleIdentity::File("soft-hitclap3.wav".into()), 40)]
        );
    };
    check(&reopened);
    let wave = std::fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .map(|f| f.path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with("normal-hitnormal") && !p.ends_with("normal-hitnormal2.wav"))
        .unwrap();
    let mix = dawsu_audio::decode(&wave).unwrap();
    // Two frames of sound, padded with silence to 25 ms (osu! ranking, 2026-12-10).
    assert_eq!(mix.samples.len(), 2 * 1200);
    for (actual, expected) in mix.samples.iter().zip([0.25, 0.25, 0.125, 0.125]) {
        assert!((actual - expected).abs() < 0.0001, "{actual} vs {expected}");
    }
    assert!(mix.samples[4..].iter().all(|s| *s == 0.0));
    save(&mut app);
    save(&mut reopened);
    let mut again = Application::headless();
    restart(&mut again);
    check(&again);
    assert_eq!(std::fs::read(&map).unwrap(), saved);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 4);
}

#[test]
fn loose_lanes_reopen_as_one_moment_beside_an_unrelated_object() {
    let dir = Scratch::new("grouped-project-hits");
    let path = dir.path("map.osu");
    std::fs::write(&path, include_bytes!("../../../tests/project-fixture.osu")).unwrap();
    let mut doc = Document::read(&path).unwrap();
    let rows = ["Skin|soft-hitclap", "Skin|soft-hitwhistle"].map(|name| project::ProjectHit {
        lane: name.into(),
        time: 1000.0,
        volume: Some(75),
        group: None,
        default_volume: None,
    });
    restore_project_hits(&mut doc.composer, &rows).unwrap();
    let grouped = project_hits(&doc);
    assert_eq!(grouped.len(), 2);
    assert_eq!(grouped[0].group, grouped[1].group);
    let mut reopened = Document::read(&path).unwrap();
    restore_project_hits(&mut reopened.composer, &grouped).unwrap();
    let loose: Vec<_> = reopened.composer.hitsounds().moments().iter().filter(|m| m.place() == dawsu_hitsounding::Place::NoObject).collect();
    assert_eq!(loose.len(), 1);
    assert_eq!(loose[0].hits().count(), 2);
}

#[test]
fn legacy_clap_survives_edit_save_reopen_and_deletion() {
    let dir = Scratch::new("legacy-clap");
    let map = dir.path("a.osu");
    let original = include_bytes!("../../../tests/project-fixture.osu");
    std::fs::write(&map, original).unwrap();
    let path = map.canonicalize().unwrap();
    let legacy = dir.path("legacy");
    let root = dir.path("sessions");
    std::fs::create_dir(&legacy).unwrap();
    let key = path.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
    let hash = dawsu_foundation::digest::sha256_hex(key.as_bytes());
    let source = legacy.join(format!("A-{}.json", hash[..12].to_uppercase()));
    let bytes = br#"{"Version":3,"Unanchored":[{"Lane":"Skin|soft-hitclap","Time":250,"Volume":63}]}"#;
    std::fs::write(&source, bytes).unwrap();
    let load_map = || load(&path, dir.dir(), &root, &AtomicBool::new(false), Some(&root), Some(&legacy), None).unwrap();
    let mut app = Application::headless();
    let loaded = load_map();
    app.doc_session.project = loaded.project;
    app.doc_session.document = Some(loaded.document);
    let hit = project_hits(app.document().unwrap()).pop().unwrap();
    assert_eq!((hit.lane.as_str(), hit.time, hit.volume), ("Skin|soft-hitclap", 250.0, Some(63)));
    assert!(!app.is_dirty());
    let c = &mut app.doc_session.document.as_mut().unwrap().composer;
    let last = c.hitsounds().moments().len() - 1;
    let lane = c.hitsounds().moments()[last].hits().next().unwrap().clone();
    c.selected.replace([HitKey { moment: last, lane }]);
    app.selection_volume(77, false);
    app.save();
    let wait = |app: &mut Application| {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    };
    wait(&mut app);
    assert_eq!(project_hits(&load_map().document)[0].volume, Some(77));
    app.doc_session.document.as_mut().unwrap().composer.remove_selected();
    app.save();
    wait(&mut app);
    assert!(project_hits(&load_map().document).is_empty());
    assert_eq!(std::fs::read(source).unwrap(), bytes);
    assert_eq!(std::fs::read(map).unwrap(), original);
}

#[test]
fn session_conflict_keeps_the_outgoing_map_until_explicit_revert() {
    let fixture = Scratch::new("switch-conflict");
    let map = fixture.path("a.osu");
    let other = fixture.path("b.osu");
    let root = fixture.path("sessions");
    for path in [&map, &other] {
        std::fs::write(path, include_bytes!("../../../tests/project-fixture.osu")).unwrap();
    }
    let mut app = Application::headless();
    app.doc_session.project_root = Some(root.clone());
    open(&mut app, map.clone());
    app.editor_view.song_offset = 5.0;
    app.save_session().unwrap();
    let mut external = project::Project::load(&root, None, &map.canonicalize().unwrap()).unwrap();
    external.save(project::SessionSettings { song_offset: 15.0, ..external.settings.clone() }).unwrap();
    app.editor_view.song_offset = 10.0;
    app.request_open(other);
    assert!(!app.jobs.busy);
    assert_eq!(app.document().unwrap().path, map.canonicalize().unwrap());
    assert_eq!(app.editor_view.song_offset, 10.0);
    assert!(app.shell.error.take().unwrap().contains("changed on disk"));
    app.doc_session.revert_requested = true;
    app.confirm_revert();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(app.editor_view.song_offset, 15.0);
}

#[test]
fn difficulty_switch_protects_inspector_edits() {
    let fixture = Scratch::new("switch-inspector");
    let a = fixture.path("a.osu");
    let b = fixture.path("b.osu");
    for path in [&a, &b] {
        std::fs::write(path, include_bytes!("../../../tests/project-fixture.osu")).unwrap();
    }
    let mut app = Application::headless();
    open(&mut app, a);
    app.doc_session.document.as_mut().unwrap().composer.select_all();
    app.request_open(b);
    assert!(app.jobs.busy);
    app.selection_volume(7, false);
    assert!(!app.is_dirty(), "the inspector edited an outgoing document");
}

#[test]
fn reverting_reloads_disk_and_requires_an_explicit_confirm() {
    let fixture = Scratch::new("revert-workflow");
    let path = fixture.path("map.osu");
    let data = include_bytes!("../../../tests/project-fixture.osu");
    std::fs::write(&path, data).unwrap();
    let mut app = Application::headless();
    open(&mut app, path.clone());
    app.doc_session.document.as_mut().unwrap().composer.select_all();
    app.command("volumeDown");
    assert!(app.is_dirty());
    app.command("revert");
    assert!(app.doc_session.revert_requested);
    assert!(app.is_dirty());
    app.confirm_revert();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(!app.is_dirty());
    assert_eq!(std::fs::read(&path).unwrap(), data);
}

#[test]
fn reopening_a_difficulty_restores_its_session_without_changing_the_map() {
    let fixture = Scratch::new("project-workflow");
    let map = fixture.path("map.osu");
    let other = fixture.path("other.osu");
    let data = include_bytes!("../../../tests/project-fixture.osu");
    std::fs::write(&map, data).unwrap();
    std::fs::write(&other, data).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(fixture.path("application-data"));
    open(&mut app, map.clone());
    app.editor_view.song_offset = -42.5;
    app.editor_view.locator_left = 100.0;
    app.editor_view.locator_right = 900.0;
    app.editor_view.cycle = true;
    app.editor_view.zoom = 0.35;
    app.set_view_start(125.0);
    open(&mut app, other);
    assert_eq!(app.editor_view.song_offset, -25.0, "a map opened for the first time");
    open(&mut app, map.clone());
    assert_eq!(app.editor_view.song_offset, -42.5);
    assert_eq!((app.editor_view.locator_left, app.editor_view.locator_right, app.editor_view.cycle), (100.0, 900.0, true));
    assert_eq!(app.editor_view.zoom, 0.35);
    assert_eq!(app.document().unwrap().composer.view_start, 125.0);
    assert_eq!(std::fs::read(&map).unwrap(), data);
}

#[test]
fn mixer_lane_gains_persist_across_difficulty_switch_and_reopen() {
    let fixture = Scratch::new("mixer-lane-gains-persist");
    let map = fixture.path("hs.osu");
    let other = fixture.path("other.osu");
    let data = include_bytes!("../../../tests/project-fixture.osu");
    std::fs::write(&map, data).unwrap();
    std::fs::write(&other, data).unwrap();
    let root = fixture.path("application-data");

    let kick = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(0) };
    let snare = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(2) };

    let mut app = Application::headless();
    app.doc_session.project_root = Some(root.clone());
    open(&mut app, map.clone());
    app.set_lane_gain(kick.clone(), 1.55);
    app.set_lane_gain(snare.clone(), 0.42);

    // Switching to another diff starts that diff at unity (1.0) without losing `hs.osu`'s faders.
    open(&mut app, other);
    assert_eq!(app.lane_gain(&kick), 1.0);
    assert_eq!(app.lane_gain(&snare), 1.0);

    // Switching back restores `hs.osu`'s exact faders.
    open(&mut app, map.clone());
    assert!((app.lane_gain(&kick) - 1.55).abs() < 1e-4, "expected 1.55, got {}", app.lane_gain(&kick));
    assert!((app.lane_gain(&snare) - 0.42).abs() < 1e-4, "expected 0.42, got {}", app.lane_gain(&snare));

    // Closing and reopening in a fresh Application instance also restores them.
    app.save_session().unwrap();
    let mut reopened = Application::headless();
    reopened.doc_session.project_root = Some(root);
    open(&mut reopened, map);
    assert!((reopened.lane_gain(&kick) - 1.55).abs() < 1e-4, "expected 1.55, got {}", reopened.lane_gain(&kick));
    assert!((reopened.lane_gain(&snare) - 0.42).abs() < 1e-4, "expected 0.42, got {}", reopened.lane_gain(&snare));
}

#[test]
fn protect_hitnormals_is_saved_like_the_other_preferences() {
    let fixture = Scratch::new("protect-normals-preference");
    let data = fixture.path("data");
    let mut app = Application::create(Preferences::default(), false, None, None, true, data.clone());
    app.set_normal_protection(true);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let (saved, _) = preferences::load(&data.join("preferences.json"), None);
    assert!(saved.protect_hitnormals);
}

#[test]
fn a_snap_spacing_osu_cannot_use_is_reported_and_changes_nothing() {
    let fixture = Scratch::new("mixed-snap");
    let map = fixture.path("map.osu");
    std::fs::write(&map, include_bytes!("../../../tests/project-fixture.osu")).unwrap();
    let mut app = Application::headless();
    open(&mut app, map);
    let spacing = |app: &Application| {
        let composer = &app.document().unwrap().composer;
        (composer.snap_enabled, composer.spacing.beats(), composer.spacing.divisions())
    };
    let before = spacing(&app);
    app.set_snap_options(!before.0, 2, 3, dawsu_editor::tempo::SnapMode::Grid);
    assert_eq!(app.shell.error.take().as_deref(), Some("Snap 2/3 is not available. Use a fraction of a beat, like 1/4, or whole beats, like 2/1."));
    assert_eq!(spacing(&app), before);
    app.set_snap_options(true, 1, 3, dawsu_editor::tempo::SnapMode::Grid);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(spacing(&app), (true, 1, 3));
}

/// P and Alt+P (Cubase's Locators to Selection and Loop Selection) were in the key list but
/// did nothing: no command ran for them.
#[test]
fn locators_follow_the_selected_hits_or_the_range() {
    let fixture = Scratch::new("locators-to-selection");
    let path = fixture.path("map.osu");
    let map =
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n256,192,2500,1,8,0:0:0:0:\n";
    std::fs::write(&path, map).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(fixture.path("sessions"));
    open(&mut app, path.clone());
    app.editor_view.locator_left = 100.0;
    app.editor_view.locator_right = 200.0;
    let locators = |app: &Application| (app.editor_view.locator_left, app.editor_view.locator_right, app.editor_view.cycle);

    // Nothing selected and no range: the locators stay where they are.
    app.command("locatorsToSelection");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(locators(&app), (100.0, 200.0, false));

    let clap = |moment: usize| {
        let moments = app.document().unwrap().composer.hitsounds().moments();
        let lane = moments[moment].hits().find(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. })).unwrap().clone();
        HitKey { moment, lane }
    };
    let (first, second) = (clap(0), clap(1));
    app.select_hit(first.clone(), false);
    app.select_hit(second, true);
    app.command("locatorsToSelection");
    assert_eq!(locators(&app), (1000.0, 2500.0, false), "the span of the selected hits");

    // One hit has no length: R goes to the next grid line after it.
    app.select_hit(first, false);
    app.command("locatorsToSelection");
    let composer = &app.document().unwrap().composer;
    let next = composer.tempo.grid_step(SongTime::from_ms(1000.0), 1, composer.spacing).ms();
    assert!(next > 1000.0);
    assert_eq!(locators(&app), (1000.0, next, false));

    // A range left from the Range tool does not beat the hits selected since.
    app.doc_session.document.as_mut().unwrap().composer.range =
        Some(dawsu_editor::tools::TimeRange { from: SongTime::from_ms(1750.0), to: SongTime::from_ms(1250.0), from_row: 0, to_row: 1 });
    app.command("locatorsToSelection");
    assert_eq!(locators(&app), (1000.0, next, false));
    // With the Range tool in hand, its range wins.
    app.command("toolRange");
    app.command("locatorsToSelection");
    assert_eq!(locators(&app), (1250.0, 1750.0, false));
    app.command("toolSelect");

    // Alt+P: the same, with Cycle on and playback from L.
    app.doc_session.document.as_mut().unwrap().composer.range = None;
    app.command("playLocatorRange");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(locators(&app), (1000.0, next, true));
    assert_eq!(app.playback.playback_start, 1000.0);
    assert_eq!(std::fs::read(&path).unwrap(), map, "the map file is untouched");
}

#[test]
fn fit_zoom_of_a_30_minute_song_survives_zoom_out_and_reopening() {
    let fixture = Scratch::new("fit-zoom");
    let map = fixture.path("map.osu");
    let other = fixture.path("other.osu");
    let data = include_bytes!("../../../tests/project-fixture.osu");
    std::fs::write(&map, data).unwrap();
    std::fs::write(&other, data).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(fixture.path("application-data"));
    // With no map (the palette on the start screen) zoom steps are not kept for the next map's timeline.
    app.command("zoomIn");
    assert_eq!(app.take_zoom_steps(), 0, "no map, no zoom step");
    open(&mut app, map.clone());
    // Fit shows a 30-minute song in a 1000 px timeline.
    let fit = 1000.0 / (30.0 * 60_000.0);
    app.editor_view.zoom = fit;
    app.command("zoomOut");
    assert!(app.editor_view.zoom <= fit, "Zoom out zoomed in to {}", app.editor_view.zoom);
    assert_eq!(app.take_zoom_steps(), -1, "Zoom out asks the timeline for one step out");
    app.command("zoomIn");
    app.command("zoomIn");
    assert_eq!(app.take_zoom_steps(), 2);
    assert_eq!(app.take_zoom_steps(), 0, "taken steps are gone");
    app.editor_view.zoom = fit;
    open(&mut app, other);
    open(&mut app, map);
    assert_eq!(app.editor_view.zoom, fit);
}

#[test]
fn opening_map_with_missing_drum_vst_keeps_unavailable_note_in_status() {
    let fixture = Scratch::new("missing-drum-vst-status");
    let map = fixture.path("map.osu");
    let sessions = fixture.path("sessions");
    let missing_vst = fixture.path("missing-drums.vst3");
    std::fs::write(&map, include_bytes!("../../../tests/project-fixture.osu")).unwrap();

    let mut project = project::Project::load(&sessions, None, &map).unwrap();
    let mut settings = project.settings.clone();
    settings.drum_vst =
        Some(project::DrumVstSession { plugin_path: missing_vst.to_string_lossy().into_owned(), plugin_uid: None, enabled: true, state_b64: None });
    project.save(settings).unwrap();

    let mut app = Application::headless();
    app.doc_session.project_root = Some(sessions);
    open(&mut app, map);

    assert!(app.shell.status.contains("Drum VST3 unavailable"), "expected Drum VST3 unavailable note in status, got: {:?}", app.shell.status);
    assert!(app.shell.status.starts_with("Difficulty loaded"), "expected base status before note, got: {:?}", app.shell.status);
}

#[test]
fn gameplay_overlay_sorts_out_of_order_hs_no_object_moments_by_time() {
    let fixture = Scratch::new("gameplay-overlay-sorted");
    let map = fixture.path("map.osu");
    std::fs::write(&map, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,5000,1,0,0:0:0:0:\n").unwrap();
    let mut app = Application::headless();
    open(&mut app, map);
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.add(500.0, skin(SampleSet::Normal, Hitsound::Clap), 80, 0.0);
    let overlay = presentation::gameplay_overlay(app.document().unwrap());
    let times: Vec<f64> = overlay.points.iter().map(|p| p.1).collect();
    assert_eq!(times, vec![500.0, 5000.0]);
}

#[test]
fn plan_audition_burst_deduplicates_resolved_samples_caps_and_normalizes_gain() {
    let fixture = Scratch::new("audition-burst");
    let map = fixture.path("burst.osu");
    std::fs::write(&map, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").unwrap();
    let mut app = Application::headless();
    open(&mut app, map);
    let clap = skin(SampleSet::Normal, Hitsound::Clap);

    // 1. 100 duplicate requests collapse to 1 voice at gain 1.0.
    let dup = vec![clap; 100];
    let plan = app.plan_audition_burst(&dup);
    assert_eq!(plan.len(), 1);
    assert!((plan[0].1 - 1.0).abs() < 1e-5);

    // 2. Two skin lanes resolving to the same `plays_as()` collapse to 1 voice at gain 1.0.
    let doc = app.doc_session.document.as_mut().unwrap();
    let normal0 = skin(SampleSet::Normal, Hitsound::Normal);
    let normal2 = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(2) };
    doc.composer.add(1000.0, normal2.clone(), 80, 5.0);
    let shared_plan = app.plan_audition_burst(&[normal0, normal2]);
    assert_eq!(shared_plan.len(), 1);
    assert!((shared_plan[0].1 - 1.0).abs() < 1e-5);

    // 3. 12 distinct lanes cap at 4 voices with 1/sqrt(4) = 0.5 gain each.
    let many: Vec<_> = (1..=12).map(|i| SampleIdentity::File(format!("s{i}.wav"))).collect();
    let capped = app.plan_audition_burst(&many);
    assert_eq!(capped.len(), 4);
    for (_, gain) in capped {
        assert!((gain - 0.5).abs() < 1e-5, "expected gain 0.5, got {gain}");
    }
}
