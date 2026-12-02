//! Shared Cubase Pro 16-style Controller Display smart controls for both the Hitsounds Volume lane
//! (`5..=100%`) and the Keysounds Velocity lane (`1..=127`).

use crate::volume_handles_paint as paint;
use dawsu_editor::volume_transform::{
    HandleSlot, TransformMode, ValueBounds, normalized_u, selection_mean, transform_value,
};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke};

const MIN_LANE_H: f32 = 48.0;
const NARROW_THRESHOLD: f32 = 116.0;
const RAIL_W: f32 = 116.0;
const RAIL_H: f32 = 22.0;
const PILL_SIZE: f32 = 18.0;
const HIT_SIZE: f32 = 22.0;
const OPTION_X_OFFSETS: [f32; 5] = [14.0, 36.0, 58.0, 80.0, 102.0];

/// One bar displayed in the Volume or Velocity lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub id: usize,
    pub ms: f64,
    pub value: i32,
    pub selected: bool,
}

/// Hitsounds backend lifecycle action routed through `timeline::Action` to `Application`.
#[derive(Clone, Debug, PartialEq)]
pub enum TransformAction {
    Begin { mode: TransformMode, lanes: Vec<usize> },
    Update { mode: TransformMode, delta_v: f64 },
    Finish,
    Cancel,
}

/// High-level events returned by [`show_overlay`].
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    BeginTransform { mode: TransformMode },
    UpdateTransform { mode: TransformMode, delta_v: f64 },
    FinishTransform { mode: TransformMode, delta_v: f64, updates: Vec<(usize, i32)> },
    CancelTransform,
    MarqueeSelect { x_lo: f32, x_hi: f32, additive: bool, scope_rows: Vec<usize> },
    ClearSelection,
}

/// Per-frame lane configuration passed to [`show_overlay`].
pub struct Config<'a> {
    pub id_salt: &'static str,
    pub lane: Rect,
    pub bounds: ValueBounds,
    pub suffix: &'static str,
    pub bar_reach_px: f32,
    pub ramp_active: bool,
    pub backend_stroke_open: Option<bool>,
    pub mean_override: Option<f64>,
    pub scope_rows: &'a [usize],
    pub allow_marquee: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ActiveDrag {
    pub slot: HandleSlot,
    pub is_border: bool,
    pub start_y: f32,
    pub last_y: f32,
    pub last_mode: TransformMode,
    pub last_delta_v: f64,
    pub t_min: f64,
    pub t_max: f64,
    pub mean: f64,
    pub originals: Vec<(usize, f64, i32)>,
    pub just_started: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Marquee {
    start_pos: Pos2,
    current_pos: Pos2,
    additive: bool,
    scope_rows: Vec<usize>,
}

/// Computed layout for the selection box, 5 handle pills, optional Option X rail, and top border.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayGeometry {
    pub box_rect: Rect,
    pub narrow: bool,
    pub rail_rect: Option<Rect>,
    pub leader_x: f32,
    pub pill_centers: [Pos2; 5],
    pub border_strips: [Option<Rect>; 2],
}

impl OverlayGeometry {
    /// Computes selection box and handle geometry from the selected bars.
    /// Returns `None` when fewer than 2 bars are selected, `lane.height() < 48 px`, or the box
    /// does not intersect `lane` horizontally.
    pub fn compute(lane: Rect, bars: &[Bar], x_of: impl Fn(f64) -> f32) -> Option<Self> {
        if lane.height() < MIN_LANE_H {
            return None;
        }
        let mut count = 0usize;
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        for bar in bars.iter().filter(|b| b.selected) {
            let x = x_of(bar.ms);
            if x.is_finite() {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                count += 1;
            }
        }
        if count < 2 || !min_x.is_finite() || !max_x.is_finite() {
            return None;
        }
        let (raw_x0, raw_x1) = (min_x - 10.0, max_x + 10.0);
        if raw_x1 < lane.left() || raw_x0 > lane.right() {
            return None;
        }
        let x0 = raw_x0.clamp(lane.left(), lane.right());
        let x1 = raw_x1.clamp(lane.left(), lane.right());
        let mid = 0.5 * (x0 + x1);
        if (x1 - x0) < NARROW_THRESHOLD {
            let box_rect = Rect::from_min_max(
                Pos2::new(x0, lane.top() + 28.0),
                Pos2::new(x1.max((x0 + 4.0).min(lane.right())), lane.bottom() - 2.0),
            );
            let max_rx0 = (lane.right() - RAIL_W - 4.0).max(lane.left() + 4.0);
            let rx0 = (mid - RAIL_W * 0.5).clamp(lane.left() + 4.0, max_rx0);
            let rail_rect = Rect::from_min_size(Pos2::new(rx0, lane.top() + 4.0), egui::vec2(RAIL_W, RAIL_H));
            let pill_y = rail_rect.center().y;
            let pill_centers = OPTION_X_OFFSETS.map(|dx| Pos2::new(rx0 + dx, pill_y));
            Some(Self {
                box_rect,
                narrow: true,
                rail_rect: Some(rail_rect),
                leader_x: mid.clamp(rx0 + 4.0, rx0 + RAIL_W - 4.0),
                pill_centers,
                border_strips: [None, None],
            })
        } else {
            let box_rect = Rect::from_min_max(Pos2::new(x0, lane.top() + 4.0), Pos2::new(x1, lane.bottom() - 2.0));
            let (top, bot) = (box_rect.top(), box_rect.bottom());
            let pill_centers = [
                Pos2::new(x0 + 13.0, top + 13.0),
                Pos2::new(mid - 12.0, top + 13.0),
                Pos2::new(mid + 12.0, top + 13.0),
                Pos2::new(x1 - 13.0, top + 13.0),
                Pos2::new(x1 - 13.0, bot - 13.0),
            ];
            let left_strip = (x0 + 29.0 <= mid - 24.0)
                .then(|| Rect::from_min_max(Pos2::new(x0 + 25.0, top), Pos2::new(mid - 24.0, top + 10.0)));
            let right_strip = (mid + 28.0 <= x1 - 25.0)
                .then(|| Rect::from_min_max(Pos2::new(mid + 24.0, top), Pos2::new(x1 - 25.0, top + 10.0)));
            Some(Self {
                box_rect,
                narrow: false,
                rail_rect: None,
                leader_x: mid,
                pill_centers,
                border_strips: [left_strip, right_strip],
            })
        }
    }

    pub fn pill_hit_rect(&self, index: usize) -> Rect {
        Rect::from_center_size(self.pill_centers[index], egui::vec2(HIT_SIZE, HIT_SIZE))
    }

    pub fn pill_visual_rect(&self, index: usize) -> Rect {
        Rect::from_center_size(self.pill_centers[index], egui::vec2(PILL_SIZE, PILL_SIZE))
    }

    pub fn hit_test(&self, pos: Pos2) -> Option<(HandleSlot, bool)> {
        for (idx, slot) in HandleSlot::ALL.into_iter().enumerate() {
            if self.pill_hit_rect(idx).contains(pos) {
                return Some((slot, false));
            }
        }
        for strip in self.border_strips.into_iter().flatten() {
            if strip.contains(pos) {
                return Some((HandleSlot::TopCenterRight, true));
            }
        }
        None
    }
}

/// Persistent per-lane smart-handle & marquee interaction state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    active_drag: Option<ActiveDrag>,
    marquee: Option<Marquee>,
    last_geometry: Option<OverlayGeometry>,
}

impl State {
    pub fn is_dragging(&self) -> bool {
        self.active_drag.is_some()
    }

    pub fn is_active(&self) -> bool {
        self.active_drag.is_some() || self.marquee.is_some()
    }

    pub fn contains_handle(&self, pos: Pos2) -> bool {
        self.last_geometry.is_some_and(|g| g.hit_test(pos).is_some())
    }

    pub fn cancel(&mut self) -> bool {
        let was_active = self.is_active();
        self.active_drag = None;
        self.marquee = None;
        was_active
    }

    pub fn validate_ids(&mut self, max_exclusive_id: usize) {
        if let Some(drag) = &self.active_drag
            && drag.originals.iter().any(|&(id, _, _)| id >= max_exclusive_id)
        {
            self.active_drag = None;
        }
    }

    pub fn preview_value(&self, id: usize, bounds: ValueBounds) -> Option<i32> {
        let drag = self.active_drag.as_ref()?;
        let &(_, ms, orig) = drag.originals.iter().find(|&&(bar_id, _, _)| bar_id == id)?;
        let u = normalized_u(ms, drag.t_min, drag.t_max);
        Some(transform_value(orig, u, drag.mean, drag.last_mode, drag.last_delta_v, bounds))
    }

    /// Pre-check run BEFORE existing Volume/Velocity pointer handlers (C4).
    #[expect(clippy::too_many_arguments, reason = "stateless pre-paint hit test")]
    pub fn owns_pointer(
        &self,
        lane: Rect,
        bars: &[Bar],
        x_of: impl Fn(f64) -> f32,
        pos: Pos2,
        mods: egui::Modifiers,
        ramp: bool,
        pressed_left: bool,
        bar_reach_px: f32,
    ) -> bool {
        if self.is_active() {
            return true;
        }
        if ramp || lane.height() < MIN_LANE_H || !lane.contains(pos) {
            return false;
        }
        let ctrl = mods.ctrl || mods.command;
        if !ctrl && OverlayGeometry::compute(lane, bars, &x_of).is_some_and(|g| g.hit_test(pos).is_some()) {
            return true;
        }
        pressed_left
            && !mods.alt
            && !bars.iter().any(|b| (x_of(b.ms) - pos.x).abs() <= bar_reach_px)
    }
}

/// Converts unclamped screen-space vertical pointer displacement into domain value units (C1).
pub fn delta_v_from_drag(start_y: f32, current_y: f32, lane_height: f32, bounds: ValueBounds) -> f64 {
    let usable = f64::from((lane_height - 3.0).max(20.0));
    f64::from(start_y - current_y) / usable * bounds.range()
}

/// Pass 1 (M5): paints translucent pre-drag ghost bars behind the live Volume/Velocity bars.
pub fn paint_ghosts(
    painter: &egui::Painter,
    state: &State,
    lane: Rect,
    centered_bars: bool,
    x_of: impl Fn(f64) -> f32,
    y_of: impl Fn(f32) -> f32,
) {
    let Some(drag) = &state.active_drag else { return };
    for &(_, ms, orig_val) in &drag.originals {
        let x = x_of(ms);
        if x < lane.left() - 8.0 || x > lane.right() + 8.0 {
            continue;
        }
        let top = y_of(orig_val as f32).clamp(lane.top(), lane.bottom());
        let rect = if centered_bars {
            Rect::from_min_max(Pos2::new(x - 2.5, top), Pos2::new(x + 2.5, lane.bottom()))
        } else {
            Rect::from_min_max(Pos2::new(x.round(), top), Pos2::new(x.round() + 5.0, lane.bottom()))
        };
        painter.rect_filled(rect, 0.0, paint::GHOST_FILL);
    }
}

/// Pass 2 (M5): updates handle/marquee gestures and paints the selection box, 5 handle pills,
/// Option X narrow rail, Option A pivot/mean line & HUD pill, and active marquee rectangle.
pub fn show_overlay(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    state: &mut State,
    bars: &[Bar],
    cfg: &Config<'_>,
    x_of: impl Fn(f64) -> f32,
    y_of: impl Fn(f32) -> f32,
) -> Vec<Event> {
    let mut events = Vec::new();
    let lane = cfg.lane;

    if let Some(drag) = state.active_drag.as_mut() {
        if !drag.just_started && cfg.backend_stroke_open == Some(false) {
            state.active_drag = None;
        } else {
            drag.just_started = false;
        }
    }

    let (pos, hover, pressed_left, released_left, pressed_right, any_down, mods) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.hover_pos(),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.secondary_pressed(),
            i.pointer.any_down(),
            i.modifiers,
        )
    });
    let (alt, ctrl) = (mods.alt, mods.ctrl || mods.command);
    let pointer_occluded = |pt: Pos2| {
        egui::Popup::is_any_open(ui.ctx())
            || egui::DragAndDrop::has_any_payload(ui.ctx())
            || ui.ctx().layer_id_at(pt).is_some_and(|l| l.order != egui::Order::Background)
    };

    // 1. Update active handle drag (unclamped outside `lane` — C1/C4).
    if state.active_drag.is_some() {
        if pressed_right {
            state.active_drag = None;
            events.push(Event::CancelTransform);
        } else {
            let drag = state.active_drag.as_mut().expect("checked above");
            if let Some(p) = pos {
                drag.last_y = p.y;
            }
            let mode = drag.slot.mode(alt);
            let delta_v = delta_v_from_drag(drag.start_y, drag.last_y, lane.height(), cfg.bounds);
            let changed = mode != drag.last_mode || (delta_v - drag.last_delta_v).abs() > 1e-4;
            if changed {
                drag.last_mode = mode;
                drag.last_delta_v = delta_v;
                events.push(Event::UpdateTransform { mode, delta_v });
            }
            if released_left || !any_down {
                let finished = state.active_drag.take().expect("checked above");
                let updates = compute_updates(&finished, cfg.bounds);
                events.push(Event::FinishTransform {
                    mode: finished.last_mode,
                    delta_v: finished.last_delta_v,
                    updates,
                });
            }
        }
    }

    // 2. Update active marquee drag.
    if state.marquee.is_some() {
        if pressed_right {
            state.marquee = None;
        } else {
            if let Some(p) = pos && let Some(m) = state.marquee.as_mut() {
                m.current_pos = p;
            }
            if released_left || !any_down {
                let m = state.marquee.take().expect("checked above");
                if (m.current_pos.x - m.start_pos.x).abs() >= 3.0
                    || (m.current_pos.y - m.start_pos.y).abs() >= 3.0
                {
                    events.push(Event::MarqueeSelect {
                        x_lo: m.start_pos.x.min(m.current_pos.x),
                        x_hi: m.start_pos.x.max(m.current_pos.x),
                        additive: m.additive,
                        scope_rows: m.scope_rows,
                    });
                } else if !m.additive {
                    events.push(Event::ClearSelection);
                }
            }
        }
    }

    // 3. Selection box, pivot guide, Option X rail, upper-border strips, and 5 fixed-slot pills.
    let geom = OverlayGeometry::compute(lane, bars, &x_of);
    state.last_geometry = geom;
    let mut started_drag = false;

    if let Some(g) = geom {
        painter.rect_filled(g.box_rect, 0.0, paint::BOX_FILL);
        painter.rect_stroke(g.box_rect, 0.0, Stroke::new(1.2, paint::BOX_BORDER), egui::StrokeKind::Inside);

        if let Some(drag) = &state.active_drag {
            paint::paint_pivot_guide(painter, drag, &g, cfg, &x_of, &y_of);
        }
        if let Some(rail) = g.rail_rect {
            painter.line_segment(
                [Pos2::new(g.leader_x, rail.bottom()), Pos2::new(g.leader_x, g.box_rect.top())],
                Stroke::new(1.0, paint::CYAN),
            );
            painter.rect_filled(rail, CornerRadius::same(4), paint::RAIL_FILL);
            painter.rect_stroke(rail, CornerRadius::same(4), Stroke::new(1.0, paint::CYAN), egui::StrokeKind::Inside);
        }

        let mut any_hovered = false;
        let suppressed = (cfg.ramp_active || ctrl) && !state.is_dragging();
        if !cfg.ramp_active && !ctrl {
            for (s_idx, strip) in g.border_strips.into_iter().enumerate() {
                let Some(rect) = strip else { continue };
                let resp = ui.interact(rect, ui.scope_id().with((cfg.id_salt, "vol-border", s_idx)), Sense::click_and_drag());
                any_hovered |= resp.hovered() || hover.is_some_and(|p| rect.contains(p) && !pointer_occluded(p));
                if !started_drag && !state.is_active() && cfg.allow_marquee && pressed_left
                    && let Some(p) = pos.filter(|p| rect.contains(*p) && !pointer_occluded(*p))
                {
                    started_drag = begin_drag(state, bars, HandleSlot::TopCenterRight, true, p.y, alt, cfg.bounds, released_left, &mut events);
                }
            }
        }

        let sense = if suppressed { Sense::hover() } else { Sense::click_and_drag() };
        for (idx, slot) in HandleSlot::ALL.into_iter().enumerate() {
            let mode = slot.mode(alt);
            let hit_rect = g.pill_hit_rect(idx);
            let vis_rect = g.pill_visual_rect(idx);
            let resp = ui.interact(hit_rect, ui.scope_id().with((cfg.id_salt, "vol-handle", slot)), sense);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, mode.label()));
            let active_slot = state.active_drag.as_ref().is_some_and(|d| d.slot == slot && !d.is_border);
            let hovered_pill = !suppressed
                && (resp.hovered() || hover.is_some_and(|p| hit_rect.contains(p) && !pointer_occluded(p)));
            any_hovered |= hovered_pill;
            if !state.is_dragging() && !suppressed {
                resp.on_hover_text(mode.tooltip());
            }
            if !started_drag && !state.is_active() && cfg.allow_marquee && !suppressed && pressed_left
                && let Some(p) = pos.filter(|p| hit_rect.contains(*p) && !pointer_occluded(*p))
            {
                started_drag = begin_drag(state, bars, slot, false, p.y, alt, cfg.bounds, released_left, &mut events);
            }
            let lit = active_slot || hovered_pill;
            let alt_lit = alt && slot.has_alt_mode();
            let fill = if lit { paint::PILL_ACTIVE_FILL } else { paint::PILL_FILL };
            let border = if lit { Stroke::new(1.2, paint::CYAN) } else if alt_lit { Stroke::new(1.0, paint::YELLOW) } else { Stroke::new(1.0, paint::PILL_BORDER) };
            let col = if active_slot { Color32::WHITE } else if hovered_pill { paint::CYAN } else if alt_lit { paint::YELLOW } else { paint::ICON_IDLE };
            painter.rect_filled(vis_rect, CornerRadius::same(4), fill);
            painter.rect_stroke(vis_rect, CornerRadius::same(4), border, egui::StrokeKind::Inside);
            paint::paint_mode_glyph(painter, vis_rect, mode, col);
        }

        if !g.narrow && g.box_rect.width() >= 180.0 && state.active_drag.is_none() {
            paint::paint_alt_chip(painter, g.box_rect, alt);
        }
        if let Some(drag) = &state.active_drag {
            paint::paint_hud_pill(ui, painter, drag, &g, lane, cfg.bounds, cfg.suffix);
        }
        if any_hovered || state.is_dragging() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
    }

    // 4. Empty-background Volume/Velocity marquee selection.
    if !started_drag && !state.is_active() && cfg.allow_marquee && !cfg.ramp_active && !alt && pressed_left
        && let Some(p) = pos.filter(|p| lane.contains(*p) && !pointer_occluded(*p))
        && (ctrl || !geom.is_some_and(|g| g.hit_test(p).is_some()))
        && !bars.iter().any(|b| (x_of(b.ms) - p.x).abs() <= cfg.bar_reach_px)
    {
        if released_left {
            if !ctrl {
                events.push(Event::ClearSelection);
            }
        } else {
            state.marquee = Some(Marquee {
                start_pos: p,
                current_pos: p,
                additive: ctrl,
                scope_rows: cfg.scope_rows.to_vec(),
            });
        }
    }

    // 5. Paint active marquee rectangle.
    if let Some(m) = &state.marquee
        && ((m.current_pos.x - m.start_pos.x).abs() >= 3.0 || (m.current_pos.y - m.start_pos.y).abs() >= 3.0)
    {
        let mrect = Rect::from_two_pos(m.start_pos, m.current_pos).intersect(lane);
        painter.rect_filled(mrect, 0.0, paint::BOX_FILL);
        crate::chrome::dashed_rect(painter, mrect, Stroke::new(1.2, paint::CYAN), 5.0, 4.0);
    }

    events
}

#[expect(clippy::too_many_arguments, reason = "explicit drag snapshot parameters")]
fn begin_drag(
    state: &mut State,
    bars: &[Bar],
    slot: HandleSlot,
    is_border: bool,
    start_y: f32,
    alt: bool,
    bounds: ValueBounds,
    released_same_frame: bool,
    events: &mut Vec<Event>,
) -> bool {
    let mut originals: Vec<(usize, f64, i32)> = bars
        .iter()
        .filter(|b| b.selected)
        .map(|b| (b.id, b.ms, b.value))
        .collect();
    if originals.len() < 2 {
        return false;
    }
    originals.sort_by(|a, b| a.1.total_cmp(&b.1));
    if released_same_frame {
        return true;
    }
    let t_min = originals.iter().map(|&(_, t, _)| t).fold(f64::INFINITY, f64::min);
    let t_max = originals.iter().map(|&(_, t, _)| t).fold(f64::NEG_INFINITY, f64::max);
    let mean = selection_mean(originals.iter().map(|&(_, _, v)| v), bounds);
    let mode = slot.mode(alt);
    state.active_drag = Some(ActiveDrag {
        slot,
        is_border,
        start_y,
        last_y: start_y,
        last_mode: mode,
        last_delta_v: 0.0,
        t_min,
        t_max,
        mean,
        originals,
        just_started: true,
    });
    events.push(Event::BeginTransform { mode });
    true
}

fn compute_updates(drag: &ActiveDrag, bounds: ValueBounds) -> Vec<(usize, i32)> {
    let mut updates = Vec::with_capacity(drag.originals.len());
    let mut any_diff = false;
    for &(id, ms, orig) in &drag.originals {
        let u = normalized_u(ms, drag.t_min, drag.t_max);
        let next = transform_value(orig, u, drag.mean, drag.last_mode, drag.last_delta_v, bounds);
        any_diff |= next != orig;
        updates.push((id, next));
    }
    if any_diff { updates } else { Vec::new() }
}

/// Converts cached Hitsounds timeline bars into the shared [`Bar`] slice.
pub fn from_timeline_bars(shown: &[crate::timeline::VolumeBar]) -> Vec<Bar> {
    shown
        .iter()
        .enumerate()
        .map(|(id, b)| Bar { id, ms: b.ms, value: b.volume, selected: b.selected })
        .collect()
}

/// Translates shared smart-handle events into Hitsounds [`crate::timeline::Action`] entries.
pub fn push_timeline_actions(
    events: Vec<Event>,
    volume_scope: &[usize],
    ms_of: impl Fn(f32) -> f64,
    actions: &mut Vec<crate::timeline::Action>,
) {
    use crate::timeline::Action;
    for ev in events {
        match ev {
            Event::BeginTransform { mode } => actions.push(Action::VolumeTransform(
                TransformAction::Begin { mode, lanes: volume_scope.to_vec() },
            )),
            Event::UpdateTransform { mode, delta_v } => actions.push(Action::VolumeTransform(
                TransformAction::Update { mode, delta_v },
            )),
            Event::FinishTransform { .. } => actions.push(Action::VolumeTransform(TransformAction::Finish)),
            Event::CancelTransform => actions.push(Action::VolumeTransform(TransformAction::Cancel)),
            Event::MarqueeSelect { x_lo, x_hi, additive, scope_rows } => actions.push(
                Action::VolumeMarquee {
                    from_ms: ms_of(x_lo),
                    to_ms: ms_of(x_hi),
                    rows: scope_rows,
                    additive,
                },
            ),
            Event::ClearSelection => actions.push(Action::Command("deselect")),
        }
    }
}

/// Applies shared smart-handle events to Keysounds `Roll` state (keeps `roll.rs` under LOC cap).
#[expect(clippy::too_many_arguments, reason = "velocity lane geometry and roll state")]
pub fn show_keysounds_velocity_overlay(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    lane: Rect,
    notes: &[crate::keysounds::Note],
    bars: &[Bar],
    bar_reach_px: f32,
    suppressed: bool,
    roll: &mut crate::roll::Roll,
    x_of: impl Fn(f64) -> f32,
    y_of: impl Fn(f32) -> f32,
    asks: &mut Vec<crate::roll::Ask>,
) {
    let cfg = Config {
        id_salt: "keysounds-vel",
        lane,
        bounds: ValueBounds::KEYSOUNDS,
        suffix: "",
        bar_reach_px,
        ramp_active: suppressed,
        backend_stroke_open: None,
        mean_override: None,
        scope_rows: &[],
        allow_marquee: roll.drag.is_none()
            && roll.ramp.is_none()
            && roll.velocity.is_none()
            && roll.vel_paint.is_none()
            && !suppressed,
    };
    let events = show_overlay(ui, painter, &mut roll.vel_handles, bars, &cfg, &x_of, y_of);
    let track_id = roll.track_id();
    for ev in events {
        match ev {
            Event::FinishTransform { updates, .. } if !updates.is_empty() => {
                if let Some(track) = track_id {
                    let pairs: Vec<[usize; 2]> = updates
                        .into_iter()
                        .map(|(idx, vel)| [idx, vel.clamp(1, 127) as usize])
                        .collect();
                    asks.push(crate::roll::Ask::Send(serde_json::json!({
                        "kind": "set_velocities",
                        "trackId": track,
                        "updates": pairs,
                    })));
                }
            }
            Event::MarqueeSelect { x_lo, x_hi, additive, .. } => {
                if !additive {
                    roll.selected_notes.clear();
                }
                for note in notes {
                    let x = x_of(note.start_ms);
                    if x >= x_lo - 2.0 && x <= x_hi + 2.0 {
                        roll.selected_notes.insert(note.index);
                    }
                }
                roll.selected = roll.selected_notes.iter().next().copied();
            }
            Event::ClearSelection => roll.clear_selection(),
            _ => {}
        }
    }
}

/// Builds smart-handle bars from Keysounds active track notes.
pub fn from_keysound_notes(notes: &[crate::keysounds::Note], roll: &crate::roll::Roll) -> Vec<Bar> {
    notes
        .iter()
        .map(|n| Bar { id: n.index, ms: n.start_ms, value: i32::from(n.velocity), selected: roll.is_selected(n.index) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_and_narrow_geometry_have_non_overlapping_pills_inside_lane() {
        let lane = Rect::from_min_max(Pos2::new(200.0, 500.0), Pos2::new(1000.0, 660.0));
        let wide_bars = [
            Bar { id: 0, ms: 1000.0, value: 60, selected: true },
            Bar { id: 1, ms: 2000.0, value: 80, selected: true },
        ];
        let g = OverlayGeometry::compute(lane, &wide_bars, |ms| 200.0 + (ms / 5.0) as f32).unwrap();
        assert!(!g.narrow);
        assert!(g.rail_rect.is_none());
        for i in 0..5 {
            for j in (i + 1)..5 {
                assert!(!g.pill_hit_rect(i).intersects(g.pill_hit_rect(j)), "wide pills {i} and {j} overlap");
            }
        }

        let narrow_bars = [
            Bar { id: 0, ms: 10.0, value: 60, selected: true },
            Bar { id: 1, ms: 50.0, value: 80, selected: true },
        ];
        let ng = OverlayGeometry::compute(lane, &narrow_bars, |ms| 200.0 + (ms / 5.0) as f32).unwrap();
        assert!(ng.narrow);
        let rail = ng.rail_rect.unwrap();
        assert!(rail.left() >= lane.left() + 3.9);
        assert!(rail.right() <= lane.right() - 3.9);
        assert_eq!(ng.box_rect.top(), lane.top() + 28.0);
        for i in 0..5 {
            assert!(rail.contains(ng.pill_centers[i]));
            for j in (i + 1)..5 {
                assert!(!ng.pill_visual_rect(i).intersects(ng.pill_visual_rect(j)), "narrow pills {i} and {j} overlap");
            }
        }
    }

    #[test]
    fn short_lane_and_single_selection_hide_handles() {
        let short_lane = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(800.0, 40.0));
        let bars = [
            Bar { id: 0, ms: 100.0, value: 60, selected: true },
            Bar { id: 1, ms: 500.0, value: 80, selected: true },
        ];
        assert!(OverlayGeometry::compute(short_lane, &bars, |ms| ms as f32).is_none());

        let normal_lane = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(800.0, 160.0));
        let single = [Bar { id: 0, ms: 100.0, value: 60, selected: true }];
        assert!(OverlayGeometry::compute(normal_lane, &single, |ms| ms as f32).is_none());
    }

    #[test]
    fn unclamped_delta_v_works_past_lane_edges() {
        let d_up = delta_v_from_drag(520.0, 441.5, 160.0, ValueBounds::HITSOUNDS);
        assert!((d_up - 47.5).abs() < 0.05, "dragging up half lane = +47.5%, got {d_up}");
        let d_above = delta_v_from_drag(520.0, 363.0, 160.0, ValueBounds::HITSOUNDS);
        assert!(d_above > 90.0, "dragging above lane top stays unclamped: {d_above}");
    }

    #[test]
    fn push_timeline_actions_preserves_negative_marquee_times() {
        let mut actions = Vec::new();
        push_timeline_actions(
            vec![Event::MarqueeSelect {
                x_lo: 10.0,
                x_hi: 50.0,
                additive: false,
                scope_rows: vec![0],
            }],
            &[0],
            |x| -500.0 + f64::from(x) * 5.0,
            &mut actions,
        );
        assert_eq!(
            actions,
            vec![crate::timeline::Action::VolumeMarquee {
                from_ms: -450.0,
                to_ms: -250.0,
                rows: vec![0],
                additive: false,
            }]
        );
    }
}
