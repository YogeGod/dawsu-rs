use super::*;

use crate::lanes::{HeaderRow, OtherLanes};
use crate::timeline::{Lanes, drum_lanes_with, lanes_of};
use dawsu_application::{PointerPhase, view::snapshot_scene};
use dawsu_editor::tools::ToolKind;
use dawsu_test_support::Scratch;

/// Drum hitnormal, a normal hit with a drum clap, a drum hit with a drum finish, a soft whistle.
const OBJECTS: &str = "256,192,1000,1,0,3:0:0:0:\n256,192,1500,1,8,1:3:0:0:\n256,192,2000,1,4,3:3:0:0:\n256,192,2500,1,2,2:2:0:0:\n";

fn open(name: &str) -> (Scratch, Application) {
    crate::timeline::tests::opened(name, OBJECTS)
}

/// The rows the native timeline shows, as main.rs builds them: drum rows while the kit is on.
fn shown(app: &Application, drums: &DrumView) -> (Lanes, Option<Vec<dawsu_application::drum_view::DrumRowSnapshot>>) {
    let scene = snapshot_scene(app, true).unwrap();
    let keys: Vec<(String, String)> = scene.lanes.iter().map(|l| (l.key.clone(), l.source_key.clone())).collect();
    let decorated = drums.build_decorated_view(app, Some((scene.lane_order.as_slice(), keys.as_slice())));
    match decorated.filter(|d| d.drum_view.enabled).and_then(|d| d.drum_rows) {
        Some(rows) => (drum_lanes_with(&scene, &rows, &Default::default()), Some(rows)),
        None => (lanes_of(&scene), None),
    }
}

fn load_kit(app: &mut Application, drums: &mut DrumView) {
    drums.sync_on_document_open(app);
    let map = app.document().unwrap().path.clone();
    let name = dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME.to_string();
    drums.apply_action_and_sync(app, &map, DrumMapAction::LoadBuiltin { name }).unwrap();
}

/// With a kit on, the timeline shows the backend's drum rows in their order and names, each with
/// the hits of every lane merged on it; nothing is added to them.
#[test]
fn the_drums_view_shows_the_backends_drum_rows() {
    let (_scratch, mut app) = open("native-drum-rows");
    let mut drums = DrumView::for_editor();
    let (plain, _) = shown(&app, &drums);
    load_kit(&mut app, &mut drums);
    let (lanes, rows) = shown(&app, &drums);
    let rows = rows.expect("the kit is on");
    assert!(!rows.is_empty());
    // The "Other lanes in this map" label row stands for no drum row.
    let drum_headers: Vec<&HeaderRow> = lanes.header.iter().filter(|h| !matches!(h, HeaderRow::Divider)).collect();
    let names: Vec<String> = drum_headers
        .iter()
        .map(|h| match h {
            HeaderRow::Lane(i) => lanes.rows[*i].name.clone(),
            HeaderRow::Drum { name, .. } => name.clone(),
            HeaderRow::Folder { .. } | HeaderRow::Divider => panic!("no folders in the Drums view"),
        })
        .collect();
    let want: Vec<String> =
        rows.iter().map(|r| r.name.clone().unwrap_or_else(|| lanes.rows.iter().find(|l| Some(l.scene_row) == r.row).unwrap().name.clone())).collect();
    assert_eq!(names, want);
    let hits_of = |row: usize| plain.rows.iter().find(|r| r.scene_row == row).map_or(0, |r| r.hits_ms.len());
    let mut shown_hits = 0;
    for (header, drum) in drum_headers.iter().zip(&rows) {
        if let HeaderRow::Lane(i) = header {
            let members = if drum.rows.is_empty() { vec![drum.row.unwrap()] } else { drum.rows.clone() };
            assert_eq!(lanes.rows[*i].hits_ms.len(), members.iter().map(|&m| hits_of(m)).sum::<usize>(), "{:?}", drum.name);
            shown_hits += lanes.rows[*i].hits_ms.len();
        }
    }
    assert!(shown_hits > 0, "the drum rows carry the map's hits");
}

/// A Drums view lane shows its drum row's own color, else the standard color of the row's
/// instrument kind: the osu! lane color does not show there (owner decision R-DRUM-KIT-COLORS-r3).
#[test]
fn a_drum_lane_shows_its_rows_color_then_the_standard_color() {
    let (_scratch, mut app) = open("native-drum-colors");
    let mut drums = DrumView::for_editor();
    load_kit(&mut app, &mut drums);
    let (lanes, rows) = shown(&app, &drums);
    let drum = rows.unwrap().into_iter().find(|r| r.row.is_some() && r.drum_row_index.is_some()).expect("a drum row with a lane");
    let lane_of = |lanes: &Lanes| lanes.rows.iter().find(|l| Some(&l.name) == drum.name.as_ref()).cloned().expect("the drum row's lane");
    let lane = lane_of(&lanes);
    assert_eq!(lane.colour, drum.standard_color, "no color set: the kind's standard color");

    app.set_lanes_color(&lane.member_colour_keys, Some("#010203")).unwrap();
    assert_eq!(lane_of(&shown(&app, &drums).0).colour, drum.standard_color, "an osu! lane color does not show on the drum lane");

    let map = app.document().unwrap().path.clone();
    let row_index = drum.drum_row_index.unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index, color: Some("#abcdef".into()) }).unwrap();
    assert_eq!(lane_of(&shown(&app, &drums).0).colour.as_deref(), Some("#abcdef"), "the instrument's own color shows");

    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index, color: None }).unwrap();
    assert_eq!(lane_of(&shown(&app, &drums).0).colour, drum.standard_color, "Reset: the kind's standard color, not the osu! lane color");
}

#[test]
fn kit_only_and_a_folded_group_hide_the_lanes_outside_the_kit() {
    let (_scratch, mut app) = open("native-drum-other-lanes");
    let mut drums = DrumView::for_editor();
    load_kit(&mut app, &mut drums);
    let mut rows: Vec<_> = shown(&app, &drums).1.expect("the kit is on").into_iter().filter(|r| r.row.is_some()).take(3).collect();
    assert_eq!(rows.len(), 3);
    for row in &mut rows[1..] {
        row.drum_row_index = None;
    }
    let scene = snapshot_scene(&app, true).unwrap();
    let all = drum_lanes_with(&scene, &rows, &Default::default());
    assert_eq!((all.header.len(), all.others), (4, OtherLanes { count: 2, folded: false }), "one drum, the group's label and its two lanes");
    let kit = crate::popovers::LaneOptions { kit_only: true, ..Default::default() };
    assert_eq!(drum_lanes_with(&scene, &rows, &kit).header.len(), 1, "Kit only leaves the drum");

    let mut layout = app.document().unwrap().lane_layout().cloned().unwrap_or_default();
    layout.collapsed_folders.insert(crate::lanes::OTHER_LANES_FOLDER.into());
    app.set_lane_layout(layout).unwrap();
    let folded = drum_lanes_with(&snapshot_scene(&app, true).unwrap(), &rows, &Default::default());
    assert_eq!((folded.header.len(), folded.rows.len(), folded.others), (2, 3, OtherLanes { count: 2, folded: true }), "folded, the label stays");
}

#[test]
fn drum_rows_expose_can_replace_for_non_slider_lanes_only() {
    let (_scratch, mut app) = open("native-drum-can-replace");
    let mut drums = DrumView::for_editor();
    load_kit(&mut app, &mut drums);
    let (lanes, _) = shown(&app, &drums);
    assert!(!lanes.rows.is_empty());
    assert!(lanes.rows.iter().all(|r| r.can_replace), "standard and custom drum rows must be replaceable");

    // A drum row whose member list includes a slider-body lane must stay non-replaceable.
    let mut scene = snapshot_scene(&app, true).unwrap();
    let primary = lanes.rows[0].scene_row;
    let slider_idx = (0..scene.lanes.len()).find(|&i| i != primary).expect("a second scene lane");
    scene.lanes[slider_idx].can_replace = false;
    let mixed = vec![dawsu_application::drum_view::DrumRowSnapshot {
        drum_row_index: Some(0),
        midi_note: Some(36),
        name: Some("Kick".into()),
        row: Some(primary),
        rows: vec![primary, slider_idx],
        color: None,
        standard_color: None,
        piece: None,
        strength: None,
    }];
    let mixed_lanes = drum_lanes_with(&scene, &mixed, &Default::default());
    assert!(!mixed_lanes.rows[0].can_replace, "merged drum row with a slider-body lane must not be replaceable");
}

/// Turning the Drums view off shows the lanes exactly as before it was on.
#[test]
fn turning_the_drums_view_off_shows_the_lanes_again() {
    let (_scratch, mut app) = open("native-drum-off");
    let mut drums = DrumView::for_editor();
    let (before, _) = shown(&app, &drums);
    load_kit(&mut app, &mut drums);
    let map = app.document().unwrap().path.clone();
    drums.open_or_toggle_and_sync(&mut app, &map, None, false).unwrap();
    let (after, rows) = shown(&app, &drums);
    assert!(rows.is_none());
    assert_eq!(after, before);
}

/// Draw on a drum row puts the hit on that drum's lane, and Undo takes it away.
#[test]
fn draw_on_a_drum_row_places_a_hit_on_its_lane() {
    let (_scratch, mut app) = open("native-drum-draw");
    let mut drums = DrumView::for_editor();
    load_kit(&mut app, &mut drums);
    let (lanes, _) = shown(&app, &drums);
    let visible: Vec<usize> = lanes
        .header
        .iter()
        .filter_map(|h| match h {
            HeaderRow::Lane(i) => Some(lanes.rows[*i].scene_row),
            _ => None,
        })
        .collect();
    let target = lanes.rows.iter().find(|r| !r.hits_ms.is_empty()).expect("a drum row with hits");
    let (row, before) = (target.scene_row, target.hits_ms.len());
    app.set_snap_options(false, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
    app.set_tool(ToolKind::Draw);
    let none = egui::Modifiers::NONE;
    crate::tools::pointer(&mut app, PointerPhase::Down, 3000.0, row as i32, (0.0, 0.0), false, 1, none, (&visible, &[]), None);
    crate::tools::pointer(&mut app, PointerPhase::Up, 3000.0, row as i32, (0.0, 0.0), false, 1, none, (&visible, &[]), None);
    drums.sync_on_document_open(&mut app);
    let count = |app: &Application, drums: &DrumView| shown(app, drums).0.rows.iter().find(|r| r.scene_row == row).map_or(0, |r| r.hits_ms.len());
    assert_eq!(count(&app, &drums), before + 1);
    let plain_has = |app: &Application| {
        let scene = snapshot_scene(app, true).unwrap();
        lanes_of(&scene).rows.iter().find(|r| r.scene_row == row).is_some_and(|r| r.hits_ms.contains(&3000.0))
    };
    assert!(plain_has(&app), "the hit is on the drum's own lane");
    app.command("undo");
    drums.sync_on_document_open(&mut app);
    assert_eq!(count(&app, &drums), before);
    assert!(!plain_has(&app));
}

// Recorded from the originals (lib/drumVst3.js, lib/drumMapEditor.js) run in Node, 2026-11-30. The
// note guess differs on purpose since 2026-12-24: it reads
// words and numbers apart ("Kick2"), takes any separator, and lets low, mid and floor win over a tom's number.
// A 128 note stays out of the Rust cases: a drum row's note is a u8 that the backend caps at 127.
const NOTES: [(&str, u8); 116] = [
    ("Kick", 36),
    ("kick 2", 36),
    ("BD", 36),
    ("Bass Drum", 36),
    ("bass-drum", 36),
    ("bassdrum", 36),
    ("Snare", 38),
    ("SD", 38),
    ("snare rim", 37),
    ("Rimshot", 37),
    ("Rim", 37),
    ("rim shot", 37),
    ("Cross Stick", 37),
    ("cross-stick", 37),
    ("crossstick", 37),
    ("cross.stick", 37),
    ("side stick", 37),
    ("Side-Stick", 37),
    ("Clap", 39),
    ("hand clap", 39),
    ("handclap", 39),
    ("Hi-Hat", 42),
    ("hihat", 42),
    ("hi hat", 42),
    ("HH", 42),
    ("CHH", 42),
    ("Closed Hat", 42),
    ("closed hi-hat", 42),
    ("Closed HH", 42),
    ("Open Hat", 46),
    ("open hi-hat", 46),
    ("OHH", 46),
    ("Hat Open", 46),
    ("HH open", 46),
    ("Pedal Hat", 44),
    ("pedal hh", 44),
    ("Hat Pedal", 44),
    ("hi-hat pedal", 44),
    ("hat", 42),
    ("hats", 39),
    ("High Tom", 50),
    ("Hi Tom", 50),
    ("Tom 1", 50),
    ("tom1", 50),
    ("Tom Hi", 50),
    ("Mid Tom", 47),
    ("Tom", 47),
    ("tom 2", 47),
    ("Low Tom", 45),
    ("Floor Tom", 45),
    ("Tom 3", 45),
    ("tom low", 45),
    ("Crash", 49),
    ("Crash 2", 49),
    ("China", 49),
    ("Splash", 49),
    ("Ride", 51),
    ("Ride Bell", 51),
    ("bell", 51),
    ("Cowbell", 39),
    ("Tambourine", 39),
    ("Shaker", 39),
    ("", 39),
    ("   ", 39),
    ("drum_hitnormal", 39),
    ("normal/hitclap", 39),
    ("soft_hitwhistle", 39),
    ("Kick/Snare", 36),
    ("snare_rim", 37),
    ("SNARE RIM", 37),
    ("Tom-Tom", 47),
    ("hi_tom", 50),
    ("floor_tom", 45),
    ("kickdrum", 39),
    ("kick-drum", 36),
    ("BD2", 36),
    ("sd1", 38),
    ("Kick2", 36),
    ("808Kick", 36),
    ("Tom3", 45),
    ("Floor Tom 1", 45),
    ("HiHat Open", 46),
    ("Bride", 39),
    ("SD3 Crash", 49),
    ("SD3 Tom 1", 50),
    ("Tom 3 v1", 45),
    ("Kit 1 Tom 3", 45),
    ("Mid Tom 1", 47),
    ("tom.mp3", 47),
    ("\u{30c9}\u{30e9}\u{30e0}kick", 36),
    ("Drum & Bass Snare", 38),
    ("Snare Stick Side", 38),
    ("ride cymbal", 51),
    ("crash cymbal", 49),
    ("hi-hat open", 46),
    ("closed", 39),
    ("open", 39),
    ("pedal", 39),
    ("Tom High", 50),
    ("tom hi", 50),
    ("tom floor", 45),
    ("mid", 39),
    ("Mid-Tom", 47),
    ("highhat", 39),
    ("hh closed", 42),
    ("hh pedal", 44),
    ("rim/clap", 37),
    ("x", 39),
    ("Stick", 39),
    ("cross\tstick", 37),
    ("side\u{a0}stick", 37),
    ("Kick\nHat", 36),
    ("\u{dc}berKick", 39),
    ("kick!", 36),
    ("(snare)", 38),
    ("[hat]", 42),
];
const LATENCY: [(u32, u32, &str); 1] = [(512, 48000, "10.7 ms")];
const LABELS: [(Option<u8>, &str); 10] = [
    (Some(0), "C-2 (0)"),
    (Some(1), "C#-2 (1)"),
    (Some(11), "B-2 (11)"),
    (Some(12), "C-1 (12)"),
    (Some(35), "B0 (35)"),
    (Some(36), "C1 (36)"),
    (Some(60), "C3 (60)"),
    (Some(69), "A3 (69)"),
    (Some(127), "G8 (127)"),
    (None, "Unassigned"),
];
const CHOKES: [(Option<u8>, &str); 5] = [(None, "None"), (Some(0), "None"), (Some(1), "A"), (Some(2), "B"), (Some(3), "None")];

#[test]
fn drum_helpers_match_the_js() {
    for (name, want) in NOTES {
        assert_eq!(drum_row_to_midi_note(name), want, "{name:?}");
    }
    for (frames, rate, want) in LATENCY {
        assert_eq!(format_host_latency(frames, rate), want, "{frames} {rate}");
    }
    for (note, want) in LABELS {
        assert_eq!(format_midi_note_label(note), want, "{note:?}");
    }
    for (group, want) in CHOKES {
        assert_eq!(format_choke_group(group), want, "{group:?}");
    }
    let names = ["Full kit, all 12 samples", "GGD Matt Garstka", "SD3 Default", "General MIDI", "Invasion", "Superior Drummer", "Yoge Expanded Kit"];
    assert_eq!(
        group_drum_presets(&names),
        (vec!["Full kit, all 12 samples", "General MIDI", "Yoge Expanded Kit"], vec!["GGD Matt Garstka", "SD3 Default", "Invasion", "Superior Drummer"])
    );
}

#[test]
fn same_drum_vst_matches_uid_or_path() {
    assert!(is_same_drum_vst("uid-ggd", "/p/ggd.vst3", "uid-ggd", "/other.vst3"));
    assert!(is_same_drum_vst("", "/p/ggd.vst3", "", "/p/ggd.vst3"));
    assert!(!is_same_drum_vst("uid-ggd", "/p/ggd.vst3", "uid-sd3", "/p/sd3.vst3"));
    assert!(!is_same_drum_vst("", "", "", ""));
}

type Harness = egui_kittest::Harness<'static, crate::Native>;

/// A copied map in Drums mode, with its first jobs settled.
fn drums_mode(scratch: &Scratch, file_name: &str) -> Harness {
    use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
    use egui_kittest::kittest::Queryable;
    let map_path = copy_fixture_map(scratch, "synthetic/custom-samples-and-edges.osu", file_name);
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, map_path);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "after entering Drums mode");
    assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled));
    harness
}

/// UX review M4: with no drum VST3 loaded, Test plays nothing, so it is off (with the reason
/// on hover) instead of a button that does nothing.
#[test]
fn kittest_test_is_off_without_a_drum_vst() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let scratch = Scratch::new("kittest-drum-editor-test-off");
    let mut harness = drums_mode(&scratch, "dawsu! - Test Off (Tests) [Test].osu");
    harness.state_mut().drum_ui.editor = true;
    harness.run_steps(3);
    let tests: Vec<_> = harness.query_all_by_label("▶ Test").collect();
    assert!(!tests.is_empty(), "the Drum Map Editor lists its rows");
    assert!(tests.iter().all(|t| t.accesskit_node().is_disabled()), "Test is off without a drum VST3");
}

/// UX review M7 and Q-REV-4: the instrument slot names the off state as Drum Map Setup's
/// Output does, and lists it once ("Custom Multi-Sampler" played the same samples).
#[test]
fn kittest_the_slot_names_the_lane_samples_once() {
    use egui_kittest::kittest::Queryable;
    let scratch = Scratch::new("kittest-drum-slot-lane-samples");
    let mut harness = drums_mode(&scratch, "dawsu! - Lane Samples (Tests) [Test].osu");
    harness.get_by_label_contains(&format!("{LANE_SAMPLES} ▾")).click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Custom Multi-Sampler").is_none(), "no second name for the lane samples");
    assert!(harness.query_by_label("dawsu! Stock Kit").is_none());
    assert_eq!(harness.query_all_by_label(LANE_SAMPLES).count(), 1, "the list has one Lane samples entry");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    harness.state_mut().drum_ui.setup = true;
    harness.run_steps(3);
    assert!(harness.query_by_value(LANE_SAMPLES).is_some() || harness.query_by_label(LANE_SAMPLES).is_some(), "Drum Map Setup's Output uses the same name");
}
