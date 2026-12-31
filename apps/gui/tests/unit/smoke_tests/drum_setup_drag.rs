//! Headless journeys for dragging rows in Drum Map Setup by their grips: the selected rows move
//! together, one Undo takes them back, and the next edit goes to the same drums.

use super::{harness_with_a_drum_vst_kit, settle_jobs};
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

type H = Harness<'static, Native>;

/// What must travel with a drum: its name, note, lane, sample file and own color.
type Row = (String, Option<u8>, Option<String>, Option<String>);

fn setup(name: &str) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let mut h = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Drum Group Drag (Tests) [Test].osu");
    settle_jobs(&mut h, "before the drag");
    assert!(rows(&h).len() >= 7, "enough rows to move");
    (scratch, h)
}

fn rows(h: &H) -> Vec<Row> {
    let view = h.state().drum_view.as_ref().unwrap();
    view.rows.iter().map(|r| (r.name.clone(), r.midi_note, r.lane_key.clone(), r.color.clone())).collect()
}

/// The saved rows themselves, with their ids.
fn stored(h: &H) -> Vec<dawsu_hitsounding::drums::DrumRow> {
    h.state().drums.active_map(&h.state().app).unwrap().rows.clone()
}

fn selected(h: &H) -> Vec<usize> {
    h.state().drum_ui.setup_ui.selected_rows.iter().copied().collect()
}

fn select(h: &mut H, rows: &[usize], anchor: usize) {
    let setup = &mut h.state_mut().drum_ui.setup_ui;
    setup.selected_rows = rows.iter().copied().collect();
    setup.selection_anchor = Some(anchor);
    setup.cursor = Some(anchor);
    // The group bar above the table pushes the rows down.
    h.run_steps(3);
}

fn button(h: &mut H, pos: Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

/// Presses the grip of `row` and holds it at the gap above row `gap` (or under the last row).
fn hold(h: &mut H, row: usize, gap: usize) -> Pos2 {
    let start = h.state().drum_ui.setup_ui.grip_rects[row].center();
    h.input_mut().events.push(Event::PointerMoved(start));
    h.step();
    button(h, start, true);
    let rects = &h.state().drum_ui.setup_ui.row_rects;
    let y = rects.get(gap).map_or_else(|| rects.last().unwrap().bottom() - 2.0, |r| r.top() + 2.0);
    let at = egui::pos2(start.x, y);
    h.input_mut().events.push(Event::PointerMoved(at));
    h.run_steps(3);
    at
}

fn drag(h: &mut H, row: usize, gap: usize) {
    let at = hold(h, row, gap);
    button(h, at, false);
    h.run_steps(2);
}

fn press(h: &mut H, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(3);
}

fn picked<T: Clone>(rows: &[T], order: &[usize]) -> Vec<T> {
    order.iter().map(|&i| rows[i].clone()).collect()
}

#[test]
fn a_grip_drag_moves_all_selected_rows_and_one_undo_takes_them_back() {
    let (_scratch, mut h) = setup("kittest-drum-group-drag-undo");
    let (before, ids) = (rows(&h), stored(&h));
    let steps = h.state().drums.window_steps();
    let song = h.state().app.document().unwrap().composer.history.position();

    // Rows 0 and 2, apart from each other, go under row 4.
    select(&mut h, &[0, 2], 2);
    let at = hold(&mut h, 2, 5);
    assert!(h.query_by_label("Moving 2 rows").is_some(), "the drag says how many rows it moves");
    assert_eq!(rows(&h), before, "nothing moves before the drop");
    let revision = h.state().drums.revision();
    button(&mut h, at, false);
    h.run_steps(2);
    assert_eq!(h.state().drums.revision(), revision + 1, "publish the new kit once for the whole drag");

    let order: Vec<usize> = [1, 3, 4, 0, 2].into_iter().chain(5..before.len()).collect();
    let after = picked(&before, &order);
    assert_eq!(rows(&h), after);
    assert_eq!(stored(&h), picked(&ids, &order), "every row keeps all it holds");
    assert_eq!(selected(&h), [3, 4], "the same drums stay selected");
    let ui = &h.state().drum_ui.setup_ui;
    assert_eq!((ui.selection_anchor, ui.cursor, ui.drag_from), (Some(4), Some(4), None));
    assert!(h.query_by_label("Moving 2 rows").is_none());

    press(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(stored(&h), ids, "one Undo takes the whole move back");
    assert_eq!(h.state().drums.window_steps(), (steps.0, true), "the move was one step");
    press(&mut h, Modifiers::COMMAND, Key::Y);
    assert_eq!(rows(&h), after, "one Redo makes it again");
    assert_eq!(h.state().app.document().unwrap().composer.history.position(), song, "the song's own Undo is not used");
    assert!(h.state().app.error().is_none(), "{:?}", h.state().app.error());
}

#[test]
fn dragging_a_group_past_the_edge_scrolls_the_table_before_the_drop() {
    let (_scratch, mut h) = setup("kittest-drum-group-drag-scroll");
    let before = stored(&h);
    select(&mut h, &[0, 1], 0);
    let top = h.state().drum_ui.setup_ui.row_rects[0].top();
    let at = hold(&mut h, 1, before.len());
    h.run_steps(8);
    assert!(h.state().drum_ui.setup_ui.row_rects[0].top() < top - 4.0, "the table follows the held grip down");
    assert_eq!(stored(&h), before);
    press(&mut h, Modifiers::NONE, Key::Escape);
    button(&mut h, at, false);
    assert_eq!(stored(&h), before, "cancelling after a scroll leaves the kit alone");
}

#[test]
fn a_group_goes_to_the_top_and_to_the_end() {
    let (_scratch, mut h) = setup("kittest-drum-group-drag-ends");
    let before = rows(&h);
    let len = before.len();
    select(&mut h, &[2, 4], 2);
    drag(&mut h, 4, 0);
    let order: Vec<usize> = [2, 4, 0, 1, 3].into_iter().chain(5..len).collect();
    assert_eq!(rows(&h), picked(&before, &order));
    assert_eq!(selected(&h), [0, 1]);

    drag(&mut h, 0, len);
    let order: Vec<usize> = [0, 1, 3].into_iter().chain(5..len).chain([2, 4]).collect();
    assert_eq!(rows(&h), picked(&before, &order));
    assert_eq!(selected(&h), [len - 2, len - 1]);
}

#[test]
fn the_edit_after_a_group_drag_goes_to_the_same_drums() {
    let (_scratch, mut h) = setup("kittest-drum-group-drag-edit");
    let before = rows(&h);
    select(&mut h, &[1, 3], 1);
    drag(&mut h, 1, 6);
    assert_eq!(selected(&h), [4, 5]);
    press(&mut h, Modifiers::NONE, Key::Delete);
    let order: Vec<usize> = [0, 2, 4, 5].into_iter().chain(6..before.len()).collect();
    assert_eq!(rows(&h), picked(&before, &order), "Delete removes the two dragged drums");
}

#[test]
fn a_row_outside_the_selection_moves_alone_and_the_selection_stays_on_its_drums() {
    let (_scratch, mut h) = setup("kittest-drum-group-drag-alone");
    let before = rows(&h);
    select(&mut h, &[1, 2], 1);
    let at = hold(&mut h, 4, 0);
    assert!(h.query_by_label_contains("Moving").is_none(), "one row moves without a count");
    button(&mut h, at, false);
    h.run_steps(2);
    let order: Vec<usize> = [4, 0, 1, 2, 3].into_iter().chain(5..before.len()).collect();
    assert_eq!(rows(&h), picked(&before, &order));
    assert_eq!(selected(&h), [2, 3]);
    let ui = &h.state().drum_ui.setup_ui;
    assert_eq!((ui.selection_anchor, ui.cursor), (Some(2), Some(2)));
}

#[test]
fn a_click_a_drop_in_place_and_escape_move_nothing() {
    let (_scratch, mut h) = setup("kittest-drum-group-drag-cancel");
    let before = stored(&h);
    let steps = h.state().drums.window_steps();
    select(&mut h, &[1, 4], 1);

    let grip = h.state().drum_ui.setup_ui.grip_rects[4].center();
    h.input_mut().events.push(Event::PointerMoved(grip));
    h.step();
    button(&mut h, grip, true);
    button(&mut h, grip, false);
    assert_eq!(stored(&h), before, "a click on a grip");

    for gap in [4, 5] {
        drag(&mut h, 4, gap);
        assert_eq!(stored(&h), before, "a drop on the dragged row itself, gap {gap}");
    }

    let at = hold(&mut h, 4, 0);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(h.state().drum_ui.setup_ui.drag_from, None);
    assert!(h.state().drum_ui.setup, "Escape cancels the drag, the window stays open");
    // The button is still down: moving on does not pick the rows up again.
    h.input_mut().events.push(Event::PointerMoved(at + egui::vec2(0.0, 60.0)));
    h.run_steps(2);
    button(&mut h, at, false);
    assert_eq!(stored(&h), before, "Escape");
    assert_eq!(selected(&h), [1, 4]);
    assert_eq!(h.state().drums.window_steps(), steps, "no Undo step");
}
