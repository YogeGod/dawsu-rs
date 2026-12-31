//! Read-only Reference Guide strip directly beneath `Song · objects` (`M4`).
//!
//! Displays a reference difficulty's gameplay object timestamps from `SiblingObjectCache`
//! without UI-thread `.osu` parsing, disk I/O, or document mutations.

use crate::timeline::{Action, View};
use dawsu_application::Application;
use dawsu_application::guide::{GuideChoice, GuideObject, GuideObjectKind};
use eframe::egui::{self, Pos2, Rect, Sense, Stroke};
use std::ops::Range;

pub const GUIDE_H: f32 = 22.0;

pub fn height(app: &Application, keys_active: bool) -> f32 {
    if !keys_active && app.guide_objects().is_some() { GUIDE_H } else { 0.0 }
}

pub(crate) fn visible_range(objects: &[GuideObject], lo_ms: f64, hi_ms: f64) -> Range<usize> {
    let lo = objects.partition_point(|obj| obj.time_ms < lo_ms);
    let hi = objects.partition_point(|obj| obj.time_ms <= hi_ms).max(lo);
    lo..hi
}

pub(crate) fn format_tooltip(version: &str, obj: GuideObject) -> String {
    let kind = match obj.kind {
        GuideObjectKind::Circle => "Circle",
        GuideObjectKind::SliderHead => "Slider head",
        GuideObjectKind::SliderRepeat => "Slider repeat",
        GuideObjectKind::SliderTail => "Slider tail",
        GuideObjectKind::SpinnerEnd => "Spinner end",
    };
    let total_ms = obj.time_ms.max(0.0).round() as u64;
    let mins = total_ms / 60_000;
    let secs = (total_ms % 60_000) / 1000;
    let millis = total_ms % 1000;
    format!("{version} · {kind} at {mins:02}:{secs:02}.{millis:03}")
}

#[expect(clippy::too_many_arguments, reason = "renders guide header selector and culled track ticks")]
pub fn show(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    app: &Application,
    view: &View,
    guide_rect: Rect,
    time_left: f32,
    song_splitter_active: bool,
    actions: &mut Vec<Action>,
) {
    if guide_rect.height() <= 0.0 {
        return;
    }
    let Some((active_label, objects)) = app.guide_objects() else {
        return;
    };
    let p = &crate::theme::palette();
    let guide_head = Rect::from_min_max(guide_rect.min, Pos2::new(time_left, guide_rect.bottom()));
    let guide_track = Rect::from_min_max(Pos2::new(time_left, guide_rect.top()), guide_rect.max);

    painter.rect_filled(guide_head, 0.0, p.panel);
    painter.rect_filled(guide_track, 0.0, crate::timeline_ux::blend(p.canvas, p.panel, 0.6));
    painter.hline(guide_rect.x_range(), guide_rect.bottom() - 0.5, Stroke::new(1.0, p.border));
    painter.vline(time_left - 0.5, guide_rect.y_range(), Stroke::new(1.0, p.border));

    let head_inner =
        Rect::from_min_max(Pos2::new(guide_head.left() + 6.0, guide_head.top() + 3.0), Pos2::new(guide_head.right() - 6.0, guide_head.bottom() - 1.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(head_inner), |ui| {
        ui.spacing_mut().interact_size.y = head_inner.height().max(16.0);
        ui.spacing_mut().button_padding = egui::vec2(6.0, 1.0);
        let combo = crate::controls::combo("reference-guide-diff")
            .width(head_inner.width().max(40.0))
            .height(220.0)
            .truncate()
            .selected_text(egui::RichText::new(format!("Guide: {active_label}")).size(11.5).color(p.secondary))
            .show_ui(ui, |ui| {
                let current = app.guide_choice();
                if ui.selectable_label(matches!(current, GuideChoice::Auto), "Auto").clicked() {
                    actions.push(Action::SetGuideDifficulty(GuideChoice::Auto));
                }
                if ui.selectable_label(matches!(current, GuideChoice::Off), "None (hide)").clicked() {
                    actions.push(Action::SetGuideDifficulty(GuideChoice::Off));
                }
                let diffs = app.guide_diffs();
                if !diffs.is_empty() {
                    ui.separator();
                    for (version, path, count) in diffs {
                        let selected = matches!(current, GuideChoice::File(p) if p == &path);
                        let label = format!("{version} ({count})");
                        if ui.selectable_label(selected, label).clicked() {
                            actions.push(Action::SetGuideDifficulty(GuideChoice::File(path)));
                        }
                    }
                }
            });
        combo.response.on_hover_text("Read-only reference guide difficulty (click ticks to seek)");
    });

    let width = guide_track.width().max(0.0);
    let pad_ms = 8.0 * view.ms_per_px;
    let visible = visible_range(objects, view.start_ms - pad_ms, view.ms_of(width) + pad_ms);
    let track_painter = painter.with_clip_rect(guide_track);
    let cy = guide_track.center().y;
    let tick_muted = p.muted;
    let tick_soft = p.secondary.gamma_multiply(0.75);
    let tick_dim = p.disabled;
    for obj in &objects[visible.clone()] {
        let x = time_left + view.x_of(obj.time_ms);
        match obj.kind {
            GuideObjectKind::Circle => {
                track_painter.rect_filled(Rect::from_center_size(Pos2::new(x, cy), egui::vec2(3.0, 12.0)), crate::theme::RADIUS_MARK, tick_muted);
            }
            GuideObjectKind::SliderHead => {
                track_painter.rect_filled(Rect::from_center_size(Pos2::new(x, cy), egui::vec2(3.5, 13.0)), crate::theme::RADIUS_MARK, tick_soft);
            }
            GuideObjectKind::SliderRepeat => {
                track_painter.circle_filled(Pos2::new(x, cy), 2.2, tick_muted);
            }
            GuideObjectKind::SliderTail => {
                track_painter.rect_filled(Rect::from_center_size(Pos2::new(x, cy), egui::vec2(2.5, 10.0)), crate::theme::RADIUS_MARK, tick_dim);
            }
            GuideObjectKind::SpinnerEnd => {
                track_painter.rect_filled(Rect::from_center_size(Pos2::new(x, cy), egui::vec2(3.0, 14.0)), crate::theme::RADIUS_MARK, tick_dim);
            }
        }
    }

    let track_resp = ui.interact(guide_track, ui.scope_id().with("reference-guide-track"), Sense::click());
    track_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Reference guide: {active_label}")));

    let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
    let hovered_obj =
        pointer_pos.filter(|pos| guide_track.contains(*pos) && ui.ctx().layer_id_at(*pos).is_none_or(|l| l.order == egui::Order::Background)).and_then(|pos| {
            let ms = view.ms_of(pos.x - time_left);
            let reach_ms = 8.0 * view.ms_per_px;
            let near = visible_range(objects, ms - reach_ms, ms + reach_ms);
            objects[near].iter().min_by(|a, b| (a.time_ms - ms).abs().total_cmp(&(b.time_ms - ms).abs())).copied()
        });

    if hovered_obj.is_some() && !song_splitter_active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let clicked = if let Some(obj) = hovered_obj {
        track_resp.on_hover_text(format_tooltip(active_label, obj)).clicked()
    } else {
        track_resp.on_hover_text(format!("{active_label} · Read-only reference guide (click to seek)")).clicked()
    };

    if clicked && !song_splitter_active {
        if let Some(obj) = hovered_obj {
            actions.push(Action::Seek(obj.time_ms));
        } else if let Some(pos) = ui.input(|i| i.pointer.interact_pos()).filter(|p| guide_track.contains(*p)) {
            let raw_ms = view.ms_of(pos.x - time_left).max(0.0);
            actions.push(Action::Seek(raw_ms));
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/timeline_guide.rs"]
mod tests;
