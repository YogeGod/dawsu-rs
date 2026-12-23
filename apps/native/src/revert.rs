//! File › Revert mapset to original… and Undo revert (Tauri `dialogs-edit.js`
//! `confirmRevertToOriginal` and `undoMapsetRevert`): puts every .osu file in the mapset folder
//! back the way it was when dawsu! first opened it, after asking, with a backup first.

use dawsu_application::Application;
use eframe::egui::{self, RichText};

/// What the revert takes away and what brings it back: Edit > Undo cannot, File > Undo revert
/// restores the saved files from the pre-revert backup (`undo_mapset_revert`), unsaved edits not.
const LOSS_LINE: &str = "This undoes all changes since then, saved and unsaved, in every difficulty of this mapset. \
     Edit › Undo can't bring them back. File › Undo revert brings back the saved files, not unsaved changes.";

/// What the pre-revert backup keeps: the saved files (`revert_mapset_to_original` drops in-memory
/// edits; `LOSS_LINE` already says so, the dialog says it once).
const BACKUP_LINE: &str = "dawsu! saves a backup of the current saved files first.";

#[derive(Default)]
pub struct Revert {
    legacy_undo: bool,
    /// The snapshot being asked about: its date, its deleted difficulties and which to bring back.
    asking: Option<(String, Vec<(String, bool)>)>,
}

impl Revert {
    /// Reads the snapshot and asks, or says why it cannot.
    pub fn ask(&mut self, app: &mut Application) {
        if let Err(e) = app.begin_preview_revert() {
            app.set_error(Some(e));
        }
    }

    pub fn ask_undo(&mut self, app: &mut Application) {
        if app.undo_maps_only() {
            self.legacy_undo = true;
        } else if let Err(e) = app.begin_undo_mapset_revert() {
            app.set_error(Some(e));
        }
    }
    /// The question for an old backup, which holds maps only.
    #[cfg(test)]
    pub(crate) fn ask_maps_only_for_tests(&mut self) {
        self.legacy_undo = true;
    }
    pub fn modal(&self) -> bool {
        self.legacy_undo || self.asking.is_some()
    }
}

pub fn window(ctx: &egui::Context, app: &mut Application, state: &mut Revert) {
    if state.legacy_undo {
        let mut open = true;
        let mut answer = None;
        let spec = crate::chrome::ModalSpec::new("legacy-undo", "Undo revert", 440.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.label("This older backup restores maps only. Missing samples and ownership records cannot be recovered.");
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::danger_button(ui, "Restore maps only", true, true).clicked() {
                        answer = Some(true);
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        answer = Some(false);
                    }
                });
            });
        });
        if !open || answer.is_some() {
            state.legacy_undo = false;
        }
        if answer == Some(true)
            && let Err(e) = app.begin_undo_mapset_revert()
        {
            app.set_error(Some(e));
        }
        return;
    }
    let Some(view) = app.revert_preview() else {
        state.asking = None;
        return;
    };
    if state.asking.is_none() {
        state.asking = Some((view.snapshot_date.clone(), view.deleted_files.iter().cloned().map(|n| (n, false)).collect()));
    }
    let Some((date, deleted)) = state.asking.as_mut() else { return };
    let p = &crate::theme::palette();
    let mut answer = None;
    let mut open = true;
    let spec = crate::chrome::ModalSpec::new("revert-original", "Revert mapset to original", 520.0);
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            ui.label(format!("Snapshot saved on {date}. Every existing .osu file in this mapset folder goes back to how it was when dawsu! first opened it."));
            ui.label(LOSS_LINE);
            if let Some(view) = app.revert_preview() {
                if view.legacy {
                    ui.label("Legacy snapshot covers maps only.");
                }
                for name in &view.set_aside {
                    ui.label(format!("Set aside {}{name}", if view.active.as_ref() == Some(name) { "(current) " } else { "" }));
                }
                ui.label(format!("Reopen {}", view.reopen.as_deref().unwrap_or("Start")));
            }
            ui.label(RichText::new(BACKUP_LINE).color(p.secondary));
            if !deleted.is_empty() {
                ui.label("Deleted difficulties stay deleted unless you choose to bring them back:");
                for (name, on) in deleted.iter_mut() {
                    ui.checkbox(on, format!("{name} was deleted since then"));
                }
            }
        });
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::danger_button(ui, "Revert mapset", true, true).clicked() {
                    answer = Some(true);
                }
                if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                    answer = Some(false);
                }
            });
        });
    });
    if !open && answer.is_none() {
        answer = Some(false);
    }
    match answer {
        Some(true) => {
            let include: Vec<String> = deleted.iter().filter(|d| d.1).map(|d| d.0.clone()).collect();
            state.asking = None;
            // The backend reopens the difficulty from the reverted file and says what it did.
            if let Err(error) = app.begin_revert_mapset(&include) {
                app.set_error(Some(format!("Revert mapset to original: {error}")));
            }
        }
        Some(false) => {
            state.asking = None;
            app.dismiss_revert_preview();
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dismissed_preview_releases_the_modal() {
        let mut state = Revert { asking: Some(("yesterday".into(), vec![])), ..Default::default() };
        let mut app = Application::headless();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| window(ui.ctx(), &mut app, &mut state));
        out.textures_delta.clear();
        assert!(!state.modal());
    }

    /// The dialog does not say the revert is final while File › Undo revert sits in the menu,
    /// and does not promise unsaved edits back (the pre-revert backup holds the saved files).
    #[test]
    fn the_revert_dialog_points_to_undo_revert_and_names_what_it_restores() {
        assert!(LOSS_LINE.contains("File › Undo revert"), "{LOSS_LINE}");
        assert!(LOSS_LINE.contains("not unsaved changes"), "{LOSS_LINE}");
        assert!(LOSS_LINE.contains("Edit › Undo can't"), "{LOSS_LINE}");
        // The backup holds the saved files only: the dialog must not say nothing is lost.
        assert!(!BACKUP_LINE.contains("nothing is lost"), "{BACKUP_LINE}");
        assert!(BACKUP_LINE.contains("saved files"), "{BACKUP_LINE}");
        // Unsaved changes are named once, in the loss line, not again in the muted line (R-S5 L1).
        assert!(!BACKUP_LINE.contains("unsaved"), "{BACKUP_LINE}");
    }
}
