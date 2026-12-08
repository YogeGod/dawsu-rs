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

// Declared here, not in lib.rs, so the Drum Map Setup files stay together.
#[path = "vst3_pack_dialog.rs"]
pub(crate) mod vst3_pack_dialog;

/// Hover text of a button that waits for the running preset job.
const WAIT_FOR_JOB: &str = "Wait for the current sample preset job to finish";

/// Session state of the section.
#[derive(Default)]
pub struct PresetsUi {
    /// The list was asked for since the window opened.
    refreshed: bool,
    selected: Option<String>,
    /// The name field of Save samples as preset…, when shown.
    save_name: Option<String>,
    /// The name field was just shown and takes keyboard focus on its first frame.
    focus_name: bool,
    /// The name field had keyboard focus at the end of the last frame. egui drops a widget's
    /// focus on Escape before the frame's widgets run, so `has_focus` alone cannot see it.
    name_had_focus: bool,
    /// The preset waiting for the user to confirm Delete.
    confirm_delete: Option<String>,
    /// The last job's outcome, shown under the list.
    pub status: Option<Result<String, String>>,
    /// The preset whose samples Drum Map Setup's Save puts in the file ("Include samples from
    /// preset"); `None` saves the drum map without samples.
    pub export_samples: Option<String>,
    fitting: Option<((u64, ViewStateToken), Vec<SamplePresetItem>)>,
    /// "Make hitsound pack from kit", open while a Drum VST3 kit is saved as a preset.
    pub pack: Option<vst3_pack_dialog::PackDialog>,
}

impl PresetsUi {
    /// The window closed: list again next time it opens.
    pub fn reset(&mut self) {
        self.refreshed = false;
        self.save_name = None;
        self.focus_name = false;
        self.name_had_focus = false;
        self.confirm_delete = None;
        self.fitting = None;
        self.status = None;
        self.pack = None;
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

pub(crate) fn send(app: &mut Application, drums: &mut DrumView, state: &mut PresetsUi, action: PresetAction) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    if let Err(error) = drums.apply_action_and_sync(app, &map, DrumMapAction::Preset(action)) {
        state.status = Some(Err(error));
    } else {
        state.status = None;
    }
}

/// The presets that fit the active drum map, listed again only when the map or the app changed.
/// A chosen preset that no longer fits is let go.
fn fitting(app: &Application, drums: &DrumView, state: &mut PresetsUi) -> Vec<SamplePresetItem> {
    let key = (drums.revision(), app.view_state_token());
    if state.fitting.as_ref().is_none_or(|(k, _)| *k != key) {
        state.fitting = Some((key, drums.fitting_sample_presets(app)));
    }
    let fitting = state.fitting.as_ref().map(|(_, items)| items.clone()).unwrap_or_default();
    for chosen in [&mut state.selected, &mut state.export_samples] {
        if chosen.as_ref().is_some_and(|id| !fitting.iter().any(|item| &item.id == id)) {
            *chosen = None;
        }
    }
    fitting
}

/// "Include samples from preset": the preset whose samples Drum Map Setup's Save puts in the file.
pub fn export_samples_picker(ui: &mut egui::Ui, app: &Application, drums: &DrumView, state: &mut PresetsUi) {
    let p = crate::theme::palette();
    let fitting = fitting(app, drums, state);
    ui.label(RichText::new("Include samples from preset").size(11.0).color(p.muted));
    let chosen = state.export_samples.as_ref().and_then(|id| fitting.iter().find(|item| &item.id == id));
    egui::ComboBox::from_id_salt("drum-setup-export-samples")
        .selected_text(chosen.map_or("No samples", |item| item.name.as_str()))
        .width(170.0)
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut state.export_samples, None, "No samples");
            for item in &fitting {
                ui.selectable_value(&mut state.export_samples, Some(item.id.clone()), &item.name);
            }
        });
}

pub fn presets_section(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, state: &mut PresetsUi) {
    let p = crate::theme::palette();
    let running = app.sample_preset_job_running();
    if !state.refreshed && !running {
        let map = app.document().map(|d| d.path.clone());
        state.refreshed = map.is_some_and(|map| drums.apply_action_and_sync(app, &map, DrumMapAction::Preset(PresetAction::Refresh)).is_ok());
    }
    if let Some(result) = app.take_sample_preset_result() {
        state.status = Some(result);
    }
    let fitting = fitting(app, drums, state);

    ui.label(RichText::new("Sample presets").size(12.5).color(p.secondary).strong());
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("drum-setup-sample-presets").max_height(92.0).auto_shrink([false, true]).show(ui, |ui| {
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
        let pick_first = if running { WAIT_FOR_JOB } else { "Pick a sample preset first" };
        let apply = crate::drum_setup::sidebar_btn(ui, "Apply", 68.0, chosen.is_some(), false)
            .on_hover_text("Use the preset's samples on this map's drum rows (one Undo step)")
            .on_disabled_hover_text(pick_first);
        if apply.clicked()
            && let Some(id) = chosen.clone()
        {
            send(app, drums, state, PresetAction::Apply { id });
        }
        let delete = crate::drum_setup::sidebar_btn(ui, "Delete", 68.0, chosen.is_some(), true);
        if delete.on_hover_text("Delete the selected sample preset").on_disabled_hover_text(pick_first).clicked() {
            state.confirm_delete = chosen.clone();
        }
    });
    ui.label(RichText::new("Only share samples you made or may share.").size(10.5).color(p.muted));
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
            let kit = app.drum_vst().is_some();
            let hover = if kit {
                "Pick the osu! sound each instrument of the loaded Drum VST3 becomes, then render them into a hitsound pack and a sample preset"
            } else {
                "Keep this map's own samples as a sample preset (osu! default sounds are left out)"
            };
            if crate::drum_setup::sidebar_btn(ui, "Save samples as preset…", 178.0, !running, false)
                .on_hover_text(hover)
                .on_disabled_hover_text(WAIT_FOR_JOB)
                .clicked()
            {
                if let Some((name, rows)) = app.vst3_pack_rows(drums).filter(|_| kit) {
                    state.pack = Some(vst3_pack_dialog::PackDialog::new(&name, rows));
                } else {
                    state.save_name = Some(String::new());
                    state.focus_name = true;
                }
            }
        }
        Some(name) => {
            let id = ui.make_persistent_id("drum-setup-preset-name");
            // Escape in the field cancels, as Cancel does. Consumed before the field takes the key,
            // so the Drum Map Setup window stays open.
            let escape = (state.name_had_focus || ui.memory(|m| m.has_focus(id))) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let field = ui.add(egui::TextEdit::singleline(name).id(id).hint_text("Preset name").desired_width(178.0));
            if std::mem::take(&mut state.focus_name) {
                field.request_focus();
            }
            state.name_had_focus = field.has_focus();
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let name = name.trim().to_owned();
            let mut save = false;
            ui.horizontal(|ui| {
                let why = if running { WAIT_FOR_JOB } else { "Type a preset name first" };
                save = crate::drum_setup::sidebar_btn(ui, "Save", 68.0, !running && !name.is_empty(), false).on_disabled_hover_text(why).clicked();
                if crate::drum_setup::sidebar_btn(ui, "Cancel", 68.0, true, false).clicked() || escape {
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

/// Draws "Make hitsound pack from kit" above Drum Map Setup's own modal so it sits on top.
pub fn show_pack_dialog(ctx: &egui::Context, app: &mut Application, drums: &DrumView, state: &mut PresetsUi) {
    if let Some(status) = vst3_pack_dialog::show(ctx, app, drums, &mut state.pack) {
        state.status = Some(status);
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
