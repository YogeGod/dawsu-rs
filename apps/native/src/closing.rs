//! Closing the window (Tauri `close_editor` and its `Request::Close`): a running job waits;
//! unsaved changes ask first; otherwise the session is saved and the document closed, as the
//! Tauri shell does, before the window goes.

use dawsu_application::Application;
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct Closing {
    /// The unsaved-changes question is showing.
    asking: bool,
    /// The close was answered: let the window go.
    allowed: bool,
}

/// Tauri's close: save the session, stop the background jobs, close the document, keep the
/// preferences.
fn tidy(app: &mut Application) {
    if let Err(error) = app.save_session() {
        app.set_status(format!("Session not saved: {error}"));
    }
    app.cancel_drum_detection();
    app.cancel_export_preview();
    app.close_document();
    if !app.first_launch() {
        app.save_preferences();
    }
}

/// Holds a close the app is not ready for, and asks about unsaved changes. True while asking.
pub fn guard(ctx: &egui::Context, app: &mut Application, state: &mut Closing) -> bool {
    if ctx.input(|i| i.viewport().close_requested()) && !state.allowed {
        if app.is_busy() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            app.set_error(Some("Wait for the current job to finish.".into()));
        } else if app.is_dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            state.asking = true;
        } else {
            tidy(app);
            state.allowed = true;
        }
    }
    if !state.asking {
        return false;
    }
    let beatmap = app.has_dirty_beatmap();
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("closing")).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.heading("Quit with unsaved changes?");
        ui.label(if beatmap { "Save or discard the current difficulty before quitting." } else { "Save or discard unsaved Keysound changes before quitting." });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                answer = Some("cancel");
            }
            if ui.button("Quit without saving").clicked() {
                answer = Some("discard");
            }
            if beatmap && ui.button(RichText::new("Save").strong()).clicked() {
                answer = Some("save");
            }
        });
    });
    match answer {
        Some("discard") => {
            state.asking = false;
            tidy(app);
            state.allowed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Save asks its own questions (review, problems); the window stays to show them.
        Some("save") => {
            state.asking = false;
            app.save();
        }
        Some(_) => state.asking = false,
        None => {}
    }
    state.asking
}
