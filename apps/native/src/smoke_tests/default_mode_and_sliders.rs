//! Headless `egui_kittest` user journeys for:
//! 1. Default Hitsounding mode (Hitsounds + Drums + Volume Line auto-switch/restore + zero mix)
//! 2. Direct Slider Body, Whistle & Tick editing (Song-bar right-click popover + Inspector mirror + Undo)
//! 3. Colorable & smoothly moveable sample-set folders (color + right-click Move up/down + Undo)

use super::{DEFAULT_WITH_OVERVIEW, build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
use crate::lanes::HeaderRow;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::compile::mix_reason;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, PointerButton};
use egui_kittest::kittest::Queryable;
use std::fs;

#[test]
fn default_hitsound_mode_toggles_line_volume_12_lanes_drums_kit_and_zero_mix() {
    let scratch = Scratch::new("kittest-default-hs-mode");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);

    assert!(!h.state().app.default_hitsound_mode());
    assert!(!h.state().app.preferences().volume_lane_line_mode);

    h.get_by_label("Default hitsounding").click();
    h.run_steps(3);

    assert!(h.state().app.default_hitsound_mode());
    assert!(h.state().app.preferences().volume_lane_line_mode, "toggling Default mode ON must switch bottom volume to Line mode");
    assert_eq!(h.state().lanes.rows.len(), 12, "Default mode must project exactly the 12 canonical skin lanes");
    assert_eq!(
        h.state().drums.active_map(&h.state().app).map(|m| m.name.as_str()),
        Some(dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME),
        "Drums tab must bind Default osu! kit while Default mode is active"
    );

    // Placing conflicting additions via public step-toggle API smart-swaps cleanly with zero MixReason.
    let soft_whistle = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
    let drum_clap = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
    let (row_sw, row_dc, first_ms) = {
        let doc = h.state().app.document().unwrap();
        let sw = doc.composer.lanes.iter().position(|l| l == &soft_whistle).unwrap();
        let dc = doc.composer.lanes.iter().position(|l| l == &drum_clap).unwrap();
        let ms = doc.composer.hitsounds().moments()[0].time().ms();
        (sw, dc, ms)
    };
    h.state_mut().app.toggle_step_hit(row_sw, first_ms);
    h.state_mut().app.toggle_step_hit(row_dc, first_ms);
    let m = &h.state().app.document().unwrap().composer.hitsounds().moments()[0];
    let layers: Vec<_> = m.hits().map(|l| (l.clone(), m.hit_volume(l))).collect();
    assert_eq!(mix_reason(&layers), None, "Default mode edits must never produce a MixReason");
    assert!(!m.has_hit_volume_overrides());

    // Toggle OFF restores prior volume mode.
    h.get_by_label("Default hitsounding").click();
    h.run_steps(3);
    assert!(!h.state().app.default_hitsound_mode());
    assert!(!h.state().app.preferences().volume_lane_line_mode, "toggling OFF must restore prior volume mode");
}

#[test]
fn slider_body_popover_and_inspector_mirror_edit_instantly_with_undo() {
    let scratch = Scratch::new("kittest-slider-body-popover");
    let map = scratch.path("SliderPopover.osu");
    let raw = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[Metadata]\r\nTitle:Slider\r\nArtist:Test\r\nVersion:Hard\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
        "[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n",
        "[HitObjects]\r\n",
        "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:\r\n",
    );
    fs::write(&map, raw).unwrap();
    let mut h = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);

    // Open popover directly via right-click on the slider span in the Song bar.
    let (timeline, time_left, song_top, song_h, x_mid) = {
        let s = h.state();
        let timeline = s.view.drop_geom.timeline;
        let time_left = s.view.drop_geom.time_left;
        let song_top = timeline.top() + crate::timeline::RULER_H + crate::slider_lanes::height(&s.app, false);
        let x_mid = time_left + s.view.x_of(1100.0);
        (timeline, time_left, song_top, s.view.song_height, x_mid)
    };
    assert!(x_mid > time_left && x_mid < timeline.right(), "slider midpoint must be visible on Song bar");
    let click_pos = egui::pos2(x_mid, song_top + song_h * 0.5);
    h.input_mut().events.push(Event::PointerMoved(click_pos));
    h.input_mut().events.push(Event::PointerButton { pos: click_pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos: click_pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(h.state().slider_popover.is_open(), "right-clicking a slider span on Song bar must open the slider popover");

    // Clicking Slide & tick Drum applies immediately without an Apply button.
    h.get_by_label("Slide & tick Drum").click();
    h.run_steps(2);
    assert_eq!(h.state().app.slider_body_info(0).unwrap().set, Some(SampleSet::Drum));

    // Escape closes popover.
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!h.state().slider_popover.is_open());

    // Selecting the slider shows the exact same instant controls in Left Inspector (no Apply body button).
    h.state_mut().app.command("selectAll");
    h.run_steps(2);
    assert!(h.query_by_label("Apply body").is_none(), "old Apply body button must be replaced by instant controls");
    h.get_by_label("Slide & tick Normal").click();
    h.run_steps(2);
    assert_eq!(h.state().app.slider_body_info(0).unwrap().set, Some(SampleSet::Normal));

    // Two Undos restore Drum then original Soft sample set.
    h.state_mut().app.command("undo");
    h.state_mut().app.command("undo");
    h.run_steps(2);
    assert_eq!(h.state().app.slider_body_info(0).unwrap().set, Some(SampleSet::Soft));
}

#[test]
fn sample_folder_color_and_right_click_move_up_undo_cleanly() {
    let scratch = Scratch::new("kittest-folder-color-move");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);

    // Color the Soft folder without dirtying the .osu file.
    h.state_mut().app.set_folder_color("soft", Some("#ef4444")).unwrap();
    h.run_steps(2);
    assert_eq!(h.state().lanes.folder_colours.get("soft").map(String::as_str), Some("#ef4444"));
    assert!(!h.state().app.document().unwrap().composer.dirty());

    // Right-click the second shown folder header body to open the folder context menu and click Move up.
    let (second_group, click_pos) = {
        let s = h.state();
        let outer = s.view.drop_geom.outer;
        let rows_top = s.view.drop_geom.rows_top;
        let row_h = s.view.drop_geom.row_h;
        let folders: Vec<(usize, String)> = s
            .lanes
            .header
            .iter()
            .enumerate()
            .filter_map(|(i, h)| match h {
                HeaderRow::Folder { group, .. } => Some((i, group.clone())),
                _ => None,
            })
            .collect();
        assert!(folders.len() >= 2, "need at least 2 sample-set folders");
        let (slot, grp) = &folders[1];
        let y = rows_top + (*slot as f32 + 0.5) * row_h;
        (grp.clone(), egui::pos2(outer.left() + 120.0, y))
    };
    h.input_mut().events.push(Event::PointerMoved(click_pos));
    h.input_mut().events.push(Event::PointerButton { pos: click_pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos: click_pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(h.state().folder_menu.is_open(), "right-clicking folder header must open folder context menu");

    h.get_by_label("Move up").click();
    h.run_steps(2);
    let shown = crate::folder_dnd::shown_folder_order(&h.state().lanes);
    assert_eq!(shown.first().map(String::as_str), Some(second_group.as_str()), "Move up must promote folder to first");

    // Two Undos revert both Move up and Folder color.
    h.state_mut().app.command("undo");
    h.state_mut().app.command("undo");
    h.run_steps(2);
    assert!(!h.state().lanes.folder_colours.contains_key("soft"));
}
