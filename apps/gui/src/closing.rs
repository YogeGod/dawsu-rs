//! Closing the window: a running job or save holds it open, then unsaved changes ask first;
//! otherwise the session is saved and the document closed before the window goes.

use dawsu_application::Application;
use eframe::egui;

#[derive(Default)]
pub struct Closing {
    /// The unsaved-changes question is showing.
    pub(crate) asking: bool,
    /// The close was answered: let the window go.
    pub(crate) allowed: bool,
    /// User chose "Save" in the quit prompt, or closed right after an Export or a Save that also exports; finish
    /// closing once that succeeds.
    pub(crate) pending_close_after_save: bool,
    /// That close waits for the export after a Save, or the Save after an export. Edits made since get the question.
    waits_for_export: bool,
    /// The Export it waits for. When that was refused, the window stays: Export shows why.
    waits_for_write: Option<u64>,
    /// Why the last look for unsaved work could not save the volume curves. The question says it.
    curves_not_saved: Option<String>,
    /// Where the question was drawn last frame (layout checks).
    pub(crate) dialog_rect: Option<egui::Rect>,
}

impl Closing {
    /// Once the local write finishes, use the normal save/ask/close sequence.
    pub(crate) fn wait_for_notes(&mut self, ctx: &egui::Context) -> bool {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allowed {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending_close_after_save = true;
            self.waits_for_export = true;
        }
        self.pending_close_after_save && !self.allowed
    }

    /// Whether closing now would lose work. The last volume curve changes are written first, because a project
    /// reads them from their file.
    fn finds_unsaved_work(&mut self, app: &mut Application) -> bool {
        self.curves_not_saved = app.save_volume_curves_now().err();
        app.would_lose_work() || self.curves_not_saved.is_some()
    }

    /// Nothing but the volume curves is unsaved.
    fn only_curves(&self, app: &Application) -> bool {
        self.curves_not_saved.is_some() && !app.is_dirty() && !app.take_waits()
    }
}

/// Saves the session while the document is still open, then closes it and saves the preferences.
fn tidy(app: &mut Application) {
    if let Err(error) = app.save_session() {
        app.set_status(format!("Session not saved: {error}"));
    }
    app.cancel_export_preview();
    app.close_document();
    if !app.first_launch() {
        app.save_preferences();
    }
}

/// Holds a close the app is not ready for, and asks about unsaved changes. True while asking.
pub fn guard(ctx: &egui::Context, app: &mut Application, state: &mut Closing, update_state: &crate::updater::StagedUpdate, update_armed: &mut bool) -> bool {
    if state.pending_close_after_save && !state.allowed {
        if app.save_problem_review() || app.save_review_files().is_some() {
            // The Save asks something itself. Cancelling that is no reason for the question here.
            state.waits_for_export = false;
        } else if app.is_busy() || app.has_disk_write_in_flight() {
            // Wait for the async save and any file-writing job to finish.
        } else {
            let status = app.export_status();
            if state.waits_for_write.take().is_some_and(|id| status.write_id == Some(id) && status.write_error.is_some()) {
                (state.pending_close_after_save, state.waits_for_export) = (false, false);
                update_state.clear();
                *update_armed = false;
                return false;
            }
            // What changed while it saved is not in the file yet.
            let unsaved = state.finds_unsaved_work(app);
            state.pending_close_after_save = false;
            if !unsaved && app.error().is_none() {
                tidy(app);
                state.allowed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return false;
            }
            state.asking = (std::mem::take(&mut state.waits_for_export) || state.only_curves(app)) && app.error().is_none();
            if !state.asking {
                // Save failed or was cancelled: stay open and disarm any staged update.
                update_state.clear();
                *update_armed = false;
            }
        }
    }
    if ctx.input(|i| i.viewport().close_requested()) && !state.allowed {
        // A bounce still writes files: `is_busy` does not count it.
        if app.exports_after_save() || app.saves_after_export() || app.is_saving_project() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            state.pending_close_after_save = true;
            state.waits_for_export = true;
            state.waits_for_write = app.export_status().write_id.filter(|_| app.saves_after_export());
        } else if app.is_busy() || app.has_disk_write_in_flight() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            update_state.clear();
            *update_armed = false;
            app.set_error(Some("Wait for the current job to finish.".into()));
        } else if state.asking || state.finds_unsaved_work(app) {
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
    let only_curves = state.only_curves(app);
    let what = match app.project_name() {
        Some(project) => format!("Save or discard your changes to {project} before quitting."),
        None if app.has_dirty_beatmap() || app.take_waits() => "Save or discard the current difficulty before quitting.".to_owned(),
        None => "Save or discard unsaved Keysound changes before quitting.".to_owned(),
    } + crate::prompts::recording_waits(app);
    let mut answer = None;
    let spec = crate::chrome::ModalSpec::new("closing", "Quit with unsaved changes?", 460.);
    let mut open = true;
    state.dialog_rect = Some(crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            if !only_curves {
                ui.label(what);
            }
            if let Some(error) = &state.curves_not_saved {
                ui.label(error);
            }
        });
        m.footer(|ui| {
            // Right to left, as the other dialogs: Cancel | Quit without saving | Save.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::primary_button(ui, "Save", true).clicked() {
                    answer = Some("save");
                }
                if crate::chrome::danger_button(ui, "Quit without saving", false, true).clicked() {
                    answer = Some("discard");
                }
                if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                    answer = Some("cancel");
                }
            });
        });
    }));
    if !open {
        answer = Some("cancel");
    }
    match answer {
        Some("discard") => {
            state.asking = false;
            state.pending_close_after_save = false;
            app.drop_project_work();
            tidy(app);
            state.allowed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Save asks its own questions (review, problems); finish closing once save clears dirty state.
        Some("save") => {
            state.asking = false;
            state.pending_close_after_save = true;
            // A project can change while its file is written. That gets the question again.
            state.waits_for_export = app.project_file().is_some();
            app.clear_error();
            // The close writes the volume curves by itself.
            if !only_curves {
                app.save();
            }
        }
        Some(_) => {
            state.asking = false;
            state.pending_close_after_save = false;
            update_state.clear();
            *update_armed = false;
        }
        None => {}
    }
    state.asking
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/closing.rs"]
mod tests;
