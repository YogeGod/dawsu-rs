use super::*;

#[test]
fn undo_after_restoring_a_recovery_copy_keeps_loose_hits() {
    let scratch = Scratch::new("recovery-undo-loose");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, SLIDER_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    app.shell.data_root = scratch.path("data");
    open(&mut app, map.clone());
    app.doc_session.document.as_mut().unwrap().composer.add(3000.0, skin(SampleSet::Soft, Hitsound::Clap), 80, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    app.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 33));
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let mut restored = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    restored.doc_session.project_root = app.doc_session.project_root.clone();
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    restored.command("undo");
    let loose = |app: &Application| {
        app.document()
            .unwrap()
            .composer
            .hitsounds()
            .moments()
            .iter()
            .filter(|m| m.place() == dawsu_hitsounding::Place::NoObject && m.hits().next().is_some())
            .count()
    };
    assert_eq!(loose(&restored), 1, "the last Save's loose hit is still drawn after undo");
    assert!(!restored.is_dirty());
    let doc = restored.document().unwrap();
    assert!(
        doc.written.moments().iter().all(|m| m.place() != dawsu_hitsounding::Place::NoObject || m.hits().next().is_none()),
        "loose hits never count as written outside HS mode"
    );
}

#[test]
fn a_body_volume_left_out_in_normal_mode_keeps_the_head_written_beside_it() {
    let scratch = Scratch::new("record-body-green-lines");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, SLIDER_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.doc_session.document.as_mut().unwrap().composer.apply("Body 40, head 60", |hits| {
        hits.set_body_volume(0, 40);
        let head = hits.moments().iter().position(|m| matches!(m.place(), dawsu_hitsounding::Place::SliderNode { node: 0, .. })).unwrap();
        hits.set_volume(dawsu_hitsounding::MomentId(head), 60);
    });
    save_through_summary(&mut app, scratch.path("backups"));
    let saved = std::fs::read(&map).unwrap();
    let text = String::from_utf8_lossy(&saved);
    assert!(text.contains(",60,0,0\r\n"), "the head's green line is written:\n{text}");
    // Only the edited head gains an explicit Normal bank. The tail and unrelated circle stay inherited.
    assert_eq!(line(&saved, "100,100,2000,"), format!("{},0|0,1:0|0:0", line(SLIDER_MAP, "100,100,2000,")));
    assert_eq!(line(&saved, "256,192,1000,"), line(SLIDER_MAP, "256,192,1000,"));
    let record = record_json(&app);
    assert_eq!(record["current"]["bodies"].as_array().map(Vec::len), Some(1), "{record}");
    assert_eq!(record["current"]["moments"], serde_json::json!([]), "{record}");
    assert_eq!(app.output_problems().len(), 1);
    let project = app.doc_session.project.as_ref().unwrap().path().to_path_buf();
    let json = std::fs::read(&project).unwrap();
    let mut reopened = reopen(&app, &map);
    let hits = reopened.document().unwrap().composer.hitsounds();
    assert_eq!(hits.bodies()[0].volume(), 40);
    let head = hits.moments().iter().find(|m| matches!(m.place(), dawsu_hitsounding::Place::SliderNode { node: 0, .. })).unwrap();
    assert_eq!(head.volume(), 60);
    assert_eq!(reopened.output_problems().len(), 1, "listed again on reopen");
    save_through_summary(&mut reopened, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), saved);
    assert_eq!(std::fs::read(&project).unwrap(), json);
}

#[test]
fn the_objects_row_keeps_every_object_after_a_save_adds_green_lines() {
    let scratch = Scratch::new("objects-row-after-green-lines");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, SLIDER_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    let before = presentation::gameplay_overlay(app.document().unwrap());
    assert!(!before.points.is_empty());
    app.doc_session.document.as_mut().unwrap().composer.apply("Head 60", |hits| {
        let head = hits.moments().iter().position(|m| matches!(m.place(), dawsu_hitsounding::Place::SliderNode { node: 0, .. })).unwrap();
        hits.set_volume(dawsu_hitsounding::MomentId(head), 60);
    });
    save_through_summary(&mut app, scratch.path("backups"));
    let saved = std::fs::read(&map).unwrap();
    assert!(String::from_utf8_lossy(&saved).contains(",60,0,0\r\n"), "Save wrote a green line above the objects");
    // The saved file's lines moved down; the composer's objects must still find theirs.
    assert_eq!(presentation::gameplay_overlay(app.document().unwrap()), before);
    let doc = app.document().unwrap();
    assert_eq!(doc.file.original_bytes(), &saved[..], "the document holds what is on disk");
    assert_eq!(doc.file.to_bytes(), saved);
}

#[test]
fn a_recovery_copy_taken_after_a_partial_save_restores() {
    let scratch = Scratch::new("recovery-after-partial-save");
    let (mut app, _map) = open_left_out_fixture(&scratch, true);
    app.shell.data_root = scratch.path("data");
    let drawn = tail_hits(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    app.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 33));
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let mut restored = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    restored.doc_session.project_root = app.doc_session.project_root.clone();
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    let hits = restored.document().unwrap().composer.hitsounds();
    assert_eq!(hits.moment(dawsu_hitsounding::MomentId(0)).volume(), 33);
    assert_eq!(tail_hits(&restored), drawn);
    assert!(restored.is_dirty());
    let doc = restored.document().unwrap();
    assert!(!doc.written.moment(tail_id(&doc.written)).is_changed(), "what was last written comes from the copy's last Save");
}

#[test]
fn undo_then_save_after_restoring_a_recovery_copy_keeps_the_left_out_hits() {
    for reopened in [false, true] {
        let scratch = Scratch::new("recovery-undo-left-out");
        let (mut restored, drawn) = restore_after_partial_save(&scratch, reopened);
        restored.command("undo");
        assert_eq!(tail_hits(&restored), drawn, "Undo returns to the hits as drawn at the last Save");
        assert!(!restored.is_dirty());
        save_through_summary(&mut restored, scratch.path("backups"));
        assert_eq!(record_json(&restored)["current"]["moments"].as_array().map(Vec::len), Some(1), "the left-out tail is still kept");
        let map = restored.document().unwrap().path.clone();
        assert_eq!(tail_hits(&reopen(&restored, &map)), drawn);
    }
}

#[test]
fn a_restored_recovery_copy_lists_left_out_moments_straight_away() {
    let scratch = Scratch::new("recovery-lists-left-out");
    let (restored, _) = restore_after_partial_save(&scratch, false);
    assert_eq!(restored.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [2500.0]);
}

#[test]
fn an_old_recovery_copy_without_drawn_hits_still_restores() {
    let scratch = Scratch::new("recovery-old-format");
    let (mut app, _map) = open_left_out_fixture(&scratch, true);
    app.shell.data_root = scratch.path("data");
    save_through_summary(&mut app, scratch.path("backups"));
    app.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 33));
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    // A copy an earlier build wrote has no drawn hits for its last Save.
    let path = scratch.path("data").join("recovery").join(&offer.id);
    let mut copy: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    copy["checkpoint"]["last_save"].as_object_mut().unwrap().remove("drawn");
    copy["checkpoint"]["last_save"].as_object_mut().unwrap().remove("ownership");
    copy["checkpoint"]["last_save"]["hits"].as_object_mut().unwrap().remove("bodies");
    copy["checkpoint"]["working"]["hits"].as_object_mut().unwrap().remove("bodies");
    std::fs::write(&path, serde_json::to_vec(&copy).unwrap()).unwrap();
    let mut restored = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    restored.doc_session.project_root = app.doc_session.project_root.clone();
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    assert_eq!(restored.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).volume(), 33);
}

#[test]
fn a_recovery_copy_preserves_per_hit_volumes() {
    let scratch = Scratch::new("recovery-per-hit-volumes");
    let (mut app, _map) = open_left_out_fixture(&scratch, true);
    app.shell.data_root = scratch.path("data");
    let clap = skin(SampleSet::Normal, Hitsound::Clap);
    app.doc_session.document.as_mut().unwrap().composer.apply("Quiet clap", |hits| {
        let m = dawsu_hitsounding::MomentId(0);
        hits.set_volume(m, 100);
        hits.add_hit(m, clap.clone());
        hits.set_hit_volume(m, &clap, 30);
    });
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let mut restored = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    restored.doc_session.project_root = app.doc_session.project_root.clone();
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    let moment = restored.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0));
    assert_eq!(moment.volume(), 100);
    assert_eq!(moment.hit_volume(&clap), 30);
}

#[test]
fn an_unrelated_edit_keeps_a_left_out_moment_listed_and_editing_it_drops_it() {
    let scratch = Scratch::new("left-out-listing");
    let (mut app, _map) = open_left_out_fixture(&scratch, true);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(app.output_problems().len(), 1);
    app.doc_session.document.as_mut().unwrap().composer.apply("Unrelated", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 30));
    assert_eq!(app.output_problems().len(), 1, "an unrelated edit keeps it listed");
    app.doc_session.document.as_mut().unwrap().composer.apply("Edit the tail", |hits| {
        let tail = tail_id(hits);
        hits.set_hit_volume(tail, &skin(SampleSet::Drum, Hitsound::Clap), 20);
    });
    assert!(app.output_problems().is_empty(), "editing the moment drops it until the next Save");
    app.doc_session.document.as_mut().unwrap().composer.undo();
    assert_eq!(app.output_problems().len(), 1, "undo brings back what was left out");
    app.set_hs_mode(false);
    assert!(app.output_problems().is_empty(), "the list belongs to the HS mode it was saved in");
}

#[test]
fn a_generate_review_keeps_the_left_out_moments_listed() {
    let scratch = Scratch::new("left-out-generate");
    let (mut app, _map) = open_left_out_fixture(&scratch, true);
    save_through_summary(&mut app, scratch.path("backups"));
    app.generate();
    wait(&mut app);
    assert!(app.output_problems().iter().any(|p| p.time == 2500.0), "the badge stays");
}

#[test]
fn an_hs_group_never_written_makes_no_circle_and_comes_back_as_loose_hits() {
    let scratch = Scratch::new("record-loose-group");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    let other = folder.join("b.osu");
    std::fs::write(&map, LEFT_OUT_INDEXED_MAP).unwrap();
    std::fs::write(&other, LEFT_OUT_INDEXED_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.set_hs_mode(true);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.add(3000.0, skin(SampleSet::Soft, Hitsound::Normal), 80, 0.0);
    composer.add(3000.0, skin(SampleSet::Soft, Hitsound::Clap), 80, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_INDEXED_MAP, "no 256,192 placeholder circle");
    assert_eq!(stored(&app).unanchored.map(|rows| rows.len()), Some(2));
    app.editor_view.zoom = 0.5;
    app.save_session().unwrap();
    open(&mut app, other);
    open(&mut app, map.clone());
    let reopened = reopen(&app, &map);
    for app in [&app, &reopened] {
        let loose: Vec<_> = app.document().unwrap().composer.hitsounds().moments().iter().filter(|m| m.place() == dawsu_hitsounding::Place::NoObject).collect();
        assert_eq!(loose.len(), 1);
        assert_eq!(loose[0].hits().count(), 2);
        assert_eq!(app.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [3000.0]);
    }
}

#[test]
fn an_hs_group_written_before_and_left_out_later_keeps_one_circle() {
    let scratch = Scratch::new("record-written-group");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, LEFT_OUT_INDEXED_MAP).unwrap();
    wav(&folder.join("voice.wav"), 8192);
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.add(3000.0, SampleIdentity::File("voice.wav".into()), 80, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    let first = std::fs::read(&map).unwrap();
    assert_eq!(app.document().unwrap().file.hit_objects().len(), 2);
    // A filename plus clap can now be mixed. A native whistle still needs the blocked index reset.
    app.doc_session.document.as_mut().unwrap().composer.add(3000.0, skin(SampleSet::Soft, Hitsound::Whistle), 80, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), first, "the circle keeps its last written hits");
    assert_eq!(record_json(&app)["current"]["moments"][0]["object"], 1);
    let mut reopened = reopen(&app, &map);
    let doc = reopened.document().unwrap();
    assert_eq!(doc.file.hit_objects().len(), 2);
    let circle = doc.composer.hitsounds().moments().iter().find(|m| m.time().ms() == 3000.0).unwrap();
    assert_eq!(circle.hits().count(), 2, "the drawn hits are back on the one circle");
    assert_eq!(project_hits(doc).len(), 0, "and not as loose hits too");
    save_through_summary(&mut reopened, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), first);
}

#[test]
fn loose_hits_saved_outside_hs_mode_never_count_as_a_written_circle() {
    let scratch = Scratch::new("loose-never-a-circle");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, LEFT_OUT_INDEXED_MAP).unwrap();
    wav(&folder.join("voice.wav"), 8192);
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.doc_session.document.as_mut().unwrap().composer.add(3000.0, SampleIdentity::File("voice.wav".into()), 80, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_INDEXED_MAP, "outside HS mode a loose hit stays in the project");
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.add(3000.0, skin(SampleSet::Soft, Hitsound::Whistle), 80, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_INDEXED_MAP, "the group was never a circle, so none is made");
    assert_eq!(app.output_problems().len(), 1);
}

#[test]
fn cancel_or_show_in_the_summary_drops_the_pending_save() {
    let scratch = Scratch::new("summary-cancel");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    app.review_save();
    wait(&mut app);
    assert!(app.save_problem_review());
    assert!(app.save_review_files().is_some());
    app.dismiss_save_problem_review();
    assert!(!app.save_problem_review());
    assert!(app.save_review_files().is_none(), "Review Save must not pop up straight after");
    app.answer_save_review(true);
    wait(&mut app);
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_MAP);
    assert!(app.is_dirty());
}

#[test]
fn without_a_project_save_still_refuses_to_leave_moments_out() {
    let scratch = Scratch::new("no-project-refuses");
    let (mut app, map) = open_left_out_fixture(&scratch, false);
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.as_deref().is_some_and(|e| e.contains("cannot be written")), "{:?}", app.shell.error);
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_MAP);
    assert!(app.is_dirty());
}

#[test]
fn a_pending_open_save_shows_the_summary_first_and_opens_after_its_save() {
    let scratch = Scratch::new("pending-open-summary");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    let other = map.with_file_name("b.osu");
    std::fs::write(&other, LEFT_OUT_MAP).unwrap();
    app.request_open(other.clone());
    assert!(app.shell.pending_open.is_some());
    app.save();
    wait(&mut app);
    assert!(app.shell.error.is_none() && app.is_dirty() && app.save_problem_review(), "{:?}", app.shell.error);
    assert_eq!(std::fs::read(&map).unwrap(), LEFT_OUT_MAP, "nothing is written before the summary's Save");
    assert!(app.shell.pending_open.is_some());
    app.answer_save_review(true);
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(app.document().unwrap().path, other.canonicalize().unwrap(), "the pending difficulty opens");
}

#[test]
fn editing_a_left_out_hs_group_drops_it_from_the_list_and_undo_brings_it_back() {
    let scratch = Scratch::new("left-out-group-listing");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, LEFT_OUT_INDEXED_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.set_hs_mode(true);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.add(3000.0, skin(SampleSet::Soft, Hitsound::Normal), 80, 0.0);
    composer.add(3000.0, skin(SampleSet::Soft, Hitsound::Clap), 80, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(app.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [3000.0]);
    app.doc_session.document.as_mut().unwrap().composer.add(3000.0, skin(SampleSet::Soft, Hitsound::Finish), 80, 0.0);
    assert!(app.output_problems().is_empty(), "the group no longer holds what Save left out");
    app.doc_session.document.as_mut().unwrap().composer.undo();
    assert_eq!(app.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [3000.0]);
}

#[test]
fn a_left_out_tail_beside_a_written_head_green_line_comes_back_on_reopen() {
    let scratch = Scratch::new("left-out-tail-green-line");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, SLIDER_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.doc_session.document.as_mut().unwrap().composer.apply("Head 60, empty tail", |hits| {
        let head = hits.moments().iter().position(|m| matches!(m.place(), dawsu_hitsounding::Place::SliderNode { node: 0, .. })).unwrap();
        hits.set_volume(dawsu_hitsounding::MomentId(head), 60);
        let tail = tail_id(hits);
        let lanes: Vec<_> = hits.moment(tail).hits().cloned().collect();
        for lane in lanes {
            hits.remove_hit(tail, &lane);
        }
    });
    let drawn = tail_hits(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    let saved = std::fs::read(&map).unwrap();
    assert_ne!(saved, SLIDER_MAP, "the head's green line is written");
    assert_eq!(app.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [2500.0]);
    let reopened = reopen(&app, &map);
    assert!(!reopened.shell.warnings.iter().any(|w| w.contains("left out")), "{:?}", reopened.shell.warnings);
    assert_eq!(tail_hits(&reopened), drawn);
    assert_eq!(reopened.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [2500.0]);
}

#[test]
fn an_hs_circle_made_before_a_left_out_tail_shifts_its_record_ordinal_and_reopen_matches() {
    let scratch = Scratch::new("left-out-ordinal-shift");
    let (mut app, map) = open_left_out_fixture(&scratch, true);
    app.doc_session.document.as_mut().unwrap().composer.add(500.0, skin(SampleSet::Normal, Hitsound::Normal), 80, 0.0);
    let drawn = tail_hits(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(app.document().unwrap().file.hit_objects().len(), 3);
    assert_eq!(record_json(&app)["current"]["moments"][0]["object"], 2);
    let mut reopened = reopen(&app, &map);
    assert!(!reopened.shell.warnings.iter().any(|w| w.contains("left out")), "{:?}", reopened.shell.warnings);
    assert_eq!(tail_hits(&reopened), drawn);
    assert_eq!(reopened.output_problems().iter().map(|p| p.time).collect::<Vec<_>>(), [2500.0]);
    let before = std::fs::read(&map).unwrap();
    save_through_summary(&mut reopened, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), before);
}

#[test]
fn an_emptied_circle_is_left_out_and_comes_back_empty_on_reopen() {
    let scratch = Scratch::new("left-out-empty-circle");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, SLIDER_MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.doc_session.document.as_mut().unwrap().composer.apply("Empty the circle", |hits| {
        let lanes: Vec<_> = hits.moment(dawsu_hitsounding::MomentId(0)).hits().cloned().collect();
        for lane in lanes {
            hits.remove_hit(dawsu_hitsounding::MomentId(0), &lane);
        }
    });
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(&map).unwrap(), SLIDER_MAP);
    assert_eq!(app.output_problems().len(), 1);
    let reopened = reopen(&app, &map);
    assert!(!reopened.shell.warnings.iter().any(|w| w.contains("left out")), "{:?}", reopened.shell.warnings);
    assert_eq!(reopened.document().unwrap().composer.hitsounds().moment(dawsu_hitsounding::MomentId(0)).hits().count(), 0);
    assert_eq!(reopened.output_problems().len(), 1);
}

#[test]
fn a_renamed_difficulty_keeps_its_loose_hits() {
    let scratch = Scratch::new("renamed-loose-hit");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    let more: String = (1..12).map(|n| format!("{},192,{},1,0,0:0:0:0:\r\n", 20 * n, 1000 + 150 * n)).collect();
    std::fs::write(&map, [LEFT_OUT_INDEXED_MAP, more.as_bytes()].concat()).unwrap();
    wav(&folder.join("voice.wav"), 8192);
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map.clone());
    app.doc_session.document.as_mut().unwrap().composer.add(3000.0, SampleIdentity::File("voice.wav".into()), 80, 0.0);
    save_through_summary(&mut app, scratch.path("backups"));
    let has = |app: &Application| app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.time().ms() == 3000.0);
    assert!(has(&reopen(&app, &map)), "nothing was renamed yet");
    let renamed = folder.join("b.osu");
    std::fs::rename(&map, &renamed).unwrap();
    let app = reopen(&app, &renamed);
    assert!(has(&app), "status={} warnings={:?}", app.shell.status, app.warnings());
}
