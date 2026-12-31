use super::*;
use crate::smoke_tests::open_without_window;

pub(crate) fn opened(name: &str, objects: &str) -> (dawsu_test_support::Scratch, Application) {
    let scratch = dawsu_test_support::Scratch::new(name);
    let map = scratch.path("Artist - Song (Me) [Hard].osu");
    std::fs::write(
        &map,
        format!("osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n{objects}"),
    )
    .unwrap();
    let mut app = Application::with_data_root(scratch.path("data"));
    open_without_window(&mut app, map);
    (scratch, app)
}

fn shown(app: &Application) -> Vec<String> {
    let scene = dawsu_application::view::snapshot_scene(app, true).unwrap();
    lanes_with(&scene, &crate::popovers::LaneOptions::default()).rows.iter().map(|r| r.colour_key.clone()).collect()
}

/// Tauri `savedLaneRows`: a saved lane order (lane moves) orders the shown rows; without one
/// the rows keep the scene's order.
#[test]
fn a_saved_lane_order_orders_the_shown_lanes() {
    // Hitnormal and whistle at 1000 ms, a clap at 2000 ms.
    let (_scratch, mut app) = opened("native-lane-order", "256,192,1000,1,2,0:0:0:0:\n256,192,2000,1,8,0:0:0:0:\n");
    let before = shown(&app);
    assert!(before.len() >= 3, "{before:?}");
    let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
    layout.lane_order = vec![before[2].clone(), before[0].clone()];
    app.set_lane_layout(layout).unwrap();
    let after = shown(&app);
    let mut want = vec![before[2].clone(), before[0].clone()];
    want.extend(before.iter().filter(|k| **k != before[0] && **k != before[2]).cloned());
    assert_eq!(after, want);
}

/// Build 3 findings 73, 40: in default hitsound mode, a lane with hits that is not a skin lane
/// shows under the "Other lanes in this map" divider, even with its folder folded.
#[test]
fn default_mode_lists_other_lanes_with_hits_under_a_divider() {
    // An index-2 hitnormal at 1000 ms.
    let (_scratch, mut app) = opened("native-other-lanes-divider", "256,192,1000,1,0,0:0:2:0:\n");
    app.set_default_hitsound_mode(true);
    let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
    layout.collapsed_folders = ["normal".into()].into();
    app.set_lane_layout(layout).unwrap();
    let scene = dawsu_application::view::snapshot_scene(&app, true).unwrap();
    let lanes = lanes_with(&scene, &crate::popovers::LaneOptions::default());
    let divider = lanes.header.iter().position(|h| *h == HeaderRow::Divider).expect("the divider row");
    let below: Vec<&Row> = lanes.header[divider + 1..]
        .iter()
        .filter_map(|h| match h {
            HeaderRow::Lane(i) => Some(&lanes.rows[*i]),
            _ => None,
        })
        .collect();
    assert!(
        below.iter().any(|r| scene.lanes[r.scene_row].index == Some(2) && r.hits_ms.len() == 1),
        "the index-2 lane and its hit show under the divider: {:?}",
        below.iter().map(|r| &r.colour_key).collect::<Vec<_>>()
    );
}

/// `familyOrder` after `saved_order`: moving a main lane carries its numbered layers with it.
#[test]
fn a_saved_lane_order_keeps_numbered_layers_under_their_main_lane() {
    let scratch = dawsu_test_support::Scratch::new("native-lane-order-layers");
    let defaults = scratch.path("skin");
    std::fs::create_dir_all(&defaults).unwrap();
    let tone = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    std::fs::write(defaults.join("normal-hitclap.wav"), tone).unwrap();
    let map = scratch.path("Artist - Song (Me) [Hard].osu");
    std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:\n256,192,2000,1,8,0:0:0:0:\n").unwrap();
    let mut app = Application::with_data_root(scratch.path("data"));
    app.update_preferences(|p| p.default_samples = defaults);
    open_without_window(&mut app, map);
    let scene = dawsu_application::view::snapshot_scene(&app, true).unwrap();
    let clap_row = scene.lanes.iter().position(|l| l.colour_key == "Skin|normal-hitclap").unwrap();
    app.set_error(None);
    app.set_active_lane(clap_row);
    app.command("addNumberedLayer");
    assert!(app.error().is_none(), "{:?}", app.error());
    let before = shown(&app);
    let clap_idx = before.iter().position(|k| k == "Skin|normal-hitclap").unwrap();
    assert_eq!(before.get(clap_idx + 1).map(String::as_str), Some("Standard|normal-hitclap2.wav"));

    let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
    layout.lane_order = vec!["Skin|normal-hitclap".into(), "Skin|normal-hitnormal".into()];
    app.set_lane_layout(layout).unwrap();
    let after = shown(&app);
    assert_eq!(after.first().map(String::as_str), Some("Skin|normal-hitclap"));
    assert_eq!(after.get(1).map(String::as_str), Some("Standard|normal-hitclap2.wav"));
    assert_eq!(after.get(2).map(String::as_str), Some("Skin|normal-hitnormal"));
}

/// Gap 1b: a Select right-drag sweeps multiple hits, and Undo restores them.
#[test]
fn select_right_click_off_centre_erases_with_undo_and_right_drag_sweeps() {
    use dawsu_application::PointerPhase::{Down, Move, Up};
    let (_scratch, mut app) = opened("native-select-right-snap", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
    let lanes_data = super::lanes(&app);
    let row = lanes_data.rows[0].scene_row;
    let scope = [row];
    app.set_tool(dawsu_editor::tools::ToolKind::Select);
    let none = egui::Modifiers::NONE;
    let reach = crate::timeline_paint::hit_reach_ms(app.row_height(), 5.);
    let down_ms = grid_hit_ms(&lanes_data, 1020.0, &scope, reach, Down, dawsu_editor::tools::ToolKind::Select, true);
    let move_ms = grid_hit_ms(&lanes_data, 2020.0, &scope, reach, Move, dawsu_editor::tools::ToolKind::Select, true);
    let up_ms = grid_hit_ms(&lanes_data, 2020.0, &scope, reach, Up, dawsu_editor::tools::ToolKind::Select, true);
    assert_eq!((down_ms, move_ms), (1000.0, 2000.0));
    crate::tools::pointer(&mut app, Down, down_ms, row as i32, (0.0, 0.0), true, 1, none, (&scope, &[]), None);
    crate::tools::pointer(&mut app, Move, move_ms, row as i32, (0.0, 0.0), true, 1, none, (&scope, &[]), None);
    crate::tools::pointer(&mut app, Up, up_ms, row as i32, (0.0, 0.0), true, 1, none, (&scope, &[]), None);
    assert!(super::lanes(&app).rows.is_empty());
    app.command("undo");
    assert_eq!(super::lanes(&app).rows[0].hits_ms, [1000.0, 2000.0]);
}

/// Drives `timeline::show` end-to-end: a same-frame right-click 20 ms off a hit on the grid
/// emits both Down and Up (`right = true`), erases the hit, and leaves no open stroke; a
/// header right-click emits only `Action::LaneMenu`, and dragging from the grid onto the
/// header never opens the menu.
#[test]
fn same_frame_grid_right_click_erases_and_header_right_click_opens_menu_only() {
    let (_scratch, mut app) = opened("native-timeline-right-click", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
    app.set_tool(dawsu_editor::tools::ToolKind::Select);
    let mut view = View { start_ms: 0.0, ms_per_px: 5.0, ..View::default() };
    let mut skin = crate::skin::Skin::default();
    let ctx = egui::Context::default();
    let frame = |events| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0))), events, ..Default::default() };
    let run_frame = |app: &Application, view: &mut View, skin: &mut crate::skin::Skin, events| {
        let scene = dawsu_application::view::snapshot_scene(app, true).unwrap();
        let lanes_data = lanes_with(&scene, &crate::popovers::LaneOptions::default());
        let song_data = song(app);
        let mut actions = Vec::new();
        ctx.run_ui(frame(events), |ui| {
            actions = show(ui, app, &lanes_data, &song_data, view, 0.0, None, skin);
        })
        .textures_delta
        .clear();
        actions
    };
    let apply_pointers = |app: &mut Application, actions: &[Action]| {
        for action in actions {
            if let Action::Pointer { phase, ms, row, x, y, right, clicks, visible_rows, value, volume_lanes } = action {
                crate::tools::pointer(app, *phase, *ms, *row, (*x, *y), *right, *clicks, egui::Modifiers::NONE, (visible_rows, volume_lanes), *value);
            }
        }
    };

    let _ = run_frame(&app, &mut view, &mut skin, vec![egui::Event::PointerMoved(Pos2::new(400.0, 200.0))]);
    assert!(!view.header_rects.is_empty());
    let (lane_idx, header_rect) = view.header_rects[0];
    let grid_pos = Pos2::new(header_rect.right() + view.x_of(1020.0), header_rect.center().y);
    let header_pos = header_rect.center();

    // No intermediate frame between starting the erase and releasing on the next hit.
    let end = Pos2::new(header_rect.right() + view.x_of(2020.0), grid_pos.y);
    for (pos, pressed) in [(grid_pos, true), (end, false)] {
        let events = vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE },
        ];
        let actions = run_frame(&app, &mut view, &mut skin, events);
        apply_pointers(&mut app, &actions);
    }
    assert!(!app.is_stroke_open());
    assert!(super::lanes(&app).rows.is_empty(), "release frame missed the second hit");
    app.command("undo");
    assert_eq!(super::lanes(&app).rows[0].hits_ms, [1000.0, 2000.0]);

    let actions = run_frame(
        &app,
        &mut view,
        &mut skin,
        vec![
            egui::Event::PointerMoved(grid_pos),
            egui::Event::PointerButton { pos: grid_pos, button: egui::PointerButton::Secondary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos: grid_pos, button: egui::PointerButton::Secondary, pressed: false, modifiers: egui::Modifiers::NONE },
        ],
    );
    assert!(!view.pressing);
    assert!(!actions.iter().any(|a| matches!(a, Action::LaneMenu { .. })));
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, Action::Pointer { phase: dawsu_application::PointerPhase::Down, ms, right: true, .. } if (*ms - 1000.0).abs() < 1e-6))
    );
    assert!(actions.iter().any(|a| matches!(a, Action::Pointer { phase: dawsu_application::PointerPhase::Up, right: true, .. })));
    apply_pointers(&mut app, &actions);
    assert!(!app.is_stroke_open());
    assert_eq!(super::lanes(&app).rows[0].hits_ms, [2000.0]);

    let actions = run_frame(
        &app,
        &mut view,
        &mut skin,
        vec![
            egui::Event::PointerMoved(header_pos),
            egui::Event::PointerButton { pos: header_pos, button: egui::PointerButton::Secondary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos: header_pos, button: egui::PointerButton::Secondary, pressed: false, modifiers: egui::Modifiers::NONE },
        ],
    );
    assert!(actions.iter().any(|a| matches!(a, Action::LaneMenu { row, .. } if *row == lane_idx)));
    assert!(!actions.iter().any(|a| matches!(a, Action::Pointer { .. })));
    assert_eq!(super::lanes(&app).rows[0].hits_ms, [2000.0]);

    let drag_down = run_frame(
        &app,
        &mut view,
        &mut skin,
        vec![
            egui::Event::PointerMoved(grid_pos),
            egui::Event::PointerButton { pos: grid_pos, button: egui::PointerButton::Secondary, pressed: true, modifiers: egui::Modifiers::NONE },
        ],
    );
    apply_pointers(&mut app, &drag_down);
    let drag_up = run_frame(
        &app,
        &mut view,
        &mut skin,
        vec![
            egui::Event::PointerMoved(header_pos),
            egui::Event::PointerButton { pos: header_pos, button: egui::PointerButton::Secondary, pressed: false, modifiers: egui::Modifiers::NONE },
        ],
    );
    apply_pointers(&mut app, &drag_up);
    assert!(!drag_up.iter().any(|a| matches!(a, Action::LaneMenu { .. })), "right-drag from grid onto header must not open lane menu");
    assert!(!view.pressing);
    assert!(!app.is_stroke_open());
}

/// Renders one frame and returns its actions plus every bookmark pin (5-point accent flag) drawn.
fn pins_frame(app: &Application, view: &mut View, ctx: &egui::Context, events: Vec<egui::Event>) -> (Vec<Action>, Vec<Rect>) {
    let mut skin = crate::skin::Skin::default();
    let frame = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0))), events, ..Default::default() };
    let mut actions = Vec::new();
    let mut output = ctx.run_ui(frame, |ui| actions = show(ui, app, &lanes(app), &song(app), view, 0.0, None, &mut skin));
    output.textures_delta.clear();
    let accent = crate::theme::palette().accent;
    let pins = output
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Path(path) if path.closed && path.points.len() == 5 && path.fill == accent => Some(c.shape.visual_bounding_rect()),
            _ => None,
        })
        .collect();
    (actions, pins)
}

/// FIX-08: a press on a bookmark's ruler pin seeks to the bookmark's exact time, unsnapped.
#[test]
fn bookmark_pin_click_seeks() {
    // `pins_frame` compares against the process-global palette: a smoke test switching the
    // scheme mid-test would hide the pin (F-201).
    let _palette = crate::smoke_tests::palette_lock();
    let (_scratch, mut app) = opened("native-bookmark-pin-seek", "256,192,1000,1,0,0:0:0:0:\n256,192,3000,1,0,0:0:0:0:\n");
    app.add_bookmark_at(1037.0, None).expect("bookmark inside the map");
    let ctx = egui::Context::default();
    let mut view = View { start_ms: 0.0, ms_per_px: 5.0, ..View::default() };
    let (_, pins) = pins_frame(&app, &mut view, &ctx, vec![egui::Event::PointerMoved(Pos2::new(400.0, 300.0))]);
    assert_eq!(pins.len(), 1, "one pin for one bookmark");
    let at = pins[0].center();
    assert!((at.x - (view.drop_geom.time_left + view.x_of(1037.0))).abs() <= 1.0, "pin sits on the bookmark's time");
    let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
    let _ = pins_frame(&app, &mut view, &ctx, vec![egui::Event::PointerMoved(at)]);
    let (actions, _) = pins_frame(&app, &mut view, &ctx, vec![press]);
    let seeks: Vec<f64> = actions.iter().filter_map(|a| if let Action::Seek(ms) = a { Some(*ms) } else { None }).collect();
    assert_eq!(seeks, [1037.0], "exactly one seek, to the bookmark, not snapped to the grid");
    assert!(!view.ruler_scrubbing, "a pin press does not start a ruler scrub");
    app.seek_timeline(seeks[0]);
    assert_eq!(app.position_ms(), 1037.0);
}

/// FIX-08: a map without bookmarks draws no pins.
#[test]
fn no_bookmarks_draws_no_pins() {
    let (_scratch, app) = opened("native-bookmark-none", "256,192,1000,1,0,0:0:0:0:\n");
    let mut view = View { start_ms: 0.0, ms_per_px: 5.0, ..View::default() };
    let (_, pins) = pins_frame(&app, &mut view, &egui::Context::default(), Vec::new());
    assert!(pins.is_empty());
}

/// Horizontal zoom leaves the diamond at its lane size, still clipped out of the header.
#[test]
fn zoomed_hit_diamonds_stay_clipped_at_the_lane_header() {
    let (_scratch, app) = opened("native-zoomed-hit-clip", "256,192,1000,1,0,0:0:0:0:\n");
    let ctx = egui::Context::default();
    let mut view = View { start_ms: 1000.0, ms_per_px: 1.0, ..View::default() };
    let mut skin = crate::skin::Skin::default();
    let frame = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0))), ..Default::default() };
    let mut output = ctx.run_ui(frame, |ui| {
        show(ui, &app, &lanes(&app), &song(&app), &mut view, 0.0, None, &mut skin);
    });
    output.textures_delta.clear();
    let time_left = view.drop_geom.time_left;
    let fills = output
        .shapes
        .iter()
        .find(|clipped| {
            let egui::Shape::Mesh(mesh) = &clipped.shape else { return false };
            mesh.vertices.first().is_some_and(|v| v.color == egui::Color32::BLACK && (v.pos.x - time_left).abs() <= 0.5)
        })
        .expect("the hit's diamond fill at the lane's left edge");
    let egui::Shape::Mesh(mesh) = &fills.shape else { unreachable!() };
    assert_eq!(mesh.vertices[1].pos.x - mesh.vertices[0].pos.x, 10.0, "zoomed-in diamond keeps the standard radius");
    assert_eq!(fills.clip_rect.left(), time_left, "the diamond must stay out of the lane header");
}

/// Tauri `timeline.js` grid pointer: a right press, or a Select/Erase/Mute/Ramp press, lands on
/// the lane's nearest hit within its reach; drags snap only for the right button, Erase and Mute.
#[test]
fn grid_presses_land_on_the_nearest_hit_within_the_diamond_and_padding() {
    use dawsu_application::PointerPhase::{Down, Move, Up};
    use dawsu_editor::tools::ToolKind::{Draw, Erase, Select};
    let (_scratch, app) = opened("native-grid-snap", "256,192,1000,1,0,0:0:0:0:\n");
    let lanes = super::lanes(&app);
    let scope = [lanes.rows[0].scene_row];
    let reach = crate::timeline_paint::hit_reach_ms(app.row_height(), 1.);
    assert_eq!(grid_hit_ms(&lanes, 1011.0, &scope, reach, Down, Select, false), 1000.0);
    let reach = crate::timeline_paint::hit_reach_ms(app.row_height(), 5.);
    assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Down, Select, false), 1000.0);
    assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Down, Draw, true), 1000.0, "right press");
    assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Down, Draw, false), 1020.0, "Draw places where pressed");
    assert_eq!(grid_hit_ms(&lanes, 1060.0, &scope, reach, Down, Select, false), 1060.0, "at the 12 px limit");
    assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Move, Select, false), 1020.0, "Select drags box");
    assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Move, Erase, false), 1000.0);
    assert_eq!(grid_hit_ms(&lanes, 1020.0, &scope, reach, Up, Select, true), 1020.0);
    assert_eq!(grid_hit_ms(&lanes, 1020.0, &[], reach, Down, Select, true), 1020.0, "no lane, no snap");
}

/// `familyMains`: lane 1 is the main lane, else the first lane 0; no family, no main.
#[test]
fn a_family_s_main_lane_is_its_lane_1_else_its_first_lane_0() {
    let mains = family_mains(&[
        (Some("clap"), Some(0)),
        (Some("clap"), Some(2)),
        (Some("clap"), Some(1)),
        (None, Some(1)),
        (Some("finish"), Some(0)),
        (Some("finish"), Some(0)),
        (Some("whistle"), Some(3)),
    ]);
    assert_eq!(mains, vec![("clap".to_string(), 2), ("finish".to_string(), 4)]);
}

/// Tauri's drum-vst3 test: a routed lane shows the tag lit, a bypassed one dim, any other none
/// (no note, or no instrument loaded).
#[test]
fn the_vst_tag_is_lit_when_routed_dim_when_bypassed() {
    assert_eq!(vst_tag(Some(true), Some(false)), Some(true));
    assert_eq!(vst_tag(Some(false), Some(true)), Some(false));
    assert_eq!(vst_tag(Some(false), Some(false)), None);
    assert_eq!(vst_tag(None, None), None);
}
use dawsu_test_support::Scratch;

#[test]
fn a_time_and_its_x_round_trip_and_zoom_keeps_the_time_under_the_pointer() {
    let mut view = View { start_ms: 1000.0, ms_per_px: 4.0, ..View::default() };
    assert_eq!(view.x_of(1400.0), 100.0);
    assert_eq!(view.ms_of(100.0), 1400.0);
    view.zoom_at(100.0, 0.5, 200.0);
    assert_eq!(view.ms_per_px, 2.0);
    assert_eq!(view.ms_of(100.0), 1400.0, "the time under the pointer stays put");
    view.zoom_at(0.0, 1e9, 200.0);
    assert_eq!(view.ms_per_px, 200.0, "zoom is clamped");
    view.zoom_at(0.0, 1e9, View::zoom_out_cap(9000.0, 1000.0));
    assert_eq!(view.ms_per_px, 10.0, "zoom out stops once -1000 ms..9000 ms fills 1000 px");
    // FIX-05: a 30-minute song still fits 1000 px, past the old 200 ms/px limit.
    let cap = View::zoom_out_cap(1_800_000.0, 1000.0);
    view.zoom_at(0.0, 1e9, cap);
    assert_eq!(view.ms_per_px, cap, "zoom out reaches the song-end cap");
    view.zoom_at(0.0, 0.99, cap);
    assert!(view.ms_per_px > 1000.0, "a small step from the fit stays near it, at {}", view.ms_per_px);
}

#[test]
fn panning_stops_at_the_lead_in_and_at_the_song_end() {
    let mut view = View { start_ms: 80_000.0, ms_per_px: 10.0, ..View::default() };
    view.clamp_start(60_000.0, 1000.0);
    assert_eq!(view.start_ms, 50_000.0, "the song end sits at the right edge");
    view.start_ms = -5000.0;
    view.clamp_start(60_000.0, 1000.0);
    assert_eq!(view.start_ms, MIN_START_MS, "the lead-in is the left limit");
    // A view wider than the song keeps its start and never panics.
    view.start_ms = 0.0;
    view.clamp_start(5000.0, 1000.0);
    assert_eq!(view.start_ms, 0.0);
}

#[test]
fn rows_list_the_lanes_with_hits_and_their_times() {
    let (scratch, app) = open_test_map("native-rows");
    assert!(lanes(&Application::with_data_root(scratch.path("other"))).rows.is_empty(), "no map open: no rows");
    let Lanes { rows, header, .. } = lanes(&app);
    let names: Vec<(&str, &str, LaneIcon)> = rows.iter().map(|r| (r.name.as_str(), r.set.as_str(), r.icon)).collect();
    assert_eq!(names, [("Normal", "Normal · skin", LaneIcon::Normal), ("Whistle", "Normal · skin", LaneIcon::Whistle)], "{rows:?}");
    assert_eq!(rows[0].caption, None, "skin sample has no file caption");
    assert_eq!(rows[0].hits_ms, [1000.0, 1500.0]);
    assert_eq!(rows[1].hits_ms, [1000.0]);
    assert_eq!(header, [HeaderRow::Folder { group: "normal".into(), count: 2 }, HeaderRow::Lane(0), HeaderRow::Lane(1)]);
}

#[test]
fn lane_rows_populate_sample_caption() {
    let scratch = Scratch::new("native-lane-caption-icons");
    let tone = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    std::fs::write(scratch.path("soft-hitclap.wav"), tone).unwrap();
    let map = scratch.path("Artist - Song (Me) [Hard].osu");
    std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,2,1,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n").unwrap();
    let mut app = Application::with_data_root(scratch.path("data"));
    open_without_window(&mut app, map);
    let rows = lanes(&app).rows;
    let clap = rows.iter().find(|r| r.name == "Clap").expect("Clap lane present");
    assert_eq!(clap.icon, LaneIcon::Clap);
    assert_eq!(clap.caption.as_deref(), Some("soft-hitclap.wav"));
}

/// A whistle object at 1000 ms (hitnormal + hitwhistle) and a plain one at 1500 ms.
fn open_test_map(name: &str) -> (Scratch, Application) {
    opened(name, "256,192,1000,1,2,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n")
}

#[test]
fn the_song_row_has_the_objects_and_the_overview_every_moment() {
    let (_scratch, app) = open_test_map("native-song");
    let song = song(&app);
    assert_eq!(song.objects, [("circle", 1000.0), ("circle", 1500.0)]);
    assert_eq!(song.moments, [(1000.0, 100), (1500.0, 100)]);
    assert!(song.duration_ms >= 1500.0);
}

/// A click on the overview finds the time where that dot is drawn; the header cell finds none.
#[test]
fn an_overview_click_maps_like_its_dots() {
    assert_eq!(overview_time(100.0, 180.0, 600.0, 1000.0), None);
    assert_eq!(overview_time(180.0, 180.0, 600.0, 1000.0), Some(0.0));
    assert_eq!(overview_time(480.0, 180.0, 600.0, 1000.0), Some(500.0));
    assert_eq!(overview_time(800.0, 180.0, 600.0, 1000.0), Some(1000.0));
    assert_eq!(overview_time(480.0, 180.0, 600.0, 0.0), None);
}

/// The three bands of `overviewVolumeHex` (ui/src/editor/canvas.js), at their edges.
#[test]
fn overview_dots_take_the_js_volume_bands() {
    use egui::Color32;
    let (pink, purple, blue) = (Color32::from_rgb(0xff, 0x6b, 0x81), Color32::from_rgb(0xb3, 0x88, 0xff), Color32::from_rgb(0x64, 0xb5, 0xf6));
    for (volume, colour) in [(100, pink), (75, pink), (74, purple), (45, purple), (44, blue), (5, blue), (0, blue)] {
        assert_eq!(overview_colour(volume), colour, "volume {volume}");
    }
}

/// `overviewLaneDots`: lanes take rows in the order they first sound, one dot per row and
/// column; `overviewBins`: each object counted once, at its first point.
#[test]
fn overview_dots_and_bins_follow_the_js() {
    let moments = vec![(0.0, 100, vec![7]), (10.0, 50, vec![7, 3]), (990.0, 30, vec![3]), (2000.0, 100, vec![7])];
    // Lane 7 sounds first: row 0; lane 3 row 1. The two hits of lane 7 in column 0 are one dot;
    // the moment past the song's end draws nothing.
    assert_eq!(overview_dots(&moments, 1000.0, 10), vec![(0, 0, 2, 100), (0, 1, 2, 50), (9, 1, 2, 30)]);
    assert_eq!(overview_dots(&moments, 1000.0, 0), Vec::new());
    let points = [("circle", 0.0, 0), ("head", 500.0, 1), ("tail", 900.0, 1), ("circle", 501.0, 2)];
    assert_eq!(overview_bins(&points, 1000.0), vec![(0, 0.65), (150, 1.0)]);
}

/// End to end on a map: a volume click 15 ms beside the active lane's bar snaps onto it and
/// changes only that lane's hit; where the active lane has no hit, nothing changes.
#[test]
fn a_volume_click_edits_only_the_shown_lane() {
    let (_scratch, mut app) = open_test_map("native-volume-scope");
    let lanes = super::lanes(&app);
    let (normal, whistle) = (lanes.rows[0].scene_row, lanes.rows[1].scene_row);
    app.set_active_lane(normal);
    let lanes = super::lanes(&app);
    let scope = volume_rows(&lanes, normal);
    assert_eq!(scope, vec![normal]);
    // 15 ms off at 0.2 px/ms (10 px is 50 ms): the press lands on the hit at 1000 ms.
    let at = nearest_hit_ms(&lanes, 1015.0, &scope, 10.0 * 5.0).unwrap_or(1015.0);
    assert_eq!(at, 1000.0);
    assert!(app.set_moment_volume_at_scoped(at, 40, Some(&scope)));
    let lanes = super::lanes(&app);
    assert_eq!((lanes.rows[0].volumes[0], lanes.rows[1].volumes[0]), (Some(40), Some(100)), "the whistle keeps its volume");
    // The whistle lane active: it has no hit at 1500, so a click there changes nothing.
    app.set_active_lane(whistle);
    let scope = volume_rows(&super::lanes(&app), whistle);
    assert_eq!(nearest_hit_ms(&super::lanes(&app), 1500.0, &scope, 50.0), None);
    assert!(!app.set_moment_volume_at_scoped(1500.0, 40, Some(&scope)));
    assert_eq!(super::lanes(&app).rows[0].volumes[1], Some(100));
    // Without the snap, the raw time misses: the backend looks only 5 ms around it.
    assert!(!app.set_moment_volume_at_scoped(1015.0, 20, Some(&[normal])));
    assert!(on_volume_press(true, false) && !on_volume_press(true, true) && !on_volume_press(false, false));
}

/// `visibleVolumeLanes`: the active lane's bars; a selected hit shows its lanes' bars instead.
/// At a moment the active lane's hit is the bar, another shown volume a tick.
#[test]
fn the_volume_panel_shows_the_active_or_selected_lanes() {
    let lane = |scene_row: usize, hits: &[(f64, i32, bool)]| Row {
        scene_row,
        key: String::new(),
        members: vec![scene_row],
        keys: Vec::new(),
        colour_key: String::new(),
        member_colour_keys: Vec::new(),
        colour: None,
        name: String::new(),
        caption: None,
        set: String::new(),
        icon: LaneIcon::File,
        group: None,
        muted: false,
        solo: false,
        family: None,
        family_head: false,
        layer: false,
        can_add_layer: false,
        remove: None,
        can_replace: false,
        default_name: String::new(),
        hit_count: 0,
        source_key: String::new(),
        vst: None,
        gains: hits.iter().map(|h| h.1).collect(),
        on_object: vec![false; hits.len()],
        hits_ms: hits.iter().map(|h| h.0).collect(),
        volumes: hits.iter().map(|h| Some(h.1)).collect(),
        selected: hits.iter().map(|h| h.2).collect(),
        hit_colors: vec![None; hits.len()],
        piece: None,
    };
    let bar = |ms: f64, volume: i32, selected: bool, others: Vec<i32>| VolumeBar { ms, volume, selected, others, color: None };
    let mut lanes = Lanes { rows: vec![lane(0, &[(0.0, 80, false), (100.0, 60, false)]), lane(1, &[(0.0, 50, false)])], ..Lanes::default() };
    assert_eq!(volume_bars(&lanes, 0), vec![bar(0.0, 80, false, vec![]), bar(100.0, 60, false, vec![])]);
    assert_eq!(volume_bars(&lanes, 5), Vec::new());
    // Clicks and strokes edit the shown lanes: the active one, even with no row of its own.
    assert_eq!((volume_rows(&lanes, 0), volume_rows(&lanes, 5)), (vec![0], vec![5]));
    lanes.rows[1].selected = vec![true];
    assert_eq!(volume_bars(&lanes, 0), vec![bar(0.0, 50, true, vec![])]);
    assert_eq!(volume_rows(&lanes, 0), vec![1]);
    lanes.rows[0].selected = vec![true, false];
    assert_eq!(volume_bars(&lanes, 0), vec![bar(0.0, 80, true, vec![50]), bar(100.0, 60, false, vec![])]);
    assert_eq!(volume_rows(&lanes, 0), vec![0, 1]);
    // Tauri's pointer scale, `(height - y) / (height - 3)`: 3 px from the top is 100, the bottom the floor of 5.
    assert_eq!((volume_at(3.0, 0.0, 103.0), volume_at(53.0, 0.0, 103.0), volume_at(103.0, 0.0, 103.0)), (100, 50, 5));
}

#[test]
fn lane_rows_maps_hits_by_scene_row_with_reordered_and_hidden_lanes() {
    let (_scratch, app) = opened("native-lane-rows-index", "256,192,1000,1,2,0:0:0:0:\n256,192,2000,1,8,0:0:0:0:\n");
    let mut scene = dawsu_application::view::snapshot_native_scene(&app).expect("native scene");
    // Keep only the clap and whistle rows in reversed order (dropping hitnormal row 0).
    let clap_row = scene.lanes.iter().position(|l| l.colour_key == "Skin|normal-hitclap").unwrap();
    let whistle_row = scene.lanes.iter().position(|l| l.colour_key == "Skin|normal-hitwhistle").unwrap();
    scene.lane_order = vec![clap_row, whistle_row];

    let rows = lane_rows(&scene, true);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].scene_row, clap_row);
    assert_eq!(rows[0].hits_ms, vec![2000.0]);
    assert_eq!(rows[1].scene_row, whistle_row);
    assert_eq!(rows[1].hits_ms, vec![1000.0]);

    // Also confirm RenderCache keeps node_radii and overview_bins across clear_cache().
    let mut view = View::default();
    let mut skin = crate::skin::Skin::default();
    let lanes_data = lanes_with(&scene, &crate::popovers::LaneOptions::default());
    let song_data = song(&app);
    let ctx = egui::Context::default();
    let raw = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0))), ..Default::default() };
    ctx.run_ui(raw(), |ui| {
        let _ = show(ui, &app, &lanes_data, &song_data, &mut view, 0.0, None, &mut skin);
    })
    .textures_delta
    .clear();
    assert!(view.cache.node_radii.is_some());
    assert!(view.cache.overview_bins.is_some());
    view.clear_cache();
    assert!(view.cache.node_radii.is_some(), "clear_cache must preserve document-generation-keyed node_radii");
    assert!(view.cache.overview_bins.is_some(), "clear_cache must preserve document-generation-keyed overview_bins");
}

#[test]
fn node_radii_and_overview_bins_invalidate_when_song_points_grow_within_same_doc_gen() {
    let (_scratch, mut app) = opened("native-hs-points-growth", "256,192,1000,1,2,0:0:0:0:\n");
    app.set_hs_mode(true);
    let doc_gen = app.document_generation();

    let scene = dawsu_application::view::snapshot_native_scene(&app).expect("native scene");
    let lanes_data = lanes_with(&scene, &crate::popovers::LaneOptions::default());
    let mut song_before = song(&app);
    song_before.duration_ms = 60_000.0;
    assert_eq!(song_before.points.len(), 1);

    let mut view = View::default();
    let mut skin = crate::skin::Skin::default();
    let ctx = egui::Context::default();
    let raw = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0))), ..Default::default() };
    ctx.run_ui(raw(), |ui| {
        let _ = show(ui, &app, &lanes_data, &song_before, &mut view, 0.0, None, &mut skin);
    })
    .textures_delta
    .clear();
    let bins_before = view.cache.overview_bins.as_ref().unwrap().4.clone();

    // Draw a new HS hit at an empty time (same document_generation and same audio duration),
    // then rebuild Song as happens when async song/stem waveform arrives.
    assert!(app.toggle_step_hit(0, 20_000.0));
    assert_eq!(app.document_generation(), doc_gen);
    let mut song_after = song(&app);
    song_after.duration_ms = 60_000.0;
    assert_eq!(song_after.points.len(), 2, "HS mode adds a point for the drawn hit");

    view.clear_cache();
    ctx.run_ui(raw(), |ui| {
        let _ = show(ui, &app, &lanes_data, &song_after, &mut view, 0.0, None, &mut skin);
    })
    .textures_delta
    .clear();
    assert_eq!(view.cache.node_radii.as_ref().unwrap().4.len(), 2);
    assert_ne!(view.cache.overview_bins.as_ref().unwrap().4, bins_before, "overview_bins must update when song.points changes at same duration");
}
