//! Add lane (the lane column's Add lane row and Edit › Add lane…): pick mapset samples or hidden
//! lanes, browse the supplied sounds in Media, or browse for audio files, and add them in one undo step (`show_lanes` / `drop_samples`).

use crate::browser::{Browser, entry_ui};
use dawsu_application::Application;
use dawsu_application::media_pool::{MediaLocation, resolve_location_root};
use dawsu_foundation::SampleIdentity;
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Default)]
pub struct AddLane {
    pub open: bool,
    map: PathBuf,
    /// `document_generation` when the list was read.
    generation: u64,
    /// The hitsound library folder is there.
    library: bool,
    /// Each candidate lane and its display name.
    candidates: Vec<(SampleIdentity, String)>,
    /// Selected candidate indices in `candidates`.
    selected: BTreeSet<usize>,
    /// Filter query when the candidate list is long.
    filter: String,
}

/// Picks one or more sample files via the native multi-file dialog, or the test hook in `#[cfg(test)]`.
fn pick_add_lane_files() -> Vec<PathBuf> {
    #[cfg(test)]
    if let Some(files) = ADD_LANE_FILES_FOR_TEST.with(|p| p.borrow_mut().take()) {
        return files;
    }
    #[cfg(not(test))]
    if let Some(files) = rfd::FileDialog::new().set_title("Add sample files as lanes").add_filter("Sample", &["wav", "ogg", "mp3", "flac"]).pick_files() {
        return files;
    }
    Vec::new()
}

#[cfg(test)]
thread_local! {
    /// Files `pick_add_lane_files` answers in a test.
    pub(crate) static ADD_LANE_FILES_FOR_TEST: std::cell::RefCell<Option<Vec<PathBuf>>> = const { std::cell::RefCell::new(None) };
}

impl AddLane {
    /// Reads the candidates for the open map (`lane_add_candidates`).
    pub fn open(&mut self, app: &mut Application) {
        let Some(map) = app.document().map(|d| d.path.clone()) else { return };
        if app.is_busy() {
            return;
        }
        match dawsu_application::presentation::lane_add_candidate_list(app, &map) {
            Ok(list) => {
                let candidates: Vec<(SampleIdentity, String)> = list.into_iter().map(|(lane, _, name)| (lane, name)).collect();
                let mut selected = BTreeSet::new();
                if !candidates.is_empty() {
                    selected.insert(0);
                }
                let library = resolve_location_root(app, &MediaLocation::HitsoundLibrary).is_ok_and(|root| root.is_dir());
                *self = AddLane { open: true, map, generation: app.document_generation(), library, candidates, selected, filter: String::new() };
            }
            Err(error) => app.set_error(Some(error)),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application, browser: &mut Browser) {
        if !self.open {
            return;
        }
        let mut open = true;
        let mut add = false;
        let mut browse_files = false;
        let mut browse_library = false;
        let mut no_matches = false;
        let empty = self.candidates.is_empty();
        let selected_count = self.selected.len();
        let spec = crate::chrome::ModalSpec::new("add-lane", "Add lane", 460.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                let p = crate::theme::palette();
                browse_library = crate::chrome::secondary_button(ui, "Browse supplied sounds", self.library).clicked();
                let about = if self.library {
                    "Find kicks, snares and other samples in Media. Listen before you add one."
                } else {
                    "No hitsound library folder yet. Use Browse files…, or choose a folder in Media › Hitsound Library."
                };
                ui.label(RichText::new(about).size(11.0).color(p.secondary));
                ui.add_space(8.0);
                if self.candidates.is_empty() {
                    ui.label("No new samples or hidden lanes in the map folder. Use Browse files… to add one or more audio files as lanes.");
                    return;
                }
                let filterable = self.candidates.len() > 6;
                if filterable {
                    let width = ui.available_width();
                    crate::list_filter::field(ui, None, &mut self.filter, "Filter map samples and hidden lanes…", width);
                    ui.add_space(4.0);
                }
                let matches = crate::list_filter::filter_indices(&self.candidates, &self.filter, |(_, name)| name.clone());
                if self.candidates.len() > 1 {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} selected", self.selected.len())).size(11.0).color(p.secondary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::controls::add_enabled(ui, !self.selected.is_empty(), egui::Button::new("Clear").small()).clicked() {
                                self.selected.clear();
                            }
                            if crate::controls::add_enabled(ui, !matches.is_empty(), egui::Button::new("Select all").small()).clicked() {
                                self.selected.extend(matches.iter().copied());
                            }
                        });
                    });
                }
                // A centred dialog would move both Browse buttons under the pointer as the list shrinks.
                no_matches = matches.is_empty();
                egui::ScrollArea::vertical().id_salt("add-lane-candidates").max_height(240.0).auto_shrink([false, !filterable]).show(ui, |ui| {
                    if no_matches {
                        crate::list_filter::empty_notice(ui, &self.filter);
                        if self.library {
                            ui.label(RichText::new("Use Browse supplied sounds to search the library for the same name.").small().color(p.secondary));
                        }
                    }
                    for i in matches {
                        let name = &self.candidates[i].1;
                        let mut checked = self.selected.contains(&i);
                        if ui.checkbox(&mut checked, name).changed() {
                            if checked {
                                self.selected.insert(i);
                            } else {
                                self.selected.remove(&i);
                            }
                        }
                    }
                });
            });
            let mut close_now = false;
            m.footer(|ui| {
                ui.horizontal(|ui| {
                    if crate::chrome::secondary_button(ui, "Browse files…", !app.is_busy())
                        .on_disabled_hover_text("Wait for the current task to finish")
                        .clicked()
                    {
                        browse_files = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if empty {
                            if crate::chrome::secondary_button(ui, "Done", true).clicked() {
                                close_now = true;
                            }
                        } else {
                            // One pick is named: the filter above can hide it.
                            let only = self.selected.first().filter(|_| selected_count == 1).and_then(|&i| self.candidates.get(i));
                            let label = match only {
                                Some((_, name)) => crate::browser_preview::fit(ui, &format!("Add {name}"), &crate::theme::semibold(12.0), 190.0),
                                None if selected_count > 1 => format!("Add ({selected_count})"),
                                None => "Add".to_string(),
                            };
                            let add_disabled_tip = if app.is_busy() { "Wait for the current task to finish" } else { "Select at least one sample to add" };
                            if crate::chrome::primary_button(ui, &label, !app.is_busy() && selected_count > 0)
                                .on_disabled_hover_text(add_disabled_tip)
                                .clicked()
                            {
                                add = true;
                            }
                            if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                                close_now = true;
                            }
                        }
                    });
                });
            });
            if close_now {
                m.close();
            }
        });
        if browse_library {
            self.open = false;
            let search = if no_matches { self.filter.trim() } else { "" };
            entry_ui::browse_library(ctx, app, browser, search);
        } else if (browse_files || add) && app.document_generation() != self.generation {
            self.open = false;
            app.set_error(Some("The difficulty was saved or opened again meanwhile. Open Add lane again.".into()));
        } else if browse_files {
            let files = pick_add_lane_files();
            if !files.is_empty() {
                match app.drop_samples(&self.map, None, &files) {
                    Ok(()) => {
                        let failed_tail = app.status().split_once("Not added:").map(|(_, rest)| rest.to_string()).unwrap_or_default();
                        crate::timeline_dnd::warn_mp3_drops(app, &files, &failed_tail);
                        self.open = false;
                    }
                    Err(error) => app.set_error(Some(error)),
                }
            }
        } else if add {
            let lanes: Vec<SampleIdentity> = self.selected.iter().filter_map(|&i| self.candidates.get(i).map(|(lane, _)| lane.clone())).collect();
            if !lanes.is_empty() {
                self.open = false;
                if let Err(error) = app.show_lanes(&self.map, &lanes) {
                    app.set_error(Some(error));
                }
            }
        }
        if !open {
            self.open = false;
        }
    }
}
