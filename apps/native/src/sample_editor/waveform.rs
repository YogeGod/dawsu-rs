//! Zoomable waveform canvas with pre-edit ghost, post-edit peaks, draggable trim handles,
//! visual fade slopes, clickable scrub, and live playhead.

use crate::sample_editor::SampleEditorUiState;
use dawsu_application::Application;
use dawsu_application::sample_editor::{SampleEditorSnapshot, WaveformSummary};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, pos2, vec2};

const WAVE_HEIGHT: f32 = 120.0;
const HANDLE_HIT_WIDTH: f32 = 10.0;

pub fn show(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot, state: &mut SampleEditorUiState) {
    let p = crate::theme::palette();
    let desired = vec2(ui.available_width().max(320.0), WAVE_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click_and_drag());

    let painter = ui.painter_at(rect);
    painter.rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);

    let inner = rect.shrink2(vec2(6.0, 14.0));
    let mid_y = inner.center().y;
    let half_h = (inner.height() * 0.5).max(8.0);

    // Subtle horizontal 0 dB center line and quarter gridlines.
    painter.line_segment([pos2(inner.left(), mid_y), pos2(inner.right(), mid_y)], Stroke::new(1.0, p.border));
    for frac in [0.25_f32, 0.5, 0.75] {
        let x = inner.left() + inner.width() * frac;
        painter.line_segment([pos2(x, inner.top()), pos2(x, inner.bottom())], Stroke::new(0.5, Color32::from_rgba_unmultiplied(120, 120, 130, 35)));
    }

    // 1. Pre-edit ghost silhouette.
    draw_waveform_columns(&painter, inner, mid_y, half_h, &snap.source_waveform, Color32::from_rgba_unmultiplied(140, 148, 165, 65));

    // 1b. Optional Layer B aligned overlay when blending two samples.
    if !snap.ab_original && !snap.layer_b_waveform.columns.is_empty() {
        draw_waveform_columns(&painter, inner, mid_y, half_h, &snap.layer_b_waveform, Color32::from_rgba_unmultiplied(80, 210, 195, 110));
    }

    // 2. Post-edit live waveform (or source highlighted when A/B Original is active).
    let active_wave = if snap.ab_original { &snap.source_waveform } else { &snap.edited_waveform };
    let active_color = if snap.ab_original { p.secondary } else { p.accent_text() };
    draw_waveform_columns(&painter, inner, mid_y, half_h, active_wave, active_color);

    // 3. Trim handles and fade slope overlays in source-time coordinates.
    let dur_ms = snap.source_duration_ms.max(1.0) as f32;
    let view_s = snap.view_start_frac;
    let view_e = snap.view_end_frac;
    let view_span = (view_e - view_s).max(1e-4);

    let ms_to_x = |ms: f32| -> f32 {
        let frac = (ms / dur_ms).clamp(0.0, 1.0);
        inner.left() + ((frac - view_s) / view_span) * inner.width()
    };
    let x_to_ms = |x: f32| -> f32 {
        let norm = ((x - inner.left()) / inner.width().max(1.0)).clamp(0.0, 1.0);
        ((view_s + norm * view_span).clamp(0.0, 1.0) * dur_ms).clamp(0.0, dur_ms)
    };

    let trim_start_ms = snap.recipe.trim_start_ms.clamp(0.0, dur_ms);
    let trim_end_ms = snap.recipe.trim_end_ms.unwrap_or(dur_ms).clamp(trim_start_ms, dur_ms);
    let start_x = ms_to_x(trim_start_ms);
    let end_x = ms_to_x(trim_end_ms);

    // Dim trimmed-out regions.
    let shade = Color32::from_rgba_unmultiplied(12, 14, 18, 135);
    if start_x > inner.left() {
        let r = Rect::from_min_max(pos2(inner.left(), inner.top()), pos2(start_x.min(inner.right()), inner.bottom()));
        painter.rect_filled(r, CornerRadius::ZERO, shade);
    }
    if end_x < inner.right() {
        let r = Rect::from_min_max(pos2(end_x.max(inner.left()), inner.top()), pos2(inner.right(), inner.bottom()));
        painter.rect_filled(r, CornerRadius::ZERO, shade);
    }

    // Visual fade-in / fade-out slopes.
    let fade_stroke = Stroke::new(1.5, Color32::from_rgb(245, 195, 85));
    if snap.recipe.fade_in_ms > 0.1 {
        let fi_end_x = ms_to_x((trim_start_ms + snap.recipe.fade_in_ms).min(trim_end_ms));
        if fi_end_x > start_x + 1.0 {
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    let x = start_x + (fi_end_x - start_x) * t;
                    let g = snap.recipe.fade_in_curve.eval(t);
                    pos2(x.clamp(inner.left(), inner.right()), inner.bottom() - g * inner.height())
                })
                .collect();
            painter.add(egui::Shape::line(pts, fade_stroke));
        }
    }
    if snap.recipe.fade_out_ms > 0.1 {
        let fo_start_x = ms_to_x((trim_end_ms - snap.recipe.fade_out_ms).max(trim_start_ms));
        if end_x > fo_start_x + 1.0 {
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    let x = fo_start_x + (end_x - fo_start_x) * t;
                    let g = snap.recipe.fade_out_curve.eval(1.0 - t);
                    pos2(x.clamp(inner.left(), inner.right()), inner.bottom() - g * inner.height())
                })
                .collect();
            painter.add(egui::Shape::line(pts, fade_stroke));
        }
    }

    // Draw Start / End trim handle bars with inward-padded labels so they never overlap the bar.
    let handle_color = Color32::from_rgb(255, 170, 70);
    if start_x >= inner.left() - 2.0 && start_x <= inner.right() + 2.0 {
        painter.line_segment([pos2(start_x, rect.top() + 2.0), pos2(start_x, rect.bottom() - 2.0)], Stroke::new(2.0, handle_color));
        painter.text(
            pos2((start_x + 4.0).min(inner.right() - 68.0), rect.top() + 2.0),
            egui::Align2::LEFT_TOP,
            format!("In {:.0}ms", trim_start_ms),
            FontId::monospace(9.5),
            handle_color,
        );
    }
    if end_x >= inner.left() - 2.0 && end_x <= inner.right() + 2.0 {
        painter.line_segment([pos2(end_x, rect.top() + 2.0), pos2(end_x, rect.bottom() - 2.0)], Stroke::new(2.0, handle_color));
        painter.text(
            pos2((end_x - 4.0).max(inner.left() + 68.0), rect.top() + 2.0),
            egui::Align2::RIGHT_TOP,
            format!("Out {:.0}ms", trim_end_ms),
            FontId::monospace(9.5),
            handle_color,
        );
    }

    // 4. Live playhead.
    if let Some(frac) = snap.playhead_frac {
        let px = inner.left() + ((frac.clamp(0.0, 1.0) - view_s) / view_span) * inner.width();
        if px >= inner.left() && px <= inner.right() {
            painter.line_segment([pos2(px, inner.top()), pos2(px, inner.bottom())], Stroke::new(2.0, Color32::WHITE));
        }
    }

    // 5. Drag interactions for trim handles or click-to-scrub.
    if resp.drag_started()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        if (pos.x - start_x).abs() <= HANDLE_HIT_WIDTH {
            state.dragging_handle = Some(TrimHandle::Start);
            state.undo_drag_snapshot = Some(snap.recipe.clone());
        } else if (pos.x - end_x).abs() <= HANDLE_HIT_WIDTH {
            state.dragging_handle = Some(TrimHandle::End);
            state.undo_drag_snapshot = Some(snap.recipe.clone());
        }
    }

    if resp.dragged()
        && let (Some(handle), Some(pos)) = (state.dragging_handle, resp.interact_pointer_pos())
    {
        let mut next = snap.recipe.clone();
        let ms = x_to_ms(pos.x);
        match handle {
            TrimHandle::Start => {
                let max_start = (trim_end_ms - 5.0).max(0.0);
                next.trim_start_ms = ms.clamp(0.0, max_start);
            }
            TrimHandle::End => {
                let min_end = (trim_start_ms + 5.0).min(dur_ms);
                let clamped = ms.clamp(min_end, dur_ms);
                next.trim_end_ms = if (dur_ms - clamped).abs() < 1.0 { None } else { Some(clamped) };
            }
        }
        app.sample_editor_set_recipe(next, false);
    }

    if resp.drag_stopped() {
        if let Some(prev) = state.undo_drag_snapshot.take() {
            app.sample_editor_push_undo_checkpoint(prev);
        }
        state.dragging_handle = None;
    } else if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let norm = ((pos.x - inner.left()) / inner.width().max(1.0)).clamp(0.0, 1.0);
        let frac = (view_s + norm * view_span).clamp(0.0, 1.0);
        app.sample_editor_play_from(frac);
    }

    // 6. Scroll-wheel horizontal zoom around cursor.
    if resp.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 1.0 {
            let factor = if scroll_y > 0.0 { 0.8 } else { 1.25 };
            let new_span = (view_span * factor).clamp(0.05, 1.0);
            let anchor = ui.input(|i| i.pointer.hover_pos()).map_or(0.5, |pt| ((pt.x - inner.left()) / inner.width().max(1.0)).clamp(0.0, 1.0));
            let center = view_s + anchor * view_span;
            let new_s = (center - anchor * new_span).clamp(0.0, 1.0 - new_span);
            app.sample_editor_set_zoom(new_s, new_s + new_span);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrimHandle {
    Start,
    End,
}

fn draw_waveform_columns(painter: &egui::Painter, inner: Rect, mid_y: f32, half_h: f32, summary: &WaveformSummary, color: Color32) {
    let n = summary.columns.len();
    if n == 0 {
        return;
    }
    let col_w = inner.width() / n as f32;
    let stroke = Stroke::new(col_w.clamp(1.0, 2.5), color);
    for (i, &(min_v, max_v)) in summary.columns.iter().enumerate() {
        let x = inner.left() + (i as f32 + 0.5) * col_w;
        let y_top = mid_y - max_v.clamp(-1.0, 1.0) * half_h;
        let y_bot = mid_y - min_v.clamp(-1.0, 1.0) * half_h;
        let (y0, y1) = if (y_bot - y_top).abs() < 1.0 { (mid_y - 0.5, mid_y + 0.5) } else { (y_top, y_bot) };
        painter.line_segment([pos2(x, y0), pos2(x, y1)], stroke);
    }
}
