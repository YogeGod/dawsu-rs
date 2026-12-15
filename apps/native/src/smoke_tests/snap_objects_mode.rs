//! Snap mode Objects (owner feedback on test build 6): the lanes show lines only at hit objects,
//! no beat or divisor grid; Grid mode brings the grid back. The grid snap controls (Beat / divisor,
//! Triplets, the snap divisor slider) stay visible but are grayed out in Objects mode.

use super::{build_harness, copy_fixture_map, open_copied_map};
use dawsu_editor::tempo::SnapMode;
use dawsu_test_support::Scratch;
use eframe::egui;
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
    (crate::grid::lane_marks(&spec, 0.0, 4000.0, 0.25).len(), crate::grid::marks(&spec, 0.0, 4000.0, 0.25, true).len())
}

/// The vertical lines painted in `colour` down the lanes (below the ruler).
fn lane_lines(harness: &egui_kittest::Harness<'_, crate::Native>, colour: egui::Color32) -> usize {
    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }
    let mut shapes = Vec::new();
    for clipped in &harness.output().shapes {
        flatten(&clipped.shape, &mut shapes);
    }
    let lanes = harness.state().view.drop_geom.outer;
    shapes
        .iter()
        .filter(|s| match s {
            egui::Shape::LineSegment { points, stroke } => {
                stroke.color == colour
                    && (points[0].x - points[1].x).abs() < 0.01
                    && points[0].x > lanes.left()
                    && points[0].y.min(points[1].y) >= lanes.top() - 0.5
            }
            _ => false,
        })
        .count()
}

#[test]
fn objects_mode_paints_only_object_lines_in_the_lanes() {
    let _palette = super::palette_lock();
    let (_scratch, mut harness) = opened("kittest-snap-objects-paint");
    harness.state_mut().app.update_preferences(|p| p.object_lines = false);
    let p = crate::theme::palette();
    let grid = |h: &egui_kittest::Harness<'_, crate::Native>| [p.grid_bar, p.grid_beat, p.grid_sub].into_iter().map(|c| lane_lines(h, c)).sum::<usize>();
    let object = crate::grid::object_line_colour(&p);

    set_mode(&mut harness, SnapMode::Objects);
    assert_eq!(grid(&harness), 0, "Objects mode: no beat or divisor lines are painted in the lanes");
    assert!(lane_lines(&harness, object) > 0, "Objects mode: lines are painted at the hit objects");

    set_mode(&mut harness, SnapMode::Grid);
    assert!(grid(&harness) > 0, "Grid mode: the beat and divisor lines are painted again");
    assert_eq!(lane_lines(&harness, object), 0, "Grid mode with View > Object lines off: no object lines");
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

/// Objects mode: every line is a snap target and every snap target has a line, on a map with a
/// repeat slider (head, repeats, end) and a spinner (its end is a snap target too).
#[test]
fn objects_mode_lines_are_exactly_the_snap_targets() {
    let (_scratch, mut harness) = opened("kittest-snap-objects-targets");
    set_mode(&mut harness, SnapMode::Objects);
    let app = &harness.state().app;
    let targets: Vec<f64> = app.document().expect("a difficulty is open").composer.object_times().iter().map(|t| t.ms()).collect();
    let song = crate::timeline::song(app);
    let lines = crate::timeline::object_line_times(app, &song);
    assert!(targets.iter().any(|&t| (t - 3500.0).abs() < 0.5), "the spinner end is a snap target: {targets:?}");
    assert!(targets.iter().filter(|&&t| t > 1000.0 && t < 2500.0).count() >= 3, "the repeat slider's repeats and end are snap targets: {targets:?}");
    assert_eq!(lines.as_ref(), targets.as_slice(), "Objects mode: the lines are the snap targets");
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
    // Grid options (a painted chevron named "Grid options"), right of the snap divisor slider.
    let slider = harness.get_by_label("Snap divisor").rect();
    let grid_options = harness
        .query_all_by_label("Grid options")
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

/// Opens Grid options (a painted chevron named "Grid options"), right of the snap divisor slider.
fn open_grid_options(harness: &mut egui_kittest::Harness<'_, crate::Native>) {
    let slider = harness.get_by_label("Snap divisor").rect();
    harness
        .query_all_by_label("Grid options")
        .filter(|n| n.rect().left() > slider.right() && (n.rect().center().y - slider.center().y).abs() < 20.0)
        .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .expect("Grid options button beside the snap")
        .click();
    harness.run_steps(3);
}

/// Objects mode always shows the object lines, so every Object lines switch shows on and grayed
/// out (Grid options, the toolbar, View menu); Grid mode gives them back to the preference.
#[test]
fn objects_mode_shows_object_lines_switches_on_and_grayed_out() {
    let (_scratch, mut harness) = opened("kittest-snap-objects-lines-switch");
    harness.state_mut().app.update_preferences(|p| p.object_lines = false);
    set_mode(&mut harness, SnapMode::Objects);
    assert_eq!(crate::menus::toggle(&harness.state().app, "objectLines"), Some(true), "Objects mode: View › Object lines shows on");
    open_grid_options(&mut harness);
    let switches: Vec<_> = harness.query_all_by_label("Object lines").collect();
    assert!(switches.len() >= 2, "the toolbar button and the Grid options checkbox are both found");
    for node in &switches {
        assert!(node.accesskit_node().is_disabled(), "Objects mode: every Object lines switch is grayed out");
    }
    let checkbox = switches.iter().find(|n| n.accesskit_node().role() == egui::accesskit::Role::CheckBox).expect("the Grid options checkbox");
    assert_eq!(checkbox.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "Objects mode: the checkbox shows on");
    assert!(!harness.state().app.preferences().object_lines, "the preference itself is not changed");
    // A shortcut toggle (`toggle` then `set_toggle(!on)`) in Objects mode keeps the saved choice.
    harness.state_mut().app.update_preferences(|p| p.object_lines = true);
    let on = crate::menus::toggle(&harness.state().app, "objectLines").unwrap_or(false);
    crate::menus::set_toggle(&mut harness.state_mut().app, "objectLines", !on);
    assert!(harness.state().app.preferences().object_lines, "Objects mode: a toggle never turns the saved Object lines off");
    harness.state_mut().app.update_preferences(|p| p.object_lines = false);

    set_mode(&mut harness, SnapMode::Grid);
    assert_eq!(crate::menus::toggle(&harness.state().app, "objectLines"), Some(false), "Grid mode: View › Object lines follows the preference");
    for node in harness.query_all_by_label("Object lines") {
        assert!(!node.accesskit_node().is_disabled(), "Grid mode: the Object lines switches work again");
    }
}

/// Objects mode: the wheel never steps the snap divisor, and the divisor readout is grayed out.
#[test]
fn objects_mode_keeps_the_divisor_on_the_snap_wheel_and_grays_out_its_readout() {
    let (_scratch, mut harness) = opened("kittest-snap-objects-wheel");
    let wheel = |harness: &mut egui_kittest::Harness<'_, crate::Native>| {
        let t = harness.state().view.drop_geom.timeline;
        let pt = egui::pos2((harness.state().view.drop_geom.time_left + t.right()) / 2.0, t.top() + t.height() * 0.6);
        // The DAW preset steps the snap divisor with Alt+wheel (osu! preset: Ctrl+wheel).
        harness.input_mut().events.push(egui::Event::PointerMoved(pt));
        harness.step();
        harness.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::ALT,
        });
        harness.run_steps(2);
        harness.state().app.document().expect("a difficulty is open").composer.spacing.divisions()
    };
    set_mode(&mut harness, SnapMode::Grid);
    assert_ne!(wheel(&mut harness), 4, "Grid mode: the snap wheel steps the divisor");
    set_mode(&mut harness, SnapMode::Objects);
    assert_eq!(wheel(&mut harness), 4, "Objects mode: the snap wheel keeps the divisor");
    assert!(disabled(&harness, "Snap 1/4"), "Objects mode: the divisor readout is grayed out");
    set_mode(&mut harness, SnapMode::Grid);
    assert!(!disabled(&harness, "Snap 1/4"), "Grid mode: the divisor readout is normal");
}

/// Objects mode: mouse-wheel playhead scrolling snaps strictly from hit object to hit object.
#[test]
fn objects_mode_playhead_wheel_scroll_snaps_between_objects() {
    let (_scratch, mut harness) = opened("kittest-snap-objects-playhead-wheel");
    harness.state_mut().app.update_preferences(|p| p.key_preset = "osu!".into());
    set_mode(&mut harness, SnapMode::Objects);
    let targets: Vec<f64> = harness.state().app.document().expect("a difficulty is open").composer.object_times().iter().map(|t| t.ms()).collect();
    assert!(targets.len() >= 3, "fixture needs multiple hit objects: {targets:?}");

    harness.state_mut().app.seek(targets[0]);
    harness.run_steps(2);

    let scroll = |harness: &mut egui_kittest::Harness<'_, crate::Native>, dy: f32| {
        let t = harness.state().view.drop_geom.timeline;
        let pt = egui::pos2((harness.state().view.drop_geom.time_left + t.right()) / 2.0, t.top() + t.height() * 0.6);
        harness.input_mut().events.push(egui::Event::PointerMoved(pt));
        harness.step();
        harness.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, dy),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(2);
        harness.state().app.position_ms()
    };

    // Wheel down (`dy < 0`) seeks forward to the next object, then the following one, then wheel up returns.
    let second = scroll(&mut harness, -1.0);
    assert!((second - targets[1]).abs() < 0.05, "first wheel down lands on second object {}, got {second}", targets[1]);
    let third = scroll(&mut harness, -1.0);
    assert!((third - targets[2]).abs() < 0.05, "second wheel down lands on third object {}, got {third}", targets[2]);
    let back = scroll(&mut harness, 1.0);
    assert!((back - targets[1]).abs() < 0.05, "wheel up returns to second object {}, got {back}", targets[1]);
}
