use super::*;

#[test]
fn selected_lane_volume_and_shortcut_leave_other_voices_at_the_moment() {
    let fixture = Scratch::new("selected-lane-volume");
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
    let mut app = Application::headless();
    app.doc_session.project_root = Some(fixture.path("sessions"));
    open(&mut app, path.clone());
    let lanes: Vec<_> = app.document().unwrap().composer.hitsounds().moments()[0].hits().cloned().collect();
    let normal = lanes.iter().find(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })).unwrap().clone();
    let clap = lanes.iter().find(|lane| *lane != &normal).unwrap().clone();
    app.select_hit(HitKey { moment: 0, lane: clap.clone() }, false);
    app.set_selection_lane_scope(Some(BTreeSet::from([normal.clone()]))).unwrap();
    app.selection_volume(30, false);
    app.command("volumeUp");
    let gains = |app: &Application| {
        let moment = &app.document().unwrap().composer.hitsounds().moments()[0];
        (moment.hit_volume(&normal), moment.hit_volume(&clap))
    };
    assert_eq!(gains(&app), (35, 70));
    use dawsu_editor::keys::{Key, Mods};
    let fine = Mods::ALT.union(Mods::SHIFT);
    app.key(KeyChord::new(Key::Up, fine));
    assert_eq!(gains(&app), (36, 70));
    app.key(KeyChord::new(Key::Down, fine));
    assert_eq!(gains(&app), (35, 70));
    app.command("undo");
    assert_eq!(gains(&app), (36, 70));
    app.command("undo");
    assert_eq!(gains(&app), (35, 70));
    app.command("undo");
    assert_eq!(gains(&app), (30, 70));
    app.command("undo");
    assert_eq!(gains(&app), (70, 70));
    app.command("redo");
    app.command("redo");
    let save = |app: &mut Application| {
        app.save_with_backups(fixture.path("backups"));
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    };
    save(&mut app);
    let written = std::fs::read(&path).unwrap();
    assert_ne!(written, map);
    assert!(written.ends_with(b"128,192,1000,1,0,1:1:1:70:\n"));
    let decoded = Document::read(&path).unwrap();
    // Save merges per role at the clap's volume: the hitnormal file holds it at half.
    let saved = &decoded.composer.hitsounds().moments()[0];
    assert_eq!(saved.volume(), 70);
    assert!(saved.has_hit(&SampleIdentity::Standard {
        set: SampleSet::Normal,
        sound: Sound::Hit(Hitsound::Normal),
        index: dawsu_foundation::CustomIndex::new(2)
    }));
    let pcm = dawsu_audio::decode(&fixture.path("normal-hitnormal2.wav")).unwrap();
    assert!((pcm.samples[0] - 0.25 * 0.5).abs() < 0.0001);
    let pcm = dawsu_audio::decode(&fixture.path("normal-hitclap2.wav")).unwrap();
    assert!((pcm.samples[0] - 0.5).abs() < 0.0001);
    let mut reopened = Application::headless();
    reopened.doc_session.project_root = app.doc_session.project_root.clone();
    open(&mut reopened, path.clone());
    assert_eq!(gains(&reopened), (35, 70));
    save(&mut reopened);
    assert_eq!(std::fs::read(&path).unwrap(), written);

    // A pending recovery record must stay inactive if the map write fails.
    reopened.select_hit(HitKey { moment: 0, lane: clap.clone() }, false);
    reopened.set_selection_lane_scope(Some(BTreeSet::from([normal.clone()]))).unwrap();
    reopened.selection_volume(55, false);
    let blocked_backup = fixture.path("blocked");
    std::fs::write(&blocked_backup, b"not a backup directory").unwrap();
    reopened.save_with_backups(blocked_backup);
    let deadline = Instant::now() + Duration::from_secs(60);
    while reopened.jobs.busy {
        reopened.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(reopened.shell.error.is_some());
    assert!(reopened.is_dirty());
    assert_eq!(std::fs::read(&path).unwrap(), written);

    let mut retry = Application::headless();
    retry.doc_session.project_root = app.doc_session.project_root.clone();
    open(&mut retry, path.clone());
    assert_eq!(gains(&retry), (35, 70));

    let original_sample = fixture.path("normal-hitclap.wav");
    let mut changed = std::fs::read(&original_sample).unwrap();
    changed[44] ^= 1;
    std::fs::write(&original_sample, changed).unwrap();
    let mut external = Application::headless();
    external.doc_session.project_root = app.doc_session.project_root.clone();
    open(&mut external, path.clone());
    assert!(external.shell.warnings.iter().any(|warning| warning.contains("An original sample changed")));
    assert!(!external.document().unwrap().composer.hitsounds().moments()[0].has_hit(&clap));
    assert_eq!(std::fs::read(path).unwrap(), written);
}

#[test]
fn save_renders_the_mixes_it_can_and_lists_only_the_parts_it_leaves_out() {
    let scratch = Scratch::new("mix-beside-left-out");
    let (document, hits, project) = mix_and_unwritable(&scratch, "b.wav");
    let mut diagnostics = Vec::new();
    let plan = prepare(&scratch, &document, &hits, Some(&project), &mut diagnostics).unwrap();
    assert_eq!(diagnostics.iter().map(|p| p.time).collect::<Vec<_>>(), [2500.0], "the rendered mix is not a problem");
    assert_eq!(plan.left_out.len(), 1);
    assert_eq!(plan.mix_files.staged.len(), 1, "the circle's mix is rendered");
}

#[test]
fn hs_save_merges_per_role_on_a_circle_and_on_a_slider_head_through_a_green_line() {
    let scratch = Scratch::new("hs-merge-roles");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, SLIDER_MAP).unwrap();
    wav(&folder.join("normal-hitnormal3.wav"), 8192);
    wav(&folder.join("drum-hitfinish3.wav"), 4096);
    wav(&folder.join("soft-hitfinish4.wav"), 16384);
    let document = Document::read(&map).unwrap();
    let mut hits = document.composer.hitsounds().clone();
    let numbered = |set, sound, index| SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(index) };
    hits.set_moment_state(
        dawsu_hitsounding::MomentId(0),
        80,
        [
            (numbered(SampleSet::Normal, Hitsound::Normal, 3), 80),
            (numbered(SampleSet::Drum, Hitsound::Finish, 3), 80),
            (numbered(SampleSet::Soft, Hitsound::Finish, 4), 40),
        ],
    );
    // A slider head holds no index of its own: Save gives its mixes one through a green line.
    let head = hits.moments().iter().position(|m| matches!(m.place(), dawsu_hitsounding::Place::SliderNode { node: 0, .. })).unwrap();
    hits.set_moment_state(
        dawsu_hitsounding::MomentId(head),
        70,
        [(skin(SampleSet::Normal, Hitsound::Normal), 70), (skin(SampleSet::Drum, Hitsound::Finish), 70), (skin(SampleSet::Soft, Hitsound::Finish), 35)],
    );
    let project = project::Project::load(&scratch.path("projects"), None, &document.path).unwrap();
    let mut diagnostics = Vec::new();
    let plan = prepare(&scratch, &document, &hits, Some(&project), &mut diagnostics).unwrap();
    let names: Vec<_> = plan.mix_files.staged.iter().map(|mix| mix.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["normal-hitnormal2.wav", "drum-hitfinish2.wav", "drum-hitfinish5.wav"]);
    assert!((plan.mix_files.staged[0].clip().samples[0] - 0.25).abs() < 0.0001);
    assert!((plan.mix_files.staged[1].clip().samples[0] - (0.125 + 0.5 * 0.5)).abs() < 0.0001);
    let text = String::from_utf8(plan.out.to_bytes()).unwrap();
    assert!(text.contains("256,192,1000,1,4,1:3:2:80:\r\n"), "{text}");
    assert!(text.contains("100,100,2000,2,0,L|200:100,1,140,4|0,1:3|0:0\r\n"), "{text}");
    // The head's index 5 and the mix's volume go on a green line at the slider's start, given
    // back 6 ms later. The head plays skin sounds, so it keeps 70 (owner Q3, 2026-12-10): the
    // bundled osu! finish pair, which peaks above 0 dBFS, is turned down in its file instead.
    assert!(text.contains("2000,-100,4,1,5,70,0,0\r\n2006,-100,4,1,0,70,0,0\r\n"), "{text}");
    #[cfg(feature = "bundle-osu-defaults")]
    assert!(plan.mix_files.staged[2].notes().quieter_db > 0.0, "{:?}", plan.mix_files.staged[2].notes());
    assert!(plan.left_out.is_empty());
    assert!(diagnostics.is_empty(), "{:?}", diagnostics.iter().map(|p| &p.message).collect::<Vec<_>>());
}

#[test]
fn a_slider_sound_on_a_hit_is_left_out_and_save_writes_the_rest() {
    let scratch = Scratch::new("slider-sound-left-out");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, SLIDER_MAP).unwrap();
    let document = Document::read(&map).unwrap();
    let mut hits = document.composer.hitsounds().clone();
    let slide = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Slider(SliderSound::Slide), index: dawsu_foundation::CustomIndex::new(0) };
    hits.add_hit(dawsu_hitsounding::MomentId(0), slide);
    let tail = tail_id(&hits);
    hits.add_hit(tail, skin(SampleSet::Normal, Hitsound::Whistle));
    let project = project::Project::load(&scratch.path("projects"), None, &document.path).unwrap();
    let mut diagnostics = Vec::new();
    let plan = prepare(&scratch, &document, &hits, Some(&project), &mut diagnostics).unwrap();
    // The tail's whistle is written; the circle keeps its old line and is listed.
    let text = String::from_utf8(plan.out.to_bytes()).unwrap();
    assert!(text.contains("256,192,1000,1,0,0:0:0:0:\r\n"), "{text}");
    assert!(text.contains("100,100,2000,2,0,L|200:100,1,140,0|2"), "{text}");
    assert_eq!(plan.left_out.len(), 1);
    assert!(plan.mix_files.staged.is_empty());
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].time, 1000.0);
    assert_eq!(
        diagnostics[0].message,
        "At 1000 ms a slider sound (soft-sliderslide) is on a hit. osu! plays slider sounds only on a slider body. Remove it from the hit."
    );
}

/// The mix fails on a file that is in the folder but is not audio. A file that is not in the
/// folder no longer fails it: osu! plays the normal hitnormal in its place (`Lane::plays_as`),
/// and dawsu! ships that sound.
#[test]
fn a_failed_mix_render_stops_the_whole_save() {
    let scratch = Scratch::new("mix-render-fails");
    let (document, hits, project) = mix_and_unwritable(&scratch, "broken.wav");
    let mut diagnostics = Vec::new();
    let error = prepare(&scratch, &document, &hits, Some(&project), &mut diagnostics).err().unwrap();
    assert!(error.contains("Could not mix"), "{error}");
    // Every moment the Save would mix is named with the error, the tail's mix too.
    assert_eq!(diagnostics.iter().map(|p| p.time).collect::<Vec<_>>(), [1000.0, 2500.0]);
    assert!(diagnostics.iter().all(|p| p.message.contains("Could not mix")));
}

/// HS mode with a soft and a drum clap on the slider's tail, which no object line can hold, and
/// a finish on the circle, which Save can write.

#[test]
fn ctrl_s_with_left_out_moments_shows_the_summary_and_its_save_writes_the_rest() {
    let scratch = Scratch::new("save-leaves-out");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(app.save_problem_review(), "Ctrl+S shows the Save hitsounds summary first");
    assert!(app.save_review_files().is_some(), "the summary's Save writes the reviewed plan");
    assert_eq!(app.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [2500.0]);
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_MAP, "nothing is written before the summary's Save");
    app.answer_save_review(true);
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let saved = std::fs::read(&map).unwrap();
    assert_eq!(line(&saved, "100,100,2000,"), line(LEFT_OUT_MAP, "100,100,2000,"), "the slider keeps its line");
    assert_ne!(line(&saved, "256,192,1000,"), line(LEFT_OUT_MAP, "256,192,1000,"), "the circle's finish is written");
    assert!(!app.is_dirty());
    assert_eq!(app.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [2500.0], "the left-out moment stays listed");
    assert!(!app.save_problem_review());
}

/// Ctrl+S with a mix of `a.wav` and `b.wav` on the circle and a tail that is left out: the summary waits.
fn summary_with_a_mix(scratch: &Scratch) -> (Application, PathBuf) {
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, LEFT_OUT_MAP).unwrap();
    wav(&folder.join("a.wav"), 8192);
    wav(&folder.join("b.wav"), 4096);
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw a mix", |hits| {
        let sounds = [(SampleIdentity::File("a.wav".into()), 80), (SampleIdentity::File("b.wav".into()), 40)];
        hits.set_moment_state(dawsu_hitsounding::MomentId(0), 80, sounds);
        let tail = tail_id(hits);
        hits.add_hit(tail, skin(SampleSet::Soft, Hitsound::Clap));
        hits.add_hit(tail, skin(SampleSet::Drum, Hitsound::Clap));
    });
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(app.save_problem_review());
    let files = app.save_review_files().unwrap();
    assert_eq!(files.iter().filter(|(what, _)| *what == "Create WAV").count(), 1, "{files:?}");
    (app, map)
}

#[test]
fn a_sound_replaced_while_the_summary_waits_refuses_the_save() {
    let scratch = Scratch::new("summary-old-mix");
    let (mut app, map) = summary_with_a_mix(&scratch);
    let folder = map.parent().unwrap();
    let before = mapset(folder);
    wav(&folder.join("b.wav"), 2048);
    app.answer_save_review(true);
    wait(&mut app);
    let error = app.shell.error.clone().unwrap_or_default();
    assert!(error.contains("b.wav changed since the Save review. Review Save again."), "the Save wrote the mix of the old sound: {error:?}");
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_MAP);
    assert_eq!(mapset(folder), before, "no mix is written");
    assert!(app.is_dirty());
}

#[test]
fn a_summary_with_a_mix_saves_when_its_sounds_are_the_same() {
    let scratch = Scratch::new("summary-same-mix");
    let (mut app, map) = summary_with_a_mix(&scratch);
    let folder = map.parent().unwrap();
    let before = mapset(folder);
    app.answer_save_review(true);
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_ne!(std::fs::read(&map).unwrap(), LEFT_OUT_MAP);
    assert_eq!(mapset(folder).len(), before.len() + 1, "the mix is written");
    assert!(!app.is_dirty());
}

#[test]
fn written_follows_a_save_even_with_newer_edits_open_and_reproduces_the_file() {
    let scratch = Scratch::new("written-newer-revision");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    app.answer_save_review(true);
    assert!(app.jobs.busy);
    // A newer edit lands while the reviewed plan is written.
    app.doc_session.document.as_mut().unwrap().composer.apply("Newer edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 55));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(app.shell.status.contains("earlier revision"), "{}", app.shell.status);
    let doc = app.document().unwrap();
    let (again, problems, _) = compile_for_save(&doc.compile_base, &doc.written, true, &BTreeSet::new(), true, &|| false, &mut |_, _| {}).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(again.to_bytes(), std::fs::read(&map).unwrap(), "the hits as last written reproduce the file");
    assert!(!doc.written.moment(tail_id(&doc.written)).is_changed(), "the left-out tail is written as opened");
}

#[test]
fn a_node_written_by_one_save_keeps_those_fields_when_the_next_save_leaves_it_out() {
    let scratch = Scratch::new("node-keeps-written");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Drum clap only later", |hits| {
        hits.remove_hit(tail_id(hits), &skin(SampleSet::Drum, Hitsound::Clap));
    });
    save_through_summary(&mut app, scratch.path("backups"));
    let first = std::fs::read(&map).unwrap();
    assert_ne!(line(&first, "100,100,2000,"), line(LEFT_OUT_MAP, "100,100,2000,"), "save 1 writes the soft clap");
    app.doc_session.document.as_mut().unwrap().composer.apply("Drum clap", |hits| {
        hits.add_hit(tail_id(hits), skin(SampleSet::Drum, Hitsound::Clap));
    });
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(app.output_problems().len(), 1);
    assert_eq!(line(&std::fs::read(&map).unwrap(), "100,100,2000,"), line(&first, "100,100,2000,"));
}

#[test]
fn left_out_moments_are_kept_in_the_project_through_session_writes_and_come_back_on_reopen() {
    let scratch = Scratch::new("record-kept");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    let other = map.with_file_name("b.osu");
    std::fs::write(&other, LEFT_OUT_MAP).unwrap();
    let drawn = tail_hits(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    let record = record_json(&app);
    assert_eq!(record["current"]["moments"].as_array().map(Vec::len), Some(1), "{record}");
    assert_eq!(record["current"]["moments"][0]["object"], 1);
    assert_eq!(record["current"]["moments"][0]["node"], 1);
    // C1: session writes and a difficulty switch keep the record.
    app.editor_view.zoom = 0.5;
    app.save_session().unwrap();
    open(&mut app, other.clone());
    open(&mut app, map.clone());
    assert_eq!(tail_hits(&app), drawn, "the drawn hits are back on the tail");
    let hits = app.document().unwrap().composer.hitsounds();
    assert!(hits.moment(tail_id(hits)).is_changed(), "the tail still differs from the file");
    assert!(!app.is_dirty());
    assert_eq!(app.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [2500.0], "listed before any Save");
    let reopened = reopen(&app, &map);
    assert_eq!(tail_hits(&reopened), drawn);
    assert_eq!(reopened.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [2500.0]);
    assert_eq!(std::fs::read(&other).unwrap(), LEFT_OUT_MAP);
}

/// The session file as an older dawsu! writes it: a left-out part does not say what the file plays.
fn forget_what_the_file_plays(session: &Path) {
    let mut file: serde_json::Value = serde_json::from_slice(&std::fs::read(session).unwrap()).unwrap();
    let record = file.pointer_mut("/settings/unwritten/current").unwrap();
    for (list, fields) in [("moments", &["plays"][..]), ("bodies", &["plays", "time_bits"])] {
        for part in record[list].as_array_mut().unwrap() {
            fields.iter().for_each(|field| assert!(part.as_object_mut().unwrap().remove(*field).is_some(), "{list} without {field}"));
        }
    }
    std::fs::write(session, serde_json::to_vec(&file).unwrap()).unwrap();
}

#[test]
fn left_out_hits_come_back_after_a_save_in_osu_that_left_their_spot_alone() {
    let scratch = Scratch::new("record-followed");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    let drawn = tail_hits(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    let record = record_json(&app);
    let session = app.doc_session.project.as_ref().unwrap().path().to_owned();
    let mut edited = std::fs::read(&map).unwrap();
    edited.extend(b"300,200,4000,1,0,0:0:0:0:\r\n");
    std::fs::write(&map, &edited).unwrap();
    let before = std::fs::read(&session).unwrap();
    let mut reopened = reopen(&app, &map);
    assert_eq!(tail_hits(&reopened), drawn);
    assert_eq!(reopened.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [2500.0], "listed before any Save");
    assert!(reopened.shell.warnings.is_empty(), "{:?}", reopened.shell.warnings);
    assert_eq!(record_json(&reopened), record, "opening stores nothing");
    assert_eq!((std::fs::read(&map).unwrap(), std::fs::read(&session).unwrap()), (edited.clone(), before));
    save_through_summary(&mut reopened, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), edited);
    assert_eq!(record_json(&reopened)["current"]["map_digest"], dawsu_foundation::digest::sha256_hex(&edited));
    assert_eq!(tail_hits(&reopen(&app, &map)), drawn);
}

#[test]
fn a_finish_added_in_osu_where_a_hit_was_left_out_stays_and_the_time_is_named() {
    let scratch = Scratch::new("record-spot-changed");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    save_through_summary(&mut app, scratch.path("backups"));
    let record = record_json(&app);
    let text = String::from_utf8(std::fs::read(&map).unwrap()).unwrap();
    let slider = "100,100,2000,2,0,L|200:100,1,140\r\n";
    assert!(text.contains(slider), "{text}");
    std::fs::write(&map, text.replace(slider, "100,100,2000,2,0,L|200:100,1,140,0|4,0:0|0:0,0:0:0:0:\r\n")).unwrap();
    let mut reopened = reopen(&app, &map);
    let tail = tail_hits(&reopened);
    assert!(tail.iter().any(|(lane, _)| *lane == skin(SampleSet::Normal, Hitsound::Finish)), "osu!'s finish stays: {tail:?}");
    assert!(!tail.iter().any(|(lane, _)| *lane == skin(SampleSet::Drum, Hitsound::Clap)));
    assert!(reopened.shell.warnings.iter().any(|w| w.contains("changed outside dawsu!") && w.contains("00:02.500")), "{:?}", reopened.shell.warnings);
    assert_eq!(record_json(&reopened), record, "the record is kept until the next Save");
    save_through_summary(&mut reopened, scratch.path("backups"));
    assert!(reopen(&app, &map).shell.warnings.is_empty(), "the next Save settles it");
}

#[test]
fn a_digest_mismatch_puts_nothing_back_keeps_the_record_and_names_the_times() {
    let scratch = Scratch::new("record-mismatch");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    save_through_summary(&mut app, scratch.path("backups"));
    forget_what_the_file_plays(app.doc_session.project.as_ref().unwrap().path());
    let record = record_json(&app);
    let mut edited = std::fs::read(&map).unwrap();
    edited.extend(b"// edited in another program\r\n");
    std::fs::write(&map, &edited).unwrap();
    let reopened = reopen(&app, &map);
    assert!(reopened.shell.warnings.iter().any(|w| w.contains("changed outside dawsu!") && w.contains("00:02.500")), "{:?}", reopened.shell.warnings);
    assert!(!tail_hits(&reopened).iter().any(|(lane, _)| *lane == skin(SampleSet::Drum, Hitsound::Clap)));
    assert_eq!(record_json(&reopened), record, "the record is kept until the next Save");
}

#[test]
fn a_record_that_fails_its_checks_puts_nothing_back_warns_and_is_kept() {
    let scratch = Scratch::new("record-invalid");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    save_through_summary(&mut app, scratch.path("backups"));
    let path = app.doc_session.project.as_ref().unwrap().path().to_path_buf();
    let reopened = reopen(&app, &map);
    let written = {
        let doc = reopened.document().unwrap();
        let tail = doc.written.moment(tail_id(&doc.written));
        tail.hits().map(|lane| (lane.clone(), tail.hit_volume(lane))).collect::<Vec<_>>()
    };
    assert_ne!(tail_hits(&reopened), written, "the untouched record puts the drawn hits back");
    for (field, value, reason) in [
        ("/settings/unwritten/current/moments/0/hits/0/volume", serde_json::json!(150), "volume 150 is out of range"),
        ("/settings/unwritten/current/moments/0/object", serde_json::json!(99), "an object is missing"),
        ("/settings/unwritten/current/moments/0/time_bits", serde_json::json!(1), "a moment moved"),
        ("/settings/unwritten/current/moments/0/hits/0/lane", serde_json::json!("Nope|x"), "unknown lane"),
    ] {
        let mut file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let original = file.clone();
        *file.pointer_mut(field).unwrap() = value;
        std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        let tampered = std::fs::read(&path).unwrap();
        let reopened = reopen(&app, &map);
        assert!(reopened.shell.warnings.iter().any(|w| w.contains("could not be put back") && w.contains(reason)), "{reason}: {:?}", reopened.shell.warnings);
        assert_eq!(tail_hits(&reopened), written, "{reason}: nothing is put back");
        assert!(reopened.output_problems().is_empty(), "{reason}: nothing is listed");
        assert_eq!(std::fs::read(&path).unwrap(), tampered, "{reason}: the record is kept");
        std::fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    }
}

#[test]
fn a_failed_record_write_writes_no_osu() {
    let scratch = Scratch::new("record-stage-fails");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    app.save_session().unwrap();
    // The project's backup folder can't be made, so the staged record can't be written.
    std::fs::write(scratch.path("projects").join("backups"), b"not a folder").unwrap();
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.save_problem_review());
    app.answer_save_review(true);
    wait(&mut app);
    assert!(app.shell.error.is_some());
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_MAP);
    assert!(app.is_dirty());
}

#[test]
fn a_failed_record_update_after_the_write_names_the_left_out_moments() {
    let scratch = Scratch::new("record-promote-fails");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    let drawn = tail_hits(&app);
    // No project file yet: the record is staged by creating it, and only the update after the
    // `.osu` write needs the (blocked) backup folder.
    std::fs::create_dir_all(scratch.path("projects")).unwrap();
    std::fs::write(scratch.path("projects").join("backups"), b"not a folder").unwrap();
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    app.answer_save_review(true);
    wait(&mut app);
    assert_ne!(std::fs::read(&map).unwrap(), LEFT_OUT_MAP, "the difficulty is written");
    assert!(app.shell.error.is_some());
    assert_eq!(app.shell.status, "Difficulty saved. Left-out moments could not be recorded.");
    assert_eq!(tail_hits(&reopen(&app, &map)), drawn, "the staged record still puts them back");
}

#[test]
fn a_crash_after_the_osu_write_restores_the_staged_record_on_reopen() {
    let scratch = Scratch::new("record-crash");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    let drawn = tail_hits(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    // As if dawsu! stopped between the `.osu` write and the promote.
    let path = app.doc_session.project.as_ref().unwrap().path().to_path_buf();
    let mut file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let current = file["settings"]["unwritten"]["current"].take();
    file["settings"]["unwritten"] = serde_json::json!({
        "current": null, "pending": current, "before": dawsu_foundation::digest::sha256_hex(LEFT_OUT_MAP),
    });
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    assert_eq!(tail_hits(&reopen(&app, &map)), drawn);
}

#[test]
fn fixing_the_moment_and_saving_clears_the_record() {
    let scratch = Scratch::new("record-cleared");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    save_through_summary(&mut app, scratch.path("backups"));
    app.doc_session.document.as_mut().unwrap().composer.apply("Fix", |hits| {
        hits.remove_hit(tail_id(hits), &skin(SampleSet::Drum, Hitsound::Clap));
    });
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(!app.save_problem_review(), "nothing is left out, so Save writes straight away");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(record_json(&app)["current"]["moments"], serde_json::json!([]));
    assert_ne!(line(&std::fs::read(&map).unwrap(), "100,100,2000,"), line(LEFT_OUT_MAP, "100,100,2000,"));
    assert!(app.output_problems().is_empty());
}

#[test]
fn saving_twice_with_a_left_out_moment_changes_neither_file() {
    let scratch = Scratch::new("record-twice");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    save_through_summary(&mut app, scratch.path("backups"));
    let project = app.doc_session.project.as_ref().unwrap().path().to_path_buf();
    let (osu, json) = (std::fs::read(&map).unwrap(), std::fs::read(&project).unwrap());
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), osu);
    assert_eq!(std::fs::read(&project).unwrap(), json);
    let mut reopened = reopen(&app, &map);
    save_through_summary(&mut reopened, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), osu);
    assert_eq!(std::fs::read(&project).unwrap(), json);
}

#[test]
fn a_body_volume_left_out_in_hs_mode_comes_back_with_its_head() {
    let scratch = Scratch::new("record-body");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, LEFT_OUT_HEAD_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Body volume", |hits| hits.set_body_volume(0, 40));
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_HEAD_MAP, "no room for the green line a body volume needs");
    assert_eq!(app.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [2000.0, 2000.0], "the body and its head are both listed");
    assert!(app.shell.status.contains("Saved with backup. 2 parts left out."), "{}", app.shell.status);
    let messages: Vec<_> = app.output_problems().into_iter().map(|p| p.message).collect();
    assert_eq!(messages.iter().filter(|m| m.contains("slider body volume")).count(), 1, "the body's row differs from its head's: {messages:?}");
    let record = record_json(&app);
    assert_eq!(record["current"]["bodies"][0]["volume"], 40, "{record}");
    let reopened = reopen(&app, &map);
    let hits = reopened.document().unwrap().composer.hitsounds();
    assert_eq!(hits.bodies()[0].volume(), 40);
    let head = hits.moments().iter().find(|m| matches!(m.place(), dawsu_hitsounding::Place::SliderNode { node: 0, .. })).unwrap();
    assert_eq!(head.volume(), 40);
    let mut edited = std::fs::read(&map).unwrap();
    edited.extend(b"// edited in another program\r\n");
    std::fs::write(&map, &edited).unwrap();
    let followed = reopen(&app, &map);
    assert_eq!(followed.document().unwrap().composer.hitsounds().bodies()[0].volume(), 40, "the slider body volume is back");
    assert!(followed.shell.warnings.is_empty(), "{:?}", followed.shell.warnings);
    // A session of an older dawsu! does not say what the file plays there.
    forget_what_the_file_plays(app.doc_session.project.as_ref().unwrap().path());
    let changed = reopen(&app, &map);
    assert_ne!(changed.document().unwrap().composer.hitsounds().bodies()[0].volume(), 40);
    assert!(changed.shell.warnings.iter().any(|w| w.contains("00:02.000") && w.contains("slider body volume")), "{:?}", changed.shell.warnings);
}

#[test]
fn per_hit_volumes_of_a_left_out_node_survive_reopen_and_the_next_save() {
    let scratch = Scratch::new("record-gains");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, LEFT_OUT_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Two volumes", |hits| {
        let tail = tail_id(hits);
        hits.add_hit(tail, skin(SampleSet::Soft, Hitsound::Clap));
        hits.set_hit_volume(tail, &skin(SampleSet::Soft, Hitsound::Clap), 40);
    });
    let drawn = tail_hits(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    let mut reopened = reopen(&app, &map);
    assert_eq!(tail_hits(&reopened), drawn);
    let hits = reopened.document().unwrap().composer.hitsounds();
    assert!(hits.moment(tail_id(hits)).is_changed(), "gain recovery must not make the drawn gains the baseline");
    assert_eq!(reopened.output_problems().len(), 1, "still listed after reopen");
    save_through_summary(&mut reopened, scratch.path("backups"));
    assert_eq!(record_json(&reopened)["current"]["moments"].as_array().map(Vec::len), Some(1));
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_MAP);
}
