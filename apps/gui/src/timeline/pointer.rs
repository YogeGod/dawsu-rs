use super::*;

/// Tauri `nearestHitTime` with a lane scope: the time of the hit on one of `scope`'s scene rows
/// nearest `ms`, closer than `tolerance` ms; none when no such hit is that close.
pub fn nearest_hit_ms(lanes: &Lanes, ms: f64, scope: &[usize], tolerance: f64) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for row in lanes.rows.iter().filter(|r| r.members.iter().any(|m| scope.contains(m))) {
        for &time in &row.hits_ms {
            let distance = (time - ms).abs();
            if distance < best.map_or(tolerance, |b| b.0) {
                best = Some((distance, time));
            }
        }
    }
    best.map(|b| b.1)
}

/// Tauri `timeline.js`'s grid pointer: on a lane (`scope`, its scene rows), a right press or a
/// Select, Erase, Mute or Ramp press lands on the lane's nearest visible hit, and so do the
/// right button's, Erase's and Mute's drags; otherwise the time stays where the pointer is.
pub fn grid_hit_ms(
    lanes: &Lanes,
    ms: f64,
    scope: &[usize],
    reach_ms: f64,
    phase: dawsu_application::PointerPhase,
    tool: dawsu_editor::tools::ToolKind,
    right: bool,
) -> f64 {
    use dawsu_application::PointerPhase;
    use dawsu_editor::tools::ToolKind;
    let snaps = match phase {
        PointerPhase::Down => right || matches!(tool, ToolKind::Select | ToolKind::Erase | ToolKind::Mute | ToolKind::Ramp),
        PointerPhase::Move => right || matches!(tool, ToolKind::Erase | ToolKind::Mute),
        _ => false,
    };
    if !snaps || scope.is_empty() {
        return ms;
    }
    nearest_hit_ms(lanes, ms, scope, reach_ms).unwrap_or(ms)
}

impl Frame<'_, '_> {
    pub(super) fn pointer(&mut self, ui: &mut egui::Ui, view: &mut View, scroll: &Scroll, volume: &Volume) {
        let app = self.app;
        let lanes_data = self.lanes_data;
        let keys = &self.keys;
        let response = &self.response;
        let actions = &mut self.actions;
        let Layout { row_h, time_left, overview_grip, song_splitter_active, volume_lane, lower_grip, lanes, max_scroll, .. } = self.layout;
        let Scroll { rows_top, first_slot, last_slot, lane_slider, scrollbar, .. } = *scroll;
        // The lanes: presses, moves and releases go to the editor's tools as the Tauri canvas sends them.
        if keys.is_none() {
            // The lane in a slot: a folder has none, and the free space under a short list neither.
            let lane_in = |slot: usize| match lanes_data.header.get(slot) {
                Some(HeaderRow::Lane(i)) => Some(lanes_data.rows[*i].scene_row),
                _ => None,
            };
            // The rows for the editor's tools, and the row at `y`: for a box the last lane on the way from the
            // press to `y`. From a lane the press can also move a hit, which needs every lane. Else the box gets
            // only the lanes it covers, the nearest first, and starts in row -1.
            let rows_at = |view: &View, y: f32| -> (Vec<usize>, i32) {
                let Some(from) = view.press_slot.filter(|_| view.pressing) else {
                    return (lanes_data.shown(), view.last_row.unwrap_or(-1));
                };
                let to = (((y - rows_top) / row_h).max(0.0) as usize).clamp(first_slot, last_slot.max(first_slot));
                let mut rows: Vec<usize> = (to.min(from)..=to.max(from)).filter_map(lane_in).collect();
                if to < from {
                    rows.reverse();
                }
                let row = rows.last().map_or(-1, |&row| row as i32);
                (if lane_in(from).is_some() { lanes_data.shown() } else { rows }, row)
            };
            // The lane at `y`, as the Tauri pointer finds it: `clamp` keeps a drag on the first or last row
            // when it leaves the lanes; a folder row has no lane.
            let lane_at = |y: f32, clamp: bool| -> Option<i32> {
                let slot = ((y - rows_top) / row_h).floor();
                let last = lanes_data.header.len().checked_sub(1)?.min(last_slot);
                let slot = if clamp {
                    (slot.max(0.0) as usize).clamp(first_slot.min(last), last)
                } else if slot < first_slot as f32 || slot as usize > last {
                    return None;
                } else {
                    slot as usize
                };
                lane_in(slot).map(|row| row as i32)
            };
            let (pos, pressed_left, pressed_right, released_left, released_right, any_down) = ui.input(|i| {
                (
                    i.pointer.interact_pos(),
                    i.pointer.primary_pressed(),
                    i.pointer.secondary_pressed(),
                    i.pointer.primary_released(),
                    i.pointer.secondary_released(),
                    i.pointer.any_down(),
                )
            });
            let prev_pointer = view.last_pointer;
            let moved = pos.is_some() && pos != view.last_pointer;
            if pos.is_some() {
                view.last_pointer = pos;
            }
            if view.pressing && !any_down && pos.is_none() {
                // Mouse released outside the OS window: close the active stroke using the last pointer position.
                let fallback = prev_pointer.unwrap_or_else(|| lanes.center());
                let ms = view.ms_of(fallback.x - time_left).max(0.0);
                let in_vol = view.volume_stroke;
                let (visible_rows, row) = rows_at(view, fallback.y);
                let row = if in_vol { -1 } else { row };
                let right = view.press_right;
                view.pressing = false;
                view.volume_stroke = false;
                view.press_right = false;
                view.press_at = None;
                actions.push(Action::Pointer {
                    phase: dawsu_application::PointerPhase::Up,
                    ms,
                    row,
                    x: f64::from(fallback.x - time_left),
                    y: f64::from(fallback.y - rows_top),
                    right,
                    clicks: 1,
                    visible_rows,
                    value: in_vol.then(|| f64::from(volume_at(fallback.y, volume_lane.top(), volume_lane.height()))),
                    volume_lanes: self.volume_scope.clone(),
                });
            }
            if let Some(pos) = pos {
                let ms = view.ms_of(pos.x - time_left).max(0.0);
                // A press starts a new gesture; its row is the last lane it passed over (-1 until one).
                if !view.pressing && (pressed_left || pressed_right) {
                    view.last_row = None;
                    view.press_slot = None;
                    view.press_right = pressed_right;
                }
                if let Some(row) = lane_at(pos.y, view.pressing) {
                    view.last_row = Some(row);
                }
                let (visible_rows, row) = rows_at(view, pos.y);
                let right = view.press_right;
                let released = if right { released_right } else { released_left };
                // The lane right under the pointer (not clamped), and its rows: a drum row's lanes too.
                let scope: Vec<usize> = lane_at(pos.y, false)
                    .and_then(|r| lanes_data.rows.iter().find(|row| row.scene_row as i32 == r))
                    .map(|row| row.members.clone())
                    .unwrap_or_default();
                // Alt draws (Tauri: `event.altKey ? "Draw"`).
                let tool = crate::timeline_ux::effective_tool(app.tool(), ui.input(|i| i.modifiers.alt));
                let (reach_ms, at, in_vol_stroke) = (crate::timeline_paint::hit_reach_ms(row_h, view.ms_per_px), ms, view.volume_stroke);
                let pointer = |phase, clicks, right| Action::Pointer {
                    phase,
                    ms: if in_vol_stroke { at } else { grid_hit_ms(lanes_data, at, &scope, reach_ms, phase, tool, right) },
                    row: if in_vol_stroke { -1 } else { row },
                    x: f64::from(pos.x - time_left),
                    y: f64::from(pos.y - rows_top),
                    right,
                    clicks,
                    visible_rows: visible_rows.clone(),
                    // A stroke from the lanes stays on them, also over the volume lane.
                    value: in_vol_stroke.then(|| f64::from(volume_at(pos.y, volume_lane.top(), volume_lane.height()))),
                    volume_lanes: self.volume_scope.clone(),
                };
                // Select and Range can start a box anywhere on the lanes; the other tools need a lane.
                let boxes = !pressed_right && matches!(tool, dawsu_editor::tools::ToolKind::Select | dawsu_editor::tools::ToolKind::Range);
                let draw_tool = app.tool() == dawsu_editor::tools::ToolKind::Draw;
                let ramp = app.tool() == dawsu_editor::tools::ToolKind::Ramp || ui.input(|i| i.modifiers.shift);
                let vh_suppressed = ramp || draw_tool;
                let vol_owned = !view.mixer
                    && !volume.line_mode
                    && !view.ruler_scrubbing
                    && !view.pressing
                    && view.vol_handles.owns_pointer(
                        volume_lane,
                        &volume.vol_handle_bars,
                        |t| time_left + view.x_of(t),
                        pos,
                        ui.input(|i| i.modifiers),
                        vh_suppressed,
                        pressed_left,
                        10.0,
                    );
                let on_lanes = !song_splitter_active
                    && !overview_grip
                    && !lower_grip
                    && !view.ruler_scrubbing
                    && !view.volume_line.is_dragging()
                    && !vol_owned
                    && lanes.contains(pos)
                    && !(max_scroll > 0.0 && scrollbar.contains(pos))
                    && !lane_slider.is_some_and(|r| r.contains(pos))
                    && response.hovered()
                    && (boxes || lane_at(pos.y, false).is_some());
                let vol_hover = response.hovered()
                    || ((vh_suppressed || ui.input(|i| i.modifiers.ctrl || i.modifiers.command))
                        && !egui::Popup::is_any_open(ui.ctx())
                        && ui.ctx().layer_id_at(pos).is_none_or(|l| l.order == egui::Order::Background)
                        && view.vol_handles.contains_handle(pos));
                let on_volume = !view.mixer
                    && !volume.line_mode
                    && !lower_grip
                    && !overview_grip
                    && !view.ruler_scrubbing
                    && !vol_owned
                    && volume_lane.contains(pos)
                    && vol_hover;
                let value = volume_at(pos.y, volume_lane.top(), volume_lane.height());
                let pressed_at = if on_volume_press(pressed_left || pressed_right, ui.input(|i| i.modifiers.alt)) {
                    nearest_hit_ms(lanes_data, ms, &self.volume_scope, reach_ms).unwrap_or(ms)
                } else {
                    ms
                };
                if !view.pressing && on_volume && (pressed_left || (ramp && pressed_right)) {
                    let vol_action = |phase| {
                        let mut act = pointer(phase, 1, right);
                        if let Action::Pointer { value: v, row, ms: at, .. } = &mut act {
                            (*v, *row) = (Some(f64::from(value)), -1);
                            if ramp {
                                *at = pressed_at;
                            }
                        }
                        act
                    };
                    (view.pressing, view.volume_stroke) = (!released, !released);
                    if released {
                        view.press_right = false;
                    }
                    actions.push(vol_action(dawsu_application::PointerPhase::Down));
                    if released {
                        actions.push(vol_action(dawsu_application::PointerPhase::Up));
                    }
                } else if view.pressing && view.volume_stroke && !right && pressed_right {
                    (view.pressing, view.volume_stroke, view.press_right) = (false, false, false);
                    actions.push(pointer(dawsu_application::PointerPhase::Cancel, 1, false));
                } else if !view.pressing && (pressed_left || pressed_right) && on_lanes {
                    let now_s = ui.input(|i| i.time);
                    let on_lane_row = lane_at(pos.y, false).is_some();
                    let clicks = if !right && on_lane_row && view.last_lane_click.is_some_and(|(t, p)| now_s - t <= 0.45 && p.distance(pos) <= 6.0) {
                        view.last_lane_click = None;
                        2
                    } else {
                        view.last_lane_click = (!right && on_lane_row).then_some((now_s, pos));
                        1
                    };
                    view.pressing = true;
                    view.press_at = Some((ms, pos.y - rows_top));
                    // Ramp works as Select on the lanes.
                    let box_tool = boxes || !right && tool == dawsu_editor::tools::ToolKind::Ramp;
                    view.press_slot = box_tool.then_some(((pos.y - rows_top) / row_h).max(0.0) as usize);
                    actions.push(pointer(dawsu_application::PointerPhase::Down, clicks, right));
                    // A click whose press and release land in one frame (a quick tap) still ends its stroke;
                    // otherwise the editor waits for an Up that never comes and ignores the next press.
                    if released {
                        view.pressing = false;
                        view.press_right = false;
                        view.press_at = None;
                        actions.push(pointer(dawsu_application::PointerPhase::Up, clicks, right));
                    }
                } else if view.pressing && (released || !any_down) {
                    // A fast stroke can reach its final cell in the release frame.
                    if released && moved && !in_vol_stroke && (lanes.contains(pos) || volume_lane.contains(pos)) && pos.x >= time_left {
                        actions.push(pointer(dawsu_application::PointerPhase::Move, 1, right));
                    }
                    actions.push(pointer(dawsu_application::PointerPhase::Up, 1, right));
                    (view.pressing, view.volume_stroke, view.press_right, view.press_at) = (false, false, false, None);
                } else if view.pressing && moved {
                    actions.push(pointer(dawsu_application::PointerPhase::Move, 1, right));
                }
            }
        }
    }
}
