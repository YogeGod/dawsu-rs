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
        Self {
            timeline: Rect::NOTHING,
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
    if geom.row_h <= 0.0 {
        return None;
    }
    if !geom.outer.contains(pos) {
        return (allow_add_new && geom.timeline.contains(pos) && geom.outer.is_positive())
            .then(|| add_new_lane_target(geom, lanes));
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
    if ui
        .ctx()
        .layer_id_at(pos)
        .is_some_and(|layer| layer.order != egui::Order::Background)
    {
        return;
    }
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
    if !geom.outer.contains(pos) && !(payload.library && geom.timeline.contains(pos)) {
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
            if ui.input(|i| i.pointer.primary_released())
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
            if ui.input(|i| i.pointer.primary_released())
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
    drums: bool,
) -> Option<ReorderTarget> {
    let mut units: Vec<SiblingUnit> = Vec::new();
    for (slot, header_row) in lanes.header.iter().enumerate() {
        let HeaderRow::Lane(i) = *header_row else { continue };
        let row = &lanes.rows[i];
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

/// Returns whether `x` lies in a movable lane header's drag zone (left number/icon strip or
/// lane name zone, excluding M/S, family fold arrow, VST tag, step pads, and +/- buttons).
pub fn in_lane_reorder_zone(
    geom: &LaneDropGeometry,
    row: &crate::timeline::Row,
    x: f32,
    step_pads_mode: bool,
) -> bool {
    if row.layer || row.colour_key.is_empty() || x < geom.outer.left() || x >= geom.time_left {
        return false;
    }
    let rel_x = x - geom.outer.left();
    if rel_x < 60.0 {
        return true;
    }
    // The painter's own layout (UX review L10), so the zone follows controls that give way.
    let slots = crate::timeline::header_layout::header_slots(geom.outer.left(), geom.time_left, row, step_pads_mode);
    x >= slots.name_left && x < slots.name_right
}

/// Starts, updates, paints, and commits vertical lane-header drag-to-reorder.
/// Returns `true` when an active reorder drag owns the pointer this frame.
#[expect(clippy::too_many_arguments, reason = "plain inputs from the timeline frame")]
pub fn handle_lane_reorder(
    ui: &egui::Ui,
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    drag_state: &mut Option<LaneReorderDrag>,
    enabled: bool,
    drums: bool,
    step_pads_mode: bool,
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
    // (number/tile strip left of M/S, or the lane name zone clear of M/S, fold arrow, VST, pads, +/-).
    // Alt+click is reserved for opening the Track Color popover and never starts a reorder drag.
    if drag_state.is_none()
        && pressed
        && !alt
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
                if in_lane_reorder_zone(geom, row, p.x, step_pads_mode) {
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
            drag.target = resolve_reorder_target(drag, geom, lanes, p.y, drums);
        }
    }
    // Over another sample-set folder's lanes: no target, lanes stay in their folder (P2-04).
    let other_folder = !drums && drag.dragging && pos.is_some_and(|p| {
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
        if other_folder {
            actions.push(Action::Refused("Lanes stay in their sample-set folder."));
        }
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

/// The drum map `MoveRow` for a header drag in Drums: the moving and target rows found by their
/// primary lane's colour key, `to` counted after the moving row is taken out (PL-FINDING-1).
pub fn drum_row_move(
    drums: &[dawsu_application::drum_view::DrumRowSnapshot],
    scene: &dawsu_application::view::SceneSnapshot,
    moving_key: &str,
    target_key: &str,
    after: bool,
) -> Option<(usize, usize)> {
    let index_of = |key: &str| drums.iter().find(|d| d.row.and_then(|r| scene.lanes.get(r)).is_some_and(|l| l.colour_key == key))?.drum_row_index;
    let (from, target) = (index_of(moving_key)?, index_of(target_key)?);
    let to = target - usize::from(from < target) + usize::from(after);
    (to != from).then_some((from, to))
}

/// Handles OS audio files (`.wav`/`.ogg`/`.mp3`/`.flac`) dropped onto the timeline lanes or empty space.
/// When a pointer position is known (`Some`), drops outside the timeline lane area or onto a
/// non-replaceable lane are ignored instead of silently adding a new lane.
pub fn apply_os_audio_drop(
    app: &mut dawsu_application::Application,
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    files: &[PathBuf],
    drop_pos: Option<Pos2>,
) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let target = match drop_pos {
        Some(p) => match hit_test_lane_drop(geom, lanes, p, true) {
            Some(t) => Some(t),
            None => return,
        },
        None => None,
    };
    // The first file replaces the lane under the pointer; all files land as one undo step (P2-04).
    let replace = match target {
        Some(DropTarget::ReplaceRow { scene_row, .. }) => {
            app.set_active_lane(scene_row);
            app.document().and_then(|d| d.composer.lanes.get(scene_row).cloned())
        }
        _ => None,
    };
    if let Err(error) = app.drop_samples(&map, replace, files) {
        app.set_error(Some(error));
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
            overview: Vec::new(),
            hidden_skin: 0,
        };
        // Non-replaceable row (e.g. slider slide) returns None even with allow_add_new=true.
        assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 220.0), true), None);
        // Outside timeline rect (e.g. Browser or Inspector) returns None.
        assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(50.0, 220.0), true), None);
        // Replaceable row returns ReplaceRow.
        assert!(matches!(
            hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 260.0), true),
            Some(DropTarget::ReplaceRow { lane_idx: 1, .. })
        ));
        // Empty space below rows returns AddNewLane.
        assert!(matches!(
            hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 320.0), true),
            Some(DropTarget::AddNewLane { .. })
        ));
        // Lower timeline area below lanes (e.g. volume lane when lanes fill viewport) returns AddNewLane when allowed.
        assert!(matches!(
            hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 560.0), true),
            Some(DropTarget::AddNewLane { .. })
        ));
        assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 560.0), false), None);
    }

    #[test]
    fn reorder_zone_excludes_family_arrow_vst_tag_and_step_pads() {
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
        assert!(in_lane_reorder_zone(&geom, &row, 20.0, false));
        assert!(!in_lane_reorder_zone(&geom, &row, 70.0, false));
        // Family fold arrow (120..134) must not start a reorder drag.
        assert!(!in_lane_reorder_zone(&geom, &row, 126.0, false));
        // Name zone (134..right-2) is draggable when step pads are off (right = 250-4-22-18-30 = 176).
        assert!(in_lane_reorder_zone(&geom, &row, 150.0, false));
        // VST tag (176..206) must not start a reorder drag.
        assert!(!in_lane_reorder_zone(&geom, &row, 185.0, false));
        // With step pads on, a 250 px header has no room for them beside the VST tag, so they give
        // way (UX review M1) and the name zone stays as it was.
        assert!(in_lane_reorder_zone(&geom, &row, 150.0, true));
        assert!(!in_lane_reorder_zone(&geom, &row, 185.0, true));
        // On a header wide enough for both (right = 350-4-22-18 = 306, pads 238..306, VST 208..238),
        // the step-pad region must not start a reorder drag.
        let wide = LaneDropGeometry { time_left: 350.0, ..geom };
        assert!(!in_lane_reorder_zone(&wide, &row, 250.0, true));
        assert!(!in_lane_reorder_zone(&wide, &row, 220.0, true));
        assert!(in_lane_reorder_zone(&wide, &row, 180.0, true));
    }
}
