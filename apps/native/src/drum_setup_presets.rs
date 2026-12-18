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
    /// The preset or Hitsound Pack whose samples Drum Map Setup's Save puts in the file ("Include
    /// samples from preset / pack") and that Load applies directly to the active drum map.
    pub export_samples: Option<String>,
    /// Last active drum map name for which a matching Hitsound Pack was auto-selected.
    last_auto_map: Option<String>,
    fitting: Option<((u64, ViewStateToken), Vec<SamplePresetItem>)>,
}

impl PresetsUi {
    /// The window closed: list again next time it opens.
    pub fn reset(&mut self) {
        self.refreshed = false;
        self.save_name = None;
        self.focus_name = false;
        self.name_had_focus = false;
        self.confirm_delete = None;
        self.last_auto_map = None;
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
    // Auto-select the matching Hitsound Pack when switching to a drum map with the same name
    // (e.g. `midorijeon [BASIC] Metal Expanded`).
    let active_map = drums.active_map_name(app);
    if active_map != state.last_auto_map {
        state.last_auto_map = active_map.clone();
        if let Some(map_name) = active_map.as_deref()
            && let Some(matched) = fitting.iter().find(|item| dawsu_application::hitsound_pack_presets::pack_matches_drum_map_name(&item.name, map_name))
        {
            state.export_samples = Some(matched.id.clone());
            state.selected = Some(matched.id.clone());
        }
    }
    fitting
}

fn preset_display_label(item: &SamplePresetItem) -> String {
    if dawsu_application::hitsound_pack_presets::is_pack_preset_id(&item.id) { format!("[Pack] {}", item.name) } else { item.name.clone() }
}

/// "Include samples from preset / pack": choose a saved sample preset or matching Hitsound Pack
/// for Save/Export AND load its samples directly onto the active drum map with one click.
pub fn export_samples_picker(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, state: &mut PresetsUi) {
    let p = crate::theme::palette();
    let running = app.sample_preset_job_running();
    let fitting = fitting(app, drums, state);
    ui.label(RichText::new("Include samples from preset").size(11.0).color(p.muted))
        .on_hover_text("Choose a hitsound pack or saved sample preset to bundle when saving or load onto this drum map");
    let chosen = state.export_samples.as_ref().and_then(|id| fitting.iter().find(|item| &item.id == id)).cloned();
    let selected_text = chosen.as_ref().map_or_else(|| "No samples".to_string(), preset_display_label);
    let mut load_now: Option<String> = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        egui::ComboBox::from_id_salt("drum-setup-export-samples").selected_text(selected_text).width(164.0).truncate().show_ui(ui, |ui| {
            ui.selectable_value(&mut state.export_samples, None, "No samples");
            let packs: Vec<&SamplePresetItem> = fitting.iter().filter(|i| dawsu_application::hitsound_pack_presets::is_pack_preset_id(&i.id)).collect();
            let saved: Vec<&SamplePresetItem> = fitting.iter().filter(|i| !dawsu_application::hitsound_pack_presets::is_pack_preset_id(&i.id)).collect();
            if !packs.is_empty() {
                ui.label(RichText::new("Hitsound packs").size(10.0).color(p.muted));
                for item in &packs {
                    if ui.selectable_value(&mut state.export_samples, Some(item.id.clone()), preset_display_label(item)).clicked() {
                        state.selected = Some(item.id.clone());
                    }
                }
            }
            if !saved.is_empty() {
                if !packs.is_empty() {
                    ui.label(RichText::new("Saved presets").size(10.0).color(p.muted));
                }
                for item in saved {
                    if ui.selectable_value(&mut state.export_samples, Some(item.id.clone()), &item.name).clicked() {
                        state.selected = Some(item.id.clone());
                    }
                }
            }
        });
        let can_load = chosen.is_some() && !running;
        let load_btn = crate::drum_setup::sidebar_btn(ui, "Load", 56.0, can_load, false)
            .on_hover_text("Load this pack or preset's samples onto the active drum map's osu! lanes (one Undo step)")
            .on_disabled_hover_text(if running { WAIT_FOR_JOB } else { "Pick a hitsound pack or sample preset first" });
        if load_btn.clicked()
            && let Some(item) = chosen
        {
            load_now = Some(item.id);
        }
    });
    if let Some(id) = load_now {
        send(app, drums, state, PresetAction::Apply { id });
    }
}

pub fn presets_section(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, state: &mut PresetsUi, pack: &mut Option<vst3_pack_dialog::PackDialog>) {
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

    ui.label(RichText::new("Sample presets").size(12.5).color(p.secondary).strong())
        .on_hover_text("Saved sample presets and matching Hitsound Packs for this drum map");
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("drum-setup-sample-presets").max_height(92.0).auto_shrink([false, true]).show(ui, |ui| {
        if fitting.is_empty() {
            ui.label(RichText::new("No sample presets or hitsound packs fit this drum map.").size(11.0).color(p.muted));
        }
        for item in &fitting {
            let on = state.selected.as_deref() == Some(item.id.as_str());
            let label = format!("{} ({})", preset_display_label(item), size_label(item.size_bytes));
            if ui.selectable_label(on, RichText::new(label).size(11.5)).clicked() {
                state.selected = Some(item.id.clone());
                state.export_samples = Some(item.id.clone());
                state.confirm_delete = None;
            }
        }
    });

    let chosen = state.selected.clone().filter(|_| !running);
    let chosen_is_pack = chosen.as_deref().is_some_and(dawsu_application::hitsound_pack_presets::is_pack_preset_id);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let pick_first = if running { WAIT_FOR_JOB } else { "Pick a sample preset or hitsound pack first" };
        let apply = crate::drum_setup::sidebar_btn(ui, "Apply", 68.0, chosen.is_some(), false)
            .on_hover_text("Load the selected preset or hitsound pack's samples onto this map's drum rows (one Undo step)")
            .on_disabled_hover_text(pick_first);
        if apply.clicked()
            && let Some(id) = chosen.clone()
        {
            send(app, drums, state, PresetAction::Apply { id });
        }
        let delete = crate::drum_setup::sidebar_btn(ui, "Delete", 68.0, chosen.is_some() && !chosen_is_pack, true);
        let delete_disabled_tip = if chosen_is_pack { "Hitsound packs live in your Sample Library and cannot be deleted here" } else { pick_first };
        if delete.on_hover_text("Delete the selected sample preset").on_disabled_hover_text(delete_disabled_tip).clicked() {
            state.confirm_delete = chosen.clone();
        }
    });
    ui.label(RichText::new("Only share samples you made or may share.").size(10.5).color(p.muted));
    if let Some(id) = state.confirm_delete.clone() {
        let name = fitting.iter().find(|item| item.id == id).map_or("this preset", |item| item.name.as_str());
        ui.label(RichText::new(format!("Delete \"{name}\"?")).size(11.5));
        ui.horizontal(|ui| {
            if crate::drum_setup::sidebar_btn(ui, "Yes, delete", 84.0, !running, true).on_disabled_hover_text(WAIT_FOR_JOB).clicked() {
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
                    *pack = Some(vst3_pack_dialog::PackDialog::new(&name, rows));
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

/// Draws "Make hitsound pack from kit" above Drum Map Setup's own modal (or standalone when
/// opened via `Kit ▾` / `Ctrl+K`).
pub fn show_pack_dialog(
    ctx: &egui::Context,
    app: &mut Application,
    drums: &DrumView,
    pack: &mut Option<vst3_pack_dialog::PackDialog>,
) -> Option<Result<String, String>> {
    vst3_pack_dialog::show(ctx, app, drums, pack)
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
