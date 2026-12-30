//! Shared actions for the ribbon and Drum Map Setup. The application owns the jobs and preview.
use crate::{chrome, controls, theme};
use dawsu_application::{Application, drum_view::DrumView};
use eframe::egui;
use std::path::PathBuf;

#[derive(Default)]
pub(crate) struct Kits {
    saving: bool,
    reviewing: bool,
    name: String,
    #[cfg(test)]
    pub(crate) picked: Option<PathBuf>,
}

impl Kits {
    pub(crate) fn modal(&self) -> bool {
        self.saving || self.reviewing
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context, app: &mut Application, drums: &mut DrumView) {
        app.poll_drum_kit(drums);
        self.reviewing = app.drum_kit_preview().is_some();
        if app.drum_kit_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if let Some(result) = app.take_drum_kit_result() {
            match result {
                Ok(message) => app.set_status(message),
                Err(message) => app.set_error(Some(message)),
            }
        }
    }

    pub(crate) fn menu(&mut self, ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, opened: bool) {
        if opened && !app.drum_kit_busy() {
            app.refresh_drum_kits();
        }
        ui.set_min_width(210.);
        let unavailable = if app.drum_kit_busy() || self.modal() {
            Some("Working on Drum Kits…")
        } else if app.is_busy() || app.is_drum_vst_loading() {
            Some("Wait for the current job to finish.")
        } else if app.default_hitsound_mode() {
            Some("Turn off Default Hitsounding to use kits.")
        } else if app.drum_vst().is_some_and(|v| v.is_enabled()) {
            Some("Render samples and switch to Lane samples.")
        } else {
            None
        };
        let ready = unavailable.is_none();
        if controls::add_enabled(ui, ready, egui::Button::new("Save Drum Kit…")).clicked() {
            self.name.clear();
            self.saving = true;
            ui.close();
        }
        let mut path = None;
        if controls::add_enabled(ui, ready, egui::Button::new("Open Drum Kit file…")).clicked() {
            ui.close();
            path = self.pick(false);
        }
        ui.separator();
        if let Some(reason) = unavailable {
            ui.weak(reason);
        } else if app.drum_kits().is_empty() {
            ui.weak("No saved Drum Kits");
        } else {
            ui.weak("Saved Drum Kits");
            egui::ScrollArea::vertical().max_height(172.).show(ui, |ui| {
                ui.set_max_width(300.);
                for kit in app.drum_kits() {
                    if ui.add(egui::Button::new(&kit.name).truncate()).on_hover_text(&kit.name).clicked() {
                        path = Some(kit.path.clone());
                        ui.close();
                    }
                }
            });
        }
        if let Some(path) = path {
            let result = initialize(app, drums).and_then(|()| app.open_drum_kit(drums, path));
            super::report(app, result);
        }
    }

    #[cfg(test)]
    fn pick(&mut self, _save: bool) -> Option<PathBuf> {
        self.picked.take()
    }

    #[cfg(not(test))]
    fn pick(&mut self, save: bool) -> Option<PathBuf> {
        let dialog = rfd::FileDialog::new().add_filter("Drum Kits", &["dawsukit"]);
        if save {
            let name = self.name.trim().replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
            dialog.set_title("Save Drum Kit").set_file_name(format!("{name}.dawsukit")).save_file()
        } else {
            dialog.set_title("Open Drum Kit").pick_file()
        }
    }

    pub(super) fn dialog(&mut self, ctx: &egui::Context, app: &mut Application, drums: &mut DrumView) {
        if self.saving {
            self.save_dialog(ctx, app, drums);
        } else if let Some(preview) = app.drum_kit_preview() {
            let mut open = true;
            let mut load = false;
            chrome::modal_frame(ctx, chrome::ModalSpec::new("load-drum-kit", "Load Drum Kit", 468.), &mut open, |m| {
                m.body(|ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&preview.name).strong()).truncate()).on_hover_text(&preview.name);
                    let rows = if preview.rows == 1 { "row" } else { "rows" };
                    let samples = if preview.samples == 1 { "sample" } else { "samples" };
                    ui.weak(format!("{} {rows}  ·  {} {samples}", preview.rows, preview.samples));
                    ui.label("Replace the drum rows and keep existing hits. Save the map to keep the kit. Only samples used by hits go into the map folder.");
                    egui::ScrollArea::vertical().max_height((ui.available_height() - 8.).max(60.)).show(ui, |ui| {
                        if !preview.changes.is_empty() {
                            ui.separator();
                            ui.strong("Occupied lanes and proposed changes");
                            for change in &preview.changes {
                                ui.label(change);
                            }
                        }
                        for warning in &preview.warnings {
                            ui.colored_label(theme::palette().warning, warning);
                        }
                    });
                });
                let mut cancel = false;
                m.footer(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        load = chrome::primary_button(ui, "Load kit", !app.drum_kit_busy()).clicked();
                        cancel = chrome::secondary_button(ui, "Cancel", true).clicked();
                    });
                });
                if cancel {
                    m.close();
                }
            });
            if !open {
                app.cancel_drum_kit();
            } else if load {
                let result = app.confirm_drum_kit(drums);
                super::report(app, result);
            }
            self.reviewing = app.drum_kit_preview().is_some();
        }
    }

    fn save_dialog(&mut self, ctx: &egui::Context, app: &mut Application, drums: &mut DrumView) {
        let mut portable = false;
        let mut library = false;
        chrome::modal_frame(ctx, chrome::ModalSpec::new("save-drum-kit", "Save Drum Kit", 444.), &mut self.saving, |m| {
            m.body(|ui| {
                let label = ui.label("Kit name");
                ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY).hint_text("e.g. Studio drums")).labelled_by(label.id);
                ui.weak("Keep the rows, lane assignments, samples and drum defaults. Choose a file to take the kit to another computer.");
            });
            let enabled = !self.name.trim().is_empty() && !app.drum_kit_busy();
            let mut cancel = false;
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    library = chrome::primary_button(ui, "Save to library", enabled).clicked();
                    portable = chrome::secondary_button(ui, "Save to file…", enabled).clicked();
                    cancel = chrome::secondary_button(ui, "Cancel", true).clicked();
                });
            });
            if cancel {
                m.close();
            }
        });
        if library || portable {
            let path = if portable {
                let Some(path) = self.pick(true) else { return };
                Some(path)
            } else {
                None
            };
            let result = initialize(app, drums).and_then(|()| app.save_drum_kit(drums, self.name.trim().to_owned(), path));
            self.saving = result.is_err();
            super::report(app, result);
        }
    }
}

// Kit can also open from Hitsounds before the Drums tab has ever been selected.
fn initialize(app: &mut Application, drums: &mut DrumView) -> Result<(), String> {
    let path = app.document().ok_or("Open a map first.")?.path.clone();
    drums.ensure_initialized(app, &path)
}
