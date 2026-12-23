//! Headless journey for the velocity bar: split a note in Rebuild, move an edge with the keyboard,
//! and get one lane that unfolds.

use super::{Scratch, build_harness, copy_fixture_map, open_copied_map, settle_jobs};
use crate::Native;
use dawsu_application::drum_vst::{DrumBlockProcessor, DrumVstLiveHandle, ShmEvent};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

struct Silent;

impl DrumBlockProcessor for Silent {
    fn process_block(&mut self, _: f64, _: &[ShmEvent], _: &mut [f32], _: &mut [f32]) -> bool {
        true
    }
}

#[test]
fn the_velocity_bar_splits_plays_and_rebuilds_a_snare() {
    let scratch = Scratch::new("kittest-velocity-bar");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Velocity Bar (Tests) [Test].osu");
    let mut h: Harness<'static, Native> = build_harness(&scratch);
    open_copied_map(&mut h, map);
    settle_jobs(&mut h, "after opening the map");
    h.get_by_label("Drums").click();
    h.run_steps(3);
    let (handle, _source) = DrumVstLiveHandle::new("vst".into(), "GGD Matt Garstka".into(), "kit.vst3".into(), None, true, Box::new(Silent));
    {
        let n = h.state_mut();
        n.app.install_drum_vst_for_test(handle);
        n.drum_ui.rebuild.open(&mut n.app, &mut n.drums);
    }
    h.run_steps(3);
    h.get_by_label("Expand Snare").click();
    h.run_steps(2);
    assert!(h.query_by_label("One lane that unfolds: Snare").is_none());
    h.get_by_label("Split Snare").click();
    h.run_steps(2);
    assert!(h.query_by_label("One lane that unfolds: Snare").is_some(), "two sounds can share a lane");
    h.get_by_label("Edge between Snare Ghost and Snare").focus();
    h.run_steps(2);
    for _ in 0..4 {
        h.key_press(egui::Key::ArrowLeft);
        h.run_steps(1);
    }
    h.run_steps(2);
    assert!(h.query_by_label("Play Snare, velocity 61 to 127").is_some(), "the arrow keys move the edge by one");
    assert!(!h.get_by_label("Rebuild drum map").accesskit_node().is_disabled());
    h.get_by_label("Rebuild drum map").click();
    h.run_steps(4);

    let n = h.state();
    assert_eq!(n.app.error(), None);
    let rows = &n.drums.active_map(&n.app).unwrap().rows;
    let snares: Vec<_> = rows.iter().filter(|r| r.midi_note == Some(38)).map(|r| (r.name.as_str(), r.strength, r.input_velocity)).collect();
    assert_eq!(snares, [("Snare", Some(100), Some([61, 127])), ("Snare Ghost", Some(32), Some([1, 60]))]);
    assert_eq!(n.lanes.rows.iter().filter(|r| r.name == "Snare").count(), 1, "one folded lane");
    assert!(h.query_by_label("Show the sounds of Snare").is_some());
}
