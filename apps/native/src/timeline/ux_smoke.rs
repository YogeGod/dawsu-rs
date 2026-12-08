//! Headless `egui_kittest` journeys for the UX review fixes on the lane headers and the song row
//! (R-UX-TIMELINE): M and S stay clickable on a narrow window, the bulk Remove
//! lanes dialog names the lanes and closes on Escape, and the song row says it is loading.

use crate::Native;
use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map, step_until, total_hits};
use dawsu_application::lane_selection::LaneClick;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::Duration;

type H = Harness<'static, Native>;

fn setup(name: &str, size: egui::Vec2) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, size);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    // Two workers outlive the open: the song decode and the original-snapshot copy of the mapset.
    // When either ends, the view state token changes and the lanes are read again from the
    // scene. Wait for both, so a slow machine (CI) does not rebuild the lanes in the middle of a
    // test and drop what the test set on a row.
    step_until(&mut harness, Duration::from_secs(30), |n| !n.app.is_song_loading() && n.app.has_original_snapshot());
    harness.run_steps(2);
    (scratch, harness)
}

fn click(h: &mut H, at: egui::Pos2) {
    h.input_mut().events.push(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.step();
    h.run_steps(2);
}

/// The first shown single-lane, non-layer header: its row index in `lanes.rows` and its rect.
fn first_lane_header(h: &H) -> (usize, egui::Rect) {
    let s = h.state();
    s.view.header_rects.iter().copied().find(|&(idx, _)| s.lanes.rows.get(idx).is_some_and(|r| r.members.len() == 1 && !r.layer)).expect("a lane header")
}

/// UX review M1: at a 900 px window the header is 170 px; no control at the header's end may sit
/// on M or S, so a click on M or S mutes or solos and never toggles a hit.
#[test]
fn mute_and_solo_stay_clickable_at_900_px() {
    let (_s, mut h) = setup("kittest-ux-ms-900", egui::vec2(900.0, 1024.0));
    h.run_steps(3);
    let hits = total_hits(h.state());
    let (idx, rect) = first_lane_header(&h);
    assert!(!h.state().lanes.rows[idx].muted && !h.state().lanes.rows[idx].solo, "starts unmuted and unsoloed");
    let side = super::header_layout::mute_solo_side(h.state().app.row_height());

    click(&mut h, egui::pos2(rect.left() + 62.0 + side / 2.0, rect.center().y));
    assert!(h.state().lanes.rows[idx].muted, "a click on M mutes the lane");
    assert_eq!(total_hits(h.state()), hits, "a click on M must not toggle a hit");

    click(&mut h, egui::pos2(rect.left() + 90.0 + side / 2.0, rect.center().y));
    assert!(h.state().lanes.rows[idx].solo, "a click on S solos the lane");
    assert_eq!(total_hits(h.state()), hits, "a click on S must not toggle a hit");
}

/// Fix round 1 (reviewer M1): the drum VST tag is a lane's only VST3 bypass control, so a narrow
/// header keeps it beside − (+ gives way), and a click reaches the bypass toggle.
#[test]
fn the_vst_tag_stays_clickable_at_900_px() {
    let (_s, mut h) = setup("kittest-ux-vst-900", egui::vec2(900.0, 1024.0));
    h.run_steps(3);
    let idx = {
        let s = h.state();
        s.view
            .header_rects
            .iter()
            .map(|&(idx, _)| idx)
            .find(|&idx| s.lanes.rows.get(idx).is_some_and(|r| r.members.len() == 1 && !r.layer && r.remove.is_some() && r.can_add_layer))
            .expect("a lane with − and +")
    };
    // As a lane routed through a loaded drum VST3 shows it.
    h.state_mut().lanes.rows[idx].vst = Some(true);
    h.run_steps(2);
    let rect = h.state().view.header_rects.iter().find(|&&(i, _)| i == idx).map(|&(_, r)| r).expect("the header");
    assert!(h.state().app.error().is_none(), "no error before the click");
    assert_eq!(h.state().lanes.rows[idx].vst, Some(true), "the lanes were not read again since the tag was set");
    // − takes the last 22 px before the 4 px edge; the 26 px tag sits in the 30 px before it.
    let tag_x = rect.right() - 4.0 - 22.0 - 30.0;
    let slots = super::header_layout::header_slots(rect.left(), rect.right(), &h.state().lanes.rows[idx]);
    assert_eq!(slots.vst, Some(tag_x), "the painter's layout puts the tag beside −: {slots:?}");
    click(&mut h, egui::pos2(tag_x + 13.0, rect.center().y));
    // No drum VST3 is loaded in the test, so the bypass toggle answers with its own error: the
    // click reached it.
    assert_eq!(h.state().app.error(), Some("Load a Drum VST3 instrument first."), "a click on the VST tag toggles the bypass");
}

/// UX review M3: the bulk Remove lanes dialog names the lanes as the headers do (not Rust debug
/// text), counts in plurals, and is a modal that Escape closes without removing anything.
#[test]
fn bulk_remove_lanes_dialog_names_the_lanes_and_closes_on_escape() {
    let (_s, mut h) = setup("kittest-ux-bulk-remove", crate::smoke_tests::DEFAULT_WITH_OVERVIEW);
    let picked: Vec<(Vec<usize>, String)> = {
        let s = h.state();
        s.lanes
            .rows
            .iter()
            .filter(|r| r.members.len() == 1 && !r.layer && r.remove == Some(true))
            .take(2)
            .map(|r| (r.members.clone(), r.name.clone()))
            .collect()
    };
    assert_eq!(picked.len(), 2, "two removable lanes");
    let shown = crate::lane_select::shown_rows(&h.state().lanes);
    {
        let n = h.state_mut();
        crate::lane_select::apply(&mut n.app, &picked[0].0, LaneClick::Plain, &shown);
        crate::lane_select::apply(&mut n.app, &picked[1].0, LaneClick::Toggle, &shown);
        n.bulk_delete = crate::lane_select::BulkDelete::for_selection(&n.app);
    }
    h.run_steps(3);
    let hits = total_hits(h.state());
    // A Label keeps its text in AccessKit's value.
    let text = h.get_by_label_contains("Remove 2 lanes and ").accesskit_node().value().unwrap_or_default();
    for (_, name) in &picked {
        assert!(text.contains(name.as_str()), "the dialog names {name}: {text}");
    }
    assert!(!text.contains("SampleIdentity") && !text.contains('{'), "no Rust debug text: {text}");

    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().bulk_delete.is_none(), "Escape closes the dialog");
    assert_eq!(total_hits(h.state()), hits, "Escape removes nothing");
}

/// UX review M4: the song row said nothing while the song decoded.
#[test]
fn the_song_row_says_loading_while_the_song_decodes() {
    let (_s, mut h) = setup("kittest-ux-song-loading", crate::smoke_tests::DEFAULT_WITH_OVERVIEW);
    assert!(h.query_by_label("Loading song…").is_none(), "not while the song is ready");
    h.state_mut().app.set_song_loading_for_test(true);
    h.run_steps(3);
    assert!(h.query_by_label("Loading song…").is_some(), "the song row says it is loading");
    h.state_mut().app.set_song_loading_for_test(false);
    h.run_steps(3);
    assert!(h.query_by_label("Loading song…").is_none(), "gone once the song is in");
}
