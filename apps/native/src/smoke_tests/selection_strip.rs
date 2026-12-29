//! The strip above the timeline: its name and volume belong to the selected hits, whatever else
//! plays at that time.

use super::{CTRL, build_harness, copy_synthetic_multi_diff, open_copied_map, replace_focused_text, settle_jobs, step_until};
use crate::Native;
use dawsu_application::SelectionVolumeScope;
use dawsu_test_support::Scratch;
use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::Duration;

type H = Harness<'static, Native>;

/// A clap at 1000 ms (40%) over osu!'s normal sound at 70%, and that normal sound at 1500 ms (75%).
fn setup(name: &str) -> (Scratch, H, usize, usize) {
    let scratch = Scratch::new(name);
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    // dawsu! still looks for the map's song. When that ends it draws the lanes again from the map,
    // which takes back what a test writes into the picture.
    step_until(&mut h, Duration::from_secs(10), |n| !n.app.has_active_background_jobs());
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    let scene = h.state().scene.as_ref().unwrap();
    let row = |family: &str| scene.lanes.iter().position(|l| l.family.as_deref() == Some(family) && l.hit_count > 0).unwrap();
    let (normal, clap) = (row("soft-hitnormal"), row("soft-hitclap"));
    assert!(h.state_mut().app.set_moment_volume_at_scoped(1000., 40, Some(&[clap])));
    h.run_steps(2);
    (scratch, h, normal, clap)
}

fn select(h: &mut H, from: f64, to: f64, row: usize) {
    h.state_mut().app.select_box(from, to, &[row], false, None);
    h.run_steps(3);
}

fn shown(h: &H) -> String {
    h.get_by_role_and_label(Role::SpinButton, "Hit volume").accesskit_node().value().expect("a value")
}

fn volume(h: &H, ms: f64, row: usize) -> i32 {
    let document = h.state().app.document().unwrap();
    let lane = &document.composer.lanes[row];
    document.composer.hitsounds().moments().iter().find(|m| m.time().ms() == ms).unwrap().hit_volume(lane)
}

fn type_volume(h: &mut H, text: &str) {
    h.get_by_role_and_label(Role::SpinButton, "Hit volume").click();
    h.run_steps(3);
    replace_focused_text(h, text);
    h.run_steps(1);
}

fn enter(h: &mut H) {
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

#[test]
fn inspector_exposes_lane_scope_and_can_return_to_every_selected_hit() {
    let (_s, mut h, normal, clap) = setup("inspector-lane-scope");
    let app = &mut h.state_mut().app;
    let lanes = app.document().unwrap().composer.lanes.clone();
    app.select_lane(&[lanes[clap].clone()], dawsu_application::lane_selection::LaneClick::Plain, &lanes);
    app.set_selection_volume_scope(SelectionVolumeScope::SelectedLanes(app.selected_lane_slots())).unwrap();
    app.select_box(900., 1100., &[normal, clap], false, None);
    h.run_steps(4);
    let name = &h.state().lanes.rows.iter().find(|r| r.scene_row == clap).unwrap().name;
    let scope = h.get_by_label(&format!("Volume on {name}")).rect();
    let field = h.get_by_role_and_label(Role::TextInput, "Hit volume").rect();
    assert!(scope.bottom() <= field.top(), "show which lane changes before the first volume control");
    // The explicit scope still works when Batch Volume is collapsed.
    h.get_by_role_and_label(Role::Button, "+5").click();
    h.run_steps(3);
    assert_eq!((volume(&h, 1000., normal), volume(&h, 1000., clap)), (70, 45));
    h.get_by_label("Use selected hits").click();
    h.run_steps(3);
    assert_eq!(h.state().app.selection_volume_scope_str(), "hits");
    assert!(h.query_by_label("Use selected hits").is_none());
    h.get_by_role_and_label(Role::TextInput, "Hit volume").click();
    h.run_steps(3);
    replace_focused_text(&mut h, "40");
    h.key_press_modifiers(CTRL, egui::Key::Enter);
    h.run_steps(3);
    assert_eq!((volume(&h, 1000., normal), volume(&h, 1000., clap)), (40, 40));
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(3);
    assert_eq!((volume(&h, 1000., normal), volume(&h, 1000., clap)), (70, 45));
}

#[test]
fn inspector_shows_all_lanes_even_when_batch_volume_is_closed() {
    let (_s, mut h, normal, clap) = setup("inspector-all-lanes");
    select(&mut h, 900., 1100., clap);
    h.state_mut().app.set_selection_volume_scope(SelectionVolumeScope::AllLanes).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label("Volume on all lanes").is_some());
    h.get_by_label("Use selected hits").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "+5").click();
    h.run_steps(3);
    assert_eq!((volume(&h, 1000., normal), volume(&h, 1000., clap)), (70, 45));
}

#[test]
fn the_strip_shows_and_changes_the_selected_hit_not_the_first_layer() {
    let (_s, mut h, normal, clap) = setup("strip-selected-hit");
    select(&mut h, 900., 1100., clap);
    assert_eq!(shown(&h), "40%");
    select(&mut h, 900., 1100., normal);
    assert_eq!(shown(&h), "70%");
    select(&mut h, 900., 1100., clap);
    // The Inspector works on all lanes. The strip does not.
    h.state_mut().app.set_selection_volume_scope(SelectionVolumeScope::AllLanes).unwrap();
    h.run_steps(2);
    type_volume(&mut h, "55");
    enter(&mut h);
    assert_eq!((volume(&h, 1000., clap), volume(&h, 1000., normal)), (55, 70));
    assert_eq!(shown(&h), "55%");
}

#[test]
fn different_volumes_read_mixed_until_one_is_entered() {
    let (_s, mut h, normal, _) = setup("strip-mixed");
    select(&mut h, 900., 1600., normal);
    assert_eq!(shown(&h), "Mixed");
    let both = |h: &H| (volume(h, 1000., normal), volume(h, 1500., normal));
    let before = both(&h);
    assert_eq!(before, (70, 75));
    h.get_by_role_and_label(Role::SpinButton, "Hit volume").click();
    h.run_steps(3);
    enter(&mut h);
    assert_eq!(both(&h), before, "Enter without a number changes nothing");
    // The lowest volume, typed on purpose, counts too.
    type_volume(&mut h, "70");
    enter(&mut h);
    assert_eq!(both(&h), (70, 70));
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(3);
    assert_eq!(both(&h), before, "one step");
}

#[test]
fn incomplete_volume_text_does_not_apply_the_last_parseable_digit() {
    let (_s, mut h, normal, _) = setup("strip-incomplete");
    select(&mut h, 900., 1600., normal);
    let before = h.state().app.document().unwrap().composer.history.version();
    for unfinished in ["", "4x"] {
        type_volume(&mut h, "4");
        replace_focused_text(&mut h, unfinished);
        h.run_steps(2);
        enter(&mut h);
        assert_eq!((volume(&h, 1000., normal), volume(&h, 1500., normal)), (70, 75), "entered {unfinished:?}");
        assert_eq!(h.state().app.document().unwrap().composer.history.version(), before);
        assert_eq!(shown(&h), "Mixed");
    }
}

#[test]
fn hover_distinguishes_file_playback_from_the_source_hit_volume() {
    let (_s, mut h, normal, clap) = setup("hover-file-volume");
    let n = h.state_mut();
    let scene = n.scene.as_mut().unwrap();
    scene.lanes[normal].rendered = true;
    n.lanes = crate::timeline::lanes_of(scene);
    h.run_steps(3);
    for (row, label) in [(clap, "Volume 40%"), (normal, "File playback 70%")] {
        let n = h.state();
        let (_, header) = n.view.header_rects.iter().find(|(i, _)| n.lanes.rows[*i].scene_row == row).unwrap();
        let at = egui::pos2(header.right() + n.view.x_of(1000.), header.center().y);
        h.hover_at(at);
        h.run_steps(40);
        assert!(h.query_by_label_contains(label).is_some(), "{label} at {at:?}");
    }
}

#[test]
fn a_rendered_hit_explains_the_level_before_hovering() {
    let (_s, mut h, normal, _) = setup("strip-file-volume");
    select(&mut h, 900., 1100., normal);
    let scene = h.state_mut().scene.as_mut().unwrap();
    scene.selection.as_mut().unwrap().rendered = true;
    scene.lanes[normal].rendered = true;
    h.step();
    assert!(h.state().scene.as_ref().unwrap().selection.as_ref().unwrap().rendered);
    let note = h.get_by_label("Source volumes are already mixed in");
    assert!(note.rect().right() <= h.ctx.content_rect().right());
    assert_eq!(h.get_by_role_and_label(Role::SpinButton, "File playback").accesskit_node().value().as_deref(), Some("70%"));
}

#[test]
fn insert_volume_shows_auto_until_the_mapper_sets_a_number() {
    let (_s, mut h, _, _) = setup("insert-auto");
    h.state_mut().app.set_insert_volume(100);
    h.state_mut().app.set_insert_volume_match(true);
    h.run_steps(3);
    let display = |h: &H| h.get_by_role_and_label(Role::SpinButton, "Insert volume").accesskit_node().value().unwrap();
    assert_eq!(display(&h), "Auto");
    h.get_by_role_and_label(Role::SpinButton, "Insert volume").click();
    h.run_steps(3);
    replace_focused_text(&mut h, "100");
    enter(&mut h);
    assert_eq!(display(&h), "100%");
    assert!(!h.state().scene.as_ref().unwrap().insert_volume_match);
}

#[test]
fn a_number_typed_for_one_hit_never_reaches_another() {
    let (_s, mut h, normal, clap) = setup("strip-stale");
    let now = |h: &H| (volume(h, 1000., clap), volume(h, 1000., normal));
    select(&mut h, 900., 1100., clap);
    type_volume(&mut h, "90");
    // One hit at the same time, as before.
    select(&mut h, 900., 1100., normal);
    assert_eq!(shown(&h), "70%");
    enter(&mut h);
    assert_eq!(now(&h), (40, 70));

    // The Inspector's field, between two hits that also have the same volume.
    assert!(h.state_mut().app.set_moment_volume_at_scoped(1000., 70, Some(&[clap])));
    select(&mut h, 900., 1100., clap);
    h.get_by_role_and_label(Role::TextInput, "Hit volume").click();
    h.run_steps(2);
    replace_focused_text(&mut h, "90");
    h.run_steps(1);
    select(&mut h, 900., 1100., normal);
    enter(&mut h);
    assert_eq!(now(&h), (70, 70));

    // Leaving the field with Escape drops the number.
    type_volume(&mut h, "20");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert_eq!(now(&h), (70, 70));
}

#[test]
fn a_drum_name_does_not_hide_the_osu_sound() {
    let (_s, mut h, normal, _) = setup("strip-drum-name");
    h.get_by_label("Drums").click();
    h.run_steps(3);
    settle_jobs(&mut h, "Drums");
    h.run_steps(3);
    select(&mut h, 900., 1100., normal);
    let n = h.state();
    let row = n.lanes.rows.iter().find(|r| r.names(normal)).expect("the row of the normal sound");
    let tip = row.caption.clone().unwrap_or_default();
    assert!(tip.starts_with("Soft") && tip.contains("Normal"), "{:?}: {tip}", row.name);
    assert!(h.query_by_label("Skin · Normal").is_some(), "the strip names the osu! sound under {:?}", row.name);
}
