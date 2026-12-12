//! Snap mode Objects (owner feedback on test build 6): the lanes show lines only at hit objects,
//! no beat or divisor grid; Grid mode brings the grid back. The grid snap controls (Beat / divisor,
//! Triplets, the snap divisor slider) stay visible but are grayed out in Objects mode.

use super::{build_harness, copy_fixture_map, open_copied_map};
use dawsu_editor::tempo::SnapMode;
use dawsu_test_support::Scratch;
use egui_kittest::kittest::{NodeT, Queryable};

fn opened(name: &str) -> (Scratch, egui_kittest::Harness<'static, crate::Native>) {
    let scratch = Scratch::new(name);
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Snap Objects (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    (scratch, harness)
}

fn set_mode(harness: &mut egui_kittest::Harness<'_, crate::Native>, mode: SnapMode) {
    harness.state_mut().app.set_snap_options(true, 1, 4, mode);
    harness.run_steps(3);
}

/// The lane grid marks over the first 4 seconds at 0.25 px/ms, and the ruler's.
fn marks(harness: &egui_kittest::Harness<'_, crate::Native>) -> (usize, usize) {
    let spec = crate::grid::Spec::of(harness.state().app.document().expect("a difficulty is open"));
    (crate::grid::marks(&spec, 0.0, 4000.0, 0.25, false).len(), crate::grid::marks(&spec, 0.0, 4000.0, 0.25, true).len())
}

#[test]
fn objects_mode_shows_lines_only_at_objects_and_grid_mode_brings_the_grid_back() {
    let (_scratch, mut harness) = opened("kittest-snap-objects-lines");
    // View > Object lines off: Objects mode still shows the object lines, as they are the only lines.
    harness.state_mut().app.update_preferences(|p| p.object_lines = false);
    set_mode(&mut harness, SnapMode::Objects);
    let (lanes, ruler) = marks(&harness);
    assert_eq!(lanes, 0, "Objects mode: no beat or divisor lines in the lanes");
    assert!(ruler > 0, "Objects mode: the ruler keeps its bars and numbers");
    assert!(crate::grid::object_lines_on(&harness.state().app), "Objects mode: lines at the objects, even with View > Object lines off");

    set_mode(&mut harness, SnapMode::Grid);
    let (lanes, _) = marks(&harness);
    assert!(lanes > 0, "Grid mode: the beat and divisor lines come back");
    assert!(!crate::grid::object_lines_on(&harness.state().app), "Grid mode: object lines follow View > Object lines (off)");
    harness.state_mut().app.update_preferences(|p| p.object_lines = true);
    assert!(crate::grid::object_lines_on(&harness.state().app), "Grid mode: object lines follow View > Object lines (on)");
}

/// The object lines are a calm teal from the palette, never the old amber of the Keysounds roll.
#[test]
fn object_lines_use_the_palette_teal() {
    let p = crate::theme::palette();
    let line = crate::grid::object_line_colour(&p);
    let [r, g, b, a] = line.to_srgba_unmultiplied();
    let [tr, tg, tb, _] = p.teal.to_srgba_unmultiplied();
    // Within 2 per channel: a see-through colour is stored premultiplied, so it rounds.
    assert!([(r, tr), (g, tg), (b, tb)].iter().all(|&(c, t)| c.abs_diff(t) <= 2), "the line takes the palette teal: {line:?} vs {:?}", p.teal);
    assert!(a > 0 && a < 255, "the line is see-through");
    assert!(g > r, "not amber or yellow");
}

fn disabled(harness: &egui_kittest::Harness<'_, crate::Native>, label: &str) -> bool {
    harness.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn objects_mode_grays_out_the_grid_snap_controls() {
    let (_scratch, mut harness) = opened("kittest-snap-objects-controls");
    set_mode(&mut harness, SnapMode::Objects);
    assert!(disabled(&harness, "Snap divisor"), "Objects mode: the snap divisor slider is grayed out");
    // Grid options, the first "▾" right of the snap divisor slider.
    let slider = harness.get_by_label("Snap divisor").rect();
    let grid_options = harness
        .query_all_by_label("▾")
        .filter(|n| n.rect().left() > slider.right() && (n.rect().center().y - slider.center().y).abs() < 20.0)
        .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .expect("Grid options button beside the snap");
    grid_options.click();
    harness.run_steps(3);
    for label in ["Beat", "Divisor", "Triplets"] {
        assert!(disabled(&harness, label), "Objects mode: {label} is shown but grayed out");
    }
    assert!(!disabled(&harness, "Time signatures…"), "Time signatures… stays usable in Objects mode");

    set_mode(&mut harness, SnapMode::Grid);
    for label in ["Beat", "Divisor", "Triplets", "Snap divisor"] {
        assert!(!disabled(&harness, label), "Grid mode: {label} works again");
    }
}
