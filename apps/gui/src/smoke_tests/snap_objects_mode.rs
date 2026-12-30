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

#[test]
fn kittest_long_snap_lines_keep_the_grid_color() {
    let _palette = super::palette_lock();
    let (_scratch, mut h) = opened("bar-snap-grid-color");
    let _restore = super::color_schemes::Restore(h.ctx.clone(), crate::theme::palette());
    h.state_mut().app.update_preferences(|p| p.object_lines = false);
    let mut custom = crate::schemes::ColorConfig::default();
    custom.rows.insert("gridLines".into(), crate::schemes::hex_to_hsb("#be9458"));
    let mut wrong = Vec::new();
    for tab in ["Hitsounds", "Drums", "Keysounds"] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, tab).click();
        h.run_steps(3);
        super::settle_jobs(&mut h, "changing editor tab");
        for (beats, scheme) in [(2, "auto"), (4, "auto"), (2, "custom")] {
            let p = if scheme == "custom" { crate::schemes::native_palette(&custom) } else { crate::theme::DARK };
            crate::theme::set_palette(&h.ctx, p);
            h.state_mut().app.set_snap_options(true, beats, 1, SnapMode::Grid);
            h.state_mut().view.start_ms = 0.;
            h.state_mut().view.ms_per_px = 5.;
            h.run_steps(3);
            super::project_file::shoot(&mut h, &format!("bar-{tab}-{beats}-{scheme}"));
            let view = &h.state().view;
            let lanes = view.drop_geom.outer;
            let x = view.drop_geom.time_left + view.x_of(f64::from(beats) * 500.);
            let colors: Vec<_> = super::color_schemes::shapes(&h)
                .filter_map(|s| match s {
                    egui::Shape::LineSegment { points: [a, b], stroke }
                        if a.x == b.x && (a.x - x).abs() < 1. && a.y == lanes.top() && b.y == lanes.bottom() && stroke.width > 1. =>
                    {
                        Some(stroke.color)
                    }
                    _ => None,
                })
                .collect();
            let expected = crate::grid::editor_palette(&p).grid_bar;
            if colors.is_empty() || colors.iter().any(|&color| color != expected) {
                wrong.push((tab, beats, scheme, colors, expected));
            }
        }
    }
    assert!(wrong.is_empty(), "editor, beats, scheme, actual lines, expected grid color: {wrong:?}");
}

#[test]
fn long_snap_ticks_clear_bar_numbers_at_distant_zoom() {
    let _palette = super::palette_lock();
    let (_scratch, mut h) = opened("long-steps-labels");
    h.state_mut().app.set_snap_options(true, 3, 1, SnapMode::Grid);
    h.state_mut().view.start_ms = 0.;
    h.state_mut().view.ms_per_px = 62.5;
    h.run_steps(3);
    super::project_file::shoot(&mut h, "three-beat-ruler");
    let band = h.state().view.drop_geom.timeline;
    let ruler_bar = crate::theme::palette().ruler_bar;
    let mut ticks = 0;
    for shape in super::color_schemes::shapes(&h) {
        if let egui::Shape::LineSegment { points, stroke } = shape
            && stroke.color == ruler_bar
            && stroke.width >= 3.
            && points[0].x == points[1].x
            && (points[1].y - band.top() - crate::timeline::RULER_H).abs() < 0.1
        {
            assert!(points[0].y >= band.top() + 29., "leave the label band clear");
            ticks += 1;
        }
    }
    assert!(ticks >= 10, "three-beat ruler marks are still visible");
}

#[test]
fn short_lane_colors_keep_a_volume_cue_inside_the_diamond() {
    let (scratch, mut h) = opened("inset-hit-volume");
    crate::event_color::set_note_colors(&scratch.path("data"), crate::event_color::NoteColors::Lane).unwrap();
    h.state_mut().app.set_row_height(26.);
    h.state_mut().view.start_ms = 0.;
    h.state_mut().view.ms_per_px = 3.2;
    h.run_steps(3);
    super::project_file::shoot(&mut h, "short-lane-volume");
    let view = &h.state().view;
    let target = egui::pos2(view.drop_geom.time_left + view.x_of(1000.), view.header_rects[0].1.center().y);
    let has_meter = super::color_schemes::shapes(&h).any(|s| {
        let egui::Shape::Mesh(mesh) = s else { return false };
        mesh.vertices.iter().any(|v| v.pos.distance(target) < 6. && v.color == egui::Color32::from_white_alpha(235))
    });
    assert!(has_meter, "a lane-colored hit still shows volume at 26 px");
}

#[test]
fn long_grid_places_a_hit_on_the_marked_beat() {
    let scratch = Scratch::new("long-step-draw");
    let mut h = super::harness_with_a_drum_vst_kit(&scratch, "dawsu! - Long steps (Tests) [Test].osu");
    h.set_render_cursor(false);
    h.state_mut().drum_ui.setup = false;
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().app.set_normal_protection(false);
    h.state_mut().app.set_tool(dawsu_editor::tools::ToolKind::Draw);
    h.state_mut().app.set_row_height(40.);
    h.state_mut().view.start_ms = 0.;
    h.state_mut().view.ms_per_px = 6.;
    for (beats, expected) in [(2, 1000.), (3, 1500.), (4, 2000.), (8, 4000.)] {
        h.state_mut().app.set_snap_options(true, beats, 1, SnapMode::Grid);
        h.run_steps(3);
        let at = super::drums_copy_paste::grid_point(&h, expected - 155., 0.);
        h.hover_at(at);
        h.run_steps(2);
        super::zoom_sliders::click(&mut h, at);
        h.run_steps(3);
        assert!(h.state().lanes.rows[0].hits_ms.contains(&expected), "{beats}/1 missed {expected} ms");
        h.hover_at(egui::pos2(5., 5.));
        h.run_steps(3);
        super::project_file::shoot(&mut h, &format!("long-{beats}"));
    }
}

#[test]
fn snapped_diamond_and_grid_share_the_exact_pixel_column() {
    let _palette = super::palette_lock();
    let (_scratch, mut h) = opened("diamond-center");
    h.state_mut().app.set_snap_options(true, 1, 4, SnapMode::Grid);
    h.state_mut().app.set_row_height(40.);
    h.state_mut().app.update_preferences(|p| p.object_lines = false);
    let mut offsets = Vec::new();
    for scale in [1., 1.25, 1.5, 2.] {
        h.set_pixels_per_point(scale);
        h.step();
        h.set_size(super::DEFAULT_SIZE);
        h.run_steps(3);
        assert_eq!(h.ctx.pixels_per_point(), scale);
        for start in [0., 0.8, 1.9] {
            h.state_mut().view.start_ms = start;
            h.state_mut().view.ms_per_px = 3.2;
            h.run_steps(3);
            if start == 0. {
                super::project_file::shoot(&mut h, &format!("centering-{scale}"));
            }
            let view = &h.state().view;
            let x = view.drop_geom.time_left + view.x_of(1000.);
            let p = crate::grid::editor_palette(&crate::theme::palette());
            let line = super::color_schemes::shapes(&h)
                .find_map(|s| match s {
                    egui::Shape::LineSegment { points, stroke }
                        if stroke.color == p.grid_beat && (points[0].x - x).abs() < 2. && points[1].y - points[0].y > 60. =>
                    {
                        let mut x = points[0].x;
                        stroke.round_center_to_pixel(scale, &mut x);
                        Some(x)
                    }
                    _ => None,
                })
                .expect("beat at 1000 ms");
            let center = super::color_schemes::shapes(&h)
                .find_map(|s| {
                    let egui::Shape::Mesh(mesh) = s else { return None };
                    mesh.vertices.windows(4).find_map(|v| {
                        let tip = v[0].pos;
                        ((tip.x - x).abs() < 2.
                            && v.iter().all(|v| v.color == egui::Color32::BLACK)
                            && v[2].pos.x == tip.x
                            && v[2].pos.y > tip.y + 10.
                            && v[1].pos.x > tip.x
                            && v[3].pos.x < tip.x)
                            .then_some(tip.x)
                    })
                })
                .expect("black outline of the hit at 1000 ms");
            if (center - line).abs() > 0.001 {
                offsets.push((scale, start, (center - line) * h.ctx.pixels_per_point()));
            }
        }
    }
    assert!(offsets.is_empty(), "scale, viewport start, miss in pixels: {offsets:?}");
}

#[test]
fn kittest_long_snap_presets_keep_mode_and_snap_off() {
    let (_scratch, mut h) = opened("kittest-long-snap-menu");
    h.state_mut().app.set_snap_options(false, 1, 4, SnapMode::GridRelative);
    h.run_steps(3);
    open_grid_options(&mut h);
    for beats in [2, 3, 4, 6, 8, 12, 16] {
        assert!(h.query_by_label(&format!("{beats}/1")).is_none());
    }
    for (beats, label) in [(2, "½ Bar"), (4, "Whole Bar")] {
        h.get_by_label(label).click();
        h.run_steps(1);
        h.hover_at(egui::pos2(5., 5.));
        h.run_steps(3);
        let c = &h.state().app.document().unwrap().composer;
        assert_eq!((c.spacing.beats(), c.spacing.divisions()), (beats, 1));
        assert_eq!((c.snap_enabled, c.snap_mode), (false, SnapMode::GridRelative));
        assert!(h.query_by_label(&format!("Snap {label}")).is_some());
        super::project_file::shoot(&mut h, &format!("snap-{beats}-beats"));
    }
    set_mode(&mut h, SnapMode::Objects);
    assert!(disabled(&h, "½ Bar"));
    assert!(disabled(&h, "Whole Bar"));
}

#[test]
fn long_snap_steps_on_wheel_and_slider_arrows() {
    let (_scratch, mut h) = opened("kittest-long-snap-steps");
    for keyboard in [false, true] {
        h.state_mut().app.set_snap_options(false, 1, 2, SnapMode::GridRelative);
        h.run_steps(3);
        if keyboard {
            h.get_by_label("Snap divisor").focus();
            h.run_steps(2);
        }
        for finer in [false, true] {
            let steps = if finer { &[(2, 1), (1, 1), (1, 2)][..] } else { &[(1, 1), (2, 1), (4, 1), (4, 1)][..] };
            for &expected in steps {
                if keyboard {
                    h.key_press(if finer { egui::Key::ArrowRight } else { egui::Key::ArrowLeft });
                    h.run_steps(2);
                } else {
                    wheel(&mut h, if finer { 1.0 } else { -1.0 }, egui::Modifiers::ALT);
                }
                let c = &h.state().app.document().unwrap().composer;
                assert_eq!((c.spacing.beats(), c.spacing.divisions()), expected, "keyboard={keyboard}, finer={finer}");
                assert_eq!((c.snap_enabled, c.snap_mode), (false, SnapMode::GridRelative));
            }
        }
    }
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
