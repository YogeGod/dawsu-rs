use super::*;
use dawsu_hitsounding::drums::{read_dawsudrum, write_dawsudrum};

const KIT: &str = r#"{"Id":"da570001-0000-4000-8000-000000000001","Name":"Two snares","Rows":[
    {"Id":"da570002-0000-4000-8000-000000000001","Name":"Snare","LaneKey":"BeatmapFile|normal-hitnormal2.wav","SlotKey":"Skin|soft-hitclap2"},
    {"Id":"da570002-0000-4000-8000-000000000002","Name":"Rim","LaneKey":"BeatmapFile|rim.wav","SlotKey":"Skin|soft-hitclap3"},
    {"Id":"da570002-0000-4000-8000-000000000003","Name":"Ride Bow","LaneKey":"Skin|soft-hitwhistle2"}
]}"#;

fn assign(app: &mut Application) {
    let doc = app.doc_session.document.as_mut().unwrap();
    doc.drum_map_json = Some(write_dawsudrum(&read_dawsudrum(KIT).unwrap()).unwrap());
    doc.drum_view_enabled = Some(true);
    doc.pending.add("rim.wav", &wave(4096)).unwrap();
    doc.composer.apply("Load test kit", |hits| {
        hits.add_folder_samples(&["rim.wav".into()]);
        hits.bind_lane_slot(hitnormal(2), standard(SampleSet::Soft, Hitsound::Clap, 2));
        hits.bind_lane_slot(SampleIdentity::File("rim.wav".into()), standard(SampleSet::Soft, Hitsound::Clap, 3));
        hits.ensure_virtual_lane(&standard(SampleSet::Soft, Hitsound::Whistle, 2));
    });
}

#[test]
fn an_assigned_kit_sound_is_not_an_unused_lane() {
    let scratch = Scratch::new("unused-kit-lanes");
    let (mut app, _, _) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    assign(&mut app);
    let unused = crate::unused_sounds::find_unused_sounds(app.unused_sounds_request().unwrap()).unwrap();
    assert!(!unused.lanes.iter().any(|lane| lane.lane == hitnormal(2)));
    assert!(unused.lanes.iter().any(|lane| lane.lane == hitnormal(3)));
}

#[test]
fn a_missing_unused_kit_sample_cannot_replace_the_last_good_session() {
    let scratch = Scratch::new("missing-kit-sample");
    let (mut app, _, _) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    let before = stored(&app);
    assign(&mut app);
    let file = app.document().unwrap().pending.get("rim.wav").unwrap();
    std::fs::write(&file.path, wave(123)).unwrap();
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.error().is_some_and(|error| error.contains("rim.wav")), "{:?}", app.error());
    assert_eq!(stored(&app).drum_map_json, before.drum_map_json);
}

#[test]
fn a_named_kit_sample_with_a_standard_filename_keeps_its_physical_lane() {
    let scratch = Scratch::new("full-kit-explicit-file-reopen");
    let (mut app, map, _) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    let doc = app.doc_session.document.as_mut().unwrap();
    let mut preset = read_dawsudrum(KIT).unwrap();
    preset.rows.truncate(1);
    doc.drum_map_json = Some(write_dawsudrum(&preset).unwrap());
    doc.drum_view_enabled = Some(true);
    let physical = SampleIdentity::File("normal-hitnormal2.wav".into());
    let slot = standard(SampleSet::Soft, Hitsound::Clap, 2);
    doc.composer.apply("Use a named drum", |hits| {
        hits.ensure_virtual_lane(&physical);
        hits.set_lane_hidden(&hitnormal(2), true);
        hits.bind_lane_slot(physical.clone(), slot.clone());
    });
    save_through_summary(&mut app, scratch.path("backups"));
    let app = reopen(&app, &map);
    let hits = app.document().unwrap().composer.hitsounds();
    assert_eq!(hits.lane_slot(&physical), Some(&slot));
    assert!(hits.is_lane_hidden(&hitnormal(2)));
    assert_eq!(app.clip_for_lane(&physical).unwrap().samples, [0.5]);
}

#[test]
fn kit_assignments_without_notes_survive_two_saves_and_reopens() {
    let scratch = Scratch::new("unused-kit-assignments");
    let (mut app, map, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    assign(&mut app);
    let before = mapset(&folder);
    for pass in 1..=2 {
        save_through_summary(&mut app, scratch.path("backups"));
        let saved = stored(&app);
        assert_eq!(mapset(&folder), before, "Save {pass} must not publish files no object plays");
        let kept: BTreeSet<_> = saved.pending_samples.into_iter().flatten().map(|sample| sample.name).collect();
        assert_eq!(kept, BTreeSet::from(["normal-hitnormal2.wav".into(), "rim.wav".into()]), "Save {pass} should keep only the assigned sounds");
        assert_eq!(read_dawsudrum(saved.drum_map_json.as_deref().unwrap()), read_dawsudrum(KIT));
        drop(app);
        app = Application::headless_with_projects(scratch.path("data"));
        app.doc_session.project_root = Some(scratch.path("projects"));
        open(&mut app, map.clone());
        let hits = app.document().unwrap().composer.hitsounds();
        let rim = SampleIdentity::File("rim.wav".into());
        assert_eq!(hits.lane_slot(&hitnormal(2)), Some(&standard(SampleSet::Soft, Hitsound::Clap, 2)));
        assert_eq!(hits.lane_slot(&rim), Some(&standard(SampleSet::Soft, Hitsound::Clap, 3)));
        assert!(hits.lane(&standard(SampleSet::Soft, Hitsound::Whistle, 2)).is_some());
        assert_eq!(app.clip_for_lane(&hitnormal(2)).unwrap().samples, [0.5]);
        assert_eq!(app.clip_for_lane(&rim).unwrap().samples[0], 0.125);
    }
}

use crate::drum_view::DrumView;

const EMPTY: &str = "osu file format v14\n[General]\nMode:0\nAudioFilename: audio.wav\n[Metadata]\nArtist:Artist\nTitle:Song\nCreator:Mapper\nVersion:HS\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,80,1,0\n[HitObjects]\n";
const DRUMS: [(&str, &str, i16); 3] =
    [("Kick R", "drum-hitnormal2.wav", 4000), ("Snare", "soft-hitclap2.wav", 8000), ("Ride Bow", "soft-hitwhistle2.wav", 12000)];

fn finish(app: &mut Application, drums: &mut DrumView) {
    until(app, "the Drum Kit worker", |app| {
        app.poll_drum_kit(drums);
        !app.drum_kit_busy()
    });
    if let Some(result) = app.take_drum_kit_result() {
        result.unwrap();
    }
}

fn blank(scratch: &Scratch, folder: &str) -> PathBuf {
    let root = scratch.path(folder);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("audio.wav"), wave(300)).unwrap();
    std::fs::write(root.join("map.osu"), EMPTY).unwrap();
    root.join("map.osu")
}

fn load_kit_on_blank_map(scratch: &Scratch) -> (Application, DrumView, PathBuf) {
    use crate::drum_view::Kit;
    let from = blank(scratch, "source");
    let mut map = read_dawsudrum(KIT).unwrap();
    for (row, (name, file, level)) in map.rows.iter_mut().zip(DRUMS) {
        std::fs::write(from.with_file_name(file), wave(level)).unwrap();
        row.name = name.to_owned();
        row.lane = Some(format!("BeatmapFile|{file}"));
        row.slot = Some(format!("Skin|{}", file.trim_end_matches(".wav")));
    }
    let mut source = Application::headless_with_projects(scratch.path("source-data"));
    open(&mut source, from);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut source);
    drums.per_diff.insert(source.document().unwrap().path.clone(), Kit { preset: map.clone(), enabled: true, auto_detected: false });
    source.set_saved_drum_map(Some(write_dawsudrum(&map).unwrap()), Some(true));
    source.pick_silent_drums(&drums, &[map.rows[1].id.clone()], true).unwrap();
    let file = scratch.path("all.dawsukit");
    source.save_drum_kit(&drums, "My kit".into(), Some(file.clone())).unwrap();
    finish(&mut source, &mut drums);
    drop(source);
    let path = blank(scratch, "target");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    let original = stored(&app);
    app.open_drum_kit(&drums, file.clone()).unwrap();
    finish(&mut app, &mut drums);
    let preview = app.drum_kit_preview().unwrap();
    assert_eq!((preview.rows, preview.samples), (3, 3));
    assert!(preview.changes.is_empty(), "{:?}", preview.changes);
    app.confirm_drum_kit(&drums).unwrap();
    finish(&mut app, &mut drums);
    assert!(app.is_dirty());
    app.save_session().unwrap();
    assert_eq!(stored(&app).drum_map_json, original.drum_map_json, "keep the old rows until Save");
    assert_eq!(stored(&app).silent_rows, original.silent_rows);
    std::fs::rename(file, scratch.path("offline.dawsukit")).unwrap();
    (app, drums, path)
}

fn check_kit(app: &Application, drums: &DrumView) {
    let kit = drums.active_map(app).unwrap();
    assert_eq!(kit.rows.len(), 3);
    assert!(app.is_silent_by_drum());
    assert!(app.silent_drums(drums).drums[1].on);
    let hits = app.document().unwrap().composer.hitsounds();
    for (row, (name, file, level)) in kit.rows.iter().zip(DRUMS) {
        assert_eq!(row.name, name);
        let id = dawsu_hitsounding::rules::read_sample_file_name(file).unwrap();
        assert_eq!(row.slot.as_deref().and_then(dawsu_hitsounding::drums::DrumFamily::osu_lane_of_key), Some(id.clone()));
        let index = crate::drum_view_snapshot::resolve_row_lane_index(hits.lanes(), hits, row.lane.as_deref().unwrap()).unwrap();
        assert_eq!(hits.lanes()[index].plays_as(), SampleIdentity::File(file.into()));
        assert_eq!(app.clip_for_lane(&id).unwrap().samples, vec![f32::from(level) / 32768.0; 200]);
    }
}

#[test]
fn discarding_a_kit_and_returning_to_the_map_drops_the_cached_rows_too() {
    let scratch = Scratch::new("discard-full-kit");
    let (mut app, mut drums, path) = load_kit_on_blank_map(&scratch);
    let other = blank(&scratch, "other");
    app.request_open(other);
    assert!(app.has_pending_open());
    app.discard_and_open();
    wait(&mut app);
    drums.sync_on_document_open(&mut app);
    open(&mut app, path);
    drums.sync_on_document_open(&mut app);
    assert!(app.document().unwrap().pending.is_empty());
    assert!(!drums.active_map(&app).is_some_and(crate::drum_view::is_full_kit));
}

#[test]
fn portable_kit_on_a_blank_map_needs_no_source_after_save() {
    let scratch = Scratch::new("blank-full-kit");
    let (mut app, mut drums, path) = load_kit_on_blank_map(&scratch);
    check_kit(&app, &drums);
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(!app.is_dirty());
    assert_eq!(stored(&app).pending_samples.unwrap().len(), 3);
    app.undo_with_layout().unwrap();
    drums.sync_on_document_open(&mut app);
    app.save_session().unwrap();
    assert_eq!(stored(&app).pending_samples.unwrap().len(), 3);
    assert_eq!(read_dawsudrum(&stored(&app).drum_map_json.unwrap()).unwrap().name, "Two snares");
    app.redo_with_layout().unwrap();
    until(&mut app, "kit redo", |app| !app.is_busy());
    drums.sync_on_document_open(&mut app);
    check_kit(&app, &drums);
    drop(app);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    check_kit(&app, &drums);
}

#[test]
fn a_failed_kit_default_write_stays_dirty_until_retry() {
    let scratch = Scratch::new("full-kit-defaults-retry");
    let (mut app, mut drums, _) = load_kit_on_blank_map(&scratch);
    let path = app.document().unwrap().path.clone();
    drums.set_row_default(&mut app, &path, 1, Some((SampleSet::Soft, Hitsound::Clap))).unwrap();
    let id = drums.active_map(&app).unwrap().id.clone();
    assert!(app.shell.preferences.drum_row_defaults.contains_key(&id));
    app.shell.persist_preferences = true;
    let blocked = scratch.path("data/preferences.json");
    std::fs::create_dir_all(&blocked).unwrap();
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.error().is_some(), "the mapper must see the write failure");
    assert!(app.is_dirty());
    assert!(app.document().unwrap().has_unsaved_full_kit());
    std::fs::rename(&blocked, scratch.path("blocked")).unwrap();
    app.set_error(None);
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(!app.is_dirty());
    let prefs: serde_json::Value = serde_json::from_slice(&std::fs::read(blocked).unwrap()).unwrap();
    assert!(prefs["drum_row_defaults"][&id].is_object());
}

#[test]
fn a_soft_clap_collision_does_not_move_a_kick_or_ride_with_the_same_number() {
    let scratch = Scratch::new("one-full-kit-conflict");
    drop(load_kit_on_blank_map(&scratch));
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let mut drums = DrumView::for_editor();
    let path = blank(&scratch, "used");
    let original = format!("{EMPTY}256,192,1000,1,8,2:2:2:70:\n");
    std::fs::write(&path, &original).unwrap();
    let clap = path.with_file_name("soft-hitclap2.wav");
    std::fs::write(&clap, wave(1234)).unwrap();
    open(&mut app, path.clone());
    drums.sync_on_document_open(&mut app);
    app.open_drum_kit(&drums, scratch.path("offline.dawsukit")).unwrap();
    finish(&mut app, &mut drums);
    let changes = &app.drum_kit_preview().unwrap().changes;
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert!(changes[0].contains("soft-hitclap3.wav"));
    app.confirm_drum_kit(&drums).unwrap();
    finish(&mut app, &mut drums);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read_to_string(path).unwrap(), original);
    assert_eq!(std::fs::read(clap).unwrap(), wave(1234));
    let names: BTreeSet<_> = stored(&app).pending_samples.unwrap().into_iter().map(|sample| sample.name).collect();
    assert_eq!(names, BTreeSet::from(["drum-hitnormal2.wav".into(), "soft-hitclap3.wav".into(), "soft-hitwhistle2.wav".into()]));
    // Loading the same kit again should recognize the snare we just imported.
    app.open_drum_kit(&drums, scratch.path("offline.dawsukit")).unwrap();
    finish(&mut app, &mut drums);
    let changes = &app.drum_kit_preview().unwrap().changes;
    assert_eq!(changes.len(), 1);
    assert!(changes[0].contains("soft-hitclap3.wav"), "{changes:?}");
    app.confirm_drum_kit(&drums).unwrap();
    finish(&mut app, &mut drums);
    assert_eq!(app.document().unwrap().pending.files().count(), 3);
}

#[test]
fn drawing_one_drum_publishes_only_that_sample_and_keeps_the_rest_editable() {
    let scratch = Scratch::new("one-full-kit-hit");
    let (mut app, _, path) = load_kit_on_blank_map(&scratch);
    app.set_hs_mode(true);
    let lane = standard(SampleSet::Drum, Hitsound::Normal, 2);
    app.doc_session.document.as_mut().unwrap().composer.apply("Kick R", |hits| {
        let id = hits.add_moment(SongTime::from_ms(500.0), 75);
        hits.add_hit(id, lane.clone());
    });
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(path.with_file_name(DRUMS[0].1)).unwrap(), wave(DRUMS[0].2));
    for (_, name, _) in &DRUMS[1..] {
        assert!(!path.with_file_name(name).exists());
    }
    assert_eq!(stored(&app).pending_samples.unwrap().len(), 2);
    drop(app);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    check_kit(&app, &drums);
    let hits = app.document().unwrap().composer.hitsounds();
    assert_eq!(hits.moments().len(), 1);
    assert_eq!(hits.moments()[0].hit_volume(&lane), 75);
    assert!(hits.moments()[0].has_hit(&lane));
}

#[test]
fn save_project_as_keeps_a_just_loaded_kit_on_a_fresh_profile() {
    let scratch = Scratch::new("full-kit-project-as");
    let (mut app, _, path) = load_kit_on_blank_map(&scratch);
    let packed = scratch.path("Drums.dawsuhs");
    app.save_project_as(packed.clone());
    poll_until(&mut app, "the project", |app| !app.is_mapset_busy() && !app.is_song_loading());
    assert_eq!(app.error(), None);
    assert_eq!(app.project_file(), Some(packed.as_path()));
    assert_eq!(std::fs::read_to_string(path).unwrap(), EMPTY);
    drop(app);
    let mut app = Application::headless_with_projects(scratch.path("fresh"));
    app.request_open(packed);
    poll_until(&mut app, "open on another computer", |app| !app.is_mapset_busy() && !app.is_song_loading());
    assert_eq!(app.error(), None);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    check_kit(&app, &drums);
}

#[test]
fn saved_kit_survives_close_after_erasing_its_last_hit() {
    let scratch = Scratch::new("last-full-kit-hit");
    let (mut app, _, path) = load_kit_on_blank_map(&scratch);
    app.set_hs_mode(true);
    let lane = standard(SampleSet::Drum, Hitsound::Normal, 2);
    app.doc_session.document.as_mut().unwrap().composer.apply("Kick R", |hits| {
        let id = hits.add_moment(SongTime::from_ms(500.0), 75);
        hits.add_hit(id, lane.clone());
    });
    save_through_summary(&mut app, scratch.path("backups"));
    let file = path.with_file_name(DRUMS[0].1);
    assert_eq!(std::fs::read(&file).unwrap(), wave(DRUMS[0].2));
    app.doc_session.document.as_mut().unwrap().composer.apply("Erase Kick R", |hits| {
        hits.remove_hit(dawsu_hitsounding::MomentId(0), &lane);
    });
    save_through_summary(&mut app, scratch.path("backups"));
    app.close_document();
    assert_eq!(std::fs::read(file).unwrap(), wave(DRUMS[0].2));
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    check_kit(&app, &drums);
}

#[test]
fn cleanup_keeps_the_unused_kit_that_undo_can_restore() {
    use dawsu_hitsounding::drum_kit::{DrumKit, KitLane, encode};
    let scratch = Scratch::new("undo-unused-kit");
    let backups = scratch.path("backups");
    let (mut app, _, path) = load_kit_on_blank_map(&scratch);
    place_kick(&mut app);
    save_through_summary(&mut app, backups.clone());
    app.doc_session.document.as_mut().unwrap().composer.apply("Erase kick", |hits| {
        hits.remove_hit(dawsu_hitsounding::MomentId(0), &standard(SampleSet::Drum, Hitsound::Normal, 2));
    });
    save_through_summary(&mut app, backups.clone());
    app.close_document();
    drop(app);

    // Reopen so no earlier hit keeps the published kick alive.
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    check_kit(&app, &drums);
    let mut map = read_dawsudrum(KIT).unwrap();
    map.rows.truncate(1);
    map.rows[0].lane = Some("Skin|normal-hitclap".into());
    map.rows[0].slot = None;
    let lane = KitLane { identity: skin(SampleSet::Normal, Hitsound::Clap), slot: None, file: None };
    let kit = DrumKit {
        name: "Skin".into(),
        lanes: [(map.rows[0].id.clone(), lane)].into(),
        map,
        audio: Default::default(),
        defaults: Default::default(),
        silent_by_drum: false,
        silent_rows: Default::default(),
    };
    let replacement = scratch.path("skin.dawsukit");
    std::fs::write(&replacement, encode(&kit).unwrap()).unwrap();
    app.open_drum_kit(&drums, replacement).unwrap();
    finish(&mut app, &mut drums);
    app.confirm_drum_kit(&drums).unwrap();
    finish(&mut app, &mut drums);
    save_through_summary(&mut app, backups.clone());
    let file = path.with_file_name(DRUMS[0].1);
    assert!(file.exists(), "cleanup removed the published kick needed by Undo");
    app.undo_with_layout().unwrap();
    drums.sync_on_document_open(&mut app);
    save_through_summary(&mut app, backups);
    app.close_document();
    drop(app);
    assert_eq!(std::fs::read(file).unwrap(), wave(DRUMS[0].2));
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    check_kit(&app, &drums);
}

#[test]
fn saved_sibling_kit_reserves_unused_backings_but_not_logical_slots() {
    let scratch = Scratch::new("unused-sibling-kit");
    let (mut app, map, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    assign(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    let set = crate::pending::shared::Mapset {
        root: &folder,
        data_root: &app.shell.data_root,
        projects: app.doc_session.project_root.as_deref(),
        written: &[&folder.join("other.osu")],
    };
    let sibling = map.file_name().unwrap().to_str().unwrap();
    let needs = set.needs(&[sibling.into()], &[]);
    assert_eq!(needs.user_of("soft-hitwhistle2.ogg").unwrap(), Some(sibling));
    assert_eq!(needs.user_of("rim.wav").unwrap(), Some(sibling));
    assert_eq!(needs.user_of("soft-hitclap3.wav").unwrap(), None);
}

fn place_kick(app: &mut Application) {
    app.set_hs_mode(true);
    app.doc_session.document.as_mut().unwrap().composer.apply("Kick R", |hits| {
        let id = hits.add_moment(SongTime::from_ms(500.0), 75);
        hits.add_hit(id, standard(SampleSet::Drum, Hitsound::Normal, 2));
    });
}

#[test]
fn kit_publication_rechecks_a_skin_row_saved_during_undo() {
    let scratch = Scratch::new("kit-sibling-after-undo");
    let (mut app, _, path) = load_kit_on_blank_map(&scratch);
    app.undo_with_layout().unwrap();
    let sibling = path.with_file_name("other.osu");
    std::fs::write(&sibling, EMPTY.replace("Version:HS", "Version:Other")).unwrap();
    let mut other = Application::headless_with_projects(scratch.path("data"));
    open(&mut other, sibling);
    let mut map = read_dawsudrum(KIT).unwrap();
    map.rows.truncate(1);
    map.rows[0].lane = Some("Skin|drum-hitnormal2".into());
    map.rows[0].slot = None;
    other.set_saved_drum_map(Some(write_dawsudrum(&map).unwrap()), Some(true));
    save_through_summary(&mut other, scratch.path("other-backups"));
    assert!(stored(&other).saved_kit_lanes().contains(&standard(SampleSet::Drum, Hitsound::Normal, 2)));
    drop(other);
    app.redo_with_layout().unwrap();
    until(&mut app, "kit redo", |app| !app.is_busy());
    assert!(app.document().unwrap().pending.get(DRUMS[0].1).is_some());
    place_kick(&mut app);
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert!(app.error().is_some_and(|e| e.contains("other.osu")), "{:?}", app.error());
    assert!(!path.with_file_name(DRUMS[0].1).exists());
    assert_eq!(std::fs::read_to_string(path).unwrap(), EMPTY);
}

#[test]
fn kit_preview_reserves_lazer_clap_on_a_named_circle() {
    let scratch = Scratch::new("kit-lazer-clap");
    drop(load_kit_on_blank_map(&scratch));
    let path = blank(&scratch, "used");
    std::fs::write(&path, format!("{EMPTY}100,100,3000,1,8,2:2:2:70:rim.wav\n")).unwrap();
    std::fs::write(path.with_file_name("rim.wav"), wave(42)).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    app.open_drum_kit(&drums, scratch.path("offline.dawsukit")).unwrap();
    finish(&mut app, &mut drums);
    let changes = &app.drum_kit_preview().unwrap().changes;
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert!(changes[0].contains("soft-hitclap3.wav"), "{changes:?}");
}

fn publish_beside_clap(exporting: bool, mode: u8) {
    use super::silent_normal::{export, to};
    let scratch = Scratch::new("kit-publish-beside-clap");
    drop(load_kit_on_blank_map(&scratch));
    let path = blank(&scratch, "used");
    let sibling = path.with_file_name("other.osu");
    let other = EMPTY.replace("Mode:0", &format!("Mode:{mode}")).replace("Version:HS", "Version:Other");
    let original = format!("{other}256,192,1000,1,8,2:2:2:70:\n");
    std::fs::write(&sibling, &original).unwrap();
    let target = path.with_file_name("target.osu");
    if exporting {
        std::fs::write(&target, format!("{}256,192,500,1,0,0:0:0:70:\n", EMPTY.replace("Version:HS", "Version:Target"))).unwrap();
    }
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    app.open_drum_kit(&drums, scratch.path("offline.dawsukit")).unwrap();
    finish(&mut app, &mut drums);
    app.confirm_drum_kit(&drums).unwrap();
    finish(&mut app, &mut drums);
    place_kick(&mut app);
    if exporting {
        export(&mut app, &scratch, to(&[&target])).unwrap();
    } else {
        save_through_summary(&mut app, scratch.path("backups"));
    }
    assert_eq!(std::fs::read(path.with_file_name(DRUMS[0].1)).unwrap(), wave(DRUMS[0].2));
    assert_eq!(std::fs::read_to_string(sibling).unwrap(), original);
    assert!(!path.with_file_name(DRUMS[1].1).exists());
}

#[test]
fn kit_save_allows_a_sibling_clap_at_the_kicks_number() {
    publish_beside_clap(false, 0);
}

#[test]
fn kit_export_allows_a_sibling_catch_clap_at_the_kicks_number() {
    publish_beside_clap(true, 2);
}

#[test]
fn kit_number_checks_keep_whole_banks_and_reject_unreadable_siblings() {
    let scratch = Scratch::new("kit-reserved-bank");
    let path = blank(&scratch, "used");
    let sibling = path.with_file_name("other.osu");
    let clap = format!("{EMPTY}256,192,1000,1,8,2:2:2:70:\n");
    let named = format!("{EMPTY}100,100,3000,1,8,2:2:2:70:rim.wav\n");
    std::fs::write(path.with_file_name("rim.wav"), wave(42)).unwrap();
    let root = path.parent().unwrap();
    let ledger = crate::pending::Pending::for_mapset(&scratch.path("data"), root).ledger();
    for (contents, name) in [
        (EMPTY.replace("4,1,0,80", "4,1,2,80"), DRUMS[0].1),
        (clap.replace("Mode:0", "Mode:1"), DRUMS[0].1),
        (clap.replace("Mode:0", "Mode:3"), DRUMS[0].1),
        (format!("{EMPTY}broken\n"), DRUMS[0].1),
        (named, DRUMS[1].1),
    ] {
        std::fs::write(&sibling, &contents).unwrap();
        let error = crate::pending::check_indexes_free(root, &path, &[name.into()]).unwrap_err();
        assert!(error.contains("other.osu"), "{error} for {contents}");
        let staged = [crate::mixes::StagedMix::pending_with_overwrite(root, name, wave(42), false)];
        let error = crate::pending::shared::check_replacements(root, ledger.as_ref(), &[&path], None, &staged, &BTreeSet::new()).unwrap_err();
        assert!(error.contains("other.osu"), "{error} for {contents}");
    }
}

fn save_unused_skin(scratch: &Scratch, path: &std::path::Path, key: &str) {
    std::fs::write(path, format!("{}256,192,1000,1,0,0:0:0:70:\n", EMPTY.replace("Version:HS", "Version:Other"))).unwrap();
    let mut other = Application::headless_with_projects(scratch.path("data"));
    open(&mut other, path);
    let mut map = read_dawsudrum(KIT).unwrap();
    map.rows.truncate(1);
    map.rows[0].lane = Some(format!("Skin|{key}"));
    map.rows[0].slot = None;
    other.set_saved_drum_map(Some(write_dawsudrum(&map).unwrap()), Some(true));
    save_through_summary(&mut other, scratch.path("other-backups"));
}

fn assert_reopens_on_skin(scratch: &Scratch, path: PathBuf, lane: SampleIdentity) {
    let mut other = Application::headless_with_projects(scratch.path("data"));
    open(&mut other, path);
    let hits = other.document().unwrap().composer.hitsounds();
    assert_eq!(hits.lane(&lane).unwrap().source, dawsu_hitsounding::LaneSource::Skin);
}

#[test]
fn kit_backing_survives_export_to_two_selected_targets() {
    use super::silent_normal::{export, to};
    let scratch = Scratch::new("kit-export-selected");
    drop(load_kit_on_blank_map(&scratch));
    let path = blank(&scratch, "used");
    let other = path.with_file_name("other.osu");
    std::fs::write(&other, EMPTY.replace("Version:HS", "Version:Other")).unwrap();
    let target = path.with_file_name("target.osu");
    std::fs::write(&target, format!("{}256,192,500,1,0,0:0:0:70:\n", EMPTY.replace("Version:HS", "Version:Target"))).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    app.open_drum_kit(&drums, scratch.path("offline.dawsukit")).unwrap();
    finish(&mut app, &mut drums);
    app.confirm_drum_kit(&drums).unwrap();
    finish(&mut app, &mut drums);
    app.undo_with_layout().unwrap();
    save_unused_skin(&scratch, &other, "drum-hitnormal2");
    app.redo_with_layout().unwrap();
    until(&mut app, "kit redo", |app| !app.is_busy());
    place_kick(&mut app);
    app.doc_session.document.as_mut().unwrap().composer.apply("Other hit", |hits| {
        let id = hits.add_moment(SongTime::from_ms(1000.0), 75);
        hits.add_hit(id, standard(SampleSet::Soft, Hitsound::Clap, 2));
    });
    let result = export(&mut app, &scratch, to(&[&other, &target]));
    assert_reopens_on_skin(&scratch, other, standard(SampleSet::Drum, Hitsound::Normal, 2));
    let error = result.unwrap_err();
    assert!(error.contains("other.osu"), "{error}");
    assert!(!path.with_file_name(DRUMS[0].1).exists());
}

#[test]
fn kit_backing_survives_bare_named_sample_on_save() {
    let scratch = Scratch::new("kit-bare-clap");
    let path = blank(&scratch, "used");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    app.set_hs_mode(true);
    let doc = app.doc_session.document.as_mut().unwrap();
    doc.pending.add("hitclap.wav", &wave(4096)).unwrap();
    doc.composer.apply("Named clap", |hits| {
        hits.add_folder_samples(&["hitclap.wav".into()]);
        let id = hits.add_moment(SongTime::from_ms(500.0), 75);
        hits.add_hit(id, SampleIdentity::File("hitclap.wav".into()));
    });
    let other = path.with_file_name("other.osu");
    save_unused_skin(&scratch, &other, "soft-hitclap2");
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert_reopens_on_skin(&scratch, other, standard(SampleSet::Soft, Hitsound::Clap, 2));
    assert!(app.error().is_some_and(|e| e.contains("other.osu")), "{:?}", app.error());
    assert!(!path.with_file_name("hitclap.wav").exists());
}

#[test]
fn kit_preview_renames_a_bare_clap_only_when_the_saved_lane_can_play_it() {
    use dawsu_hitsounding::drum_kit::{DrumKit, KitLane, encode};
    let scratch = Scratch::new("kit-preview-bare");
    let mut map = read_dawsudrum(KIT).unwrap();
    map.rows.truncate(1);
    map.rows[0].lane = Some("BeatmapFile|hitclap.wav".into());
    map.rows[0].slot = None;
    let lane = KitLane { identity: SampleIdentity::File("hitclap.wav".into()), slot: None, file: Some("hitclap.wav".into()) };
    let kit = DrumKit {
        name: "Bare clap".into(),
        lanes: [(map.rows[0].id.clone(), lane)].into(),
        map,
        audio: [("hitclap.wav".into(), wave(4096))].into(),
        defaults: Default::default(),
        silent_by_drum: false,
        silent_rows: Default::default(),
    };
    let file = scratch.path("bare.dawsukit");
    std::fs::write(&file, encode(&kit).unwrap()).unwrap();
    for (folder, key, numbered, rename) in
        [("missing", "soft-hitclap2", false, true), ("present", "soft-hitclap2", true, false), ("skin", "soft-hitclap", false, false)]
    {
        let path = blank(&scratch, folder);
        if numbered {
            std::fs::write(path.with_file_name("Soft-HitClap2.wav"), wave(1000)).unwrap();
        }
        let other = path.with_file_name("other.osu");
        save_unused_skin(&scratch, &other, key);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        app.open_drum_kit(&drums, file.clone()).unwrap();
        finish(&mut app, &mut drums);
        let changes = &app.drum_kit_preview().unwrap().changes;
        assert_eq!(changes.iter().any(|change| change.contains("hitclap-2.wav")), rename, "{folder}: {changes:?}");
        app.confirm_drum_kit(&drums).unwrap();
        finish(&mut app, &mut drums);
        let name = if rename { "hitclap-2.wav" } else { "hitclap.wav" };
        app.set_hs_mode(true);
        app.doc_session.document.as_mut().unwrap().composer.apply("Named clap", |hits| {
            let id = hits.add_moment(SongTime::from_ms(500.0), 75);
            hits.add_hit(id, SampleIdentity::File(name.into()));
        });
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(std::fs::read(path.with_file_name(name)).unwrap(), wave(4096));
        let mut reopened = Application::headless_with_projects(scratch.path("data"));
        open(&mut reopened, other);
        let lane = standard(SampleSet::Soft, Hitsound::Clap, if folder == "skin" { 0 } else { 2 });
        let source = &reopened.document().unwrap().composer.hitsounds().lane(&lane).unwrap().source;
        if numbered {
            assert_eq!(source, &dawsu_hitsounding::LaneSource::File("Soft-HitClap2.wav".into()));
        } else {
            assert_eq!(source, &dawsu_hitsounding::LaneSource::Skin);
        }
    }
}

#[test]
fn cleanup_resolves_the_file_behind_a_numbered_skin_in_undo_history() {
    use dawsu_hitsounding::drum_kit::{DrumKit, KitLane, encode};
    let scratch = Scratch::new("undo-numbered-kit");
    let backups = scratch.path("backups");
    let (mut app, drums, path) = load_kit_on_blank_map(&scratch);
    // A row assigned before its numbered file arrived keeps the original skin key.
    let mut preset = drums.active_map(&app).unwrap().clone();
    preset.rows[0].lane = Some("Skin|drum-hitnormal2".into());
    app.set_saved_drum_map(Some(write_dawsudrum(&preset).unwrap()), Some(true));
    place_kick(&mut app);
    save_through_summary(&mut app, backups.clone());
    app.doc_session.document.as_mut().unwrap().composer.apply("Erase kick", |hits| {
        hits.remove_hit(dawsu_hitsounding::MomentId(0), &standard(SampleSet::Drum, Hitsound::Normal, 2));
    });
    save_through_summary(&mut app, backups.clone());
    app.close_document();
    drop(app);

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    check_kit(&app, &drums);
    assert_eq!(drums.active_map(&app).unwrap().rows[0].lane, preset.rows[0].lane);
    preset.rows.truncate(1);
    preset.rows[0].lane = Some("Skin|normal-hitclap".into());
    preset.rows[0].slot = None;
    let lane = KitLane { identity: skin(SampleSet::Normal, Hitsound::Clap), slot: None, file: None };
    let kit = DrumKit {
        name: "Skin".into(),
        lanes: [(preset.rows[0].id.clone(), lane)].into(),
        map: preset,
        audio: Default::default(),
        defaults: Default::default(),
        silent_by_drum: false,
        silent_rows: Default::default(),
    };
    let replacement = scratch.path("other.dawsukit");
    std::fs::write(&replacement, encode(&kit).unwrap()).unwrap();
    app.open_drum_kit(&drums, replacement).unwrap();
    finish(&mut app, &mut drums);
    app.confirm_drum_kit(&drums).unwrap();
    finish(&mut app, &mut drums);
    save_through_summary(&mut app, backups.clone());
    let file = path.with_file_name(DRUMS[0].1);
    assert!(file.exists(), "cleanup discarded the numbered file behind the old kit");
    app.undo_with_layout().unwrap();
    drums.sync_on_document_open(&mut app);
    save_through_summary(&mut app, backups);
    app.close_document();
    drop(app);
    assert_eq!(std::fs::read(file).unwrap(), wave(DRUMS[0].2));
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    check_kit(&app, &drums);
}

#[test]
fn unused_alternate_extension_survives_undo_save_and_reopen() {
    check_alternate_extension(false);
}

#[test]
fn published_alternate_extension_survives_erasing_its_last_hit() {
    check_alternate_extension(true);
}

fn check_alternate_extension(publish: bool) {
    use dawsu_hitsounding::drum_kit::{DrumKit, KitLane, encode};
    let scratch = Scratch::new("alternate-extension-kit");
    let path = blank(&scratch, "target");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    let rim = SampleIdentity::File("rim.wav".into());
    let mut map = read_dawsudrum(KIT).unwrap();
    map.rows.truncate(1);
    map.rows[0].slot = None;
    // The source row asked for rim.ogg, but the file resolved at capture time was rim.wav.
    for (key, identity, file) in
        [("BeatmapFile|rim.ogg", rim.clone(), Some("rim.wav".to_owned())), ("Skin|normal-hitclap", skin(SampleSet::Normal, Hitsound::Clap), None)]
    {
        map.rows[0].lane = Some(key.into());
        let audio = file.clone().into_iter().map(|name| (name, wave(4096))).collect();
        let kit = DrumKit {
            name: "Rim".into(),
            lanes: [(map.rows[0].id.clone(), KitLane { identity, slot: None, file })].into(),
            map: map.clone(),
            audio,
            defaults: Default::default(),
            silent_by_drum: false,
            silent_rows: Default::default(),
        };
        let source = scratch.path("rim.dawsukit");
        std::fs::write(&source, encode(&kit).unwrap()).unwrap();
        app.open_drum_kit(&drums, source).unwrap();
        finish(&mut app, &mut drums);
        app.confirm_drum_kit(&drums).unwrap();
        finish(&mut app, &mut drums);
    }
    app.undo_with_layout().unwrap();
    drums.sync_on_document_open(&mut app);
    assert_eq!(app.clip_for_lane(&rim).unwrap().samples[0], 0.125);
    let file = path.with_file_name("rim.wav");
    if publish {
        app.set_hs_mode(true);
        app.doc_session.document.as_mut().unwrap().composer.apply("Rim", |hits| {
            let id = hits.add_moment(SongTime::from_ms(500.0), 75);
            hits.add_hit(id, rim.clone());
        });
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(std::fs::read(&file).unwrap(), wave(4096));
        app.doc_session.document.as_mut().unwrap().composer.apply("Erase rim", |hits| {
            hits.remove_hit(dawsu_hitsounding::MomentId(0), &rim);
        });
    }
    save_through_summary(&mut app, scratch.path("backups"));
    if !publish {
        let saved = stored(&app).pending_samples.unwrap_or_default();
        assert!(saved.iter().any(|s| s.name == "rim.wav" && s.sha256 == dawsu_foundation::digest::sha256_hex(&wave(4096))));
        assert!(!file.exists());
    }
    app.close_document();
    drop(app);
    if publish {
        assert_eq!(std::fs::read(file).unwrap(), wave(4096));
    }
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    assert_eq!(drums.active_map(&app).unwrap().rows[0].lane.as_deref(), Some("BeatmapFile|rim.wav"));
    assert_eq!(app.clip_for_lane(&rim).unwrap().samples[0], 0.125);
}
