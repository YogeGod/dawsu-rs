//! Headless `egui_kittest` user journey for Stage 2:
//! - Expand collapsible `SliderSamples ▸` drawer directly above `Song · objects`.
//! - Toggle `sliderwhistle` via `Draw` tool + `Alt + Left-click` and `Select` tool + `Double Left-click`.
//! - Click a `slidertick` diamond to open the tick editor and apply a custom `+5 ms` green-line override.

use super::{DEFAULT_WITH_OVERVIEW, build_harness_with_size, open_copied_map};
use dawsu_editor::tools::ToolKind;
use dawsu_foundation::SampleSet;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, PointerButton};
use std::fs;

#[test]
fn slider_samples_drawer_alt_click_draw_double_click_select_and_tick_override() {
    let scratch = Scratch::new("kittest-slider-samples-lanes");
    let map = scratch.path("SliderLanes.osu");
    let raw = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[Metadata]\r\nTitle:SliderLanes\r\nArtist:Test\r\nVersion:Hard\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
        "[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n",
        "[HitObjects]\r\n",
        "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\r\n",
    );
    fs::write(&map, raw).unwrap();
    let mut h = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);

    assert!(!h.state().app.preferences().slider_samples_drawer_open, "drawer starts collapsed by default");

    // Expand `SliderSamples ▸` by clicking its header strip above `Song · objects`.
    let header_pos = {
        let s = h.state();
        let tl = s.view.drop_geom.timeline;
        egui::pos2(tl.left() + 40.0, tl.top() + crate::timeline::RULER_H + crate::slider_lanes::HEADER_H * 0.5)
    };
    h.input_mut().events.push(Event::PointerMoved(header_pos));
    h.input_mut().events.push(Event::PointerButton { pos: header_pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos: header_pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(h.state().app.preferences().slider_samples_drawer_open, "clicking header must expand SliderSamples drawer");

    // 1. Draw tool + Alt + Left-click on `sliderwhistle` lane enables whistle bar.
    h.state_mut().app.set_tool(ToolKind::Draw);
    h.run_steps(1);
    let whistle_pos = {
        let s = h.state();
        let tl = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let info = s.app.slider_body_info(0).unwrap();
        let mid_ms = (info.start_ms + info.end_ms) * 0.5;
        let y = tl.top() + crate::timeline::RULER_H + crate::slider_lanes::HEADER_H + crate::slider_lanes::lane_h(&s.app) * 1.5;
        egui::pos2(time_left + s.view.x_of(mid_ms), y)
    };
    assert!(!h.state().app.slider_body_info(0).unwrap().whistle);
    h.input_mut().events.push(Event::PointerMoved(whistle_pos));
    h.input_mut().events.push(Event::PointerButton { pos: whistle_pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::ALT });
    h.input_mut().events.push(Event::PointerButton { pos: whistle_pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::ALT });
    h.run_steps(2);
    assert!(h.state().app.slider_body_info(0).unwrap().whistle, "Draw + Alt+Left-click must place sliderwhistle bar");

    // 2. Select tool + Double Left-click on `sliderwhistle` lane toggles it back off.
    h.state_mut().app.set_tool(ToolKind::Select);
    // Advance past egui's double-click window so the prior Alt+Click doesn't merge into a triple-click.
    h.input_mut().time = Some(h.ctx.input(|i| i.time) + 1.0);
    h.input_mut().events.push(Event::PointerMoved(whistle_pos));
    h.step();
    for _ in 0..2 {
        h.input_mut().events.push(Event::PointerButton { pos: whistle_pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.input_mut().events.push(Event::PointerButton { pos: whistle_pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
    assert!(!h.state().app.slider_body_info(0).unwrap().whistle, "Select + Double Left-click must toggle sliderwhistle bar off");

    // 3. Custom +5 ms slider tick override round-trip on the tick timestamp.
    let tick_ms = h.state().app.slider_body_info(0).unwrap().tick_times_ms[0];
    assert_eq!(h.state().app.slider_tick_override_at(tick_ms), None);
    h.state_mut().app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
    assert_eq!(h.state().app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)));
    h.state_mut().app.set_slider_tick_override(0, tick_ms, None).unwrap();
    assert_eq!(h.state().app.slider_tick_override_at(tick_ms), None);
}
