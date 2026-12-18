//! In-editor bottom controller header (`Volume | Mixer` + `Per-note | Line` toggle) and
//! interactive continuous `VolumeEnvelope` line canvas.

use super::{Action, Keys, View, VolumeBar, velocity_hints, volume_at};
use dawsu_application::{Application, CurveKind, VolumeEnvelope, VolumePoint};
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke};

const POINT_R: f32 = 4.5;
const HIT_PX: f32 = 8.0;
const DOUBLE_CLICK_S: f64 = 0.35;
const MIN_VOL: i32 = 5;
const MAX_VOL: i32 = 100;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Drag {
    from: VolumePoint,
    to_ms: i64,
    volume: u32,
    envelope: VolumeEnvelope,
    cancelled: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    drag: Option<Drag>,
    last_click: Option<(i64, f64)>,
}

impl State {
    pub(crate) fn is_dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| !d.cancelled)
    }
}

/// Paints the shared bottom-left controller header (`Volume`/`Velocity` | `Mixer` segmented control,
/// `Per-note | Line` toggle in Hitsounds/Drums, plus `RampShape` or Line interaction hints).
#[expect(clippy::too_many_arguments, reason = "panel header widgets read borrowed timeline state")]
pub(super) fn show_panel_header(
    ui: &mut egui::Ui,
    painter: &Painter,
    app: &Application,
    view: &View,
    keys: Option<&Keys<'_>>,
    rect_left: f32,
    header_w: f32,
    volume_lane: Rect,
    line_mode: bool,
    actions: &mut Vec<Action>,
) {
    let p = &crate::theme::palette();
    let seg = Rect::from_min_size(Pos2::new(rect_left + 12.0, volume_lane.top() + 10.0), egui::vec2(header_w - 25.0, 28.0));
    // Fills only, no frame lines (declutter, owner 2026-12-13).
    painter.rect_filled(seg, crate::theme::RADIUS_SMALL, p.chrome);
    let half = (seg.width() - 6.0) / 2.0;
    let lane_tab = Rect::from_min_size(Pos2::new(seg.left() + 2.0, seg.top() + 2.0), egui::vec2(half, 24.0));
    let mixer_tab = Rect::from_min_size(Pos2::new(lane_tab.right() + 2.0, seg.top() + 2.0), egui::vec2(half, 24.0));
    let lane_label = if keys.is_some() { "Velocity" } else { "Volume" };

    let lane_resp = ui.interact(lane_tab, ui.scope_id().with("volume-tab"), Sense::click());
    lane_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, !view.mixer, lane_label));
    if !view.mixer {
        painter.rect_filled(lane_tab, crate::theme::RADIUS_SMALL, p.selected);
        painter.hline(lane_tab.left() + 4.0..=lane_tab.right() - 4.0, lane_tab.bottom() - 1.0, egui::Stroke::new(2.0, p.accent));
        painter.text(lane_tab.center(), Align2::CENTER_CENTER, lane_label, crate::theme::semibold(12.5), p.accent_text_on(p.selected));
        if keys.is_some() {
            lane_resp.on_hover_text(velocity_hints::TOOLTIP);
        }
    } else {
        if lane_resp.hovered() {
            painter.rect_filled(lane_tab, crate::theme::RADIUS_SMALL, p.hover);
        }
        painter.text(lane_tab.center(), Align2::CENTER_CENTER, lane_label, FontId::proportional(12.5), p.secondary);
        if lane_resp.on_hover_text("The lane in this panel").clicked() {
            actions.push(Action::CloseMixer);
        }
    }

    let mixer_resp = ui.interact(mixer_tab, ui.scope_id().with("mixer-tab"), Sense::click());
    mixer_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, view.mixer, "Mixer"));
    if view.mixer {
        painter.rect_filled(mixer_tab, crate::theme::RADIUS_SMALL, p.selected);
        painter.hline(mixer_tab.left() + 4.0..=mixer_tab.right() - 4.0, mixer_tab.bottom() - 1.0, egui::Stroke::new(2.0, p.accent));
        painter.text(mixer_tab.center(), Align2::CENTER_CENTER, "Mixer", crate::theme::semibold(12.5), p.accent_text_on(p.selected));
    } else {
        if mixer_resp.hovered() {
            painter.rect_filled(mixer_tab, crate::theme::RADIUS_SMALL, p.hover);
        }
        painter.text(mixer_tab.center(), Align2::CENTER_CENTER, "Mixer", FontId::proportional(12.5), p.secondary);
        if mixer_resp.on_hover_text("The mixer in this panel").clicked() {
            actions.push(Action::OpenMixer);
        }
    }

    if !view.mixer && keys.is_none() {
        let mode_seg = Rect::from_min_size(Pos2::new(seg.left(), seg.bottom() + 6.0), egui::vec2(seg.width(), 24.0));
        if mode_seg.bottom() <= volume_lane.bottom() - 2.0 {
            painter.rect_filled(mode_seg, crate::theme::RADIUS_SMALL, p.chrome);
            let mode_half = (mode_seg.width() - 6.0) / 2.0;
            let bars_tab = Rect::from_min_size(Pos2::new(mode_seg.left() + 2.0, mode_seg.top() + 2.0), egui::vec2(mode_half, 20.0));
            let line_tab = Rect::from_min_size(Pos2::new(bars_tab.right() + 2.0, mode_seg.top() + 2.0), egui::vec2(mode_half, 20.0));

            for (tab, label, target_line, active, tip) in [
                (
                    bars_tab,
                    "Per-note",
                    false,
                    !line_mode,
                    "Edit per-object hit volumes inside .osu and per-sound levels\nDrag bar: set volume · Drag across bars: paint ramp · Shift+drag: linear ramp",
                ),
                (
                    line_tab,
                    "Line",
                    true,
                    line_mode,
                    "Edit green-line volume automation across the timeline (Step = green line, Ramp = green lines across hits)\nClick: add Step · Drag: move · Right-click: delete · Double-click: Step / Ramp",
                ),
            ] {
                let resp = ui.interact(tab, ui.scope_id().with(("vol-lane-mode", label)), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, label));
                if active {
                    painter.rect_filled(tab, crate::theme::RADIUS_SMALL, p.selected);
                    painter.text(tab.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(11.5), p.accent_text_on(p.selected));
                } else {
                    if resp.hovered() {
                        painter.rect_filled(tab, crate::theme::RADIUS_SMALL, p.hover);
                    }
                    painter.text(tab.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.5), p.secondary);
                }
                if resp.on_hover_text(tip).clicked() && !active {
                    actions.push(Action::SetVolumeLaneLineMode(target_line));
                }
            }
        }

        let below_top = mode_seg.bottom() + 6.0;
        if !line_mode {
            let shape_rect = Rect::from_min_size(Pos2::new(seg.left(), below_top), egui::vec2(seg.width(), 26.0));
            if shape_rect.bottom() <= volume_lane.bottom() - 2.0 {
                use dawsu_editor::volume_ramp::RampShape;
                let shapes = [(RampShape::Linear, "Linear"), (RampShape::EaseIn, "Ease in"), (RampShape::EaseOut, "Ease out"), (RampShape::SCurve, "S-curve")];
                let now = app.ramp_shape();
                let shown = shapes.iter().find(|(s, _)| *s == now).map_or("Linear", |(_, n)| *n);
                ui.scope_builder(egui::UiBuilder::new().max_rect(shape_rect), |ui| {
                    egui::ComboBox::from_id_salt("ramp-shape")
                        .width(shape_rect.width() - 8.0)
                        .selected_text(egui::RichText::new(shown).size(13.0).color(p.muted))
                        .show_ui(ui, |ui| {
                            for (shape, name) in shapes {
                                if ui.selectable_label(shape == now, name).clicked() && shape != now {
                                    actions.push(Action::RampShape(shape));
                                }
                            }
                        })
                        .response
                        .on_hover_text("Shape for the Ramp tool and Shift+drag");
                });
            }
        } else {
            let flat_rect = Rect::from_min_size(Pos2::new(seg.left(), below_top), egui::vec2(seg.width(), 24.0));
            if flat_rect.bottom() <= volume_lane.bottom() - 2.0 {
                let env = app.editor_volume_line();
                let can_flatten = env.points.len() > 1;
                let flat_vol = env.points.first().map_or(100, |pt| pt.volume);
                ui.scope_builder(egui::UiBuilder::new().max_rect(flat_rect), |ui| {
                    let btn = egui::Button::new(egui::RichText::new("Flatten").size(11.5).color(if can_flatten { p.secondary } else { p.disabled }))
                        .fill(p.control)
                        .stroke(Stroke::NONE)
                        .corner_radius(crate::theme::RADIUS_SMALL)
                        .min_size(flat_rect.size());
                    if ui
                        .add_enabled(can_flatten, btn)
                        .on_hover_text(format!("Remove all extra volume line nodes and flatten to {flat_vol}% (1 Undo step)"))
                        .on_disabled_hover_text("Volume line is already flat.")
                        .clicked()
                    {
                        actions.push(Action::ApplyVolumeLine(VolumeEnvelope::new(vec![VolumePoint { time_ms: 0, volume: flat_vol, curve: CurveKind::Step }])));
                    }
                });
            }
        }
        // The Line mode's mouse help is the Line tab's tooltip (declutter, owner 2026-12-13).
    } else if !view.mixer && keys.is_some() {
        velocity_hints::paint(painter, seg, volume_lane.bottom(), p.muted);
    }
}

/// Renders and handles pointer interactions for the continuous Volume Line lane.
#[expect(clippy::too_many_arguments, reason = "volume line canvas reads borrowed timeline state")]
pub(super) fn paint_and_interact_line(
    ui: &mut egui::Ui,
    volume_painter: &Painter,
    app: &Application,
    view: &mut View,
    volume_lane: Rect,
    time_left: f32,
    bars: &[VolumeBar],
    y_of: &dyn Fn(f32) -> f32,
    actions: &mut Vec<Action>,
) {
    let mut state = std::mem::take(&mut view.volume_line);
    let p = &crate::theme::palette();
    let lane_h = volume_lane.height();
    let x_of = |ms: f64| time_left + view.x_of(ms);

    // Subtle reference markers at active/selected moment positions so curve edits align with hits.
    let r = crate::song_cull::point_range(|i| bars[i].ms, bars.len(), view.ms_of(-8.0), view.ms_of(volume_lane.right() - time_left + 8.0));
    for bar in &bars[r] {
        let x = x_of(bar.ms);
        let y = y_of(bar.volume as f32);
        volume_painter.line_segment([Pos2::new(x, y), Pos2::new(x, volume_lane.bottom())], Stroke::new(1.0, Color32::from_white_alpha(20)));
        volume_painter.circle_filled(Pos2::new(x, y), 2.0, Color32::from_white_alpha(52));
    }

    let base_env = app.editor_volume_line();
    let env = previewed(&base_env, state.drag.as_ref());
    let poly = build_extended_polyline(&env.points, x_of, |v| y_of(v as f32), volume_lane.left(), volume_lane.right(), y_of(100.0));
    paint_fill_under(volume_painter, &poly, volume_lane.bottom(), p.accent.gamma_multiply(0.11));
    if poly.len() > 1 {
        volume_painter.add(egui::Shape::line(poly, Stroke::new(2.0, p.accent)));
    }

    let resp = ui.interact(volume_lane, ui.scope_id().with("editor-volume-line"), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Volume line editor"));
    let hover_pos = ui.input(|i| i.pointer.hover_pos()).filter(|pos| volume_lane.contains(*pos));
    let hovered_pt = hover_pos.and_then(|pos| point_near(&env.points, pos, &x_of, y_of));
    if hovered_pt.is_some() || state.is_dragging() {
        ui.ctx().set_cursor_icon(if state.is_dragging() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }

    for pt in &env.points {
        let at = Pos2::new(x_of(pt.time_ms as f64), y_of(pt.volume as f32));
        if at.x < volume_lane.left() - 12.0 || at.x > volume_lane.right() + 12.0 {
            continue;
        }
        let active = state.drag.as_ref().is_some_and(|d| !d.cancelled && d.to_ms == pt.time_ms && d.volume == pt.volume)
            || hovered_pt.is_some_and(|h| h.time_ms == pt.time_ms);
        let radius = if active { POINT_R + 1.5 } else { POINT_R };
        match pt.curve {
            CurveKind::Linear => {
                volume_painter.circle(at, radius, p.accent, Stroke::new(1.2, Color32::WHITE));
            }
            CurveKind::Step => {
                volume_painter.circle(at, radius, p.volume, Stroke::new(2.0, p.accent));
                volume_painter.circle_stroke(at, radius + 1.0, Stroke::new(0.8, Color32::WHITE));
            }
        }
        if active && volume_lane.width() >= 52.0 {
            let tag_y = (at.y - 14.0).max(volume_lane.top() + 10.0);
            let kind_word = if pt.curve == CurveKind::Step { "Step" } else { "Ramp" };
            volume_painter.text(
                Pos2::new(at.x.clamp(volume_lane.left() + 26.0, volume_lane.right() - 26.0), tag_y),
                Align2::CENTER_CENTER,
                format!("{}% · {kind_word}", pt.volume),
                crate::theme::semibold(10.5),
                Color32::WHITE,
            );
        }
    }

    let (shift, exact, escape, press_origin) =
        ui.input(|i| (i.modifiers.shift, i.modifiers.command || i.modifiers.ctrl, i.key_pressed(egui::Key::Escape), i.pointer.press_origin()));
    if resp.drag_started()
        && let Some(origin) = press_origin.filter(|pos| volume_lane.contains(*pos))
        && let Some(from) = point_near(&base_env.points, origin, &x_of, y_of)
    {
        state.drag = Some(Drag { from, to_ms: from.time_ms, volume: from.volume, envelope: base_env.clone(), cancelled: false });
    }
    if let Some(d) = state.drag.as_mut() {
        if escape {
            d.cancelled = true;
        }
        if !d.cancelled
            && resp.dragged()
            && let Some(at) = resp.interact_pointer_pos()
        {
            d.to_ms = if shift { d.from.time_ms } else { app.snap_volume_line_ms(view.ms_of(at.x - time_left), view.ms_per_px, exact) }.max(0);
            d.volume = volume_at(at.y, volume_lane.top(), lane_h).clamp(MIN_VOL, MAX_VOL) as u32;
        }
    }
    if resp.drag_stopped() {
        if let Some(d) = state.drag.take() {
            if !d.cancelled && (d.to_ms, d.volume) != (d.from.time_ms, d.from.volume) {
                actions.push(Action::ApplyVolumeLine(previewed(&d.envelope, Some(&d))));
            }
        } else if let (Some(origin), Some(at)) =
            (press_origin.filter(|p| volume_lane.contains(*p)), resp.interact_pointer_pos().filter(|p| volume_lane.contains(*p)))
            && origin.distance(at) <= 6.0
            && point_near(&base_env.points, at, &x_of, y_of).is_none()
        {
            let mut next = base_env;
            let time_ms = app.snap_volume_line_ms(view.ms_of(at.x - time_left), view.ms_per_px, exact);
            let volume = volume_at(at.y, volume_lane.top(), lane_h).clamp(MIN_VOL, MAX_VOL) as u32;
            next.upsert(VolumePoint { time_ms, volume, curve: CurveKind::Step });
            actions.push(Action::ApplyVolumeLine(next));
        }
    } else {
        let at = resp.interact_pointer_pos().filter(|pos| volume_lane.contains(*pos));
        if resp.clicked()
            && let Some(at) = at
        {
            let now = ui.input(|i| i.time);
            if let Some(pt) = point_near(&base_env.points, at, &x_of, y_of) {
                let again = state.last_click.take().is_some_and(|(ms, t)| ms == pt.time_ms && now - t <= DOUBLE_CLICK_S);
                if again || resp.double_clicked() {
                    let mut next = base_env;
                    next.toggle_curve_at(pt.time_ms);
                    actions.push(Action::ApplyVolumeLine(next));
                } else {
                    state.last_click = Some((pt.time_ms, now));
                }
            } else {
                state.last_click = None;
                let mut next = base_env;
                let time_ms = app.snap_volume_line_ms(view.ms_of(at.x - time_left), view.ms_per_px, exact);
                let volume = volume_at(at.y, volume_lane.top(), lane_h).clamp(MIN_VOL, MAX_VOL) as u32;
                next.upsert(VolumePoint { time_ms, volume, curve: CurveKind::Step });
                actions.push(Action::ApplyVolumeLine(next));
            }
        } else if resp.secondary_clicked()
            && let Some(pt) = at.and_then(|pos| point_near(&base_env.points, pos, &x_of, y_of))
        {
            let mut next = base_env;
            if next.remove_at(pt.time_ms) {
                actions.push(Action::ApplyVolumeLine(next));
            }
        }
    }
    view.volume_line = state;
}

fn previewed(env: &VolumeEnvelope, drag: Option<&Drag>) -> VolumeEnvelope {
    let mut env = env.clone();
    if let Some(d) = drag.filter(|d| !d.cancelled) {
        env.remove_at(d.from.time_ms);
        env.upsert(VolumePoint { time_ms: d.to_ms, volume: d.volume, curve: d.from.curve });
    }
    env
}

fn point_near(points: &[VolumePoint], at: Pos2, x_of: &dyn Fn(f64) -> f32, y_of: &dyn Fn(f32) -> f32) -> Option<VolumePoint> {
    points
        .iter()
        .map(|p| (*p, Pos2::new(x_of(p.time_ms as f64), y_of(p.volume as f32)).distance(at)))
        .filter(|(_, d)| *d <= HIT_PX)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(p, _)| p)
}

fn build_extended_polyline(points: &[VolumePoint], x_of: impl Fn(f64) -> f32, y_of: impl Fn(f64) -> f32, left_x: f32, right_x: f32, empty_y: f32) -> Vec<Pos2> {
    if points.is_empty() {
        return vec![Pos2::new(left_x, empty_y), Pos2::new(right_x, empty_y)];
    }
    let mut out: Vec<Pos2> = Vec::with_capacity(points.len() * 2 + 2);
    let first_x = x_of(points[0].time_ms as f64);
    let first_y = y_of(f64::from(points[0].volume));
    if first_x > left_x {
        out.push(Pos2::new(left_x, first_y));
    }
    for (i, p) in points.iter().enumerate() {
        let at = Pos2::new(x_of(p.time_ms as f64), y_of(f64::from(p.volume)));
        if let (Some(prev), Some(last)) = (i.checked_sub(1).map(|j| points[j]), out.last().copied())
            && prev.curve == CurveKind::Step
        {
            out.push(Pos2::new(at.x, last.y));
        }
        out.push(at);
    }
    if let Some(last) = out.last().copied()
        && last.x < right_x
    {
        out.push(Pos2::new(right_x, last.y));
    }
    out
}

fn paint_fill_under(painter: &Painter, poly: &[Pos2], bottom_y: f32, fill: Color32) {
    for pair in poly.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if (b.x - a.x).abs() < 0.25 {
            continue;
        }
        painter.add(egui::Shape::convex_polygon(vec![a, b, Pos2::new(b.x, bottom_y), Pos2::new(a.x, bottom_y)], fill, Stroke::NONE));
    }
}
