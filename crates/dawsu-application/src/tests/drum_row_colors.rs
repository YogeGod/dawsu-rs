//! Drum rows keep an instrument kind and a color: a row's own color is saved with the session,
//! reopens, and follows the instrument when another drum map or a rebuilt kit takes its place.

use super::*;
use crate::drum_view::{DrumMapAction, DrumView, RebuildKitGroup, RebuildKitItem, RebuildKitPreview, RebuildKitSource};
use dawsu_hitsounding::colors::drum_kind_color;
use dawsu_hitsounding::drums::DrumKind;

const MAP_TEXT: &str = "\
osu file format v14

[General]
Mode:0

[Metadata]
Artist:Test
Title:Drum colors
Version:Hard

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,3:0:0:0:
256,192,1500,1,8,1:1:0:0:
256,192,2000,1,2,2:2:0:0:
";

const FULL_KIT: &str = "Full kit, all 12 samples";

fn open_fixture(name: &str) -> (Scratch, PathBuf, Application, DrumView) {
    let scratch = Scratch::new(name);
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("Test - Drum colors (Me) [Hard].osu");
    std::fs::write(&map, MAP_TEXT).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map);
    let canonical = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    (scratch, canonical, app, drums)
}

fn reopen(scratch: &Scratch, map: &Path) -> (Application, DrumView) {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map.to_path_buf());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    (app, drums)
}

/// `(name, own color, standard color)` of every row of the active drum map.
fn colors(app: &Application, drums: &DrumView) -> Vec<(String, Option<String>, String)> {
    drums.build_view(app, true).unwrap().drum_view.rows.into_iter().map(|r| (r.name, r.color, r.standard_color)).collect()
}

fn row_index(app: &Application, drums: &DrumView, name: &str) -> usize {
    colors(app, drums).iter().position(|(n, ..)| n == name).unwrap_or_else(|| panic!("a row named {name}"))
}

fn own_color(app: &Application, drums: &DrumView, name: &str) -> Option<String> {
    colors(app, drums).into_iter().find(|(n, ..)| n == name).and_then(|(_, c, _)| c)
}

#[test]
fn a_rows_color_is_saved_with_the_session_and_reopens() {
    let (scratch, map, mut app, mut drums) = open_fixture("drum-colors-reopen");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: FULL_KIT.into() }).unwrap();
    let rows = colors(&app, &drums);
    let snare = rows.iter().find(|(n, ..)| n == "Snare").unwrap();
    assert_eq!((snare.1.as_deref(), snare.2.as_str()), (None, drum_kind_color(DrumKind::Snare)), "a new row shows its kind's standard color");

    let kick = row_index(&app, &drums, "Kick");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index: kick, color: Some("#12AB34".into()) }).unwrap();
    assert_eq!(own_color(&app, &drums, "Kick").as_deref(), Some("#12ab34"));
    assert!(app.saved_drum_map().0.is_some_and(|json| json.contains("\"Color\": \"#12ab34\"")), "the session file holds the color");
    assert!(drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index: kick, color: Some("red".into()) }).is_err());

    let (app2, drums2) = reopen(&scratch, &map);
    assert_eq!(own_color(&app2, &drums2, "Kick").as_deref(), Some("#12ab34"), "the color reopens");

    let (mut app3, mut drums3) = (app2, drums2);
    let kick = row_index(&app3, &drums3, "Kick");
    drums3.apply_action_and_sync(&mut app3, &map, DrumMapAction::SetRowColor { row_index: kick, color: None }).unwrap();
    let rows = colors(&app3, &drums3);
    let kick_row = rows.iter().find(|(n, ..)| n == "Kick").unwrap();
    assert_eq!((kick_row.1.as_deref(), kick_row.2.as_str()), (None, drum_kind_color(DrumKind::Kick)), "a cleared color shows the standard color");
}

#[test]
fn an_instrument_keeps_its_color_when_another_drum_map_is_chosen() {
    let (scratch, map, mut app, mut drums) = open_fixture("drum-colors-switch");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: FULL_KIT.into() }).unwrap();
    for (name, color) in [("Kick", "#111111"), ("Crash", "#222222"), ("Floor Tom", "#333333")] {
        let index = row_index(&app, &drums, name);
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index: index, color: Some(color.into()) }).unwrap();
    }

    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: "Kick and snare on claps".into() }).unwrap();
    assert_eq!(own_color(&app, &drums, "Kick").as_deref(), Some("#111111"), "the kick keeps its color in the new drum map");
    assert_eq!(own_color(&app, &drums, "Crash").as_deref(), Some("#222222"));
    assert_eq!(own_color(&app, &drums, "Snare"), None, "an instrument without its own color keeps the standard color");

    let (app2, drums2) = reopen(&scratch, &map);
    assert_eq!(own_color(&app2, &drums2, "Kick").as_deref(), Some("#111111"), "the carried color is saved and reopens");

    // Choosing a map by its id in the maps list carries the colors too.
    let (mut app2, mut drums2) = (app2, drums2);
    drums2.apply_action_and_sync(&mut app2, &map, DrumMapAction::SelectMap { id: format!("builtin:{FULL_KIT}") }).unwrap();
    assert_eq!(own_color(&app2, &drums2, "Kick").as_deref(), Some("#111111"));
    assert_eq!(own_color(&app2, &drums2, "Crash").as_deref(), Some("#222222"));

    // Loading the same built-in map again (fresh rows, the same ids) keeps the colors.
    drums2.apply_action_and_sync(&mut app2, &map, DrumMapAction::LoadBuiltin { name: FULL_KIT.into() }).unwrap();
    assert_eq!(own_color(&app2, &drums2, "Kick").as_deref(), Some("#111111"), "a reloaded map keeps the instrument's color");
}

#[test]
fn a_color_comes_back_after_a_drum_map_without_that_instrument() {
    let (_scratch, map, mut app, mut drums) = open_fixture("drum-colors-a-b-a");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: FULL_KIT.into() }).unwrap();
    let floor_tom = row_index(&app, &drums, "Floor Tom");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index: floor_tom, color: Some("#333333".into()) }).unwrap();

    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: "Kick and snare on claps".into() }).unwrap();
    assert!(colors(&app, &drums).iter().all(|(n, ..)| n != "Floor Tom"), "the other drum map has no floor tom");

    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: FULL_KIT.into() }).unwrap();
    assert_eq!(own_color(&app, &drums, "Floor Tom").as_deref(), Some("#333333"), "the floor tom's color comes back");

    // A cleared color stays cleared on the next switch.
    let floor_tom = row_index(&app, &drums, "Floor Tom");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index: floor_tom, color: None }).unwrap();
    assert_eq!(own_color(&app, &drums, "Floor Tom"), None, "clearing is not undone by the remembered color");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: "Kick and snare on claps".into() }).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: FULL_KIT.into() }).unwrap();
    assert_eq!(own_color(&app, &drums, "Floor Tom"), None, "a cleared color does not come back");
}

#[test]
fn a_color_in_a_user_drum_map_is_saved_in_its_library_file() {
    let (scratch, map, mut app, mut drums) = open_fixture("drum-colors-library");
    drums.ensure_initialized(&mut app, &map).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
    let custom_id = drums.build_view(&app, true).unwrap().drum_view.active_id;
    let snare = row_index(&app, &drums, "Acoustic Snare");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index: snare, color: Some("#778899".into()) }).unwrap();
    // Another map whose rows have other names, so nothing carries the color back.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: FULL_KIT.into() }).unwrap();
    drop(app);

    let (mut app2, mut drums2) = reopen(&scratch, &map);
    drums2.apply_action_and_sync(&mut app2, &map, DrumMapAction::SelectMap { id: custom_id }).unwrap();
    assert_eq!(own_color(&app2, &drums2, "Acoustic Snare").as_deref(), Some("#778899"), "the library file holds the color");
}

#[test]
fn a_rebuilt_kit_keeps_each_instruments_color() {
    let (_scratch, map, mut app, mut drums) = open_fixture("drum-colors-rebuild");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: FULL_KIT.into() }).unwrap();
    let kick = row_index(&app, &drums, "Kick");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index: kick, color: Some("#445566".into()) }).unwrap();

    let item = |id, name: &str, note| RebuildKitItem {
        id,
        display_name: name.into(),
        midi_note: note,
        is_choke: false,
        is_misc_snare: false,
        is_flex: false,
        included: true,
        default_included: true,
    };
    let preview = RebuildKitPreview {
        source: RebuildKitSource::Preset,
        plugin_name: "Test kit".into(),
        source_label: "Test kit".into(),
        suggested_preset_name: "Test kit".into(),
        groups: vec![RebuildKitGroup { name: "Kit".into(), items: vec![item(0, "Kick", 36), item(1, "Ride", 51)] }],
    };
    drums.build_from_rebuild_selection(&mut app, &map, &preview, "Rebuilt kit", false, Some(false)).unwrap();
    assert_eq!(own_color(&app, &drums, "Kick").as_deref(), Some("#445566"), "the rebuilt kick keeps its color");
    assert_eq!(own_color(&app, &drums, "Ride"), None);
    assert!(app.saved_drum_map().0.is_some_and(|json| json.contains("#445566")));
}

#[test]
fn an_old_session_drum_map_opens_with_standard_colors() {
    let (scratch, map, mut app, _) = open_fixture("drum-colors-old-session");
    // A session drum map as the app saved it before rows had a kind or a color.
    let old = r#"{"Id":"11111111-2222-4333-8444-555555555555","Name":"Old kit","Rows":[{"Id":"aaaaaaaa-0000-4000-8000-000000000001","Name":"Kick","LaneKey":"Skin|drum-hitnormal","SlotKey":null,"MidiNote":36},{"Id":"aaaaaaaa-0000-4000-8000-000000000002","Name":"Pedal Hi-Hat","LaneKey":null,"SlotKey":null,"MidiNote":44}],"Audio":[]}"#;
    app.set_saved_drum_map(Some(old.into()), Some(true));
    drop(app);
    let (app, drums) = reopen(&scratch, &map);
    let rows = colors(&app, &drums);
    assert_eq!(
        rows,
        [
            ("Kick".to_string(), None, drum_kind_color(DrumKind::Kick).to_string()),
            ("Pedal Hi-Hat".to_string(), None, drum_kind_color(DrumKind::PedalHat).to_string())
        ]
    );
}

/// Fix round 3: a lane color control on a Drums view lane sets and resets only the instrument's
/// color. The osu! lane color, which the Hitsounds view and the other drum rows on that osu! lane
/// show, stays.
#[test]
fn reset_on_a_drum_lane_leaves_the_osu_lane_color() {
    let (_scratch, map, mut app, mut drums) = open_fixture("drum-colors-lane-reset");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: FULL_KIT.into() }).unwrap();
    let scene = crate::view::snapshot_native_scene(&app).expect("a scene");
    let lane_keys: Vec<(String, String)> = scene.lanes.iter().map(|l| (l.key.clone(), l.source_key.clone())).collect();
    let drum_rows = drums.build_decorated_view(&app, Some((scene.lane_order.as_slice(), lane_keys.as_slice()))).and_then(|d| d.drum_rows).unwrap();
    let drum = drum_rows.iter().find(|r| r.drum_row_index.is_some() && r.row.is_some()).expect("a drum row with a Drums view lane");
    let members = if drum.rows.is_empty() { vec![drum.row.unwrap()] } else { drum.rows.clone() };
    let keys: Vec<String> = members.iter().map(|&m| scene.lanes[m].colour_key.clone()).collect();
    let osu_lane_color = |app: &Application| {
        let layout = app.document().and_then(|d| d.lane_layout()).cloned().unwrap_or_default();
        keys.iter().map(|k| layout.lane_colours.get(k).cloned()).collect::<Vec<_>>()
    };
    let name = drum.name.clone().unwrap();

    app.set_lanes_color(&keys, Some("#010203")).unwrap();
    let before = osu_lane_color(&app);
    assert!(before.iter().all(|c| c.as_deref() == Some("#010203")), "the osu! lane color is set: {before:?}");

    drums.set_lanes_color(&mut app, Some(&scene), &keys, Some("#abcdef")).unwrap();
    assert_eq!(own_color(&app, &drums, &name).as_deref(), Some("#abcdef"), "the pick is the instrument's color");
    assert_eq!(osu_lane_color(&app), before, "a pick leaves the osu! lane color");
    assert_eq!(drums.instrument_color_of_colour_keys(&app, Some(&scene), &keys), Some(Some("#abcdef".into())));

    drums.set_lanes_color(&mut app, Some(&scene), &keys, None).unwrap();
    assert_eq!(own_color(&app, &drums, &name), None, "Reset clears the instrument's color");
    assert_eq!(osu_lane_color(&app), before, "Reset leaves the osu! lane color (the Hitsounds view's)");
}
