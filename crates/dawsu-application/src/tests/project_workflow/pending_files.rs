use super::*;

#[test]
fn save_writes_only_the_pending_files_the_written_difficulty_plays() {
    for hs in [false, true] {
        let scratch = Scratch::new(if hs { "pending-save-hs" } else { "pending-save" });
        let (mut app, map, folder) = two_layers(&scratch, true);
        app.set_hs_mode(hs);
        use_layer_2(&mut app);
        let before = mapset(&folder);
        save_through_summary(&mut app, scratch.path("backups"));
        let after = mapset(&folder);
        assert_eq!(after.iter().filter(|name| !before.contains(name)).collect::<Vec<_>>(), ["normal-hitnormal2.wav"], "hs {hs}");
        assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE);
        let document = app.document().unwrap();
        assert!(document.pending.get("normal-hitnormal2.wav").is_none());
        assert!(document.pending.get("normal-hitnormal3.wav").is_some(), "the unused layer stays pending");
        assert!(document.files.iter().any(|name| name == "normal-hitnormal2.wav"));
        assert!(stored(&app).pending_samples.is_none(), "nothing the project needs is left pending");
        let reopened = reopen(&app, &map);
        assert!(reopened.document().unwrap().composer.hitsounds().moments()[0].has_hit(&hitnormal(2)));
        assert_eq!(reopened.clip_for_lane(&hitnormal(2)).unwrap().samples, [0.5]);
    }
}

#[test]
fn a_mix_source_layer_stays_out_of_the_mapset_and_comes_back_on_reopen() {
    let scratch = Scratch::new("pending-mix-source");
    let (mut app, map, folder) = two_layers(&scratch, true);
    // The skin hitnormal and layer 2 at another volume: Save merges them into one hitnormal file.
    app.doc_session.document.as_mut().unwrap().composer.apply("Mix", |hits| {
        let normal = dawsu_hitsounding::MomentId(0);
        hits.add_hit(normal, hitnormal(2));
        hits.set_hit_volume(normal, &hitnormal(2), 40);
    });
    let before = mapset(&folder);
    save_through_summary(&mut app, scratch.path("backups"));
    let added: Vec<_> = mapset(&folder).into_iter().filter(|name| !before.contains(name)).collect();
    assert!(!added.iter().any(|name| name.starts_with("normal-hitnormal2") || name.starts_with("normal-hitnormal3")), "{added:?}");
    assert!(!added.is_empty(), "the merged files are written");
    let kept = stored(&app).pending_samples.expect("the project lists the mix source");
    assert_eq!(kept.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["normal-hitnormal2.wav"]);
    let mut reopened = Application::headless();
    reopened.shell.data_root = app.shell.data_root.clone();
    reopened.doc_session.project_root = app.doc_session.project_root.clone();
    reopened.shell.preferences.default_samples = app.shell.preferences.default_samples.clone();
    open(&mut reopened, map);
    // The skin folder holds only the two sounds the map plays.
    let warnings: Vec<_> = reopened.shell.warnings.iter().filter(|w| !w.starts_with("Sample unavailable")).collect();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(reopened.document().unwrap().composer.hitsounds().moments()[0].has_hit(&hitnormal(2)));
    assert_eq!(reopened.clip_for_lane(&hitnormal(2)).unwrap().samples, [0.5]);
}

#[test]
fn a_loose_hit_on_a_layer_keeps_the_layer_pending_in_the_project() {
    let scratch = Scratch::new("pending-loose");
    let (mut app, map, folder) = two_layers(&scratch, true);
    // A hit with no object: the project keeps it, the `.osu` never plays it.
    app.doc_session.document.as_mut().unwrap().composer.add(5000.0, hitnormal(2), 100, 0.0);
    let before = mapset(&folder);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(mapset(&folder).len(), before.len());
    let kept = stored(&app).pending_samples.expect("the project lists the loose hit's layer");
    assert_eq!(kept.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["normal-hitnormal2.wav"]);
    let reopened = reopen(&app, &map);
    let hits = reopened.document().unwrap().composer.hitsounds();
    assert!(hits.moments().iter().any(|moment| moment.has_hit(&hitnormal(2))));
    assert_eq!(reopened.clip_for_lane(&hitnormal(2)).unwrap().samples, [0.5]);
}

#[test]
fn a_left_out_moment_keeps_its_layer_pending_and_reopen_brings_it_back() {
    let scratch = Scratch::new("pending-left-out");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    let defaults = scratch.path("skin");
    std::fs::create_dir_all(&defaults).unwrap();
    std::fs::write(defaults.join("normal-hitnormal.wav"), TONE).unwrap();
    app.shell.preferences.default_samples = defaults;
    app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &hitnormal(0)).unwrap();
    app.command("addNumberedLayer");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    // The layer goes on the slider tail, which Save leaves out (F052).
    app.doc_session.document.as_mut().unwrap().composer.apply("Layer on the tail", |hits| {
        let tail = tail_id(hits);
        hits.add_hit(tail, hitnormal(2));
    });
    let folder = map.parent().unwrap().to_path_buf();
    let before = mapset(&folder);
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(!app.document().unwrap().left_out.is_empty());
    assert_eq!(mapset(&folder), before, "the left-out layer is not written");
    let kept = stored(&app).pending_samples.expect("the project lists the left-out layer");
    assert_eq!(kept.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["normal-hitnormal2.wav"]);
    let reopened = reopen(&app, &map);
    let hits = reopened.document().unwrap().composer.hitsounds();
    assert!(hits.moment(tail_id(hits)).has_hit(&hitnormal(2)));
    assert_eq!(reopened.clip_for_lane(&hitnormal(2)).unwrap().samples, [0.5]);
}

#[test]
fn a_file_another_program_put_under_a_pending_name_refuses_save_and_names_it() {
    let scratch = Scratch::new("pending-clash");
    let (mut app, map, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    std::fs::write(folder.join("normal-hitnormal2.wav"), b"another program's file").unwrap();
    let before = (mapset(&folder), std::fs::read(&map).unwrap());
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    let error = app.shell.error.clone().expect("Save refuses");
    assert!(error.contains("normal-hitnormal2.wav"), "{error}");
    assert_eq!((mapset(&folder), std::fs::read(&map).unwrap()), before);
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), b"another program's file");
}

#[test]
fn generate_and_copy_write_the_pending_files_their_output_plays() {
    let scratch = Scratch::new("pending-output");
    let (mut app, map, folder) = two_layers(&scratch, false);
    use_layer_2(&mut app);
    app.generate();
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(!folder.join("normal-hitnormal2.wav").exists(), "nothing is written before the review is applied");
    app.apply_output_in(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE);
    assert!(!folder.join("normal-hitnormal3.wav").exists(), "the unused layer stays pending");
    assert!(app.document().unwrap().pending.get("normal-hitnormal2.wav").is_none());
    assert!(app.document().unwrap().files.iter().any(|name| name == "normal-hitnormal2.wav"));

    // Copy onto a sibling difficulty with layer 3 on its circle.
    let sibling = folder.join("other.osu");
    std::fs::write(&sibling, include_bytes!("../../../tests/project-fixture.osu")).unwrap();
    app.doc_session.document.as_mut().unwrap().composer.apply("Use layer 3", |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), hitnormal(3));
        hits.remove_hit(dawsu_hitsounding::MomentId(0), &hitnormal(2));
    });
    app.copy_hitsounds(vec![sibling.canonicalize().unwrap()], Default::default());
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    app.apply_output_in(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(std::fs::read(folder.join("normal-hitnormal3.wav")).unwrap(), TONE);
    let _ = map;
}

#[test]
fn a_restored_recovery_copy_plays_its_pending_layer_and_saves_it() {
    let scratch = Scratch::new("pending-recovery");
    let (mut app, _, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let mut restored = Application::create(Preferences::default(), false, None, None, false, app.shell.data_root.clone());
    restored.doc_session.project_root = app.doc_session.project_root.clone();
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    assert!(restored.document().unwrap().composer.hitsounds().moments()[0].has_hit(&hitnormal(2)));
    assert_eq!(restored.clip_for_lane(&hitnormal(2)).unwrap().samples, [0.5]);
    save_through_summary(&mut restored, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE);
}

#[test]
fn save_refuses_a_name_dawsu_claimed_whose_sound_is_missing() {
    let scratch = Scratch::new("pending-lost");
    let (mut app, map, folder) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    // The editor lost the pending file but its claim is still there: both sides play the
    // skin's sound, which is not what the mapper drew.
    let document = app.doc_session.document.as_mut().unwrap();
    let root = document.path.parent().unwrap().to_path_buf();
    document.pending = pending::Pending::for_mapset(&app.shell.data_root, &root);
    let before = (mapset(&folder), std::fs::read(&map).unwrap());
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    let error = app.shell.error.clone().expect("Save refuses");
    assert!(error.contains("normal-hitnormal2"), "{error}");
    assert_eq!((mapset(&folder), std::fs::read(&map).unwrap()), before);
}

#[test]
fn another_windows_claim_on_a_name_this_difficulty_looks_up_refuses_save() {
    let scratch = Scratch::new("pending-other-claim");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("test.osu");
    // Custom index 1: the circle looks up normal-hitnormal.wav in the mapset first.
    std::fs::write(&map, include_str!("../../../tests/project-fixture.osu").replace("0,500,4,1,0,100,1,0", "0,500,4,1,1,100,1,0")).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    // Another window made a new sample under that name; it isn't in the mapset yet.
    let mut other = pending::Pending::for_mapset(&app.shell.data_root, &folder.canonicalize().unwrap());
    other.add("normal-hitnormal.wav", TONE).unwrap();
    // Once that window saves it, this difficulty would play it: Save refuses and names it.
    app.doc_session.document.as_mut().unwrap().composer.apply("Edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 80));
    let before = std::fs::read(&map).unwrap();
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    let error = app.shell.error.clone().expect("refused");
    assert!(error.contains("normal-hitnormal.wav"), "{error}");
    assert_eq!(std::fs::read(&map).unwrap(), before);
    other.release("normal-hitnormal.wav");
}

#[test]
fn closing_forgets_the_pending_files_nothing_needs_and_frees_their_numbers() {
    let scratch = Scratch::new("pending-close");
    let (mut app, map, folder) = two_layers(&scratch, true);
    // Layer 2 plays a loose hit the project keeps; layer 3 is never used.
    app.doc_session.document.as_mut().unwrap().composer.add(5000.0, hitnormal(2), 100, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(claims(&app, &folder), ["normal-hitnormal2.wav", "normal-hitnormal3.wav"]);
    app.close_document();
    assert_eq!(claims(&app, &folder), ["normal-hitnormal2.wav"]);
    // Reopening keeps layer 2 and gives the next new layer the freed number 3.
    let mut reopened = reopen(&app, &map);
    reopened.shell.preferences.default_samples = app.shell.preferences.default_samples.clone();
    reopened.editor_view.active_lane = reopened.document().unwrap().composer.lanes.iter().position(|lane| lane == &hitnormal(0)).unwrap();
    reopened.command("addNumberedLayer");
    assert!(reopened.shell.error.is_none(), "{:?}", reopened.shell.error);
    assert!(reopened.document().unwrap().pending.get("normal-hitnormal3.wav").is_some());
}

#[test]
fn closing_without_waiting_also_frees_the_numbers_nothing_needs() {
    let scratch = Scratch::new("pending-close-nonblocking");
    let (mut app, map, folder) = two_layers(&scratch, true);
    app.doc_session.document.as_mut().unwrap().composer.add(5000.0, hitnormal(2), 100, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(claims(&app, &folder), ["normal-hitnormal2.wav", "normal-hitnormal3.wav"]);
    app.close_document_nonblocking();
    assert_eq!(claims(&app, &folder), ["normal-hitnormal2.wav"]);
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while app.has_active_background_jobs() {
        app.poll();
        assert!(std::time::Instant::now() < deadline, "detached cleanup did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(claims(&app, &folder), ["normal-hitnormal2.wav"], "after the detached cleanup");
    // Reopening keeps layer 2 and gives the next new layer the freed number 3.
    let mut reopened = reopen(&app, &map);
    reopened.shell.preferences.default_samples = app.shell.preferences.default_samples.clone();
    reopened.editor_view.active_lane = reopened.document().unwrap().composer.lanes.iter().position(|lane| lane == &hitnormal(0)).unwrap();
    reopened.command("addNumberedLayer");
    assert!(reopened.shell.error.is_none(), "{:?}", reopened.shell.error);
    assert!(reopened.document().unwrap().pending.get("normal-hitnormal3.wav").is_some());
}

#[test]
fn opening_releases_claims_a_closed_or_crashed_session_left_behind() {
    let scratch = Scratch::new("pending-stale-claims");
    let (app, map, folder) = two_layers(&scratch, true);
    let claimed = claims(&app, &folder);
    assert_eq!(claimed.len(), 2);
    // The session ends without a close (a crash): its claims stay until the next open.
    let data_root = app.shell.data_root.clone();
    let project_root = app.doc_session.project_root.clone();
    drop(app);
    let mut other = Application::create(Preferences::default(), false, None, None, false, data_root.clone());
    other.doc_session.project_root = project_root.clone();
    let live = pending::Presence::enter(&data_root, &folder.canonicalize().unwrap()).unwrap();
    open(&mut other, map.clone());
    assert_eq!(claims(&other, &folder), claimed, "another live session may still use them");
    drop(live);
    other.close_document();
    let mut next = Application::create(Preferences::default(), false, None, None, false, data_root);
    next.doc_session.project_root = project_root;
    open(&mut next, map);
    assert!(claims(&next, &folder).is_empty(), "{:?}", claims(&next, &folder));
}

#[test]
fn the_project_lists_kept_pending_files_before_the_osu_is_written() {
    let scratch = Scratch::new("pending-staged-record");
    let (mut app, _, _) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    app.doc_session.document.as_mut().unwrap().composer.add(5000.0, hitnormal(3), 100, 0.0);
    app.save_session().unwrap();
    let document = app.document().unwrap();
    let mut project = app.doc_session.project.clone().unwrap();
    let plan = prepare_save(
        PrepareSaveInput {
            file: document.compile_base.clone(),
            hits: document.composer.hitsounds(),
            written: &document.written,
            expected: document.file.original_bytes().to_vec(),
            path: &document.path,
            backups: scratch.path("backups"),
            hs: false,
            owned: &BTreeSet::new(),
            defaults: Path::new(""),
            pending: &document.pending,
            project: Some(&project),
            review: false,
            clean_redundant_greenlines: false,
            silent_hitnormals: true,
            beat_divisor_override: None,
        },
        &|| false,
        &mut Vec::new(),
        &mut |_, _| {},
    )
    .unwrap();
    // The `.osu` write fails, as a crash right after the project write would leave it.
    std::fs::write(scratch.path("backups"), b"not a folder").unwrap();
    assert!(plan.apply(Some(&mut project), &|| false).is_err());
    let stored = project::Project::load(app.doc_session.project_root.as_ref().unwrap(), None, &document.path).unwrap().settings;
    let kept = stored.pending_samples.expect("listed before the .osu write");
    assert!(kept.iter().any(|file| file.name == "normal-hitnormal3.wav"));
}

#[test]
fn a_file_another_program_writes_under_a_pending_name_keeps_the_layers_sound() {
    let scratch = Scratch::new("pending-watch-clash");
    let (mut app, _, folder) = two_layers(&scratch, false);
    let mut louder = TONE.to_vec();
    *louder.last_mut().unwrap() = 0x60;
    std::fs::write(folder.join("normal-hitnormal3.wav"), &louder).unwrap();
    let deadline = Instant::now() + Duration::from_millis(5000);
    while !app.shell.status.contains("normal-hitnormal3.wav") && Instant::now() < deadline {
        app.poll();
        std::thread::sleep(Duration::from_millis(20));
    }
    let document = app.document().unwrap();
    assert!(!document.files.iter().any(|name| name == "normal-hitnormal3.wav"), "still a pending file");
    assert_eq!(app.clip_for_lane(&hitnormal(3)).unwrap().samples, [0.5], "the layer keeps its own sound");
    assert!(app.shell.status.contains("normal-hitnormal3.wav"), "{}", app.shell.status);
    // Reported once: the watcher stops reading and decoding the file every second.
    app.shell.status.clear();
    // The window must exceed the 1 s SCAN_INTERVAL in sample_watch.rs with margin.
    let deadline = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < deadline {
        app.poll();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!app.shell.status.contains("normal-hitnormal3.wav"), "{}", app.shell.status);
}

#[test]
fn the_ledger_lists_each_sample_file_a_save_creates_and_drops_a_taken_back_one() {
    let scratch = Scratch::new("pending-ledger");
    let (mut app, _, _) = two_layers(&scratch, true);
    use_layer_2(&mut app);
    std::fs::write(scratch.path("backups"), b"not a folder").unwrap();
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.take().is_some());
    assert!(ledger(&app).is_empty(), "a taken-back file is not listed");
    std::fs::remove_file(scratch.path("backups")).unwrap();
    save_through_summary(&mut app, scratch.path("backups"));
    let entries = app.document().unwrap().pending.ledger().unwrap().entries().unwrap();
    assert_eq!(entries, [pending::PendingSample { name: "normal-hitnormal2.wav".into(), sha256: dawsu_foundation::digest::sha256_hex(TONE) }]);
}

#[test]
fn vst_drum_render_stages_avoids_existing_mapset_file_switches_lanes_in_one_undo_step_and_saves_cleanly() {
    struct NullBlockProcessor;
    impl drum_vst::DrumBlockProcessor for NullBlockProcessor {
        fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_audio_instruments::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
            left.fill(0.0);
            right.fill(0.0);
            true
        }
    }

    let scratch = Scratch::new("vst-render-staging");
    let mapset_dir = scratch.path("mapset");
    std::fs::create_dir_all(&mapset_dir).unwrap();
    let osu = mapset_dir.join("Map.osu");
    std::fs::write(
        &osu,
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:73:\n256,192,1500,1,0,0:0:0:73:\n",
    )
    .unwrap();
    // Pre-place vst-kick-v73.wav with known bytes in the mapset folder.
    let existing_bytes = b"KNOWN_MAPSET_WAV_BYTES_DO_NOT_OVERWRITE".to_vec();
    let existing_path = mapset_dir.join("vst-kick-v73.wav");
    std::fs::write(&existing_path, &existing_bytes).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, osu.clone());

    // Move the two moments onto a lane whose name sanitizes to "kick" at volume 73
    // (producing "vst-kick-v73.wav").
    let kick_lane = SampleIdentity::File("kick".into());
    let normal_lane = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(0) };
    {
        let doc = app.doc_session.document.as_mut().unwrap();
        doc.composer.apply("Use kick lane", |hits| {
            for m in [dawsu_hitsounding::MomentId(0), dawsu_hitsounding::MomentId(1)] {
                hits.remove_hit(m, &normal_lane);
                hits.add_hit_with_volume(m, kick_lane.clone(), 73);
            }
        });
    }
    let undo_steps_before = app.document().unwrap().composer.history.position();

    let (mut handle, _) =
        drum_vst::DrumVstLiveHandle::new("vst3-1".into(), "TestDrums".into(), "TestDrums.vst3".into(), None, true, Box::new(NullBlockProcessor));
    handle.set_routed_notes(HashMap::from([(kick_lane.clone(), 36)]));
    app.plugins.drum_vst = Some(handle);

    let expected_staging_dir = app.shell.data_root.join("renders").join(pending::mapset_key(&mapset_dir.canonicalize().unwrap()));
    let mut observed_staging_dir = None;

    let (plan, outputs) = app
        .render_drum_vst_to_wavs_with(VelocityExportMode::default(), |_vst3, _id, plan, staging_dir| {
            observed_staging_dir = Some(staging_dir.to_path_buf());
            vst3::execute_vst3_drum_export_with(plan, staging_dir, 44_100, |_events, raw_path, _opts| {
                let mut raw = Vec::new();
                for sample in [0.5_f32, -0.5, 0.25, -0.25] {
                    raw.extend_from_slice(&sample.to_le_bytes());
                }
                std::fs::write(raw_path, raw).unwrap();
                Ok(false)
            })
            .map_err(|e| e.to_string())
        })
        .unwrap();

    assert_eq!(observed_staging_dir.as_deref(), Some(expected_staging_dir.as_path()));
    assert_eq!(plan.jobs.len(), 1);
    let free_name = plan.jobs[0].filename.clone();
    assert_ne!(free_name, "vst-kick-v73.wav");
    assert_eq!(free_name, "vst-kick-v73-2.wav");
    assert_eq!(outputs.len(), 1);
    assert!(outputs[0].path.starts_with(&expected_staging_dir));

    // Mapset file must be byte-identical and NO new file written to mapset before Save!
    assert_eq!(std::fs::read(&existing_path).unwrap(), existing_bytes);
    assert_eq!(mapset(&mapset_dir), vec!["Map.osu", "vst-kick-v73.wav"]);

    // Rendered WAV is pending, playable in editor, and routed hits switched in ONE Undo step.
    let rendered_lane = SampleIdentity::File(free_name.clone());
    {
        let doc = app.document().unwrap();
        assert!(doc.pending.get(&free_name).is_some());
        assert!(!doc.files.iter().any(|f| f == &free_name));
        assert!(app.clip_for_lane(&rendered_lane).is_some());
        assert_eq!(doc.composer.history.position(), undo_steps_before + 1);
        let m0 = doc.composer.hitsounds().moment(dawsu_hitsounding::MomentId(0));
        let m1 = doc.composer.hitsounds().moment(dawsu_hitsounding::MomentId(1));
        assert!(!m0.has_hit(&kick_lane) && m0.has_hit(&rendered_lane));
        assert!(!m1.has_hit(&kick_lane) && m1.has_hit(&rendered_lane));
    }

    // Single Undo restores all routed hits back onto the original lane.
    assert!(app.doc_session.document.as_mut().unwrap().composer.history.undo());
    {
        let doc = app.document().unwrap();
        let m0 = doc.composer.hitsounds().moment(dawsu_hitsounding::MomentId(0));
        let m1 = doc.composer.hitsounds().moment(dawsu_hitsounding::MomentId(1));
        assert!(m0.has_hit(&kick_lane) && !m0.has_hit(&rendered_lane));
        assert!(m1.has_hit(&kick_lane) && !m1.has_hit(&rendered_lane));
    }

    // Redo + Save writes vst-kick-v73-2.wav into the mapset and tracks it on the ledger.
    assert!(app.doc_session.document.as_mut().unwrap().composer.history.redo());
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&existing_path).unwrap(), existing_bytes);
    assert!(mapset_dir.join(&free_name).is_file());
    assert!(ledger(&app).iter().any(|name| name == &free_name));
}
