//! "Keep my edits" in the bottom bar, and the card about slider sounds that have no slider in
//! osu!'s new version.

use super::project_file::{WAIT, shoot};
use super::{build_harness, open_copied_map, settle_jobs, step_until};
use crate::Native;
use dawsu_test_support::Scratch;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::PathBuf;

const MAP: &str = "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:Hard\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n100,100,1000,1,0,0:0:0:0:\n100,100,2000,2,0,L|240:100,1,140\n100,100,4000,2,0,L|240:100,1,140\n";

/// Two sliders with an unsaved whistle, which osu! moved, and the button pressed.
fn asked(scratch: &Scratch) -> (Harness<'static, Native>, PathBuf) {
    let folder = scratch.path("mapset");
    fs::create_dir(&folder).unwrap();
    let map = folder.join("a [Hard].osu");
    fs::write(&map, MAP).unwrap();
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, map.clone());
    harness.state_mut().app.set_slider_bodies_whistle_batch(&[0, 1], true, None).unwrap();
    assert!(harness.state().app.is_dirty());
    fs::write(&map, MAP.replace("100,100,2000,", "100,100,2100,").replace("100,100,4000,", "100,100,4100,")).unwrap();
    step_until(&mut harness, WAIT, |n| n.app.can_keep_my_edits());
    harness.run_steps(2);
    shoot(&mut harness, "keep-edits-notice");
    harness.get_by_label("Keep my edits").click();
    step_until(&mut harness, WAIT, |n| n.app.keep_edits_question().is_some());
    harness.run_steps(2);
    (harness, map)
}

#[test]
fn the_card_names_the_sliders_and_both_buttons_work() {
    let scratch = Scratch::new("kittest-keep-edits-card");
    let (mut harness, map) = asked(&scratch);
    let theirs = fs::read(&map).unwrap();
    let text = "You changed the sound of 2 sliders that moved or are gone in the new version: 00:02.000, 00:04.000. These changes cannot be kept.";
    assert!(harness.query_by_label("Slider sounds without a slider").is_some());
    assert!(harness.query_by_label_contains(text).is_some());
    shoot(&mut harness, "keep-edits-card");
    harness.get_by_label("Cancel").click();
    harness.run_steps(3);
    let app = &harness.state().app;
    assert!(app.keep_edits_question().is_none() && app.external_osu_changed() && app.is_dirty(), "nothing changed");

    harness.get_by_label("Keep my edits").click();
    step_until(&mut harness, WAIT, |n| n.app.keep_edits_question().is_some());
    harness.run_steps(2);
    harness.get_by_label("Go on without them").click();
    step_until(&mut harness, WAIT, |n| !n.app.external_osu_changed());
    harness.state_mut().app.save();
    settle_jobs(&mut harness, "save after Keep my edits");
    assert_eq!(harness.state().app.error(), None);
    assert_eq!(fs::read(&map).unwrap(), theirs, "only the slider sounds were unsaved");
}
