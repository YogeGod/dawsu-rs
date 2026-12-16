//! Headless `egui_kittest` user journeys for the Slider sounds drawer:
//! - Expand collapsible `Slider sounds` drawer directly below `Song · objects`.
//! - Timeline grid lines paint across the open drawer, pixel-aligned with the timeline.
//! - Slider body bars paint as osu!-style stadium tracks with round caps and no text pills inside.
//! - Toggle `sliderwhistle` via `Draw` tool + `Alt + Left-click` and `Select` tool + `Double Left-click`.
//! - Click a `slidertick` dot to open the tick editor, change native set / custom index / reset,
//!   and browse-import a custom audio file without overwriting existing samples.

use super::{DEFAULT_WITH_OVERVIEW, build_harness_with_size, open_copied_map};
use dawsu_editor::tools::ToolKind;
use dawsu_foundation::SampleSet;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, PointerButton};
use egui_kittest::kittest::Queryable;
use std::fs;

const SLIDER_TEST_MAP: &str = concat!(
    "osu file format v14\r\n",
    "[General]\r\nMode:0\r\n",
    "[Metadata]\r\nTitle:SliderLanes\r\nArtist:Test\r\nVersion:Hard\r\n",
    "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
    "[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n",
    "[HitObjects]\r\n",
    "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\r\n",
);

fn open_slider_map(scratch: &Scratch) -> egui_kittest::Harness<'static, crate::Native> {
    let map = scratch.path("SliderLanes.osu");
    fs::write(&map, SLIDER_TEST_MAP).unwrap();
    let mut h = build_harness_with_size(scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    h
}

fn expand_drawer(h: &mut egui_kittest::Harness<'_, crate::Native>) {
    let header_pos = {
        let s = h.state();
        let tl = s.view.drop_geom.timeline;
        let song_bottom = tl.top() + crate::timeline::RULER_H + s.view.song_height;
        egui::pos2(tl.left() + 40.0, song_bottom + crate::slider_lanes::HEADER_H * 0.5)
    };
    assert!(
        header_pos.y > h.state().view.drop_geom.timeline.top() + crate::timeline::RULER_H + h.state().view.song_height,
        "Slider sounds header must sit below the Song objects row"
    );
    h.input_mut().events.push(Event::PointerMoved(header_pos));
    h.input_mut().events.push(Event::PointerButton { pos: header_pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos: header_pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(h.state().app.preferences().slider_samples_drawer_open, "clicking header must expand Slider sounds drawer");
}

fn flatten_shapes(h: &egui_kittest::Harness<'_, crate::Native>) -> Vec<egui::Shape> {
    fn visit(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| visit(s, out)),
            other => out.push(other.clone()),
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut out);
    }
    out
}

fn minimal_pcm_wav(sample_value: i16) -> Vec<u8> {
    let samples = 64u32;
    let data_bytes = samples * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&44_100u32.to_le_bytes());
    wav.extend_from_slice(&(44_100u32 * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..samples {
        let v = if i % 2 == 0 { sample_value } else { -sample_value };
        wav.extend_from_slice(&v.to_le_bytes());
    }
    wav
}

#[test]
fn slider_samples_drawer_alt_click_draw_double_click_select_and_tick_override() {
    let scratch = Scratch::new("kittest-slider-samples-lanes");
    let mut h = open_slider_map(&scratch);

    assert!(!h.state().app.preferences().slider_samples_drawer_open, "drawer starts collapsed by default");
    expand_drawer(&mut h);

    // 1. Draw tool + Alt + Left-click on `sliderwhistle` lane enables whistle bar.
    h.state_mut().app.set_tool(ToolKind::Draw);
    h.run_steps(1);
    let whistle_pos = {
        let s = h.state();
        let tl = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let info = s.app.slider_body_info(0).unwrap();
        let mid_ms = (info.start_ms + info.end_ms) * 0.5;
        let song_bottom = tl.top() + crate::timeline::RULER_H + s.view.song_height;
        let y = song_bottom + crate::slider_lanes::HEADER_H + crate::slider_lanes::lane_h(&s.app) * 1.5;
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

#[test]
fn slider_samples_drawer_paints_aligned_timeline_grid_lines() {
    let _palette = super::palette_lock();
    let scratch = Scratch::new("kittest-slider-samples-grid");
    let mut h = open_slider_map(&scratch);
    expand_drawer(&mut h);

    let p = crate::theme::palette();
    let grid_colors = [p.grid_bar, p.grid_beat, p.grid_sub];
    let (grid_rect, time_left, expected_xs) = {
        let s = h.state();
        let tl = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let song_bottom = tl.top() + crate::timeline::RULER_H + s.view.song_height;
        let y0 = song_bottom + crate::slider_lanes::HEADER_H;
        let drawer_bottom = y0 + 3.0 * crate::slider_lanes::lane_h(&s.app);
        let grid_rect = egui::Rect::from_min_max(egui::pos2(time_left, y0), egui::pos2(tl.right(), drawer_bottom));
        let spec = crate::grid::Spec::of(s.app.document().unwrap());
        let width = (tl.right() - time_left).max(0.0);
        let marks = crate::grid::lane_marks(&spec, s.view.start_ms, s.view.start_ms + f64::from(width) * s.view.ms_per_px, 1.0 / s.view.ms_per_px);
        let xs: Vec<f32> = marks.into_iter().map(|m| time_left + m.x.round() + 0.5).filter(|&x| x >= time_left && x <= tl.right()).collect();
        (grid_rect, time_left, xs)
    };
    assert!(!expected_xs.is_empty(), "fixture must have visible beat/bar grid marks");

    let shapes = flatten_shapes(&h);
    let drawer_grid_xs: Vec<f32> = shapes
        .iter()
        .filter_map(|shape| match shape {
            egui::Shape::LineSegment { points, stroke }
                if grid_colors.contains(&stroke.color)
                    && (points[0].x - points[1].x).abs() < 0.01
                    && (points[0].y.min(points[1].y) - grid_rect.top()).abs() < 1.0
                    && (points[0].y.max(points[1].y) - grid_rect.bottom()).abs() < 1.0 =>
            {
                Some(points[0].x)
            }
            _ => None,
        })
        .collect();

    assert!(!drawer_grid_xs.is_empty(), "open Slider sounds drawer must paint vertical timeline grid lines across its rows");
    assert!(drawer_grid_xs.iter().all(|&x| x >= time_left - 0.5), "grid lines must stay clipped to the timeline area right of header: {drawer_grid_xs:?}");
    for expected_x in &expected_xs {
        assert!(drawer_grid_xs.iter().any(|&x| (x - expected_x).abs() < 0.5), "expected drawer grid line aligned at x={expected_x}, found {drawer_grid_xs:?}");
    }
}

#[test]
fn slider_samples_bars_are_osu_stadium_shapes_without_noisy_text_pills() {
    let _palette = super::palette_lock();
    let scratch = Scratch::new("kittest-slider-samples-osu-bars");
    let mut h = open_slider_map(&scratch);
    expand_drawer(&mut h);
    h.state_mut().app.toggle_slider_whistle_lane(0, SampleSet::Soft).unwrap();
    // Move pointer away from the drawer so no hover tooltip sits over the bars.
    h.input_mut().events.push(Event::PointerMoved(egui::Pos2::ZERO));
    h.run_steps(2);

    let p = crate::theme::palette();
    let (slide_rect, whistle_rect, x1, x2) = {
        let s = h.state();
        let tl = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let song_bottom = tl.top() + crate::timeline::RULER_H + s.view.song_height;
        let y0 = song_bottom + crate::slider_lanes::HEADER_H;
        let lh = crate::slider_lanes::lane_h(&s.app);
        let info = s.app.slider_body_info(0).unwrap();
        (
            egui::Rect::from_min_max(egui::pos2(time_left, y0), egui::pos2(tl.right(), y0 + lh)),
            egui::Rect::from_min_max(egui::pos2(time_left, y0 + lh), egui::pos2(tl.right(), y0 + 2.0 * lh)),
            time_left + s.view.x_of(info.start_ms),
            time_left + s.view.x_of(info.end_ms),
        )
    };
    let expected_track_fill = crate::wave::track_shade(p.accent);
    let shapes = flatten_shapes(&h);

    let has_stadium_in = |row: egui::Rect| {
        shapes.iter().any(|s| match s {
            egui::Shape::Rect(r) => {
                r.fill == expected_track_fill
                    && row.contains(r.rect.center())
                    && f32::from(r.corner_radius.nw) >= (r.rect.height() * 0.5).floor() - 1.0
                    && f32::from(r.corner_radius.nw) > f32::from(crate::theme::RADIUS_SMALL)
            }
            _ => false,
        })
    };
    assert!(has_stadium_in(slide_rect), "Slide bar must render as a fully rounded osu!-style stadium track with track_shade fill");
    assert!(has_stadium_in(whistle_rect), "Slide whistle bar must render as a fully rounded osu!-style stadium track with track_shade fill");

    let has_endcap = |row: egui::Rect, target_x: f32| {
        shapes.iter().any(|s| match s {
            egui::Shape::Circle(c) => row.contains(c.center) && (c.center.x - target_x).abs() < 1.5 && c.fill == p.accent,
            _ => false,
        })
    };
    assert!(has_endcap(slide_rect, x1) && has_endcap(slide_rect, x2), "Slide bar must paint osu!-style circular head & tail endcaps");
    assert!(has_endcap(whistle_rect, x1) && has_endcap(whistle_rect, x2), "Slide whistle bar must paint osu!-style circular head & tail endcaps");

    let bar_texts: Vec<String> = shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) if slide_rect.contains(t.pos) || whistle_rect.contains(t.pos) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(bar_texts.is_empty(), "slider bars must not paste noisy text labels inside the timeline rows: {bar_texts:?}");
}

#[test]
fn clicking_slider_tick_dot_opens_popover_and_changes_tick_sample() {
    let scratch = Scratch::new("kittest-slider-tick-popover");
    let ext_scratch = Scratch::new("kittest-slider-tick-import-src");
    let mut h = open_slider_map(&scratch);
    expand_drawer(&mut h);

    let (tick_ms, tick_pos) = {
        let s = h.state();
        let tl = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let song_bottom = tl.top() + crate::timeline::RULER_H + s.view.song_height;
        let y = song_bottom + crate::slider_lanes::HEADER_H + crate::slider_lanes::lane_h(&s.app) * 2.5;
        let tick_ms = s.app.slider_body_info(0).unwrap().tick_times_ms[0];
        (tick_ms, egui::pos2(time_left + s.view.x_of(tick_ms), y))
    };

    assert!(h.state().view.slider_lanes.tick_popover.is_none(), "tick popover starts closed");
    h.input_mut().events.push(Event::PointerMoved(tick_pos));
    h.input_mut().events.push(Event::PointerButton { pos: tick_pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos: tick_pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(h.state().view.slider_lanes.tick_popover.is_some(), "clicking a slider tick dot must open the tick sample popover");

    // 1. Change native set to Drum via popover button.
    h.get_by_label("Tick set Drum").click();
    h.run_steps(2);
    assert_eq!(h.state().app.slider_body_info(0).unwrap().set, Some(SampleSet::Drum));
    assert_eq!(h.state().app.slider_tick_override_at(tick_ms), None);

    // 2. Pick custom index 3 via popover index row.
    h.get_by_label("Custom tick index 3").click();
    h.run_steps(2);
    assert_eq!(h.state().app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 3)));

    // 3. Reset to default clears the override.
    h.get_by_label("Reset to default").click();
    h.run_steps(2);
    assert_eq!(h.state().app.slider_tick_override_at(tick_ms), None);

    // 4. Browse audio file imports as drum-slidertick2.wav and never overwrites existing files.
    let wav_a_bytes = minimal_pcm_wav(8_000);
    let wav_b_bytes = minimal_pcm_wav(16_000);
    let src_a = ext_scratch.path("custom_tick_a.wav");
    let src_b = ext_scratch.path("custom_tick_b.wav");
    fs::write(&src_a, &wav_a_bytes).unwrap();
    fs::write(&src_b, &wav_b_bytes).unwrap();

    crate::slider_lanes::TICK_SAMPLE_FILE_FOR_TEST.with(|slot| *slot.borrow_mut() = Some(src_a));
    h.get_by_label("Browse audio file…").click();
    h.run_steps(2);
    assert_eq!(h.state().app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)));
    assert!(
        h.state().app.custom_slidertick_samples().iter().any(|(set, idx, name)| *set == SampleSet::Drum && *idx == 2 && name == "drum-slidertick2.wav"),
        "imported tick sample must appear in custom_slidertick_samples()"
    );
    assert!(!scratch.path("drum-slidertick2.wav").exists(), "import must wait for Save");

    crate::slider_lanes::TICK_SAMPLE_FILE_FOR_TEST.with(|slot| *slot.borrow_mut() = Some(src_b));
    h.get_by_label("Browse audio file…").click();
    h.run_steps(2);
    assert_eq!(h.state().app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 3)));
    assert!(!scratch.path("drum-slidertick3.wav").exists());
    h.state_mut().app.command("undo");
    assert_eq!(h.state().app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)));
    h.state_mut().app.save();
    super::settle_jobs(&mut h, "save first staged tick");
    assert_eq!(fs::read(scratch.path("drum-slidertick2.wav")).unwrap(), wav_a_bytes);
    assert!(!scratch.path("drum-slidertick3.wav").exists(), "undone import must stay out of the mapset");
    h.state_mut().app.command("redo");
    h.state_mut().app.save();
    super::settle_jobs(&mut h, "save second staged tick");
    assert_eq!(fs::read(scratch.path("drum-slidertick3.wav")).unwrap(), wav_b_bytes);
}

const MULTI_SLIDER_TEST_MAP: &str = concat!(
    "osu file format v14\r\n",
    "[General]\r\nMode:0\r\n",
    "[Metadata]\r\nTitle:SliderMulti\r\nArtist:Test\r\nVersion:Hard\r\n",
    "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
    "[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n",
    "[HitObjects]\r\n",
    "100,100,1000,2,0,L|240:100,1,140,0|0,0:0|0:0,0:0:0:0:\r\n",
    "100,100,1800,2,0,L|240:100,1,140,0|0,0:0|0:0,0:0:0:0:\r\n",
    "100,100,2600,2,0,L|240:100,1,140,0|0,0:0|0:0,0:0:0:0:\r\n",
);

#[test]
fn slider_samples_multi_select_group_edit_inspector_and_cycle_tint() {
    let _palette = super::palette_lock();
    let scratch = Scratch::new("kittest-slider-multi-select");
    let map = scratch.path("SliderMulti.osu");
    fs::write(&map, MULTI_SLIDER_TEST_MAP).unwrap();
    let mut h = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().app.update_preferences(|p| p.show_inspector = true);
    h.state_mut().app.set_tool(ToolKind::Select);
    h.run_steps(2);
    expand_drawer(&mut h);

    let bar_center = |h: &egui_kittest::Harness<'_, crate::Native>, body_idx: usize| {
        let s = h.state();
        let tl = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let info = s.app.slider_body_info(body_idx).unwrap();
        let mid_ms = (info.start_ms + info.end_ms) * 0.5;
        let song_bottom = tl.top() + crate::timeline::RULER_H + s.view.song_height;
        let y = song_bottom + crate::slider_lanes::HEADER_H + crate::slider_lanes::lane_h(&s.app) * 0.5;
        egui::pos2(time_left + s.view.x_of(mid_ms), y)
    };

    // 1. Click slider 0, then Ctrl+Click slider 1 to multi-select both.
    let p0 = bar_center(&h, 0);
    h.input_mut().events.push(Event::PointerMoved(p0));
    h.input_mut().events.push(Event::PointerButton { pos: p0, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos: p0, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().view.slider_lanes.selected_bodies_vec(&h.state().app), vec![0]);

    let p1 = bar_center(&h, 1);
    h.input_mut().time = Some(h.ctx.input(|i| i.time) + 1.0);
    h.input_mut().events.push(Event::PointerMoved(p1));
    h.input_mut().events.push(Event::PointerButton { pos: p1, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::CTRL });
    h.input_mut().events.push(Event::PointerButton { pos: p1, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::CTRL });
    h.run_steps(3);
    assert_eq!(h.state().view.slider_lanes.selected_bodies_vec(&h.state().app), vec![0, 1]);

    // 2. Left Inspector shows multi-slider controls and edits slide set to Normal in ONE Undo step.
    assert!(h.query_by_label("Slider body sounds (2 sliders)").is_some(), "Left Inspector must show multi-slider body controls when 2+ sliders are selected");
    let hist_before = h.state().app.document().unwrap().composer.history.position();
    h.get_by_label("Slide & tick Normal").click();
    h.run_steps(2);
    assert_eq!(h.state().app.slider_body_info(0).unwrap().set, Some(SampleSet::Normal));
    assert_eq!(h.state().app.slider_body_info(1).unwrap().set, Some(SampleSet::Normal));
    assert_eq!(h.state().app.slider_body_info(2).unwrap().set, Some(SampleSet::Soft), "unselected slider must stay untouched");
    assert_eq!(h.state().app.document().unwrap().composer.history.position(), hist_before + 1, "group slide-set edit must record a single Undo step");

    // 3. Drawer whistle switch enables slide whistle on ALL selected sliders in ONE Undo step.
    let hist_w = h.state().app.document().unwrap().composer.history.position();
    h.get_by_label(crate::slider_lanes::WHISTLE_SWITCH_LABEL).click();
    h.run_steps(2);
    assert!(h.state().app.slider_body_info(0).unwrap().whistle);
    assert!(h.state().app.slider_body_info(1).unwrap().whistle);
    assert!(!h.state().app.slider_body_info(2).unwrap().whistle, "unselected slider must keep whistle off");
    assert_eq!(h.state().app.document().unwrap().composer.history.position(), hist_w + 1, "group whistle toggle must record a single Undo step");

    // Single Undo reverts whistle on both sliders; next Undo reverts slide set on both sliders.
    h.state_mut().app.command("undo");
    h.run_steps(2);
    assert!(!h.state().app.slider_body_info(0).unwrap().whistle && !h.state().app.slider_body_info(1).unwrap().whistle);
    h.state_mut().app.command("undo");
    h.run_steps(2);
    assert_eq!(h.state().app.slider_body_info(0).unwrap().set, Some(SampleSet::Soft));
    assert_eq!(h.state().app.slider_body_info(1).unwrap().set, Some(SampleSet::Soft));

    // 4. Esc clears selection; marquee drag selects all 3 sliders.
    h.input_mut().events.push(Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::Key { key: egui::Key::Escape, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(h.state().view.slider_lanes.selected_bodies.is_empty(), "Esc must clear slider drawer selection");

    let (m_start, m_end) = {
        let s = h.state();
        let tl = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let song_bottom = tl.top() + crate::timeline::RULER_H + s.view.song_height;
        let y0 = song_bottom + crate::slider_lanes::HEADER_H;
        let lh = crate::slider_lanes::lane_h(&s.app);
        let x_start = time_left + s.view.x_of(700.0);
        let x_end = time_left + s.view.x_of(3300.0);
        assert!(x_start > time_left && x_end < tl.right(), "marquee bounds must lie inside timeline");
        (egui::pos2(x_start, y0 + 4.0), egui::pos2(x_end, y0 + lh + 10.0))
    };
    h.input_mut().events.push(Event::PointerMoved(m_start));
    h.input_mut().events.push(Event::PointerButton { pos: m_start, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    h.input_mut().events.push(Event::PointerMoved(m_end));
    h.step();
    h.input_mut().events.push(Event::PointerButton { pos: m_end, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().view.slider_lanes.selected_bodies_vec(&h.state().app), vec![0, 1, 2]);

    // 5. Active cycle region paints the same cycle tint over the Slider sounds rows.
    h.state_mut().app.set_locators(1000.0, 2600.0, true);
    h.run_steps(2);
    let p = crate::theme::palette();
    let drawer_grid = {
        let s = h.state();
        let tl = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let y0 = tl.top() + crate::timeline::RULER_H + s.view.song_height + crate::slider_lanes::HEADER_H;
        egui::Rect::from_min_max(egui::pos2(time_left, y0), egui::pos2(tl.right(), y0 + 3.0 * crate::slider_lanes::lane_h(&s.app)))
    };
    let has_cycle_tint = flatten_shapes(&h).iter().any(|shape| match shape {
        egui::Shape::Rect(r) => {
            r.fill == p.cycle_tint && (r.rect.top() - drawer_grid.top()).abs() < 1.0 && (r.rect.bottom() - drawer_grid.bottom()).abs() < 1.0
        }
        _ => false,
    });
    assert!(has_cycle_tint, "active cycle region must light up the Slider sounds drawer rows with cycle_tint");

    // 6. When editing Slider sounds, Ctrl+A selects ONLY slider sounds (not hitsounds).
    h.input_mut().events.push(Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::Key { key: egui::Key::Escape, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(h.state().view.slider_lanes.selected_bodies.is_empty());
    // Click slider 0 to focus Slider sounds editing, then press Ctrl+A.
    let p0 = bar_center(&h, 0);
    h.input_mut().events.push(Event::PointerMoved(p0));
    h.input_mut().events.push(Event::PointerButton { pos: p0, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos: p0, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.input_mut().events.push(Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND });
    h.input_mut().events.push(Event::Key { key: egui::Key::A, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::COMMAND });
    h.run_steps(2);
    assert_eq!(
        h.state().view.slider_lanes.selected_bodies_vec(&h.state().app),
        vec![0, 1, 2],
        "Ctrl+A while editing Slider sounds must select all slider sounds"
    );
    assert!(h.state().app.document().unwrap().composer.selected.is_empty(), "Ctrl+A while editing Slider sounds must NOT select main-timeline hitsounds");
}
