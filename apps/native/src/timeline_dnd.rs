//! Timeline drag-and-drop & lane drag-to-reorder helpers (Wave 1 items 2 & 3).
//!
//! Extracted from `timeline.rs` and `main.rs` so legacy files stay within the workspace LOC cap:
//! - OS audio file drop hit-testing (`.wav`, `.ogg`, `.mp3`, `.flac`) onto lane rows or empty space.
//! - Reliable Browser `SampleDrag` hover highlight and drop commit across both lane headers and grid.
//! - Vertical lane-header drag-to-reorder with a Cyan drop-insertion line.

use crate::browser::{SampleDrag, SampleDragBatch};
use crate::lanes::HeaderRow;
use crate::timeline::{Action, Lanes};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke};
use std::path::{Path, PathBuf};

/// Supported OS audio file extensions for timeline drag-and-drop.
pub fn is_audio_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "wav" | "ogg" | "mp3" | "flac"))
}

/// Filters dropped OS paths to supported audio files.
pub fn audio_files_in(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().filter(|p| is_audio_file(p)).cloned().collect()
}

/// Last-frame lane drop geometry recorded by `timeline::show` so OS drops in `main.rs` can hit-test
/// exact lane rows without recomputing scroll or layout math.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneDropGeometry {
    /// Full timeline widget rect (ruler, song, lanes, volume/mixer, overview).
    pub timeline: Rect,
    /// Full lane area including both header column and timeline grid (`rect.left()..main.right()`).
    pub outer: Rect,
    pub time_left: f32,
    pub rows_top: f32,
    pub row_h: f32,
    pub first_slot: usize,
    pub last_slot: usize,
}

impl Default for LaneDropGeometry {
    fn default() -> Self {
        Self { timeline: Rect::NOTHING, outer: Rect::NOTHING, time_left: 0.0, rows_top: 0.0, row_h: 0.0, first_slot: 0, last_slot: 0 }
    }
}

/// Result of hit-testing a drop coordinate against the visible timeline lanes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropTarget {
    ReplaceRow {
        lane_idx: usize,
        scene_row: usize,
        band: Rect,
    },
    /// Dropping OS audio onto an unmapped `HeaderRow::Drum` binds a new sample lane to that drum row.
    ReplaceDrumRow {
        header_slot: usize,
        drum_row_index: usize,
        band: Rect,
    },
    AddNewLane {
        band: Rect,
    },
}

/// Hit-tests `pos` against visible timeline lane rows (both header column and grid).
/// Returns `ReplaceRow` over a replaceable lane row, or `AddNewLane` over empty lane space when
/// `allow_add_new` is enabled.
pub fn hit_test_lane_drop(geom: &LaneDropGeometry, lanes: &Lanes, pos: Pos2, allow_add_new: bool) -> Option<DropTarget> {
    if geom.row_h <= 0.0 || !geom.outer.is_positive() {
        return None;
    }
    if !geom.outer.contains(pos) {
        return (allow_add_new && geom.timeline.contains(pos)).then(|| add_new_lane_target(geom, lanes));
    }
    let slot_f = ((pos.y - geom.rows_top) / geom.row_h).floor();
    if slot_f >= 0.0 {
        let slot = slot_f as usize;
        if slot >= geom.first_slot
            && slot <= geom.last_slot
            && let Some(header_row) = lanes.header.get(slot)
        {
            return match header_row {
                HeaderRow::Lane(i) if lanes.rows[*i].can_replace => {
                    let band = Rect::from_min_max(
                        Pos2::new(geom.outer.left(), geom.rows_top + slot_f * geom.row_h),
                        Pos2::new(geom.outer.right(), geom.rows_top + (slot_f + 1.0) * geom.row_h),
                    )
                    .intersect(geom.outer);
                    Some(DropTarget::ReplaceRow { lane_idx: *i, scene_row: lanes.rows[*i].scene_row, band })
                }
                HeaderRow::Lane(_) => None,
                HeaderRow::Drum { index: Some(drum_row_index), .. } => {
                    let band = Rect::from_min_max(
                        Pos2::new(geom.outer.left(), geom.rows_top + slot_f * geom.row_h),
                        Pos2::new(geom.outer.right(), geom.rows_top + (slot_f + 1.0) * geom.row_h),
                    )
                    .intersect(geom.outer);
                    Some(DropTarget::ReplaceDrumRow { header_slot: slot, drum_row_index: *drum_row_index, band })
                }
                HeaderRow::Drum { index: None, .. } | HeaderRow::Divider | HeaderRow::Piece(_) => None,
                HeaderRow::Folder { .. } => allow_add_new.then(|| add_new_lane_target(geom, lanes)),
            };
        }
    }
    allow_add_new.then(|| add_new_lane_target(geom, lanes))
}

fn add_new_lane_target(geom: &LaneDropGeometry, lanes: &Lanes) -> DropTarget {
    let min_h = geom.row_h.min(geom.outer.height()).max(16.0);
    let top = (geom.rows_top + lanes.header.len() as f32 * geom.row_h).clamp(geom.outer.top(), (geom.outer.bottom() - min_h).max(geom.outer.top()));
    let band = Rect::from_min_max(Pos2::new(geom.outer.left(), top), Pos2::new(geom.outer.right(), (top + min_h).min(geom.outer.bottom())));
    DropTarget::AddNewLane { band }
}

fn paint_drop_band(ui: &egui::Ui, band: Rect, label: &str, accent: Color32) {
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("sample-drop")));
    let wash = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28);
    painter.rect_filled(band, 0.0, wash);
    painter.rect_stroke(band, 0.0, Stroke::new(2.0, accent), egui::StrokeKind::Inside);
    let p = crate::theme::palette();
    let badge_w = (label.len() as f32 * 6.5 + 18.0).clamp(90.0, 260.0);
    let badge = Rect::from_center_size(
        Pos2::new((band.right() - badge_w * 0.5 - 12.0).max(band.left() + badge_w * 0.5 + 8.0), band.center().y),
        egui::vec2(badge_w, 20.0),
    );
    painter.rect(badge, crate::theme::RADIUS_SMALL, p.chrome, Stroke::new(1.0, accent), egui::StrokeKind::Inside);
    painter.text(badge.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.0), p.text);
}

/// Paints hover highlight for OS audio files dragged over the timeline lanes.
pub fn paint_os_audio_hover(ui: &egui::Ui, geom: &LaneDropGeometry, lanes: &Lanes, drums_mode: bool) {
    let has_audio = ui.input(|i| i.raw.hovered_files.iter().any(|f| f.path.as_deref().is_some_and(is_audio_file)));
    if !has_audio {
        return;
    }
    let Some(pos) = ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos())) else {
        return;
    };
    if ui.ctx().layer_id_at(pos).is_some_and(|layer| layer.order != egui::Order::Background) {
        return;
    }
    let p = crate::theme::palette();
    let allow_add_new = !drums_mode;
    if let Some(target) = hit_test_lane_drop(geom, lanes, pos, allow_add_new) {
        match target {
            DropTarget::ReplaceRow { lane_idx, band, .. } => {
                paint_drop_band(ui, band, &format!("Replace {}", lanes.rows[lane_idx].name), p.accent);
            }
            DropTarget::ReplaceDrumRow { header_slot, band, .. } => {
                let name = match lanes.header.get(header_slot) {
                    Some(HeaderRow::Drum { name, .. }) if !name.is_empty() => name.as_str(),
                    _ => "drum row",
                };
                paint_drop_band(ui, band, &format!("Assign to {name}"), p.accent);
            }
            DropTarget::AddNewLane { band } => {
                paint_drop_band(ui, band, "+ Add as new lane", p.accent);
            }
        }
    }
}

/// Handles Browser `SampleDrag` and `SampleDragBatch` hover highlight and drop release across
/// BOTH lane headers and grid. Uses `DragAndDrop::take_payload` directly so child header widgets
/// (`lane-name`, `mute_solo`) never steal hover and swallow the release.
pub fn handle_browser_sample_drop(ui: &egui::Ui, geom: &LaneDropGeometry, lanes: &Lanes, actions: &mut Vec<Action>) {
    let Some(pos) = ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos())) else {
        return;
    };
    if ui.ctx().layer_id_at(pos).is_some_and(|layer| layer.order != egui::Order::Background) {
        return;
    }
    if let Some(batch) = egui::DragAndDrop::payload::<SampleDragBatch>(ui.ctx()) {
        if batch.items.is_empty() {
            return;
        }
        if !geom.outer.contains(pos) && !geom.timeline.contains(pos) {
            return;
        }
        let Some(target) = hit_test_lane_drop(geom, lanes, pos, true) else {
            return;
        };
        let p = crate::theme::palette();
        let count = batch.items.len();
        match target {
            DropTarget::ReplaceRow { lane_idx, scene_row, band } => {
                let label = if count > 1 {
                    format!("Replace {} (+{} new lanes)", lanes.rows[lane_idx].name, count - 1)
                } else {
                    format!("Replace {}", lanes.rows[lane_idx].name)
                };
                paint_drop_band(ui, band, &label, p.accent);
                if ui.input(|i| i.pointer.primary_released())
                    && let Some(batch) = egui::DragAndDrop::take_payload::<SampleDragBatch>(ui.ctx())
                {
                    actions.push(Action::DropSamples { replace_row: Some(scene_row), drags: batch.items.clone() });
                }
            }
            DropTarget::ReplaceDrumRow { header_slot, drum_row_index, band } => {
                let name = match lanes.header.get(header_slot) {
                    Some(HeaderRow::Drum { name, .. }) if !name.is_empty() => name.as_str(),
                    _ => "drum row",
                };
                paint_drop_band(ui, band, &format!("Assign to {name}"), p.accent);
                if ui.input(|i| i.pointer.primary_released())
                    && let Some(batch) = egui::DragAndDrop::take_payload::<SampleDragBatch>(ui.ctx())
                    && let Some(first) = batch.items.first()
                {
                    actions.push(Action::DropDrumRowSample { drum_row_index, drag: first.clone() });
                }
            }
            DropTarget::AddNewLane { band } => {
                paint_drop_band(ui, band, &format!("+ Add {count} new lanes"), p.accent);
                if ui.input(|i| i.pointer.primary_released())
                    && let Some(batch) = egui::DragAndDrop::take_payload::<SampleDragBatch>(ui.ctx())
                {
                    actions.push(Action::DropSamples { replace_row: None, drags: batch.items.clone() });
                }
            }
        }
        return;
    }
    let Some(payload) = egui::DragAndDrop::payload::<SampleDrag>(ui.ctx()) else {
        return;
    };
    if !geom.outer.contains(pos) && !(payload.library && geom.timeline.contains(pos)) {
        return;
    }
    let Some(target) = hit_test_lane_drop(geom, lanes, pos, payload.library) else {
        return;
    };
    let p = crate::theme::palette();
    match target {
        DropTarget::ReplaceRow { lane_idx, scene_row, band } => {
            paint_drop_band(ui, band, &format!("Assign to {}", lanes.rows[lane_idx].name), p.accent);
            if ui.input(|i| i.pointer.primary_released())
                && let Some(drag) = egui::DragAndDrop::take_payload::<SampleDrag>(ui.ctx())
            {
                actions.push(Action::DropSample { row: scene_row, drag: (*drag).clone() });
            }
        }
        DropTarget::ReplaceDrumRow { header_slot, drum_row_index, band } => {
            let name = match lanes.header.get(header_slot) {
                Some(HeaderRow::Drum { name, .. }) if !name.is_empty() => name.as_str(),
                _ => "drum row",
            };
            paint_drop_band(ui, band, &format!("Assign to {name}"), p.accent);
            if ui.input(|i| i.pointer.primary_released())
                && let Some(drag) = egui::DragAndDrop::take_payload::<SampleDrag>(ui.ctx())
            {
                actions.push(Action::DropDrumRowSample { drum_row_index, drag: (*drag).clone() });
            }
        }
        DropTarget::AddNewLane { band } => {
            paint_drop_band(ui, band, "+ Add as new lane", p.accent);
            if ui.input(|i| i.pointer.primary_released())
                && let Some(drag) = egui::DragAndDrop::take_payload::<SampleDrag>(ui.ctx())
            {
                actions.push(Action::DropNewLaneSample { drag: (*drag).clone() });
            }
        }
    }
}

/// Active vertical drag-to-reorder gesture on one or more selected timeline lane headers.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneReorderDrag {
    pub lane_idx: usize,
    pub moving_lanes: Vec<usize>,
    pub moving_keys: Vec<String>,
    pub group: Option<&'static str>,
    pub origin_y: f32,
    pub dragging: bool,
    pub target: Option<ReorderTarget>,
}

/// Resolved drop insertion slot between sibling lanes in the same folder group.
#[derive(Clone, Debug, PartialEq)]
pub struct ReorderTarget {
    pub target_key: String,
    pub after: bool,
    pub line_y: f32,
}

struct SiblingUnit {
    lane_idx: usize,
    colour_key: String,
    top_y: f32,
    bottom_y: f32,
}

/// Computes the drop-insertion target for dragging `drag` vertically to `pointer_y`.
fn resolve_reorder_target(drag: &LaneReorderDrag, geom: &LaneDropGeometry, lanes: &Lanes, pointer_y: f32, drums: bool) -> Option<ReorderTarget> {
    let mut units: Vec<SiblingUnit> = Vec::new();
    for (slot, header_row) in lanes.header.iter().enumerate() {
        // An unfolded drum's own row starts a unit that no drag holds; its sounds belong to it.
        let (i, row) = match *header_row {
            HeaderRow::Lane(i) => (i, &lanes.rows[i]),
            HeaderRow::Piece(i) => (usize::MAX, &lanes.pieces[i]),
            _ => continue,
        };
        // Drum rows have no sample-set folders: any row can move past any other.
        if (!drums && row.group != drag.group) || row.colour_key.is_empty() {
            continue;
        }
        let top = geom.rows_top + slot as f32 * geom.row_h;
        let bottom = top + geom.row_h;
        if row.layer {
            if let Some(last) = units.last_mut() {
                last.bottom_y = bottom;
            }
        } else {
            units.push(SiblingUnit { lane_idx: i, colour_key: row.colour_key.clone(), top_y: top, bottom_y: bottom });
        }
    }
    let moving_unit_positions: Vec<usize> = (0..units.len()).filter(|&idx| drag.moving_lanes.contains(&units[idx].lane_idx)).collect();
    if moving_unit_positions.is_empty() || moving_unit_positions.len() == units.len() {
        return None;
    }
    let remaining: Vec<usize> = (0..units.len()).filter(|idx| !moving_unit_positions.contains(idx)).collect();
    let mut ins = units.len();
    for (idx, u) in units.iter().enumerate() {
        if pointer_y < (u.top_y + u.bottom_y) * 0.5 {
            ins = idx;
            break;
        }
    }
    let rem_pos = (0..ins).filter(|idx| !moving_unit_positions.contains(idx)).count();
    let mut cand = Vec::with_capacity(units.len());
    cand.extend_from_slice(&remaining[..rem_pos]);
    cand.extend_from_slice(&moving_unit_positions);
    cand.extend_from_slice(&remaining[rem_pos..]);
    if cand.iter().enumerate().all(|(a, &b)| a == b) {
        return None;
    }
    let (target_key, after) =
        if rem_pos < remaining.len() { (units[remaining[rem_pos]].colour_key.clone(), false) } else { (units[*remaining.last()?].colour_key.clone(), true) };
    let line_y = if ins < units.len() { units[ins].top_y } else { units.last()?.bottom_y };
    Some(ReorderTarget { target_key, after, line_y })
}

/// Returns whether `x` lies in a movable lane header's drag zone (left number/icon strip or
/// lane name zone, excluding M/S, family fold arrow, VST tag, and +/- buttons).
#[cfg(test)]
pub fn in_lane_reorder_zone(geom: &LaneDropGeometry, row: &crate::timeline::Row, x: f32) -> bool {
    in_lane_reorder_zone_with_merge(geom, row, x, None)
}

/// Like [`in_lane_reorder_zone`], also excluding an active amber sample-set merge pill span.
pub fn in_lane_reorder_zone_with_merge(geom: &LaneDropGeometry, row: &crate::timeline::Row, x: f32, merge_badge: Option<(f32, f32)>) -> bool {
    if let Some((badge_left, badge_right)) = merge_badge
        && x >= badge_left
        && x <= badge_right
    {
        return false;
    }
    if row.layer || row.colour_key.is_empty() || x < geom.outer.left() || x >= geom.time_left {
        return false;
    }
    // The painter's own layout (UX review L10), so the zone follows controls that give way.
    let slots = crate::timeline::header_layout::header_slots(geom.outer.left(), geom.time_left, row);
    if x < slots.mute {
        return true;
    }
    let name_right = merge_badge.map_or(slots.name_right, |(left, _)| slots.name_right.min(left));
    x >= slots.name_left && x < name_right
}

/// Starts, updates, paints, and commits vertical lane-header drag-to-reorder.
/// Returns `true` when an active reorder drag owns the pointer this frame.
#[expect(clippy::too_many_arguments, reason = "reorder gesture inputs plus selection and optional merge pill exclusion")]
pub fn handle_lane_reorder(
    ui: &egui::Ui,
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    drag_state: &mut Option<LaneReorderDrag>,
    enabled: bool,
    drums: bool,
    selected_rows: &[usize],
    merge_overlay: Option<&crate::timeline_merges::SetMergeOverlay>,
    actions: &mut Vec<Action>,
) -> bool {
    if !enabled {
        *drag_state = None;
        return false;
    }
    let (pos, pressed, released, right_pressed, any_down, esc, alt) = ui.input(|i| {
        (
            i.pointer.interact_pos().or(i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.secondary_pressed(),
            i.pointer.any_down(),
            i.key_pressed(egui::Key::Escape),
            i.modifiers.alt,
        )
    });

    if drag_state.is_some() && (esc || right_pressed) {
        *drag_state = None;
        return false;
    }

    // Begin pending reorder when primary-pressing on a movable lane header's drag zone
    // (number/tile strip left of M/S, or the lane name zone clear of M/S, fold arrow, VST, +/-).
    // Alt+click is reserved for opening the Track Color popover and never starts a reorder drag.
    if drag_state.is_none()
        && pressed
        && !alt
        && !egui::DragAndDrop::has_any_payload(ui.ctx())
        && let Some(p) = pos
        && geom.outer.contains(p)
        && p.x < geom.time_left
        && ui.ctx().layer_id_at(p).is_none_or(|layer| layer.order == egui::Order::Background)
    {
        let slot_f = ((p.y - geom.rows_top) / geom.row_h).floor();
        if slot_f >= 0.0 {
            let slot = slot_f as usize;
            if slot >= geom.first_slot
                && slot <= geom.last_slot
                && let Some(&HeaderRow::Lane(lane_idx)) = lanes.header.get(slot)
            {
                let row = &lanes.rows[lane_idx];
                let merge_badge = merge_overlay.and_then(|ov| ov.header_badge_span(geom.outer.left(), geom.time_left, row));
                if in_lane_reorder_zone_with_merge(geom, row, p.x, merge_badge) {
                    let in_selection = row.members.iter().any(|r| selected_rows.contains(r));
                    let mut moving_lanes: Vec<usize> = if in_selection {
                        lanes
                            .header
                            .iter()
                            .filter_map(|h| match *h {
                                HeaderRow::Lane(i) => Some(i),
                                _ => None,
                            })
                            .filter(|&i| {
                                let candidate = &lanes.rows[i];
                                !candidate.layer
                                    && !candidate.colour_key.is_empty()
                                    && (drums || candidate.group == row.group)
                                    && candidate.members.iter().any(|r| selected_rows.contains(r))
                            })
                            .collect()
                    } else {
                        vec![lane_idx]
                    };
                    if !moving_lanes.contains(&lane_idx) {
                        moving_lanes.push(lane_idx);
                    }
                    let moving_keys = moving_lanes.iter().map(|&i| lanes.rows[i].colour_key.clone()).collect();
                    *drag_state = Some(LaneReorderDrag { lane_idx, moving_lanes, moving_keys, group: row.group, origin_y: p.y, dragging: false, target: None });
                }
            }
        }
    }

    let Some(drag) = drag_state.as_mut() else {
        return false;
    };

    if let Some(p) = pos {
        if !drag.dragging && (p.y - drag.origin_y).abs() >= 4.0 {
            drag.dragging = true;
        }
        if drag.dragging {
            drag.target = resolve_reorder_target(drag, geom, lanes, p.y, drums);
        }
    }
    // Over another sample-set folder's lanes: no target, lanes stay in their folder (P2-04).
    let other_folder = !drums
        && drag.dragging
        && pos.is_some_and(|p| {
            let slot = ((p.y - geom.rows_top) / geom.row_h).floor();
            slot >= 0.0 && matches!(lanes.header.get(slot as usize), Some(HeaderRow::Lane(i)) if lanes.rows[*i].group != drag.group)
        });
    if other_folder {
        drag.target = None;
    }

    let is_dragging = drag.dragging;
    if is_dragging {
        ui.ctx().set_cursor_icon(if other_folder { egui::CursorIcon::NotAllowed } else { egui::CursorIcon::Grabbing });
        let accent = crate::theme::palette().accent;
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("lane-reorder-line")));
        for &moving_idx in &drag.moving_lanes {
            if let Some(slot) = lanes.header.iter().position(|h| matches!(h, HeaderRow::Lane(i) if *i == moving_idx)) {
                let top = geom.rows_top + slot as f32 * geom.row_h;
                let src = Rect::from_min_max(Pos2::new(geom.outer.left(), top), Pos2::new(geom.time_left, top + geom.row_h)).intersect(geom.outer);
                painter.rect_stroke(src, 0.0, Stroke::new(1.5, accent), egui::StrokeKind::Inside);
            }
        }
        if drag.moving_lanes.len() > 1
            && let Some(p) = pos
        {
            let pal = crate::theme::palette();
            let tip = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("lane-reorder-count")));
            let galley = tip.layout_no_wrap(format!("Moving {} lanes", drag.moving_lanes.len()), egui::FontId::proportional(11.5), pal.text);
            let chip = Rect::from_min_size(p + egui::vec2(14.0, 10.0), galley.size() + egui::vec2(14.0, 8.0));
            tip.rect(chip, crate::theme::RADIUS_SMALL, pal.chrome, Stroke::new(1.0, accent), egui::StrokeKind::Inside);
            tip.galley(chip.min + egui::vec2(7.0, 4.0), galley, pal.text);
        }
        if let Some(target) = &drag.target
            && geom.outer.is_positive()
            && geom.outer.height() >= 2.0
        {
            let y = target.line_y.clamp(geom.outer.top() + 1.0, geom.outer.bottom() - 1.0);
            painter.hline(geom.outer.left()..=geom.outer.right(), y, Stroke::new(2.5, accent));
            painter.circle_filled(Pos2::new(geom.outer.left() + 4.0, y), 3.5, accent);
            painter.circle_filled(Pos2::new(geom.time_left, y), 3.5, accent);
        }
    }

    if released || !any_down {
        if other_folder {
            actions.push(Action::Refused("Lanes stay in their sample-set folder."));
        }
        let finished = drag_state.take().expect("checked above");
        if finished.dragging
            && let Some(target) = finished.target
        {
            actions.push(Action::ReorderLanes { moving_keys: finished.moving_keys, target_key: target.target_key, after: target.after });
        }
    }
    is_dragging
}

/// Commits a single-lane reorder (from menu Move Up/Down) via `Application::reorder_lanes`.
pub fn commit_lane_reorder(
    app: &mut dawsu_application::Application,
    scene: Option<&dawsu_application::view::SceneSnapshot>,
    moving_key: &str,
    target_key: &str,
    after: bool,
) {
    commit_lanes_reorder(app, scene, &[moving_key.to_string()], target_key, after);
}

/// Commits a single- or multi-lane reorder via `Application::reorder_lanes` as one undo step.
pub fn commit_lanes_reorder(
    app: &mut dawsu_application::Application,
    scene: Option<&dawsu_application::view::SceneSnapshot>,
    moving_keys: &[String],
    target_key: &str,
    after: bool,
) {
    let Some(scene) = scene else { return };
    let base: Vec<usize> = scene.lane_order.clone();
    let saved: Vec<String> = crate::timeline::saved_order(scene, base).into_iter().filter_map(|r| scene.lanes.get(r).map(|l| l.colour_key.clone())).collect();
    let old = app.document().and_then(|d| d.lane_layout()).map(|l| l.lane_order.clone()).unwrap_or_default();
    if let Some(order) = crate::lane_menu::move_group_order(&saved, &old, moving_keys, target_key, if after { 1 } else { -1 })
        && let Err(error) = app.reorder_lanes(order)
    {
        app.set_error(Some(error));
    }
}

/// Sequence of drum map row moves for dragging one or more selected rows in Drums view. A kit piece
/// moves as a whole, and nothing lands between its sounds.
pub fn drum_rows_moves(
    drums: &[dawsu_application::drum_view::DrumRowSnapshot],
    scene: &dawsu_application::view::SceneSnapshot,
    moving_keys: &[String],
    target_key: &str,
    after: bool,
) -> Vec<(usize, usize)> {
    let pieces = dawsu_application::drum_view::shown_pieces(drums);
    // The drum map rows that a lane stands for: its own, or all of its piece's.
    let rows_of = |key: &str| -> Vec<usize> {
        let Some(at) = drums.iter().position(|d| d.row.and_then(|r| scene.lanes.get(r)).is_some_and(|l| l.colour_key == key)) else { return Vec::new() };
        let shown = pieces.iter().find(|p| p.rows.contains(&at)).map_or_else(|| vec![at], |p| p.rows.clone());
        shown.into_iter().filter_map(|i| drums[i].drum_row_index).collect()
    };
    let target = rows_of(target_key);
    let Some(target_orig) = (if after { target.iter().max() } else { target.iter().min() }).copied() else {
        return Vec::new();
    };
    let mut moving_orig: Vec<usize> = Vec::new();
    for idx in moving_keys.iter().flat_map(|key| rows_of(key)) {
        if !target.contains(&idx) && !moving_orig.contains(&idx) {
            moving_orig.push(idx);
        }
    }
    let max_idx = drums.iter().filter_map(|d| d.drum_row_index).max().unwrap_or(0).max(target_orig);
    drum_rows_moves_by_index(max_idx, &moving_orig, target_orig, after)
}

fn drum_rows_moves_by_index(max_idx: usize, moving_orig: &[usize], target_orig: usize, after: bool) -> Vec<(usize, usize)> {
    if moving_orig.is_empty() {
        return Vec::new();
    }
    let mut cur: Vec<usize> = (0..=max_idx).collect();
    let mut moves = Vec::new();
    if after {
        for &m in moving_orig.iter().rev() {
            let Some(from) = cur.iter().position(|&x| x == m) else { continue };
            let Some(tgt) = cur.iter().position(|&x| x == target_orig) else { continue };
            let to = tgt - usize::from(from < tgt) + 1;
            if from != to {
                let item = cur.remove(from);
                cur.insert(to, item);
                moves.push((from, to));
            }
        }
    } else {
        for &m in moving_orig {
            let Some(from) = cur.iter().position(|&x| x == m) else { continue };
            let Some(tgt) = cur.iter().position(|&x| x == target_orig) else { continue };
            let to = tgt - usize::from(from < tgt);
            if from != to {
                let item = cur.remove(from);
                cur.insert(to, item);
                moves.push((from, to));
            }
        }
    }
    moves
}

/// Surfaces the osu! Ranking Criteria warning for dropped `.mp3` hitsound samples that succeeded
/// (matching `inspector_track_header::replace_active_lane_sample`). Files listed in `failed_tail`
/// (from `drop_samples`' `"Not added: ..."` suffix) were rejected and must not warn.
pub(crate) fn warn_mp3_drops(app: &mut dawsu_application::Application, files: &[PathBuf], failed_tail: &str) {
    for file in files {
        if file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mp3")) {
            let name = file.file_name().map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().into_owned());
            if !failed_tail.is_empty() && failed_tail.contains(&format!("{name} (")) {
                continue;
            }
            app.push_warning(dawsu_application::SampleHealthIssue::Mp3ActiveHitsound.plain_english(&name));
        }
    }
}

/// Appends a clear status notice and shows a toast when a sample was assigned/replaced while an
/// active Drum VST3 still overrides live playback.
fn append_drum_vst_override(app: &mut dawsu_application::Application) {
    const MSG: &str = "Sample replaced on lane; Drum VST3 still overrides live playback until bounced or bypassed.";
    let current = app.status().trim().to_string();
    if current.is_empty() {
        app.set_status(MSG);
    } else if !current.contains(MSG) {
        app.set_status(format!("{current} {MSG}"));
    }
    crate::toasts::show(crate::toasts::Input { tone: "info", title: "Drum VST3 active".into(), body: MSG.into(), ..Default::default() });
}

/// Handles OS audio files (`.wav`/`.ogg`/`.mp3`/`.flac`) dropped onto the timeline lanes or empty space.
/// When a pointer position is known (`Some`), drops outside the timeline lane area or onto a
/// non-replaceable lane are ignored instead of silently adding a new lane. In Drums view, drops
/// onto an unmapped `HeaderRow::Drum` create and bind a lane to that drum row in 1 Undo step.
pub fn apply_os_audio_drop(
    app: &mut dawsu_application::Application,
    drums: &mut dawsu_application::drum_view::DrumView,
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    drums_mode: bool,
    files: &[PathBuf],
    drop_pos: Option<Pos2>,
) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let allow_add_new = !drums_mode;
    let target = match drop_pos {
        Some(p) => match hit_test_lane_drop(geom, lanes, p, allow_add_new) {
            Some(t) => Some(t),
            None => return,
        },
        None if drums_mode => return,
        None => None,
    };

    if let Some(DropTarget::ReplaceDrumRow { drum_row_index, .. }) = target {
        let Some(first) = files.first() else { return };
        match app.add_lane_from_file(&map, first) {
            Ok(identity) => {
                let key = dawsu_application::presentation::scene_lane_key(&identity);
                if let Err(error) = drums.apply_action_and_sync(
                    app,
                    &map,
                    dawsu_application::drum_view::DrumMapAction::AssignRow { row_index: drum_row_index, lane_key: Some(key) },
                ) {
                    app.set_error(Some(error));
                    return;
                }
                warn_mp3_drops(app, std::slice::from_ref(first), "");
                if app.drum_vst().is_some_and(|v| v.is_enabled()) {
                    append_drum_vst_override(app);
                }
            }
            Err(error) => app.set_error(Some(error)),
        }
        return;
    }

    // In Drums mode, dropping onto a mapped drum row replaces only that row (never adding unrelated lanes).
    let drop_files = if drums_mode { &files[..1.min(files.len())] } else { files };
    let merged_row = match target {
        Some(DropTarget::ReplaceRow { lane_idx, .. }) if drums_mode && lanes.rows[lane_idx].members.len() > 1 && !lanes.rows[lane_idx].family_head => {
            Some((lanes.rows[lane_idx].name.clone(), lanes.rows[lane_idx].members.len()))
        }
        _ => None,
    };
    // The first file replaces the lane under the pointer; all files land as one undo step (P2-04).
    let replace = match target {
        Some(DropTarget::ReplaceRow { scene_row, .. }) => {
            app.set_active_lane(scene_row);
            app.document().and_then(|d| d.composer.lanes.get(scene_row).cloned())
        }
        _ => None,
    };
    let replaced = replace.is_some();
    let version_before = app.document().map(|d| d.composer.history.version());
    match app.drop_samples(&map, replace, drop_files) {
        Ok(()) => {
            let changed = app.document().map(|d| d.composer.history.version()) != version_before;
            let failed_tail = app.status().split_once("Not added:").map(|(_, rest)| rest.to_string()).unwrap_or_default();
            if changed {
                warn_mp3_drops(app, drop_files, &failed_tail);
                if let Some((name, count)) = merged_row
                    && failed_tail.is_empty()
                {
                    app.set_status(format!("Replaced {name} ({count} merged lanes consolidated)."));
                }
                if replaced && app.drum_vst().is_some_and(|v| v.is_enabled()) {
                    append_drum_vst_override(app);
                }
            }
        }
        Err(error) => app.set_error(Some(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lanes::LaneIcon;
    use crate::timeline::Row;

    fn sample_row(can_replace: bool) -> Row {
        Row {
            scene_row: 0,
            key: "k".into(),
            members: vec![0],
            keys: vec!["k".into()],
            colour_key: "Skin|normal-hitnormal".into(),
            member_colour_keys: vec!["Skin|normal-hitnormal".into()],
            colour: None,
            name: "Hit".into(),
            caption: None,
            set: "Normal".into(),
            icon: LaneIcon::Normal,
            group: Some("normal"),
            muted: false,
            solo: false,
            family: None,
            family_head: false,
            layer: false,
            can_add_layer: true,
            remove: Some(true),
            can_replace,
            default_name: "Hit".into(),
            hit_count: 0,
            source_key: "k".into(),
            vst: None,
            hits_ms: Vec::new(),
            volumes: Vec::new(),
            gains: Vec::new(),
            on_object: Vec::new(),
            selected: Vec::new(),
            hit_colors: Vec::new(),
            piece: None,
        }
    }

    #[test]
    fn hit_test_rejects_non_replaceable_lane_and_outside_positions() {
        let geom = LaneDropGeometry {
            timeline: Rect::from_min_max(Pos2::new(100.0, 80.0), Pos2::new(900.0, 700.0)),
            outer: Rect::from_min_max(Pos2::new(100.0, 200.0), Pos2::new(900.0, 500.0)),
            time_left: 340.0,
            rows_top: 200.0,
            row_h: 40.0,
            first_slot: 0,
            last_slot: 1,
        };
        let lanes = Lanes {
            rows: vec![sample_row(false), sample_row(true)],
            header: vec![HeaderRow::Lane(0), HeaderRow::Lane(1)],
            others: Default::default(),
            overview: Vec::new(),
            hidden_skin: 0,
            pieces: Vec::new(),
            folder_colours: Default::default(),
        };
        // Non-replaceable row (e.g. slider slide) returns None even with allow_add_new=true.
        assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 220.0), true), None);
        // Outside timeline rect (e.g. Browser or Inspector) returns None.
        assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(50.0, 220.0), true), None);
        // Replaceable row returns ReplaceRow.
        assert!(matches!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 260.0), true), Some(DropTarget::ReplaceRow { lane_idx: 1, .. })));
        // Empty space below rows returns AddNewLane.
        assert!(matches!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 320.0), true), Some(DropTarget::AddNewLane { .. })));
        // Lower timeline area below lanes (e.g. volume lane when lanes fill viewport) returns AddNewLane when allowed.
        assert!(matches!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 560.0), true), Some(DropTarget::AddNewLane { .. })));
        assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 560.0), false), None);
    }

    #[test]
    fn hit_test_targets_unmapped_drum_rows_instead_of_adding_unrelated_lanes() {
        let geom = LaneDropGeometry {
            timeline: Rect::from_min_max(Pos2::new(100.0, 80.0), Pos2::new(900.0, 700.0)),
            outer: Rect::from_min_max(Pos2::new(100.0, 200.0), Pos2::new(900.0, 500.0)),
            time_left: 340.0,
            rows_top: 200.0,
            row_h: 40.0,
            first_slot: 0,
            last_slot: 1,
        };
        let lanes = Lanes {
            rows: vec![sample_row(true)],
            header: vec![HeaderRow::Lane(0), HeaderRow::Drum { name: "Crash".into(), index: Some(4) }],
            others: Default::default(),
            overview: Vec::new(),
            hidden_skin: 0,
            pieces: Vec::new(),
            folder_colours: Default::default(),
        };
        assert!(matches!(
            hit_test_lane_drop(&geom, &lanes, Pos2::new(180.0, 260.0), false),
            Some(DropTarget::ReplaceDrumRow { header_slot: 1, drum_row_index: 4, .. })
        ));
        assert!(matches!(hit_test_lane_drop(&geom, &lanes, Pos2::new(180.0, 220.0), false), Some(DropTarget::ReplaceRow { lane_idx: 0, .. })));
        // Empty space below drum rows does not add unrelated lanes when allow_add_new is false.
        assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(180.0, 320.0), false), None);
    }

    #[test]
    fn reorder_zone_excludes_family_arrow_vst_tag_and_plus_minus() {
        let geom = LaneDropGeometry {
            timeline: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(800.0, 600.0)),
            outer: Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(800.0, 400.0)),
            time_left: 250.0,
            rows_top: 100.0,
            row_h: 40.0,
            first_slot: 0,
            last_slot: 0,
        };
        let mut row = sample_row(true);
        row.family_head = true;
        row.vst = Some(true);
        // Left handle strip (< 60) is draggable; M/S (62..114) is not.
        assert!(in_lane_reorder_zone(&geom, &row, 20.0));
        assert!(!in_lane_reorder_zone(&geom, &row, 70.0));
        // Family fold arrow (120..134) must not start a reorder drag.
        assert!(!in_lane_reorder_zone(&geom, &row, 126.0));
        // Name zone (134..right-2) is draggable (right = 250-4-22-18-30 = 176).
        assert!(in_lane_reorder_zone(&geom, &row, 150.0));
        // VST tag (176..206) must not start a reorder drag.
        assert!(!in_lane_reorder_zone(&geom, &row, 185.0));
        // Without the VST tag the name zone grows to the + button (right = 250-4-22-18 = 206):
        // the name is draggable, + (206..224) and − (224..246) are not.
        row.vst = None;
        assert!(in_lane_reorder_zone(&geom, &row, 185.0));
        assert!(!in_lane_reorder_zone(&geom, &row, 210.0));
        assert!(!in_lane_reorder_zone(&geom, &row, 230.0));
    }

    #[test]
    fn reorder_zone_with_merge_excludes_amber_merge_pill() {
        let geom = LaneDropGeometry {
            timeline: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(800.0, 600.0)),
            outer: Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(800.0, 400.0)),
            time_left: 250.0,
            rows_top: 100.0,
            row_h: 40.0,
            first_slot: 0,
            last_slot: 0,
        };
        let row = sample_row(true);
        let with_merge = crate::timeline::header_layout::header_slots_with_merge(geom.outer.left(), geom.time_left, &row, 4);
        let badge = with_merge.merge_badge.expect("merge pill fits at 250 px");
        assert!(in_lane_reorder_zone_with_merge(&geom, &row, (with_merge.slots.name_left + with_merge.slots.name_right) * 0.5, Some(badge)));
        assert!(!in_lane_reorder_zone_with_merge(&geom, &row, (badge.0 + badge.1) * 0.5, Some(badge)));
    }

    #[test]
    fn resolve_reorder_target_handles_contiguous_and_non_contiguous_multi_lane_blocks() {
        let geom = LaneDropGeometry {
            timeline: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(800.0, 600.0)),
            outer: Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(800.0, 400.0)),
            time_left: 250.0,
            rows_top: 100.0,
            row_h: 40.0,
            first_slot: 0,
            last_slot: 3,
        };
        let make_row = |key: &str| {
            let mut r = sample_row(true);
            r.colour_key = key.into();
            r
        };
        let lanes = Lanes {
            rows: vec![make_row("a"), make_row("b"), make_row("c"), make_row("d")],
            header: vec![HeaderRow::Lane(0), HeaderRow::Lane(1), HeaderRow::Lane(2), HeaderRow::Lane(3)],
            others: Default::default(),
            overview: Vec::new(),
            hidden_skin: 0,
            pieces: Vec::new(),
            folder_colours: Default::default(),
        };

        // Contiguous block [a, b]: dropping above a, between a/b, or before c is a no-op; before d or after d moves.
        let contiguous = LaneReorderDrag {
            lane_idx: 0,
            moving_lanes: vec![0, 1],
            moving_keys: vec!["a".into(), "b".into()],
            group: Some("normal"),
            origin_y: 120.0,
            dragging: true,
            target: None,
        };
        assert_eq!(resolve_reorder_target(&contiguous, &geom, &lanes, 105.0, false), None);
        assert_eq!(resolve_reorder_target(&contiguous, &geom, &lanes, 145.0, false), None);
        assert_eq!(resolve_reorder_target(&contiguous, &geom, &lanes, 185.0, false), None);
        let before_d = resolve_reorder_target(&contiguous, &geom, &lanes, 225.0, false).expect("move before d");
        assert_eq!((before_d.target_key.as_str(), before_d.after), ("d", false));
        let after_d = resolve_reorder_target(&contiguous, &geom, &lanes, 255.0, false).expect("move after d");
        assert_eq!((after_d.target_key.as_str(), after_d.after), ("d", true));

        // Non-contiguous block [a, c]: dropping right above c still uses non-moving anchor "d".
        let non_contig = LaneReorderDrag {
            lane_idx: 0,
            moving_lanes: vec![0, 2],
            moving_keys: vec!["a".into(), "c".into()],
            group: Some("normal"),
            origin_y: 120.0,
            dragging: true,
            target: None,
        };
        let above_c = resolve_reorder_target(&non_contig, &geom, &lanes, 185.0, false).expect("collapse [a, c] before d");
        assert_eq!((above_c.target_key.as_str(), above_c.after), ("d", false));
        let top = resolve_reorder_target(&non_contig, &geom, &lanes, 105.0, false).expect("collapse [a, c] before b");
        assert_eq!((top.target_key.as_str(), top.after), ("b", false));
    }

    #[test]
    fn drum_rows_moves_preserves_block_order_in_all_four_directions() {
        let apply = |mut order: Vec<usize>, moves: &[(usize, usize)]| -> Vec<usize> {
            for &(from, to) in moves {
                let item = order.remove(from);
                order.insert(to, item);
            }
            order
        };
        // Contiguous [0, 1] after 3 -> [2, 3, 0, 1]
        assert_eq!(apply(vec![0, 1, 2, 3], &drum_rows_moves_by_index(3, &[0, 1], 3, true)), vec![2, 3, 0, 1]);
        // Contiguous [2, 3] before 0 -> [2, 3, 0, 1]
        assert_eq!(apply(vec![0, 1, 2, 3], &drum_rows_moves_by_index(3, &[2, 3], 0, false)), vec![2, 3, 0, 1]);
        // Non-contiguous [0, 2] before 1 -> [0, 2, 1, 3]
        assert_eq!(apply(vec![0, 1, 2, 3], &drum_rows_moves_by_index(3, &[0, 2], 1, false)), vec![0, 2, 1, 3]);
        // Non-contiguous [0, 2] after 1 -> [1, 0, 2, 3]
        assert_eq!(apply(vec![0, 1, 2, 3], &drum_rows_moves_by_index(3, &[0, 2], 1, true)), vec![1, 0, 2, 3]);
    }

    #[test]
    fn an_unfolded_drum_is_one_place_to_drop_a_lane_next_to() {
        let row = |key: &str, layer: bool| Row { colour_key: key.into(), layer, ..sample_row(true) };
        let lanes = Lanes {
            rows: vec![row("kick", false), row("snare", true), row("ghost", true), row("ride", false)],
            header: vec![HeaderRow::Lane(0), HeaderRow::Piece(0), HeaderRow::Lane(1), HeaderRow::Lane(2), HeaderRow::Lane(3)],
            pieces: vec![row("snare", false)],
            ..Default::default()
        };
        let geom = LaneDropGeometry {
            outer: egui::Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(1000.0, 300.0)),
            time_left: 200.0,
            rows_top: 100.0,
            row_h: 40.0,
            first_slot: 0,
            last_slot: 4,
            ..Default::default()
        };
        let drag = |lane_idx: usize, key: &str| LaneReorderDrag {
            lane_idx,
            moving_lanes: vec![lane_idx],
            moving_keys: vec![key.into()],
            group: None,
            origin_y: 0.0,
            dragging: true,
            target: None,
        };
        let above = resolve_reorder_target(&drag(3, "ride"), &geom, &lanes, 165.0, true).expect("above the drum");
        assert_eq!((above.target_key.as_str(), above.after, above.line_y), ("snare", false, 140.0));
        // Below its middle the lane lands after all of its sounds, before the ride.
        let below = resolve_reorder_target(&drag(0, "kick"), &geom, &lanes, 235.0, true).expect("below the drum");
        assert_eq!((below.target_key.as_str(), below.after, below.line_y), ("ride", false, 260.0));
    }
}
