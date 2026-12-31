//! "Current map" in the Drum sound defaults window: the open drum map with a default for each row.

use super::drum_map_setup::harness_with_a_drum_vst_kit;
use super::{CRAMPED_SIZE, assert_label_in_viewport, build_harness_with_size, copy_fixture_map, open_copied_map, settle_jobs};
use crate::drum_setup::drum_defaults::DefaultsTab;
use dawsu_test_support::Scratch;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

type Editor<'a> = Harness<'a, crate::Native>;

fn open_defaults(harness: &mut Editor<'_>) {
    harness.get_by_label("Drum sound defaults…").click_accesskit();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.setup_ui.defaults.open, "the window opens");
    assert_eq!(harness.state().drum_ui.setup_ui.defaults.tab, DefaultsTab::Current);
}

/// The names and lanes of the drum map in the session of this difficulty.
fn rows(harness: &Editor<'_>) -> Vec<(String, Option<String>)> {
    let json = harness.state().app.saved_drum_map().0.expect("a drum map").to_owned();
    dawsu_hitsounding::drums::read_dawsudrum(&json).unwrap().rows.into_iter().map(|r| (r.name, r.lane)).collect()
}

fn version(harness: &Editor<'_>) -> u64 {
    harness.state().app.document().unwrap().composer.history.version()
}

fn click(harness: &mut Editor<'_>, label: &str) {
    harness.get_by_label(label).click_accesskit();
    harness.run_steps(3);
}

#[test]
fn current_map_shows_each_row_and_one_pick_moves_only_that_row_after_apply() {
    let scratch = Scratch::new("kittest-defaults-current");
    let mut harness = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Defaults Current (Tests) [Test].osu");
    let before = rows(&harness);
    let history = version(&harness);
    open_defaults(&mut harness);
    settle_jobs(&mut harness, "in Drum sound defaults");
    assert_eq!((rows(&harness), version(&harness)), (before.clone(), history), "opening it changes nothing");

    let kick = before.iter().position(|(name, _)| name.eq_ignore_ascii_case("kick")).expect("a Kick");
    let shown = harness.state().drums.defaults_preview(&harness.state().app, false).unwrap().rows[kick].default.clone();
    let picker = format!("Default of {}: {shown} ▾", before[kick].0);
    click(&mut harness, &picker);
    harness.query_all_by_label("normal-hitfinish").last().expect("the list has normal-hitfinish").click_accesskit();
    harness.run_steps(3);
    assert_eq!(harness.state().app.preferences().drum_row_defaults.len(), 1, "kept for this drum map");
    assert!(harness.state().app.drum_sound_choices().is_empty(), "the drum families stay as they are");
    assert_eq!(rows(&harness), before, "a pick is no change yet");

    click(&mut harness, "Apply to this drum map");
    assert_eq!(rows(&harness), before, "a row with a lane keeps it until Replace is on");
    click(&mut harness, "Replace current lanes");
    settle_jobs(&mut harness, "before Apply");
    click(&mut harness, "Apply to this drum map");
    let after = rows(&harness);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert!(after[kick].1.as_deref().is_some_and(|lane| lane.starts_with("Skin|normal-hitfinish")), "{:?}", after[kick]);

    click(&mut harness, "Undo Apply");
    assert_eq!(rows(&harness), before);
    click(&mut harness, "Reset row defaults");
    assert!(harness.state().app.preferences().drum_row_defaults.is_empty());
}

#[test]
fn families_and_silent_hitnormals_have_tabs_of_their_own() {
    let scratch = Scratch::new("kittest-defaults-tabs");
    let mut harness = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Defaults Tabs (Tests) [Test].osu");
    open_defaults(&mut harness);
    assert!(harness.query_by_label("Apply to all drum maps").is_none(), "the button for every drum map is not beside the one for this map");
    click(&mut harness, "Families");
    assert!(harness.query_by_label("Apply to all drum maps").is_some());
    assert!(harness.query_by_label("Apply to this drum map").is_none());
    click(&mut harness, "Silent hitnormals");
    assert_eq!(harness.state().drum_ui.setup_ui.defaults.tab, DefaultsTab::Silent);
}

/// From the Hitsounds view on a small window: the buttons are on the screen and Drums stays off.
#[test]
fn current_map_works_from_hitsounds_mode_in_a_small_window() {
    let scratch = Scratch::new("kittest-defaults-cramped");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Defaults Small (Tests) [Test].osu");
    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, map);
    harness.state_mut().drum_ui.setup = true;
    harness.run_steps(3);
    settle_jobs(&mut harness, "after opening Drum Map Setup");
    open_defaults(&mut harness);
    assert_label_in_viewport(&harness, "Apply to this drum map", "small window");
    assert_label_in_viewport(&harness, "Reset row defaults", "small window");
    assert!(!harness.state().drum_view.as_ref().is_some_and(|view| view.enabled), "Drums stays off");
}
