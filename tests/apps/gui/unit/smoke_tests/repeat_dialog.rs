//! Repeat…: the pattern of bars 5 to 8 of Ludicin - Signal goes to bar 9, whichever way it opens.

use super::{
    CRAMPED_SIZE, CTRL, assert_label_in_viewport, build_harness_with_size, click_menu_item, open_copied_map, replace_focused_text, selection_count, total_hits,
};
use crate::Native;
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_test_support::Scratch;
use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

type H = Harness<'static, Native>;

const BEAT: f64 = 352.941176470588;

fn beat_time(beat: i32) -> i32 {
    (-24.0 + f64::from(beat) * BEAT).floor() as i32
}

/// A circle on every beat of bars 5 to 20: in bars 5 to 8 a whistle on 1 and a clap on 2 and 4.
fn setup(name: &str, size: egui::Vec2) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let mut text = String::from("osu file format v14\n\n[General]\nMode:0\n\n[TimingPoints]\n-24,352.941176470588,4,1,0,60,1,0\n\n[HitObjects]\n");
    for beat in 16..80 {
        let sound = match beat % 4 {
            _ if beat >= 32 => 0,
            0 => 2,
            1 | 3 => 8,
            _ => 0,
        };
        text.push_str(&format!("256,192,{},1,{sound},0:0:0:0:\n", beat_time(beat)));
    }
    let map = scratch.path("Signal.osu");
    std::fs::write(&map, text).unwrap();
    let mut h = build_harness_with_size(&scratch, size);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    (scratch, h)
}

fn is_drum(lane: &SampleIdentity) -> bool {
    matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Whistle | Hitsound::Clap), .. })
}

/// The times of the whistles and claps, in time order.
fn drum_hits(h: &H) -> Vec<i32> {
    let moments = h.state().app.document().unwrap().composer.hitsounds().moments();
    let mut times: Vec<_> = moments.iter().flat_map(|m| m.hits().filter(|lane| is_drum(lane)).map(|_| m.time().ms() as i32)).collect();
    times.sort_unstable();
    times
}

/// Selects the whistles and claps between two times, as a box on their lanes does.
fn select(h: &mut H, from: f64, to: f64) {
    let lanes = &h.state().app.document().unwrap().composer.lanes;
    let rows: Vec<_> = lanes.iter().enumerate().filter(|(_, lane)| is_drum(lane)).map(|(row, _)| row).collect();
    h.state_mut().app.select_box(from, to, &rows, false, None);
    h.run_steps(2);
}

fn field(h: &H, label: &str) -> f64 {
    h.get_by_role_and_label(Role::SpinButton, label).accesskit_node().numeric_value().unwrap()
}

fn type_in(h: &mut H, label: &str, text: &str) {
    h.get_by_role_and_label(Role::SpinButton, label).click();
    h.run_steps(2);
    replace_focused_text(h, text);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
}

fn press_repeat(h: &mut H) {
    h.get_by_role_and_label(Role::Button, "Repeat").click();
    h.run_steps(3);
}

fn close(h: &mut H) {
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(!h.state().edit_dialog.is_open());
}

fn opens_on_four_bars(name: &str, open: impl Fn(&mut H)) {
    let (_s, mut h) = setup(name, super::DEFAULT_WITH_OVERVIEW);
    select(&mut h, 0.0, 60_000.0);
    assert_eq!(selection_count(h.state()), 12);
    open(&mut h);
    h.run_steps(3);
    assert_eq!(field(&h, "Gap in snap steps"), 64.0);

    let before = total_hits(h.state());
    type_in(&mut h, "Copies", "3");
    press_repeat(&mut h);
    assert_eq!(total_hits(h.state()), before + 36);
    assert_eq!(selection_count(h.state()), 36);
    let wanted: Vec<_> = (16..80).filter(|beat| beat % 4 != 2).map(beat_time).collect();
    assert_eq!(drum_hits(&h), wanted, "every copy is on the object of its own beat");

    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(total_hits(h.state()), before, "one Undo");
    assert!(!h.state().app.is_dirty());
}

#[test]
fn the_shortcut_opens_on_four_bars_and_places_them() {
    opens_on_four_bars("kittest-repeat-key", |h| h.key_press_modifiers(CTRL, egui::Key::R));
}

#[test]
fn the_menu_opens_on_four_bars_and_places_them() {
    opens_on_four_bars("kittest-repeat-menu", |h| click_menu_item(h, "Edit", "Repeat…"));
}

#[test]
fn the_inspector_opens_on_four_bars_and_places_them() {
    opens_on_four_bars("kittest-repeat-inspector", |h| h.get_by_role_and_label(Role::Button, "Repeat…").click());
}

#[test]
fn a_repeat_with_nothing_new_leaves_the_map_saved() {
    let (_s, mut h) = setup("kittest-repeat-nothing", super::DEFAULT_WITH_OVERVIEW);
    // The kick of bar 5 onto the one of bar 6.
    select(&mut h, 5600.0, 5650.0);
    assert_eq!(selection_count(h.state()), 1);
    let (path, before) = (h.state().app.document().unwrap().path.clone(), drum_hits(&h));
    h.state_mut().app.apply_timeline_edit(&path, dawsu_application::TimelineEdit::Repeat { copies: 3, gap_steps: 16 });
    h.run_steps(2);
    assert_eq!(drum_hits(&h), before);
    assert_eq!(selection_count(h.state()), 1);
    assert!(!h.state().app.is_dirty(), "nothing to save");
    assert!(!h.state().app.document().unwrap().composer.history.can_undo());
}

#[test]
fn the_dialog_shows_where_the_copies_go_and_fits_a_small_window() {
    let (_s, mut h) = setup("kittest-repeat-preview", CRAMPED_SIZE);
    select(&mut h, 0.0, 60_000.0);
    h.key_press_modifiers(CTRL, egui::Key::R);
    h.run_steps(3);
    for text in ["Repeat every 4 bars", "First copy starts at 00:11.270 (bar 9).", "Last copy ends at 00:16.564.", "Adds 12 new hits.", "Cancel"] {
        assert_label_in_viewport(&h, text, "Repeat");
    }

    // One bar on, only the last bar has room.
    type_in(&mut h, "Gap in snap steps", "16");
    assert_label_in_viewport(&h, "First copy starts at 00:07.034 (bar 6).", "Repeat");
    assert_label_in_viewport(&h, "Adds 3 new hits.", "Repeat");
    assert_label_in_viewport(&h, "Skips 9 hits that are already there.", "Repeat");
    h.get_by_label("Repeat every 4 bars").click();
    h.run_steps(2);
    assert_eq!(field(&h, "Gap in snap steps"), 64.0);
}

#[test]
fn a_changed_selection_renews_the_gap_and_the_preview() {
    let (_s, mut h) = setup("kittest-repeat-stale", super::DEFAULT_WITH_OVERVIEW);
    select(&mut h, 0.0, 60_000.0);
    h.key_press_modifiers(CTRL, egui::Key::R);
    h.run_steps(3);
    // Bars 5 and 6 only.
    select(&mut h, 0.0, 8_400.0);
    assert_eq!(selection_count(h.state()), 6);
    assert_eq!(field(&h, "Gap in snap steps"), 32.0);
    assert!(h.query_by_label("Repeat every 2 bars").is_some());
    assert!(h.query_by_label("Skips 6 hits that are already there.").is_none());
    let nothing = "All copies overlap existing hits. Try another gap.";
    assert!(h.query_by_label(nothing).is_some(), "bars 7 and 8 have the same beat");

    // The button is off then, so a click does nothing.
    let before = drum_hits(&h);
    press_repeat(&mut h);
    assert!(h.state().edit_dialog.is_open());
    assert_eq!(drum_hits(&h), before);

    // The second copy goes to bars 9 and 10.
    type_in(&mut h, "Copies", "2");
    assert!(h.query_by_label("Adds 6 new hits.").is_some());
    close(&mut h);
    assert!(!h.state().app.is_dirty());
}

#[test]
fn the_dialog_follows_the_time_signatures_of_the_editor() {
    let (_s, mut h) = setup("kittest-repeat-meter", super::DEFAULT_WITH_OVERVIEW);
    let two_four = dawsu_application::EditorTimeSignature { bar: 1, numerator: 2, denominator: 4 };
    h.state_mut().app.set_time_signatures(vec![two_four]).unwrap();
    select(&mut h, 0.0, 60_000.0);
    h.key_press_modifiers(CTRL, egui::Key::R);
    h.run_steps(3);
    assert!(h.query_by_label("Repeat every 8 bars").is_some());
    assert_eq!(field(&h, "Gap in snap steps"), 64.0);
}
