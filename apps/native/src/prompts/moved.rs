//! The question whether the map to open is a renamed or moved one. No key says yes or no: the work
//! of a map moves only after a click. Escape cancels the open.

use crate::chrome::{ModalSpec, modal_frame, primary_button, secondary_button};
use dawsu_application::{Application, MovedAnswer};
use eframe::egui;

/// A long difficulty name leaves room for the other buttons.
fn short(label: &str) -> String {
    const LONGEST: usize = 34;
    if label.chars().count() <= LONGEST { label.to_owned() } else { label.chars().take(LONGEST - 1).chain(['…']).collect() }
}

pub(super) fn show(ctx: &egui::Context, app: &mut Application) -> bool {
    let Some(question) = app.moved_question() else { return false };
    let (title, text, yes) = (question.title(), question.text(), question.answers());
    let (mut open, mut picked) = (true, None);
    let mut spec = ModalSpec::new("prompt:moved", title, 520.0 + 180.0 * yes.len().saturating_sub(1) as f32);
    spec.close_on_backdrop = false;
    modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            ui.add(egui::Label::new(&text).wrap());
        });
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (at, label) in yes.iter().enumerate() {
                    let button = if at == 0 { primary_button(ui, &short(label), true) } else { secondary_button(ui, &short(label), true) };
                    if button.on_hover_text(label).clicked() {
                        picked = Some(MovedAnswer::Yes(at));
                    }
                }
                if secondary_button(ui, "No, start new", true).clicked() {
                    picked = Some(MovedAnswer::New);
                }
                if secondary_button(ui, "Cancel", true).clicked() {
                    picked = Some(MovedAnswer::Cancel);
                }
            });
        });
    });
    if let Some(answer) = picked.or((!open).then_some(MovedAnswer::Cancel)) {
        app.answer_moved_question(answer);
    }
    true
}
