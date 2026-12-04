//! The "Sample presets" section of Drum Map Setup (issue #129): the presets that fit the active
//! drum map, with Apply, Save samples as preset… and Delete. Every file read and write runs on the
//! application's preset worker; this module only draws and sends actions.

use crate::drums::report;
use dawsu_application::{
    Application, ViewStateToken,
    drum_view::{DrumMapAction, DrumView},
    drum_view_presets::{PresetAction, SamplePresetItem},
};
use eframe::egui::{self, RichText};

/// Session state of the section.
#[derive(Default)]
pub struct PresetsUi {
    /// The list was asked for since the window opened.
    refreshed: bool,
    selected: Option<String>,
    /// The name field of Save samples as preset…, when shown.
    save_name: Option<String>,
    /// The preset waiting for the user to confirm Delete.
    confirm_delete: Option<String>,
    /// The last job's outcome, shown under the list.
    pub status: Option<Result<String, String>>,
    fitting: Option<((u64, ViewStateToken), Vec<SamplePresetItem>)>,
}

impl PresetsUi {
    /// The window closed: list again next time it opens.
    pub fn reset(&mut self) {
        self.refreshed = false;
        self.save_name = None;
        self.confirm_delete = None;
        self.fitting = None;
        self.status = None;
    }
}

/// Takes in a drum file the worker finished reading (Drums panel Import or Drum Map Setup Load).
/// Runs every frame, open window or not, so a finished import is never stranded.
pub fn poll_import(app: &mut Application, drums: &mut DrumView) {
    if let Some(result) = drums.finish_import(app) {
        report(app, result);
    }
}

/// `1.2 MB`, `340 KB`.
pub(crate) fn size_label(bytes: u64) -> String {
    if bytes == 0 {
        "0 KB".into()
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

fn send(app: &mut Application, drums: &mut DrumView, state: &mut PresetsUi, action: PresetAction) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    if let Err(error) = drums.apply_action_and_sync(app, &map, DrumMapAction::Preset(action)) {
        state.status = Some(Err(error));
    } else {
        state.status = None;
    }
}

pub fn presets_section(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, state: &mut PresetsUi) {
    let p = crate::theme::palette();
    let running = app.sample_preset_job_running();
    if !state.refreshed && !running {
        let map = app.document().map(|d| d.path.clone());
        state.refreshed = map.is_some_and(|map| {
            drums.apply_action_and_sync(app, &map, DrumMapAction::Preset(PresetAction::Refresh)).is_ok()
        });
    }
    if let Some(result) = app.take_sample_preset_result() {
        state.status = Some(result);
    }
    let key = (drums.revision(), app.view_state_token());
    if state.fitting.as_ref().is_none_or(|(k, _)| *k != key) {
        state.fitting = Some((key, drums.fitting_sample_presets(app)));
    }
    let fitting = state.fitting.as_ref().map(|(_, items)| items.clone()).unwrap_or_default();
    if state.selected.as_ref().is_some_and(|id| !fitting.iter().any(|item| &item.id == id)) {
        state.selected = None;
    }

    ui.label(RichText::new("Sample presets").size(12.5).color(p.secondary).strong());
    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .id_salt("drum-setup-sample-presets")
        .max_height(92.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if fitting.is_empty() {
                ui.label(RichText::new("No sample presets for this drum map.").size(11.0).color(p.muted));
            }
            for item in &fitting {
                let on = state.selected.as_deref() == Some(item.id.as_str());
                let label = format!("{} ({})", item.name, size_label(item.size_bytes));
                if ui.selectable_label(on, RichText::new(label).size(11.5)).clicked() {
                    state.selected = Some(item.id.clone());
                    state.confirm_delete = None;
                }
            }
        });

    let chosen = state.selected.clone().filter(|_| !running);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let apply = crate::drum_setup::sidebar_btn(ui, "Apply", 68.0, chosen.is_some(), false)
            .on_hover_text("Use the preset's samples on this map's drum rows (one Undo step)");
        if apply.clicked()
            && let Some(id) = chosen.clone()
        {
            send(app, drums, state, PresetAction::Apply { id });
        }
        let delete = crate::drum_setup::sidebar_btn(ui, "Delete", 68.0, chosen.is_some(), true);
        if delete.on_hover_text("Delete the selected sample preset").clicked() {
            state.confirm_delete = chosen.clone();
        }
    });
    let export = crate::drum_setup::sidebar_btn(ui, "Save map with these samples…", 178.0, chosen.is_some(), false)
        .on_hover_text("Save this drum map as a .dawsudrum file that carries the selected preset's samples");
    if export.clicked()
        && let Some(id) = chosen.clone()
    {
        let name = drums.active_map_name(app).unwrap_or_else(|| "Drum map".into());
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Save drum map with samples")
            .set_file_name(format!("{name}.dawsudrum"))
            .add_filter("dawsu! drum map", &["dawsudrum"])
            .save_file()
        {
            // Read, written and checked on the worker; the status line shows the outcome.
            send(app, drums, state, PresetAction::Export { id, path });
        }
    }
    ui.label(
        RichText::new("Only share samples you made or may share.").size(10.5).color(p.muted),
    );
    if let Some(id) = state.confirm_delete.clone() {
        let name = fitting.iter().find(|item| item.id == id).map_or("this preset", |item| item.name.as_str());
        ui.label(RichText::new(format!("Delete \"{name}\"?")).size(11.5));
        ui.horizontal(|ui| {
            if crate::drum_setup::sidebar_btn(ui, "Yes, delete", 84.0, !running, true).clicked() {
                state.confirm_delete = None;
                send(app, drums, state, PresetAction::Delete { id });
            }
            if crate::drum_setup::sidebar_btn(ui, "Cancel", 68.0, true, false).clicked() {
                state.confirm_delete = None;
            }
        });
    }

    match state.save_name.as_mut() {
        None => {
            if crate::drum_setup::sidebar_btn(ui, "Save samples as preset…", 178.0, !running, false)
                .on_hover_text("Keep this map's own samples as a sample preset (osu! default sounds are left out)")
                .clicked()
            {
                state.save_name = Some(String::new());
            }
        }
        Some(name) => {
            let field = ui.add(egui::TextEdit::singleline(name).hint_text("Preset name").desired_width(178.0));
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let name = name.trim().to_owned();
            let mut save = false;
            ui.horizontal(|ui| {
                save = crate::drum_setup::sidebar_btn(ui, "Save", 68.0, !running && !name.is_empty(), false).clicked();
                if crate::drum_setup::sidebar_btn(ui, "Cancel", 68.0, true, false).clicked() {
                    state.save_name = None;
                }
            });
            if (save || enter) && !running && !name.is_empty() {
                state.save_name = None;
                send(app, drums, state, PresetAction::SaveAs { name });
            }
        }
    }

    if running {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(12.0));
            ui.label(RichText::new("Working…").size(11.0).color(p.muted));
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    } else if let Some(status) = &state.status {
        let (text, color) = match status {
            Ok(text) => (text.as_str(), p.secondary),
            Err(text) => (text.as_str(), p.error),
        };
        ui.add(egui::Label::new(RichText::new(text).size(11.0).color(color)).wrap());
    }
}

#[cfg(test)]
mod tests {
    use super::size_label;

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size_label(0), "0 KB");
        assert_eq!(size_label(1), "1 KB");
        assert_eq!(size_label(1500), "2 KB");
        assert_eq!(size_label(5 * 1024 * 1024 + 200_000), "5.2 MB");
    }
}
