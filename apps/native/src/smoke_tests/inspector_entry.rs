//! Headless `egui_kittest` journeys for Cubase-style number entry in the Inspector (P2-04 S3):
//! Enter shifts every selected hit by the change, Ctrl/Cmd+Enter sets them all.

use super::{CTRL, build_harness, open_copied_map, replace_focused_text};
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

type H = Harness<'static, Native>;

/// Two circles: 1000 ms at volume 70 and 1500 ms at 75 (a green line at 1250 ms).
fn setup(name: &str) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(&mapset).unwrap();
    let map = mapset.join("dawsu! - Entry (Tests) [Hard].osu");
    std::fs::write(&map, "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Entry\nArtist:dawsu!\nCreator:Tests\nVersion:Hard\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n1250,-100,4,1,0,75,0,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n").unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(2);
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    (scratch, harness)
}

fn volumes(h: &H) -> Vec<i32> {
    h.state().app.document().unwrap().composer.hitsounds().moments().iter().map(|m| m.volume()).collect()
}

fn type_into(h: &mut H, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label).click();
    h.run_steps(2);
    replace_focused_text(h, text);
}

#[test]
fn enter_shifts_all_selected_volumes() {
    let (_s, mut h) = setup("kittest-entry-vol-shift");
    assert_eq!(volumes(&h), vec![70, 75]);
    type_into(&mut h, "Hit volume", "80");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(volumes(&h), vec![80, 85], "Enter adds +10 to every selected hit");
}

#[test]
fn ctrl_enter_sets_all_selected_volumes() {
    let (_s, mut h) = setup("kittest-entry-vol-set");
    type_into(&mut h, "Hit volume", "80");
    h.key_press_modifiers(CTRL, egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(volumes(&h), vec![80, 80], "Ctrl+Enter gives every selected hit 80");
}

#[test]
fn ctrl_enter_with_the_shown_value_still_sets_all() {
    let (_s, mut h) = setup("kittest-entry-vol-same");
    type_into(&mut h, "Hit volume", "70");
    h.key_press_modifiers(CTRL, egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(volumes(&h), vec![70, 70], "Ctrl+Enter lines every hit up on the shown 70");
}

#[test]
fn ctrl_enter_start_refuses_hits_that_share_a_lane() {
    let (_s, mut h) = setup("kittest-entry-start-refused");
    // Both circles play the hitnormal, so moving both to one time would stack them.
    type_into(&mut h, "Start", "2000");
    h.key_press_modifiers(CTRL, egui::Key::Enter);
    h.run_steps(2);
    let times: Vec<f64> = h.state().app.document().unwrap().composer.hitsounds().moments().iter().map(|m| m.time().ms()).collect();
    assert_eq!(times, vec![1000.0, 1500.0], "nothing moves");
    assert!(h.state().app.status().contains("share a lane"), "the reason is shown: {}", h.state().app.status());
}

#[test]
fn compact_volume_applies_one_enter_after_a_step() {
    use egui::accesskit::Role::Button;
    let (_s, mut h) = setup("compact-volume-one-enter");
    h.set_size(egui::vec2(617., 948.));
    h.run_steps(9);
    h.get_by_role_and_label(Button, "Left Inspector").click();
    h.run_steps(6);
    h.get_by_label("More selection actions").click();
    h.run_steps(4);
    h.get_by_role_and_label(Button, "−5").click();
    h.run_steps(4);
    assert_eq!(volumes(&h), [65, 70]);
    type_into(&mut h, "Hit volume", "70");
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(volumes(&h), [70, 75], "one Enter must apply the edit to the hits");
    assert_eq!(super::selection_count(h.state()), 2);
}
