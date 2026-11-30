//! File › Revert mapset to original… and Undo revert (Tauri `dialogs-edit.js`
//! `confirmRevertToOriginal` and `undoMapsetRevert`): puts every .osu file in the mapset folder
//! back the way it was when dawsu! first opened it, after asking, with a backup first.

use dawsu_application::Application;
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct Revert {
    /// The snapshot being asked about: its date, its deleted difficulties and which to bring back.
    asking: Option<(String, Vec<(String, bool)>)>,
}

impl Revert {
    /// Reads the snapshot and asks, or says why it cannot.
    pub fn ask(&mut self, app: &mut Application) {
        match app.preview_revert_mapset_to_original() {
            Ok(preview) => self.asking = Some((preview.snapshot_date, preview.deleted_files.into_iter().map(|f| (f, false)).collect())),
            Err(error) => app.set_error(Some(format!("Revert mapset to original: {error}"))),
        }
    }

    pub fn modal(&self) -> bool {
        self.asking.is_some()
    }
}

pub fn window(ctx: &egui::Context, app: &mut Application, state: &mut Revert) {
    let Some((date, deleted)) = state.asking.as_mut() else { return };
    let p = &crate::theme::DARK;
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("revert-original")).show(ctx, |ui| {
        ui.set_max_width(520.0);
        ui.heading("Revert mapset to original");
        ui.label(format!("Snapshot saved on {date}. Every existing .osu file in this mapset folder goes back to how it was when dawsu! first opened it."));
        ui.label("This undoes all changes since then, saved and unsaved, in every difficulty of this mapset. Undo can't bring them back.");
        ui.label(RichText::new("dawsu! saves a backup of the current files first, so nothing is lost for good.").color(p.secondary));
        if !deleted.is_empty() {
            ui.label("Deleted difficulties stay deleted unless you choose to bring them back:");
            for (name, on) in deleted.iter_mut() {
                ui.checkbox(on, format!("{name} was deleted since then"));
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                answer = Some(false);
            }
            if ui.button(RichText::new("Revert mapset").strong()).clicked() {
                answer = Some(true);
            }
        });
    });
    match answer {
        Some(true) => {
            let include: Vec<String> = deleted.iter().filter(|d| d.1).map(|d| d.0.clone()).collect();
            state.asking = None;
            match app.revert_mapset_to_original(&include) {
                Ok(count) => app.set_status(format!("Reverted {count} {} to the original.", if count == 1 { "difficulty" } else { "difficulties" })),
                Err(error) => app.set_error(Some(format!("Revert mapset to original: {error}"))),
            }
        }
        Some(false) => state.asking = None,
        None => {}
    }
}
