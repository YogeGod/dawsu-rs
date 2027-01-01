use super::*;
use crate::tests::{open_text, wave};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{
    drum_kit::{DrumKit, KitLane},
    drums::{BUILTIN_DRUM_MAPS, read_dawsudrum},
    rules::read_sample_file_name,
};
use dawsu_test_support::Scratch;

const FILE: &str = "soft-hitclap8.wav";
const MAP: &str =
    "osu file format v14\n[General]\nMode:0\n[Metadata]\nTitle:Kit\nVersion:Hard\n[TimingPoints]\n0,500,4,2,0,80,1,0\n[HitObjects]\n186,85,1000,1,8,2:2:2:0:\n";

fn plan() -> KitPlan {
    let mut map = read_dawsudrum(BUILTIN_DRUM_MAPS[0].1).unwrap();
    map.rows.truncate(3);
    for row in &mut map.rows {
        row.lane = None;
        row.slot = None;
    }
    let lane = KitLane { identity: read_sample_file_name(FILE).unwrap(), slot: read_sample_file_name("soft-hitclap4.wav"), file: Some(FILE.into()) };
    let mut lanes = BTreeMap::new();
    for row in &mut map.rows[..2] {
        row.lane = Some(format!("BeatmapFile|{FILE}"));
        row.muted = true;
        lanes.insert(row.id.clone(), lane.clone());
    }
    let id = map.rows[0].id.clone();
    let kit = DrumKit {
        name: "Portable".into(),
        map,
        lanes,
        audio: BTreeMap::from([(FILE.into(), wave(1900))]),
        defaults: BTreeMap::from([(id.clone(), "soft-hitclap2".into())]),
        silent_by_drum: false,
        silent_rows: [id].into(),
    };
    KitPlan { kit, changes: vec![], reuse: Default::default() }
}

fn apply(app: &mut Application, drums: &mut DrumView, plan: KitPlan) -> Result<(), String> {
    let mut pending = app.document().unwrap().pending.clone();
    let mut clips = BTreeMap::new();
    for (name, bytes) in &plan.kit.audio {
        if !plan.reuse.contains(name) {
            pending.add(name, bytes).unwrap();
        }
        clips.insert(name.clone(), dawsu_audio::decode_bytes(bytes.clone(), Some("wav")).unwrap());
    }
    let reused = plan.reuse.iter().map(|name| (name.clone(), dawsu_foundation::digest::sha256_hex(&plan.kit.audio[name]))).collect();
    drums.apply_full_kit(app, plan, pending, clips, reused)
}

#[test]
fn one_step_keeps_aliases_backing_logical_slot_and_private_choices() {
    let scratch = Scratch::new("full-kit-history");
    let (mut app, path) = open_text(&scratch, "song.osu", MAP);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    let old = app.saved_drum_map().0.map(str::to_owned);
    let plan = plan();
    let source = plan.kit.map.clone();
    let lane = plan.kit.lanes.values().next().unwrap().clone();
    let original = app.document().unwrap().composer.history.position();
    apply(&mut app, &mut drums, plan).unwrap();
    assert!(app.is_dirty());
    assert_eq!(app.document().unwrap().composer.history.position(), original + 1);
    let check = |app: &Application, drums: &DrumView| {
        let doc = app.document().unwrap();
        let kit = drums.active_map(app).unwrap();
        assert_ne!(kit.id, source.id);
        assert_eq!(kit.rows, source.rows);
        assert!(app.drum_sound_table().row_choice(kit, &kit.rows[0]).is_some());
        assert!(app.drum_sound_table().row_choice(kit, &kit.rows[1]).is_none());
        assert!(app.drum_sound_table().row_choice(&source, &source.rows[0]).is_none());
        assert!(!app.is_silent_by_drum());
        assert!(app.silent_drums(drums).drums[0].on);
        assert!(app.is_muted(&lane.identity));
        assert_eq!(doc.composer.hitsounds().lane_slot(&lane.identity), lane.slot.as_ref());
        assert_eq!(doc.composer.hitsounds().lane(&lane.identity).unwrap().plays_as(), SampleIdentity::File(FILE.into()));
        assert!(app.lane_clip(&lane.identity).unwrap().samples == dawsu_audio::decode_bytes(wave(1900), Some("wav")).unwrap().samples);
        assert!(doc.pending.get(FILE).is_some());
        assert!(!path.with_file_name(FILE).exists());
    };
    check(&app, &drums);
    assert!(app.document().unwrap().has_unsaved_full_kit());
    app.undo_with_layout().unwrap();
    drums.sync_on_document_open(&mut app);
    assert_eq!(app.saved_drum_map().0, old.as_deref());
    assert!(!app.is_muted(&lane.identity));
    assert!(app.document().unwrap().pending.get(FILE).is_none());
    assert!(!app.document().unwrap().has_unsaved_full_kit());
    app.redo_with_layout().unwrap();
    crate::tests::until(&mut app, "kit redo", |app| !app.is_busy());
    drums.sync_on_document_open(&mut app);
    check(&app, &drums);
    // Simulate the session record after Save has retained an unused sample.
    let saved = app.document().unwrap().pending.get(FILE).unwrap().clone();
    app.doc_session.project.as_mut().unwrap().settings.pending_samples =
        Some(vec![crate::pending::PendingSample { name: saved.name.clone(), sha256: saved.sha256.clone() }]);
    app.doc_session.document.as_mut().unwrap().mark_full_kit_written();
    app.undo_with_layout().unwrap();
    drums.sync_on_document_open(&mut app);
    assert!(app.document().unwrap().has_unsaved_full_kit());
    assert_eq!(app.document().unwrap().pending.get(FILE).unwrap().kept_bytes().unwrap(), wave(1900));
    app.redo_with_layout().unwrap();
    crate::tests::until(&mut app, "kit redo", |app| !app.is_busy());
    drums.sync_on_document_open(&mut app);
    assert!(!app.document().unwrap().has_unsaved_full_kit());
    check(&app, &drums);
}

#[test]
fn changing_an_existing_claps_silent_choice_fails_before_publication() {
    let scratch = Scratch::new("full-kit-silent");
    std::fs::write(scratch.path("soft-hitclap2.wav"), wave(700)).unwrap();
    let (mut app, _) = open_text(&scratch, "song.osu", MAP);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    app.shell.preferences.silent_hitnormals = true;
    app.doc_session.document.as_mut().unwrap().composer.history.update_external(|hits| {
        let id = hits.add_moment(dawsu_foundation::SongTime::from_ms(900.0), 80);
        hits.add_hit(id, read_sample_file_name("soft-hitclap2.wav").unwrap());
    });
    let mut plan = plan();
    plan.kit.silent_by_drum = true;
    let version = app.document().unwrap().composer.history.version();
    assert!(apply(&mut app, &mut drums, plan).unwrap_err().contains("silent"));
    let doc = app.document().unwrap();
    assert_eq!(doc.composer.history.version(), version);
    assert!(doc.pending.get(FILE).is_none());
    assert!(app.shell.preferences.drum_row_defaults.is_empty());
}

#[test]
fn separate_backings_on_one_slot_keep_their_own_sound() {
    let scratch = Scratch::new("full-kit-same-slot");
    let (mut app, _) = open_text(&scratch, "song.osu", MAP);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    let mut plan = plan();
    let file = "soft-hitclap9.wav";
    let row = &mut plan.kit.map.rows[1];
    row.lane = Some(format!("BeatmapFile|{file}"));
    let lane = plan.kit.lanes.get_mut(&row.id).unwrap();
    lane.identity = read_sample_file_name(file).unwrap();
    lane.file = Some(file.into());
    plan.kit.audio.insert(file.into(), wave(800));
    let expected = plan.kit.lanes.clone();
    apply(&mut app, &mut drums, plan).unwrap();
    let model = app.document().unwrap().composer.hitsounds();
    let visible = crate::drum_view::visible_lanes(&app);
    let silent = app.silent_drums(&drums);
    assert!(silent.drums[0].on);
    assert!(!silent.drums[1].on);
    for row in &drums.active_map(&app).unwrap().rows[..2] {
        let binding = &expected[&row.id];
        let index = crate::drum_view_snapshot::resolve_row_lane_index(&visible, model, row.lane.as_deref().unwrap()).unwrap();
        assert_eq!(visible[index].identity, binding.identity);
        assert_eq!(model.lane_slot(&binding.identity), binding.slot.as_ref());
    }
}

#[test]
fn reused_file_does_not_mute_a_destination_hit() {
    let scratch = Scratch::new("full-kit-mute");
    std::fs::write(scratch.path(FILE), wave(1900)).unwrap();
    let (mut app, _) = open_text(&scratch, "song.osu", &MAP.replace("2:2:2:", "2:2:8:"));
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    let mut plan = plan();
    plan.reuse.insert(FILE.into());
    for lane in plan.kit.lanes.values_mut() {
        lane.slot = None;
    }
    let lane = read_sample_file_name(FILE).unwrap();
    let before = app.document().unwrap().composer.history.version();
    assert!(apply(&mut app, &mut drums, plan).unwrap_err().contains("mute"));
    assert_eq!(before, app.document().unwrap().composer.history.version());
    assert!(!app.is_muted(&lane));
}

#[test]
fn explicit_filename_that_looks_standard_keeps_its_file_identity() {
    let scratch = Scratch::new("full-kit-explicit-file");
    let (mut app, _) = open_text(&scratch, "song.osu", MAP);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    let mut plan = plan();
    let file = SampleIdentity::File(FILE.into());
    for binding in plan.kit.lanes.values_mut() {
        binding.identity = file.clone();
    }
    apply(&mut app, &mut drums, plan).unwrap();
    let model = app.document().unwrap().composer.hitsounds();
    let visible = crate::drum_view::visible_lanes(&app);
    let row = &drums.active_map(&app).unwrap().rows[0];
    let index = crate::drum_view_snapshot::resolve_row_lane_index(&visible, model, row.lane.as_deref().unwrap()).unwrap();
    assert_eq!(visible[index].identity, file);
    assert!(app.is_muted(&file));
    assert_eq!(model.lane_slot(&file), read_sample_file_name("soft-hitclap4.wav").as_ref());
}

#[test]
fn redo_refuses_a_new_owner_without_changing_the_previous_kit() {
    let scratch = Scratch::new("full-kit-redo-conflict");
    let (mut app, path) = open_text(&scratch, "song.osu", MAP);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    apply(&mut app, &mut drums, plan()).unwrap();
    app.undo_with_layout().unwrap();
    drums.sync_on_document_open(&mut app);
    let version = app.document().unwrap().composer.history.version();
    let another = wave(2800);
    std::fs::write(path.with_file_name(FILE), &another).unwrap();
    app.redo_with_layout().unwrap();
    crate::tests::until(&mut app, "kit redo", |app| !app.is_busy());
    assert!(app.error().is_some());
    let doc = app.document().unwrap();
    assert_eq!(doc.composer.history.version(), version);
    assert!(doc.pending.get(FILE).is_none());
    assert!(!doc.has_unsaved_full_kit());
    assert!(app.shell.preferences.drum_row_defaults.is_empty());
    assert_eq!(std::fs::read(path.with_file_name(FILE)).unwrap(), another);
}

#[test]
fn redo_refuses_a_kit_sound_that_changed_since_undo() {
    for pending in [false, true] {
        let scratch = Scratch::new("full-kit-reuse");
        let (mut app, path) = open_text(&scratch, "song.osu", MAP);
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        let disk = path.with_file_name(FILE);
        let changed = if pending { app.doc_session.document.as_mut().unwrap().pending.add(FILE, &wave(1900)).unwrap().path } else { disk.clone() };
        std::fs::write(&disk, wave(1900)).unwrap();
        let mut kit = plan();
        kit.reuse.insert(FILE.into());
        apply(&mut app, &mut drums, kit).unwrap();
        app.undo_with_layout().unwrap();
        drums.sync_on_document_open(&mut app);
        let doc = app.document().unwrap();
        let version = doc.composer.history.version();
        let revision = doc.pending.revision();
        assert_eq!(doc.pending.get(FILE).is_some(), pending);
        std::fs::write(&changed, wave(2400)).unwrap();
        app.redo_with_layout().unwrap();
        crate::tests::until(&mut app, "kit redo", |app| !app.is_busy());
        assert!(app.error().is_some(), "accepted changed audio, unsaved: {pending}");
        let doc = app.document().unwrap();
        assert_eq!(doc.composer.history.version(), version);
        assert_eq!(doc.pending.revision(), revision);
        assert!(!doc.has_unsaved_full_kit());
        assert!(app.shell.preferences.drum_row_defaults.is_empty());
        assert_eq!(std::fs::read(&changed).unwrap(), wave(2400));
    }
}

#[test]
fn kit_redo_waits_for_worker_and_rejects_stale_history() {
    let scratch = Scratch::new("full-kit-redo-stale");
    let (mut app, _) = open_text(&scratch, "song.osu", MAP);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    apply(&mut app, &mut drums, plan()).unwrap();
    app.undo_with_layout().unwrap();
    let position = app.document().unwrap().composer.history.position();
    app.redo_with_layout().unwrap();
    assert!(app.is_busy());
    assert_eq!(app.document().unwrap().composer.history.position(), position);
    app.doc_session.document.as_mut().unwrap().composer.history.update_external(|hits| {
        hits.add_moment(dawsu_foundation::SongTime::from_ms(900.0), 80);
    });
    crate::tests::until(&mut app, "kit redo", |app| !app.is_busy());
    assert!(app.error().is_some());
    let doc = app.document().unwrap();
    assert_eq!(doc.composer.history.position(), position);
    assert!(doc.pending.get(FILE).is_none());
    assert!(!doc.pending.claimed_names().contains(FILE));
}

#[test]
fn history_jump_checks_kept_audio_and_resumes_after_kit_redo() {
    let scratch = Scratch::new("full-kit-redo-jump");
    let (mut app, _) = open_text(&scratch, "song.osu", MAP);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    let start = app.document().unwrap().composer.history.position();
    apply(&mut app, &mut drums, plan()).unwrap();
    let doc = app.doc_session.document.as_mut().unwrap();
    let kept = doc.pending.get(FILE).unwrap().path.clone();
    doc.composer
        .history
        .apply("After kit", true, |hits| {
            hits.add_moment(dawsu_foundation::SongTime::from_ms(900.0), 80);
            Ok::<(), String>(())
        })
        .unwrap();
    let target = doc.composer.history.position();
    app.go_to_history(start);
    std::fs::write(&kept, wave(3200)).unwrap();
    app.go_to_history(target);
    crate::tests::until(&mut app, "kit redo", |app| !app.is_busy());
    assert!(app.error().is_some());
    assert_eq!(app.document().unwrap().composer.history.position(), start);
    assert!(!app.document().unwrap().pending.claimed_names().contains(FILE));
    std::fs::write(&kept, wave(1900)).unwrap();
    app.set_error(None);
    app.go_to_history(target);
    assert!(app.is_busy());
    crate::tests::until(&mut app, "kit redo", |app| !app.is_busy());
    assert_eq!(app.error(), None);
    let doc = app.document().unwrap();
    assert_eq!(doc.composer.history.position(), target);
    assert_eq!(doc.pending.get(FILE).unwrap().kept_bytes().unwrap(), wave(1900));
}

#[test]
fn redo_checks_standard_lookup_priority_after_undo() {
    let scratch = Scratch::new("kit-redo-priority");
    let (mut app, path) = open_text(&scratch, "song.osu", MAP);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    let mut kit = plan();
    let ogg = "soft-hitclap8.ogg";
    // The test helper decodes WAV bytes directly. Only the lookup depends on the extension.
    let bytes = kit.kit.audio.remove(FILE).unwrap();
    std::fs::write(path.with_file_name(ogg), &bytes).unwrap();
    kit.kit.audio.insert(ogg.into(), bytes);
    kit.reuse.insert(ogg.into());
    for row in &mut kit.kit.map.rows[..2] {
        row.lane = Some(format!("BeatmapFile|{ogg}"));
        kit.kit.lanes.get_mut(&row.id).unwrap().file = Some(ogg.into());
    }
    apply(&mut app, &mut drums, kit).unwrap();
    app.undo_with_layout().unwrap();
    let position = app.document().unwrap().composer.history.position();
    std::fs::write(path.with_file_name(FILE), wave(2800)).unwrap();
    app.redo_with_layout().unwrap();
    crate::tests::until(&mut app, "kit redo", |app| !app.is_busy());
    assert!(app.error().is_some(), "accepted shadowed OGG");
    assert_eq!(app.document().unwrap().composer.history.position(), position);
}
