//! Keep the reviewed mapping fixed until the user returns to the editor.
use super::{Application, PackDialog, PackRequest, egui, vst3_pack::PackReview};
use std::sync::mpsc::{self, TryRecvError};

pub(super) struct Review {
    instance: String,
    checking: Option<mpsc::Receiver<Result<PackReview, String>>>,
    ready: Option<PackReview>,
}

impl Review {
    /// Checks `request`'s folder, or with `new_folder` a new one for the pack inside it.
    pub(super) fn begin(app: &Application, request: PackRequest, new_folder: bool) -> Result<Self, String> {
        let instance = app.drum_vst().ok_or("Load a Drum VST3 instrument first.")?.instance_id.clone();
        let (tx, rx) = mpsc::channel();
        let document = app.document().map(|d| d.path.clone());
        std::thread::Builder::new()
            .name("pack-folder-review".into())
            .spawn(move || {
                let library = request.folder.clone();
                let _ = tx.send(if new_folder {
                    PackReview::check_in_library(request, &library, document.as_deref())
                } else {
                    PackReview::check(request, document.as_deref())
                });
            })
            .map_err(|error| format!("Could not check the pack folder. {error}"))?;
        Ok(Self { instance, checking: Some(rx), ready: None })
    }

    pub(super) fn show(mut self, ctx: &egui::Context, app: &mut Application, dialog: &mut PackDialog) {
        let Some(vst) = app.drum_vst().filter(|v| v.instance_id == self.instance) else {
            dialog.error = Some("The instrument changed. Review the kit again.".into());
            return;
        };
        if let Some(rx) = &self.checking {
            match rx.try_recv() {
                Ok(Err(error)) => {
                    dialog.error = Some(error);
                    ctx.request_repaint();
                    return;
                }
                Ok(Ok(review)) => {
                    self.ready = Some(review);
                    self.checking = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
                Err(TryRecvError::Disconnected) => {
                    dialog.error = Some("Could not check the pack folder.".into());
                    return;
                }
            }
        }
        let mut open = true;
        let mut confirm = false;
        let mut back = false;
        let mut other = false;
        let spec = crate::chrome::ModalSpec::new("pack-output-review", "Review hitsound pack", 620.);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                let Some(review) = &self.ready else {
                    ui.spinner();
                    ui.label("Checking destination…");
                    return;
                };
                let request = review.request();
                ui.strong(format!("{} · {}", vst.plugin_name, request.preset_name));
                ui.label(dawsu_foundation::display_path(&request.folder));
                let bytes = dialog.preview_cache.estimated_wav_bytes(&request.files);
                ui.label(format!(
                    "{} files · up to {} · {} replacements",
                    request.files.len(),
                    dawsu_application::osz_budget::format_mb(bytes),
                    review.existing().len()
                ));
                ui.label("Export outside the mapset. No difficulties will change.");
                egui::ScrollArea::vertical().max_height(310.).show(ui, |ui| {
                    for file in &request.files {
                        ui.separator();
                        let action = if review.existing().contains(&file.file_name) { "Replace existing" } else { "Create" };
                        ui.strong(format!("{action} · {}", file.file_name));
                        for (name, layer) in file.names.iter().zip(&file.layers) {
                            ui.label(format!(
                                "{name} · MIDI {} · channel {} · velocity {} · {:+.1} dB",
                                layer.note,
                                layer.channel + 1,
                                layer.velocity,
                                layer.gain_db
                            ));
                        }
                        if file.layers.len() > 1 {
                            ui.label("These instruments share a slot and will be mixed into one WAV.");
                        }
                    }
                });
            });
            m.footer(|ui| {
                let label = if self.ready.as_ref().is_some_and(|r| r.request().replace) { "Replace all" } else { "Export pack" };
                other = crate::chrome::secondary_button(ui, "Other folder…", self.ready.is_some()).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    confirm = crate::chrome::primary_button(ui, label, self.ready.is_some() && !app.sample_preset_job_running()).clicked();
                    back = crate::chrome::secondary_button(ui, "Back", true).clicked();
                });
            });
        });
        if other && let Some(folder) = super::pick_folder() {
            match Self::begin(app, dialog.request(folder), false) {
                Ok(review) => dialog.review = Some(review),
                Err(error) => dialog.error = Some(error),
            }
            ctx.request_repaint();
            return;
        }
        if !open || back {
            ctx.request_repaint();
            return;
        }
        if !confirm {
            dialog.review = Some(self);
            return;
        }
        let review = self.ready.expect("confirm is enabled only after review");
        match app.start_reviewed_vst3_pack(review) {
            Ok(()) => {
                app.cancel_vst3_pack_preview();
                dialog.exporting = true;
            }
            Err(error) => dialog.error = Some(error),
        }
        ctx.request_repaint();
    }
}
