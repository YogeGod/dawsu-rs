//! Look round, part 4 (owner, 2026-12-23): the rest, screen by screen. Lit toolbar buttons are one
//! soft blue, selected hits are pink, windows keep their size and stay inside a small window, and
//! small buttons are easy to hit.

use super::color_schemes::{face_and_icon, shapes};
use super::overview_screen::{click_at, four_diff_mapset, settle_overview};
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

/// The colors of every painted text that is exactly `text`.
fn inks(harness: &Harness<'_, Native>, text: &str) -> Vec<Color32> {
    let ink = |t: &egui::epaint::TextShape| t.override_text_color.unwrap_or(t.galley.job.sections[0].format.color);
    let found = shapes(harness).filter_map(|s| match s {
        Shape::Text(t) if t.galley.job.text == text => Some(match ink(t) {
            Color32::PLACEHOLDER => t.fallback_color,
            ink => ink,
        }),
        _ => None,
    });
    found.collect()
}

fn face(harness: &Harness<'_, Native>, label: &str) -> (Color32, Color32) {
    face_and_icon(harness, harness.get_by_label(label).rect().center())
}

#[test]
fn every_lit_toolbar_button_is_the_same_soft_blue() {
    let _palette = palette_lock();
    let scratch = Scratch::new("screens-lit");
    let mut harness = open(&scratch, WIDE);
    let (fill, _, ink) = crate::ribbon::active_face(&theme::palette());
    // A tool from the list behind the small arrow shows beside it.
    harness.state_mut().app.set_tool(dawsu_editor::tools::ToolKind::Ramp);
    harness.run_steps(4);
    let more = harness.get_by_label("▾").rect();
    assert_eq!(face_and_icon(&harness, more.left_center() + vec2(15.0, 0.0)), (fill, ink), "Ramp");
    harness.state_mut().open_keysounds_mode();
    harness.run_steps(3);
    let native = harness.state_mut();
    native.roll.ghosts = true;
    native.roll.typing.enabled = true;
    native.app.update_preferences(|p| p.return_on_stop = true);
    harness.run_steps(3);
    for (label, on) in [("Follow", !harness.state().follow.mode.is_off()), ("Center", harness.state().follow.centre)] {
        if !on {
            harness.get_by_label(label).click();
            harness.run_steps(3);
        }
    }
    for label in ["Follow", "Center", "Return on stop", "Ghosts", "Typing", "Left Inspector"] {
        assert_eq!(face(&harness, label), (fill, ink), "{label}");
    }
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

/// One icon, one meaning: the stacked layers are Default hitsounding.
#[test]
fn ghosts_has_an_icon_of_its_own() {
    let scratch = Scratch::new("screens-ghosts");
    let mut harness = open(&scratch, WIDE);
    harness.state_mut().open_keysounds_mode();
    harness.run_steps(3);
    let at = harness.get_by_label("Ghosts").rect();
    let drawn: Vec<_> = shapes(&harness)
        .filter_map(|s| match s {
            Shape::Mesh(m) if at.contains_rect(m.calc_bounds()) => Some(m.texture_id),
            _ => None,
        })
        .collect();
    let icon = |name: &str| crate::chrome::icon(&harness.ctx, name).unwrap().id();
    assert_eq!(drawn, [icon("Ghosts")]);
    assert_ne!(icon("Ghosts"), icon("Layers"));
}

#[test]
fn the_number_of_selected_hits_is_pink_everywhere() {
    let _palette = palette_lock();
    let scratch = Scratch::new("screens-pink");
    let mut harness = open(&scratch, WIDE);
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(3);
    let count = selection_count(harness.state());
    assert!(count > 1);
    let found = inks(&harness, &format!("{count} hits selected"));
    let pink = |c: &Color32| c.r() > 200 && c.g() < 180 && c.b() < 200;
    assert!(found.len() >= 2, "in the status bar and the Inspector: {found:?}");
    assert!(found.iter().all(pink), "{found:?}");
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
fn lane_options_opens_under_its_button_and_stays_in_a_small_window() {
    let scratch = Scratch::new("screens-lane-options");
    let mut harness = open(&scratch, SMALL);
    let button = harness.get_by_label("Lane options").rect();
    harness.key_press_modifiers(CTRL, egui::Key::F);
    harness.run_steps(6);
    let area = popover(&harness, button);
    assert!(area.left() >= 7.9 && area.right() <= SMALL.x - 7.9 && area.bottom() <= SMALL.y - 7.9, "{area:?}");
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

/// It planned 276 px and grew to 600, over the edge of a small window. It is 300 px now.
#[test]
fn the_color_box_is_as_narrow_as_planned() {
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

/// Below the ruler and the sections, so it covers no bar numbers and no names.
#[test]
fn the_flag_where_you_stopped_stands_on_the_song_row() {
    let (band, lanes) = (Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(500., 30.)), Rect::from_min_max(egui::pos2(0., 48.), egui::pos2(500., 200.)));
    let mut harness = Harness::builder().with_size(vec2(500., 220.)).with_context_setup(theme::apply).build_ui(move |ui| {
        crate::overview_screen::screen::stopped_flag(ui, band, lanes, 100., &theme::palette());
    });
    harness.run_steps(2);
    let words = harness.output().shapes.iter().find(|c| matches!(&c.shape, Shape::Text(t) if t.galley.job.text == crate::overview_screen::screen::STOPPED));
    assert!(words.unwrap().shape.visual_bounding_rect().top() >= lanes.top());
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

/// A step you skipped is a hint, not an error.
#[test]
fn a_skipped_step_is_a_yellow_hint() {
    assert_eq!(crate::toasts::error_tone("Load a Drum VST3 instrument first."), "warning");
    assert_eq!(crate::toasts::error_tone("The disk is full."), "error");
    let _palette = palette_lock();
    let scratch = Scratch::new("screens-hint");
    let mut harness = open(&scratch, WIDE);
    let p = theme::palette();
    for (text, ink) in [("Load a Drum VST3 instrument first.", p.warning), ("The disk is full.", p.error)] {
        harness.state_mut().app.set_error(Some(text.into()));
        harness.run_steps(3);
        let found = inks(&harness, text);
        assert!(found.contains(&ink), "{text}: {found:?}");
    }
}
