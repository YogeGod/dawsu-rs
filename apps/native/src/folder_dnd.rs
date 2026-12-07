//! Drag a sample-set folder header (Normal / Soft / Drum) up or down to reorder the folders
//! (P2-04 S5). Same feel as the lane-header drag (`timeline_dnd`): a press arms it, 4 px of
//! vertical motion starts it, an accent line shows where the folder lands, release commits one
//! `Application::reorder_folders` undo step. Lanes never move between folders.

use crate::lanes::HeaderRow;
use crate::timeline::{Action, Lanes};
use crate::timeline_dnd::LaneDropGeometry;
use eframe::egui::{self, Pos2, Stroke};

/// A folder header press held, possibly dragging.
#[derive(Clone, Debug, PartialEq)]
pub struct FolderDrag {
    group: String,
    origin_y: f32,
    dragging: bool,
    /// Where it would land: insertion index among the shown folders, and the line's y.
    target: Option<(usize, f32)>,
}

/// The shown folders in order with their (top, bottom) y: a folder spans its header and lanes.
fn folder_spans(geom: &LaneDropGeometry, lanes: &Lanes) -> Vec<(String, f32, f32)> {
    let mut spans: Vec<(String, f32, f32)> = Vec::new();
    for (slot, header) in lanes.header.iter().enumerate() {
        let top = geom.rows_top + slot as f32 * geom.row_h;
        match header {
            HeaderRow::Folder { group, .. } => spans.push((group.clone(), top, top + geom.row_h)),
            HeaderRow::Lane(i) if lanes.rows.get(*i).is_some_and(|r| r.group.is_some()) => {
                if let Some(last) = spans.last_mut() {
                    last.2 = top + geom.row_h;
                }
            }
            _ => {}
        }
    }
    spans
}

/// The folder order after moving `group` to insertion index `at` among `shown` (the folders
/// with no shown lanes keep their places after them, as `LaneLayout::normalise` lists them).
pub fn moved_order(shown: &[String], group: &str, at: usize) -> Vec<String> {
    let mut order: Vec<String> = shown.iter().filter(|g| *g != group).cloned().collect();
    let from = shown.iter().position(|g| g == group).unwrap_or(0);
    let at = if at > from { at - 1 } else { at };
    order.insert(at.min(order.len()), group.to_string());
    for g in ["normal", "soft", "drum"] {
        if !order.iter().any(|o| o == g) {
            order.push(g.to_string());
        }
    }
    order
}

/// Starts, updates, paints and commits a folder-header drag. Returns true while it owns the pointer.
pub fn handle_folder_reorder(
    ui: &egui::Ui,
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    state: &mut Option<FolderDrag>,
    enabled: bool,
    actions: &mut Vec<Action>,
) -> bool {
    if !enabled {
        *state = None;
        return false;
    }
    let (pos, pressed, released, down, esc) = ui.input(|i| {
        (
            i.pointer.interact_pos().or(i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.any_down(),
            i.key_pressed(egui::Key::Escape),
        )
    });
    if state.is_some() && esc {
        *state = None;
        return false;
    }
    if state.is_none()
        && pressed
        && let Some(p) = pos
        && geom.outer.contains(p)
        && p.x < geom.time_left
        && ui.ctx().layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background)
    {
        let slot = ((p.y - geom.rows_top) / geom.row_h).floor();
        if slot >= 0.0
            && let Some(HeaderRow::Folder { group, .. }) = lanes.header.get(slot as usize)
        {
            *state = Some(FolderDrag { group: group.clone(), origin_y: p.y, dragging: false, target: None });
        }
    }
    let Some(drag) = state.as_mut() else { return false };
    let spans = folder_spans(geom, lanes);
    if let Some(p) = pos {
        drag.dragging |= (p.y - drag.origin_y).abs() >= 4.0;
        if drag.dragging {
            let from = spans.iter().position(|s| s.0 == drag.group);
            let at = spans.iter().position(|s| p.y < (s.1 + s.2) * 0.5).unwrap_or(spans.len());
            drag.target = match from {
                Some(from) if at != from && at != from + 1 && spans.len() > 1 => {
                    Some((at, spans.get(at).map_or_else(|| spans.last().map_or(0.0, |s| s.2), |s| s.1)))
                }
                _ => None,
            };
        }
    }
    let dragging = drag.dragging;
    if dragging {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some((_, y)) = drag.target {
            let accent = crate::theme::palette().accent;
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("folder-reorder-line")));
            painter.hline(geom.outer.left()..=geom.outer.right(), y, Stroke::new(2.5, accent));
            painter.circle_filled(Pos2::new(geom.outer.left() + 4.0, y), 3.5, accent);
        }
    }
    if released || !down {
        let finished = state.take().expect("checked above");
        if finished.dragging
            && let Some((at, _)) = finished.target
        {
            let shown: Vec<String> = spans.iter().map(|s| s.0.clone()).collect();
            actions.push(Action::ReorderFolders(moved_order(&shown, &finished.group, at)));
        }
    }
    dragging
}

#[cfg(test)]
mod tests {
    use super::moved_order;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn moving_a_folder_puts_it_at_the_insertion_point() {
        let shown = v(&["normal", "soft", "drum"]);
        assert_eq!(moved_order(&shown, "drum", 0), v(&["drum", "normal", "soft"]));
        assert_eq!(moved_order(&shown, "normal", 3), v(&["soft", "drum", "normal"]));
        assert_eq!(moved_order(&shown, "normal", 2), v(&["soft", "normal", "drum"]));
    }

    #[test]
    fn folders_without_shown_lanes_keep_a_place_after_the_rest() {
        assert_eq!(moved_order(&v(&["normal", "soft"]), "soft", 0), v(&["soft", "normal", "drum"]));
    }
}
