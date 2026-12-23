//! "Keep my edits" cannot keep a slider sound when osu! has no slider there any more.

use dawsu_application::Application;
use eframe::egui;

/// True while it asks.
pub(super) fn show(ctx: &egui::Context, app: &mut Application) -> bool {
    let Some(question) = app.keep_edits_question() else { return false };
    let times = &question.times;
    let text = match question.sliders {
        1 => format!("You changed the sound of 1 slider that moved or is gone in the new version: {times}. This change cannot be kept."),
        n => format!("You changed the sound of {n} sliders that moved or are gone in the new version: {times}. These changes cannot be kept."),
    };
    match super::modal(ctx, "Slider sounds without a slider", |ui| drop(ui.label(text)), &["Cancel", "Go on without them"]) {
        Some(1) => app.answer_keep_edits(true),
        Some(_) => app.answer_keep_edits(false),
        None => {}
    }
    true
}
