//! Tests for live 3-tier Rebuild from instrument, exclusion filtering, Hats Choke Group 1,
//! and DrumMapLibrary upsert-by-name / skip-save behavior.

use crate::drum_view::{DrumView, RebuildKitSource};
use crate::drum_vst::{DrumBlockProcessor, DrumVstLiveHandle};
use crate::{Application, HsStarterMode};
use dawsu_hitsounding::drums::base64_encode;
use dawsu_test_support::Scratch;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) struct SilentProcessor;
impl DrumBlockProcessor for SilentProcessor {
    fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_audio_instruments::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
        left.fill(0.0);
        right.fill(0.0);
        true
    }
}

const TEST_MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.mp3\r\nMode: 0\r\nSampleSet: Normal\r\n\r\n[Metadata]\r\nTitle: Song\r\nArtist: Artist\r\nVersion: Insane\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";

const GARSTKA_LUA: &str = r#"--** Cradle snapshot 0.10.2 **--
--** Metadata: **--
{}
,--** Project info: **--
{
    bundleIdentifier = "co.ggd.MattGarstkaSignatureDrums",
    companyName = "GGD",
    name = "Matt Garstka Signature Drums",
    version = "1.1.5.0"
}
,--** Script state: **--
{
    audio = {
        samplers = {
            sampler = {
                { articulationGains = { ["Kick - Hit - Right"] = 0 }, samplerName = "Kick R" },
                { articulationGains = { ["Kick - Hit - Left"] = 0 }, samplerName = "Kick L" },
                { articulationGains = { ["Snare - Cross Stick"] = 0, ["Snare - Flex 2"] = 0, ["Snare - Hit - Centre"] = 0 }, samplerName = "Snare" },
                { articulationGains = { ["Tom 1 - Hit"] = 0 }, samplerName = "Rack Tom 1" },
                { articulationGains = { ["Tom 2 - Hit"] = 0 }, samplerName = "Rack Tom 2" },
                { articulationGains = { ["Tom 4 - Hit"] = 0 }, samplerName = "Floor Tom 1" },
                { articulationGains = { ["Tom 5 - Hit"] = 0 }, samplerName = "Floor Tom 2" },
                {
                    articulationGains = {
                        ["Hats - Closed Edge"] = 0, ["Hats - Closed Tip"] = 0, ["Hats - Flex 1"] = 0,
                        ["Hats - Open 1"] = 0, ["Hats - Open 2"] = 0, ["Hats - Open 3"] = 0,
                        ["Hats - Pedal Chick"] = 0, ["Hats - Pedal Ching"] = 0,
                        ["Hats - Tight Edge"] = 0, ["Hats - Tight Tip"] = 0
                    },
                    samplerName = "Hats"
                },
                {
                    articulationGains = {
                        ["Ride - Bell"] = 0, ["Ride - Bow"] = 0, ["Ride - Choke"] = 0,
                        ["Ride - Crash"] = 0, ["Ride - Flex 1"] = 0
                    },
                    samplerName = "Ride"
                },
                { articulationGains = { ["Crash 2 (Left) - Choke"] = 0, ["Crash 2 (Left) - Crash"] = 0 }, samplerName = "Crash Left" },
                { articulationGains = { ["Crash 3 (Centre) - Choke"] = 0, ["Crash 3 (Centre) - Crash"] = 0 }, samplerName = "Crash Center" },
                { articulationGains = { ["Crash 4 (Right) - Choke"] = 0, ["Crash 4 (Right) - Crash"] = 0 }, samplerName = "Crash Right" },
                { articulationGains = { ["China 2 (Right) - Choke"] = 0, ["China 2 (Right) - Crash"] = 0 }, samplerName = "China" },
                { articulationGains = { ["Splash 1 (Left) - Choke"] = 0, ["Splash 1 (Left) - Crash"] = 0 }, samplerName = "Splash" },
                { articulationGains = { ["Stack - Crash Tight"] = 0 }, samplerName = "Stack" },
                { articulationGains = { ["FX 1 - Hit 2 (Short)"] = 0 }, samplerName = "Mini FX Left" },
                { articulationGains = { ["FX 2 - Hit 2 (Short)"] = 0 }, samplerName = "Mini FX Right" },
                { articulationGains = { ["Aux - Stick Click"] = 0 }, samplerName = "Stick Click" }
            }
        }
    },
    midiMapping = {
        ["Aux - Stick Click"] = { 33, -1 },
        ["China 2 (Right) - Choke"] = { 75, -1 },
        ["China 2 (Right) - Crash"] = { 74, -1 },
        ["Crash 2 (Left) - Choke"] = { 61, -1 },
        ["Crash 2 (Left) - Crash"] = { 60, -1 },
        ["Crash 3 (Centre) - Choke"] = { 63, -1 },
        ["Crash 3 (Centre) - Crash"] = { 62, -1 },
        ["Crash 4 (Right) - Choke"] = { 65, -1 },
        ["Crash 4 (Right) - Crash"] = { 64, -1 },
        ["FX 1 - Hit 2 (Short)"] = { 85, -1 },
        ["FX 2 - Hit 2 (Short)"] = { 87, -1 },
        ["Hats - Closed Edge"] = { 52, -1 },
        ["Hats - Closed Tip"] = { 51, 114 },
        ["Hats - Flex 1"] = { 113, -1 },
        ["Hats - Open 1"] = { 53, -1 },
        ["Hats - Open 2"] = { 54, -1 },
        ["Hats - Open 3"] = { 55, -1 },
        ["Hats - Pedal Chick"] = { 56, -1 },
        ["Hats - Pedal Ching"] = { 57, -1 },
        ["Hats - Tight Edge"] = { 50, -1 },
        ["Hats - Tight Tip"] = { 49, 112 },
        ["Kick - Hit - Left"] = { 35, -1 },
        ["Kick - Hit - Right"] = { 36, -1 },
        ["Ride - Bell"] = { 69, -1 },
        ["Ride - Bow"] = { 68, -1 },
        ["Ride - Choke"] = { 71, -1 },
        ["Ride - Crash"] = { 70, -1 },
        ["Ride - Flex 1"] = { 121, -1 },
        ["Snare - Cross Stick"] = { 37, -1 },
        ["Snare - Flex 2"] = { 41, -1 },
        ["Snare - Hit - Centre"] = { 38, -1 },
        ["Splash 1 (Left) - Choke"] = { 77, -1 },
        ["Splash 1 (Left) - Crash"] = { 76, -1 },
        ["Stack - Crash Tight"] = { 83, -1 },
        ["Tom 1 - Hit"] = { 42, -1 },
        ["Tom 2 - Hit"] = { 43, 44 },
        ["Tom 4 - Hit"] = { 45, 46 },
        ["Tom 5 - Hit"] = { 47, 48 }
    }
}
"#;

fn wrapped_b64(lua: &str) -> String {
    let mut raw = vec![0x01, 0x6B, 0x3E, 0x01, 0x00, 0x5E, 0x40];
    raw.extend_from_slice(lua.as_bytes());
    raw.extend_from_slice(b"\0\0\0\0JUCEPrivateData\0");
    base64_encode(&raw)
}

pub(super) fn open_vst_diff(scratch: &Scratch) -> (Application, DrumView, PathBuf) {
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let insane = folder.join("Song [Insane].osu");
    std::fs::write(&insane, TEST_MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let hs = app.create_hitsound_diff(&insane, false, Some(HsStarterMode::Vst3Kit)).unwrap();
    app.request_open(hs.clone());
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline, "open timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    (app, drums, hs)
}

/// Gives every sound of the kit a lane of its own, as unticking "One lane that unfolds" does.
pub(super) fn separate_lanes(app: &mut Application, drums: &mut DrumView, map: &Path) {
    let mut preview = drums.preview_rebuild_from_instrument(app, map, None, false).unwrap();
    preview.groups.iter_mut().for_each(|group| group.one_lane = false);
    drums.build_from_rebuild_selection(app, map, &preview, &preview.suggested_preset_name, false, Some(true)).unwrap();
    assert!(drums.active_map(app).unwrap().rows.iter().all(|row| row.piece.is_none()));
}

#[test]
fn three_tier_source_priority_prefers_notenames_then_cradle_then_preset() {
    let scratch = Scratch::new("drum-rebuild-source-priority");
    let (mut app, mut drums, hs) = open_vst_diff(&scratch);

    // Tier 3: no NOTENAMES and no Cradle state -> bundled preset fallback.
    let (handle, _src) = DrumVstLiveHandle::new(
        "vst-mg".into(),
        "Matt Garstka Signature Drums".into(),
        "GGD Matt Garstka Signature Drums.vst3".into(),
        None,
        true,
        Box::new(SilentProcessor),
    );
    app.install_drum_vst_for_test(handle);
    let preview = drums.preview_rebuild_from_instrument(&mut app, &hs, None, false).unwrap();
    assert_eq!(preview.source, RebuildKitSource::Preset);
    assert_eq!(preview.groups.len(), 17);
    assert_eq!(preview.selected_count(), 28);

    // Tier 2: live Cradle state with custom Kick R remap (24) beats bundled preset.
    let custom_lua = GARSTKA_LUA.replace(r#"["Kick - Hit - Right"] = { 36, -1 }"#, r#"["Kick - Hit - Right"] = { 24, -1 }"#);
    app.set_drum_vst_state_b64_for_test(Some(wrapped_b64(&custom_lua)));
    let preview = drums.preview_rebuild_from_instrument(&mut app, &hs, None, false).unwrap();
    assert_eq!(preview.source, RebuildKitSource::CradleState);
    assert_eq!(preview.groups.len(), 17);
    assert_eq!(preview.groups[0].items[0].display_name, "Kick R");
    assert_eq!(preview.groups[0].items[0].midi_note, 24);
    assert_eq!(preview.selected_count(), 28);

    drums.build_from_rebuild_selection(&mut app, &hs, &preview, "Confirmed kit", false, Some(true)).unwrap();
    drums.remember_instrument_mapping(&app).unwrap();
    let mut other = DrumView::for_editor();
    let remembered = other.preview_rebuild_from_instrument(&mut app, &hs, None, false).unwrap();
    assert_eq!(remembered.suggested_preset_name, "Confirmed kit");
    app.set_drum_vst_state_b64_for_test(Some(wrapped_b64(GARSTKA_LUA)));
    assert_eq!(other.preview_rebuild_from_instrument(&mut app, &hs, None, false).unwrap().source, RebuildKitSource::CradleState);
    app.set_drum_vst_state_b64_for_test(Some(wrapped_b64(&custom_lua)));
    other.reset_instrument_mapping(&app).unwrap();
    assert_eq!(other.preview_rebuild_from_instrument(&mut app, &hs, None, false).unwrap().source, RebuildKitSource::CradleState);

    // Tier 1: non-empty live VST3 NOTENAMES takes top priority over Cradle state.
    let (mut handle_notes, _src2) =
        DrumVstLiveHandle::new("vst-notes".into(), "Custom Live Kit".into(), "Custom.vst3".into(), None, true, Box::new(SilentProcessor));
    handle_notes.set_cached_note_names(vec![
        (36, "Kick".into()),
        (38, "Snare".into()),
        (37, "Snare: Cross Stick".into()),
        (42, "Hats - Closed Tip".into()),
        (49, "Crash L: Hit".into()),
        (50, "Crash L: Choke".into()),
    ]);
    app.install_drum_vst_for_test(handle_notes);
    let preview = drums.preview_rebuild_from_instrument(&mut app, &hs, None, false).unwrap();
    assert_eq!(preview.source, RebuildKitSource::PluginNotes);
    let included: Vec<(&str, u8)> =
        preview.groups.iter().flat_map(|g| &g.items).filter(|i| i.included).map(|i| (i.display_name.as_str(), i.midi_note)).collect();
    assert_eq!(included, [("Kick", 36), ("Snare", 38), ("Hats Closed Tip", 42), ("Crash L", 49)]);
}

#[test]
fn build_from_instrument_auto_maps_all_28_garstka_hits_preserving_names_and_hihat_choke_group() {
    let scratch = Scratch::new("drum-rebuild-garstka-auto");
    let (mut app, mut drums, hs) = open_vst_diff(&scratch);
    let (handle, _src) = DrumVstLiveHandle::new(
        "vst-mg".into(),
        "Matt Garstka Signature Drums".into(),
        "GGD Matt Garstka Signature Drums.vst3".into(),
        None,
        true,
        Box::new(SilentProcessor),
    );
    app.install_drum_vst_for_test(handle);
    app.set_drum_vst_state_b64_for_test(Some(wrapped_b64(GARSTKA_LUA)));

    let summary = drums.build_from_instrument(&mut app, &hs, None, false, Some(true), false).unwrap();
    assert_eq!(summary.source, "cradle_state");
    assert_eq!(summary.row_count, 28);

    let active = drums.active_map(&app).expect("active drum map");
    let pairs: Vec<(&str, Option<u8>)> = active.rows.iter().map(|r| (r.name.as_str(), r.midi_note)).collect();
    assert!(pairs.contains(&("Kick R", Some(36))));
    assert!(pairs.contains(&("Kick L", Some(35))));
    assert!(pairs.contains(&("Rack Tom 1", Some(42))), "must preserve Rack Tom 1 without renaming to Tom 1: {pairs:?}");
    assert!(pairs.contains(&("Rack Tom 2", Some(43))));
    assert!(pairs.contains(&("Floor Tom 1", Some(45))));
    assert!(pairs.contains(&("Floor Tom 2", Some(47))));
    assert!(pairs.contains(&("Mini FX Left", Some(85))));
    assert!(pairs.contains(&("Mini FX Right", Some(87))));
    assert!(pairs.contains(&("Stick Click", Some(33))));
    assert!(!pairs.iter().any(|(n, _)| n.contains("Choke") || n.contains("Cross Stick") || n.contains("Flex")));

    // Every Hats row must be auto-linked in Choke Group 1; non-Hats must not.
    for row in &active.rows {
        if row.name.starts_with("Hats ") {
            assert_eq!(row.choke_group, Some(1), "{} should be in Choke Group 1", row.name);
        } else {
            assert_eq!(row.choke_group, None, "{} should not be in a choke group", row.name);
        }
    }
}

#[test]
fn rebuild_selection_saves_new_preset_upserts_same_name_in_place_and_supports_skip_save() {
    let scratch = Scratch::new("drum-rebuild-library-upsert");
    let (mut app, mut drums, hs) = open_vst_diff(&scratch);
    let (handle, _src) = DrumVstLiveHandle::new(
        "vst-mg".into(),
        "Matt Garstka Signature Drums".into(),
        "GGD Matt Garstka Signature Drums.vst3".into(),
        None,
        true,
        Box::new(SilentProcessor),
    );
    app.install_drum_vst_for_test(handle);
    app.set_drum_vst_state_b64_for_test(Some(wrapped_b64(GARSTKA_LUA)));

    // 1. Rebuild with save_to_library = true -> creates 1 custom preset.
    let mut preview = drums.preview_rebuild_from_instrument(&mut app, &hs, None, false).unwrap();
    let s1 = drums.build_from_rebuild_selection(&mut app, &hs, &preview, "My Garstka Kit", true, Some(true)).unwrap();
    assert_eq!(s1.row_count, 28);
    let first_id = drums.active_map(&app).unwrap().id.clone();
    use crate::drum_view::DrumMapAction;
    drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::RenameRow { row_index: 0, name: "My right kick".into() }).unwrap();
    drums.set_row_choke_group_and_sync(&mut app, &hs, 0, Some(4)).unwrap();
    drums.move_row(&app, &hs, 0, 1).unwrap();
    let edited = drums.active_map(&app).unwrap().clone();
    let revision = drums.revision();
    drums.build_from_rebuild_selection(&mut app, &hs, &preview, "My Garstka Kit", false, Some(true)).unwrap();
    let current = drums.active_map(&app).unwrap();
    assert_eq!(current.rows[1].name, edited.rows[1].name);
    assert_eq!(current, &edited);
    assert_eq!(drums.revision(), revision);
    let snap1 = drums.build_view(&app, false).unwrap().drum_view;
    let custom1: Vec<_> = snap1.maps.iter().filter(|m| !m.builtin).collect();
    assert_eq!(custom1.len(), 1);
    assert_eq!(custom1[0].id, first_id);
    assert_eq!(custom1[0].name, "My Garstka Kit");
    assert_eq!(drums.existing_custom_preset_name(&app, "  my garstka kit  ").as_deref(), Some("My Garstka Kit"));

    // 2. Uncheck Mini FX Left & Stick Click, rebuild with same name (different casing/whitespace) ->
    //    updates existing custom preset IN PLACE (same id, no duplicate!).
    for group in &mut preview.groups {
        if matches!(group.name.as_str(), "Mini FX Left" | "Stick Click") {
            for item in &mut group.items {
                item.included = false;
            }
        }
    }
    let s2 = drums.build_from_rebuild_selection(&mut app, &hs, &preview, "  my garstka kit ", true, Some(true)).unwrap();
    assert_eq!(s2.row_count, 26);
    let second_id = drums.active_map(&app).unwrap().id.clone();
    assert_eq!(second_id, first_id, "rebuilding with same preset name must overwrite in place keeping its GUID");
    let snap2 = drums.build_view(&app, false).unwrap().drum_view;
    let custom2: Vec<_> = snap2.maps.iter().filter(|m| !m.builtin).collect();
    assert_eq!(custom2.len(), 1, "must not duplicate the custom preset in DrumMapLibrary");
    assert_eq!(custom2[0].row_count, 26);

    // Verify persisted on disk with updated 26 rows and no Mini FX Left / Stick Click.
    let saved_file = app.data_root().join("drum-maps").join(format!("{first_id}.dawsudrum"));
    let persisted = dawsu_hitsounding::drums::read_dawsudrum(&std::fs::read_to_string(&saved_file).unwrap()).unwrap();
    assert_eq!(persisted.rows.len(), 26);
    assert!(!persisted.rows.iter().any(|r| r.name == "Mini FX Left" || r.name == "Stick Click"));

    // 3. Rebuild with save_to_library = false -> activates map on diff without modifying or adding to library.
    preview.set_chokes(true);
    let s3 = drums.build_from_rebuild_selection(&mut app, &hs, &preview, "Unsaved Scratch Kit", false, Some(true)).unwrap();
    assert_eq!(s3.row_count, 32); // 26 + 6 chokes
    let rebuilt = drums.active_map(&app).unwrap().clone();
    app.undo_with_layout().unwrap();
    drums.sync_on_document_open(&mut app);
    assert_eq!(drums.active_map(&app).unwrap().rows.len(), 26);
    app.redo_with_layout().unwrap();
    drums.sync_on_document_open(&mut app);
    assert_eq!(drums.active_map(&app).unwrap(), &rebuilt);
    let snap3 = drums.build_view(&app, false).unwrap().drum_view;
    assert_eq!(snap3.maps.iter().filter(|m| !m.builtin && m.name == "My Garstka Kit").count(), 1, "existing saved custom preset remains intact");
    assert!(
        !app.data_root().join("drum-maps").join(format!("{}.dawsudrum", drums.active_map(&app).unwrap().id)).exists(),
        "skip-save must not write a new preset file to DrumMapLibrary"
    );
    assert_eq!(drums.existing_custom_preset_name(&app, "Unsaved Scratch Kit"), None);
}

#[test]
fn midi_monitor_plays_the_mapped_drum_at_original_velocity_on_the_next_block() {
    use crate::drum_view::DrumMapAction;
    use dawsu_audio::LiveAudioSource;
    use dawsu_audio_instruments::{MidiInputEvent, ShmEvent, midi_in::TimestampedMidiEvent};
    struct Probe(std::sync::mpsc::Sender<ShmEvent>);
    impl DrumBlockProcessor for Probe {
        fn process_block(&mut self, _: f64, events: &[ShmEvent], _: &mut [f32], _: &mut [f32]) -> bool {
            for event in events.iter().filter(|e| e.status == crate::drum_vst::NOTE_ON_CH10) {
                self.0.send(*event).unwrap();
            }
            true
        }
    }
    let scratch = Scratch::new("monitor-route");
    let (mut app, mut drums, hs) = open_vst_diff(&scratch);
    let (tx, notes) = std::sync::mpsc::channel();
    let (handle, mut source) = DrumVstLiveHandle::new("test".into(), "GGD P5".into(), "test.vst3".into(), None, true, Box::new(Probe(tx)));
    app.install_drum_vst_for_test(handle);
    drums.build_from_instrument(&mut app, &hs, Some("GGD P5"), false, Some(true), false).unwrap();
    let kick = drums.active_map(&app).unwrap().rows.iter().position(|r| r.midi_note == Some(36)).unwrap();
    drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::SetInputNote { row_index: kick, note: Some(118) }).unwrap();
    drums.set_row_dynamics(&mut app, &hs, kick, Some(91), Some([50, 80])).unwrap();
    drums.audition_row(&app, kick);
    source.process_timeline_block(&mut [0.; 512], &mut [0.; 512], 44100, false, 0., 1.);
    assert_eq!(notes.try_recv().unwrap().data2, 91);
    // Let the audition release so the first MIDI hit is not a same-pitch retrigger.
    for _ in 0..10 {
        source.process_timeline_block(&mut [0.; 512], &mut [0.; 512], 44100, false, 0., 1.);
    }
    let (send, rx) = std::sync::mpsc::channel();
    app.keysound.midi_recorder.listener.attach_test_receiver(rx);
    send.send(TimestampedMidiEvent { received_at: Instant::now(), event: MidiInputEvent::NoteOn { channel: 9, pitch: 118, velocity: 85 } }).unwrap();
    send.send(TimestampedMidiEvent { received_at: Instant::now(), event: MidiInputEvent::NoteOn { channel: 9, pitch: 118, velocity: 69 } }).unwrap();
    app.poll();
    source.process_timeline_block(&mut [0.; 512], &mut [0.; 512], 44100, false, 0., 1.);
    let note = notes.try_recv().unwrap();
    assert_eq!((note.data1, note.data2, note.offset), (36, 69, 0));
    assert!(notes.try_recv().is_err());
    send.send(TimestampedMidiEvent { received_at: Instant::now(), event: MidiInputEvent::NoteOn { channel: 9, pitch: 118, velocity: 62 } }).unwrap();
    app.poll();
    source.process_timeline_block(&mut [0.; 512], &mut [0.; 512], 44100, false, 0., 1.);
    let retrigger = notes.try_recv().unwrap();
    assert_eq!((retrigger.data1, retrigger.data2, retrigger.offset), (36, 62, 1));
    assert!(notes.try_recv().is_err());
}

#[test]
fn named_starter_uses_the_preview_kit_and_leaves_the_source_alone() {
    let scratch = Scratch::new("named-preview-kit");
    let (mut app, _, hs) = open_vst_diff(&scratch);
    let bytes = std::fs::read(&hs).unwrap();
    let mut preview = Application::headless();
    preview.request_open(hs.clone());
    super::wait(&mut preview);
    let (handle, _src) =
        DrumVstLiveHandle::new("test".into(), "Matt Garstka Signature Drums".into(), "Test.vst3".into(), None, true, Box::new(SilentProcessor));
    preview.install_drum_vst_for_test(handle);
    preview.set_drum_vst_state_b64_for_test(Some(wrapped_b64(GARSTKA_LUA)));
    let mut drums = DrumView::for_editor();
    drums.build_from_instrument(&mut preview, &hs, None, false, Some(true), false).unwrap();
    app.review_hs_starter("HS Kit".into(), HsStarterMode::Vst3Kit, Some(&preview));
    super::wait(&mut app);
    assert!(app.drum_vst().is_none());
    let path = app.output_review().expect("kit review").files[0].path.clone();
    assert!(!path.exists());
    drop(preview);
    app.apply_output();
    super::wait(&mut app);
    assert!(app.error().is_none(), "{:?}", app.error());
    let doc = app.document().unwrap();
    assert_eq!(doc.path, path.canonicalize().unwrap());
    assert_eq!(doc.starter_mode, Some(HsStarterMode::Vst3Kit));
    assert!(doc.composer.hitsounds().moments().is_empty());
    let map = dawsu_hitsounding::drums::read_dawsudrum(app.saved_drum_map().0.expect("restored map")).unwrap();
    assert_eq!(map.rows.len(), 28);
    assert!(map.rows.iter().any(|r| r.midi_note == Some(36)));
    let folds = &doc.lane_layout().unwrap().collapsed_families;
    assert!(map.piece_rows("Hats").len() > 1 && folds.contains(&crate::drum_view::piece_fold_key("Hats")), "its lanes start folded");
    assert_eq!(std::fs::read(&hs).unwrap(), bytes);
}

#[test]
fn named_starter_refuses_missing_kit_and_a_conflicting_project() {
    let scratch = Scratch::new("named-conflict");
    let (mut app, _, hs) = open_vst_diff(&scratch);
    app.review_hs_starter("HS Fresh".into(), HsStarterMode::Vst3Kit, None);
    super::wait(&mut app);
    assert!(app.output_review().is_none());
    assert!(app.error().is_some());
    app.review_hs_starter("HS Fresh".into(), HsStarterMode::Default12, None);
    super::wait(&mut app);
    let target = app.output_review().unwrap().files[0].path.clone();
    let root = scratch.path("data/projects");
    let mut prior = crate::project::Project::load(&root, None, &target).unwrap();
    prior.save(Default::default()).unwrap();
    app.apply_output();
    super::wait(&mut app);
    assert!(app.error().is_some(), "existing project must be protected");
    assert!(!target.exists());
    assert!(hs.exists());
}

#[test]
fn drum_rows_use_their_own_grid() {
    use crate::{PointerPhase, drum_view::DrumMapAction};
    use dawsu_editor::tools::{PointerInput, ToolKind};
    let scratch = Scratch::new("local-drum-grid");
    let (mut app, mut drums, hs) = open_vst_diff(&scratch);
    let (handle, _source) = DrumVstLiveHandle::new("test".into(), "GGD P5".into(), "test.vst3".into(), None, true, Box::new(SilentProcessor));
    app.install_drum_vst_for_test(handle);
    drums.build_from_instrument(&mut app, &hs, Some("GGD P5"), false, Some(true), false).unwrap();
    separate_lanes(&mut app, &mut drums, &hs);
    app.set_normal_protection(false);
    app.set_tool(ToolKind::Draw);
    app.set_snap(true, 2);
    let global = app.document().unwrap().composer.spacing;
    for (row_index, divisor) in [4, 8, 6].into_iter().enumerate() {
        drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::SetSnapDivisor { row_index, divisor: Some(divisor) }).unwrap();
        let rows = drums.build_view(&app, true).unwrap().drum_rows.unwrap();
        let row = rows.iter().find(|r| r.drum_row_index == Some(row_index)).unwrap().row.unwrap();
        let lane = app.document().unwrap().composer.lanes[row].clone();
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            app.pointer(phase, PointerInput::at(1090., row as i32));
        }
        let c = &app.document().unwrap().composer;
        assert_eq!(c.spacing, global);
        let hit = c.hitsounds().moments().iter().find(|m| m.has_hit(&lane)).unwrap();
        let wanted = 1000. + 500. / f64::from(divisor);
        assert!((hit.time().ms() - wanted).abs() < 0.51, "1/{divisor} wanted {wanted}, got {}", hit.time().ms());

        use crate::midi_record::{self, RecordedMidiNote, RecordedTap};
        let routes = &app.editor_view.drum_inputs.as_ref().unwrap().1;
        let pitch = rows.iter().find(|r| r.drum_row_index == Some(row_index)).unwrap().midi_note.unwrap();
        let c = &mut app.doc_session.document.as_mut().unwrap().composer;
        let note = RecordedMidiNote { time_ms: 2090., pitch, channel: 9, velocity: 72, duration_ms: None };
        let tap = |time_ms| RecordedTap { time_ms, lane: lane.clone(), volume: 74, strike: None };
        assert_eq!(midi_record::record_notes_routed(&[note], c, routes, Some(2), Some(row), &[]).unwrap(), 1);
        assert_eq!(midi_record::record_taps(&[tap(3090.)], c, Some(routes)).unwrap(), 1);
        assert_eq!(midi_record::record_retrospective_routed(&[], &[tap(4090.)], c, routes, Some(2), None, &[]).unwrap(), 1);
        c.snap_enabled = false;
        assert_eq!(midi_record::record_taps(&[tap(5090.)], c, Some(routes)).unwrap(), 1);
        c.snap_enabled = true;
        for t in [wanted + 1000., wanted + 2000., wanted + 3000., 5090.] {
            assert!(c.hitsounds().moments().iter().any(|m| m.has_hit(&lane) && (m.time().ms() - t).abs() < 0.51), "missing {lane:?} at {t}");
        }
    }
}

#[test]
fn same_drum_output_for_draw_typing_and_midi_preserves_strength_and_release() {
    use crate::{
        PointerPhase,
        drum_view::DrumMapAction,
        drum_vst::{NOTE_OFF_CH10, NOTE_ON_CH10},
    };
    use dawsu_audio::LiveAudioSource;
    use dawsu_audio_instruments::{MidiInputEvent, ShmEvent, midi_in::TimestampedMidiEvent};
    use dawsu_editor::tools::{PointerInput, ToolKind};
    struct Probe(std::sync::mpsc::Sender<ShmEvent>);
    impl DrumBlockProcessor for Probe {
        fn process_block(&mut self, _: f64, events: &[ShmEvent], _: &mut [f32], _: &mut [f32]) -> bool {
            for event in events.iter().filter(|e| matches!(e.status, NOTE_ON_CH10 | NOTE_OFF_CH10)) {
                self.0.send(*event).unwrap();
            }
            true
        }
    }
    let scratch = Scratch::new("compare-drum-inputs");
    let (mut app, mut drums, hs) = open_vst_diff(&scratch);
    let (tx, notes) = std::sync::mpsc::channel();
    let (handle, mut source) = DrumVstLiveHandle::new("test".into(), "GGD P5".into(), "test.vst3".into(), None, true, Box::new(Probe(tx)));
    app.install_drum_vst_for_test(handle);
    drums.build_from_instrument(&mut app, &hs, Some("GGD P5"), false, Some(true), false).unwrap();
    let kick = drums.active_map(&app).unwrap().rows.iter().position(|r| r.midi_note == Some(36)).unwrap();
    drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::SetInputNote { row_index: kick, note: Some(118) }).unwrap();
    drums.set_row_dynamics(&mut app, &hs, kick, Some(91), None).unwrap();
    let row = drums.build_view(&app, true).unwrap().drum_rows.unwrap().into_iter().find(|r| r.drum_row_index == Some(kick)).unwrap().row.unwrap();
    let mut check = |path: &str, velocity: u8| {
        let mut got = Vec::new();
        for block in 0..20 {
            source.process_timeline_block(&mut [0.; 512], &mut [0.; 512], 48000, false, 0., 1.);
            got.extend(notes.try_iter().map(|e| (block * 512 + e.offset as usize, e.status, e.data1, e.data2)));
        }
        assert_eq!(got, [(0, NOTE_ON_CH10, 36, velocity), (4800, NOTE_OFF_CH10, 36, 0)], "{path}");
    };
    app.set_normal_protection(false);
    app.set_insert_volume_match(false);
    app.set_insert_volume(37);
    app.set_tool(ToolKind::Draw);
    app.update_preferences(|p| p.audition = true);
    app.pointer(PointerPhase::Down, PointerInput::at(1500., row as i32));
    app.poll();
    check("draw press", 91);
    app.pointer(PointerPhase::Up, PointerInput::at(1500., row as i32));
    app.poll();
    drums.audition_row(&app, kick);
    check("drum row audition", 91);
    // Both the Alt+K keyboard handler and its clickable pad dispatch tap_lane.
    assert!(app.tap_lane(row));
    check("musical typing", 91);
    let (send, rx) = std::sync::mpsc::channel();
    app.keysound.midi_recorder.listener.attach_test_receiver(rx);
    send.send(TimestampedMidiEvent { received_at: Instant::now(), event: MidiInputEvent::NoteOn { channel: 9, pitch: 118, velocity: 69 } }).unwrap();
    app.poll();
    check("MIDI", 69);
    let c = &app.document().unwrap().composer;
    let lane = &c.lanes[row];
    let hit = c.hitsounds().moments().iter().find(|m| m.has_hit(lane)).unwrap();
    assert_eq!(hit.hit_volume(lane), 37);
    assert_eq!(hit.strike(lane).unwrap().velocity, 91);
}
