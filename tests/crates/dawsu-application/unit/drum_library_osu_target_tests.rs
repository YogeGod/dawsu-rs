use crate::drum_view::{DrumMapAction, DrumView};
use crate::tests::{SilentProcessor, open, skin};
use crate::*;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
use dawsu_hitsounding::drums::{DrumKind, DrumMap, DrumRow};
use dawsu_test_support::Scratch;

const MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.mp3\r\nMode: 0\r\nSampleSet: Normal\r\n\r\n[Metadata]\r\nTitle: Song\r\nArtist: Artist\r\nVersion: Insane\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";

/// A row on MIDI note 36. Its kind comes from the name.
fn row(id: &str, name: &str, lane: Option<&str>) -> DrumRow {
    DrumRow {
        id: id.into(),
        name: name.into(),
        lane: lane.map(str::to_string),
        slot: None,
        midi_note: Some(36),
        choke_group: None,
        input_note: None,
        midi_channel: None,
        strength: None,
        input_velocity: None,
        snap_divisor: None,
        muted: false,
        piece: None,
        kind: DrumKind::from_name(name),
        color: None,
    }
}

#[test]
fn missing_numbered_sample_never_binds_to_a_longer_index_or_skin() {
    use dawsu_hitsounding::{Lane, LaneSource};
    let scratch = Scratch::new("missing-ghost");
    let mut kit = super::DrumMapLibrary::default().create_new(&scratch.path("data"), &Default::default()).unwrap();
    let key = "BeatmapFile|drum-hitnormal3.wav";
    kit.rows[0].lane = Some(key.into());
    let lane = |index, source| Lane { identity: super::drum_osu_target(SampleSet::Drum, Hitsound::Normal, index), source };
    let lanes = [lane(36, LaneSource::File("drum-hitnormal36.wav".into())), lane(25, LaneSource::File("drum-hitnormal25.wav".into()))];
    super::bind_preset_lanes(&mut kit, &lanes);
    assert_eq!(kit.rows[0].lane.as_deref(), Some(key));
    super::bind_preset_lanes(&mut kit, &[lane(3, LaneSource::Skin)]);
    assert_eq!(kit.rows[0].lane.as_deref(), Some(key));
    assert_eq!(dawsu_hitsounding::drums::lane_for_key(key, &lanes), None);
}

fn drum_hitnormal() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) }
}

/// Owner 2026-12-08 (R-DRUM-DEFAULTS-FOLLOWUP 1): "+ New Map" starter rows take the drum sound
/// defaults, the dawsu! table and the user's changes, and the saved file has them too.
#[test]
fn new_map_starter_rows_use_the_drum_sound_defaults() {
    let scratch = Scratch::new("drum-defaults-new-map");
    let lanes = |map: &dawsu_hitsounding::drums::DrumMap| map.rows.iter().map(|r| r.lane.clone().unwrap_or_default()).collect::<Vec<_>>();
    let mut library = super::DrumMapLibrary::default();
    let map = library.create_new(&scratch.path("data"), &Default::default()).unwrap();
    assert_eq!(lanes(&map), ["Skin|drum-hitnormal", "Skin|soft-hitclap", "Skin|drum-hitwhistle", "Skin|soft-hitfinish"]);
    let choices = [("kick".to_string(), "normal-hitnormal".to_string())].into_iter().collect();
    let map = library.create_new(&scratch.path("data"), &choices).unwrap();
    assert_eq!(lanes(&map)[0], "Skin|normal-hitnormal", "the user's Kick default");
    let saved = std::fs::read_to_string(scratch.path("data").join("drum-maps").join(format!("{}.dawsudrum", map.id))).unwrap();
    assert_eq!(lanes(&dawsu_hitsounding::drums::read_dawsudrum(&saved).unwrap())[0], "Skin|normal-hitnormal");
}

fn wave(frames: u16) -> Vec<u8> {
    dawsu_test_support::wav16(48_000, 1, &(0..frames).map(|i| (i % 300) as i16 * 100).collect::<Vec<_>>())
}

/// A Vst3Kit hitsound difficulty with the GGD P5 kit and a live Drum VST3, and the index of
/// its Kick row. The default sounds folder holds a 700-frame `drum-hitnormal.wav`.
fn vst_kit(scratch: &Scratch) -> (Application, DrumView, std::path::PathBuf, usize) {
    let folder = scratch.path("mapset");
    let defaults = scratch.path("defaults");
    std::fs::create_dir(&folder).unwrap();
    std::fs::create_dir(&defaults).unwrap();
    std::fs::write(defaults.join("drum-hitnormal.wav"), wave(700)).unwrap();
    let insane = folder.join("Song [Insane].osu");
    std::fs::write(&insane, MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    app.shell.preferences.default_samples = defaults;
    let hs = app.create_hitsound_diff(&insane, Some(crate::HsStarterMode::Vst3Kit)).unwrap();
    open(&mut app, hs.clone());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.build_from_instrument(&mut app, &hs, Some("GGD P5"), false, None, false).unwrap();
    let (handle, _source) = drum_vst::DrumVstLiveHandle::new("vst-t".into(), "GGD P5".into(), "GGD P5.vst3".into(), None, true, Box::new(SilentProcessor));
    app.install_drum_vst_for_test(handle);
    drums.sync_on_document_open(&mut app);
    let view = drums.build_view(&app, true).unwrap();
    let kick = view.drum_view.rows.iter().find(|r| r.name.eq_ignore_ascii_case("kick")).expect("a Kick row").index;
    (app, drums, hs, kick)
}

/// Picks drum-hitnormal for the Kick row the way Drum Map Setup's osu! lane picker does.
fn pick_drum_hitnormal(app: &mut Application, drums: &mut DrumView, hs: &std::path::Path, kick: usize) {
    let key = app.ensure_drum_target_lane(&drum_hitnormal()).expect("the drum-hitnormal lane");
    drums.apply_action_and_sync(app, hs, DrumMapAction::AssignRow { row_index: kick, lane_key: Some(key) }).unwrap();
}

fn drum_hitnormal_row(app: &Application) -> usize {
    app.document().unwrap().composer.lanes.iter().position(|l| *l == drum_hitnormal()).expect("drum-hitnormal is a timeline row")
}

#[test]
fn a_kick_note_with_the_drum_vst_live_lands_on_drum_hitnormal() {
    let scratch = Scratch::new("drum-osu-target-kick");
    let (mut app, mut drums, hs, kick) = vst_kit(&scratch);
    let offered = drums.build_view(&app, true).unwrap().drum_view.lanes;
    // Owner 2026-12-08: the kit makes no vst-drum-* lane; the Kick row starts on drum-hitnormal.
    assert!(!offered.iter().any(|l| l.key.contains("vst-drum-")), "no VST kit lane is made");
    assert_eq!(drums.build_view(&app, true).unwrap().drum_view.rows[kick].lane_key.as_deref(), Some("Skin|drum-hitnormal"));

    pick_drum_hitnormal(&mut app, &mut drums, &hs, kick);
    let view = drums.build_view(&app, true).unwrap();
    let row = &view.drum_view.rows[kick];
    assert!(row.assigned, "the Kick row is assigned to drum-hitnormal: {:?}", row.lane_key);
    assert_eq!(row.lane_key.as_deref(), Some("Skin|drum-hitnormal"));
    assert!(view.drum_view.lanes.iter().any(|l| l.key == "Skin|drum-hitnormal"), "the picker offers it");

    let placed = app.paint_hits_on_lane(drum_hitnormal_row(&app), 1000.0, 1000.0);
    assert_eq!(placed, 1);
    let hits = app.document().unwrap().composer.hitsounds();
    let moment = hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).expect("a moment at 1000 ms");
    assert!(moment.hits().any(|l| *l == drum_hitnormal()), "the note is on drum-hitnormal in the Hitsounds model");
    assert!(!moment.hits().any(|l| matches!(l, SampleIdentity::File(f) if f.starts_with("vst-drum-"))), "not on a VST kit lane");
    // The drum view still plays it on the VST3 (goal 4).
    assert_eq!(app.drum_vst().unwrap().routed_note_for(&drum_hitnormal()), Some(24));
}

#[test]
fn skin_sounds_only_plays_the_kick_note_as_the_skin_drum_hitnormal() {
    let scratch = Scratch::new("drum-osu-target-skin");
    let (mut app, mut drums, hs, kick) = vst_kit(&scratch);
    pick_drum_hitnormal(&mut app, &mut drums, &hs, kick);
    app.paint_hits_on_lane(drum_hitnormal_row(&app), 1000.0, 1000.0);
    let (sounds, midi) = app.scheduled_audio_and_midi(app.document().unwrap());
    assert!(midi.iter().any(|c| c.note == 24), "skin sounds only off: the VST3 plays the kick");
    assert!(!sounds.iter().any(|s| (s.at_ms - 1000.0).abs() < 1.0 && s.clip.samples.len() == 700));

    app.set_skin_sounds_only(true);
    let (sounds, midi) = app.scheduled_audio_and_midi(app.document().unwrap());
    assert!(!midi.iter().any(|c| (c.at_ms - 1000.0).abs() < 1.0), "skin sounds only on: no VST3 note for the kick");
    assert!(
        sounds.iter().any(|s| (s.at_ms - 1000.0).abs() < 1.0 && s.clip.samples.len() / s.clip.channels == 700),
        "skin sounds only on: the kick plays the skin drum-hitnormal"
    );
}

fn has_virtual_lane(app: &Application) -> bool {
    let hits = app.document().unwrap().composer.hitsounds();
    hits.lanes().iter().any(|l| matches!(&l.identity, SampleIdentity::File(f) if f.starts_with("vst-drum-")) && !hits.is_lane_hidden(&l.identity))
}

#[test]
fn every_built_in_instrument_kit_with_a_drum_vst_makes_no_vst_drum_lane() {
    use dawsu_hitsounding::drums::INSTRUMENT_KIT_PRESETS;
    for (n, &kit_name) in INSTRUMENT_KIT_PRESETS.iter().enumerate() {
        let scratch = Scratch::new(&format!("drum-osu-target-preset-{n}"));
        let (mut app, mut drums, hs, _) = vst_kit(&scratch);
        drums.build_from_instrument(&mut app, &hs, Some(kit_name), true, Some(true), false).unwrap();
        assert!(!has_virtual_lane(&app), "{kit_name}: a vst-drum-* lane was made");
        let view = drums.build_view(&app, true).unwrap();
        let lane_of_family = |family: dawsu_hitsounding::drums::DrumFamily| {
            view.drum_view.rows.iter().find(|r| dawsu_hitsounding::drums::drum_family(&r.name) == family).and_then(|r| r.lane_key.clone())
        };
        let lane_of = |name: &str| view.drum_view.rows.iter().find(|r| r.name.eq_ignore_ascii_case(name)).and_then(|r| r.lane_key.clone());
        assert_eq!(lane_of_family(dawsu_hitsounding::drums::DrumFamily::Kick).as_deref(), Some("Skin|drum-hitnormal"), "{kit_name}: kick");
        assert_eq!(lane_of("Snare").as_deref(), Some("Skin|soft-hitclap"), "{kit_name}: snare");
        assert_eq!(lane_of_family(dawsu_hitsounding::drums::DrumFamily::Tom).as_deref(), Some("Skin|drum-hitclap"), "{kit_name}: first tom");
        assert!(view.drum_view.rows.iter().all(|r| r.lane_key.as_deref().is_some_and(|k| k.starts_with("Skin|"))), "{kit_name}: every row on an osu! hitsound");
    }
}

fn row_lane(drums: &DrumView, app: &Application, name: &str) -> Option<String> {
    drums.build_view(app, true).unwrap().drum_view.rows.iter().find(|r| r.name.eq_ignore_ascii_case(name)).and_then(|r| r.lane_key.clone())
}

/// R-DRUM-DEFAULTS-SETUP acceptance 1: a changed Kick default is what Rebuild from instrument
/// gives the Kick row.
#[test]
fn rebuild_from_instrument_takes_the_users_kick_default() {
    let scratch = Scratch::new("drum-defaults-rebuild");
    let (mut app, mut drums, hs, _) = vst_kit(&scratch);
    assert_eq!(row_lane(&drums, &app, "Kick").as_deref(), Some("Skin|drum-hitnormal"));
    app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
    drums.build_from_instrument(&mut app, &hs, Some("GGD P5"), false, Some(true), false).unwrap();
    assert_eq!(row_lane(&drums, &app, "Kick").as_deref(), Some("Skin|normal-hitnormal"));
    assert_eq!(row_lane(&drums, &app, "Snare").as_deref(), Some("Skin|soft-hitclap"), "other rows keep the owner's table");
}

#[test]
fn changed_default_never_retargets_occupied_or_manually_confirmed_rows() {
    for occupied in [true, false] {
        let scratch = Scratch::new("rebuild-keep-kick");
        let (mut app, mut drums, hs, kick) = vst_kit(&scratch);
        if occupied {
            note(&mut app, &drum_hitnormal(), 1000.);
        } else {
            drums.assign_row(&app, &hs, kick, Some("Skin|drum-hitnormal")).unwrap();
        }
        app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
        drums.build_from_instrument(&mut app, &hs, Some("GGD P5"), false, Some(true), false).unwrap();
        assert_eq!(row_lane(&drums, &app, "Kick").as_deref(), Some("Skin|drum-hitnormal"));
    }
}

/// Puts one note on `lane` at `ms`.
fn note(app: &mut Application, lane: &SampleIdentity, ms: f64) {
    let doc = app.doc_session.document.as_mut().unwrap();
    doc.composer.history.update_external(|hits| {
        hits.ensure_virtual_lane(lane);
        let moment = hits.add_moment(dawsu_foundation::SongTime::from_ms(ms), 60);
        hits.add_hit_with_volume(moment, lane.clone(), 60);
    });
}

fn lanes_at(app: &Application, ms: f64) -> Vec<SampleIdentity> {
    let hits = app.document().unwrap().composer.hitsounds();
    hits.moments().iter().find(|m| (m.time().ms() - ms).abs() < 1.0).map(|m| m.hits().cloned().collect()).unwrap_or_default()
}

/// R-DRUM-DEFAULTS-SETUP acceptance 2 on the open difficulty: Replace off keeps a row the user
/// chose; Replace on overwrites it and moves its notes in one Undo step. Two rows that swap
/// hitsounds keep their own notes.
#[test]
fn apply_keeps_a_chosen_row_unless_replace_is_on_and_notes_move_with_rows() {
    let scratch = Scratch::new("drum-defaults-apply");
    let (mut app, mut drums, hs, kick) = vst_kit(&scratch);
    let snare = drums.build_view(&app, true).unwrap().drum_view.rows.iter().find(|r| r.name.eq_ignore_ascii_case("snare")).unwrap().index;
    // The user swaps the Kick and the Snare.
    let (clap, hitnormal) = (skin(SampleSet::Soft, Hitsound::Clap), drum_hitnormal());
    for (row, lane) in [(kick, &clap), (snare, &hitnormal)] {
        let key = app.ensure_drum_target_lane(lane).unwrap();
        drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::AssignRow { row_index: row, lane_key: Some(key) }).unwrap();
    }
    note(&mut app, &clap, 1000.0);
    note(&mut app, &hitnormal, 1500.0);

    let mut kit = drums.active_map(&app).unwrap().clone();
    assert!(app.apply_drum_sound_defaults(&mut kit, false).is_empty(), "Replace off keeps the user's rows");
    assert_eq!(lanes_at(&app, 1000.0), std::slice::from_ref(&clap));

    let before = app.document().unwrap().composer.history.position();
    let changed = app.apply_drum_sound_defaults(&mut kit, true);
    assert!(changed.contains(&kick) && changed.contains(&snare), "Replace on overwrites them: {changed:?}");
    assert_eq!(kit.rows[kick].lane.as_deref(), Some("Skin|drum-hitnormal"));
    assert_eq!(kit.rows[snare].lane.as_deref(), Some("Skin|soft-hitclap"));
    assert_eq!(lanes_at(&app, 1000.0), std::slice::from_ref(&hitnormal), "the Kick's note moved with it");
    assert_eq!(lanes_at(&app, 1500.0), std::slice::from_ref(&clap), "the Snare's note moved with it");
    assert_eq!(app.document().unwrap().composer.history.position(), before + 1, "one Undo step");
    assert!(app.doc_session.document.as_mut().unwrap().composer.history.undo());
    assert_eq!(lanes_at(&app, 1000.0), [clap], "Undo puts the notes back");
}

/// R-DRUM-DEFAULTS-SETUP acceptance 2 on a saved drum map: the file is written (with a backup),
/// and the cached library reads it again.
#[test]
fn apply_to_saved_drum_maps_keeps_or_replaces_chosen_rows() {
    use dawsu_hitsounding::drums::read_dawsudrum;
    let scratch = Scratch::new("drum-defaults-library");
    let (mut app, mut drums, hs, _) = vst_kit(&scratch);
    let id = "d1000000-0000-4000-8000-0000000000aa";
    let rows =
        vec![row("d1000000-0000-4000-8000-000000000004", "Kick", Some("Skin|soft-hitwhistle")), row("d1000000-0000-4000-8000-000000000005", "Snare", None)];
    let map = DrumMap { id: id.into(), name: "Mine".into(), rows, audio: Vec::new() };
    super::DrumMapLibrary::default().save_map(app.data_root(), &map).unwrap();
    // Saved past the drum view's cached library, as another window's save would be.
    super::LIBRARY_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::SelectMap { id: id.into() }).unwrap();
    let file = app.data_root().join("drum-maps").join(format!("{id}.dawsudrum"));
    let saved = || read_dawsudrum(&std::fs::read_to_string(&file).unwrap()).unwrap().rows.into_iter().map(|r| r.lane).collect::<Vec<_>>();

    assert_eq!(app.apply_drum_sound_defaults_to_library(false), Ok(1));
    assert_eq!(saved(), [Some("Skin|soft-hitwhistle".to_string()), Some("Skin|soft-hitclap".to_string())], "Replace off keeps the Kick");
    assert!(std::fs::read_dir(app.data_root().join("backups")).is_ok_and(|mut d| d.next().is_some()), "a backup first");
    app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
    assert_eq!(app.apply_drum_sound_defaults_to_library(true), Ok(1));
    assert_eq!(saved()[0].as_deref(), Some("Skin|normal-hitnormal"), "Replace on overwrites it");
    // Selecting the map again reads the new file, not the cached rows.
    drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::SelectMap { id: id.into() }).unwrap();
    assert_eq!(row_lane(&drums, &app, "Kick").as_deref(), Some("Skin|normal-hitnormal"));
}

#[test]
fn notes_on_an_old_vst_drum_lane_move_to_drum_hitnormal_in_one_undo_step() {
    let scratch = Scratch::new("drum-osu-target-migrate");
    let (mut app, _, _, _) = vst_kit(&scratch);
    let old = SampleIdentity::File("vst-drum-036-kick.wav".into());
    let doc = app.doc_session.document.as_mut().unwrap();
    doc.composer.history.update_external(|hits| hits.ensure_virtual_lane(&old));
    doc.composer.lanes.push(old.clone());
    doc.composer.history.update_external(|hits| {
        let moment = hits.add_moment(dawsu_foundation::SongTime::from_ms(1000.0), 60);
        hits.add_hit_with_volume(moment, old.clone(), 60);
    });
    let kick = row("r", "Kick", Some("BeatmapFile|vst-drum-036-kick.wav"));
    let mut kit = DrumMap { id: "k".into(), name: "Saved".into(), rows: vec![kick], audio: Vec::new() };
    let skin_hitnormal_taken = app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.has_hit(&drum_hitnormal()));
    app.ensure_virtual_lanes_for_existing_rows(&kit);
    let before = app.document().unwrap().composer.history.position();
    app.move_drum_rows_to_osu_lanes(&mut kit, false);
    assert_eq!(kit.rows[0].lane.as_deref(), Some("Skin|drum-hitnormal"));
    let doc = app.document().unwrap();
    assert_eq!(doc.composer.history.position(), before + 1, "one Undo step");
    let at = |app: &Application| app.document().unwrap().composer.hitsounds().moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).cloned().unwrap();
    let m0 = at(&app);
    assert!(m0.has_hit(&drum_hitnormal()) && !m0.has_hit(&old), "the note moved with its row");
    assert_eq!(m0.hit_volume(&drum_hitnormal()), 60);
    assert!(!has_virtual_lane(&app), "the emptied vst-drum lane is hidden");
    assert!(!skin_hitnormal_taken);

    assert!(app.doc_session.document.as_mut().unwrap().composer.history.undo());
    let m0 = at(&app);
    assert!(m0.has_hit(&old) && !m0.has_hit(&drum_hitnormal()), "Undo puts the note back");
    assert!(!app.document().unwrap().composer.hitsounds().is_lane_hidden(&old), "Undo shows the old lane again");
}

/// A kind the old name gave follows the new name; a kind set apart from the name stays; the
/// row's standard color follows its kind.
#[test]
fn a_renamed_row_takes_its_new_names_kind_unless_its_kind_was_set_apart() {
    use dawsu_hitsounding::colors::drum_kind_color;
    let no_note = |name: &str, kind: DrumKind| DrumRow { midi_note: None, kind, ..row(&format!("r-{name}"), name, None) };
    // "Sound 5" gives no kind (Other); "Low Drum" gives none either, so FloorTom was set apart.
    let rows = vec![no_note("Sound 5", DrumKind::Other), no_note("Low Drum", DrumKind::FloorTom)];
    let mut kit = DrumMap { id: "k".into(), name: "Kit".into(), rows, audio: Vec::new() };
    assert_ne!(drum_kind_color(DrumKind::Crash), drum_kind_color(DrumKind::Other), "the test needs two different colors");

    super::rename_row(&mut kit, 0, "Crash").unwrap();
    assert_eq!(kit.rows[0].kind, DrumKind::Crash, "a name-given kind follows the new name");
    assert_eq!(kit.rows[0].shown_color(), drum_kind_color(DrumKind::Crash), "the new kind decides the standard color");

    super::rename_row(&mut kit, 1, "Tom X").unwrap();
    assert_eq!(kit.rows[1].kind, DrumKind::FloorTom, "a kind set apart from the name stays");
    assert_eq!(kit.rows[1].shown_color(), drum_kind_color(DrumKind::FloorTom));
    assert_eq!(kit.rows[1].name, "Tom X");
}

#[test]
fn installed_and_community_pack_drum_maps_load_select_override_and_exclude_ggd() {
    use dawsu_hitsounding::drums::write_dawsudrum;
    let scratch = Scratch::new("drum-library-pack-maps");
    let data_root = scratch.path("data");
    let pack_dir = scratch.path("app").join("Sample Packs").join("Drum Maps");
    std::fs::create_dir_all(&pack_dir).unwrap();

    let make_map = |id: &str, name: &str, row_name: &str| DrumMap {
        id: id.into(),
        name: name.into(),
        rows: vec![DrumRow {
            slot: Some("BeatmapFile|drum-hitnormal.wav".into()),
            kind: DrumKind::Kick,
            ..row("f1000000-0000-4000-8000-000000000001", row_name, Some("BeatmapFile|drum-hitnormal.wav"))
        }],
        audio: Vec::new(),
    };

    let installed_id = "f2000000-0000-4000-8000-000000000001";
    let installed = make_map(installed_id, "Custom Pack Setup", "Pack Kick");
    // Human filename (not GUID) as installed by installer/dawsu.iss.
    std::fs::write(pack_dir.join("Custom Pack Setup (Human Name).dawsudrum"), write_dawsudrum(&installed).unwrap()).unwrap();

    // GGD-named files must be excluded by filename or internal map name.
    for (file, map_name, id) in [
        ("GGD P5.dawsudrum", "P5 Kit", "f2000000-0000-4000-8000-000000000002"),
        ("GetGood Modern.dawsudrum", "Modern Kit", "f2000000-0000-4000-8000-000000000003"),
        ("Matt Garstka.dawsudrum", "Signature Kit", "f2000000-0000-4000-8000-000000000004"),
        ("Plain.dawsudrum", "Gartska Kit", "f2000000-0000-4000-8000-000000000005"),
    ] {
        let map = make_map(id, map_name, "Kick");
        std::fs::write(pack_dir.join(file), write_dawsudrum(&map).unwrap()).unwrap();
    }

    let mut lib = super::DrumMapLibrary::default();
    lib.ensure_discovered(&data_root, |_| Some(pack_dir.clone()));

    // 1. Human-named installed map loads and is selectable by id.
    let loaded = lib.get(installed_id).expect("installed pack drum map must load");
    assert_eq!(loaded.name, "Custom Pack Setup");
    assert!(lib.is_installed_pack(installed_id));
    assert!(!lib.contains_id(installed_id));

    // 2. Compiled-in community pack drum maps from dawsu-sound-sets are also present.
    let community_id = "1eab6f37-1ed7-b424-3e7e-e6583308c627"; // midorijeon [BASIC] Metal
    let community = lib.get(community_id).expect("community pack drum map must load");
    assert_eq!(community.name, "midorijeon [BASIC] Metal");

    // 3. GGD maps are excluded.
    for excluded_id in [
        "f2000000-0000-4000-8000-000000000002",
        "f2000000-0000-4000-8000-000000000003",
        "f2000000-0000-4000-8000-000000000004",
        "f2000000-0000-4000-8000-000000000005",
    ] {
        assert!(lib.get(excluded_id).is_none(), "GGD map {excluded_id} must be excluded");
    }

    // 4. List items mark pack maps with builtin=true, pack=true and protect them from removal.
    let items = lib.list_items(installed_id, "Custom Pack Setup", 1);
    let item = items.iter().find(|i| i.id == installed_id).expect("installed map in list_items");
    assert!(item.builtin && item.pack && item.active);
    assert_eq!(items.iter().filter(|i| !i.builtin).count(), 0, "pack maps must not inflate custom user map count");
    assert!(lib.remove(&data_root, installed_id).unwrap_err().contains("cannot be removed"));

    // 5. A user-saved map with the same id overrides the pack map without duplication and stays removable.
    let user_override = make_map(installed_id, "My Override Setup", "User Kick");
    lib.save_map(&data_root, &user_override).unwrap();
    assert_eq!(lib.get(installed_id).unwrap().name, "My Override Setup");
    let after_override = lib.list_items(installed_id, "My Override Setup", 1);
    assert_eq!(after_override.iter().filter(|i| i.id == installed_id).count(), 1, "override must not duplicate pack entry");
    let custom_item = after_override.iter().find(|i| i.id == installed_id).unwrap();
    assert!(!custom_item.builtin && !custom_item.pack);
    assert_eq!(lib.remove(&data_root, installed_id), Ok(true));
    assert_eq!(lib.get(installed_id).unwrap().name, "Custom Pack Setup", "removing user override reveals pack map again");
    assert!(lib.remove(&data_root, installed_id).unwrap_err().contains("cannot be removed"));

    // 6. End-to-end DrumMapAction::SelectMap selects a community pack map cleanly.
    let (mut app, mut drums, hs, _) = vst_kit(&scratch);
    drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::SelectMap { id: community_id.into() }).unwrap();
    let view = drums.build_view(&app, true).unwrap().drum_view;
    assert_eq!(view.active_id, community_id);
    assert_eq!(view.name, "midorijeon [BASIC] Metal");
    assert!(view.maps.iter().any(|m| m.id == community_id && m.active && m.pack && m.builtin));
}

#[test]
fn missing_pack_is_not_rediscovered_during_mouse_frames() {
    let scratch = Scratch::new("cached-empty-pack");
    let mut library = super::DrumMapLibrary::default();
    let data = scratch.path("data");
    let mut calls = 0;
    for _ in 0..120 {
        library.ensure_discovered(&data, |_| {
            calls += 1;
            None
        });
    }
    assert_eq!(calls, 1);
    library.ensure_discovered(&scratch.path("another"), |_| {
        calls += 1;
        None
    });
    assert_eq!(calls, 2);
}

#[test]
fn sample_packs_pointer_discovers_custom_drum_maps_folder() {
    use dawsu_hitsounding::drums::write_dawsudrum;
    let scratch = Scratch::new("drum-library-pointer-maps");
    let data_root = scratch.path("data");
    let custom_packs = scratch.path("custom-packs");
    let maps_dir = custom_packs.join("Drum Maps");
    std::fs::create_dir_all(&data_root).unwrap();
    std::fs::create_dir_all(&maps_dir).unwrap();

    let id = "f3000000-0000-4000-8000-000000000001";
    let map = DrumMap {
        id: id.into(),
        name: "Pointer Pack Kit".into(),
        rows: vec![DrumRow {
            slot: Some("BeatmapFile|drum-hitnormal.wav".into()),
            ..row("f3000000-0000-4000-8000-000000000002", "Kick", Some("BeatmapFile|drum-hitnormal.wav"))
        }],
        audio: Vec::new(),
    };
    std::fs::write(maps_dir.join("Pointer Pack Kit.dawsudrum"), write_dawsudrum(&map).unwrap()).unwrap();
    std::fs::write(data_root.join(crate::media_pool::SAMPLE_PACKS_POINTER_FILE), format!("{}\r\n", custom_packs.display())).unwrap();

    assert_eq!(super::default_pack_drum_maps_dir(&data_root), Some(maps_dir));
    let mut lib = super::DrumMapLibrary::default();
    lib.ensure_loaded(&data_root);
    let loaded = lib.get(id).expect("drum map from sample-packs-dir.txt target must load");
    assert_eq!(loaded.name, "Pointer Pack Kit");
    assert!(lib.is_installed_pack(id));
}
