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
        let mut open = true;
        let mut add = false;
        let empty = self.candidates.is_empty();
        let spec = crate::chrome::ModalSpec::new("add-lane", "Add lane", 440.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                if self.candidates.is_empty() {
                    ui.label("No new samples or hidden lanes. Put a WAV, OGG, or MP3 file in the map folder to add a lane.");
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label("Sample");
                    let shown = self.candidates.get(self.picked).map_or("", |c| c.1.as_str()).to_string();
                    egui::ComboBox::from_id_salt("add-lane-sample").selected_text(shown).width(300.0).show_ui(ui, |ui| {
                        let query = if self.candidates.len() > 6 {
                            crate::list_filter::chip(ui, "add-lane-sample-filter", "Type to filter samples…")
                        } else {
                            String::new()
                        };
                        let matches = crate::list_filter::filter_indices(&self.candidates, &query, |(_, name)| name.clone());
                        if matches.is_empty() {
                            crate::list_filter::empty_notice(ui, &query);
                        }
                        for i in matches {
                            let name = &self.candidates[i].1;
                            ui.selectable_value(&mut self.picked, i, name);
                        }
                    });
                });
            });
            let mut close_now = false;
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if empty {
                        if crate::chrome::primary_button(ui, "Done", true).clicked() {
                            close_now = true;
                        }
                    } else {
                        if crate::chrome::primary_button(ui, "Add", !app.is_busy()).clicked() {
                            add = true;
                        }
                        if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                            close_now = true;
                        }
                    }
                });
            });
            if close_now {
                m.close();
            }
        });
        if add && let Some((lane, _)) = self.candidates.get(self.picked).cloned() {
            self.open = false;
            if let Err(error) = app.show_lane(&self.map, &lane) {
                app.set_error(Some(error));
            }
        }
        if !open {
            self.open = false;
        }
    }
}
