use super::*;
use crate::timeline::tests::opened;
use dawsu_test_support::Scratch;

/// The ▾ tooltip names no key: tapping 4 picks Erase, not the overflow menu.
#[test]
fn the_more_tools_tooltip_names_no_key() {
    assert_eq!(more_tools_tip(None), "More tools");
    assert_eq!(more_tools_tip(Some("Ramp")), "Ramp, More tools");
}

fn hits_on(app: &Application, row: usize) -> Vec<f64> {
    crate::timeline::lanes(app).rows.into_iter().find(|r| r.scene_row == row).map(|r| r.hits_ms).unwrap_or_default()
}

/// The pointer reaches the editor's own tools: Draw places a hit where the lane is pressed, on
/// the snap grid, and Erase takes it away again.
/// The Ramp tool in the volume lane ramps every hit between the press and the release.
#[test]
fn a_ramp_in_the_volume_lane_ramps_the_hits_between() {
    let (_scratch, mut app) = opened("native-ramp", "256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
    app.set_tool(ToolKind::Ramp);
    let none = egui::Modifiers::NONE;
    let rows = [crate::timeline::lanes(&app).rows[0].scene_row];
    pointer(&mut app, PointerPhase::Down, 1000.0, -1, (0.0, 0.0), false, 1, none, (&rows, &[]), Some(100.0));
    pointer(&mut app, PointerPhase::Move, 2000.0, -1, (0.0, 0.0), false, 1, none, (&rows, &[]), Some(20.0));
    pointer(&mut app, PointerPhase::Up, 2000.0, -1, (0.0, 0.0), false, 1, none, (&rows, &[]), Some(20.0));
    assert_eq!(crate::timeline::lanes(&app).rows[0].volumes, [Some(100), Some(60), Some(20)]);
}

/// Select + right-click on a hit erases it (Tauri; user decision 2026-12-01), as the native
/// timeline sends it: the press carries the right button, the release does not.
#[test]
fn select_right_click_on_a_hit_erases_it() {
    let (_scratch, mut app) = opened("native-select-right", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
    let row = crate::timeline::lanes(&app).rows[0].scene_row;
    app.set_tool(ToolKind::Select);
    let none = egui::Modifiers::NONE;
    pointer(&mut app, PointerPhase::Down, 1000.0, row as i32, (0.0, 0.0), true, 1, none, (&[row], &[]), None);
    pointer(&mut app, PointerPhase::Up, 1000.0, row as i32, (0.0, 0.0), false, 1, none, (&[row], &[]), None);
    assert_eq!(hits_on(&app, row), [2000.0], "exact time");
}

#[test]
fn the_pills_are_every_tool_with_the_keymaps_keys() {
    let scratch = Scratch::new("native-pills");
    let app = Application::with_data_root(scratch.path("data"));
    let names: Vec<&str> = pills().iter().map(|(_, name)| *name).collect();
    assert_eq!(names, ["Select", "Grab", "Range", "Draw", "Erase", "Mute", "Ramp"]);
    let draw = app.shortcuts().into_iter().find(|(id, _, _)| *id == ToolKind::Draw.command().id).unwrap();
    assert_eq!(draw.2.first().map(String::as_str), Some("2"), "the DAW preset's Draw key");
}

#[test]
fn draw_places_a_snapped_hit_and_erase_removes_it() {
    let (_scratch, mut app) = opened("native-tools", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
    let row = crate::timeline::lanes(&app).rows[0].scene_row;
    assert_eq!(hits_on(&app, row), [1000.0, 2000.0]);
    app.set_snap_options(true, 1, 4, SnapMode::Grid);
    app.set_tool(ToolKind::Draw);
    let none = egui::Modifiers::NONE;
    // 1490 ms snaps to the 1/4 grid line at 1500 ms (125 ms steps at 120 BPM).
    pointer(&mut app, PointerPhase::Down, 1490.0, row as i32, (0.0, 0.0), false, 1, none, (&[row], &[]), None);
    pointer(&mut app, PointerPhase::Up, 1490.0, row as i32, (0.0, 0.0), false, 1, none, (&[row], &[]), None);
    assert_eq!(hits_on(&app, row), [1000.0, 1500.0, 2000.0]);
    app.set_tool(ToolKind::Erase);
    pointer(&mut app, PointerPhase::Down, 1500.0, row as i32, (0.0, 0.0), false, 1, none, (&[row], &[]), None);
    pointer(&mut app, PointerPhase::Up, 1500.0, row as i32, (0.0, 0.0), false, 1, none, (&[row], &[]), None);
    assert_eq!(hits_on(&app, row), [1000.0, 2000.0]);

    // The volume lane: a click sets the moment's volume (MomentVolume), and Undo restores it.
    assert!(app.set_moment_volume_at_scoped(2000.0, 40, None));
    let volume_at_2000 = |app: &Application| crate::timeline::lanes(app).rows[0].volumes[1];
    assert_eq!(volume_at_2000(&app), Some(40));
    app.command("undo");
    assert_eq!(volume_at_2000(&app), Some(100));
}
