//! "Save samples as preset…" with a Drum VST3 loaded (R-VST3-PACK-MAKER): the user picks which
//! osu! sound file each instrument of the kit becomes, then Make pack… renders them on the preset
//! worker into a folder they pick and a sample preset. Save without sounds saves the drum map
//! (VST3 reference, no audio) as Drum Map Setup's Save does. This module only draws and asks.

use dawsu_application::{
    Application,
    bounce_plan::vst3_pack::{self, PackRequest, PackRow},
    drum_view::DrumView,
};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use eframe::egui::{self, RichText};
use std::path::PathBuf;

const SETS: [SampleSet; 3] = [SampleSet::Drum, SampleSet::Normal, SampleSet::Soft];
const HITS: [Hitsound; 4] = [Hitsound::Normal, Hitsound::Whistle, Hitsound::Finish, Hitsound::Clap];

/// The open dialog.
pub struct PackDialog {
    pub name: String,
    pub rows: Vec<PackRow>,
    /// The picked folder and the pack files already in it, waiting for Replace all or Cancel.
    ask_replace: Option<(PathBuf, Vec<String>)>,
    error: Option<String>,
}

impl PackDialog {
    /// The dialog for the active drum map `map_name`, its rows pre-filled.
    pub fn new(map_name: &str, rows: Vec<PackRow>) -> Self {
        PackDialog { name: map_name.to_owned(), rows, ask_replace: None, error: None }
    }
}

/// `drum-hitnormal` for any index: the sound a target names.
fn sound_label(target: &SampleIdentity) -> String {
    match target {
        SampleIdentity::Standard { set, sound, .. } => dawsu_hitsounding::rules::sample_file_name(*set, *sound, CustomIndex::new(1))
            .map_or_else(String::new, |name| name.trim_end_matches(".wav").to_owned()),
        SampleIdentity::File(name) => name.clone(),
    }
}

fn target_index(target: &SampleIdentity) -> u32 {
    match target {
        SampleIdentity::Standard { index, .. } => index.get().max(1),
        SampleIdentity::File(_) => 1,
    }
}

/// One line per instrument: its osu! sound (or Skip), the custom index, the velocity and Listen.
/// Returns the row whose Listen was clicked.
pub fn rows_grid(ui: &mut egui::Ui, rows: &mut [PackRow], can_listen: bool) -> Option<usize> {
    let mut listen = None;
    egui::Grid::new("vst3-pack-rows").num_columns(5).spacing([8.0, 4.0]).striped(true).show(ui, |ui| {
        for label in ["Instrument", "osu! sound", "Index", "Velocity", ""] {
            ui.label(RichText::new(label).size(11.0).strong());
        }
        ui.end_row();
        for (i, row) in rows.iter_mut().enumerate() {
            let name_id = ui.label(&row.name).id;
            if row.note.is_none() {
                ui.label(RichText::new("No note to render").size(11.0).weak());
                ui.label("");
                ui.label("");
                ui.label("");
                ui.end_row();
                continue;
            }
            let index = row.target.as_ref().map_or(1, target_index);
            let shown = row.target.as_ref().map_or_else(|| "Skip".to_owned(), sound_label);
            egui::ComboBox::from_id_salt(("vst3-pack-sound", i))
                .selected_text(shown)
                .width(130.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut row.target, None, "Skip");
                    for set in SETS {
                        ui.horizontal(|ui| {
                            for hit in HITS {
                                let target = SampleIdentity::Standard { set, sound: Sound::Hit(hit), index: CustomIndex::new(index) };
                                let label = sound_label(&target);
                                ui.selectable_value(&mut row.target, Some(target), label);
                            }
                        });
                    }
                })
                .response
                .labelled_by(name_id);
            match row.target.as_mut() {
                Some(SampleIdentity::Standard { index, .. }) => {
                    let mut n = index.get().max(1);
                    if ui
                        .add(egui::DragValue::new(&mut n).range(1..=99))
                        .labelled_by(name_id)
                        .on_hover_text("Custom index: 1 is drum-hitnormal.wav, 2 is drum-hitnormal2.wav")
                        .changed()
                    {
                        *index = CustomIndex::new(n);
                    }
                }
                _ => {
                    ui.label("");
                }
            }
            ui.add(egui::DragValue::new(&mut row.velocity).range(1..=127)).labelled_by(name_id).on_hover_text("The velocity this instrument renders at");
            let button = ui.add_enabled(can_listen, egui::Button::new("Listen")).on_hover_text("Play this instrument on the loaded Drum VST3");
            if button.clicked() {
                listen = Some(i);
            }
            ui.end_row();
        }
    });
    listen
}

/// Draws the dialog while `slot` holds one. Called after Drum Map Setup's own modal so it sits on
/// top and receives clicks. Returns a status line for the Sample presets section.
pub fn show(ctx: &egui::Context, app: &mut Application, drums: &DrumView, slot: &mut Option<PackDialog>) -> Option<Result<String, String>> {
    let dialog = slot.as_mut()?;
    let running = app.sample_preset_job_running();
    let mut open = true;
    let mut close = false;
    let mut status = None;
    let screen = ctx.content_rect();
    let width = 560.0f32.min((screen.width() - 32.0).max(420.0));
    let mut spec = crate::chrome::ModalSpec::new("vst3-pack-maker", "Make hitsound pack from kit", width);
    spec.max_height = 640.0f32.min((screen.height() - 36.0).max(400.0));

    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let p = crate::theme::palette();
            ui.add(
                egui::Label::new(
                    RichText::new("Pick the osu! sound file each instrument becomes. Instruments on the same file are layered into one sound.")
                        .size(11.5)
                        .color(p.muted),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Preset name");
                ui.add(egui::TextEdit::singleline(&mut dialog.name).desired_width(240.0));
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("vst3-pack-rows-scroll").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                if let Some(i) = rows_grid(ui, &mut dialog.rows, app.drum_vst().is_some())
                    && let (Some(vst), Some(note)) = (app.drum_vst(), dialog.rows[i].note)
                {
                    vst.preview(note, dialog.rows[i].velocity);
                }
            });
            let live_plan = vst3_pack::plan_pack(&dialog.rows);
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("vst3-pack-plan-scroll").max_height(110.0).auto_shrink([false, true]).show(ui, |ui| {
                for file in &live_plan {
                    let layered = if file.names.len() > 1 { " (layered)" } else { "" };
                    ui.label(RichText::new(format!("{}: {}{layered}", file.file_name, file.names.join(" + "))).size(11.0));
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Each file is normalized to -1 dBFS and cut at 3 s. The mapset is never changed.").size(10.5).weak());
            if let Some((folder, existing)) = dialog.ask_replace.clone() {
                ui.separator();
                ui.label(format!("These files are already in {}:", dawsu_foundation::display_path(&folder)));
                ui.add(egui::Label::new(RichText::new(existing.join(", ")).size(11.0)).wrap());
                ui.horizontal(|ui| {
                    if ui.add_enabled(!running, egui::Button::new("Replace all")).clicked() {
                        dialog.ask_replace = None;
                        match start(app, dialog, folder, live_plan.clone(), true) {
                            Ok(()) => close = true,
                            Err(e) => dialog.error = Some(e),
                        }
                    }
                    if ui.button("Keep existing").clicked() {
                        dialog.ask_replace = None;
                    }
                });
            }
            if let Some(error) = &dialog.error {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(error).size(11.0).color(p.error)).wrap());
            }
        });
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let live_plan = vst3_pack::plan_pack(&dialog.rows);
                let ready = !running && !live_plan.is_empty() && !dialog.name.trim().is_empty();
                let why = if running {
                    "Wait for the current sample preset job to finish"
                } else if live_plan.is_empty() {
                    "Pick an osu! sound for at least one instrument"
                } else {
                    "Type a preset name first"
                };
                let make = crate::chrome::primary_button(ui, "Make pack…", ready)
                    .on_hover_text("Render the sounds into a folder you pick and save them as a sample preset")
                    .on_disabled_hover_text(why);
                if make.clicked()
                    && let Some(folder) = rfd::FileDialog::new().set_title("Folder for the hitsound pack").pick_folder()
                {
                    let existing = vst3_pack::existing_files(&folder, &live_plan);
                    if existing.is_empty() {
                        match start(app, dialog, folder, live_plan, false) {
                            Ok(()) => close = true,
                            Err(e) => dialog.error = Some(e),
                        }
                    } else {
                        dialog.ask_replace = Some((folder, existing));
                    }
                }
                let plain =
                    crate::chrome::secondary_button(ui, "Save without sounds", true).on_hover_text("Save the drum map as it is (it needs the VST3 to play)");
                if plain.clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_title("Save drum map")
                        .add_filter("Drum maps", &["dawsudrum"])
                        .set_file_name(format!("{}.dawsudrum", dialog.name.trim()))
                        .save_file()
                {
                    match drums.export_active_to_path(app, &path) {
                        Ok(()) => {
                            status = Some(Ok(format!("Saved drum map to {}.", dawsu_foundation::display_path(&path))));
                            close = true;
                        }
                        Err(e) => dialog.error = Some(e),
                    }
                }
                if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                    close = true;
                }
            });
        });
        if close {
            m.close();
        }
    });
    if close || !open {
        *slot = None;
    }
    status
}

fn start(app: &mut Application, dialog: &PackDialog, folder: PathBuf, files: Vec<vst3_pack::PackFile>, replace: bool) -> Result<(), String> {
    app.start_vst3_pack(PackRequest { preset_name: dialog.name.trim().to_owned(), folder, files, replace })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{
        Harness,
        kittest::{NodeT, Queryable},
    };

    fn harness() -> Harness<'static, Vec<PackRow>> {
        let row = PackRow {
            name: "Kick".into(),
            note: Some(36),
            channel: 9,
            target: Some(SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(1) }),
            velocity: 100,
        };
        Harness::builder().with_size(egui::vec2(600.0, 500.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
            |ui, rows: &mut Vec<PackRow>| {
                rows_grid(ui, rows, false);
            },
            vec![row],
        )
    }

    #[test]
    fn each_instrument_shows_its_pre_filled_sound_and_the_sound_can_be_changed() {
        let mut harness = harness();
        harness.run();
        assert!(harness.query_all_by_label("Kick").count() >= 1, "the instrument is listed");
        let combo = harness.get_by_role(egui::accesskit::Role::ComboBox);
        assert_eq!(combo.accesskit_node().value().as_deref(), Some("drum-hitnormal"), "its pre-filled sound is shown");
        combo.click();
        harness.run_steps(2);
        harness.get_by_label("soft-hitclap").click();
        harness.run_steps(2);
        let target = harness.state()[0].target.clone();
        assert_eq!(target, Some(SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) }));
        assert_eq!(vst3_pack::plan_pack(harness.state())[0].file_name, "soft-hitclap.wav");
    }
}
