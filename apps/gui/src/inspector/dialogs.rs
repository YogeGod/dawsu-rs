use super::*;

impl Inspector {
    /// True while one of the Inspector's own modals (Bookmark, New difficulty, Merge settings) is open.
    pub fn modal(&self) -> bool {
        self.bookmark_modal.is_some() || self.new_diff_modal.is_some() || self.merge_modal.is_some()
    }

    /// Opens the "Merge settings" modal (Tauri `openMergeSettings`), seeded from the open difficulty's settings.
    pub fn open_merge_settings(&mut self, app: &Application) {
        if app.is_busy() {
            return;
        }
        let Some(doc) = app.document() else { return };
        let value = doc.export_settings().cloned().unwrap_or_default();
        self.merge_modal = Some(MergeSettingsModal { map: doc.path.clone(), value, priority_index: 0, status: String::new(), status_is_error: false });
    }

    pub(super) fn open_bookmark_modal(&mut self, path: PathBuf, time: f64, editing: bool, label: String) {
        self.bookmark_modal = Some(BookmarkModal { path, time, editing, label, focus_needed: true, error: None });
    }

    /// Draws the Inspector's own modals (Add/Rename bookmark, New difficulty, Merge settings).
    pub fn dialogs(&mut self, ctx: &egui::Context, app: &mut Application) {
        self.show_bookmark_modal(ctx, app);
        self.show_new_difficulty_modal(ctx, app);
        self.show_merge_settings_modal(ctx, app);
    }

    fn show_bookmark_modal(&mut self, ctx: &egui::Context, app: &mut Application) {
        if let Some(modal) = self.bookmark_modal.as_ref()
            && app.document().map(|d| &d.path) != Some(&modal.path)
        {
            self.bookmark_modal = None;
        }
        let Some(mut modal) = self.bookmark_modal.take() else { return };
        let title = if modal.editing { "Rename bookmark" } else { "Add bookmark" };
        let action_label = if modal.editing { "Rename" } else { "Add" };
        let busy = app.is_busy() || app.is_stroke_open();
        let mut open = true;
        let (mut submit, mut cancel) = (false, false);
        let spec = crate::chrome::ModalSpec::new("inspector-bookmark", title, 380.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.label(RichText::new(clock(modal.time)).monospace().color(crate::theme::palette().secondary));
                ui.horizontal(|ui| {
                    ui.label("Label");
                    let resp = ui.add(egui::TextEdit::singleline(&mut modal.label).desired_width(ui.available_width()).hint_text("Optional bookmark label"));
                    if modal.focus_needed {
                        resp.request_focus();
                        modal.focus_needed = false;
                    }
                    if !busy && resp.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                        submit = true;
                    }
                });
                if let Some(error) = &modal.error {
                    ui.label(RichText::new(error).color(crate::theme::palette().error));
                }
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::primary_button(ui, action_label, !busy).on_disabled_hover_text("Wait for the current task to finish").clicked() {
                        submit = true;
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if submit {
            if app.document().is_some_and(|d| d.path == modal.path) {
                let label = modal.label.clone();
                let result = if modal.editing { app.rename_bookmark(modal.time, label) } else { app.add_bookmark_at(modal.time, Some(label)) };
                match result {
                    Ok(()) => {
                        let picked = app
                            .document()
                            .and_then(|d| {
                                d.bookmarks()
                                    .iter()
                                    .min_by(|a, b| (a.time.ms() - modal.time).abs().total_cmp(&(b.time.ms() - modal.time).abs()))
                                    .map(|b| b.time.ms())
                            })
                            .unwrap_or(modal.time);
                        self.bookmark_pick = Some((modal.path, picked));
                    }
                    Err(error) => {
                        modal.error = Some(error);
                        modal.focus_needed = true;
                        self.bookmark_modal = Some(modal);
                    }
                }
            }
        } else if open && !cancel {
            self.bookmark_modal = Some(modal);
        }
    }

    fn show_merge_settings_modal(&mut self, ctx: &egui::Context, app: &mut Application) {
        if app.document().is_none() {
            self.merge_modal = None;
        }
        let Some(mut modal) = self.merge_modal.take() else { return };
        let busy = app.is_busy();
        let p = crate::theme::palette();
        let mut open = true;
        let (mut apply, mut cancel, mut load, mut save) = (false, false, false, false);
        let spec = crate::chrome::ModalSpec::new("inspector-merge-settings", "Merge settings", 480.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                if crate::chrome::switch_row(ui, &mut modal.value.pair_samples, "Pair samples by hitsound role", !busy).changed() {
                    modal.priority_index = 0;
                }
                ui.label(
                    RichText::new("Priority chooses the output sample slot. A merge rule can override the priority for its combination.")
                        .size(12.0)
                        .color(p.secondary),
                );
                let len = modal.value.priorities.len();
                if len > 0 {
                    modal.priority_index = modal.priority_index.min(len - 1);
                }
                ui.horizontal(|ui| {
                    let selected_text =
                        modal.value.priorities.get(modal.priority_index).map_or_else(String::new, |slot| format!("{}. {slot}", modal.priority_index + 1));
                    crate::controls::combo("merge-slot-priority").width(220.0).selected_text(selected_text).show_ui(ui, |ui| {
                        for (i, slot) in modal.value.priorities.iter().enumerate() {
                            ui.selectable_value(&mut modal.priority_index, i, format!("{}. {slot}", i + 1));
                        }
                    });
                    let can_up = !busy && modal.priority_index > 0;
                    let can_down = !busy && modal.priority_index + 1 < len;
                    if button(ui, can_up, "Move up")
                        .on_disabled_hover_text(if busy { "Wait for the current task to finish" } else { "Already highest priority" })
                        .clicked()
                        && let Some(next) = move_priority(&mut modal.value.priorities, modal.priority_index, -1)
                    {
                        modal.priority_index = next;
                    }
                    if button(ui, can_down, "Move down")
                        .on_disabled_hover_text(if busy { "Wait for the current task to finish" } else { "Already lowest priority" })
                        .clicked()
                        && let Some(next) = move_priority(&mut modal.value.priorities, modal.priority_index, 1)
                    {
                        modal.priority_index = next;
                    }
                });
                if !modal.status.is_empty() {
                    let color = if modal.status_is_error { p.error } else { p.secondary };
                    ui.label(RichText::new(&modal.status).size(12.0).color(color));
                }
            });
            m.footer(|ui| {
                ui.horizontal(|ui| {
                    if crate::chrome::secondary_button(ui, "Load preset…", !busy).on_disabled_hover_text("Wait for the current task to finish").clicked() {
                        load = true;
                    }
                    if crate::chrome::secondary_button(ui, "Save preset…", !busy).on_disabled_hover_text("Wait for the current task to finish").clicked() {
                        save = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::chrome::primary_button(ui, "Apply", !busy).on_disabled_hover_text("Wait for the current task to finish").clicked() {
                            apply = true;
                        }
                        if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
        });
        if load {
            match pick_merge_preset_file() {
                Ok(Some(loaded)) => {
                    let rules = loaded.rules.len();
                    modal.value = loaded;
                    modal.priority_index = 0;
                    modal.status = format!("Loaded {rules} combination rules.");
                    modal.status_is_error = false;
                }
                Ok(None) => {}
                Err(error) => {
                    modal.status = error;
                    modal.status_is_error = true;
                }
            }
        }
        if save {
            match save_merge_preset_file(&modal.value) {
                Ok(true) => {
                    modal.status = "Preset saved.".into();
                    modal.status_is_error = false;
                }
                Ok(false) => {}
                Err(error) => {
                    modal.status = error;
                    modal.status_is_error = true;
                }
            }
        }
        if apply {
            if !app.document().is_some_and(|d| d.path == modal.map) {
                app.set_error(Some("The open difficulty changed. Reopen Merge settings to try again.".into()));
            } else if let Err(error) = app.set_export_settings(modal.value) {
                app.set_error(Some(error));
            }
        } else if open && !cancel {
            self.merge_modal = Some(modal);
        }
    }
}

fn pick_merge_preset_file() -> Result<Option<ExportSettings>, String> {
    rfd::FileDialog::new()
        .set_title("Load merge preset")
        .add_filter("Merge preset", &["json"])
        .pick_file()
        .map(|path| ExportSettings::read_file(&path))
        .transpose()
}

fn save_merge_preset_file(value: &ExportSettings) -> Result<bool, String> {
    use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome};
    let bytes = value.checked_bytes()?;
    let Some(mut path) =
        rfd::FileDialog::new().set_title("Save merge preset").add_filter("Merge preset", &["json"]).set_file_name("hitsound-merge.json").save_file()
    else {
        return Ok(false);
    };
    if path.extension().is_none() {
        path.set_extension("json");
    }
    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) {
        return Err("Choose a .json file for the merge preset.".into());
    }
    match std::fs::read(&path) {
        Ok(expected) => {
            let backups = BackupPolicy::new(dawsu_application::data_folder().join("backups"), 5);
            match safe_write::replace(&path, &expected, &bytes, &backups).map_err(|error| error.to_string())? {
                WriteOutcome::Saved { .. } => {}
                WriteOutcome::ChangedOnDisk => return Err("The preset file changed while saving. Choose a new file or try again.".into()),
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            safe_write::create(&path, &bytes).map_err(|error| error.to_string())?;
        }
        Err(error) => return Err(error.to_string()),
    }
    Ok(true)
}
