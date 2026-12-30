//! Clicks and keys on the Overview while its rows move: the rows unfold, fold and scroll under a
//! pointer that stays where it is.

use super::overview_screen::{names_w, row_rect};
use super::*;
use crate::overview_screen::Screen;
use egui_kittest::kittest::NodeT;

/// The synthetic mapset with `more` extra copies of its main difficulty, and motion on.
fn open(scratch: &Scratch, size: egui::Vec2, more: usize) -> Harness<'static, Native> {
    let (_, hard) = overview_screen::four_diff_mapset(scratch);
    let text = fs::read_to_string(&hard).unwrap();
    for i in 0..more {
        let name = format!("Extra {i:02}");
        fs::write(hard.with_file_name(format!("dawsu! - Journey (Tests) [{name}].osu")), text.replace("Version:Hard", &format!("Version:{name}"))).unwrap();
    }
    let mut harness = build_harness_with_size(scratch, size);
    open_copied_map_to_overview(&mut harness, hard);
    step_until(&mut harness, Duration::from_secs(20), |n| n.app.mapset_overview().rows.len() == 4 + more && !n.app.mapset_overview_in_flight());
    harness.ctx.all_styles_mut(|style| style.animation_time = 0.1);
    harness.run_steps(30);
    harness
}

/// Two clicks at one place, 0.17 s apart: the rows are on their way in between.
fn slow_double_click(harness: &mut Harness<'_, Native>, pos: egui::Pos2) {
    harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    harness.step();
    press(harness, pos, true);
    press(harness, pos, false);
    harness.run_steps(8);
    press(harness, pos, true);
    press(harness, pos, false);
}

#[test]
fn a_menu_choice_in_overview_selects_the_difficulty_for_open_in_editor() {
    let scratch = Scratch::new("ovc-menu");
    let mut harness = open(&scratch, DEFAULT_SIZE, 0);
    click_submenu_item(&mut harness, "Map", "Difficulty", "[Normal]");
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.mapset_overview_in_flight());
    harness.run_steps(15);
    assert_eq!(harness.state().overview.screen, Screen::Overview);
    assert_eq!(harness.state().overview.selected.as_deref().map(crate::strip::label).as_deref(), Some("Normal"));
    harness.get_by_label(crate::overview_screen::row::OPEN).click();
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.overview.screen == Screen::Editor);
    assert_eq!(crate::strip::label(&harness.state().app.document().unwrap().path), "Normal");
}

#[test]
fn a_menu_choice_in_a_manually_opened_overview_selects_the_new_row() {
    let scratch = Scratch::new("ovc-menu-manual");
    let (_, hard) = overview_screen::four_diff_mapset(&scratch);
    let mut h = build_harness(&scratch);
    h.state_mut().app.update_preferences(|p| p.open_mapset_in_overview = false);
    open_copied_map_to_overview(&mut h, hard);
    assert_eq!(h.state().overview.screen, Screen::Editor);
    h.get_by_label("Overview").click();
    step_until(&mut h, Duration::from_secs(10), |n| n.app.mapset_overview().rows.len() == 4 && !n.app.mapset_overview_in_flight());
    h.run_steps(15);
    click_submenu_item(&mut h, "Map", "Difficulty", "[Normal]");
    step_until(&mut h, Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.mapset_overview_in_flight());
    h.run_steps(15);
    assert_eq!(h.state().overview.screen, Screen::Overview);
    assert_eq!(h.state().overview.selected.as_deref().map(crate::strip::label).as_deref(), Some("Normal"));
}

#[test]
fn a_double_click_opens_the_row_it_started_on() {
    // Over the names, where the buttons of the unfolded row come up, and at the foot of the lanes,
    // where the next row comes up.
    for (name, x, y) in [("volume", 150.0, 0.5), ("differences", 230.0, 0.5), ("lanes", 900.0, 0.9)] {
        for version in ["Normal", "Hard"] {
            let scratch = Scratch::new("ovc-double-click");
            let mut harness = open(&scratch, DEFAULT_SIZE, 0);
            let row = row_rect(&harness, version);
            slow_double_click(&mut harness, egui::pos2(row.left() + x, row.top() + row.height() * y));
            let overview = &harness.state().overview;
            assert!(!overview.vol.on && !overview.differences.open, "{version}, {name}: the second click pressed a button");
            step_until(&mut harness, Duration::from_secs(10), |n| n.overview.screen == Screen::Editor && !n.app.is_busy());
            let open = harness.state().app.document().unwrap().path.clone();
            assert!(open.to_string_lossy().contains(&format!("[{version}]")), "{version}, {name}: {open:?} opened");
        }
    }
}

/// The list of differences slides in after the first click: the lanes get narrower, and near the
/// right edge the list comes under the pointer.
#[test]
fn a_double_click_opens_the_time_it_started_on_while_the_differences_slide_in() {
    for share in [0.5, 0.97] {
        let scratch = Scratch::new("ovc-double-click-list");
        let mut harness = open(&scratch, DEFAULT_SIZE, 0);
        let main = harness.state().app.mapset_master().path().unwrap().to_path_buf();
        harness.state_mut().overview.selected = Some(main);
        harness.state_mut().overview.differences.open = true;
        harness.run_steps(30);
        let row = row_rect(&harness, "Normal");
        let left = row.left() + names_w(&harness);
        let at = egui::pos2(left + (row.right() - left) * share, row.center().y);
        let wanted = harness.state().app.duration_ms() * f64::from(share);
        slow_double_click(&mut harness, at);
        let pending = harness.state().overview.pending.clone().expect("a difficulty opens");
        assert!(pending.path.to_string_lossy().contains("[Normal]"), "{share}: {:?}", pending.path);
        assert!((pending.ms - wanted).abs() < 30.0, "{share}: opens at {} instead of {wanted}", pending.ms);
        assert_eq!(harness.state().overview.differences.chosen, None, "{share}: the line under the pointer is not chosen");
    }
}

#[test]
fn the_x_of_the_differences_is_as_big_as_the_others_and_takes_no_focus() {
    let scratch = Scratch::new("ovc-differences-x");
    let mut harness = open(&scratch, DEFAULT_SIZE, 0);
    let row = row_rect(&harness, "Normal");
    super::click_at(&mut harness, egui::pos2(row.left() + 150.0, row.center().y), 1);
    harness.state_mut().overview.differences.open = true;
    harness.run_steps(30);
    let x = harness.get_by_label("Close the differences");
    assert_eq!(x.rect().size(), egui::Vec2::splat(crate::chrome::CLOSE));
    x.focus();
    harness.run_steps(2);
    assert_eq!(harness.ctx.memory(|m| m.focused()), None, "the rows keep the keyboard");
    let at = harness.get_by_label("Close the differences").rect().center();
    super::click_at(&mut harness, at, 1);
    harness.run_steps(3);
    assert!(!harness.state().overview.differences.open);
}

/// A slow frame can hold a whole double-click.
#[test]
fn a_double_click_within_one_frame_opens_the_row() {
    // On the names and on the lanes.
    for x in [150.0, 900.0] {
        let scratch = Scratch::new("ovc-one-frame");
        let mut harness = open(&scratch, DEFAULT_SIZE, 0);
        let row = row_rect(&harness, "Normal");
        let pos = egui::pos2(row.left() + x, row.center().y);
        harness.input_mut().events.push(egui::Event::PointerMoved(pos));
        harness.step();
        for pressed in [true, false, true, false] {
            let event = egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
            harness.input_mut().events.push(event);
        }
        harness.step();
        let pending = harness.state().overview.pending.as_ref().expect("a difficulty opens");
        assert!(pending.path.to_string_lossy().contains("[Normal]"), "{x}: {:?}", pending.path);
    }
}

#[test]
fn a_click_after_a_pause_is_not_a_double_click() {
    let scratch = Scratch::new("ovc-two-clicks");
    let mut harness = open(&scratch, DEFAULT_SIZE, 0);
    let row = row_rect(&harness, "Normal");
    let at = egui::pos2(row.right() - 200.0, row.center().y);
    harness.input_mut().events.push(egui::Event::PointerMoved(at));
    for _ in 0..2 {
        press(&mut harness, at, true);
        press(&mut harness, at, false);
        harness.run_steps(30);
    }
    assert_eq!(harness.state().overview.screen, Screen::Overview);
}

#[test]
fn up_and_down_keep_the_selected_row_clear_of_the_main_one() {
    let scratch = Scratch::new("ovc-reveal");
    let mut harness = open(&scratch, egui::vec2(1024.0, 640.0), 16);
    let order = overview_screen::row_labels(&harness);
    assert!(order.len() >= 2);
    let check = |harness: &Harness<'_, Native>| {
        let selected = harness.state().overview.selected.clone().unwrap();
        let rows = &harness.state().app.mapset_overview().rows;
        let version = rows.iter().find(|r| r.path == selected).unwrap().version.clone();
        let (row, main) = (row_rect(harness, &version), row_rect(harness, "Hitsounds"));
        let foot = harness.ctx.content_rect().bottom() - overview_screen::HARNESS_MARGIN - crate::map_scene::layout::INFO_H;
        if version != "Hitsounds" {
            assert!(row.top() >= main.bottom() - 0.5, "{version} at {row:?} is under the main row {main:?}");
            assert!(row.bottom() <= foot + 0.5 || row.height() > foot - main.bottom(), "{version} at {row:?} ends below {foot}");
        }
        version
    };
    let mut seen = Vec::new();
    for key in [egui::Key::ArrowDown, egui::Key::ArrowUp] {
        for _ in 0..19 {
            harness.key_press(key);
            harness.run_steps(20);
            seen.push(check(&harness));
        }
    }
    seen.sort();
    seen.dedup();
    assert!(seen.len() >= 19, "the keys go through every row: {seen:?}");
}

#[test]
fn an_unreadable_difficulty_cannot_be_opened() {
    let scratch = Scratch::new("ovc-unreadable");
    let (_, hard) = overview_screen::four_diff_mapset(&scratch);
    fs::write(hard.with_file_name("dawsu! - Journey (Tests) [Broken].osu"), "nothing osu! wrote").unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hard);
    step_until(&mut harness, Duration::from_secs(20), |n| n.app.mapset_overview().rows.len() == 5 && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
    let broken = harness.state().app.mapset_overview().rows.iter().find(|r| r.path.to_string_lossy().contains("Broken")).unwrap().clone();
    harness.state_mut().overview.selected = Some(broken.path);
    harness.run_steps(3);
    assert!(harness.get_by_label(crate::overview_screen::row::OPEN).accesskit_node().is_disabled(), "Open in editor is off");
    let row = row_rect(&harness, &broken.version);
    let at = egui::pos2(row.left() + names_w(&harness) + 300.0, row.top() + 12.0);
    super::click_at(&mut harness, at, 2);
    assert_eq!(harness.state().overview.screen, Screen::Overview, "a double-click does not open it either");
    assert!(!harness.state().app.is_busy());
}
