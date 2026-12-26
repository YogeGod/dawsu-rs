//! Double-clicks, Shift-clicks and the number pad.

use super::{DEFAULT_WITH_OVERVIEW, build_harness_with_size, click_now, open_copied_map, press};
use crate::Native;
use dawsu_editor::tools::ToolKind;
use dawsu_test_support::Scratch;
use eframe::egui::{Event, Key, Modifiers, pos2};
use egui_kittest::Harness;
use std::collections::BTreeSet;

/// Three sliders of 500 ms, at 1000, 1800 and 2600 ms.
const THREE_SLIDERS: &str = concat!(
    "osu file format v14\r\n",
    "[General]\r\nMode:0\r\n",
    "[Metadata]\r\nTitle:Clicks\r\nArtist:Test\r\nVersion:Hard\r\n",
    "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
    "[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n",
    "[HitObjects]\r\n",
    "100,100,1000,2,0,L|240:100,1,140\r\n",
    "100,100,1800,2,0,L|240:100,1,140\r\n",
    "100,100,2600,2,0,L|240:100,1,140\r\n",
);

fn open_three_sliders(scratch: &Scratch) -> Harness<'static, Native> {
    let map = scratch.path("Clicks.osu");
    std::fs::write(&map, THREE_SLIDERS).unwrap();
    let mut h = build_harness_with_size(scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    h
}

#[test]
fn a_double_click_on_one_of_three_selected_sliders_changes_all_three() {
    let scratch = Scratch::new("kittest-double-click-three-sliders");
    let mut h = open_three_sliders(&scratch);
    h.state_mut().app.set_slider_samples_drawer_open(true);
    h.state_mut().app.set_tool(ToolKind::Select);
    h.run_steps(2);
    let native = h.state_mut();
    native.view.slider_lanes.select_all(&native.app);
    h.step();

    // The slide whistle row of the second slider.
    let pos = {
        let Native { app, view, .. } = h.state();
        let rows = view.drop_geom.timeline.top() + crate::timeline::RULER_H + view.song_height + crate::slider_lanes::HEADER_H;
        pos2(view.drop_geom.time_left + view.x_of(2050.0), rows + crate::slider_lanes::lane_h(app) * 1.5)
    };
    let whistles = |h: &Harness<'_, Native>| [0, 1, 2].map(|body| h.state().app.slider_body_info(body).unwrap().whistle);
    let steps = |h: &Harness<'_, Native>| h.state().app.document().unwrap().composer.history.position();
    let before = steps(&h);
    h.input_mut().events.push(Event::PointerMoved(pos));
    for pressed in [true, false, true, false] {
        press(&mut h, pos, pressed);
    }
    h.run_steps(2);
    assert_eq!(whistles(&h), [true; 3], "all selected sliders get the slide whistle");
    assert_eq!(steps(&h), before + 1);
    h.state_mut().app.command("undo");
    assert_eq!(whistles(&h), [false; 3], "one Undo takes it back");
}

#[test]
fn a_shift_click_on_the_tail_keeps_the_slider_selected() {
    let scratch = Scratch::new("kittest-shift-click-tail");
    let mut h = open_three_sliders(&scratch);
    let click = |h: &mut Harness<'_, Native>, ms: f64, modifiers: Modifiers| {
        let view = &h.state().view;
        let y = view.drop_geom.timeline.top() + crate::timeline::RULER_H + view.song_height * 0.5;
        let pos = pos2(view.drop_geom.time_left + view.x_of(ms), y);
        h.input_mut().events.push(Event::ModifiersChanged(modifiers));
        click_now(h, pos, modifiers);
    };
    click(&mut h, 1000.0, Modifiers::NONE);
    click(&mut h, 1500.0, Modifiers::SHIFT);
    assert_eq!(h.state().app.selected_song_objects(), &BTreeSet::from([0]), "the slider stays selected");
    assert_eq!(h.state().view.selected_song_points, BTreeSet::from([(0, 1000), (0, 1500)]));

    click(&mut h, 1000.0, Modifiers::SHIFT);
    click(&mut h, 1500.0, Modifiers::SHIFT);
    assert!(h.state().app.selected_song_objects().is_empty(), "without a point the slider is out");
}

#[test]
fn the_number_pad_runs_its_own_commands_and_else_counts_as_the_digit() {
    let scratch = Scratch::new("kittest-number-pad");
    let mut h = open_three_sliders(&scratch);
    let app = &mut h.state_mut().app;
    app.choose_key_preset("DAW");
    app.set_tool(ToolKind::Draw);
    app.set_locators(1000.0, 2600.0, false);
    app.seek(2000.0);
    h.step();
    let press_on_pad = |h: &mut Harness<'_, Native>, code: i32, key: Key| {
        crate::input::KEYS_DOWN_FOR_TEST.set(vec![code]);
        h.key_press(key);
        h.run_steps(2);
        crate::input::KEYS_DOWN_FOR_TEST.set(Vec::new());
        (h.state().app.position_ms(), h.state().app.tool())
    };
    if cfg!(windows) {
        assert_eq!(press_on_pad(&mut h, 0x61, Key::Num1), (1000.0, ToolKind::Draw), "Numpad 1 jumps to the left locator");
    }
    assert_eq!(press_on_pad(&mut h, 0x63, Key::Num3).1, ToolKind::Erase, "Numpad 3 has no command of its own");
}
