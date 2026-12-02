//! Cubase Pro 16 Drum Editor paint/insert stroke state machine.
//!
//! Extracted from `tools.rs` to keep `tools.rs` under its LOC ratchet while adding on-the-fly
//! insert modifiers during a Draw or Select double-click-and-drag paint stroke:
//! - Drag horizontally -> repeat-insert hits along snapped steps on the active lane.
//! - Drag up/down (past 18 px deadzone) -> adjust newly inserted hit(s)' volume/velocity (`5..=100%`).
//! - Hold `Alt/Opt` + drag up/down -> move newly inserted hit(s) across lanes/rows ("pitch").
//! - Hold `Shift` + drag left/right -> shift newly inserted hit(s)' time position respecting current
//!   Snap (no `Ctrl/Cmd` snap toggle).

use crate::tools::{PointerInput, ToolTarget};
use dawsu_foundation::SongTime;
use std::hash::Hash;

/// Active state of an open Draw / double-click-insert paint stroke.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PaintState<I> {
    pub row: i32,
    pub last_time: SongTime,
    pub start_y: f64,
    pub base_volume: i32,
    pub current_volume: i32,
    pub volume_adjusted: bool,
    pub created: Vec<I>,
    /// True when the stroke was entered via `Alt+drag` quick-draw from another tool;
    /// `Alt` lane-move engages only after `Alt` is pressed fresh mid-stroke (mirrors `Move::started_with_shift`).
    pub started_with_alt: bool,
    /// Active on-the-fly `Alt` lane shift: `(anchor_row, applied_row_delta)`.
    pub lane_shift: Option<(i32, i32)>,
    /// Active on-the-fly `Shift` time shift: `(anchor_item_time, applied_ms)`.
    pub time_shift: Option<(SongTime, f64)>,
}

/// Begins a paint transaction, clears selection, and inserts the initial hit at `at` on `e.row`.
pub(crate) fn begin<I: Clone + Eq + Hash, T: ToolTarget<Item = I>>(
    target: &mut T,
    e: PointerInput,
    at: SongTime,
    started_with_alt: bool,
) -> PaintState<I> {
    target.selection().clear();
    target.begin("Draw");
    let base_volume = target.insert_value().clamp(5, 100);
    let mut created = Vec::new();
    if let Some(item) = target.insert(at, e.row) {
        created.push(item);
    }
    PaintState {
        row: e.row,
        last_time: at,
        start_y: e.y,
        base_volume,
        current_volume: base_volume,
        volume_adjusted: false,
        created,
        started_with_alt,
        lane_shift: None,
        time_shift: None,
    }
}

/// Advances an open paint stroke on pointer movement.
pub(crate) fn moved<I: Clone + Eq + Hash, T: ToolTarget<Item = I>>(
    state: &mut PaintState<I>,
    target: &mut T,
    e: PointerInput,
) {
    if !e.mods.alt() {
        state.started_with_alt = false;
        if state.lane_shift.take().is_some() {
            target.reset_move_anchor();
            state.start_y = e.y;
            state.base_volume = state.current_volume;
            state.volume_adjusted = false;
        }
    }
    if !e.mods.shift() && state.time_shift.take().is_some() {
        target.reset_move_anchor();
        state.start_y = e.y;
        state.base_volume = state.current_volume;
        state.volume_adjusted = false;
    }

    let alt_lane_move = e.mods.alt() && !state.started_with_alt;
    let shift_time_move = e.mods.shift() && !alt_lane_move;

    if alt_lane_move {
        if state.time_shift.take().is_some() {
            target.reset_move_anchor();
        }
        if !state.created.is_empty() && e.row >= 0 {
            let (anchor_row, applied_rows) = match state.lane_shift {
                Some(pair) => pair,
                None => {
                    target.reset_move_anchor();
                    (state.row, 0)
                }
            };
            let desired_rows = e.row - anchor_row;
            let step_rows = desired_rows - applied_rows;
            if step_rows != 0 {
                state.created = target.move_items(&state.created, 0.0, step_rows);
                state.row = (anchor_row + desired_rows).max(0);
                state.lane_shift = Some((anchor_row, desired_rows));
            } else if state.lane_shift.is_none() {
                state.lane_shift = Some((anchor_row, 0));
            }
        }
        state.start_y = e.y;
        state.base_volume = state.current_volume;
        state.volume_adjusted = false;
        return;
    }

    if shift_time_move {
        if !state.created.is_empty() {
            let (anchor_time, applied_ms) = match state.time_shift {
                Some(pair) => pair,
                None => {
                    target.reset_move_anchor();
                    let anchor = state
                        .created
                        .iter()
                        .map(|it| target.item_time(it))
                        .min_by(|a, b| {
                            (a.ms() - state.last_time.ms())
                                .abs()
                                .total_cmp(&(b.ms() - state.last_time.ms()).abs())
                        })
                        .unwrap_or(state.last_time);
                    (anchor, 0.0)
                }
            };
            let raw_ms = e.time.ms() - anchor_time.ms();
            let delta_ms = target
                .snap_offset(anchor_time, raw_ms)
                .max(-anchor_time.ms());
            let step_ms = delta_ms - applied_ms;
            if step_ms.abs() > 1e-6 {
                state.created = target.move_items(&state.created, step_ms, 0);
                state.last_time = SongTime::from_ms((anchor_time.ms() + delta_ms).max(0.0));
                state.time_shift = Some((anchor_time, delta_ms));
            } else if state.time_shift.is_none() {
                state.time_shift = Some((anchor_time, 0.0));
            }
        }
        state.start_y = e.y;
        state.base_volume = state.current_volume;
        state.volume_adjusted = false;
        return;
    }

    // Standard repeat-paint along snapped steps + vertical velocity drag past deadzone.
    let mut newly_added = Vec::new();
    for at in target.snap_steps(state.last_time, e.time) {
        if (at.ms() - state.last_time.ms()).abs() < 1.0 {
            continue;
        }
        if target
            .in_range(
                SongTime::from_ms(at.ms() - 5.0),
                SongTime::from_ms(at.ms() + 5.0),
                state.row,
                state.row,
            )
            .is_empty()
            && let Some(item) = target.insert(at, state.row)
        {
            newly_added.push(item.clone());
            state.created.push(item);
        }
        state.last_time = at;
    }
    let added_any = !newly_added.is_empty();
    if added_any && state.current_volume != target.insert_value().clamp(5, 100) {
        let updates: Vec<(I, i32)> = newly_added
            .into_iter()
            .map(|item| (item, state.current_volume))
            .collect();
        target.set_hit_values(&updates);
    }
    const DEADZONE_PX: f64 = 18.0;
    const VOLUME_PER_PX: f64 = 0.35;
    if added_any && !state.volume_adjusted {
        // While actively drawing horizontally, re-anchor Y so natural hand drift never edits volume.
        state.start_y = e.y;
    } else {
        let dy = state.start_y - e.y;
        if state.volume_adjusted || dy.abs() >= DEADZONE_PX {
            state.volume_adjusted = true;
            let effective_dy = if dy > 0.0 {
                (dy - DEADZONE_PX).max(0.0)
            } else {
                (dy + DEADZONE_PX).min(0.0)
            };
            let next_volume =
                (state.base_volume + (effective_dy * VOLUME_PER_PX).round() as i32).clamp(5, 100);
            if (next_volume != state.current_volume || added_any) && !state.created.is_empty() {
                state.current_volume = next_volume;
                let updates: Vec<(I, i32)> = state
                    .created
                    .iter()
                    .cloned()
                    .map(|item| (item, state.current_volume))
                    .collect();
                target.set_hit_values(&updates);
            }
        }
    }
}
