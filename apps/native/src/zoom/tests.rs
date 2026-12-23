//! One test for each way a zoom starts, ends or turns around. The clock is egui's, which these
//! tests move frame by frame.

use super::*;
use crate::overview_screen::Screen;
use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, step_until};
use dawsu_test_support::Scratch;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(20);

/// The song list with one recent mapset unfolded, and motion on.
fn list(scratch: &Scratch) -> (Harness<'static, Native>, PathBuf) {
    list_in(scratch, vec2(1280.0, 800.0))
}

fn list_in(scratch: &Scratch, size: egui::Vec2) -> (Harness<'static, Native>, PathBuf) {
    let (hitsounds, _) = copy_synthetic_multi_diff(scratch);
    let mut harness = build_harness_with_size(scratch, size);
    harness.ctx.all_styles_mut(|style| style.animation_time = 0.1);
    harness.state_mut().app.update_preferences(|p| p.recent = vec![hitsounds.clone()]);
    step_until(&mut harness, WAIT, |n| n.start.open_rect().is_some() && !n.app.mapset_peeks_in_flight() && !n.app.listed_song().loading);
    harness.run_steps(30);
    (harness, hitsounds)
}

fn way(native: &Native) -> &'static str {
    match native.zoom.as_ref().map(|z| &z.way) {
        None => "none",
        Some(Way::In { began: false, .. }) => "asked",
        Some(Way::In { .. }) => "in",
        Some(Way::Fade { .. }) => "fade",
        Some(Way::Out) => "out",
        Some(Way::Editor { .. }) => "editor",
    }
}

fn open(harness: &mut Harness<'_, Native>, path: &Path) {
    let ctx = harness.ctx.clone();
    harness.state_mut().open_from_list(&ctx, path.to_path_buf());
    harness.step();
}

/// Into the Overview, to the end.
fn go_in(harness: &mut Harness<'_, Native>, path: &Path) {
    open(harness, path);
    step_until(harness, WAIT, |n| n.zoom.is_none() && n.app.document().is_some());
}

#[test]
fn a_mapset_zooms_into_its_overview_and_back() {
    let scratch = Scratch::new("zoom-in-out");
    let (mut harness, map) = list(&scratch);
    harness.get_by_label(crate::start::OPEN).click();
    harness.run_steps(2);
    assert_eq!(way(harness.state()), "in");
    assert!(harness.state().start.home, "the list is still there under the picture");
    step_until(&mut harness, WAIT, |n| way(n) == "fade");
    assert!(!harness.state().start.home && harness.state().overview.screen == Screen::Overview);
    step_until(&mut harness, WAIT, |n| n.zoom.is_none());
    assert_eq!(harness.state().app.document().unwrap().path.file_name(), map.file_name());
    // It asks for no more frames of its own.
    harness.run_steps(40);
    assert_eq!(way(harness.state()), "none");

    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert_eq!(way(harness.state()), "out");
    assert!(harness.state().start.home);
    step_until(&mut harness, WAIT, |n| n.zoom.is_none());
    harness.run_steps(3);
    assert!(harness.query_by_label(crate::start::OPEN).is_some(), "the song is unfolded in the list");
}

#[test]
fn keys_and_clicks_do_nothing_while_it_zooms() {
    let scratch = Scratch::new("zoom-keys");
    let (mut harness, map) = list(&scratch);
    open(&mut harness, &map);
    harness.step();
    assert_eq!(way(harness.state()), "in");
    harness.key_press(egui::Key::Space);
    let at = harness.get_by_label(crate::start::OPEN).rect().center();
    harness.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
    }
    harness.run_steps(3);
    let native = harness.state();
    assert!(!native.app.is_playing() && !native.app.listed_song().listening, "Space plays nothing");
    step_until(&mut harness, WAIT, |n| n.zoom.is_none());
    assert!(harness.state().app.document().is_some() && !harness.state().app.has_pending_open(), "one open, not two");
}

#[test]
fn cancel_at_unsaved_changes_stays_in_the_list() {
    let scratch = Scratch::new("zoom-cancel");
    let (mut harness, map) = list(&scratch);
    go_in(&mut harness, &map);
    harness.state_mut().app.command("selectAll");
    harness.state_mut().app.command("delete");
    assert!(harness.state().app.is_dirty());
    let ctx = harness.ctx.clone();
    harness.state_mut().go_to_songs(&ctx);
    step_until(&mut harness, WAIT, |n| n.zoom.is_none());
    harness.run_steps(10);
    let other = map.with_file_name("dawsu! - Journey (Tests) [Hard].osu");
    open(&mut harness, &other);
    harness.run_steps(5);
    assert_eq!(way(harness.state()), "asked", "nothing moves before the answer");
    harness.state_mut().app.clear_pending_open();
    harness.run_steps(8);
    assert_eq!(way(harness.state()), "none");
    assert!(harness.state().start.home && harness.state().app.is_dirty());
}

#[test]
fn an_open_that_fails_goes_back_to_the_list() {
    let scratch = Scratch::new("zoom-fail");
    let (mut harness, map) = list(&scratch);
    // Gone between the look at the folder and the click.
    std::fs::remove_file(&map).unwrap();
    open(&mut harness, &map);
    step_until(&mut harness, WAIT, |n| way(n) == "out" || n.zoom.is_none());
    step_until(&mut harness, WAIT, |n| n.zoom.is_none());
    harness.run_steps(3);
    assert!(harness.state().app.document().is_none());
    assert!(harness.state().app.error().is_some(), "the error shows");
}

#[test]
fn busy_says_so_and_nothing_moves() {
    let scratch = Scratch::new("zoom-busy");
    let (mut harness, map) = list(&scratch);
    let other = map.with_file_name("dawsu! - Journey (Tests) [Hard].osu");
    harness.state_mut().app.request_open(other);
    assert!(harness.state().app.is_busy());
    let ctx = harness.ctx.clone();
    harness.state_mut().open_from_list(&ctx, map);
    assert_eq!(way(harness.state()), "none");
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("Wait for the current job to finish").is_some());
}

#[test]
fn reduced_motion_goes_straight_there() {
    let scratch = Scratch::new("zoom-still");
    let (mut harness, map) = list(&scratch);
    harness.state_mut().app.update_preferences(|p| p.reduced_motion = true);
    open(&mut harness, &map);
    assert_eq!(way(harness.state()), "none");
    step_until(&mut harness, WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
    harness.run_steps(2);
    assert!(harness.state().overview.screen == Screen::Overview && !harness.state().start.home);
    let ctx = harness.ctx.clone();
    harness.state_mut().go_to_songs(&ctx);
    assert_eq!(way(harness.state()), "none");
}

#[test]
fn diamonds_arrive_where_the_editor_draws_them() {
    let scratch = Scratch::new("zoom-editor");
    // High enough for every lane: one that is scrolled out of sight fades instead.
    let (mut harness, map) = list_in(&scratch, vec2(1280.0, 1100.0));
    go_in(&mut harness, &map);
    harness.run_steps(10);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert_eq!(way(harness.state()), "editor");
    let native = harness.state();
    let Some(Way::Editor { diff, row, mapping, .. }) = native.zoom.as_ref().map(|z| &z.way) else { unreachable!() };
    let to = editor_place(&native.app, &native.view, &native.lanes, diff);
    let travels = scene::travels(diff, *row, mapping, &to);
    assert!(!travels.is_empty(), "{} hits", diff.hits.len());
    let known = &native.app.document().unwrap().composer.lanes;
    let geom = &native.view.drop_geom;
    assert!(
        travels.iter().all(|t| t.arrives),
        "every lane of this map shows in the editor: {:?} of {:?} in {known:?}, {:?} from {}, {} each",
        to.middles,
        diff.sounds.lanes,
        geom.outer,
        geom.rows_top,
        geom.row_h
    );
    // Compared with the editor's own hits: the same times on the same lanes.
    let mut own: Vec<(f32, f32)> = Vec::new();
    for (slot, header) in native.lanes.header.iter().enumerate() {
        if let crate::lanes::HeaderRow::Lane(i) = header {
            let y = geom.rows_top + (slot as f32 + 0.5) * geom.row_h;
            own.extend(native.lanes.rows[*i].hits_ms.iter().map(|ms| (geom.time_left + ((ms - native.view.start_ms) / native.view.ms_per_px) as f32, y)));
        }
    }
    for travel in &travels {
        let near = own.iter().any(|(x, y)| (x - travel.to.x).abs() < 1.0 && (y - travel.to.y).abs() < 1.0);
        assert!(near, "{travel:?} has no hit of the editor under it");
    }
    step_until(&mut harness, WAIT, |n| n.zoom.is_none());
    assert!(harness.state().overview.is_editor());
}

#[test]
fn a_click_reaches_the_editor_while_the_picture_fades() {
    let scratch = Scratch::new("zoom-editor-click");
    let (mut harness, map) = list(&scratch);
    go_in(&mut harness, &map);
    harness.run_steps(10);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert_eq!(way(harness.state()), "editor");
    let geom = harness.state().view.drop_geom;
    // The lower half of the ruler moves the playhead.
    let ruler = egui::pos2(geom.time_left + 300.0, geom.timeline.top() + 30.0);
    let before = harness.state().app.visual_position_ms();
    harness.event(egui::Event::PointerMoved(ruler));
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos: ruler, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        harness.step();
    }
    assert!(harness.state().app.visual_position_ms() != before, "the ruler took the click");
}
