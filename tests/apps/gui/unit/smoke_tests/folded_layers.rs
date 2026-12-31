//! Folded layers, the volume field, dropped files and the drum guides.

use super::*;
use crate::timeline_paint::drum_guides::Guides;
use dawsu_application::DrumGuidePreferences;
use dawsu_editor::tools::ToolKind;

type H = Harness<'static, Native>;

/// A lane and its layer, folded, with one hit at 3000 ms that only the layer has. Returns their scene rows.
fn folded_layer(name: &str) -> (Scratch, H, usize, usize) {
    let scratch = Scratch::new(name);
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    let native = h.state_mut();
    let head = native.lanes.rows.iter().find(|row| row.family.is_some() && row.can_add_layer).expect("a lane that takes layers").scene_row;
    native.app.set_active_lane(head);
    native.app.command("addNumberedLayer");
    h.run_steps(3);
    let native = h.state_mut();
    let layer = native.lanes.rows.iter().find(|row| row.layer).expect("the new layer").clone();
    let main = native.lanes.rows.iter().find(|row| row.family_head && row.family == layer.family).expect("its main lane").scene_row;
    assert_eq!(native.app.paint_hits_on_lane(layer.scene_row, 3000.0, 3000.0), 1);
    native.edit_layout(|layout| assert!(layout.collapsed_families.insert(layer.family.clone().unwrap())));
    (native.view.start_ms, native.view.ms_per_px) = (2000.0, 3.0);
    h.run_steps(3);
    assert_eq!(lanes_with_a_hit(&h, 3000.0), [layer.scene_row], "only the layer has the hit");
    (scratch, h, main, layer.scene_row)
}

/// The scene rows of the lanes with a hit at `ms`.
fn lanes_with_a_hit(h: &H, ms: f64) -> Vec<usize> {
    let composer = &h.state().app.document().unwrap().composer;
    let moments = composer.hitsounds().moments();
    let has_hit = |row: &usize| moments.iter().any(|m| (m.time().ms() - ms).abs() < 1.0 && m.has_hit(&composer.lanes[*row]));
    (0..composer.lanes.len()).filter(has_hit).collect()
}

/// The header of the lane at `scene_row`.
fn header(h: &H, scene_row: usize) -> egui::Rect {
    let native = h.state();
    native.view.header_rects.iter().find(|(row, _)| native.lanes.rows[*row].scene_row == scene_row).expect("the lane is on the screen").1
}

#[test]
fn the_mouse_reaches_a_hit_of_a_folded_layer() {
    let (_s, mut h, main, layer) = folded_layer("folded-layer-mouse");
    let y = header(&h, main).center().y;
    let at = |h: &H, ms: f64| egui::pos2(h.state().view.drop_geom.time_left + h.state().view.x_of(ms), y);

    h.state_mut().app.set_tool(ToolKind::Select);
    let (from, to) = (at(&h, 2700.0), at(&h, 3300.0));
    drag(&mut h, egui::PointerButton::Primary, from, to);
    assert_eq!(selection_count(h.state()), 1, "a box around the row selects the hit");

    let (from, to) = (at(&h, 3000.0), at(&h, 3500.0));
    drag(&mut h, egui::PointerButton::Primary, from, to);
    assert_eq!((lanes_with_a_hit(&h, 3000.0), lanes_with_a_hit(&h, 3500.0)), (vec![], vec![layer]), "dragged in time, the hit stays in its layer");

    h.state_mut().app.set_tool(ToolKind::Erase);
    let hit = at(&h, 3500.0);
    click_at(&mut h, hit, 1);
    assert!(lanes_with_a_hit(&h, 3500.0).is_empty(), "Erase takes the hit away");
}

#[test]
fn m_on_a_folded_row_mutes_its_layers_too() {
    let (_s, mut h, main, layer) = folded_layer("folded-layer-mute");
    let rect = header(&h, main);
    let row = h.state().lanes.rows.iter().find(|row| row.scene_row == main).unwrap();
    let mute = crate::timeline::header_layout::header_slots(rect.left(), rect.right(), row).mute;
    click_at(&mut h, egui::pos2(mute + 8.0, rect.center().y), 1);
    let lanes = &h.state().scene.as_ref().unwrap().lanes;
    assert_eq!([main, layer].map(|row| lanes[row].muted), [true, true], "the main lane and its layer");
}

#[test]
fn the_inspector_names_the_folded_layer_that_its_buttons_change() {
    let (_s, mut h, _, layer) = folded_layer("folded-layer-inspector");
    h.state_mut().app.set_active_lane(layer);
    h.run_steps(3);
    let presets = h.get_by_role_and_label(egui::accesskit::Role::Button, "Track presets").rect().center();
    let name = h.state().scene.as_ref().unwrap().lanes[layer].name.clone();
    assert!(h.query_all_by_label(&name).any(|title| (title.rect().center().y - presets.y).abs() < 12.0), "the title is not {name}");
    click_at(&mut h, presets, 1);
    h.run_steps(3);
    let edit = h.get_by_role_and_label(egui::accesskit::Role::Button, "Edit sample…").rect().center();
    click_at(&mut h, edit, 1);
    let app = &h.state().app;
    let lane = |row: usize| app.document().unwrap().composer.lanes[row].clone();
    assert_eq!(app.sample_editor_target_lane(), Some(&lane(layer)), "{:?}", app.error());
}

#[test]
fn enter_in_the_volume_field_sets_every_selected_hit() {
    let scratch = Scratch::new("volume-field-enter");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    let normal = h.state().lanes.rows.iter().find(|row| row.hits_ms == [1000.0, 1500.0]).expect("the hitnormal lane").scene_row;
    let volumes = |h: &H| h.state().lanes.rows.iter().find(|row| row.scene_row == normal).unwrap().gains.clone();
    let app = &mut h.state_mut().app;
    app.select_box(1400.0, 1600.0, &[normal], false, None);
    app.selection_volume(50, false);
    app.select_box(900.0, 1600.0, &[normal], false, None);
    h.run_steps(2);
    assert_eq!(volumes(&h), [70, 50]);

    let time = h.get_by_label("00:01.000 (2 hits)").rect();
    let on_the_line = |rect: egui::Rect| rect.left() > time.right() && (rect.center().y - time.center().y).abs() < 10.0;
    let field = h.query_all_by_role(egui::accesskit::Role::SpinButton).find(|node| on_the_line(node.rect())).expect("the Vol field");
    assert_eq!(field.accesskit_node().numeric_value(), Some(70.0));
    field.click();
    h.run_steps(2);
    replace_focused_text(&mut h, "70");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(volumes(&h), [70, 70], "both hits get the typed volume");
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(3);
    assert_eq!(volumes(&h), [70, 50], "one Undo takes it back");
}

#[test]
fn drum_guides_stand_under_their_markers_when_the_last_hit_is_near_the_end() {
    let scratch = Scratch::new("drum-guide-end");
    let mut song = vec![0i16; 480_000];
    for (i, sample) in song[432_000..434_000].iter_mut().enumerate() {
        *sample = ((i as f32 * 0.012).sin() * 20_000.0) as i16;
    }
    fs::write(scratch.path("song.wav"), dawsu_test_support::wav16(48_000, 1, &song)).unwrap();
    let map = scratch.path("guide.osu");
    let osu =
        "osu file format v14\n[General]\nAudioFilename: song.wav\nMode: 0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,9500,1,0,0:0:0:0:\n";
    fs::write(&map, osu).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let look = DrumGuidePreferences { extend: true, ..Default::default() };
    app.set_drum_guides(look);
    let mut h = build_harness_for(app, DEFAULT_SIZE);
    open_copied_map(&mut h, map);
    step_until(&mut h, Duration::from_secs(15), |n| n.app.active_wave_levels().is_some());
    (h.state_mut().view.start_ms, h.state_mut().view.ms_per_px) = (8000.0, 5.0);
    h.run_steps(3);

    let native = h.state();
    let (scale, hits) = native.view.cache.wave_mipmap.as_ref().unwrap().3.guide_lines(native.app.active_wave_levels().unwrap().duration_ms);
    let x = |ms: f64| native.view.drop_geom.time_left + native.view.x_of(ms + native.app.song_offset());
    let markers: Vec<f32> = hits.iter().map(|t| x((t.bin as f64 + 0.5) * scale + t.correction_ms)).collect();
    let colors = [0, 1, 2].map(|drum| Guides::read(&h.ctx).color(drum).gamma_multiply(look.contrast));
    let guide = |clipped: &egui::epaint::ClippedShape| match &clipped.shape {
        egui::Shape::LineSegment { points, stroke } if colors.contains(&stroke.color) => Some(points[0].x),
        _ => None,
    };
    let guides: Vec<f32> = h.output().shapes.iter().filter_map(guide).collect();
    assert!(!guides.is_empty(), "the drum at 9 s has a guide");
    assert!(guides.iter().all(|at| markers.iter().any(|marker| (at - marker).abs() < 1.5)), "guides at {guides:?}, markers at {markers:?}");
}
