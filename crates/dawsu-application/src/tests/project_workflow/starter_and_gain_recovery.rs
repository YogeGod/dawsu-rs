use super::*;

#[test]
fn task2_path1_create_hitsound_diff_preserves_bytes_and_seeds_custom_only_project() {
    let scratch = Scratch::new("task2-path1-create");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let source_path = folder.join("Artist - Song (Mapper) [Hard].osu");
    let mut bytes = vec![0xEF, 0xBB, 0xBF]; // UTF-8 BOM
    bytes.extend_from_slice(
        concat!(
            "osu file format v14\r\n",
            "[General]\r\nMode: 0\r\n",
            "[Editor]\r\nBookmarks: 1000,2000\r\n",
            "[Metadata]\r\nTitle:Song\r\nArtist:Artist\r\nCreator:Mapper\r\nVersion:Hard\r\nBeatmapID:12345\r\n",
            "[TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n",
            "[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n",
        )
        .as_bytes(),
    );
    std::fs::write(&source_path, &bytes).unwrap();

    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    let created = app.create_hitsound_diff(&source_path, false, Some(crate::HsStarterMode::CustomOnly)).unwrap();
    let created_bytes = std::fs::read(&created).unwrap();
    assert!(created_bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "BOM must be preserved");
    let text = String::from_utf8_lossy(&created_bytes);
    assert!(text.contains("\r\n"), "CRLF must be preserved");
    assert!(text.contains("Bookmarks: 1000,2000"), "Bookmarks must be preserved");
    assert!(text.contains("Version:Hitsounds\r\n"), "Version must be Hitsounds");
    assert!(text.contains("BeatmapID:0\r\n"), "BeatmapID must be reset to 0");

    open(&mut app, created.clone());
    let doc = app.document().unwrap();
    assert!(doc.hs_mode);
    assert_eq!(doc.starter_mode, Some(crate::HsStarterMode::CustomOnly));
    let visible_count = doc.composer.hitsounds().lanes().iter().filter(|l| !doc.composer.hitsounds().is_lane_hidden(&l.identity)).count();
    assert_eq!(visible_count, 0, "Path 1 must open with 0 visible lanes");
    assert!(doc.lane_layout().is_some_and(|l| l.plain_list));
    assert_eq!(doc.export_choices().map(|c| c.addition_only_normal), Some(dawsu_hitsounding::index_packing::AdditionOnlyNormal::Silent));

    // Calling reuse_existing=true returns the existing diff without overwriting its project.
    let reused = app.create_hitsound_diff(&source_path, true, Some(crate::HsStarterMode::Default12)).unwrap();
    assert_eq!(reused.canonicalize().unwrap(), created.canonicalize().unwrap());
    open(&mut app, reused);
    assert_eq!(app.document().unwrap().starter_mode, Some(crate::HsStarterMode::CustomOnly), "reuse_existing must not overwrite existing starter_mode");
}

#[test]
#[allow(clippy::disallowed_methods)]
fn a_new_hitsounds_diff_saves_skin_lane_hits_from_a_map_whose_lines_use_a_custom_index() {
    // A reference whose timing lines name custom index 1 (its own drum-hitnormal.wav and so on).
    let scratch = Scratch::new("hs-skin-index");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("Artist - Song (Mapper) [Hard].osu");
    std::fs::write(&map, "osu file format v14\r\n\r\n[General]\r\nMode: 0\r\n\r\n[Metadata]\r\nTitle:Song\r\nArtist:Artist\r\nCreator:Mapper\r\nVersion:Hard\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,70,1,0\r\n2000,-100,4,2,2,85,0,1\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n").unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    let created = app.create_hitsound_diff(&map, false, Some(crate::HsStarterMode::Default12)).unwrap();
    let text = std::fs::read_to_string(&created).unwrap();
    assert!(text.contains("0,500,4,2,0,70,1,0\r\n") && text.contains("2000,-100,4,2,0,85,0,1\r\n"), "{text}");
    open(&mut app, created.clone());
    assert!(app.document().unwrap().hs_mode);
    // Tapped onto the 12 default (skin) lanes, as the Default12 path invites.
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.add(1000.0, skin(SampleSet::Normal, Hitsound::Normal), 100, 0.0);
    composer.add(2500.0, skin(SampleSet::Soft, Hitsound::Finish), 100, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(app.output_problems().is_empty(), "{:?}", app.output_problems().iter().map(|p| &p.message).collect::<Vec<_>>());
    let reopened = reopen(&app, &created);
    assert_eq!(reopened.document().unwrap().composer.hitsounds().moments().iter().filter(|m| m.hits().next().is_some()).count(), 2);
}

#[test]
#[allow(clippy::disallowed_methods)]
fn task2_add_lane_from_file_stages_safely_sanitizes_and_reuses_mapset_files() {
    let scratch = Scratch::new("task2-add-lane");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("Artist - Song (Mapper) [Hard].osu");
    std::fs::write(
        &map,
        "osu file format v14\n[General]\nMode: 0\n[Metadata]\nTitle:Song\nArtist:Artist\nCreator:Mapper\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,80,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
    )
    .unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";
    let existing_in_map = folder.join("existing-kick.wav");
    std::fs::write(&existing_in_map, wav).unwrap();
    let ext_standard = scratch.path("normal-hitnormal.wav");
    let ext_comma = scratch.path("kick,1.wav");
    std::fs::write(&ext_standard, wav).unwrap();
    std::fs::write(&ext_comma, wav).unwrap();

    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    let created = app.create_hitsound_diff(&map, false, Some(crate::HsStarterMode::CustomOnly)).unwrap();
    open(&mut app, created.clone());
    let doc_path = app.document().unwrap().path.clone();
    let before_files = dawsu_osu_format::list_folder(&folder).unwrap();

    // Verify pipe `|` and `,` are both sanitized by create_custom_file_name (cross-platform).
    let (sanitized_pipe, _) = crate::layers::create_custom_file_name(app.document().unwrap(), "kick,pipe|1", "wav", wav).unwrap();
    assert!(!sanitized_pipe.contains(',') && !sanitized_pipe.contains('|'));

    // External file named like a standard osu! sound must not hijack Standard index slot.
    let id1 = app.add_lane_from_file(&doc_path, &ext_standard).unwrap();
    assert!(matches!(id1, dawsu_foundation::SampleIdentity::File(_)));
    assert!(!app.is_dirty());
    assert_eq!(dawsu_osu_format::list_folder(&folder).unwrap(), before_files);

    // External file with `,` must be sanitized.
    let id2 = app.add_lane_from_file(&doc_path, &ext_comma).unwrap();
    let dawsu_foundation::SampleIdentity::File(ref name2) = id2 else {
        panic!("expected File lane");
    };
    assert!(!name2.contains(',') && !name2.contains('|'));
    assert!(!app.is_dirty());
    assert_eq!(dawsu_osu_format::list_folder(&folder).unwrap(), before_files);

    // Undo hides the added lane cleanly.
    app.command("undo");
    assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden(&id2));

    // Adding a file already in the mapset unhides it with 0 duplicates.
    let id3 = app.add_lane_from_file(&doc_path, &existing_in_map).unwrap();
    assert_eq!(id3, dawsu_foundation::SampleIdentity::File("existing-kick.wav".into()));
    assert!(!app.document().unwrap().composer.hitsounds().is_lane_hidden(&id3));
    assert_eq!(dawsu_osu_format::list_folder(&folder).unwrap(), before_files);
}

#[test]
fn task2_show_default_skin_lanes_and_index1_upgrade_work() {
    let scratch = Scratch::new("task2-show-skin-index1");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("Artist - Song (Mapper) [Hard].osu");
    std::fs::write(
        &map,
        "osu file format v14\n[General]\nMode: 0\n[Metadata]\nTitle:Song\nArtist:Artist\nCreator:Mapper\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,80,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
    )
    .unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";
    let ext = scratch.path("my-kick.wav");
    std::fs::write(&ext, wav).unwrap();

    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    let created = app.create_hitsound_diff(&map, false, Some(crate::HsStarterMode::CustomOnly)).unwrap();
    open(&mut app, created);
    let doc_path = app.document().unwrap().path.clone();

    let pos_before = app.document().unwrap().composer.history.position();
    let shown = app.show_default_skin_lanes(&doc_path).unwrap();
    assert_eq!(shown, 12);
    assert!(!app.is_dirty());
    assert_eq!(app.document().unwrap().composer.history.position(), pos_before + 1);
    // Calling again pushes no Undo step.
    assert_eq!(app.show_default_skin_lanes(&doc_path).unwrap(), 0);
    assert_eq!(app.document().unwrap().composer.history.position(), pos_before + 1);

    // Replacing Index-0 skin lane upgrades to Index 1 (`normal-hitnormal.wav`) when unreserved.
    let skin_normal = dawsu_foundation::SampleIdentity::Standard {
        set: dawsu_foundation::SampleSet::Normal,
        sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Normal),
        index: dawsu_foundation::CustomIndex::new(0),
    };
    app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|l| l == &skin_normal).unwrap();
    app.replace_lane_sample(&doc_path, &skin_normal, &ext).unwrap();
    assert!(app.document().unwrap().pending.get("normal-hitnormal.wav").is_some(), "Replacing unreserved Index-0 skin lane should upgrade to Index 1");
}

#[test]
fn task2_create_hitsound_diff_from_current_preserves_source_and_writes_hitsounds() {
    let scratch = Scratch::new("task2-from-current");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("Artist - Song (Mapper) [Hard].osu");
    let original = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode: 0\r\n",
        "[Metadata]\r\nTitle:Song\r\nArtist:Artist\r\nCreator:Mapper\r\nVersion:Hard\r\n",
        "[TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n",
        "[HitObjects]\r\n256,192,1000,1,8,0:0:0:0:\r\n",
    );
    std::fs::write(&map, original).unwrap();

    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    let created = app.create_hitsound_diff_from_current().unwrap();
    assert_eq!(std::fs::read(&map).unwrap(), original.as_bytes(), "Source diff must remain byte-identical");
    assert!(created.exists());
    open(&mut app, created);
    let doc = app.document().unwrap();
    assert!(doc.hs_mode);
    assert_eq!(doc.composer.hitsounds().moments().len(), 1);
}

#[test]
fn task2_addition_only_normal_silent_exports_custom_indexed_additions_without_error() {
    let scratch = Scratch::new("task2-silent-normal-custom-idx");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";
    std::fs::write(folder.join("normal-hitclap2.wav"), wav).unwrap();
    let hs_path = folder.join("Artist - Song (Mapper) [Hitsounds].osu");
    let target_path = folder.join("Artist - Song (Mapper) [Hard].osu");
    std::fs::write(
        &hs_path,
        "osu file format v14\n[General]\nMode: 0\n[Metadata]\nTitle:Song\nArtist:Artist\nCreator:Mapper\nVersion:Hitsounds\n[TimingPoints]\n0,500,4,1,2,80,1,0\n[HitObjects]\n256,192,1000,1,8,0:0:2:0:\n256,192,2000,1,8,0:0:2:0:\n256,192,3000,1,2,0:0:0:0:\n",
    )
    .unwrap();
    std::fs::write(
        &target_path,
        "osu file format v14\n[General]\nMode: 0\n[Metadata]\nTitle:Song\nArtist:Artist\nCreator:Mapper\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,80,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,2,0,L|356:192,1,100,0|0,0:0|0:0,0:0:0:0:\n256,192,3000,1,0,0:0:0:0:\n",
    )
    .unwrap();

    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, hs_path);
    // Remove hitnormal from all moments in source so only additions remain (custom-indexed clap2
    // on circle + slider, plus skin whistle on the 3rd circle).
    let normal2 = dawsu_hitsounding::rules::read_sample_file_name("normal-hitnormal2.wav").unwrap();
    let normal0 = dawsu_foundation::SampleIdentity::Standard {
        set: dawsu_foundation::SampleSet::Normal,
        sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Normal),
        index: dawsu_foundation::CustomIndex::new(0),
    };
    {
        let doc = app.doc_session.document.as_mut().unwrap();
        doc.composer.apply("Remove normals", |hits| {
            for i in 0..hits.moments().len() {
                hits.remove_hit(dawsu_hitsounding::MomentId(i), &normal2);
                hits.remove_hit(dawsu_hitsounding::MomentId(i), &normal0);
            }
        });
    }
    let source = crate::output::Source::from_document(app.document().unwrap());
    let opts = crate::ExportOptions {
        base: false,
        targets: vec![target_path.clone()],
        addition_only_normal: dawsu_hitsounding::index_packing::AdditionOnlyNormal::Silent,
        ..Default::default()
    };
    let config = crate::output::ExportConfig {
        defaults: &app.shell.preferences.default_samples,
        settings: None,
        projects: app.doc_session.project_root.as_deref(),
        options: &opts,
    };
    let mut diagnostics = Vec::new();
    let plan = crate::output::export_report(&source, &config, &|| false, &mut diagnostics, &mut |_, _| {})
        .expect("AdditionOnlyNormal::Silent must not fail with Sample mix lane is missing");
    assert_eq!(plan.files.len(), 1);
    let exported_osu = String::from_utf8_lossy(&plan.files[0].file.to_bytes()).into_owned();
    // Circle at 1000 ms and slider head at 2000 ms (custom-indexed clap2) and circle at 3000 ms
    // (skin whistle) must all export cleanly without falling back to default skin hitnormal.
    assert!(!plan.mixes.is_empty(), "Expected staged silent-normal mixes for addition-only moments.\nOSU:\n{exported_osu}");
    assert!(plan.mixes.iter().all(|m| m.wav_bytes().starts_with(b"RIFF")), "Every staged mix must be a valid WAV");
    assert!(
        exported_osu.contains("dawsu-mix-") && exported_osu.contains("2000,-100,4,1,"),
        "Expected circle custom mix and slider-edge indexed greenline in exported .osu:\n{exported_osu}"
    );
}

/// A Save that rendered a mix wrote the mixed moment a second time with the mix file in its place;
/// the recovery copy taken after it still reproduces that Save, in either mode.
#[test]
fn a_recovery_copy_after_a_save_with_a_mix_on_a_slider_node_restores() {
    for hs in [false, true] {
        let scratch = Scratch::new(&format!("recovery-after-mix-{hs}"));
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let map = folder.join("a.osu");
        std::fs::write(&map, SLIDER_MAP).unwrap();
        let mut app = Application::headless();
        app.doc_session.project_root = Some(scratch.path("projects"));
        app.shell.data_root = scratch.path("data");
        open(&mut app, map.clone());
        app.set_hs_mode(hs);
        app.doc_session.document.as_mut().unwrap().composer.apply("Two claps", |hits| {
            let tail = tail_id(hits);
            hits.add_hit(tail, skin(SampleSet::Soft, Hitsound::Clap));
            hits.add_hit(tail, skin(SampleSet::Drum, Hitsound::Clap));
        });
        let drawn = tail_hits(&app);
        save_through_summary(&mut app, scratch.path("backups"));
        assert!(app.document().unwrap().left_out.is_empty(), "hs {hs}");
        assert!(app.shell.status.contains("Added 1 green line"), "hs {hs}: {}", app.shell.status);
        app.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 33));
        app.poll();
        let offer = app.write_recovery_copy().unwrap().unwrap();
        let mut restored = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
        restored.doc_session.project_root = app.doc_session.project_root.clone();
        restored.restore_recovery(&offer.id).unwrap();
        wait(&mut restored);
        assert!(restored.shell.error.is_none(), "hs {hs}: {:?}", restored.shell.error);
        assert_eq!(tail_hits(&restored), drawn, "hs {hs}");
    }
}

/// Yoge 2026-11-28: on a map whose timing lines carry a custom index, a skin sound in HS mode gets
/// its circle and the green line it needs, and Save says how many lines it added.
#[test]
fn hs_save_adds_the_green_line_a_skin_sound_needs_and_says_so() {
    let scratch = Scratch::new("hs-adds-green-line");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, INDEXED_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    app.shell.data_root = scratch.path("data");
    open(&mut app, map.clone());
    app.set_hs_mode(true);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.add(3000.0, skin(SampleSet::Soft, Hitsound::Normal), 80, 0.0);
    composer.add(3000.0, skin(SampleSet::Soft, Hitsound::Clap), 80, 0.0);
    assert!(app.output_problems().is_empty(), "nothing is listed as left out before the Save");
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(app.output_problems().is_empty(), "{:?}", app.output_problems().into_iter().map(|p| p.message).collect::<Vec<_>>());
    assert!(app.shell.status.contains("Added 1 green line so every hit plays as drawn."), "{}", app.shell.status);
    let text = String::from_utf8(std::fs::read(&map).unwrap()).unwrap();
    assert!(text.contains("3000,-100,4,2,0,70,0,0\r\n") && !text.contains("3006,"), "{text}");
    assert!(text.contains("256,192,3000,1,8,2:0:0:80:"), "{text}");
    let reopened = reopen(&app, &map);
    let circle = reopened.document().unwrap().composer.hitsounds().moments().iter().find(|m| m.time().ms() == 3000.0).unwrap();
    assert_eq!(circle.hits().count(), 2, "the circle plays the two skin sounds");
    // The next Save adds nothing, so it says nothing about green lines.
    app.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 60));
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(app.shell.status, "Saved with backup");
    // A recovery copy taken after this Save reproduces it.
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, skin(SampleSet::Soft, Hitsound::Finish), 80, 0.0);
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let mut restored = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    restored.doc_session.project_root = app.doc_session.project_root.clone();
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
}

#[test]
fn recovery_copy_with_project_gain_recovery_preserves_working_edits_without_warning() {
    let fixture = Scratch::new("recovery-copy-gain-recovery");
    let path = fixture.path("map.osu");
    let map =
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,70,1,0\n[HitObjects]\n256,192,1000,1,8,1:1:1:70:\n128,192,1000,1,0,1:1:1:70:\n";
    std::fs::write(&path, map).unwrap();
    let wav_head = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
    for (name, sample) in [("normal-hitnormal.wav", 8192_i16), ("normal-hitclap.wav", 16384)] {
        let mut wav = wav_head.to_vec();
        wav.extend(sample.to_le_bytes());
        std::fs::write(fixture.path(name), wav).unwrap();
    }

    let data = fixture.path("app-data");
    let sessions = fixture.path("sessions");
    let mut app = Application::with_data_root(data.clone());
    app.clear_error();
    app.playback.audio = None;
    app.doc_session.project_root = Some(sessions.clone());
    open(&mut app, path.clone());

    let lanes: Vec<_> = app.document().unwrap().composer.hitsounds().moments()[0].hits().cloned().collect();
    let normal = lanes.iter().find(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })).unwrap().clone();
    let clap = lanes.iter().find(|lane| *lane != &normal).unwrap().clone();

    // Save once with mixed per-hit volumes so project.settings.gain_recovery is populated.
    app.select_hit(HitKey { moment: 0, lane: normal.clone() }, false);
    app.selection_volume(35, false);
    app.save_with_backups(fixture.path("backups"));
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);

    // Reopen cleanly with project gain_recovery active, then edit and capture a crash recovery copy.
    drop(app);
    let mut session2 = Application::with_data_root(data.clone());
    session2.clear_error();
    session2.playback.audio = None;
    session2.doc_session.project_root = Some(sessions.clone());
    open(&mut session2, path.clone());
    session2.select_hit(HitKey { moment: 0, lane: normal.clone() }, false);
    session2.selection_volume(90, false);
    session2.refresh_recovery_edit();
    let offer = session2.write_recovery_copy().unwrap().unwrap();
    drop(session2);

    let mut reopened = Application::with_data_root(data);
    reopened.clear_error();
    reopened.playback.audio = None;
    reopened.doc_session.project_root = Some(sessions);
    reopened.restore_recovery(&offer.id).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while reopened.jobs.busy {
        reopened.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(reopened.shell.error.is_none(), "{:?}", reopened.shell.error);
    assert!(
        reopened.warnings().iter().all(|w| !w.contains("Editable hit gains could not be restored")),
        "unexpected gain recovery warning during crash recovery: {:?}",
        reopened.warnings()
    );
    let moment = &reopened.document().unwrap().composer.hitsounds().moments()[0];
    assert_eq!((moment.hit_volume(&normal), moment.hit_volume(&clap)), (90, 70));
}

#[test]
fn hs_mode_gain_recovery_preserves_distinct_times_in_same_group() {
    let fixture = Scratch::new("hs-gain-recovery-group");
    let path = fixture.path("map (HS).osu");
    let map = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,0,1,0,1:1:1:100:\n";
    std::fs::write(&path, map).unwrap();
    let wav_head = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
    for (name, sample) in [("normal-hitnormal.wav", 8192_i16), ("normal-hitwhistle.wav", 12288), ("normal-hitclap.wav", 16384)] {
        let mut wav = wav_head.to_vec();
        wav.extend(sample.to_le_bytes());
        std::fs::write(fixture.path(name), wav).unwrap();
    }

    let data = fixture.path("app-data");
    let sessions = fixture.path("sessions");
    let mut app = Application::with_data_root(data.clone());
    app.clear_error();
    app.playback.audio = None;
    app.doc_session.project_root = Some(sessions.clone());
    open(&mut app, path.clone());
    app.set_hs_mode(true);

    let normal = skin(SampleSet::Normal, Hitsound::Normal);
    let whistle = skin(SampleSet::Normal, Hitsound::Whistle);
    let clap = skin(SampleSet::Normal, Hitsound::Clap);
    app.doc_session.document.as_mut().unwrap().composer.apply("Two NoObject moments in one HS group", |hits| {
        let m1 = hits.add_moment(SongTime::from_ms(1000.0), 70);
        hits.add_hit(m1, clap.clone());
        hits.add_hit(m1, whistle.clone());
        hits.set_hit_volume(m1, &whistle, 50);
        let m2 = hits.add_moment(SongTime::from_ms(1000.2), 35);
        hits.add_hit(m2, normal.clone());
    });
    app.save_with_backups(fixture.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let saved_bytes = std::fs::read(&path).unwrap();
    drop(app);

    let mut reopened = Application::with_data_root(data);
    reopened.clear_error();
    reopened.playback.audio = None;
    reopened.doc_session.project_root = Some(sessions);
    open(&mut reopened, path.clone());
    assert_eq!(reopened.warnings(), &[crate::gain_recovery::DOWNGRADE_WARNING]);
    let hits = reopened.document().unwrap().composer.hitsounds();
    let sources: Vec<_> = hits.moments().iter().filter(|m| m.time().ms() >= 1000. && m.hits().next().is_some()).collect();
    assert_eq!(sources.len(), 2);
    assert_eq!((sources[0].time().ms(), sources[1].time().ms()), (1000., 1000.2));
    assert_eq!((sources[0].hits().count(), sources[1].hits().count()), (2, 1));
    assert!(sources[0].has_hit(&clap) && sources[0].has_hit(&whistle) && sources[1].has_hit(&normal));
    assert_eq!((sources[1].hit_volume(&normal), sources[0].hit_volume(&whistle), sources[0].hit_volume(&clap)), (35, 50, 70));

    reopened.save_with_backups(fixture.path("backups2"));
    wait(&mut reopened);
    assert!(reopened.shell.error.is_none(), "{:?}", reopened.shell.error);
    assert_eq!(std::fs::read(&path).unwrap(), saved_bytes);
}

#[test]
fn same_session_recovery_copy_after_mixed_save_restores_working_edits_and_undo() {
    let fixture = Scratch::new("same-session-post-mix-recovery");
    let path = fixture.path("map.osu");
    let map =
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,70,1,0\n[HitObjects]\n256,192,1000,1,8,1:1:1:70:\n128,192,1000,1,0,1:1:1:70:\n";
    std::fs::write(&path, map).unwrap();
    let wav_head = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
    for (name, sample) in [("normal-hitnormal.wav", 8192_i16), ("normal-hitclap.wav", 16384)] {
        let mut wav = wav_head.to_vec();
        wav.extend(sample.to_le_bytes());
        std::fs::write(fixture.path(name), wav).unwrap();
    }

    let data = fixture.path("app-data");
    let sessions = fixture.path("sessions");
    let mut app = Application::with_data_root(data.clone());
    app.clear_error();
    app.playback.audio = None;
    app.doc_session.project_root = Some(sessions.clone());
    open(&mut app, path.clone());

    let lanes: Vec<_> = app.document().unwrap().composer.hitsounds().moments()[0].hits().cloned().collect();
    let normal = lanes.iter().find(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })).unwrap().clone();
    let clap = lanes.iter().find(|lane| *lane != &normal).unwrap().clone();

    app.select_hit(HitKey { moment: 0, lane: normal.clone() }, false);
    app.selection_volume(35, false);
    app.save_with_backups(fixture.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);

    // Edit again in the same session right after a sample-mixing Save and capture a recovery copy.
    app.selection_volume(90, false);
    app.refresh_recovery_edit();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    drop(app);

    let mut reopened = Application::with_data_root(data);
    reopened.clear_error();
    reopened.playback.audio = None;
    reopened.doc_session.project_root = Some(sessions);
    reopened.restore_recovery(&offer.id).unwrap();
    wait(&mut reopened);
    assert!(reopened.shell.error.is_none(), "{:?}", reopened.shell.error);
    assert!(
        reopened.warnings().iter().all(|w| !w.contains("Editable hit gains could not be restored")),
        "unexpected gain recovery warning during crash recovery: {:?}",
        reopened.warnings()
    );
    let moment = &reopened.document().unwrap().composer.hitsounds().moments()[0];
    assert_eq!((moment.hit_volume(&normal), moment.hit_volume(&clap)), (90, 70));
    assert!(reopened.is_dirty());

    reopened.command("undo");
    let moment = &reopened.document().unwrap().composer.hitsounds().moments()[0];
    assert_eq!((moment.hit_volume(&normal), moment.hit_volume(&clap)), (35, 70));
    assert!(!reopened.is_dirty());

    reopened.command("redo");
    let moment = &reopened.document().unwrap().composer.hitsounds().moments()[0];
    assert_eq!((moment.hit_volume(&normal), moment.hit_volume(&clap)), (90, 70));
    assert!(reopened.is_dirty());

    reopened.save_with_backups(fixture.path("backups2"));
    wait(&mut reopened);
    assert!(reopened.shell.error.is_none(), "{:?}", reopened.shell.error);
    assert!(!reopened.is_dirty());
    assert!(reopened.recovery_offers().unwrap().is_empty());
}

#[test]
fn hs_mode_gain_recovery_keeps_each_occurrence_of_repeated_lane() {
    let fixture = Scratch::new("hs-gain-recovery-dup-lane");
    let path = fixture.path("map (HS).osu");
    let map = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,0,1,0,1:1:1:100:\n";
    std::fs::write(&path, map).unwrap();
    let wav_head = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
    for (name, sample) in [("normal-hitnormal.wav", 8192_i16), ("normal-hitclap.wav", 16384)] {
        let mut wav = wav_head.to_vec();
        wav.extend(sample.to_le_bytes());
        std::fs::write(fixture.path(name), wav).unwrap();
    }

    let data = fixture.path("app-data");
    let sessions = fixture.path("sessions");
    let mut app = Application::with_data_root(data.clone());
    app.clear_error();
    app.playback.audio = None;
    app.doc_session.project_root = Some(sessions.clone());
    open(&mut app, path.clone());
    app.set_hs_mode(true);

    let normal = skin(SampleSet::Normal, Hitsound::Normal);
    let clap = skin(SampleSet::Normal, Hitsound::Clap);
    app.doc_session.document.as_mut().unwrap().composer.apply("Two NoObject moments sharing a lane", |hits| {
        let a = hits.add_moment(SongTime::from_ms(1000.0), 70);
        hits.add_hit(a, normal.clone());
        hits.set_hit_volume(a, &normal, 35);
        hits.add_hit(a, clap.clone());
        let b = hits.add_moment(SongTime::from_ms(1000.2), 90);
        hits.add_hit(b, normal.clone());
    });
    app.save_with_backups(fixture.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    drop(app);

    let mut reopened = Application::with_data_root(data);
    reopened.clear_error();
    reopened.playback.audio = None;
    reopened.doc_session.project_root = Some(sessions);
    open(&mut reopened, path);
    assert_eq!(reopened.warnings(), &[crate::gain_recovery::DOWNGRADE_WARNING]);
    let hits = reopened.document().unwrap().composer.hitsounds();
    let sources: Vec<_> = hits.moments().iter().filter(|m| m.time().ms() >= 1000. && m.hits().next().is_some()).collect();
    assert_eq!(sources.len(), 2);
    assert_eq!((sources[0].time().ms(), sources[1].time().ms()), (1000., 1000.2));
    assert_eq!((sources[0].hits().count(), sources[1].hits().count()), (2, 1));
    assert!(sources[0].has_hit(&clap) && sources[0].has_hit(&normal) && sources[1].has_hit(&normal));
    assert_eq!((sources[0].hit_volume(&normal), sources[0].hit_volume(&clap), sources[1].hit_volume(&normal)), (35, 70, 90));
}

#[test]
fn same_session_recovery_after_greenline_cleanup_save_restores_cleanly() {
    let fixture = Scratch::new("same-session-greenline-cleanup-recovery");
    let path = fixture.path("Artist - Song (Mapper) [Hard].osu");
    let map = concat!(
        "osu file format v14\n",
        "[General]\n",
        "Mode:0\n",
        "SampleSet:Normal\n",
        "[Metadata]\n",
        "Version:Hard\n",
        "[TimingPoints]\n",
        "0,500,4,1,0,100,1,0\n",
        "500,-100,4,1,0,100,0,0\n",
        "1000,-100,4,1,0,75,0,0\n",
        "[HitObjects]\n",
        "256,192,1000,1,0,0:0:0:0:\n",
    );
    std::fs::write(&path, map).unwrap();

    let data = fixture.path("app-data");
    let mut app = Application::with_data_root(data.clone());
    app.clear_error();
    app.playback.audio = None;
    app.shell.preferences.clean_redundant_greenlines = true;
    open(&mut app, path.clone());
    app.save_with_backups(fixture.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(!std::fs::read_to_string(&path).unwrap().contains("500,-100,4,1,0,100,0,0\n"));

    app.command("selectAll");
    app.selection_volume(45, false);
    app.refresh_recovery_edit();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    drop(app);

    let mut reopened = Application::with_data_root(data);
    reopened.clear_error();
    reopened.playback.audio = None;
    reopened.restore_recovery(&offer.id).unwrap();
    wait(&mut reopened);
    assert!(reopened.shell.error.is_none(), "{:?}", reopened.shell.error);
    assert_eq!(reopened.document().unwrap().composer.hitsounds().moments()[0].volume(), 45);
    assert!(reopened.is_dirty());

    reopened.command("undo");
    assert_eq!(reopened.document().unwrap().composer.hitsounds().moments()[0].volume(), 75);
    assert!(!reopened.is_dirty());
}

#[test]
fn same_session_recovery_rejects_tampered_last_save_mixed_entry() {
    let fixture = Scratch::new("tampered-post-mix-recovery");
    let path = fixture.path("map.osu");
    let map =
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,70,1,0\n[HitObjects]\n256,192,1000,1,8,1:1:1:70:\n128,192,1000,1,0,1:1:1:70:\n";
    std::fs::write(&path, map).unwrap();
    let wav_head = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
    for (name, sample) in [("normal-hitnormal.wav", 8192_i16), ("normal-hitclap.wav", 16384)] {
        let mut wav = wav_head.to_vec();
        wav.extend(sample.to_le_bytes());
        std::fs::write(fixture.path(name), wav).unwrap();
    }

    let data = fixture.path("app-data");
    let sessions = fixture.path("sessions");
    let mut app = Application::with_data_root(data.clone());
    app.clear_error();
    app.playback.audio = None;
    app.doc_session.project_root = Some(sessions.clone());
    open(&mut app, path);

    let normal = app.document().unwrap().composer.hitsounds().moments()[0]
        .hits()
        .find(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }))
        .unwrap()
        .clone();
    app.select_hit(HitKey { moment: 0, lane: normal }, false);
    app.selection_volume(35, false);
    app.save_with_backups(fixture.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);

    app.selection_volume(90, false);
    app.refresh_recovery_edit();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    drop(app);

    let copy_path = data.join("recovery").join(&offer.id);
    let mut copy: serde_json::Value = serde_json::from_slice(&std::fs::read(&copy_path).unwrap()).unwrap();
    copy["checkpoint"]["last_save"]["mixed"][0]["volume"] = serde_json::json!(12);
    std::fs::write(&copy_path, serde_json::to_vec(&copy).unwrap()).unwrap();

    let mut reopened = Application::with_data_root(data);
    reopened.clear_error();
    reopened.playback.audio = None;
    reopened.doc_session.project_root = Some(sessions);
    reopened.restore_recovery(&offer.id).unwrap();
    wait(&mut reopened);
    assert!(reopened.document().is_none());
    assert_eq!(reopened.take_error().as_deref(), Some("The recovery copy could not reproduce the last saved difficulty."));
}

#[test]
fn hs_mode_save_without_project_refuses_differing_no_object_gains_without_panicking() {
    let fixture = Scratch::new("hs-gain-recovery-no-project");
    let path = fixture.path("map (HS).osu");
    let map = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,0,1,0,1:1:1:100:\n";
    std::fs::write(&path, map).unwrap();
    let wav_head = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
    for (name, sample) in [("normal-hitwhistle.wav", 12288_i16), ("normal-hitclap.wav", 16384)] {
        let mut wav = wav_head.to_vec();
        wav.extend(sample.to_le_bytes());
        std::fs::write(fixture.path(name), wav).unwrap();
    }

    let mut app = Application::with_data_root(fixture.path("app-data"));
    app.clear_error();
    app.playback.audio = None;
    app.doc_session.project_root = None;
    open(&mut app, path.clone());
    app.set_hs_mode(true);

    let whistle = skin(SampleSet::Normal, Hitsound::Whistle);
    let clap = skin(SampleSet::Normal, Hitsound::Clap);
    app.doc_session.document.as_mut().unwrap().composer.apply("Differing NoObject gains", |hits| {
        let id = hits.add_moment(SongTime::from_ms(1000.0), 70);
        hits.add_hit(id, clap);
        hits.add_hit(id, whistle.clone());
        hits.set_hit_volume(id, &whistle, 50);
    });
    app.save_with_backups(fixture.path("backups"));
    wait(&mut app);
    assert_eq!(app.shell.error.as_deref(), Some("Editable hit gains need a writable editor project to save safely."));
    assert!(app.is_dirty());
    assert_eq!(std::fs::read(&path).unwrap(), map);
}

#[test]
fn same_session_recovery_after_hs_mode_mixed_save_restores_working_edits_and_undo() {
    let fixture = Scratch::new("same-session-hs-mixed-recovery");
    let path = fixture.path("map (HS).osu");
    let map = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,0,1,0,1:1:1:100:\n";
    std::fs::write(&path, map).unwrap();
    let wav_head = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
    for (name, sample) in [("normal-hitnormal.wav", 8192_i16), ("normal-hitclap.wav", 16384)] {
        let mut wav = wav_head.to_vec();
        wav.extend(sample.to_le_bytes());
        std::fs::write(fixture.path(name), wav).unwrap();
    }

    let data = fixture.path("app-data");
    let sessions = fixture.path("sessions");
    let mut app = Application::with_data_root(data.clone());
    app.clear_error();
    app.playback.audio = None;
    app.doc_session.project_root = Some(sessions.clone());
    open(&mut app, path);
    app.set_hs_mode(true);

    let normal = skin(SampleSet::Normal, Hitsound::Normal);
    let clap = skin(SampleSet::Normal, Hitsound::Clap);
    app.doc_session.document.as_mut().unwrap().composer.apply("Mixed NoObject moment", |hits| {
        let id = hits.add_moment(SongTime::from_ms(1000.0), 70);
        hits.add_hit(id, normal.clone());
        hits.set_hit_volume(id, &normal, 35);
        hits.add_hit(id, clap.clone());
    });
    app.save_with_backups(fixture.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);

    let idx = app.document().unwrap().composer.hitsounds().moments().iter().position(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
    app.select_hit(HitKey { moment: idx, lane: normal.clone() }, false);
    app.selection_volume(90, false);
    app.refresh_recovery_edit();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    drop(app);

    let mut reopened = Application::with_data_root(data);
    reopened.clear_error();
    reopened.playback.audio = None;
    reopened.doc_session.project_root = Some(sessions);
    reopened.restore_recovery(&offer.id).unwrap();
    wait(&mut reopened);
    assert!(reopened.shell.error.is_none(), "{:?}", reopened.shell.error);
    assert!(reopened.document().unwrap().hs_mode);
    let moment = reopened.document().unwrap().composer.hitsounds().moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
    assert_eq!((moment.hit_volume(&normal), moment.hit_volume(&clap)), (90, 70));
    assert!(reopened.is_dirty());

    reopened.command("undo");
    let moment = reopened.document().unwrap().composer.hitsounds().moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
    assert_eq!((moment.hit_volume(&normal), moment.hit_volume(&clap)), (35, 70));
    assert!(!reopened.is_dirty());
}
