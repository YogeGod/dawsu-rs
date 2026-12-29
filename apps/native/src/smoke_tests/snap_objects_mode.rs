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

/// Turns the wheel once with the mouse over the lanes.
fn wheel(harness: &mut egui_kittest::Harness<'_, crate::Native>, dy: f32, modifiers: egui::Modifiers) {
    let geom = harness.state().view.drop_geom;
    let t = geom.timeline;
    let pt = egui::pos2((geom.time_left + t.right()) / 2.0, t.top() + t.height() * 0.6);
    super::wheel(harness, pt, egui::MouseWheelUnit::Line, egui::vec2(0.0, dy), modifiers);
}

/// The vertical lines painted in `colour` down the lanes (below the ruler).
fn lane_lines(harness: &egui_kittest::Harness<'_, crate::Native>, colour: egui::Color32) -> usize {
    let lanes = harness.state().view.drop_geom.outer;
    super::color_schemes::shapes(harness)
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
    let p = crate::grid::editor_palette(&crate::theme::palette());
    let grid = |h: &egui_kittest::Harness<'_, crate::Native>| [p.grid_bar, p.grid_beat, p.grid_sub].into_iter().map(|c| lane_lines(h, c)).sum::<usize>();
    let object = crate::grid::object_line_colour(&p);

    set_mode(&mut harness, SnapMode::Objects);
    assert_eq!(grid(&harness), 0, "Objects mode: no beat or divisor lines are painted in the lanes");
    assert!(lane_lines(&harness, object) > 0, "Objects mode: lines are painted at the hit objects");
    let spec = crate::grid::Spec::of(harness.state().app.document().expect("a difficulty is open"));
    assert!(!crate::grid::marks(&spec, 0.0, 4000.0, 0.25, true).is_empty(), "Objects mode: the ruler keeps its bars and numbers");

    set_mode(&mut harness, SnapMode::Grid);
    assert!(grid(&harness) > 0, "Grid mode: the beat and divisor lines are painted again");
    assert_eq!(lane_lines(&harness, object), 0, "Grid mode with View > Object lines off: no object lines");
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

fn disabled(harness: &egui_kittest::Harness<'_, crate::Native>, label: &str) -> bool {
    harness.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn objects_mode_grays_out_the_grid_snap_controls() {
    let (_scratch, mut harness) = opened("kittest-snap-objects-controls");
    set_mode(&mut harness, SnapMode::Objects);
    assert!(disabled(&harness, "Snap divisor"), "Objects mode: the snap divisor slider is grayed out");
    open_grid_options(&mut harness);
    for label in ["Beat", "Divisor", "Triplets"] {
        assert!(disabled(&harness, label), "Objects mode: {label} is shown but grayed out");
    }
    assert!(harness.query_by_label("Time signatures…").is_none());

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
    let wheel_divisor = |harness: &mut egui_kittest::Harness<'_, crate::Native>| {
        // The DAW preset steps the snap divisor with Alt+wheel (osu! preset: Ctrl+wheel).
        wheel(harness, 1.0, egui::Modifiers::ALT);
        harness.state().app.document().expect("a difficulty is open").composer.spacing.divisions()
    };
    set_mode(&mut harness, SnapMode::Grid);
    assert_ne!(wheel_divisor(&mut harness), 4, "Grid mode: the snap wheel steps the divisor");
    set_mode(&mut harness, SnapMode::Objects);
    assert_eq!(wheel_divisor(&mut harness), 4, "Objects mode: the snap wheel keeps the divisor");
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
        wheel(harness, dy, egui::Modifiers::NONE);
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

/// Triplets stands right of the snap slider on every tab and at every toolbar width: one click turns
/// it on (1/6), the snap wheel then steps through 1/3, 1/6 and 1/12, and one more click gives 1/4 back.
/// In Snap mode Objects it is grayed out and a click changes nothing.
#[test]
fn triplets_is_one_click_beside_the_snap_slider() {
    let divisor = |h: &egui_kittest::Harness<'_, crate::Native>| h.state().app.document().expect("a difficulty is open").composer.spacing.divisions();
    for tab in ["Hitsounds", "Drums", "Keysounds"] {
        for width in [1936.0, 1600.0, 1280.0, 1024.0, 960.0, 800.0, 617.0] {
            let case = format!("{tab} {width}");
            let scratch = Scratch::new(&format!("kittest-snap-triplets-{tab}-{width}"));
            let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Snap Triplets (Tests) [Test].osu");
            let mut h = super::build_harness_with_size(&scratch, egui::vec2(width, 900.0));
            open_copied_map(&mut h, map);
            h.get_by_role_and_label(egui::accesskit::Role::Button, tab).click();
            h.run_steps(8);
            super::settle_jobs(&mut h, "after opening the tab");
            set_mode(&mut h, SnapMode::Grid);

            let slider = h.get_by_label("Snap divisor").rect();
            let triplets = h.query_by_label("Triplets").unwrap_or_else(|| panic!("{case}: Triplets shows without opening Grid options")).rect();
            let gap = triplets.left() - slider.right();
            assert!((0.0..=12.0).contains(&gap), "{case}: Triplets {triplets:?} stands right of the slider {slider:?}");
            assert!((triplets.center().y - slider.center().y).abs() < 2.0, "{case}: on the slider's row");
            super::project_file::shoot(&mut h, &format!("triplets-{tab}-{width}"));

            super::click_now(&mut h, triplets.center(), egui::Modifiers::NONE);
            h.run_steps(3);
            assert_eq!(divisor(&h), 6, "{case}: one click gives 1/6");
            if tab != "Keysounds" {
                wheel(&mut h, 1.0, egui::Modifiers::ALT);
                h.run_steps(3);
                assert!([3, 12].contains(&divisor(&h)), "{case}: the wheel stays in the triplets, got 1/{}", divisor(&h));
            }
            h.get_by_label("Triplets").click();
            h.run_steps(3);
            assert_eq!(divisor(&h), 4, "{case}: one more click gives 1/4 back");

            set_mode(&mut h, SnapMode::Objects);
            assert!(disabled(&h, "Triplets"), "{case}: grayed out in Objects mode");
            let at = h.get_by_label("Triplets").rect().center();
            super::click_now(&mut h, at, egui::Modifiers::NONE);
            h.run_steps(3);
            assert_eq!(divisor(&h), 4, "{case}: a click in Objects mode changes nothing");
        }
    }
}
