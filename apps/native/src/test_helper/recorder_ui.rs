//! What "Record a bug" draws (plan 3.5, S4): the Record bar next to the dragged box, the
//! collapsed mascot with its red dot and countdown, the recording outline, the "Record a bug"
//! button in the panel and the review form. Drawing only; the decisions are in `recorder.rs`.
//! Every area here is `Order::Tooltip` and counts as the helper's own (`panel::is_helper_area`).

use super::box_tool::BoxTool;
use super::mascot;
use super::recorder::{
    BOX_HINT, CANCEL_LABEL, COLLAPSED_SIZE, DISCARD_LABEL, NOTE_LABEL, OUTLINE_WIDTH, READY_HINT, RECORD_LABEL, RECORD_NOW_LABEL, REDRAG_LABEL, Recorder,
    Review, SAVE_LABEL, STOP_LABEL, Stage, collapsed_rect, outline_rect, window,
};
use crate::theme::Palette;
use dawsu_test_helper::recording::EndReason;
use eframe::egui::{self, Align2, Id, LayerId, Order, RichText, vec2};

/// What the owner asked for this pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecAction {
    /// "Record a bug": open the box tool (or put it away when it is out).
    Begin,
    Cancel,
    Redrag,
    Record,
    Stop,
    Save,
    Discard,
}

pub(crate) fn record_area_id() -> Id {
    Id::unique("dawsu-test-helper-record-bar")
}
pub(crate) fn collapsed_area_id() -> Id {
    Id::unique("dawsu-test-helper-recording")
}

/// The Record bar next to a finished box: [Record] [Drag again] [Cancel].
pub(crate) fn show_record_bar(ctx: &egui::Context, rec: &Recorder, boxes: &BoxTool, palette: &Palette) -> Option<RecAction> {
    let (Stage::Boxing, BoxTool::Done(rect)) = (&rec.stage, boxes) else { return None };
    let (screen, _) = window(ctx);
    let room = 64.0;
    let (pivot, at) = if rect.bottom() + room < screen.bottom() {
        (Align2::LEFT_TOP, rect.left_bottom() + vec2(0.0, 8.0))
    } else if rect.top() - room > screen.top() {
        (Align2::LEFT_BOTTOM, rect.left_top() - vec2(0.0, 8.0))
    } else {
        (Align2::LEFT_BOTTOM, rect.left_bottom() + vec2(8.0, -8.0))
    };
    let mut action = None;
    egui::Area::new(record_area_id()).order(Order::Tooltip).pivot(pivot).fixed_pos(at).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(RichText::new(RECORD_NOW_LABEL).color(palette.error)).clicked() {
                    action = Some(RecAction::Record);
                }
                if ui.button(REDRAG_LABEL).clicked() {
                    action = Some(RecAction::Redrag);
                }
                if ui.button(CANCEL_LABEL).clicked() {
                    action = Some(RecAction::Cancel);
                }
            });
            match &rec.message {
                Some(text) => ui.label(RichText::new(text).color(palette.warning)),
                None => ui.label(RichText::new(READY_HINT).small().color(palette.muted)),
            };
        });
    });
    action
}

/// While recording: the outline outside the box and the collapsed mascot (red dot, countdown)
/// where the mascot was (`home`), or in the free corner nearest to it when the box covers that
/// spot, or nothing when no corner is free.
pub(crate) fn show_recording(ctx: &egui::Context, rec: &Recorder, palette: &Palette, home: egui::Rect, panel: &mut super::panel::Panel) -> Option<RecAction> {
    let Stage::Recording(recording) = &rec.stage else { return None };
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("dawsu-test-helper-record-outline")));
    painter.rect_stroke(outline_rect(recording.box_points), 0.0, egui::Stroke::new(OUTLINE_WIDTH, palette.error), egui::StrokeKind::Outside);
    let (screen, _) = window(ctx);
    let spot = collapsed_rect(screen, recording.box_points, home)?;
    let now = ctx.input(|i| i.time);
    panel.show_bubble(ctx, spot, now, Some(recording.box_points));
    let mut action = None;
    egui::Area::new(collapsed_area_id()).order(Order::Tooltip).fixed_pos(spot.min).show(ctx, |ui| {
        let (rect, response) = ui.allocate_exact_size(COLLAPSED_SIZE, egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, STOP_LABEL));
        if response.clicked() {
            action = Some(RecAction::Stop);
        }
        let face = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + mascot::SMALL.y / 2.0), mascot::SMALL);
        mascot::paint(ui.painter(), face, palette, mascot::pose_in(now, None, mascot::Mood::Recording));
        ui.painter().circle_filled(face.right_top() + vec2(-4.0, 4.0), 6.0, palette.error);
        let seconds = recording.remaining(now).ceil();
        ui.painter().text(
            egui::pos2(rect.center().x, rect.bottom()),
            Align2::CENTER_BOTTOM,
            format!("{seconds:.0} s"),
            egui::FontId::proportional(12.0),
            palette.text,
        );
    });
    action
}

/// The "Record a bug" button in the panel's tools row; disabled while a recording runs or waits
/// for review, and when the channel is off (no worker to keep the pictures).
pub(crate) fn record_button(ui: &mut egui::Ui, rec: &Recorder, channel_on: bool) -> Option<RecAction> {
    let enabled = channel_on && matches!(rec.stage, Stage::Off | Stage::Boxing);
    let button = egui::Button::new(RECORD_LABEL).selected(matches!(rec.stage, Stage::Boxing));
    ui.add_enabled(enabled, button).clicked().then_some(RecAction::Begin)
}

/// The tools row's hint while the box tool is out for "Record a bug", else `None`. A refusal
/// ([`Recorder::message`]) has its own wrapping line, so it is never cut off here.
pub(crate) fn hint(rec: &Recorder, boxes: &BoxTool, palette: &Palette) -> Option<(String, egui::Color32)> {
    match (&rec.stage, boxes) {
        (Stage::Boxing, BoxTool::Done(_)) => Some((READY_HINT.into(), palette.focus)),
        (Stage::Boxing, _) => Some((BOX_HINT.into(), palette.focus)),
        _ => None,
    }
}

/// The review form, in place of the chat (same fixed height, so nothing moves).
pub(crate) fn show_review(ui: &mut egui::Ui, review: &mut Review, palette: &Palette) -> Option<RecAction> {
    let mut action = None;
    ui.strong("Bug recording");
    let text = match review.frames {
        None => "Finishing the recording...".to_owned(),
        Some((frames, reason)) => {
            let why = match reason {
                EndReason::Done => "",
                EndReason::Stopped => " You stopped it early.",
                EndReason::SizeCap => " It reached the 64 MiB limit.",
                EndReason::Hidden => " The window was hidden, so it ended after 7 seconds.",
            };
            format!("{frames} pictures of the box.{why}")
        }
    };
    ui.label(RichText::new(text).color(palette.muted));
    ui.label(NOTE_LABEL);
    let note = ui.add(egui::TextEdit::multiline(&mut review.note).desired_rows(4).desired_width(f32::INFINITY));
    ui.ctx().accesskit_node_builder(note.id, |b| b.set_label(NOTE_LABEL));
    ui.horizontal(|ui| {
        if ui.add_enabled(review.frames.is_some() && !review.saving, egui::Button::new(SAVE_LABEL)).clicked() {
            action = Some(RecAction::Save);
        }
        if ui.add_enabled(!review.saving, egui::Button::new(DISCARD_LABEL)).clicked() {
            action = Some(RecAction::Discard);
        }
        if review.saving {
            ui.label(RichText::new("Saving...").color(palette.muted));
        }
    });
    action
}
