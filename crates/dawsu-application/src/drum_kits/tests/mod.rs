use super::*;
use crate::{drum_view::DrumMapAction, tests::open};
use dawsu_test_support::{Scratch, wav16};
use std::fs;

const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Drums\nVersion:Hard\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

fn setup(s: &Scratch, folder: &str, level: Option<i16>) -> (Application, DrumView) {
    let dir = s.path(folder);
    fs::create_dir_all(&dir).unwrap();
    let map = dir.join("Test.osu");
    fs::write(&map, MAP).unwrap();
    if let Some(level) = level {
        fs::write(dir.join("soft-hitclap2.wav"), wav16(44100, 1, &[level; 128])).unwrap();
    }
    let mut app = Application::headless_with_projects(s.path("data"));
    open(&mut app, map);
    let map = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.ensure_initialized(&mut app, &map).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
    if level.is_some() {
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::AssignRow { row_index: 0, lane_key: Some("BeatmapFile|soft-hitclap2.wav".into()) }).unwrap();
    }
    (app, drums)
}

fn finish(app: &mut Application, drums: &mut DrumView) -> Result<String, String> {
    crate::tests::until(app, "drum kit", |app| {
        app.poll_drum_kit(drums);
        !app.drum_kit_busy()
    });
    app.take_drum_kit_result().unwrap_or_else(|| Ok(String::new()))
}

#[test]
fn library_preserves_pending_bytes_and_refuses_duplicate_name() {
    let s = Scratch::new("kit-library");
    let (mut app, mut drums) = setup(&s, "source", Some(500));
    let bytes = wav16(44100, 1, &[3000; 128]);
    app.doc_session.document.as_mut().unwrap().pending.add("soft-hitclap2.wav", &bytes).unwrap();
    app.save_drum_kit(&drums, "Studio".into(), None).unwrap();
    finish(&mut app, &mut drums).unwrap();
    let path = app.drum_kits()[0].path.clone();
    let before = fs::read(&path).unwrap();
    let kit = drum_kit::decode(&before).unwrap();
    assert_eq!(kit.audio["soft-hitclap2.wav"], bytes);
    app.save_drum_kit(&drums, "studio".into(), None).unwrap();
    assert!(finish(&mut app, &mut drums).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn portable_preview_cancel_stale_and_confirm() {
    let s = Scratch::new("kit-portable");
    let (mut a, mut drums) = setup(&s, "A", Some(1000));
    let path = s.path("Studio.dawsukit");
    a.save_drum_kit(&drums, "Studio".into(), Some(path.clone())).unwrap();
    finish(&mut a, &mut drums).unwrap();
    let (mut b, mut drums) = setup(&s, "B", None);
    b.open_drum_kit(&drums, path.clone()).unwrap();
    finish(&mut b, &mut drums).unwrap();
    assert!(b.drum_kit_preview().unwrap().changes.is_empty());
    assert!(b.document().unwrap().pending.is_empty());
    b.cancel_drum_kit();
    assert!(b.confirm_drum_kit(&drums).is_err());
    b.open_drum_kit(&drums, path.clone()).unwrap();
    finish(&mut b, &mut drums).unwrap();
    let occupied = s.path("B/soft-hitclap2.wav");
    let original = wav16(44100, 1, &[900; 128]);
    fs::write(&occupied, &original).unwrap();
    b.confirm_drum_kit(&drums).unwrap();
    assert!(finish(&mut b, &mut drums).is_err());
    assert!(b.document().unwrap().pending.is_empty());
    fs::write(s.path("B/Sibling.osu"), MAP.replace("4,1,0,100", "4,1,3,100")).unwrap();
    b.open_drum_kit(&drums, path).unwrap();
    finish(&mut b, &mut drums).unwrap();
    assert!(!b.drum_kit_preview().unwrap().changes.is_empty());
    b.confirm_drum_kit(&drums).unwrap();
    finish(&mut b, &mut drums).unwrap();
    let pending = &b.document().unwrap().pending;
    assert_eq!(fs::read(&pending.get("soft-hitclap4.wav").unwrap().path).unwrap(), wav16(44100, 1, &[1000; 128]));
    assert_eq!(fs::read(occupied).unwrap(), original);
    assert!(!s.path("B/soft-hitclap4.wav").exists());
}

#[test]
fn blank_map_preserves_a_named_snare_in_soft_clap_zero_even_when_loaded_twice() {
    use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};
    let s = Scratch::new("kit-skin-zero");
    let (mut a, mut drums) = setup(&s, "A", Some(500));
    let path = s.path("Snare.dawsukit");
    a.save_drum_kit(&drums, "Snare".into(), Some(path.clone())).unwrap();
    finish(&mut a, &mut drums).unwrap();
    let (mut kit, _) = files::load(&path).unwrap();
    let backing = SampleIdentity::File("snare.wav".into());
    let slot = crate::tests::skin(SampleSet::Soft, Hitsound::Clap);
    let bytes = kit.audio.remove("soft-hitclap2.wav").unwrap();
    kit.audio.insert("snare.wav".into(), bytes);
    // The full GM preset also assigns the skin's own clap to another row.
    // Use just the named snare so there is no competing incoming binding.
    kit.map.rows.truncate(1);
    kit.lanes.clear();
    let row = &mut kit.map.rows[0];
    row.name = "Snare".into();
    row.lane = Some("BeatmapFile|snare.wav".into());
    row.slot = Some("Skin|soft-hitclap".into());
    kit.lanes.insert(row.id.clone(), drum_kit::KitLane { identity: backing.clone(), slot: Some(slot.clone()), file: Some("snare.wav".into()) });
    fs::write(&path, drum_kit::encode(&kit).unwrap()).unwrap();
    let (mut b, mut drums) = setup(&s, "B", None);
    for _ in 0..2 {
        b.open_drum_kit(&drums, path.clone()).unwrap();
        finish(&mut b, &mut drums).unwrap();
        let changes = &b.drum_kit_preview().unwrap().changes;
        assert!(changes.is_empty(), "{changes:?}");
        b.confirm_drum_kit(&drums).unwrap();
        finish(&mut b, &mut drums).unwrap();
        assert_eq!(b.document().unwrap().composer.hitsounds().lane_slot(&backing), Some(&slot));
    }
}

#[test]
fn a_sibling_asking_for_a_missing_clap_still_keeps_its_skin_sound() {
    let s = Scratch::new("kit-sibling-fallback");
    let (mut a, mut drums) = setup(&s, "A", Some(1000));
    let path = s.path("Studio.dawsukit");
    a.save_drum_kit(&drums, "Studio".into(), Some(path.clone())).unwrap();
    finish(&mut a, &mut drums).unwrap();
    let (mut b, mut drums) = setup(&s, "B", None);
    fs::write(s.path("B/Sibling.osu"), format!("{MAP}256,192,1000,1,8,2:2:2:70:\n")).unwrap();
    b.open_drum_kit(&drums, path).unwrap();
    finish(&mut b, &mut drums).unwrap();
    assert!(b.drum_kit_preview().unwrap().changes.iter().any(|change| change.contains("soft-hitclap3.wav")));
}

#[test]
fn kit_undo_releases_claims_off_thread_before_immediate_redo() {
    let s = Scratch::new("kit-undo-claims");
    let (mut a, mut drums) = setup(&s, "A", Some(1000));
    let path = s.path("Studio.dawsukit");
    a.save_drum_kit(&drums, "Studio".into(), Some(path.clone())).unwrap();
    finish(&mut a, &mut drums).unwrap();
    let (mut b, mut drums) = setup(&s, "B", None);
    b.open_drum_kit(&drums, path).unwrap();
    finish(&mut b, &mut drums).unwrap();
    b.confirm_drum_kit(&drums).unwrap();
    finish(&mut b, &mut drums).unwrap();
    let name = "soft-hitclap2.wav";
    let file = b.document().unwrap().pending.get(name).unwrap().clone();
    let reads = crate::pending::CLAIM_READS.get();
    b.undo_with_layout().unwrap();
    assert!(b.document().unwrap().pending.is_empty());
    assert_eq!(crate::pending::CLAIM_READS.get(), reads);
    b.redo_with_layout().unwrap();
    crate::tests::until(&mut b, "kit redo", |app| !app.is_busy());
    let pending = &b.document().unwrap().pending;
    assert_eq!(pending.get(name), Some(&file));
    assert!(pending.claimed_names().contains(name));
}

#[test]
fn cancel_after_staging_releases_only_this_jobs_claims() {
    let s = Scratch::new("kit-stage-rollback");
    let (mut a, mut drums) = setup(&s, "A", Some(1000));
    let path = s.path("Studio.dawsukit");
    a.save_drum_kit(&drums, "Studio".into(), Some(path.clone())).unwrap();
    assert!(a.has_disk_write_in_flight());
    finish(&mut a, &mut drums).unwrap();
    let (mut b, mut drums) = setup(&s, "B", None);
    b.doc_session.document.as_mut().unwrap().pending.add("old.wav", &wav16(44100, 1, &[900; 128])).unwrap();
    b.open_drum_kit(&drums, path).unwrap();
    finish(&mut b, &mut drums).unwrap();
    b.confirm_drum_kit(&drums).unwrap();
    assert!(b.has_disk_write_in_flight());
    crate::tests::until(&mut b, "worker claim", |b| b.document().unwrap().pending.claimed_names().contains("soft-hitclap2.wav"));
    b.cancel_drum_kit();
    assert!(finish(&mut b, &mut drums).is_err());
    let pending = &b.document().unwrap().pending;
    assert_eq!(pending.claimed_names(), ["old.wav".to_owned()].into());
    assert!(pending.get("old.wav").is_some());
    assert!(!b.has_disk_write_in_flight());
}

#[test]
fn save_checks_stale_settings_and_rejects_bad_audio_or_a_song() {
    let s = Scratch::new("kit-refusals");
    let (mut app, mut drums) = setup(&s, "A", Some(500));
    let path = s.path("Studio.dawsukit");
    let map = app.document().unwrap().path.clone();
    app.save_drum_kit(&drums, "Studio".into(), Some(path.clone())).unwrap();
    app.set_skin_sounds_only(true);
    assert!(finish(&mut app, &mut drums).is_err());
    assert!(!path.exists());
    app.set_skin_sounds_only(false);
    fs::write(s.path("A/Sibling.osu"), MAP.replace("Mode:0", "Mode:0\nAudioFilename: soft-hitclap2.wav")).unwrap();
    app.save_drum_kit(&drums, "Studio".into(), Some(path.clone())).unwrap();
    assert!(finish(&mut app, &mut drums).unwrap_err().contains("song"));
    fs::write(s.path("A/Sibling.osu"), MAP).unwrap();
    fs::write(s.path("A/soft-hitclap2.wav"), b"not a wav").unwrap();
    app.save_drum_kit(&drums, "Studio".into(), Some(path.clone())).unwrap();
    assert!(finish(&mut app, &mut drums).is_err());
    assert!(!path.exists());
    app.set_default_hitsound_mode(true);
    assert!(app.open_drum_kit(&drums, path).unwrap_err().contains("Default Hitsounding"));
    assert_eq!(app.document().unwrap().path, map);
}

#[test]
fn custom_defaults_inactive_picks_and_skin_warning_survive_capture() {
    use dawsu_foundation::{Hitsound, SampleSet};
    let s = Scratch::new("kit-defaults");
    let (mut app, mut drums) = setup(&s, "A", Some(500));
    let map = app.document().unwrap().path.clone();
    drums.set_row_default(&mut app, &map, 0, Some((SampleSet::Soft, Hitsound::Clap))).unwrap();
    let id = drums.kit_for(app.document().unwrap()).unwrap().preset.rows[0].id.clone();
    app.pick_silent_drums(&drums, std::slice::from_ref(&id), true).unwrap();
    app.set_silent_by_drum(&drums, false).unwrap();
    let path = s.path("Choices.dawsukit");
    app.save_drum_kit(&drums, "Choices".into(), Some(path.clone())).unwrap();
    finish(&mut app, &mut drums).unwrap();
    let (kit, _) = files::load(&path).unwrap();
    assert!(kit.defaults[&id].starts_with("soft-hitclap"));
    assert_eq!(kit.defaults.len(), 1);
    assert!(!kit.silent_by_drum);
    assert!(kit.silent_rows.contains(&id));
    app.set_skin_sounds_only(true);
    app.open_drum_kit(&drums, path).unwrap();
    finish(&mut app, &mut drums).unwrap();
    assert!(app.drum_kit_preview().unwrap().warnings.iter().any(|w| w.contains("Skin sounds only")));
}

#[test]
fn portable_write_never_replaces_and_confirmation_rechecks_source_and_sibling() {
    let s = Scratch::new("kit-source-changed");
    let (mut a, mut drums) = setup(&s, "A", Some(500));
    let path = s.path("Travel.dawsukit");
    a.save_drum_kit(&drums, "Travel".into(), Some(path.clone())).unwrap();
    finish(&mut a, &mut drums).unwrap();
    let original = fs::read(&path).unwrap();
    a.save_drum_kit(&drums, "Other".into(), Some(path.clone())).unwrap();
    assert!(finish(&mut a, &mut drums).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    let (mut b, mut drums) = setup(&s, "B", None);
    b.open_drum_kit(&drums, path.clone()).unwrap();
    finish(&mut b, &mut drums).unwrap();
    let mut changed = drum_kit::decode(&original).unwrap();
    changed.name = "Changed".into();
    fs::write(&path, drum_kit::encode(&changed).unwrap()).unwrap();
    b.confirm_drum_kit(&drums).unwrap();
    assert!(finish(&mut b, &mut drums).unwrap_err().contains("changed"));
    assert!(b.document().unwrap().pending.claimed_names().is_empty());
    fs::write(s.path("B/Sibling.osu"), format!("{MAP}bad hit object\n")).unwrap();
    b.open_drum_kit(&drums, path).unwrap();
    assert!(finish(&mut b, &mut drums).is_err());
    assert!(b.drum_kit_preview().is_none());
}

#[test]
fn matching_audio_is_reused_and_a_changed_reuse_is_rejected() {
    let s = Scratch::new("kit-reuse");
    let (mut a, mut drums) = setup(&s, "A", Some(500));
    let path = s.path("Travel.dawsukit");
    a.save_drum_kit(&drums, "Travel".into(), Some(path.clone())).unwrap();
    finish(&mut a, &mut drums).unwrap();
    let (mut b, mut drums) = setup(&s, "B", Some(500));
    b.open_drum_kit(&drums, path).unwrap();
    finish(&mut b, &mut drums).unwrap();
    assert!(b.jobs.async_jobs.drum_kits.preview.as_ref().unwrap().plan.reuse.contains("soft-hitclap2.wav"));
    fs::write(s.path("B/soft-hitclap2.wav"), wav16(44100, 1, &[900; 128])).unwrap();
    b.confirm_drum_kit(&drums).unwrap();
    assert!(finish(&mut b, &mut drums).is_err());
    assert!(b.document().unwrap().pending.is_empty());
}

#[test]
fn explicit_numbered_skin_is_preserved_but_a_missing_named_sample_is_not() {
    use dawsu_foundation::{Hitsound, SampleSet};
    let s = Scratch::new("kit-explicit-skin");
    let (mut app, mut drums) = setup(&s, "A", None);
    let map = app.document().unwrap().path.clone();
    let target = crate::drum_library::drum_osu_target(SampleSet::Drum, Hitsound::Normal, 7);
    let key = app.ensure_drum_target_lane(&target).unwrap();
    assert_eq!(key, "Skin|drum-hitnormal7");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::AssignRow { row_index: 0, lane_key: Some(key) }).unwrap();
    let path = s.path("Skin.dawsukit");
    app.save_drum_kit(&drums, "Skin".into(), Some(path.clone())).unwrap();
    finish(&mut app, &mut drums).unwrap();
    let (kit, _) = files::load(&path).unwrap();
    let binding = &kit.lanes[&kit.map.rows[0].id];
    assert_eq!(binding.identity, target);
    assert_eq!(binding.file, None);
    let (mut dest, mut other) = setup(&s, "B", None);
    dest.open_drum_kit(&other, path).unwrap();
    finish(&mut dest, &mut other).unwrap();
    assert!(!dest.drum_kit_preview().unwrap().warnings.is_empty());
    dest.confirm_drum_kit(&other).unwrap();
    finish(&mut dest, &mut other).unwrap();
    assert_eq!(other.kit_for(dest.document().unwrap()).unwrap().preset.rows[0].lane.as_deref(), Some("Skin|drum-hitnormal7"));
    drums.kit_for_mut(&map).unwrap().preset.rows[0].lane = Some("BeatmapFile|gone.wav".into());
    let refused = app.save_drum_kit(&drums, "Missing".into(), None).unwrap_err();
    assert!(refused.contains(&kit.map.rows[0].name));
}

#[test]
fn capture_and_apply_three_named_drum_assignments_without_the_source_map() {
    let s = Scratch::new("kit-three-rows");
    let source = Scratch::new("kit-source-only");
    let mut app = Application::headless_with_projects(source.path("data"));
    let mut drums = DrumView::for_editor();
    let rows = [("Kick R", "drum-hitnormal2.wav", 500), ("Snare", "soft-hitclap2.wav", 1000), ("Ride Bow", "soft-hitwhistle2.wav", 1500)];
    let dir = source.path("samples");
    fs::create_dir_all(&dir).unwrap();
    for (_, name, level) in rows {
        fs::write(dir.join(name), wav16(44100, 1, &[level; 128])).unwrap();
    }
    let file = dir.join("Test.osu");
    fs::write(&file, MAP).unwrap();
    open(&mut app, file);
    let current = app.document().unwrap().path.clone();

    drums.sync_on_document_open(&mut app);
    drums.ensure_initialized(&mut app, &current).unwrap();
    drums.apply_action_and_sync(&mut app, &current, DrumMapAction::NewMap).unwrap();
    for (row_index, (label, name, _)) in rows.iter().enumerate() {
        drums.apply_action_and_sync(&mut app, &current, DrumMapAction::AssignRow { row_index, lane_key: Some(format!("BeatmapFile|{name}")) }).unwrap();
        drums.kit_for_mut(&current).unwrap().preset.rows[row_index].name = label.to_string();
    }
    let path = s.path("Three.dawsukit");
    app.save_drum_kit(&drums, "Three".into(), Some(path.clone())).unwrap();
    finish(&mut app, &mut drums).unwrap();
    drop(app);
    drop(source);
    let (mut dest, mut other) = setup(&s, "destination", None);
    dest.open_drum_kit(&other, path).unwrap();
    finish(&mut dest, &mut other).unwrap();
    dest.confirm_drum_kit(&other).unwrap();
    finish(&mut dest, &mut other).unwrap();
    let captured = files::capture(&dest, &other, "Loaded".into(), &dest.kit_token(&other).unwrap()).unwrap();
    for (row, (label, name, level)) in captured.map.rows.iter().zip(rows) {
        assert_eq!(row.name, label);
        let lane = &captured.lanes[&row.id];
        assert_eq!(lane.identity, dawsu_hitsounding::rules::read_sample_file_name(name).unwrap());
        assert_eq!(lane.file.as_deref(), Some(name));
        let sample = dest.document().unwrap().pending.get(name).unwrap();
        assert_eq!(fs::read(&sample.path).unwrap(), wav16(44100, 1, &[level; 128]));
    }
}

#[test]
fn named_sample_keeps_its_remapped_slot_on_repeat_load() {
    use dawsu_foundation::SampleIdentity;
    use dawsu_hitsounding::rules::read_sample_file_name;
    let s = Scratch::new("kit-repeat-remap");
    let (mut a, mut drums) = setup(&s, "A", Some(500));
    let path = s.path("Rim.dawsukit");
    a.save_drum_kit(&drums, "Rim".into(), Some(path.clone())).unwrap();
    finish(&mut a, &mut drums).unwrap();
    let (mut kit, _) = files::load(&path).unwrap();
    let backing = SampleIdentity::File("rim.wav".into());
    let bytes = kit.audio.remove("soft-hitclap2.wav").unwrap();
    kit.audio.insert("rim.wav".into(), bytes.clone());
    kit.map.rows.truncate(1);
    let row = &mut kit.map.rows[0];
    row.lane = Some("BeatmapFile|rim.wav".into());
    row.slot = Some("Skin|soft-hitclap2".into());
    let slot = read_sample_file_name("soft-hitclap2.wav");
    kit.lanes = [(row.id.clone(), drum_kit::KitLane { identity: backing.clone(), slot, file: Some("rim.wav".into()) })].into();
    fs::write(&path, drum_kit::encode(&kit).unwrap()).unwrap();
    let (mut b, mut drums) = setup(&s, "B", Some(900));
    for _ in 0..2 {
        b.open_drum_kit(&drums, path.clone()).unwrap();
        finish(&mut b, &mut drums).unwrap();
        let preview = &b.jobs.async_jobs.drum_kits.preview.as_ref().unwrap().plan;
        let expected = read_sample_file_name("soft-hitclap3.wav");
        assert_eq!(preview.kit.lanes.values().next().unwrap().slot, expected);
        b.confirm_drum_kit(&drums).unwrap();
        finish(&mut b, &mut drums).unwrap();
        let doc = b.document().unwrap();
        assert_eq!(doc.composer.hitsounds().lane_slot(&backing), expected.as_ref());
        assert_eq!(doc.pending.get("rim.wav").unwrap().kept_bytes().unwrap(), bytes);
    }
}

mod numbered_skin;

#[test]
fn cancel_job_stops_kit_publish_without_cancelling_song() {
    let s = Scratch::new("kit-cancel-publish");
    let (mut app, mut drums) = setup(&s, "A", Some(1000));
    let path = s.path("Studio.dawsukit");
    app.save_drum_kit(&drums, "Studio".into(), Some(path.clone())).unwrap();
    let locators = Some(((100., 500.), (200., None, true)));
    app.editor_view.pending_locators = locators;
    app.jobs.song_loading = true;
    app.jobs.pending_play_on_song = true;
    app.jobs.song_cancel = Arc::default();
    app.cancel_job();
    assert!(app.jobs.song_loading && app.jobs.pending_play_on_song);
    assert!(!app.jobs.song_cancel.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(app.editor_view.pending_locators, locators);
    assert!(finish(&mut app, &mut drums).is_err());
    assert!(!path.exists());
}

#[test]
fn cancel_job_stops_kit_apply_but_leaves_kit_redo_alone() {
    let s = Scratch::new("kit-cancel-apply");
    let (mut a, mut drums) = setup(&s, "A", Some(1000));
    let path = s.path("Studio.dawsukit");
    a.save_drum_kit(&drums, "Studio".into(), Some(path.clone())).unwrap();
    finish(&mut a, &mut drums).unwrap();
    let (mut b, mut drums) = setup(&s, "B", None);
    let version = b.document().unwrap().composer.history.version();
    b.open_drum_kit(&drums, path.clone()).unwrap();
    finish(&mut b, &mut drums).unwrap();
    b.confirm_drum_kit(&drums).unwrap();
    b.cancel_job();
    assert!(finish(&mut b, &mut drums).is_err());
    assert_eq!(b.document().unwrap().composer.history.version(), version);
    assert!(b.document().unwrap().pending.claimed_names().is_empty());

    b.open_drum_kit(&drums, path).unwrap();
    finish(&mut b, &mut drums).unwrap();
    b.confirm_drum_kit(&drums).unwrap();
    finish(&mut b, &mut drums).unwrap();
    b.undo_with_layout().unwrap();
    b.redo_with_layout().unwrap();
    assert!(b.is_busy());
    let status = b.status().to_owned();
    b.cancel_job();
    assert_eq!(b.status(), status);
    assert!(!b.jobs.cancel.load(std::sync::atomic::Ordering::Relaxed));
    crate::tests::until(&mut b, "kit redo", |app| !app.is_busy());
    assert!(b.document().unwrap().pending.get("soft-hitclap2.wav").is_some());
}
