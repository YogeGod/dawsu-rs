//! Add lane (Tauri `openAddLane` in `editor/lanes.js`, the lane column's Add lane row and Edit ›
//! Add lane…): a sample in the map folder with no lane yet, or a hidden lane, picked from a list
//! and shown as a lane (`show_lane`, one undo step).

use dawsu_application::Application;
use dawsu_foundation::SampleIdentity;
use eframe::egui;
use std::path::PathBuf;

#[derive(Default)]
pub struct AddLane {
    pub open: bool,
    map: PathBuf,
    /// Each candidate lane and its name; the one picked.
    candidates: Vec<(SampleIdentity, String)>,
    picked: usize,
}

impl AddLane {
    /// Reads the candidates for the open map (`lane_add_candidates`).
    pub fn open(&mut self, app: &mut Application) {
        let Some(map) = app.document().map(|d| d.path.clone()) else { return };
        if app.is_busy() {
            return;
        }
        match dawsu_application::presentation::lane_add_candidate_list(app, &map) {
            Ok(list) => *self = AddLane { open: true, map, candidates: list.into_iter().map(|(lane, _, name)| (lane, name)).collect(), picked: 0 },
            Err(error) => app.set_error(Some(error)),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application) {
        if !self.open {
            return;
        }
        // Escape closes an open list first, the window only after (as a select in Tauri's modal).
        let list_open = egui::Popup::is_any_open(ctx);
        let mut open = true;
        let mut add = false;
        egui::Window::new("Add lane").id(egui::Id::unique("add-lane")).open(&mut open).collapsible(false).resizable(false).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| {
            if self.candidates.is_empty() {
                ui.label("No new samples or hidden lanes. Put a WAV, OGG, or MP3 file in the map folder to add a lane.");
                if ui.button("Done").clicked() {
                    self.open = false;
                }
                return;
            }
            ui.horizontal(|ui| {
                ui.label("Sample");
                let shown = self.candidates.get(self.picked).map_or("", |c| c.1.as_str()).to_string();
                egui::ComboBox::from_id_salt("add-lane-sample").selected_text(shown).show_ui(ui, |ui| {
                    for (i, (_, name)) in self.candidates.iter().enumerate() {
                        ui.selectable_value(&mut self.picked, i, name);
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    self.open = false;
                }
                add = ui.add_enabled(!app.is_busy(), egui::Button::new(egui::RichText::new("Add").strong())).clicked();
            });
        });
        if add && let Some((lane, _)) = self.candidates.get(self.picked).cloned() {
            self.open = false;
            if let Err(error) = app.show_lane(&self.map, &lane) {
                app.set_error(Some(error));
            }
        }
        if !open || (!list_open && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
            self.open = false;
        }
    }
}
