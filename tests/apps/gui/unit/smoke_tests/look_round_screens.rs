//! Look round, part 4 (owner, 2026-12-23): the rest, screen by screen. Lit toolbar buttons are one
//! soft blue, windows keep their size and stay inside a small window, and small buttons
//! are easy to hit.

use super::color_schemes::shapes;
use super::overview_screen::{four_diff_mapset, settle_overview};
use super::*;
use eframe::egui::{Color32, Rect, Shape, vec2};

const SMALL: egui::Vec2 = vec2(1024.0, 640.0);
const WIDE: egui::Vec2 = vec2(1616.0, 916.0);

fn open(scratch: &Scratch, size: egui::Vec2) -> Harness<'static, Native> {
    let path = copy_fixture_map(scratch, "synthetic/custom-samples-and-edges.osu", "Studio [Hitsounds].osu");
    let mut harness = build_harness_with_size(scratch, size);
    harness.state_mut().start.home = false;
    open_copied_map(&mut harness, path);
    settle_jobs(&mut harness, "open the map");
    harness.run_steps(3);
    harness
}

/// The outline of the button `label`.
fn outline(harness: &Harness<'_, Native>, label: &str) -> egui::Stroke {
    let at = harness.get_by_label(label).rect();
    let found = shapes(harness).filter_map(|s| match s {
        Shape::Rect(r) if (r.rect.center() - at.center()).length() < 1.0 && (r.rect.size() - at.size()).length() < 3.0 => Some(r.stroke),
        _ => None,
    });
    found.last().unwrap_or_default()
}

/// The instrument buttons are soft blue with an instrument in them. Without one they have the
/// outline of a normal button, which follows the mouse and the keyboard.
#[test]
fn the_instrument_buttons_light_up_and_still_follow_the_mouse() {
    let _palette = palette_lock();
    let scratch = Scratch::new("screens-instrument");
    let mut harness = open(&scratch, WIDE);
    harness.get_by_label("Drums").click();
    harness.run_steps(4);
    let follows = |harness: &mut Harness<'_, Native>, label: &str| {
        harness.hover_at(egui::pos2(800.0, 500.0));
        harness.run_steps(12);
        let still = outline(harness, label);
        let at = harness.get_by_label(label).rect().center();
        harness.hover_at(at);
        harness.run_steps(12);
        let pointed = outline(harness, label);
        assert!(still.width > 0.0 && still.color.a() > 0 && pointed != still, "{label}: {still:?}, then {pointed:?}");
    };
    follows(&mut harness, "Lane samples ▾");
    super::ux_wave3::install_silent_drum_vst(&mut harness.state_mut().app, true);
    harness.run_steps(4);
    let (fill, edge, _) = crate::ribbon::active_face(&theme::palette());
    assert_eq!((fill_of(&harness, harness.get_by_label("GGD P5 ▾").rect()), outline(&harness, "GGD P5 ▾")), (Some(fill), edge));
    harness.state_mut().open_keysounds_mode();
    harness.run_steps(4);
    follows(&mut harness, "Track instrument");
}

/// The window and its X stay where they are, and only one button is blue.
#[test]
fn preferences_keeps_one_size_on_every_page() {
    let _palette = palette_lock();
    let scratch = Scratch::new("screens-prefs");
    let mut harness = open(&scratch, WIDE);
    let mut places = Vec::new();
    for (tab, _) in crate::prefs::TABS {
        harness.state_mut().prefs.show_tab(tab);
        settle_jobs(&mut harness, tab);
        harness.run_steps(4);
        places.push((tab, close_buttons(&harness)));
    }
    harness.get_by_label("This map").click();
    harness.run_steps(4);
    places.push(("map", close_buttons(&harness)));
    let first = &places[0].1;
    assert_eq!(first.len(), 2, "the X and Close: {first:?}");
    for (tab, rects) in &places {
        for (a, b) in rects.iter().zip(first) {
            assert!(rects.len() == 2 && (a.center() - b.center()).length() < 0.6, "{tab}: {rects:?}, not {first:?}");
        }
    }
    let blue = theme::palette().accent;
    let bottom = places[0].1.iter().copied().max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    assert!(fill_of(&harness, bottom) != Some(blue), "Close is not the main button");
}

fn close_buttons(harness: &Harness<'_, Native>) -> Vec<Rect> {
    let mut all: Vec<_> = harness.get_all_by_label("Close").map(|n| n.rect()).collect();
    all.sort_by(|a, b| a.top().total_cmp(&b.top()));
    all
}

/// The fill of the box painted last in the middle of `rect`.
fn fill_of(harness: &Harness<'_, Native>, rect: Rect) -> Option<Color32> {
    shapes(harness)
        .filter_map(|s| match s {
            Shape::Rect(r) if r.brush.is_none() && r.fill.a() == 255 && r.rect.contains(rect.center()) => Some(r.fill),
            Shape::Path(p) if p.fill.a() == 255 && Rect::from_points(&p.points).contains(rect.center()) => Some(p.fill),
            _ => None,
        })
        .last()
}

/// Volume (or Velocity) and Mixer: the same two tabs in the same corner, whichever is open.
#[test]
fn the_tabs_of_the_bottom_panel_stay_where_they_are() {
    for size in [WIDE, SMALL] {
        let scratch = Scratch::new("screens-tabs");
        let mut harness = open(&scratch, size);
        for keys in [false, true] {
            if keys {
                harness.state_mut().open_keysounds_mode();
                harness.run_steps(4);
            }
            let names = [if keys { "Velocity" } else { "Volume" }, "Mixer"];
            harness.state_mut().mixer.open = false;
            harness.run_steps(12);
            let tabs = |harness: &Harness<'_, Native>| names.map(|name| tab_rect(harness, name));
            let lane = tabs(&harness);
            harness.state_mut().open_mixer();
            harness.run_steps(12);
            let mixer = tabs(&harness);
            for (a, b) in lane.iter().zip(&mixer) {
                assert!((a.left() - b.left()).abs() < 0.6 && (a.size() - b.size()).length() < 0.6, "{size:?} {names:?}: {lane:?}, then {mixer:?}");
            }
            assert!(lane[0].top() == lane[1].top() && mixer[0].top() == mixer[1].top());
        }
    }
}

fn tab_rect(harness: &Harness<'_, Native>, name: &str) -> Rect {
    let found = harness.query_all_by_label(name).find(|n| n.accesskit_node().role() == egui::accesskit::Role::Tab);
    found.unwrap_or_else(|| panic!("the tab {name}")).rect()
}

#[test]
fn lane_options_and_the_color_box_stay_in_a_small_window() {
    let scratch = Scratch::new("screens-lane-options");
    let mut harness = open(&scratch, SMALL);
    let button = harness.get_by_label("Lane options").rect();
    harness.key_press_modifiers(CTRL, egui::Key::F);
    harness.run_steps(6);
    let area = popover(&harness, button);
    assert!(area.left() >= 7.9 && area.right() <= SMALL.x - 7.9 && area.bottom() <= SMALL.y - 7.9, "{area:?}");

    // The color box planned 276 px and grew to 600, over the edge. It is 300 px now.
    for size in [WIDE, SMALL] {
        let scratch = Scratch::new("screens-color");
        let mut harness = open(&scratch, size);
        let ctx = harness.ctx.clone();
        let target = crate::color_popover::ColorTarget::HitsoundEvents { count: 1, current: None };
        harness.state_mut().color_popover.open_at(&ctx, egui::pos2(size.x - 20.0, 150.0), target);
        harness.run_steps(4);
        let words = harness.get_by_label("Note colors").rect();
        let hint = harness.get_by_label("Overrides track color for selected").rect();
        let area = harness.ctx.memory(|m| m.area_rect(egui::Id::unique("cubase-color-popover"))).unwrap();
        assert!(area.width() < 303.0 && area.right() < size.x - 5.0 && area.contains_rect(words.union(hint)), "{area:?} {words:?} {hint:?}");
    }
}

/// The biggest painted box that starts near the bottom of `button`.
fn popover(harness: &Harness<'_, Native>, button: Rect) -> Rect {
    let found = shapes(harness).filter_map(|s| match s {
        Shape::Rect(r) if r.fill.a() == 255 && r.rect.height() > 90.0 && r.rect.width() > 150.0 && r.rect.width() < 500.0 => Some(r.rect),
        _ => None,
    });
    let near = found.filter(|r| r.left() <= button.right() && r.right() >= button.left()).last();
    near.expect("a box near the button")
}

/// The names of the slider lanes are whole at every width of their column (140 to 250 px).
#[test]
fn the_names_of_the_slider_lanes_are_never_cut_off() {
    let scratch = Scratch::new("screens-slide");
    let mut harness = open(&scratch, SMALL);
    harness.state_mut().app.update_preferences(|p| p.slider_samples_drawer_open = true);
    for width in [1024.0, 1120.0, 1180.0, 1210.0, 1230.0, 1240.0, 1280.0, 1320.0, 1366.0, 1400.0, 1616.0] {
        harness.set_size(vec2(width, 900.0));
        harness.run_steps(6);
        let whole = |name: &str| shapes(&harness).any(|s| matches!(s, Shape::Text(t) if t.galley.job.text == name && !t.galley.elided));
        assert!(whole("Slide") && whole("Tick"), "{width}");
        assert!(whole("Slide whistle") || width < 1300.0 && whole("Whistle"), "{width}");
        for name in ["Slide sample set", "Slide whistle sample set"] {
            let size = harness.get_by_label(name).rect().size();
            assert!(size.x >= 24.0 && size.y >= 24.0, "{name} at {width}: {size:?}");
        }
    }
}

/// The lane and the selection named in the Mixer's title row stop before its buttons.
#[test]
fn the_names_in_the_mixer_never_run_over_its_buttons() {
    let scratch = Scratch::new("screens-mixer");
    let mut harness = open(&scratch, WIDE);
    harness.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.right_zone_tab = "media".into();
    });
    harness.state_mut().open_mixer();
    harness.key_press_modifiers(CTRL, egui::Key::A);
    let mut seen = 0;
    for width in [1024.0, 1100.0, 1280.0, 1340.0, 1400.0, 1500.0, 1616.0, 1936.0] {
        harness.set_size(vec2(width, 916.0));
        harness.run_steps(8);
        let left = tab_rect(&harness, "Mixer").right();
        let Some(button) = ["Write into sounds…", "Q-Link"].iter().find_map(|name| harness.query_by_label(name)).map(|n| n.rect()) else { continue };
        for shape in shapes(&harness).filter(|s| matches!(s, Shape::Text(_))) {
            let at = shape.visual_bounding_rect();
            if button.y_range().contains(at.center().y) && at.left() > left && at.left() < button.left() {
                seen += 1;
                assert!(at.right() <= button.left(), "{width}: {at:?} runs over {button:?}");
            }
        }
    }
    assert!(seen > 2, "names were checked");
}

/// Owner, 2026-12-23: a lit box around the difficulty you hear, blue for the open one, yellow for S.
#[test]
fn the_speaker_of_the_difficulty_you_hear_has_a_lit_box() {
    let _palette = palette_lock();
    let scratch = Scratch::new("screens-speaker");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness_with_size(&scratch, WIDE);
    open_copied_map_to_overview(&mut harness, hard);
    settle_overview(&mut harness);
    let speaker = |harness: &Harness<'_, Native>, version: &str| harness.get_by_label(&crate::overview_screen::listen::s_label(version)).rect();
    let boxed = |harness: &Harness<'_, Native>, at: Rect| {
        shapes(harness).find_map(|s| match s {
            Shape::Path(p) if p.fill.a() == 255 && at.expand(1.0).contains_rect(Rect::from_points(&p.points)) => Some(p.fill),
            _ => None,
        })
    };
    let (blue, ..) = crate::ribbon::active_face(&theme::palette());
    let [hard, normal] = ["Hard", "Normal"].map(|version| speaker(&harness, version));
    assert_eq!([boxed(&harness, hard), boxed(&harness, normal)], [Some(blue), None]);
    click_at(&mut harness, normal.center(), 1);
    settle_overview(&mut harness);
    harness.run_steps(4);
    let [hard, normal] = ["Hard", "Normal"].map(|version| speaker(&harness, version));
    let yellow = boxed(&harness, normal).expect("a box around the one you hear");
    assert!(yellow.r() > yellow.b() && yellow != blue, "{yellow:?}");
    assert_eq!(boxed(&harness, hard), None);
}

#[test]
fn small_buttons_are_easy_to_hit() {
    let scratch = Scratch::new("screens-sizes");
    let mut harness = open(&scratch, WIDE);
    let least = |harness: &Harness<'_, Native>, name: &str| {
        let size = harness.get_by_label(name).rect().size();
        assert!(size.x >= 24.0 && size.y >= 24.0, "{name}: {size:?}");
    };
    least(&harness, crate::header::SAVE_OPTIONS);
    let (ctx, frame) = (harness.ctx.clone(), harness.ctx.cumulative_frame_nr());
    let native = harness.state_mut();
    let info = (0..100).find_map(|i| native.app.slider_body_info(i)).unwrap();
    native.view.slider_lanes.tick_popover =
        Some((info.index, info.tick_times_ms.first().copied().unwrap_or(0.0), egui::pos2(630., 250.), frame, native.app.document_generation()));
    ctx.request_repaint();
    harness.run_steps(3);
    least(&harness, "▶");
}
