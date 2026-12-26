//! Double-clicks, Shift-clicks and the number pad.

use super::color_schemes::shapes;
use super::shared_base_sound_sets::click_last;
use super::{DEFAULT_WITH_OVERVIEW, build_harness, build_harness_with_size, click_at, click_now, copy_synthetic_multi_diff, open_copied_map, press};
use crate::Native;
use crate::tools::KeysoundTool;
use dawsu_editor::tools::ToolKind;
use dawsu_test_support::Scratch;
use eframe::egui::{Event, Key, Modifiers, Shape, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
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

/// Presses a key of the number pad, which egui reports as the digit `key`.
fn press_on_pad(h: &mut Harness<'_, Native>, code: i32, key: Key) {
    crate::input::KEYS_DOWN_FOR_TEST.set(vec![code]);
    h.key_press(key);
    h.run_steps(2);
    crate::input::KEYS_DOWN_FOR_TEST.set(Vec::new());
}

/// Many lanes, the first two hidden, so a row on the screen has another number than its lane.
fn open_with_two_lanes_hidden(scratch: &Scratch) -> Harness<'static, Native> {
    let (source, _) = copy_synthetic_multi_diff(scratch);
    let mut h = build_harness_with_size(scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    let shown = h.state().lanes.rows.iter().skip(2).flat_map(|row| row.keys.clone()).collect();
    h.state_mut().lane_options.used = Some(shown);
    (h.state_mut().view.start_ms, h.state_mut().view.ms_per_px) = (2500.0, 2.0);
    h.run_steps(2);
    h
}

/// Where the lane or folder in `slot` crosses `ms`; below the last slot on the screen comes the volume lane.
fn place(h: &Harness<'_, Native>, slot: usize, ms: f64) -> eframe::egui::Pos2 {
    let geom = h.state().view.drop_geom;
    let y = if slot > geom.last_slot { geom.outer.bottom() + 40.0 } else { geom.rows_top + (slot as f32 + 0.5) * geom.row_h };
    pos2(geom.time_left + h.state().view.x_of(ms), y)
}

#[test]
fn a_hit_dragged_into_the_volume_lane_lands_in_the_last_lane_on_the_screen() {
    let scratch = Scratch::new("kittest-hit-into-volume");
    let mut h = open_with_two_lanes_hidden(&scratch);
    let last = h.state().view.drop_geom.last_slot;
    let lane = |h: &Harness<'_, Native>, slot: usize| match h.state().lanes.header[slot] {
        crate::lanes::HeaderRow::Lane(i) => h.state().lanes.rows[i].scene_row,
        ref other => panic!("no lane: {other:?}"),
    };
    let (from, to) = (lane(&h, last - 1), lane(&h, last));
    h.state_mut().app.set_tool(ToolKind::Select);
    for (fast, ms) in [(false, 3000.0), (true, 3250.0)] {
        assert_eq!(h.state_mut().app.paint_hits_on_lane(from, ms, ms), 1);
        h.run_steps(2);
        let (start, end) = (place(&h, last - 1, ms), place(&h, last + 1, ms + 500.0));
        if fast {
            // The last way of the mouse and the release come in one frame.
            h.input_mut().events.push(Event::PointerMoved(start));
            press(&mut h, start, true);
            h.input_mut().events.push(Event::PointerMoved(end));
            press(&mut h, end, false);
            h.run_steps(2);
        } else {
            super::drag(&mut h, eframe::egui::PointerButton::Primary, start, end);
        }
        let composer = &h.state().app.document().unwrap().composer;
        let moved = composer.hitsounds().moments().iter().find(|m| (m.time().ms() - ms - 500.0).abs() < 1.0);
        assert_eq!(moved.map(|m| [from, to].map(|row| m.has_hit(&composer.lanes[row]))), Some([false, true]), "in one frame: {fast}");
    }
}

#[test]
fn a_box_takes_the_lanes_it_covers_and_no_others() {
    use crate::lanes::HeaderRow;
    let scratch = Scratch::new("kittest-box-lanes");
    let mut h = open_with_two_lanes_hidden(&scratch);
    for row in h.state().lanes.shown() {
        assert_eq!(h.state_mut().app.paint_hits_on_lane(row, 3000.0, 3000.0), 1);
    }
    h.run_steps(2);

    let folders: Vec<usize> = (0..h.state().lanes.header.len()).filter(|&slot| matches!(h.state().lanes.header[slot], HeaderRow::Folder { .. })).collect();
    // The last lane on the screen.
    let (folder, last) = (folders[1], h.state().view.drop_geom.last_slot);
    assert!(folder > 2 && last > folder + 2, "{:?}", h.state().lanes.header);
    let lane = |h: &Harness<'_, Native>, slot: usize| match h.state().lanes.header[slot] {
        HeaderRow::Lane(i) => h.state().app.document().unwrap().composer.lanes[h.state().lanes.rows[i].scene_row].clone(),
        ref other => panic!("no lane: {other:?}"),
    };
    // From the folder down and up, down and back to it or up over it, and from the last lane but one into the volume lane.
    let boxes: [(&[usize], &[usize]); 5] = [
        (&[folder, folder + 2], &[folder + 1, folder + 2]),
        (&[folder, folder - 2], &[folder - 2, folder - 1]),
        (&[folder, folder + 1, folder], &[]),
        (&[folder, folder + 1, folder - 1], &[folder - 1]),
        (&[last - 1, last + 1], &[last - 1, last]),
    ];
    // Ramp works as Select on the lanes, but no box of it starts on a folder.
    for tool in [ToolKind::Select, ToolKind::Range, ToolKind::Ramp] {
        h.state_mut().app.set_tool(tool);
        h.run_steps(2);
        for (way, covered) in boxes {
            if tool == ToolKind::Ramp && way[0] == folder {
                continue;
            }
            let mut at = place(&h, way[0], 2800.0);
            h.input_mut().events.push(Event::PointerMoved(at));
            press(&mut h, at, true);
            for &slot in &way[1..] {
                at = place(&h, slot, 3200.0);
                h.input_mut().events.push(Event::PointerMoved(at));
                h.step();
            }
            press(&mut h, at, false);
            h.run_steps(2);
            let composer = &h.state().app.document().unwrap().composer;
            let taken: BTreeSet<_> = match tool {
                ToolKind::Range => composer.range_lanes.iter().cloned().collect(),
                _ => composer.selected.items().iter().map(|hit| hit.lane.clone()).collect(),
            };
            let expected: BTreeSet<_> = covered.iter().map(|&slot| lane(&h, slot)).collect();
            assert_eq!(taken, expected, "{tool:?} over the rows {way:?}");
        }
    }

    // The lanes scroll while the box is open: it still starts on its folder.
    h.state_mut().app.set_tool(ToolKind::Range);
    let (from, to) = (place(&h, folder, 2800.0), place(&h, folder + 3, 3200.0));
    h.input_mut().events.push(Event::PointerMoved(from));
    press(&mut h, from, true);
    h.input_mut().events.push(Event::PointerMoved(to));
    h.step();
    h.state_mut().view.row_scroll = h.state().view.drop_geom.row_h;
    h.run_steps(2);
    let folder_y = place(&h, folder, 2800.0).y;
    let boxed = |shape: &Shape| matches!(shape, Shape::Rect(r) if (r.rect.left() - from.x).abs() < 1.0 && (r.rect.right() - to.x).abs() < 1.0 && (r.rect.top() - folder_y).abs() < 1.0);
    assert!(shapes(&h).any(boxed), "no box from the folder at {folder_y}");
    press(&mut h, to, false);

    // Then a filter hides every lane.
    h.state_mut().lane_options.used = Some(Default::default());
    h.input_mut().events.push(Event::PointerMoved(from));
    h.run_steps(3);
    assert!(h.state().lanes.header.len() < folder);
}

#[test]
fn a_box_ends_at_the_mouse_also_on_a_folder_or_under_the_lanes() {
    use crate::lanes::HeaderRow;
    use dawsu_foundation::SampleIdentity;
    let scratch = Scratch::new("kittest-box-ends");
    let mut h = open_with_two_lanes_hidden(&scratch);
    for row in h.state().lanes.shown() {
        assert_eq!(h.state_mut().app.paint_hits_on_lane(row, 3000.0, 3000.0), 1);
    }
    h.run_steps(2);
    let lane = |h: &Harness<'_, Native>, slot: usize| match h.state().lanes.header[slot] {
        HeaderRow::Lane(i) => h.state().app.document().unwrap().composer.lanes[h.state().lanes.rows[i].scene_row].clone(),
        ref other => panic!("no lane: {other:?}"),
    };
    // The lanes that a box of `tool` over the slots of `way` takes.
    let taken = |h: &mut Harness<'_, Native>, tool: ToolKind, way: &[usize]| -> BTreeSet<SampleIdentity> {
        h.state_mut().app.set_tool(tool);
        h.run_steps(2);
        let mut at = place(h, way[0], 2800.0);
        h.input_mut().events.push(Event::PointerMoved(at));
        press(h, at, true);
        for &slot in &way[1..] {
            at = place(h, slot, 3200.0);
            h.input_mut().events.push(Event::PointerMoved(at));
            h.step();
        }
        press(h, at, false);
        h.run_steps(2);
        let composer = &h.state().app.document().unwrap().composer;
        match tool {
            ToolKind::Range => composer.range_lanes.iter().cloned().collect(),
            _ => composer.selected.items().iter().map(|hit| hit.lane.clone()).collect(),
        }
    };

    let is_folder = |h: &Harness<'_, Native>, slot: usize| matches!(h.state().lanes.header[slot], HeaderRow::Folder { .. });
    let folder = (1..h.state().lanes.header.len()).find(|&slot| is_folder(&h, slot)).unwrap();
    for tool in [ToolKind::Select, ToolKind::Range, ToolKind::Ramp] {
        // Past the folder and back onto it.
        for (start, past) in [(folder - 1, folder + 1), (folder + 1, folder - 1)] {
            assert_eq!(taken(&mut h, tool, &[start, past, folder]), [lane(&h, start)].into(), "{tool:?} from {start} over {past}");
        }
    }

    // A short list with free space under it.
    let few = h.state().lanes.rows.iter().skip(2).take(2).flat_map(|row| row.keys.clone()).collect();
    h.state_mut().lane_options.used = Some(few);
    h.state_mut().token = None;
    h.run_steps(2);
    let below = h.state().lanes.header.len() + 1;
    assert!(below + 1 < h.state().view.drop_geom.last_slot, "{:?}", h.state().lanes.header);
    let last = (0..below - 1).rev().find(|&slot| !is_folder(&h, slot)).unwrap();
    for tool in [ToolKind::Select, ToolKind::Range] {
        assert_eq!(taken(&mut h, tool, &[below, below + 1]), BTreeSet::new(), "{tool:?} under the lanes only");
        assert_eq!(taken(&mut h, tool, &[below, last]), [lane(&h, last)].into(), "{tool:?} from there up to the last lane");
        assert_eq!(taken(&mut h, tool, &[last, below]), [lane(&h, last)].into(), "{tool:?} from the last lane down");
    }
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
    press_on_pad(&mut h, 0x61, Key::Num1);
    let app = &h.state().app;
    assert_eq!((app.position_ms(), app.tool()), (1000.0, ToolKind::Draw), "Numpad 1 jumps to the left locator");
    press_on_pad(&mut h, 0x63, Key::Num3);
    assert_eq!(h.state().app.tool(), ToolKind::Erase, "Numpad 3 has no command of its own");
}

#[test]
fn numpad_0_held_down_stops_only_once() {
    let scratch = Scratch::new("kittest-number-pad-held");
    let mut h = open_three_sliders(&scratch);
    crate::input::KEYS_DOWN_FOR_TEST.set(vec![0x60]);
    // Without the key up between them, egui takes the second press for the first one held down.
    let after_press = |h: &mut Harness<'_, Native>| {
        h.state_mut().app.seek(2000.0);
        h.input_mut().events.push(Event::Key { key: Key::Num0, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
        h.state().app.position_ms()
    };
    assert_eq!([after_press(&mut h), after_press(&mut h)], [0.0, 2000.0], "stopped, a press goes to the start, and holding it does no more");
    crate::input::KEYS_DOWN_FOR_TEST.set(Vec::new());
}

#[test]
fn in_keysounds_a_number_pad_key_runs_the_command_you_gave_it() {
    use dawsu_editor::keys::{Key as EditorKey, KeyCombination};
    let scratch = Scratch::new("kittest-number-pad-keysounds");
    let mut h = open_three_sliders(&scratch);
    let native = h.state_mut();
    native.app.change_shortcut("addBookmark", Some(KeyCombination::plain(EditorKey::NumPad2))).unwrap();
    native.keys_mode = true;
    native.roll.tool = KeysoundTool::Select;
    h.run_steps(2);
    press_on_pad(&mut h, 0x62, Key::Num2);
    let native = h.state();
    assert_eq!((native.app.document().unwrap().bookmarks().len(), native.roll.tool), (1, KeysoundTool::Select), "Numpad 2 adds a bookmark");
    press_on_pad(&mut h, 0x63, Key::Num3);
    assert_eq!(h.state().roll.tool, KeysoundTool::Draw, "Numpad 3 has no command there");
}

#[test]
fn the_volume_tab_says_whose_curve_it_shows() {
    let scratch = Scratch::new("kittest-whose-curve");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().shared_base.show_window();
    h.run_steps(3);
    click_last(&mut h, "Volume");
    click_last(&mut h, "Add point at the playhead");
    let lines = |h: &Harness<'_, Native>| {
        let all = h.query_by_label("This curve is for all difficulties. Click a difficulty above to give it its own.");
        let shown = h.query_by_label("This is the curve for all difficulties. A change here is only for [Hard].");
        (all.is_some(), shown.is_some())
    };
    assert_eq!(lines(&h), (true, false), "no difficulty was clicked");

    let tab = shapes(&h).filter_map(|shape| match shape {
        Shape::Text(text) if text.galley.text() == "Hard" => Some(text.visual_bounding_rect().center()),
        _ => None,
    });
    let hard = tab.last().expect("the [Hard] tab of the window");
    click_at(&mut h, hard, 1);
    assert_eq!(lines(&h), (false, true), "[Hard] has no curve of its own");
    click_last(&mut h, "Clear curve");
    assert_eq!(lines(&h), (false, false), "now it has its own, an empty one");
}
