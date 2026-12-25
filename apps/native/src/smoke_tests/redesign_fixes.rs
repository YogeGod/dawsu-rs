//! The owner's hand-test findings on the app redesign (2026-12-12), driven through real input:
//! the quit dialog, the slider sounds rows, the slider selection outline, the ruler corner, the
//! Focus | Studio switch in the top bar and the resizable toolbar groups.

use super::{build_harness, copy_synthetic_multi_diff, open_copied_map, step_until};
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::Duration;

/// A copied map with one unsaved edit, and the window's close button pressed: the quit dialog shows.
fn quit_dialog(scratch: &Scratch) -> Harness<'static, Native> {
    let (source, _) = copy_synthetic_multi_diff(scratch);
    let mut h = build_harness(scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    let lanes = h.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lanes).any(|row| h.state_mut().app.toggle_step_hit(row, 750.0)));
    h.run_steps(2);
    assert!(h.state().app.is_dirty());
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.run_steps(3);
    assert!(h.state().closing.asking, "a close with unsaved changes asks first");
    h
}

fn sent_close(h: &Harness<'_, Native>) -> bool {
    h.output().viewport_output.get(&egui::ViewportId::ROOT).is_some_and(|v| v.commands.contains(&egui::ViewportCommand::Close))
}

/// The footer was a band cut short after Save with the buttons hanging off the dialog's bottom
/// edge: every button sits inside the dialog, in one row, the last one at the dialog's inset.
#[test]
fn quit_dialog_buttons_sit_inside_the_dialog_in_one_row() {
    let scratch = Scratch::new("redesign-quit-layout");
    let h = quit_dialog(&scratch);
    let dialog = h.state().closing.dialog_rect.expect("the dialog was drawn");
    let rects: Vec<egui::Rect> = ["Cancel", "Quit without saving", "Save"].iter().map(|l| h.get_by_label(l).rect()).collect();
    for (label, r) in ["Cancel", "Quit without saving", "Save"].iter().zip(&rects) {
        assert!(dialog.shrink(4.0).contains_rect(*r), "{label} {r:?} must sit inside the dialog {dialog:?}");
        assert!(dialog.bottom() - r.bottom() >= 10.0, "{label} {r:?} needs room under it in the footer of {dialog:?}");
        assert!((r.center().y - rects[0].center().y).abs() < 0.5, "{label} is in the one footer row");
    }
    assert!(rects[0].right() < rects[1].left() && rects[1].right() < rects[2].left(), "Cancel, Quit without saving, Save from left to right");
    let inset = dialog.right() - rects[2].right();
    assert!((inset - f32::from(crate::theme::INSET)).abs() <= 2.0, "Save ends at the dialog's inset like the other dialogs, not {inset}");
}

#[test]
fn quit_dialog_cancel_escape_close_and_backdrop_keep_the_app_open() {
    let scratch = Scratch::new("redesign-quit-cancel");
    let mut h = quit_dialog(&scratch);
    let ask_again = |h: &mut Harness<'_, Native>| {
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        h.run_steps(3);
        assert!(h.state().closing.asking);
    };
    h.get_by_label("Cancel").click();
    h.step();
    assert!(!h.state().closing.asking && !h.state().closing.allowed && !sent_close(&h), "Cancel closes the dialog and keeps the app");
    ask_again(&mut h);
    h.key_press(egui::Key::Escape);
    h.step();
    assert!(!h.state().closing.asking && !h.state().closing.allowed && !sent_close(&h), "Esc is Cancel");
    ask_again(&mut h);
    h.get_by_label("Close").click();
    h.step();
    assert!(!h.state().closing.asking && !h.state().closing.allowed && !sent_close(&h), "the x is Cancel");
    ask_again(&mut h);
    let corner = egui::pos2(40.0, 860.0);
    h.input_mut().events.push(egui::Event::PointerMoved(corner));
    h.input_mut().events.push(egui::Event::PointerButton {
        pos: corner,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.input_mut().events.push(egui::Event::PointerButton {
        pos: corner,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    assert!(!h.state().closing.asking && !h.state().closing.allowed && !sent_close(&h), "a click beside the dialog is Cancel");
    assert!(h.state().app.is_dirty(), "nothing was saved or thrown away");
}

#[test]
fn quit_dialog_quit_without_saving_closes_the_window() {
    let scratch = Scratch::new("redesign-quit-discard");
    let mut h = quit_dialog(&scratch);
    h.get_by_label("Quit without saving").click();
    h.step();
    assert!(h.state().closing.allowed, "Quit without saving lets the window go");
    assert!(sent_close(&h), "Quit without saving asks the window to close");
    assert!(h.state().app.document().is_none(), "the difficulty is closed without saving");
}

#[test]
fn quit_dialog_save_saves_then_closes_the_window() {
    let scratch = Scratch::new("redesign-quit-save");
    let mut h = quit_dialog(&scratch);
    h.get_by_label("Save").click();
    step_until(&mut h, Duration::from_secs(60), |n| n.closing.allowed);
    assert!(sent_close(&h), "Save asks the window to close once the save is done");
}

/// One slider on a copied map, the "Slider sounds" rows shown.
fn slider_rows(scratch: &Scratch) -> Harness<'static, Native> {
    let map = scratch.path("SliderRows.osu");
    let raw = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[Metadata]\r\nTitle:SliderRows\r\nArtist:Test\r\nVersion:Hard\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
        "[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n",
        "[HitObjects]\r\n",
        "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\r\n",
    );
    std::fs::write(&map, raw).unwrap();
    let mut h = build_harness(scratch);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    h.get_by_label(crate::slider_lanes::HEADER_LABEL).click();
    h.run_steps(2);
    assert!(h.state().app.preferences().slider_samples_drawer_open, "the \"Slider sounds\" header opens the rows");
    h
}

/// The rows were "sliderslide / sliderwhistle / slidertick" with a "click dot" and a hint line in
/// the timeline. Now they read as the lanes below and their switch and set change the slider.
#[test]
fn slider_sounds_rows_switch_the_selected_sliders_whistle_and_set() {
    let scratch = Scratch::new("redesign-slider-rows");
    let mut h = slider_rows(&scratch);
    assert!(
        h.query_by_label(crate::slider_lanes::WHISTLE_SWITCH_LABEL).is_some_and(|n| n.accesskit_node().is_disabled()),
        "no slider selected: the switch cannot be used"
    );
    let object = h.state().app.slider_bodies_summary()[0].object;
    h.state_mut().app.select_song_object(object, false);
    h.run_steps(2);
    let set_before = h.state().app.slider_body_info(0).unwrap().set;
    h.get_by_label(crate::slider_lanes::WHISTLE_SWITCH_LABEL).click();
    h.run_steps(2);
    assert!(h.state().app.slider_body_info(0).unwrap().whistle, "the switch turns the slide whistle on");
    h.get_by_label(crate::slider_lanes::WHISTLE_SWITCH_LABEL).click();
    h.run_steps(2);
    assert!(!h.state().app.slider_body_info(0).unwrap().whistle, "and off again");
    h.get_by_label("Slide sample set").click();
    h.run_steps(2);
    let set_after = h.state().app.slider_body_info(0).unwrap().set;
    assert_ne!(set_after, set_before, "the Slide set pill changes the selected slider's set");
    let row_h = crate::slider_lanes::lane_h(&h.state().app);
    assert!((row_h - h.state().app.row_height().clamp(24.0, 30.0)).abs() < 0.01, "the rows take the lanes' height");
}

/// The corner left of the ruler was empty: it holds Lane options (opened under it) and Add lane.
#[test]
fn the_ruler_corner_holds_lane_options_and_add_lane() {
    let scratch = Scratch::new("redesign-ruler-corner");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    let corner = {
        let g = &h.state().view.drop_geom;
        egui::Rect::from_min_max(g.timeline.min, egui::pos2(g.time_left, g.timeline.top() + crate::timeline::RULER_H))
    };
    // Clicks the one button whose label has `label` inside the corner; returns its rect.
    let click_in_corner = |h: &Harness<'_, Native>, label: &str| {
        let hits: Vec<_> = h.query_all_by_label_contains(label).filter(|n| corner.contains_rect(n.rect())).collect();
        let all: Vec<egui::Rect> = h.query_all_by_label_contains(label).map(|n| n.rect()).collect();
        assert_eq!(hits.len(), 1, "one {label} button in the ruler corner {corner:?}, found {all:?}");
        hits[0].click();
        hits[0].rect()
    };
    let options = click_in_corner(&h, crate::timeline::corner::LANE_OPTIONS);
    h.run_steps(3);
    let collapse = h.get_by_label("Collapse sample layers").rect();
    assert!(
        (collapse.top() - options.bottom()).abs() < 60.0 && (collapse.left() - options.left()).abs() < 40.0,
        "the popover opens under the corner button: {collapse:?} vs {options:?}"
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.query_by_label("Collapse sample layers").is_none(), "Esc closes it");
    click_in_corner(&h, crate::timeline::corner::ADD_LANE);
    h.run_steps(3);
    assert!(h.state().add_lane.open, "+ Add lane opens the Add lane dialog");
    // Keysounds has no lane options: a Filter lanes request is dropped, not kept for Hitsounds.
    h.state_mut().add_lane.open = false;
    h.state_mut().keys_mode = true;
    h.run_steps(2);
    h.state_mut().app.command("filter");
    assert_eq!(h.state().app.requested_edit(), Some("filter"), "the command asks for the Lane options popover");
    h.run_steps(2);
    assert_eq!(h.state().app.requested_edit(), None, "Keysounds drops the Filter lanes request");
    h.state_mut().keys_mode = false;
    h.run_steps(3);
    assert!(h.query_by_label("Collapse sample layers").is_none(), "back in Hitsounds the popover stays closed");
    // The Overview screen has no toolbar: the request is dropped there too.
    h.key_press(egui::Key::F2);
    h.run_steps(3);
    h.state_mut().app.command("filter");
    h.run_steps(2);
    let left = h.state().app.requested_edit();
    h.key_press(egui::Key::F2);
    h.run_steps(3);
    assert!(left.is_none() && h.query_by_label("Collapse sample layers").is_none(), "Overview drops the request ({left:?})");
}

fn pointer(h: &mut Harness<'_, Native>, pos: egui::Pos2, pressed: Option<bool>) {
    h.input_mut().events.push(egui::Event::PointerMoved(pos));
    if let Some(pressed) = pressed {
        h.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.step();
}

/// A toolbar group's grip: drag it left and the group drops its labels (icons only), the other
/// groups keep theirs; the narrow group survives a restart; a double-click gives the labels back.
#[test]
fn a_toolbar_groups_grip_drags_it_to_icons_and_the_width_survives_a_restart() {
    use dawsu_application::WorkspacePreset;
    let scratch = Scratch::new("redesign-toolbar-group-grip");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    h.state_mut().app.set_workspace_preset(WorkspacePreset::Focus);
    open_copied_map(&mut h, source.clone());
    h.run_steps(6);
    let width = |h: &Harness<'_, Native>, label: &str| h.get_by_role_and_label(egui::accesskit::Role::Button, label).rect().width();
    assert!(width(&h, "Select") > 40.0 && width(&h, "Audition") > 40.0, "1600 Focus shows the labels first");
    let grip = h.get_by_role_and_label(egui::accesskit::Role::Splitter, "Resize Tools").rect().center();
    pointer(&mut h, grip, None);
    pointer(&mut h, grip, Some(true));
    for dx in [20.0, 60.0, 120.0] {
        pointer(&mut h, grip - egui::vec2(dx, 0.0), None);
    }
    pointer(&mut h, grip - egui::vec2(120.0, 0.0), Some(false));
    h.run_steps(6);
    assert!(width(&h, "Select") <= 30.0 && width(&h, "Draw") <= 30.0, "the dragged group shows icons only ({})", width(&h, "Select"));
    assert!(width(&h, "Audition") > 40.0, "the other groups keep their labels");
    let file = h.state().app.data_root().join(crate::toolbar_groups::FILE);
    let saved = crate::toolbar_groups::ToolbarGroups::read(h.state().app.data_root());
    assert!(saved.narrow.contains_key("tools"), "the release saves the narrow group to {}", file.display());
    assert!(!h.state().app.is_dirty(), "a toolbar width is not a map edit");

    // A restart reads the saved width back.
    drop(h);
    let mut h = build_harness(&scratch);
    h.state_mut().app.set_workspace_preset(WorkspacePreset::Focus);
    open_copied_map(&mut h, source);
    h.run_steps(6);
    assert!(width(&h, "Select") <= 30.0, "after a restart the group is still icons only");
    assert!(width(&h, "Audition") > 40.0, "after a restart the other groups keep their labels");

    // A double-click on the grip gives the labels back and saves that.
    let grip = h.get_by_role_and_label(egui::accesskit::Role::Splitter, "Resize Tools").rect().center();
    pointer(&mut h, grip, None);
    for _ in 0..2 {
        pointer(&mut h, grip, Some(true));
        pointer(&mut h, grip, Some(false));
    }
    h.run_steps(6);
    assert!(width(&h, "Select") > 40.0, "a double-click gives the labels back");
    assert!(crate::toolbar_groups::ToolbarGroups::read(h.state().app.data_root()).narrow.is_empty(), "and saves it");
}

/// Owner bug on app-redesign-2: the snap divisor slider did nothing. In Grid mode a click and a
/// drag on it change the divisor; in Objects mode it is grayed out and a click changes nothing.
#[test]
fn the_snap_divisor_slider_picks_a_divisor_by_click_and_drag() {
    use dawsu_application::WorkspacePreset;
    for (preset, width) in [WorkspacePreset::Focus, WorkspacePreset::Studio]
        .into_iter()
        .flat_map(|p| [1024.0, 1152.0, 1280.0, 1366.0, 1440.0, 1536.0, 1600.0, 1920.0, 2560.0].map(move |w| (p, w)))
    {
        snap_slider_case(preset, width, &[]);
    }
}

/// The same with the owner's narrowed groups (their `toolbar-groups.json`: Snap, Vol and Audition
/// dragged to icons only).
#[test]
fn the_snap_divisor_slider_works_with_narrowed_groups() {
    use dawsu_application::WorkspacePreset;
    for (preset, width) in
        [WorkspacePreset::Focus, WorkspacePreset::Studio].into_iter().flat_map(|p| [1024.0, 1366.0, 1600.0, 1920.0, 2560.0].map(move |w| (p, w)))
    {
        snap_slider_case(preset, width, &["snap", "vol", "audition"]);
    }
}

fn snap_slider_case(preset: dawsu_application::WorkspacePreset, width: f32, narrow: &[&str]) {
    use dawsu_editor::tempo::SnapMode;
    use egui_kittest::kittest::NodeT;
    let scratch = Scratch::new(&format!("redesign-snap-slider-{preset:?}-{width}"));
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = super::build_harness_with_size(&scratch, egui::vec2(width, 900.0));
    h.state_mut().app.set_workspace_preset(preset);
    open_copied_map(&mut h, source);
    for key in narrow {
        crate::toolbar_groups::set_narrow_for_tests(&h.ctx, key);
    }
    h.run_steps(8);
    h.state_mut().app.set_snap_options(true, 1, 4, SnapMode::Grid);
    h.run_steps(4);
    let divisor = |h: &Harness<'_, Native>| h.state().scene.as_ref().expect("a scene").divisor;
    assert_eq!(divisor(&h), 4);
    let slider = h.get_by_label("Snap divisor").rect();
    assert!(!h.get_by_label("Snap divisor").accesskit_node().is_disabled(), "Grid mode: the slider works");
    // A click near the left end picks the first stop.
    let left = egui::pos2(slider.left() + 8.0, slider.center().y);
    pointer(&mut h, left, None);
    pointer(&mut h, left, Some(true));
    pointer(&mut h, left, Some(false));
    h.run_steps(4);
    let clicked = divisor(&h);
    assert_ne!(clicked, 4, "{preset:?} {width}: a click on the slider changes the divisor");
    // A drag to the right end picks the last stop.
    let right = egui::pos2(slider.right() - 8.0, slider.center().y);
    pointer(&mut h, left, Some(true));
    for t in [0.3, 0.6, 1.0] {
        pointer(&mut h, left + (right - left) * t, None);
    }
    pointer(&mut h, right, Some(false));
    h.run_steps(4);
    assert!(divisor(&h) > clicked, "{preset:?} {width}: a drag to the right picks a finer divisor ({} after {clicked})", divisor(&h));

    h.state_mut().app.set_snap_options(true, 1, 4, SnapMode::Objects);
    h.run_steps(4);
    assert!(h.get_by_label("Snap divisor").accesskit_node().is_disabled(), "Objects mode: the slider is grayed out");
    pointer(&mut h, left, None);
    pointer(&mut h, left, Some(true));
    pointer(&mut h, left, Some(false));
    h.run_steps(4);
    assert_eq!(divisor(&h), 4, "Objects mode: a click on the grayed slider changes nothing");
}

/// The rect of every transport button, and the lit or hover fills painted inside the transport.
fn transport_rects(h: &Harness<'_, Native>) -> (Vec<egui::Rect>, Vec<egui::Rect>) {
    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }
    let transport = crate::top_bar::last_transport_rect(&h.ctx).expect("transport drawn");
    let mut buttons: Vec<egui::Rect> = h
        .get_all_by_role(egui::accesskit::Role::Button)
        .map(|n| n.rect())
        .filter(|r| transport.contains_rect(*r) && r.height() >= 29.0 && r.height() <= 31.0)
        .collect();
    buttons.sort_by(|a, b| a.left().total_cmp(&b.left()));
    let p = crate::theme::palette();
    let mut shapes = Vec::new();
    for clipped in &h.output().shapes {
        flatten(&clipped.shape, &mut shapes);
    }
    let lit = shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) if (r.fill == p.selected || r.fill == p.hover) && transport.intersects(r.rect) && r.rect.top() < 60.0 => Some(r.rect),
            egui::Shape::Path(path) if (path.fill == p.selected || path.fill == p.hover) => {
                let r = path.visual_bounding_rect();
                (transport.intersects(r) && r.top() < 60.0).then_some(r)
            }
            _ => None,
        })
        .collect();
    (buttons, lit)
}

/// Owner bug: a lit transport button drew a box that stood out past the well. Stopped (Stop lit),
/// playing (Play lit) and hovered, every button keeps the same rect, and a lit or hovered fill
/// stays inside its own button.
#[test]
fn transport_buttons_keep_their_rects_when_lit_or_hovered() {
    let scratch = Scratch::new("redesign-transport-states");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    let mut seen: Option<Vec<egui::Rect>> = None;
    for (playing, hover) in [(false, false), (true, false), (false, true), (true, true)] {
        h.state_mut().app.set_simulated_playing_for_tests(Some(playing));
        h.run_steps(3);
        if hover {
            let stop = transport_rects(&h).0[3];
            pointer(&mut h, stop.center(), None);
            h.run_steps(2);
        } else {
            h.event(egui::Event::PointerGone);
            h.run_steps(2);
        }
        let (buttons, lit) = transport_rects(&h);
        assert!(buttons.len() >= 6, "the transport buttons are found: {buttons:?}");
        if let Some(first) = &seen {
            assert_eq!(&buttons, first, "playing {playing}, hover {hover}: the buttons keep their rects");
        }
        assert!(!lit.is_empty(), "playing {playing}: a lit button is painted");
        for fill in &lit {
            assert!(buttons.iter().any(|b| b.contains_rect(*fill)), "playing {playing}, hover {hover}: the fill {fill:?} stays inside one button {buttons:?}");
        }
        seen = Some(buttons);
    }
    // Pressed (button held down on Stop, released off the transport so nothing is clicked).
    let stop = transport_rects(&h).0[3];
    pointer(&mut h, stop.center(), None);
    pointer(&mut h, stop.center(), Some(true));
    h.run_steps(2);
    let (buttons, lit) = transport_rects(&h);
    assert_eq!(Some(&buttons), seen.as_ref(), "pressed: the buttons keep their rects");
    for fill in &lit {
        assert!(buttons.iter().any(|b| b.contains_rect(*fill)), "pressed: the fill {fill:?} stays inside one button {buttons:?}");
    }
    pointer(&mut h, egui::pos2(stop.center().x, 600.0), None);
    pointer(&mut h, egui::pos2(stop.center().x, 600.0), Some(false));
}

/// Transport buttons align vertically with the transport readout, the outer transport bar, and the
/// rest of the top bar, and a single connected outer border stroke wraps both the buttons well and
/// the readout well.
#[test]
fn transport_buttons_align_vertically_with_readout_and_outer_capsule() {
    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }
    let scratch = Scratch::new("redesign-transport-align-outline");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.run_steps(3);

    let transport = crate::top_bar::last_transport_rect(&h.ctx).expect("transport drawn");
    let (buttons, _) = transport_rects(&h);
    assert!(buttons.len() >= 6, "transport buttons drawn: {buttons:?}");
    let readout = h.get_by_role_and_label(egui::accesskit::Role::Button, "00:00.000").rect();
    let export = h.get_by_role_and_label(egui::accesskit::Role::Button, "Export…").rect();

    for (idx, btn) in buttons.iter().enumerate() {
        assert!(
            (btn.center().y - readout.center().y).abs() <= 1.0,
            "transport button[{idx}] center.y ({}) must match readout center.y ({})",
            btn.center().y,
            readout.center().y
        );
        assert!(
            (btn.center().y - transport.center().y).abs() <= 1.0,
            "transport button[{idx}] center.y ({}) must match outer bar center.y ({})",
            btn.center().y,
            transport.center().y
        );
    }
    assert!(
        (transport.center().y - export.center().y).abs() <= 1.0,
        "transport bar center.y ({}) must align vertically with top bar Export… ({})",
        transport.center().y,
        export.center().y
    );

    let p = crate::theme::palette();
    let mut shapes = Vec::new();
    for clipped in &h.output().shapes {
        flatten(&clipped.shape, &mut shapes);
    }
    let first_btn = buttons[0];
    let has_connected_outline = shapes.iter().any(|s| match s {
        egui::Shape::Rect(r) => r.stroke.width >= 0.5 && r.stroke.color == p.border && r.rect.contains_rect(first_btn) && r.rect.contains_rect(readout),
        egui::Shape::Path(path) => {
            let r = path.visual_bounding_rect();
            path.stroke.width >= 0.5 && path.stroke.color == egui::epaint::ColorMode::Solid(p.border) && r.contains_rect(first_btn) && r.contains_rect(readout)
        }
        _ => false,
    });
    assert!(
        has_connected_outline,
        "a single outer border stroke ({:?}) must wrap both transport buttons ({first_btn:?}) and readout ({readout:?}) inside {transport:?}",
        p.border
    );
}

/// Every filled rect the frame paints.
fn painted_fills(h: &Harness<'_, Native>) -> Vec<(egui::Rect, egui::Color32)> {
    fn flatten(shape: &egui::Shape, out: &mut Vec<(egui::Rect, egui::Color32)>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| flatten(s, out)),
            egui::Shape::Rect(r) if r.fill.a() > 0 => out.push((r.rect, r.fill)),
            egui::Shape::Path(p) if p.fill.a() > 0 => out.push((p.visual_bounding_rect(), p.fill)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        flatten(&clipped.shape, &mut out);
    }
    out
}

/// Owner rule (transport bug, 2026-12-13) for every other toggle and pill: hovered or held down,
/// a control keeps its rect, and each fill the new state adds stays inside the control.
#[test]
fn toggles_and_pills_stay_inside_their_rect_when_hovered_or_pressed() {
    use dawsu_editor::tempo::SnapMode;
    let scratch = Scratch::new("redesign-toggle-states");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = super::build_harness_with_size(&scratch, egui::vec2(1920.0, 900.0));
    open_copied_map(&mut h, source);
    h.state_mut().app.set_snap_options(true, 1, 4, SnapMode::Grid);
    h.run_steps(6);
    let labels = ["Time signatures", "Hitsounds", "Snap mode", "Compact toolbar", "Left Inspector", "Volume and Mixer", "Side Panel", "Follow"];
    let mut checked = 0;
    for label in labels {
        let Some(node) = h.query_all_by_label(label).find(|n| n.rect().top() < 100.0) else { continue };
        let rect = node.rect();
        h.event(egui::Event::PointerGone);
        h.run_steps(2);
        let idle = painted_fills(&h);
        for press in [None, Some(true)] {
            pointer(&mut h, rect.center(), None);
            if press.is_some() {
                pointer(&mut h, rect.center(), press);
            }
            h.run_steps(2);
            let now = h.query_all_by_label(label).find(|n| n.rect().top() < 100.0).expect("the control stays").rect();
            assert_eq!(now, rect, "{label} {press:?}: the control keeps its rect");
            for (fill, colour) in painted_fills(&h) {
                if !idle.contains(&(fill, colour)) && fill.intersects(rect) {
                    assert!(rect.expand(0.5).contains_rect(fill), "{label} {press:?}: the new fill {fill:?} stays inside {rect:?}");
                }
            }
            if press.is_some() {
                // Release off the toolbar so nothing is clicked.
                pointer(&mut h, egui::pos2(rect.center().x, 600.0), None);
                pointer(&mut h, egui::pos2(rect.center().x, 600.0), Some(false));
                h.run_steps(2);
            }
        }
        checked += 1;
    }
    assert!(checked >= 6, "the toggles and pills are found ({checked} of {})", labels.len());
}

/// The owner's dead snap slider: a toolbar group grip drag whose release was lost (the grip was
/// not drawn in the release frame) followed the plain mouse hover afterwards, so moving to the
/// slider flipped groups between icons and labels and the toolbar was laid out again every frame.
/// With the button up, a grip never drags: the slider picks a divisor and no group changes.
#[test]
fn a_lost_grip_release_never_drags_with_the_button_up() {
    use dawsu_editor::tempo::SnapMode;
    let scratch = Scratch::new("redesign-lost-grip-release");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.set_snap_options(true, 1, 4, SnapMode::Grid);
    h.run_steps(4);
    let tools = h.get_by_role_and_label(egui::accesskit::Role::Splitter, "Resize Tools").rect();
    crate::toolbar_groups::lose_drag_release_for_tests(&h.ctx, "tools", 60.0, tools.center().x + 600.0);
    let slider = h.get_by_label("Snap divisor").rect();
    // Hover across the toolbar to the slider with no button down.
    for t in [0.0_f32, 0.5, 1.0] {
        pointer(&mut h, tools.center() + (slider.left_center() - tools.center()) * t, None);
    }
    h.run_steps(2);
    assert!(!crate::toolbar_groups::is_narrow(&h.ctx, "tools"), "hovering with the button up changes no group");
    let left = egui::pos2(slider.left() + 8.0, slider.center().y);
    pointer(&mut h, left, Some(true));
    pointer(&mut h, left, Some(false));
    h.run_steps(4);
    assert_ne!(h.state().scene.as_ref().unwrap().divisor, 4, "the slider picks a divisor after a lost grip release");
}

/// Inline playback speed buttons in the status bar set playback speed directly (no dropdown menu).
#[test]
fn the_status_bar_speed_menu_sets_the_playback_speed() {
    let scratch = Scratch::new("redesign-speed-menu");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    assert!(h.query_by_label("Speed 100%").is_none(), "no Speed dropdown menu");
    for label in ["25%", "50%", "75%", "100%", "125%", "150%"] {
        assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, label).is_some(), "inline speed button {label} is visible");
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "50%").click();
    h.run_steps(3);
    assert_eq!(h.state().app.playback_speed(), 0.5, "50% inline button sets playback speed directly");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "125%").click();
    h.run_steps(3);
    assert_eq!(h.state().app.playback_speed(), 1.25, "125% inline button sets playback speed directly");
}

/// The owner's dead snap slider, red before the grip fix: with the owner's narrowed groups and a
/// grip drag whose release was lost, a drag on the snap slider changed nothing (the Audition
/// grip followed the hover). Every grip, with and without narrowed groups: click and drag work.
#[test]
fn a_lost_grip_release_never_blocks_the_snap_slider() {
    use dawsu_editor::tempo::SnapMode;
    let mut fails = Vec::new();
    for key in ["modes", "tools", "vol", "audition", "snap"] {
        for narrow in [false, true] {
            let scratch = Scratch::new(&format!("redesign-lost-release-{key}-{narrow}"));
            let (source, _) = copy_synthetic_multi_diff(&scratch);
            let mut h = super::build_harness_with_size(&scratch, egui::vec2(1600.0, 900.0));
            open_copied_map(&mut h, source);
            if narrow {
                for k in ["snap", "vol", "audition"] {
                    crate::toolbar_groups::set_narrow_for_tests(&h.ctx, k);
                }
            }
            h.state_mut().app.set_snap_options(true, 1, 4, SnapMode::Grid);
            h.run_steps(6);
            let label = format!(
                "Resize {}",
                match key {
                    "modes" => "Modes",
                    "tools" => "Tools",
                    "vol" => "Vol",
                    "audition" => "Audition",
                    _ => "Snap",
                }
            );
            let Some(grip) = h.query_by_label(&label).map(|n| n.rect()) else {
                fails.push(format!("{key}: no grip"));
                continue;
            };
            crate::toolbar_groups::lose_drag_release_for_tests(&h.ctx, key, 120.0, grip.center().x);
            let slider = h.get_by_label("Snap divisor").rect();
            let left = egui::pos2(slider.left() + 8.0, slider.center().y);
            pointer(&mut h, grip.center(), None);
            pointer(&mut h, left, None);
            h.run_steps(3);
            let slider = h.get_by_label("Snap divisor").rect();
            let left = egui::pos2(slider.left() + 8.0, slider.center().y);
            pointer(&mut h, left, Some(true));
            pointer(&mut h, left, Some(false));
            h.run_steps(4);
            let d = h.state().scene.as_ref().unwrap().divisor;
            let right = egui::pos2(slider.right() - 8.0, slider.center().y);
            pointer(&mut h, left, Some(true));
            for t in [0.3, 0.6, 1.0] {
                pointer(&mut h, left + (right - left) * t, None);
            }
            pointer(&mut h, right, Some(false));
            h.run_steps(4);
            let d2 = h.state().scene.as_ref().unwrap().divisor;
            if d == 4 || d2 <= d {
                fails.push(format!("{key} narrow={narrow}: click {d} drag {d2}"));
            }
        }
    }
    assert!(fails.is_empty(), "the slider after a lost grip release: {fails:?}");
}

/// Slider-body lanes (`sliderslide`, `sliderwhistle`, `slidertick`) belong to the dedicated
/// `Slider sounds` drawer below `Song · objects`, never the main Hitsounds editing lane list.
#[test]
fn slider_body_lanes_are_excluded_from_hitsounds_lane_list() {
    let scratch = Scratch::new("redesign-no-slider-lanes-in-hitsounds");
    let map = scratch.path("SliderFilter.osu");
    let raw = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[Metadata]\r\nTitle:SliderFilter\r\nArtist:Test\r\nVersion:Hard\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
        "[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n",
        "[HitObjects]\r\n",
        "256,192,500,1,0,0:0:0:0:\r\n",
        "100,100,1000,2,2,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\r\n",
    );
    std::fs::write(&map, raw).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";
    for name in ["soft-sliderslide.wav", "soft-sliderwhistle.wav", "soft-slidertick.wav", "drum-slidertick2.wav", "soft-hitclap.wav"] {
        std::fs::write(scratch.path(name), wav).unwrap();
    }
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);

    let s = h.state();
    assert!(!s.lanes.rows.is_empty(), "regular hitsound lanes must remain visible");
    for row in &s.lanes.rows {
        assert!(!row.source_key.contains("sound: Slider("), "slider-body lane {:?} must not appear in Hitsounds rows", row.default_name);
        assert!(
            !matches!(row.icon, crate::lanes::LaneIcon::Slide | crate::lanes::LaneIcon::Tick),
            "slider-body icon {:?} must not appear in Hitsounds rows ({:?})",
            row.icon,
            row.default_name
        );
        assert!(!row.default_name.contains("slider"), "slider lane {:?} must not appear in Hitsounds rows", row.default_name);
    }
    for sound in ["hitnormal", "hitwhistle", "hitfinish", "hitclap"] {
        assert!(s.lanes.rows.iter().any(|r| r.default_name.contains(sound)), "regular {sound} lane must stay visible in Hitsounds");
    }
    assert_eq!(s.lanes.hidden_skin, 0, "excluded slider-body lanes must not trigger a phantom Show default lanes button");
    assert_eq!(s.app.slider_bodies_summary().len(), 1, "slider body must remain intact for the Slider sounds drawer and playback");
}
