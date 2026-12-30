//! Drum Map Setup's row drag: the grip of a selected row moves all selected rows, together and in
//! their order; the grip of any other row moves that row alone.

use super::drum_setup_slots::edit_targets;
use super::{SetupState, compute_move_destination, drop_gap_index};
use dawsu_application::{Application, drum_view::DrumView};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke};

/// The single-row moves that put `rows` (ascending) together at `gap`, each on the order the one
/// before left. None when `grabbed` is dropped where it is, so a click on a grip moves nothing.
fn plan_moves(rows: &[usize], grabbed: usize, gap: usize, len: usize) -> Vec<(usize, usize)> {
    if gap == grabbed || gap == grabbed + 1 {
        return Vec::new();
    }
    let (above, below) = rows.split_at(rows.partition_point(|&row| row < gap));
    // From the gap outwards, so no move shifts a row that is still to come.
    let down = above.iter().rev().enumerate().map(|(i, &row)| (row, compute_move_destination(row, gap - i, len)));
    let up = below.iter().enumerate().map(|(i, &row)| (row, compute_move_destination(row, gap + i, len)));
    down.chain(up).filter(|(from, to)| from != to).collect()
}

/// Where the row at `row` is after the row at `from` moved to `to`.
fn row_after_move(row: usize, (from, to): (usize, usize)) -> usize {
    if row == from {
        to
    } else if from < row && row <= to {
        row - 1
    } else if to <= row && row < from {
        row + 1
    } else {
        row
    }
}

/// The hover text of a row's grip.
pub(crate) fn grip_hint(setup: &SetupState, row: usize) -> String {
    match edit_targets(&setup.selected_rows, row).len() {
        1 => "Drag to reorder. To move several drums at once, Ctrl+click or Shift+click their names first.".into(),
        n => format!("Drag to move the {n} selected rows together"),
    }
}

/// A held grip near either edge scrolls through a long kit without dropping the rows.
pub(crate) fn follow_grip(ui: &egui::Ui) {
    let Some(y) = ui.input(|i| {
        let p = &i.pointer;
        p.interact_pos().filter(|_| p.primary_down() && p.is_decidedly_dragging()).map(|pos| pos.y)
    }) else {
        return;
    };
    let clip = ui.clip_rect();
    let edge = 26.0;
    let up = (clip.top() + edge - y).clamp(0.0, edge);
    let down = (y - clip.bottom() + edge).clamp(0.0, edge);
    if up != down {
        let distance = (up - down) * 20.0 * ui.input(|i| i.stable_dt.min(0.05));
        ui.scroll_with_delta_animation(egui::vec2(0., distance), egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
}

/// Follows an open drag: the drop line, the number of rows, Escape to cancel, and the drop.
pub(crate) fn drag_rows(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, setup: &mut SetupState, row_count: usize, clip: Rect) {
    let Some(grabbed) = setup.drag_from else { return };
    // Taken here, so the Escape that cancels a drag does not close the window too.
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) || grabbed >= row_count {
        setup.drag_from = None;
        return;
    }
    let rows = edit_targets(&setup.selected_rows, grabbed);
    let pointer = ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()));
    let gap = pointer.map_or(grabbed, |pos| drop_gap_index(pos.y, &setup.row_rects));
    let moves = plan_moves(&rows, grabbed, gap, row_count);
    if ui.input(|i| i.pointer.primary_down()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if !moves.is_empty() {
            paint_drop_line(ui, clip, &setup.row_rects, gap, crate::theme::palette().accent);
        }
        if let Some(pos) = pointer.filter(|_| rows.len() > 1) {
            count_label(ui.ctx(), pos, rows.len());
        }
        return;
    }
    setup.drag_from = None;
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    if let Err(error) = drums.move_setup_rows(app, &map, &moves) {
        app.set_error(Some(error));
        return;
    }
    for step in moves {
        // The selection stays on its drums, also when a row outside it moved.
        setup.selected_rows = setup.selected_rows.iter().map(|&row| row_after_move(row, step)).collect();
        setup.selection_anchor = setup.selection_anchor.map(|row| row_after_move(row, step));
        setup.cursor = setup.cursor.map(|row| row_after_move(row, step));
    }
}

/// "Moving 3 rows" next to the pointer.
fn count_label(ctx: &egui::Context, pointer: Pos2, count: usize) {
    egui::Area::new(egui::Id::unique("drum-setup-drag-count"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .fixed_pos(pointer + egui::vec2(16.0, 12.0))
        .constrain(true)
        .show(ctx, |ui| {
            crate::theme::popover().show(ui, |ui| ui.add(egui::Label::new(RichText::new(format!("Moving {count} rows")).size(11.5)).extend()));
        });
}

fn paint_drop_line(ui: &egui::Ui, clip: Rect, row_rects: &[Rect], gap: usize, accent: Color32) {
    if row_rects.is_empty() {
        return;
    }
    let y = if gap == 0 {
        row_rects[0].top() - 1.0
    } else if gap >= row_rects.len() {
        row_rects[row_rects.len() - 1].bottom() + 1.0
    } else {
        (row_rects[gap - 1].bottom() + row_rects[gap].top()) * 0.5
    };
    let left = row_rects[0].left() + 4.0;
    let right = row_rects[0].right() - 4.0;
    let painter = ui.painter().with_clip_rect(clip.expand(6.0));
    painter.line_segment([Pos2::new(left, y), Pos2::new(right, y)], Stroke::new(2.0, accent));
    painter.circle_filled(Pos2::new(left, y), 3.5, accent);
    painter.circle_filled(Pos2::new(right, y), 3.5, accent);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every selection, grabbed row and gap of six rows, against the plain rule: the other rows
    /// keep their order, and the moved ones stand together at the gap in theirs.
    #[test]
    fn moved_rows_stand_together_at_the_gap_and_are_followed() {
        const LEN: usize = 6;
        for mask in 1u32..1 << LEN {
            let rows: Vec<usize> = (0..LEN).filter(|i| mask >> i & 1 == 1).collect();
            for (&grabbed, gap) in rows.iter().flat_map(|row| (0..=LEN).map(move |gap| (row, gap))) {
                let moves = plan_moves(&rows, grabbed, gap, LEN);
                let mut order: Vec<usize> = (0..LEN).collect();
                for &(from, to) in &moves {
                    let row = order.remove(from);
                    order.insert(to, row);
                }
                let stays = |range: std::ops::Range<usize>| range.filter(|i| !rows.contains(i));
                let expected: Vec<usize> = if gap == grabbed || gap == grabbed + 1 {
                    (0..LEN).collect()
                } else {
                    stays(0..gap).chain(rows.iter().copied()).chain(stays(gap..LEN)).collect()
                };
                assert_eq!(order, expected, "rows {rows:?}, grabbed {grabbed}, gap {gap}");
                for row in 0..LEN {
                    let at = moves.iter().fold(row, |at, &step| row_after_move(at, step));
                    assert_eq!(order[at], row, "row {row} is followed through {moves:?}");
                }
            }
        }
    }
}
