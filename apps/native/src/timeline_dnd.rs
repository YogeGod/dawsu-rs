//! Timeline drag-and-drop & lane drag-to-reorder helpers (Wave 1 items 2 & 3).
//!
//! Extracted from `timeline.rs` and `main.rs` so legacy files stay within the workspace LOC cap:
//! - OS audio file drop hit-testing (`.wav`, `.ogg`, `.mp3`, `.flac`) onto lane rows or empty space.
//! - Reliable Browser `SampleDrag` hover highlight and drop commit across both lane headers and grid.
//! - Vertical lane-header drag-to-reorder with a Cyan drop-insertion line.

use crate::browser::SampleDrag;
use crate::lanes::HeaderRow;
use crate::timeline::{Action, Lanes};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke};
use std::path::{Path, PathBuf};

/// Supported OS audio file extensions for timeline drag-and-drop.
pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "wav" | "ogg" | "mp3" | "flac"))
}

/// Filters dropped OS paths to supported audio files.
pub fn audio_files_in(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().filter(|p| is_audio_file(p)).cloned().collect()
}

/// Last-frame lane drop geometry recorded by `timeline::show` so OS drops in `main.rs` can hit-test
/// exact lane rows without recomputing scroll or layout math.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneDropGeometry {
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
        Self {
            outer: Rect::NOTHING,
            time_left: 0.0,
            rows_top: 0.0,
            row_h: 0.0,
            first_slot: 0,
            last_slot: 0,
        }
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
    AddNewLane {
        band: Rect,
    },
}

/// Hit-tests `pos` against visible timeline lane rows (both header column and grid).
/// Returns `ReplaceRow` over a replaceable lane row, or `AddNewLane` over empty lane space when
/// `allow_add_new` is enabled.
pub fn hit_test_lane_drop(
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    pos: Pos2,
    allow_add_new: bool,
) -> Option<DropTarget> {
    if !geom.outer.contains(pos) || geom.row_h <= 0.0 {
        return None;
    }
    let slot_f = ((pos.y - geom.rows_top) / geom.row_h).floor();
    if slot_f >= 0.0 {
        let slot = slot_f as usize;
        if slot >= geom.first_slot && slot <= geom.last_slot
            && let Some(header_row) = lanes.header.get(slot)
        {
            return match header_row {
                HeaderRow::Lane(i) if lanes.rows[*i].can_replace => {
                    let band = Rect::from_min_max(
                        Pos2::new(geom.outer.left(), geom.rows_top + slot_f * geom.row_h),
                        Pos2::new(geom.outer.right(), geom.rows_top + (slot_f + 1.0) * geom.row_h),
                    )
                    .intersect(geom.outer);
                    Some(DropTarget::ReplaceRow {
                        lane_idx: *i,
                        scene_row: lanes.rows[*i].scene_row,
                        band,
                    })
                }
                HeaderRow::Lane(_) => None,
                HeaderRow::Folder { .. } | HeaderRow::Drum { .. } => {
                    allow_add_new.then(|| add_new_lane_target(geom, lanes))
                }
            };
        }
    }
    allow_add_new.then(|| add_new_lane_target(geom, lanes))
}

fn add_new_lane_target(geom: &LaneDropGeometry, lanes: &Lanes) -> DropTarget {
    let min_h = geom.row_h.min(geom.outer.height()).max(16.0);
    let top = (geom.rows_top + lanes.header.len() as f32 * geom.row_h)
        .clamp(geom.outer.top(), (geom.outer.bottom() - min_h).max(geom.outer.top()));
    let band = Rect::from_min_max(
        Pos2::new(geom.outer.left(), top),
        Pos2::new(geom.outer.right(), (top + min_h).min(geom.outer.bottom())),
    );
    DropTarget::AddNewLane { band }
}

fn paint_drop_band(ui: &egui::Ui, band: Rect, label: &str, accent: Color32) {
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        ui.scope_id().with("sample-drop"),
    ));
    let wash = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28);
    painter.rect_filled(band, 0.0, wash);
    painter.rect_stroke(band, 0.0, Stroke::new(2.0, accent), egui::StrokeKind::Inside);
    let p = crate::theme::palette();
    let badge_w = (label.len() as f32 * 6.5 + 18.0).clamp(90.0, 260.0);
    let badge = Rect::from_center_size(
        Pos2::new((band.right() - badge_w * 0.5 - 12.0).max(band.left() + badge_w * 0.5 + 8.0), band.center().y),
        egui::vec2(badge_w, 20.0),
    );
    painter.rect(badge, 4.0, p.chrome, Stroke::new(1.0, accent), egui::StrokeKind::Inside);
    painter.text(badge.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.0), p.text);
}

/// Paints hover highlight for OS audio files dragged over the timeline lanes.
pub fn paint_os_audio_hover(ui: &egui::Ui, geom: &LaneDropGeometry, lanes: &Lanes) {
    let has_audio = ui.input(|i| {
        i.raw
            .hovered_files
            .iter()
            .any(|f| f.path.as_deref().is_some_and(is_audio_file))
    });
    if !has_audio {
        return;
    }
    let Some(pos) = ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos())) else {
        return;
    };
    let p = crate::theme::palette();
    if let Some(target) = hit_test_lane_drop(geom, lanes, pos, true) {
        match target {
            DropTarget::ReplaceRow { lane_idx, band, .. } => {
                paint_drop_band(ui, band, &format!("Replace {}", lanes.rows[lane_idx].name), p.accent);
            }
            DropTarget::AddNewLane { band } => {
                paint_drop_band(ui, band, "+ Add as new lane", p.accent);
            }
        }
    }
}

/// Handles Browser `SampleDrag` hover highlight and drop release across BOTH lane headers and grid.
/// Uses `DragAndDrop::take_payload` directly so child header widgets (`lane-name`, `mute_solo`)
/// never steal hover and swallow the release.
pub fn handle_browser_sample_drop(
    ui: &egui::Ui,
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    actions: &mut Vec<Action>,
) {
    let Some(payload) = egui::DragAndDrop::payload::<SampleDrag>(ui.ctx()) else {
        return;
    };
    let Some(pos) = ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos())) else {
        return;
    };
    if !geom.outer.contains(pos) {
        return;
    }
    if ui
        .ctx()
        .layer_id_at(pos)
        .is_some_and(|layer| layer.order != egui::Order::Background)
    {
        return;
    }
    let Some(target) = hit_test_lane_drop(geom, lanes, pos, payload.library) else {
        return;
    };
    let p = crate::theme::palette();
    match target {
        DropTarget::ReplaceRow { lane_idx, scene_row, band } => {
            paint_drop_band(ui, band, &format!("Replace {}", lanes.rows[lane_idx].name), p.accent);
            if ui.input(|i| i.pointer.any_released())
                && let Some(drag) = egui::DragAndDrop::take_payload::<SampleDrag>(ui.ctx())
            {
                actions.push(Action::DropSample {
                    row: scene_row,
                    drag: (*drag).clone(),
                });
            }
        }
        DropTarget::AddNewLane { band } => {
            paint_drop_band(ui, band, "+ Add as new lane", p.accent);
            if ui.input(|i| i.pointer.any_released())
                && let Some(drag) = egui::DragAndDrop::take_payload::<SampleDrag>(ui.ctx())
            {
                actions.push(Action::DropNewLaneSample { drag: (*drag).clone() });
            }
        }
    }
}

/// Active vertical drag-to-reorder gesture on a timeline lane header.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneReorderDrag {
    pub lane_idx: usize,
    pub colour_key: String,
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
fn resolve_reorder_target(
    drag: &LaneReorderDrag,
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    pointer_y: f32,
) -> Option<ReorderTarget> {
    let mut units: Vec<SiblingUnit> = Vec::new();
    for (slot, header_row) in lanes.header.iter().enumerate() {
        let HeaderRow::Lane(i) = *header_row else { continue };
        let row = &lanes.rows[i];
        if row.group != drag.group || row.colour_key.is_empty() {
            continue;
        }
        let top = geom.rows_top + slot as f32 * geom.row_h;
        let bottom = top + geom.row_h;
        if row.layer {
            if let Some(last) = units.last_mut() {
                last.bottom_y = bottom;
            }
        } else {
            units.push(SiblingUnit {
                lane_idx: i,
                colour_key: row.colour_key.clone(),
                top_y: top,
                bottom_y: bottom,
            });
        }
    }
    let src_pos = units.iter().position(|u| u.lane_idx == drag.lane_idx)?;
    if units.len() < 2 {
        return None;
    }
    let mut ins = units.len();
    for (idx, u) in units.iter().enumerate() {
        if pointer_y < (u.top_y + u.bottom_y) * 0.5 {
            ins = idx;
            break;
        }
    }
    if ins == src_pos || ins == src_pos + 1 {
        return None;
    }
    if ins < units.len() {
        Some(ReorderTarget {
            target_key: units[ins].colour_key.clone(),
            after: false,
            line_y: units[ins].top_y,
        })
    } else {
        let last = units.last()?;
        Some(ReorderTarget {
            target_key: last.colour_key.clone(),
            after: true,
            line_y: last.bottom_y,
        })
    }
}

/// Starts, updates, paints, and commits vertical lane-header drag-to-reorder.
/// Returns `true` when an active reorder drag owns the pointer this frame.
pub fn handle_lane_reorder(
    ui: &egui::Ui,
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    drag_state: &mut Option<LaneReorderDrag>,
    enabled: bool,
    actions: &mut Vec<Action>,
) -> bool {
    if !enabled {
        *drag_state = None;
        return false;
    }
    let (pos, pressed, released, right_pressed, any_down, esc) = ui.input(|i| {
        (
            i.pointer.interact_pos().or(i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.secondary_pressed(),
            i.pointer.any_down(),
            i.key_pressed(egui::Key::Escape),
        )
    });

    if drag_state.is_some() && (esc || right_pressed) {
        *drag_state = None;
        return false;
    }

    // Begin pending reorder when primary-pressing on a movable lane header's drag zone
    // (number/tile strip left of M/S, or the lane name zone past M/S, never over M/S or right buttons).
    if drag_state.is_none()
        && pressed
        && !egui::DragAndDrop::has_any_payload(ui.ctx())
        && let Some(p) = pos
        && geom.outer.contains(p)
        && p.x < geom.time_left
        && ui
            .ctx()
            .layer_id_at(p)
            .is_none_or(|layer| layer.order == egui::Order::Background)
    {
        let slot_f = ((p.y - geom.rows_top) / geom.row_h).floor();
        if slot_f >= 0.0 {
            let slot = slot_f as usize;
            if slot >= geom.first_slot
                && slot <= geom.last_slot
                && let Some(&HeaderRow::Lane(lane_idx)) = lanes.header.get(slot)
            {
                let row = &lanes.rows[lane_idx];
                let rel_x = p.x - geom.outer.left();
                let in_left_handle = rel_x < 60.0;
                let in_name_zone = rel_x >= 116.0 && p.x < geom.time_left - 44.0;
                if !row.layer && !row.colour_key.is_empty() && (in_left_handle || in_name_zone) {
                    *drag_state = Some(LaneReorderDrag {
                        lane_idx,
                        colour_key: row.colour_key.clone(),
                        group: row.group,
                        origin_y: p.y,
                        dragging: false,
                        target: None,
                    });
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
            drag.target = resolve_reorder_target(drag, geom, lanes, p.y);
        }
    }

    let is_dragging = drag.dragging;
    if is_dragging {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let accent = crate::theme::palette().accent;
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            ui.scope_id().with("lane-reorder-line"),
        ));
        if let Some(slot) = lanes
            .header
            .iter()
            .position(|h| matches!(h, HeaderRow::Lane(i) if *i == drag.lane_idx))
        {
            let top = geom.rows_top + slot as f32 * geom.row_h;
            let src = Rect::from_min_max(
                Pos2::new(geom.outer.left(), top),
                Pos2::new(geom.time_left, top + geom.row_h),
            )
            .intersect(geom.outer);
            painter.rect_stroke(src, 0.0, Stroke::new(1.5, accent), egui::StrokeKind::Inside);
        }
        if let Some(target) = &drag.target {
            let y = target.line_y.clamp(geom.outer.top() + 1.0, geom.outer.bottom() - 1.0);
            painter.hline(geom.outer.left()..=geom.outer.right(), y, Stroke::new(2.5, accent));
            painter.circle_filled(Pos2::new(geom.outer.left() + 4.0, y), 3.5, accent);
            painter.circle_filled(Pos2::new(geom.time_left, y), 3.5, accent);
        }
    }

    if released || !any_down {
        let finished = drag_state.take().expect("checked above");
        if finished.dragging
            && let Some(target) = finished.target
        {
            actions.push(Action::ReorderLanes {
                moving_key: finished.colour_key,
                target_key: target.target_key,
                after: target.after,
            });
        }
    }
    is_dragging
}

/// Commits a lane reorder (from menu Move Up/Down or header drag-to-reorder) via
/// `Application::reorder_lanes` as one undo step.
pub fn commit_lane_reorder(
    app: &mut dawsu_application::Application,
    scene: Option<&dawsu_application::view::SceneSnapshot>,
    moving_key: &str,
    target_key: &str,
    after: bool,
) {
    let Some(scene) = scene else { return };
    let base: Vec<usize> = if scene.lane_order.is_empty() {
        (0..scene.lanes.len()).collect()
    } else {
        scene.lane_order.clone()
    };
    let saved: Vec<String> = crate::timeline::saved_order(scene, base)
        .into_iter()
        .filter_map(|r| scene.lanes.get(r).map(|l| l.colour_key.clone()))
        .collect();
    let old = app
        .document()
        .and_then(|d| d.lane_layout())
        .map(|l| l.lane_order.clone())
        .unwrap_or_default();
    if let Some(order) = crate::lane_menu::move_order(&saved, &old, moving_key, target_key, if after { 1 } else { -1 })
        && let Err(error) = app.reorder_lanes(order)
    {
        app.set_error(Some(error));
    }
}

/// Handles OS audio files (`.wav`/`.ogg`/`.mp3`/`.flac`) dropped onto the timeline lanes or empty space.
pub fn apply_os_audio_drop(
    app: &mut dawsu_application::Application,
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    files: &[PathBuf],
    drop_pos: Option<Pos2>,
) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let target = drop_pos.and_then(|p| hit_test_lane_drop(geom, lanes, p, true));
    for (idx, file) in files.iter().enumerate() {
        let res = if idx == 0
            && let Some(DropTarget::ReplaceRow { scene_row, .. }) = target
            && let Some(identity) = app.document().and_then(|d| d.composer.lanes.get(scene_row).cloned())
        {
            app.set_active_lane(scene_row);
            app.replace_lane_sample(&map, &identity, file)
        } else {
            app.add_lane_from_file(&map, file).map(|_| ())
        };
        if let Err(error) = res {
            app.set_error(Some(error));
            break;
        }
    }
}
