//! Sound sets (MAP.md W5-1): Place sound set…, Save selection as sound set…, Sound set placement…,
//! and pending library-update prompts, directly over `Application`'s sound-set API.

use dawsu_application::{Application, PlacementView, SaveSetError, SoundSetLibrary, view::SceneSnapshot};
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct SoundSets {
    place_open: bool,
    save_open: bool,
    placement_id: Option<u64>,
    search: String,
    save_name: String,
    error: Option<String>,
    library: Option<SoundSetLibrary>,
    placement: Option<PlacementView>,
}

impl SoundSets {
    pub fn modal(&self) -> bool {
        self.place_open || self.save_open || self.placement_id.is_some()
    }

    pub fn open_place(&mut self, app: &Application) {
        self.place_open = true;
        self.error = None;
        self.refresh_library(app);
    }

    pub fn open_save(&mut self) {
        self.save_open = true;
        self.error = None;
    }

    pub fn open_placement(&mut self, app: &Application, scene: Option<&SceneSnapshot>) {
        self.error = None;
        let Some(id) = scene.and_then(|s| s.placement) else {
            crate::toasts::show(crate::toasts::Input {
                tone: "info",
                title: "Sound set placement".into(),
                body: "Select hits from a placed sound set first.".into(),
                ..Default::default()
            });
            return;
        };
        match app.sound_set_placement(id) {
            Ok(view) => {
                self.placement_id = Some(id);
                self.placement = Some(view);
            }
            Err(error) => {
                crate::toasts::show(crate::toasts::Input { tone: "error", title: "Sound set placement".into(), body: error, ..Default::default() });
            }
        }
    }

    fn refresh_library(&mut self, app: &Application) {
        match app.sound_set_library() {
            Ok(lib) => {
                self.library = Some(lib);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }
}

pub fn show(ctx: &egui::Context, app: &mut Application, state: &mut SoundSets) {
    let map = app.document().map(|d| d.path.clone());

    if state.place_open {
        let mut open = true;
        egui::Window::new("Place sound set").collapsible(false).resizable(true).default_width(440.0).open(&mut open).show(ctx, |ui| {
            let p = crate::theme::palette();
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut state.search).hint_text("Filter sound sets…").desired_width(240.0));
                if ui.button("Refresh").clicked() {
                    state.refresh_library(app);
                }
                if ui.button("From file…").clicked()
                    && let Some(map_path) = map.as_ref()
                    && let Some(file) = rfd::FileDialog::new().set_title("Place sound set file").add_filter("Sound set", &["dawsuset"]).pick_file()
                {
                    match app.place_sound_set_file(map_path, &file) {
                        Ok(()) => {
                            crate::toasts::show(crate::toasts::Input { tone: "success", title: "Sound set placed".into(), body: "Press Ctrl+Z to undo.".into(), ..Default::default() });
                            state.place_open = false;
                        }
                        Err(error) => state.error = Some(error),
                    }
                }
            });
            if let Some(err) = &state.error {
                ui.label(RichText::new(err).color(p.error));
            }
            if let Some(lib) = state.library.clone() {
                if !lib.configured {
                    ui.label(RichText::new("No hitsound library folder configured. Set one in Preferences › Folders, or use From file…").color(p.secondary));
                } else {
                    if lib.reading {
                        ui.label(RichText::new("Reading library sets…").color(p.secondary).small());
                    }
                    let q = state.search.trim().to_lowercase();
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        let mut shown = 0usize;
                        for set in &lib.sets {
                            if !q.is_empty() && !set.name.to_lowercase().contains(&q) {
                                continue;
                            }
                            shown += 1;
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&set.name).strong());
                                ui.label(RichText::new(format!("{} sounds", set.sounds)).color(p.secondary).small());
                                if set.in_map {
                                    ui.label(RichText::new("in map").color(p.accent).small());
                                }
                                if set.duplicate {
                                    ui.label(RichText::new("duplicate id").color(p.warning).small());
                                }
                                if set.missing {
                                    ui.label(RichText::new("missing file").color(p.error).small());
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let can_place = map.is_some() && !set.duplicate && !set.missing;
                                    if ui.add_enabled(can_place, egui::Button::new("Place").small()).clicked()
                                        && let Some(map_path) = map.as_ref()
                                    {
                                        match app.place_library_sound_set(map_path, &set.id) {
                                            Ok(()) => {
                                                crate::toasts::show(crate::toasts::Input { tone: "success", title: format!("Placed {}", set.name), body: "Press Ctrl+Z to undo.".into(), ..Default::default() });
                                                state.place_open = false;
                                            }
                                            Err(error) => state.error = Some(error),
                                        }
                                    }
                                });
                            });
                        }
                        if shown == 0 {
                            ui.label(RichText::new("No matching sound sets.").color(p.secondary));
                        }
                    });
                }
            }
        });
        if !open {
            state.place_open = false;
        }
    }

    if state.save_open {
        let mut open = true;
        egui::Window::new("Save selection as sound set").collapsible(false).resizable(false).default_width(360.0).open(&mut open).show(ctx, |ui| {
            let p = crate::theme::palette();
            ui.label("Name");
            let enter = ui.add(egui::TextEdit::singleline(&mut state.save_name).hint_text("e.g. Heavy Chorus Kick+Snare").desired_width(f32::INFINITY)).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if let Some(err) = &state.error {
                ui.label(RichText::new(err).color(p.error));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let can_save = map.is_some() && !state.save_name.trim().is_empty();
                if (ui.add_enabled(can_save, egui::Button::new("Save")).clicked() || (enter && can_save))
                    && let Some(map_path) = map.as_ref()
                {
                    let name = state.save_name.trim().to_string();
                    match app.save_sound_set_from_selection(map_path, &name) {
                        Ok(()) => {
                            crate::toasts::show(crate::toasts::Input { tone: "success", title: format!("Saved sound set \"{name}\""), ..Default::default() });
                            state.save_name.clear();
                            state.save_open = false;
                        }
                        Err(SaveSetError::NameTaken(msg) | SaveSetError::Refused(msg)) => state.error = Some(msg),
                    }
                }
                if ui.button("Cancel").clicked() {
                    state.save_open = false;
                }
            });
        });
        if !open {
            state.save_open = false;
        }
    }

    if let Some(id) = state.placement_id {
        let mut open = true;
        let mut close_now = false;
        egui::Window::new("Sound set placement").collapsible(false).resizable(false).default_width(360.0).open(&mut open).show(ctx, |ui| {
            let p = crate::theme::palette();
            if let Some(view) = state.placement.clone() {
                ui.label(RichText::new(view.name.as_deref().unwrap_or(&view.set_id)).strong());
                ui.label(RichText::new(format!("{} sounds · {} edited", view.sounds, view.edited)).color(p.secondary).small());
                if let Some(reason) = &view.frozen {
                    ui.label(RichText::new(reason).color(p.warning).small());
                } else {
                    let mut gain = view.gain;
                    ui.horizontal(|ui| {
                        ui.label("Volume");
                        if ui.add(egui::Slider::new(&mut gain, 5..=100).suffix("%")).changed() {
                            match app.set_sound_set_placement_gain(id, gain) {
                                Ok(()) => state.placement = app.sound_set_placement(id).ok(),
                                Err(error) => state.error = Some(error),
                            }
                        }
                    });
                }
                if let Some(err) = &state.error {
                    ui.label(RichText::new(err).color(p.error));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if view.newer && ui.button("Update from library").clicked() {
                        match app.update_sound_set(&view.set_id) {
                            Ok(()) => {
                                crate::toasts::show(crate::toasts::Input { tone: "success", title: "Sound set updated".into(), ..Default::default() });
                                state.placement = app.sound_set_placement(id).ok();
                            }
                            Err(error) => state.error = Some(error),
                        }
                    }
                    if ui.button("Reset").clicked() {
                        match app.reset_sound_set_placement(id) {
                            Ok(()) => state.placement = app.sound_set_placement(id).ok(),
                            Err(error) => state.error = Some(error),
                        }
                    }
                    if ui.button("Unlink").clicked() {
                        match app.unlink_sound_set_placement(id) {
                            Ok(()) => {
                                crate::toasts::show(crate::toasts::Input { tone: "info", title: "Sound set unlinked".into(), ..Default::default() });
                                close_now = true;
                            }
                            Err(error) => state.error = Some(error),
                        }
                    }
                });
            }
        });
        if !open || close_now {
            state.placement_id = None;
            state.placement = None;
        }
    }

    // Pending sound-set library update prompts from the backend.
    if let Some(prompt) = app.sound_set_prompts().first().cloned() {
        egui::Window::new("Sound set updated in library").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(format!("\"{}\" changed in your hitsound library ({} placements in this map).", prompt.name, prompt.placements));
            if prompt.edited_keep_files > 0 {
                ui.label(RichText::new(format!("{} hand-edited sounds keep their old files.", prompt.edited_keep_files)).weak().small());
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Update placements").clicked()
                    && let Err(error) = app.answer_sound_set_prompt(&prompt.set_id, true)
                {
                    crate::toasts::show(crate::toasts::Input { tone: "error", title: "Sound set update failed".into(), body: error, ..Default::default() });
                }
                if ui.button("Keep current").clicked()
                    && let Err(error) = app.answer_sound_set_prompt(&prompt.set_id, false)
                {
                    crate::toasts::show(crate::toasts::Input { tone: "error", title: "Sound set prompt failed".into(), body: error, ..Default::default() });
                }
            });
        });
    }
}
