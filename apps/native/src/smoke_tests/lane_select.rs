//! Headless `egui_kittest` journeys for lane selection on the headers (P2-04 S1, seam 3):
//! Click / Ctrl-click / Shift-click pick lanes, and a header drag still reorders lanes.

use super::{CTRL, build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
use crate::Native;
use dawsu_foundation::SampleIdentity;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

type H = Harness<'static, Native>;

fn setup(name: &str) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, super::DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(2);
    (scratch, harness)
}

/// The shown lane headers: (rect, the lane the row stands for), top to bottom.
fn headers(h: &H) -> Vec<(egui::Rect, SampleIdentity)> {
    let s = h.state();
    let lanes = &s.app.document().unwrap().composer.lanes;
    s.view
        .header_rects
        .iter()
        .filter_map(|&(idx, rect)| {
            let row = s.lanes.rows.get(idx)?;
            (row.members.len() == 1 && !row.layer).then(|| (rect, lanes[row.scene_row].clone()))
        })
        .collect()
}

/// A click on a header's number strip with `modifiers` held.
fn click_header(h: &mut H, rect: egui::Rect, modifiers: Modifiers) {
    let at = egui::pos2(rect.left() + 18.0, rect.center().y);
    h.input_mut().events.push(Event::ModifiersChanged(modifiers));
    h.input_mut().events.push(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers });
    }
    h.step();
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

fn sorted(mut lanes: Vec<SampleIdentity>) -> Vec<String> {
    let mut keys: Vec<String> = lanes.drain(..).map(|l| dawsu_application::lane_layout_key(&l)).collect();
    keys.sort();
    keys
}

#[test]
fn click_ctrl_click_and_shift_click_on_headers_select_lanes() {
    let (_s, mut h) = setup("kittest-lane-select");
    let rows = headers(&h);
    assert!(rows.len() >= 5, "need several single-lane headers, got {}", rows.len());

    click_header(&mut h, rows[0].0, Modifiers::NONE);
    assert_eq!(h.state().app.selected_lanes(), vec![rows[0].1.clone()]);

    click_header(&mut h, rows[2].0, CTRL);
    assert_eq!(sorted(h.state().app.selected_lanes()), sorted(vec![rows[0].1.clone(), rows[2].1.clone()]));

    click_header(&mut h, rows[1].0, Modifiers::NONE);
    click_header(&mut h, rows[4].0, Modifiers::SHIFT);
    let want: Vec<SampleIdentity> = rows[1..=4].iter().map(|r| r.1.clone()).collect();
    assert_eq!(sorted(h.state().app.selected_lanes()), sorted(want));

    // Ctrl-click a selected lane takes it out and leaves the active lane where it was.
    let active_before = h.state().app.active_lane();
    click_header(&mut h, rows[2].0, CTRL);
    assert!(!h.state().app.selected_lanes().contains(&rows[2].1));
    assert_eq!(h.state().app.active_lane(), active_before);
}

#[test]
fn design_c_compact_buttons_never_start_a_reorder() {
    let (_s, mut h) = setup("kittest-compact-lane");
    h.set_size(egui::vec2(617., 948.));
    h.run_steps(8);
    let (idx, rect) = h
        .state()
        .view
        .header_rects
        .iter()
        .copied()
        .find(|(i, _)| {
            let row = &h.state().lanes.rows[*i];
            !row.layer && row.members.len() == 1 && !row.colour_key.is_empty()
        })
        .unwrap();
    assert_eq!(rect.width(), 140.);
    let row = &h.state().lanes.rows[idx];
    let slots = crate::timeline::header_layout::header_slots(rect.left(), rect.right(), row);
    let reorder = |x| crate::timeline_dnd::in_lane_reorder_zone(&h.state().view.drop_geom, row, x);
    assert!(reorder(rect.left() + 18.) && reorder(slots.name_left + 2.));
    for x in [slots.mute, slots.solo] {
        assert!(!reorder(x) && !reorder(x + 9.) && !reorder(x + 17.));
    }
}

#[test]
fn a_header_drag_still_reorders_after_selection_clicks() {
    let (_s, mut h) = setup("kittest-lane-select-drag");
    drag_selected_header(&mut h);
}

#[test]
fn design_c_number_strip_reorders_at_601() {
    let (_s, mut h) = setup("kittest-compact-lane-drag");
    h.set_size(egui::vec2(617., 948.));
    h.run_steps(8);
    drag_selected_header(&mut h);
}

fn drag_selected_header(h: &mut H) {
    let rows = headers(h);
    let group = |h: &H, lane: &SampleIdentity| {
        let s = h.state();
        let lanes = &s.app.document().unwrap().composer.lanes;
        s.lanes.rows.iter().find(|r| lanes.get(r.scene_row) == Some(lane)).and_then(|r| r.group)
    };
    let g = group(h, &rows[0].1);
    let same: Vec<_> = rows.iter().filter(|r| group(h, &r.1) == g).cloned().collect();
    assert!(same.len() >= 3);
    click_header(h, same[1].0, CTRL);

    let (src, dst) = (same[0].0, same[2].0);
    let start = egui::pos2(src.left() + 18.0, src.center().y);
    let end = egui::pos2(src.left() + 18.0, dst.bottom() - 2.0);
    h.input_mut().events.push(Event::PointerMoved(start));
    h.input_mut().events.push(Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    h.input_mut().events.push(Event::PointerMoved(egui::pos2(start.x, src.bottom() + 4.0)));
    h.step();
    h.input_mut().events.push(Event::PointerMoved(end));
    h.step();
    h.input_mut().events.push(Event::PointerButton { pos: end, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);

    // Reorder changes the shown header order (the layout), not the composer's lane list.
    let s = h.state();
    let lanes = &s.app.document().unwrap().composer.lanes;
    let shown: Vec<&SampleIdentity> = s.lanes.rows.iter().filter_map(|r| lanes.get(r.scene_row)).collect();
    let pos = |lane: &SampleIdentity| shown.iter().position(|l| *l == lane).unwrap();
    assert!(pos(&same[1].1) < pos(&same[0].1), "the dragged lane moved below its neighbour");
}

/// A plain click at `at`.
fn click_at(h: &mut H, at: egui::Pos2) {
    h.input_mut().events.push(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(2);
}

#[test]
fn m_on_a_selected_header_mutes_all_selected_lanes() {
    let (_s, mut h) = setup("kittest-lane-bulk-mute");
    let rows = headers(&h);
    click_header(&mut h, rows[0].0, Modifiers::NONE);
    click_header(&mut h, rows[1].0, CTRL);
    // The M button sits 62 px into the header (24 px square).
    click_at(&mut h, egui::pos2(rows[1].0.left() + 74.0, rows[1].0.center().y));
    let app = &h.state().app;
    assert!(app.is_muted(&rows[0].1) && app.is_muted(&rows[1].1), "both selected lanes mute");
    assert!(!app.is_muted(&rows[2].1), "an unselected lane stays audible");
}

#[test]
fn removing_selected_lanes_asks_then_undoes_in_one_step() {
    let (_s, mut h) = setup("kittest-lane-bulk-remove");
    let rows: Vec<_> = headers(&h).into_iter().filter(|(_, lane)| h.state().app.document().unwrap().composer.deletable(lane).is_ok()).collect();
    assert!(rows.len() >= 2);
    click_header(&mut h, rows[0].0, Modifiers::NONE);
    click_header(&mut h, rows[1].0, CTRL);
    // The − button is 19 px in from the header's right edge.
    click_at(&mut h, egui::pos2(rows[1].0.right() - 19.0, rows[1].0.center().y));
    assert!(h.state().bulk_delete.is_some(), "a confirm opens first");
    let hidden = |h: &H, lane: &SampleIdentity| h.state().app.document().unwrap().composer.hitsounds().is_lane_hidden(lane);
    assert!(!hidden(&h, &rows[0].1), "nothing goes before the confirm");
    h.get_by_label("Remove").click();
    h.run_steps(2);
    assert!(hidden(&h, &rows[0].1) && hidden(&h, &rows[1].1), "both lanes go together");
    assert!(h.state().bulk_delete.is_none());
    h.state_mut().app.command("undo");
    h.run_steps(1);
    assert!(!hidden(&h, &rows[0].1) && !hidden(&h, &rows[1].1), "one undo brings both back");
}

#[test]
fn a_cross_lane_selection_survives_tool_switches() {
    // P2-04 S4: switching tools never drops the hit selection (it spans several lanes here).
    let (_s, mut h) = setup("kittest-tool-switch-selection");
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(2);
    let selected = |h: &H| h.state().app.document().unwrap().composer.selected.items().clone();
    let before = selected(&h);
    let lanes: std::collections::BTreeSet<String> = before.iter().map(|k| dawsu_application::lane_layout_key(&k.lane)).collect();
    assert!(lanes.len() > 1, "the selection spans several lanes");
    let mut tools = vec![h.state().app.tool()];
    for key in [egui::Key::Num3, egui::Key::Num2, egui::Key::Num4, egui::Key::Num1] {
        h.key_press(key);
        h.run_steps(2);
        assert_eq!(selected(&h), before, "switching tools with {key:?} kept the selection");
        tools.push(h.state().app.tool());
    }
    tools.dedup();
    assert!(tools.len() >= 3, "the keys really switched tools: {tools:?}");
}

/// The y-centre of each shown folder header, by group, from the header layout.
fn folder_headers(h: &H) -> Vec<(String, f32)> {
    let s = h.state();
    let g = &s.view.drop_geom;
    s.lanes
        .header
        .iter()
        .enumerate()
        .filter_map(|(slot, row)| match row {
            crate::lanes::HeaderRow::Folder { group, .. } => Some((group.clone(), g.rows_top + (slot as f32 + 0.5) * g.row_h)),
            _ => None,
        })
        .collect()
}

fn vertical_drag(h: &mut H, x: f32, from_y: f32, to_y: f32) {
    let start = egui::pos2(x, from_y);
    h.input_mut().events.push(Event::PointerMoved(start));
    h.input_mut().events.push(Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    for y in [from_y + (to_y - from_y) * 0.5, to_y] {
        h.input_mut().events.push(Event::PointerMoved(egui::pos2(x, y)));
        h.step();
    }
    h.input_mut().events.push(Event::PointerButton { pos: egui::pos2(x, to_y), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
}

#[test]
fn dragging_a_folder_header_reorders_folders_and_undoes() {
    let (_s, mut h) = setup("kittest-folder-drag");
    let folders = folder_headers(&h);
    assert!(folders.len() >= 2, "need two folders, got {folders:?}");
    let x = h.state().view.drop_geom.outer.left() + 40.0;
    let last = folders.last().unwrap().clone();
    // Drag the last folder above the first one.
    vertical_drag(&mut h, x, last.1, folders[0].1 - 4.0);
    let order = |h: &H| folder_headers(h).into_iter().map(|f| f.0).collect::<Vec<_>>();
    assert_eq!(order(&h)[0], last.0, "the dragged folder is now first: {:?}", order(&h));
    assert!(!h.state().app.is_dirty(), "folder order is layout, not map data");
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(order(&h)[0], folders[0].0, "Ctrl+Z puts the old order back");
}

#[test]
fn a_lane_dragged_into_another_folder_is_refused() {
    let (_s, mut h) = setup("kittest-folder-lane-refused");
    let folders = folder_headers(&h);
    assert!(folders.len() >= 2);
    let rows = headers(&h);
    let lanes_before: Vec<SampleIdentity> = rows.iter().map(|r| r.1.clone()).collect();
    // The first lane of the first folder, dragged onto the second folder's lanes.
    let (src, _) = rows[0];
    let target_y = folders[1].1 + h.state().view.drop_geom.row_h * 1.5;
    vertical_drag(&mut h, src.left() + 18.0, src.center().y, target_y);
    let lanes_after: Vec<SampleIdentity> = headers(&h).iter().map(|r| r.1.clone()).collect();
    assert_eq!(lanes_after, lanes_before, "the lane stays in its folder");
    assert!(h.state().app.status().contains("sample-set folder"), "the status says why: {}", h.state().app.status());
}

/// The status line shows the mouse hints while the pointer is over the window.
#[test]
fn alternate_shows_a_notice_only_when_a_hit_stayed() {
    let (_s, mut h) = setup("kittest-alternate-notice");
    let count = h.state().app.document().unwrap().composer.lanes.len();
    let row = h.state().lanes.rows.iter().position(|r| !r.layer && r.members.len() == 1 && r.scene_row + 1 < count).unwrap();
    let lane = h.state().lanes.rows[row].scene_row;
    h.input_mut().events.push(Event::PointerMoved(egui::pos2(600.0, 400.0)));
    let alternate = |h: &mut H, painted: &[f64]| {
        let native = h.state_mut();
        for &ms in painted {
            assert_eq!(native.app.paint_hits_on_lane(lane, ms, ms), 1, "{ms}");
        }
        native.app.select_box(2900.0, 4600.0, &[lane], false, None);
        native.lane_item(crate::lane_menu::Item::Alternate, row);
        h.run_steps(3);
        assert!(h.state().app.error().is_none(), "{:?}", h.state().app.error());
    };

    // The hit at 3500 moves to the empty next lane.
    alternate(&mut h, &[3000.0, 3500.0]);
    assert!(h.state().app.status().starts_with("Alternated 1 "), "{}", h.state().app.status());
    assert!(h.query_by_label("Some hits stayed").is_none());

    // Now that lane has a hit at 3500, so of 3500 and 4500 only the second moves.
    alternate(&mut h, &[3500.0, 4000.0, 4500.0]);
    assert!(h.query_by_label("Some hits stayed").is_some());
    assert!(h.query_all_by_label_contains(" 1 stayed: ").next().is_some());
}

/// Lanes A, B and C of one folder, shown in that order, then C moved right under A: the scene rows
/// of A and C.
fn move_a_lane_under_another(h: &mut H) -> (usize, usize) {
    use crate::timeline::Row;
    fn shown(h: &H) -> Vec<Row> {
        let lanes = &h.state().lanes;
        let row = |r: &crate::lanes::HeaderRow| if let crate::lanes::HeaderRow::Lane(i) = r { Some(lanes.rows[*i].clone()) } else { None };
        lanes.header.iter().filter_map(row).collect()
    }
    fn plain(row: &Row) -> bool {
        !row.layer && row.members.len() == 1 && !row.colour_key.is_empty()
    }
    let rows = shown(h);
    let (a, c) = (0..rows.len().saturating_sub(2))
        .find_map(|i| {
            let (a, b) = (&rows[i], &rows[i + 1]);
            let c = rows[i + 2..].iter().find(|c| plain(c) && c.group == a.group && c.scene_row != a.scene_row + 1)?;
            (plain(a) && plain(b) && a.group == b.group).then(|| (a.clone(), c.clone()))
        })
        .expect("three lanes of one folder");
    let native = h.state_mut();
    crate::timeline_dnd::commit_lane_reorder(&mut native.app, native.scene.as_ref(), &c.colour_key, &a.colour_key, true);
    h.run_steps(3);
    let now: Vec<usize> = shown(h).iter().map(|r| r.scene_row).collect();
    let at = now.iter().position(|&row| row == a.scene_row).unwrap();
    assert_eq!(now.get(at + 1), Some(&c.scene_row), "C is shown right under A: {now:?}");
    (a.scene_row, c.scene_row)
}

/// The scene rows with a hit at `ms`.
fn rows_hit_at(h: &H, ms: f64) -> Vec<usize> {
    let composer = &h.state().app.document().unwrap().composer;
    let moments = composer.hitsounds().moments();
    let hit = |lane: &SampleIdentity| moments.iter().any(|m| (m.time().ms() - ms).abs() < 1.0 && m.has_hit(lane));
    (0..composer.lanes.len()).filter(|&row| hit(&composer.lanes[row])).collect()
}

#[test]
fn alternate_uses_the_lane_shown_below_after_a_reorder() {
    let (_s, mut h) = setup("kittest-alternate-reordered");
    let (a, c) = move_a_lane_under_another(&mut h);
    let row = h.state().lanes.rows.iter().position(|r| r.scene_row == a).unwrap();
    let native = h.state_mut();
    for ms in [3000.0, 3500.0] {
        assert_eq!(native.app.paint_hits_on_lane(a, ms, ms), 1, "{ms}");
    }
    native.app.select_box(2900.0, 3600.0, &[a], false, None);
    native.lane_item(crate::lane_menu::Item::Alternate, row);
    h.run_steps(2);
    assert_eq!(rows_hit_at(&h, 3000.0), [a], "the first hit stays");
    assert_eq!(rows_hit_at(&h, 3500.0), [c], "the second hit is on the lane shown below");
}

#[test]
fn the_down_key_moves_a_hit_to_the_lane_shown_below_after_a_reorder() {
    let (_s, mut h) = setup("kittest-down-reordered");
    let (a, c) = move_a_lane_under_another(&mut h);
    let native = h.state_mut();
    assert_eq!(native.app.paint_hits_on_lane(a, 3000.0, 3000.0), 1);
    native.app.select_box(2900.0, 3100.0, &[a], false, None);
    h.run_steps(2);
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(rows_hit_at(&h, 3000.0), [c], "the hit is on the lane shown below");
}

#[test]
fn the_down_key_takes_a_hit_of_a_folded_layer_to_the_lane_shown_below() {
    let (_s, mut h) = setup("kittest-down-folded");
    let native = h.state_mut();
    let before = native.app.document().unwrap().composer.lanes.len();
    let main = native.lanes.rows.iter().find(|row| row.family.is_some() && row.can_add_layer).expect("a lane that takes layers").scene_row;
    native.app.set_active_lane(main);
    native.app.command("addNumberedLayer");
    h.run_steps(3);
    let native = h.state_mut();
    let layer = native.lanes.rows.iter().find(|row| row.layer).expect("the new layer").clone();
    assert_eq!(native.app.document().unwrap().composer.lanes.len(), before + 1);
    assert_eq!(native.app.paint_hits_on_lane(layer.scene_row, 3000.0, 3000.0), 1);
    native.app.select_box(2900.0, 3100.0, &[layer.scene_row], false, None);
    native.edit_layout(|layout| assert!(layout.collapsed_families.insert(layer.family.unwrap())));
    h.run_steps(3);
    let lanes = &h.state().lanes;
    let head = lanes.rows.iter().position(|row| row.family_head && row.selected.contains(&true)).expect("the main lane shows the selected hit");
    let below = lanes.below(head).expect("a lane under it");
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(rows_hit_at(&h, 3000.0), [below], "the hit is on the lane shown below");
}

#[test]
fn the_lane_below_two_drums_that_share_one_is_another_lane() {
    let (_s, h) = setup("kittest-below-shared");
    let shown = &h.state().lanes.rows;
    let rows = vec![shown[0].clone(), shown[0].clone(), shown[1].clone()];
    let other = Some(shown[1].scene_row);
    let drums = crate::timeline::Lanes { rows, header: (0..3).map(crate::lanes::HeaderRow::Lane).collect(), ..Default::default() };
    assert_eq!([0, 1, 2].map(|row| drums.below(row)), [other, other, None]);
}

#[test]
fn shift_down_adds_the_nearest_hit_in_the_lane_shown_below() {
    let (_s, mut h) = setup("kittest-shift-down-reordered");
    let (a, c) = move_a_lane_under_another(&mut h);
    let native = h.state_mut();
    assert_eq!(native.app.paint_hits_on_lane(a, 3000.0, 3000.0), 1);
    assert_eq!(native.app.paint_hits_on_lane(c, 3500.0, 3500.0), 1);
    native.app.select_box(2900.0, 3100.0, &[a], false, None);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::SHIFT, egui::Key::ArrowDown);
    h.run_steps(2);
    let composer = &h.state().app.document().unwrap().composer;
    let mut selected: Vec<usize> = composer.selected.items().iter().filter_map(|k| composer.lanes.iter().position(|l| *l == k.lane)).collect();
    selected.sort_unstable();
    let mut want = vec![a, c];
    want.sort_unstable();
    assert_eq!(selected, want, "both hits are selected");
}

#[test]
fn the_palette_moves_a_hit_to_the_lane_shown_below_after_a_reorder() {
    let (_s, mut h) = setup("kittest-palette-down-reordered");
    let (a, c) = move_a_lane_under_another(&mut h);
    let native = h.state_mut();
    assert_eq!(native.app.paint_hits_on_lane(a, 3000.0, 3000.0), 1);
    native.app.select_box(2900.0, 3100.0, &[a], false, None);
    h.key_press_modifiers(CTRL, egui::Key::K);
    h.run_steps(3);
    super::replace_focused_text(&mut h, "move selected hits to the lane below");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(!h.state().palette.is_open());
    assert_eq!(rows_hit_at(&h, 3000.0), [c], "the hit is on the lane shown below");
}
