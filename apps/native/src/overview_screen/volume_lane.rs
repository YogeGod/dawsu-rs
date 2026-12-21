//! P3-05 S6: the `Vol` lane under an Overview row. A row's `Vol` toggle unfolds a 48 px lane
//! where the mapper draws that difficulty's volume curve by hand: click to add a point, drag to
//! move it (`Shift` keeps its time, `Escape` cancels), right-click to delete, double-click to
//! switch Ramp and Step. Values stay in 6-100 % (P3-05 § 8.1 M1).
//!
//! The lane only edits the curves state in `dawsu-application` (one `CurveEdit` per gesture, one
//! undo step); no `.osu` file changes. Every point is placed by hand: nothing is read from the
//! audio (osu! Ranking Criteria). The lane takes its own clicks, so it never seeks or opens a row.

use super::view::{Mapping, View};
use super::{Ask, HEADER_W};
use dawsu_application::Application;
use dawsu_application::mapset_overview::volume_curves::{CURVE_HISTORY_CAP, CurveLoad, VolumeCurvesState};
use dawsu_application::mapset_overview::{DiffSummary, RowStatus};
use dawsu_hitsounding::volume_envelope::{CurveKind, LEVEL_MIN_VOLUME, MAX_ENVELOPE_VOLUME, VolumeEnvelope, VolumePoint};
use dawsu_hitsounding::volume_group::CurveEdit;
use eframe::egui::{self, Pos2, Rect, Sense, pos2, vec2};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The unfolded lane's height (plan § 3.7).
pub(crate) const LANE_H: f32 = 48.0;
/// The curve's inset from the lane's top and bottom.
const INSET: f32 = 5.0;
/// A point's radius, and how near (px) a press must be to take a point.
const POINT_R: f32 = 4.0;
const HIT_PX: f32 = 7.0;
/// The small header buttons (Vol, Undo, Redo).
const BUTTON: egui::Vec2 = vec2(34.0, 16.0);
/// The Overview header's curve Undo and Redo buttons.
const HEADER_BUTTON: egui::Vec2 = vec2(76.0, 18.0);
const HINT: &str = "Click to add a point · drag to move it (Shift keeps its time, Esc cancels) · right-click to delete · double-click to switch Ramp and Step";

/// Which rows show their lane, and the drag in progress (native only).
#[derive(Debug, Default)]
pub(crate) struct LaneState {
    pub(crate) open: HashSet<PathBuf>,
    pub(crate) drag: Option<Drag>,
    /// The last click on a point `(row, point time, input time)`, for the Ramp/Step double-click.
    last_click: Option<(PathBuf, i64, f64)>,
    /// The difficulty each curve undo / redo step belongs to (the history is mapset-wide), so
    /// the one Undo and Redo pair can name it.
    undo_names: Vec<String>,
    redo_names: Vec<String>,
}

/// Two clicks on one point within this many seconds switch Ramp and Step.
const DOUBLE_CLICK_S: f64 = 0.3;

/// A point being moved: the preview stays here until release, then one `Move` is sent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Drag {
    path: PathBuf,
    from: VolumePoint,
    to_ms: i64,
    volume: u32,
    cancelled: bool,
}

/// What the lane asks of the application.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Act {
    Edit(PathBuf, CurveEdit),
    Undo,
    Redo,
}

/// Runs one lane ask: one curve edit (one undo step), or a curve undo or redo. Keeps the names
/// of the difficulties the undo and redo steps belong to.
pub(crate) fn apply(app: &mut Application, lanes: &mut LaneState, act: Act) -> bool {
    match act {
        Act::Edit(path, edit) => {
            let name = app.mapset_overview().rows.iter().find(|r| r.path == path).map(|r| r.version.clone()).unwrap_or_default();
            let done = app.volume_curve_edit(&path, edit);
            if done {
                lanes.undo_names.push(name);
                if lanes.undo_names.len() > CURVE_HISTORY_CAP {
                    lanes.undo_names.remove(0);
                }
                lanes.redo_names.clear();
            }
            done
        }
        Act::Undo => {
            let done = app.volume_curve_undo();
            if done && let Some(name) = lanes.undo_names.pop() {
                lanes.redo_names.push(name);
            }
            done
        }
        Act::Redo => {
            let done = app.volume_curve_redo();
            if done && let Some(name) = lanes.redo_names.pop() {
                lanes.undo_names.push(name);
            }
            done
        }
    }
}

/// The one Undo and Redo pair for the curve history of the whole mapset, in the Overview header
/// (right to left) while any lane is open. The hover names the difficulty the step changes.
pub(crate) fn header_buttons(ui: &mut egui::Ui, curves: &VolumeCurvesState, lanes: &mut LaneState) -> Option<Act> {
    if !curves.can_undo() {
        lanes.undo_names.clear();
    }
    if !curves.can_redo() {
        lanes.redo_names.clear();
    }
    if lanes.open.is_empty() {
        return None;
    }
    let hover = |what: &str, name: Option<&String>| match name.filter(|n| !n.is_empty()) {
        Some(name) => format!("{what} the last volume change ({name})"),
        None => format!("{what} the last volume change"),
    };
    let mut act = None;
    for (text, label, enabled, tip, ask) in [
        ("Redo volume", "Redo volume change", curves.can_redo(), hover("Redo", lanes.redo_names.last()), Act::Redo),
        ("Undo volume", "Undo volume change", curves.can_undo(), hover("Undo", lanes.undo_names.last()), Act::Undo),
    ] {
        let (rect, _) = ui.allocate_exact_size(HEADER_BUTTON, Sense::hover());
        let response = small_button(ui, rect, egui::Id::unique(("overview-vol-history", label)), text, label, None, enabled);
        if response.on_hover_text(&tip).on_disabled_hover_text(&tip).clicked() {
            act = Some(ask);
        }
    }
    act
}

/// The difficulty the next curve undo (`undo`) or redo changes.
#[cfg(test)]
pub(crate) fn next_name(lanes: &LaneState, undo: bool) -> Option<&str> {
    if undo { lanes.undo_names.last() } else { lanes.redo_names.last() }.map(String::as_str)
}

/// Rows whose curve can be edited: readable osu!standard rows (no lane for taiko, catch, mania).
pub(crate) fn supported(diff: &DiffSummary) -> bool {
    matches!(diff.mode, 0 | 2) && diff.status == RowStatus::Ready
}

/// The lane's volume axis: 0 % at the bottom, 100 % at the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Axis {
    top: f32,
    bottom: f32,
}

impl Axis {
    pub(crate) fn of(lane: Rect) -> Self {
        Axis { top: lane.top() + INSET, bottom: lane.bottom() - INSET }
    }

    pub(crate) fn y_of(&self, volume: f64) -> f32 {
        self.bottom - (volume.clamp(0.0, 100.0) as f32 / 100.0) * (self.bottom - self.top)
    }

    /// The volume at `y`, clamped to 6..=100 (the bottom reads as 6).
    pub(crate) fn volume_at(&self, y: f32) -> u32 {
        let height = (self.bottom - self.top).max(1.0);
        let raw = ((self.bottom - y) / height * 100.0).round();
        let raw = if raw.is_finite() { raw } else { 0.0 };
        (raw.max(0.0) as u32).clamp(LEVEL_MIN_VOLUME, MAX_ENVELOPE_VOLUME)
    }
}

/// The curve as a polyline: a Ramp is a straight segment to the next point, a Step holds its
/// value and jumps at the next point. Only inside the span (a Level has no value outside it).
pub(crate) fn polyline(points: &[VolumePoint], x_of: impl Fn(f64) -> f32, y_of: impl Fn(f64) -> f32) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = Vec::with_capacity(points.len() * 2);
    for (i, p) in points.iter().enumerate() {
        let at = pos2(x_of(p.time_ms as f64), y_of(f64::from(p.volume)));
        if let (Some(prev), Some(last)) = (i.checked_sub(1).map(|j| points[j]), out.last().copied())
            && prev.curve == CurveKind::Step
        {
            out.push(pos2(at.x, last.y));
        }
        out.push(at);
    }
    out
}

/// The curve with a drag's preview applied (the point moved, keeping its kind).
fn previewed(env: &VolumeEnvelope, drag: Option<&Drag>) -> VolumeEnvelope {
    let mut env = env.clone();
    if let Some(d) = drag.filter(|d| !d.cancelled) {
        env.remove_at(d.from.time_ms);
        env.upsert(VolumePoint { time_ms: d.to_ms, volume: d.volume, curve: d.from.curve });
    }
    env
}

/// The point nearest to `at` within `HIT_PX`.
fn point_near(points: &[VolumePoint], at: Pos2, m: &Mapping, axis: &Axis) -> Option<VolumePoint> {
    points
        .iter()
        .map(|p| (*p, pos2(m.x_of(p.time_ms as f64), axis.y_of(f64::from(p.volume))).distance(at)))
        .filter(|(_, d)| *d <= HIT_PX)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(p, _)| p)
}

/// A small painted button that never takes keyboard focus (focus would block the screen's keys).
/// `toggle`: `Some(on)` for an on/off button, which tells screen readers its state.
fn small_button(ui: &egui::Ui, rect: Rect, id: egui::Id, text: &str, label: &str, toggle: Option<bool>, enabled: bool) -> egui::Response {
    let p = crate::theme::palette();
    let response = ui.interact(rect, id, if enabled { Sense::CLICK } else { Sense::hover() });
    response.widget_info(|| match toggle {
        Some(on) => egui::WidgetInfo::selected(egui::Role::Button, enabled, on, label),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, label),
    });
    let on = toggle == Some(true);
    let fill = if on {
        p.accent
    } else if response.hovered() && enabled {
        p.hover
    } else {
        p.canvas
    };
    let ink = if on {
        p.accent_ink
    } else if enabled {
        p.text
    } else {
        p.disabled
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect, crate::theme::RADIUS_SMALL, fill, egui::Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(10.0), ink);
    response
}

/// The row header's `Vol` toggle (bottom right of the header). Returns its rect so the header
/// text stops before it.
pub(crate) fn toggle(ui: &egui::Ui, row: Rect, diff: &DiffSummary, lanes: &mut LaneState) -> Rect {
    let rect = Rect::from_min_size(pos2(row.left() + HEADER_W - 8.0 - BUTTON.x, row.bottom() - 6.0 - BUTTON.y), BUTTON);
    let open = lanes.open.contains(&diff.path);
    let id = egui::Id::unique(("overview-vol", &diff.path));
    let response = small_button(ui, rect, id, "Vol", &format!("Vol: {}", diff.version), Some(open), true);
    if response.on_hover_text(if open { "Hide the volume curve" } else { "Show this difficulty's volume curve" }).clicked() {
        if open {
            lanes.open.remove(&diff.path);
        } else {
            lanes.open.insert(diff.path.clone());
        }
    }
    rect
}

/// The lane under a row whose `Vol` toggle is on; nothing for a folded or unsupported row.
pub(crate) fn under_row(ui: &mut egui::Ui, app: &Application, view: &View, lanes: &mut LaneState, diff: &DiffSummary, duration: f64) -> Option<Ask> {
    if !supported(diff) || !lanes.open.contains(&diff.path) {
        return None;
    }
    show(ui, app.volume_curves(), view, lanes, diff, duration, &|ms, exact| app.snap_playhead_ms(ms, exact)).map(Ask::Curve)
}

/// Draws one lane and turns its gestures into one ask. `snap(ms, exact)` snaps a time to the
/// editor grid when snapping is on (`exact`: Ctrl held, no snap).
pub(crate) fn show(
    ui: &mut egui::Ui,
    curves: &VolumeCurvesState,
    view: &View,
    lanes: &mut LaneState,
    diff: &DiffSummary,
    duration: f64,
    snap: &dyn Fn(f64, bool) -> f64,
) -> Option<Act> {
    let p = crate::theme::palette();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), LANE_H), Sense::CLICK | Sense::DRAG);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, format!("Vol lane: {}", diff.version)));
    let area = Rect::from_min_max(pos2(rect.left() + HEADER_W, rect.top()), rect.max);
    let m = view.mapping(area.left(), area.width(), duration);
    let axis = Axis::of(area);
    let state = curves.load_state();
    let editable = state == CurveLoad::Ready && m.valid();
    let painter = ui.painter_at(rect);
    // The same fill as the editor's volume lanes.
    painter.rect_filled(rect, 0.0, p.volume);
    // The header column names the lane; Undo and Redo are in the Overview header (one pair for
    // the mapset-wide curve history).
    painter.text(pos2(rect.left() + 8.0, rect.top() + 12.0), egui::Align2::LEFT_CENTER, "Volume curve", crate::theme::semibold(11.0), p.secondary);
    let note = match state {
        CurveLoad::Loading => Some("Loading volume curves…".to_string()),
        CurveLoad::ReadOnly => Some(format!("Read-only: {}", curves.status().unwrap_or("editing is off"))),
        CurveLoad::Ready => curves.status().map(str::to_string),
    };
    let mut act = None;
    // The time area: grid at 0/50/100, the span band, the curve and its points.
    let lane_painter = painter.with_clip_rect(area.intersect(painter.clip_rect()));
    for pct in [0.0, 50.0, 100.0] {
        lane_painter.hline(area.x_range(), axis.y_of(pct), egui::Stroke::new(1.0, p.grid));
    }
    let drag = lanes.drag.as_ref().filter(|d| d.path == diff.path);
    let env = previewed(curves.curve(&diff.path).unwrap_or(&VolumeEnvelope::default()), drag);
    if m.valid() && state != CurveLoad::Loading {
        if let (Some(first), Some(last)) = (env.points.first(), env.points.last()) {
            let band = Rect::from_min_max(pos2(m.x_of(first.time_ms as f64), axis.top), pos2(m.x_of(last.time_ms as f64), axis.bottom));
            lane_painter.rect_filled(band, 0.0, p.accent.gamma_multiply(0.12));
        }
        let line = polyline(&env.points, |ms| m.x_of(ms), |v| axis.y_of(v));
        if line.len() > 1 {
            lane_painter.add(egui::Shape::line(line, egui::Stroke::new(2.0, p.accent)));
        }
        for pt in &env.points {
            let at = pos2(m.x_of(pt.time_ms as f64), axis.y_of(f64::from(pt.volume)));
            lane_painter.circle(at, POINT_R, p.accent, egui::Stroke::new(1.0, egui::Color32::WHITE));
        }
    }
    let hover = match (&note, editable) {
        (Some(note), true) => format!("{note}\n{HINT}"),
        (Some(note), false) => note.clone(),
        (None, true) => HINT.to_string(),
        (None, false) => "The volume curve can't be edited right now".to_string(),
    };
    if let Some(note) = note {
        // In the header column under the lane's name (wrapped to two lines, the rest on hover),
        // so it never covers the curve. A load or write problem reads in the error color.
        let ink = if state == CurveLoad::Loading { p.muted } else { p.error };
        let column = Rect::from_min_max(pos2(rect.left() + 8.0, rect.top() + 20.0), pos2(area.left() - 8.0, rect.bottom() - 2.0));
        let galley = painter.layout(note, egui::FontId::proportional(10.0), ink, column.width());
        painter.with_clip_rect(column.intersect(painter.clip_rect())).galley(column.min, galley, ink);
    }
    let response = response.on_hover_text(hover);
    if !editable {
        if lanes.drag.as_ref().is_some_and(|d| d.path == diff.path) {
            lanes.drag = None;
        }
        return act;
    }
    let (shift, exact, escape) = ui.input(|i| (i.modifiers.shift, i.modifiers.command || i.modifiers.ctrl, i.key_pressed(egui::Key::Escape)));
    let points = curves.curve(&diff.path).map_or(&[][..], |e| &e.points[..]);
    let in_area = |at: &Pos2| area.contains(*at);
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin()).filter(in_area)
        && let Some(from) = point_near(points, origin, &m, &axis)
    {
        lanes.drag = Some(Drag { path: diff.path.clone(), from, to_ms: from.time_ms, volume: from.volume, cancelled: false });
    }
    if let Some(d) = lanes.drag.as_mut().filter(|d| d.path == diff.path) {
        if escape {
            d.cancelled = true;
        }
        if !d.cancelled
            && response.dragged()
            && let Some(at) = response.interact_pointer_pos()
        {
            d.to_ms = if shift { d.from.time_ms } else { snap(m.ms_at(at.x), exact).round() as i64 };
            d.volume = axis.volume_at(at.y);
        }
    }
    if response.drag_stopped() {
        if let Some(d) = lanes.drag.take_if(|d| d.path == diff.path)
            && !d.cancelled
            && (d.to_ms, d.volume) != (d.from.time_ms, d.from.volume)
        {
            act = Some(Act::Edit(diff.path.clone(), CurveEdit::Move { from_ms: d.from.time_ms, to_ms: d.to_ms, volume: d.volume }));
        }
        return act;
    }
    let at = response.interact_pointer_pos().filter(in_area);
    if response.clicked()
        && let Some(at) = at
    {
        let now = ui.input(|i| i.time);
        if let Some(pt) = point_near(points, at, &m, &axis) {
            // Two clicks on the same point (egui's count would include the click that added it).
            let again = lanes.last_click.take().is_some_and(|(path, ms, t)| path == diff.path && ms == pt.time_ms && now - t <= DOUBLE_CLICK_S);
            if again {
                act = Some(Act::Edit(diff.path.clone(), CurveEdit::Toggle { time_ms: pt.time_ms }));
            } else {
                lanes.last_click = Some((diff.path.clone(), pt.time_ms, now));
            }
        } else {
            lanes.last_click = None;
            let time_ms = snap(m.ms_at(at.x), exact).round() as i64;
            act = Some(Act::Edit(diff.path.clone(), CurveEdit::Add { time_ms, volume: axis.volume_at(at.y), curve: CurveKind::default() }));
        }
    } else if response.secondary_clicked()
        && let Some(pt) = at.and_then(|at| point_near(points, at, &m, &axis))
    {
        act = Some(Act::Edit(diff.path.clone(), CurveEdit::Remove { time_ms: pt.time_ms }));
    }
    act
}

/// The open lanes keep only rows that still exist.
pub(crate) fn retain(lanes: &mut LaneState, exists: impl Fn(&Path) -> bool) {
    lanes.open.retain(|p| exists(p));
    if lanes.drag.as_ref().is_some_and(|d| !exists(&d.path)) {
        lanes.drag = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(time_ms: i64, volume: u32, curve: CurveKind) -> VolumePoint {
        VolumePoint { time_ms, volume, curve }
    }

    #[test]
    fn lane_maps_time_and_volume_both_ways() {
        let m = View::default().mapping(100.0, 1000.0, 10_000.0);
        assert!((m.x_of(5_000.0) - 600.0).abs() < 1e-3);
        assert!((m.ms_at(600.0) - 5_000.0).abs() < 1e-6);
        let axis = Axis::of(Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, LANE_H)));
        for v in [6u32, 25, 50, 73, 100] {
            assert_eq!(axis.volume_at(axis.y_of(f64::from(v))), v, "{v} % round-trips");
        }
        assert!(axis.y_of(100.0) < axis.y_of(50.0) && axis.y_of(50.0) < axis.y_of(0.0), "louder is higher");
        assert_eq!(axis.volume_at(axis.y_of(0.0)), LEVEL_MIN_VOLUME, "the bottom reads as 6");
        assert_eq!(axis.volume_at(LANE_H + 50.0), LEVEL_MIN_VOLUME, "below the lane clamps to 6");
        assert_eq!(axis.volume_at(-50.0), 100, "above the lane clamps to 100");
        assert_eq!(axis.volume_at(f32::NAN), LEVEL_MIN_VOLUME);
    }

    #[test]
    fn step_draws_hold_then_jump() {
        let x = |ms: f64| ms as f32;
        let y = |v: f64| 100.0 - v as f32;
        let step = polyline(&[point(0, 80, CurveKind::Step), point(100, 40, CurveKind::Linear)], x, y);
        assert_eq!(step, vec![pos2(0.0, 20.0), pos2(100.0, 20.0), pos2(100.0, 60.0)], "hold at 80 then a vertical jump to 40");
        let ramp = polyline(&[point(0, 80, CurveKind::Linear), point(100, 40, CurveKind::Step), point(200, 60, CurveKind::Linear)], x, y);
        assert_eq!(ramp, vec![pos2(0.0, 20.0), pos2(100.0, 60.0), pos2(200.0, 60.0), pos2(200.0, 40.0)], "a ramp is one straight segment");
        assert!(polyline(&[], x, y).is_empty());
    }
}
