//! "Save samples as preset…" with a Drum VST3 loaded (R-VST3-PACK-MAKER): two-pane pack builder
//! and Sample Editor. Left pane maps each kit instrument to an osu! sound file (same file = layered
//! output) with Velocity and per-instrument Gain (dB); right pane edits waveform trim/fades and
//! plays edited previews offline without blocking the UI thread.

use dawsu_application::{
    Application,
    bounce_plan::vst3_pack::{
        self, GAIN_DB_MAX, GAIN_DB_MIN, PACK_SAMPLE_RATE, PackExportSettings, PackFile, PackNormalizeMode, PackRequest, PackRow, PackSampleSettings,
        TARGET_PEAK_MAX_DBFS, TARGET_PEAK_MIN_DBFS,
    },
    drum_view::DrumView,
};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use eframe::egui::{self, RichText};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[path = "vst3_pack_review.rs"]
mod review;
#[path = "vst3_pack_editor.rs"]
mod vst3_pack_editor;

use vst3_pack_editor::{EditorAction, EditorContext, PreviewCache};

const SETS: [SampleSet; 3] = [SampleSet::Drum, SampleSet::Normal, SampleSet::Soft];
const HITS: [Hitsound; 4] = [Hitsound::Normal, Hitsound::Whistle, Hitsound::Finish, Hitsound::Clap];

/// The open "Make hitsound pack from kit" dialog with two-pane Sample Editor state.
pub struct PackDialog {
    pub name: String,
    pub rows: Vec<PackRow>,
    pub selected_row: Option<usize>,
    /// Shared per-output-file trim/fade settings keyed by `file_name` (synced across layered rows).
    pub sample_settings: BTreeMap<String, PackSampleSettings>,
    /// Pack-level normalization mode and target sample-peak ceiling.
    pub export_settings: PackExportSettings,
    exporting: bool,
    preview_cache: PreviewCache,
    preview_error: Option<(String, String)>,
    review: Option<review::Review>,
    error: Option<String>,
}

impl PackDialog {
    /// The dialog for the active drum map `map_name`, its rows pre-filled.
    pub fn new(map_name: &str, rows: Vec<PackRow>) -> Self {
        let selected_row = rows.iter().position(|r| r.note.is_some() && r.target.is_some()).or_else(|| (!rows.is_empty()).then_some(0));
        PackDialog {
            name: map_name.to_owned(),
            rows,
            selected_row,
            sample_settings: BTreeMap::new(),
            export_settings: PackExportSettings::default(),
            exporting: false,
            preview_cache: PreviewCache::default(),
            preview_error: None,
            review: None,
            error: None,
        }
    }

    /// Current planned pack files including per-output-file sample settings.
    pub fn live_plan(&self) -> Vec<PackFile> {
        vst3_pack::plan_pack_with_settings(&self.rows, &self.sample_settings)
    }

    fn audition_pcm(&mut self, file_name: &str) -> Option<&[f32]> {
        let plan = self.live_plan();
        let file = plan.iter().find(|f| f.file_name == file_name)?;
        let (clip, false) = self.preview_cache.shaped_for(file, &plan, self.export_settings)? else { return None };
        (!clip.silent).then_some(clip.pcm_stereo.as_slice())
    }

    fn add_take(&mut self) {
        let Some(mut row) = self.selected_row.and_then(|i| self.rows.get(i)).cloned() else { return };
        let Some(SampleIdentity::Standard { set, sound, .. }) = row.target else { return };
        let Some(target) = (1..=99)
            .map(|n| SampleIdentity::Standard { set, sound, index: CustomIndex::new(n) })
            .find(|candidate| !self.rows.iter().any(|other| other.target.as_ref() == Some(candidate)))
        else {
            self.error = Some("All 99 indices for this sound are in use.".into());
            return;
        };
        row.target = Some(target);
        self.selected_row = Some(self.rows.len());
        self.rows.push(row);
        self.error = None;
    }

    /// Copy trim and fades without changing the sound of other rows through FX.
    pub fn apply_trim_to_all(&mut self, settings: PackSampleSettings) {
        let clamped = settings.clamped();
        let file_names: Vec<String> = self.live_plan().into_iter().map(|f| f.file_name).collect();
        for name in file_names {
            let target = self.sample_settings.entry(name).or_default();
            *target = PackSampleSettings { eq_db: target.eq_db, compressor: target.compressor, ..clamped };
        }
    }

    #[cfg(test)]
    pub(crate) fn seed_preview_cache(&mut self, file_name: &str, sig: Vec<(u8, u8, u8)>, raw_layers: Vec<Vec<f32>>) {
        self.preview_cache.insert(file_name.to_owned(), sig, raw_layers);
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

/// One line per instrument: clickable name, osu! sound (or Skip), custom index, velocity, Gain dB,
/// and raw VST3 Listen. Returns the row index whose Listen button was clicked.
pub fn rows_grid(ui: &mut egui::Ui, rows: &mut [PackRow], selected_row: &mut Option<usize>, can_listen: bool) -> Option<usize> {
    let mut listen = None;
    egui::Grid::new("vst3-pack-rows").num_columns(6).spacing([6.0, 4.0]).striped(true).show(ui, |ui| {
        for label in ["Instrument", "osu! sound", "Index", "Vel", "Gain (dB)", ""] {
            ui.label(RichText::new(label).size(11.0).strong());
        }
        ui.end_row();
        for (i, row) in rows.iter_mut().enumerate() {
            let selected = *selected_row == Some(i);
            let name_resp = ui.selectable_label(selected, &row.name);
            if name_resp.clicked() {
                *selected_row = Some(i);
            }
            let name_id = name_resp.id;
            if row.note.is_none() {
                ui.label(RichText::new("No note to render").size(11.0).weak());
                ui.label("");
                ui.label("");
                ui.label("");
                ui.label("");
                ui.end_row();
                continue;
            }
            let index = row.target.as_ref().map_or(1, target_index);
            let shown = row.target.as_ref().map_or_else(|| "Skip".to_owned(), sound_label);
            let before_target = row.target.clone();
            egui::ComboBox::from_id_salt(("vst3-pack-sound", i))
                .selected_text(shown)
                .width(114.0)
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
            if row.target != before_target {
                *selected_row = Some(i);
            }
            match row.target.as_mut() {
                Some(SampleIdentity::Standard { index, .. }) => {
                    let mut n = index.get().max(1);
                    let resp = ui
                        .add(egui::DragValue::new(&mut n).range(1..=99))
                        .labelled_by(name_id)
                        .on_hover_text("Custom index: 1 is drum-hitnormal.wav, 2 is drum-hitnormal2.wav");
                    if resp.changed() {
                        *index = CustomIndex::new(n);
                        *selected_row = Some(i);
                    } else if resp.gained_focus() || resp.clicked() {
                        *selected_row = Some(i);
                    }
                }
                _ => {
                    ui.label("");
                }
            }
            let vel_resp =
                ui.add(egui::DragValue::new(&mut row.velocity).range(1..=127)).labelled_by(name_id).on_hover_text("The velocity this instrument renders at");
            if vel_resp.changed() || vel_resp.gained_focus() || vel_resp.clicked() {
                *selected_row = Some(i);
            }
            let gain_resp = ui
                .add(egui::DragValue::new(&mut row.gain_db).range(GAIN_DB_MIN..=GAIN_DB_MAX).speed(0.2).max_decimals(1).suffix(" dB"))
                .labelled_by(name_id)
                .on_hover_text("Per-instrument gain applied before layering (-24.0 to +12.0 dB)");
            if gain_resp.changed() || gain_resp.gained_focus() || gain_resp.clicked() {
                *selected_row = Some(i);
            }
            let button = ui
                .add_enabled(can_listen, egui::Button::new("Listen"))
                .on_hover_text("Play this instrument on the loaded Drum VST3")
                .on_disabled_hover_text("Load a Drum VST3 instrument first");
            if button.clicked() {
                *selected_row = Some(i);
                listen = Some(i);
            }
            ui.end_row();
        }
    });
    listen
}

/// Interactive signals produced by one frame of [`body_contents`] for [`show`] to dispatch.
#[derive(Default)]
struct BodyEvents {
    raw_listen_row: Option<usize>,
    editor_action: Option<(PackFile, EditorAction)>,
}

/// Renders the top bar and two-pane layout (Left: kit grid + output summary, Right: Sample Editor).
fn body_contents(ui: &mut egui::Ui, dialog: &mut PackDialog, can_vst: bool, rendering_file: Option<&str>) -> BodyEvents {
    let p = crate::theme::palette();
    let mut events = BodyEvents::default();

    ui.add(
        egui::Label::new(
            RichText::new("Pick the osu! sound file each instrument becomes. Instruments on the same file are layered into one sound.")
                .size(11.5)
                .color(p.muted),
        )
        .wrap(),
    );
    ui.add_space(6.0);

    // Top bar: Preset name + Normalize dropdown + Ceiling (dBFS)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let name_lbl = ui.label("Preset name").id;
        ui.add(egui::TextEdit::singleline(&mut dialog.name).desired_width(200.0)).labelled_by(name_lbl);

        let norm_lbl = ui.label("Normalize").id;
        egui::ComboBox::from_id_salt("vst3-pack-normalize")
            .selected_text(dialog.export_settings.normalize_mode.label())
            .width(136.0)
            .show_ui(ui, |ui| {
                for mode in PackNormalizeMode::ALL {
                    ui.selectable_value(&mut dialog.export_settings.normalize_mode, mode, mode.label());
                }
            })
            .response
            .labelled_by(norm_lbl);

        if dialog.export_settings.normalize_mode != PackNormalizeMode::Off {
            let ceil_lbl = ui.label("Ceiling (dBFS)").id;
            ui.add(
                egui::DragValue::new(&mut dialog.export_settings.target_peak_dbfs)
                    .range(TARGET_PEAK_MIN_DBFS..=TARGET_PEAK_MAX_DBFS)
                    .speed(0.1)
                    .max_decimals(1)
                    .suffix(" dBFS"),
            )
            .labelled_by(ceil_lbl)
            .on_hover_text("Target sample-peak ceiling for normalized output files");
        }
    });
    ui.add_space(8.0);

    let avail_w = ui.available_width();
    let gap = 12.0;
    let left_w = ((avail_w - gap) * 0.56).max(260.0);
    let right_w = (avail_w - gap - left_w).max(220.0);
    let pane_h = (ui.available_height() - 28.0).clamp(320.0, 460.0);
    let rows_h = (pane_h - 130.0).max(160.0);

    // Two-pane split: left ~56% (rows + output files), right ~44% (Sample Editor)
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // Left pane
        ui.allocate_ui_with_layout(egui::vec2(left_w, pane_h), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_max_width(left_w);
            egui::ScrollArea::vertical().id_salt("vst3-pack-rows-scroll").max_height(rows_h).auto_shrink([false, true]).show(ui, |ui| {
                events.raw_listen_row = rows_grid(ui, &mut dialog.rows, &mut dialog.selected_row, can_vst);
            });

            let live_plan = dialog.live_plan();
            let active_file_name = dialog
                .selected_row
                .and_then(|idx| dialog.rows.get(idx))
                .filter(|r| r.note.is_some())
                .and_then(|r| r.target.as_ref().and_then(vst3_pack::target_file_name));

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Output files").size(11.0).strong().color(p.muted));
                if ui
                    .add_enabled(active_file_name.is_some(), egui::Button::new("Add take").small())
                    .on_hover_text(
                        "Copy this row to a free file. Keep its velocity for another take or change it for a new velocity layer. Choose Skip to leave it out.",
                    )
                    .clicked()
                {
                    dialog.add_take();
                }
            });
            egui::ScrollArea::vertical().id_salt("vst3-pack-plan-scroll").max_height(104.0).auto_shrink([false, true]).show(ui, |ui| {
                if live_plan.is_empty() {
                    ui.label(RichText::new("No output files selected yet.").size(11.0).color(p.muted));
                }
                for file in &live_plan {
                    let layered = if file.names.len() > 1 { " (layered)" } else { "" };
                    let label = format!("{}: {}{layered}", file.file_name, file.names.join(" + "));
                    let is_active = active_file_name.as_deref() == Some(file.file_name.as_str());
                    if ui.selectable_label(is_active, RichText::new(label).size(11.0)).clicked()
                        && let Some(first_row) = dialog.rows.iter().position(|r| {
                            r.note.is_some() && r.target.as_ref().and_then(vst3_pack::target_file_name).as_deref() == Some(file.file_name.as_str())
                        })
                    {
                        dialog.selected_row = Some(first_row);
                    }
                }
            });
        });

        // Right pane: Sample Editor
        ui.allocate_ui_with_layout(egui::vec2(right_w, pane_h), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_max_width(right_w);
            egui::ScrollArea::vertical().id_salt("vst3-pack-editor-scroll").max_height(pane_h).auto_shrink([false, true]).show(ui, |ui| {
                let live_plan = dialog.live_plan();
                if let Some(sel) = dialog.selected_row.filter(|&i| i < dialog.rows.len()) {
                    let row_note = dialog.rows[sel].note;
                    let row_file_name = dialog.rows[sel].target.as_ref().and_then(vst3_pack::target_file_name);
                    if row_note.is_none() {
                        vst3_pack_editor::show_empty_pane(ui, "This instrument has no MIDI note to render.");
                    } else if let Some(file_name) = row_file_name
                        && let Some(file) = live_plan.iter().find(|f| f.file_name == file_name).cloned()
                    {
                        let mut settings = dialog.sample_settings.get(&file_name).copied().unwrap_or_default();
                        let rendering_this = rendering_file == Some(file_name.as_str());
                        let preview_err = dialog.preview_error.as_ref().filter(|(f, _)| f == &file_name).map(|(_, e)| e.as_str());
                        let action = vst3_pack_editor::show_editor(
                            ui,
                            EditorContext {
                                row: &mut dialog.rows[sel],
                                file: &file,
                                live_plan: &live_plan,
                                settings: &mut settings,
                                export_settings: dialog.export_settings,
                                cache: &mut dialog.preview_cache,
                                can_render_vst: can_vst,
                                rendering_this_file: rendering_this,
                                preview_error: preview_err,
                            },
                        );
                        let clamped = settings.clamped();
                        if clamped == PackSampleSettings::default() {
                            dialog.sample_settings.remove(&file_name);
                        } else {
                            dialog.sample_settings.insert(file_name.clone(), clamped);
                        }
                        if let Some(act) = action {
                            if act == EditorAction::ApplyTrimToAll {
                                dialog.apply_trim_to_all(clamped);
                            } else {
                                let updated_plan = dialog.live_plan();
                                let updated_file = updated_plan.into_iter().find(|f| f.file_name == file_name).unwrap_or(file);
                                events.editor_action = Some((updated_file, act));
                            }
                        }
                    } else {
                        vst3_pack_editor::show_empty_pane(ui, "This instrument is set to Skip. Pick an osu! sound on the left to edit its sample.");
                    }
                } else {
                    vst3_pack_editor::show_empty_pane(ui, "Select an instrument on the left to inspect its waveform and edit Gain, Trim, and Fade.");
                }
            });
        });
    });

    ui.add_space(6.0);
    let live_plan = dialog.live_plan();
    if !live_plan.is_empty() {
        let total_bytes = dialog.preview_cache.estimated_wav_bytes(&live_plan, dialog.export_settings);
        let noun = if live_plan.len() == 1 { "file" } else { "files" };
        ui.label(
            RichText::new(format!(
                "Max un-trimmed WAV estimate: ~{} ({} {noun} · external folder, mapset unchanged)",
                dawsu_application::osz_budget::format_mb(total_bytes),
                live_plan.len()
            ))
            .size(11.0)
            .color(p.secondary),
        );
    }
    let summary = match dialog.export_settings.normalize_mode {
        PackNormalizeMode::PerSampleThenGain => {
            format!("Per-sample + Gain ({:.1} dBFS ceiling). The mapset is never changed.", dialog.export_settings.target_peak_dbfs)
        }
        PackNormalizeMode::WholeKit => {
            format!("Whole-kit normalization ({:.1} dBFS ceiling). The mapset is never changed.", dialog.export_settings.target_peak_dbfs)
        }
        PackNormalizeMode::Off => "Normalization off (per-instrument Gain and trim still apply). The mapset is never changed.".to_owned(),
    };
    ui.label(RichText::new(summary).size(10.5).weak());

    events
}

/// Draws the dialog while `slot` holds one. Called after Drum Map Setup's own modal so it sits on
/// top and receives clicks. Returns a status line for the Sample presets section.
pub fn show(ctx: &egui::Context, app: &mut Application, drums: &DrumView, slot: &mut Option<PackDialog>) -> Option<Result<String, String>> {
    let dialog = slot.as_mut()?;

    if let Some(review) = dialog.review.take() {
        review.show(ctx, app, dialog);
        return None;
    }
    if dialog.exporting {
        if !app.sample_preset_job_running() {
            *slot = None;
            return None;
        }
        let (label, can_cancel) = app.vst3_pack_progress().unwrap_or_else(|| ("Refreshing sample presets…".into(), false));
        let mut open = true;
        let mut cancel = false;
        let spec = crate::chrome::ModalSpec::new("vst3-pack-export", "Making hitsound pack", 380.);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(label);
                });
            });
            m.footer(|ui| {
                cancel = crate::chrome::secondary_button(ui, "Cancel export", can_cancel).clicked();
            });
        });
        if can_cancel && (cancel || !open) {
            app.cancel_vst3_pack();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        return None;
    }
    if let Some(outcome) = app.poll_vst3_pack_preview() {
        match outcome.result {
            Ok(render) => {
                dialog.preview_error = None;
                let file_name = render.file_name.clone();
                dialog.preview_cache.insert(render.file_name, render.render_signature, render.raw_layers);
                if outcome.auto_play
                    && let Some(pcm) = dialog.audition_pcm(&file_name)
                {
                    app.play_preview_clip(pcm, PACK_SAMPLE_RATE);
                }
            }
            Err(err) => {
                dialog.preview_error = Some((outcome.file_name, err));
            }
        }
    }
    if app.vst3_pack_preview_running() {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }

    let running = app.sample_preset_job_running() || app.vst3_pack_preview_running();
    let rendering_file = app.vst3_pack_preview_file().map(str::to_owned);
    let mut open = true;
    let mut close = false;
    let mut status = None;
    let screen = ctx.content_rect();
    let width = 860.0f32.min((screen.width() - 32.0).max(420.0));
    let mut spec = crate::chrome::ModalSpec::new("vst3-pack-maker", "Make hitsound pack from kit", width);
    spec.max_height = 660.0f32.min((screen.height() - 36.0).max(400.0));

    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let p = crate::theme::palette();
            let events = body_contents(ui, dialog, app.drum_vst().is_some(), rendering_file.as_deref());
            if let Some(i) = events.raw_listen_row
                && let (Some(vst), Some(note)) = (app.drum_vst(), dialog.rows[i].note)
            {
                vst.preview(note, dialog.rows[i].velocity);
            }
            if let Some((file, act)) = events.editor_action {
                match act {
                    EditorAction::ListenEdited => {
                        dialog.preview_error = None;
                        // The worker verifies kit state and reuses the frozen raw take.
                        if let Err(err) = app.request_vst3_pack_preview(file.clone(), dialog.export_settings, true) {
                            dialog.preview_error = Some((file.file_name, err));
                        }
                    }
                    EditorAction::RefreshPreview => {
                        dialog.preview_error = None;
                        if let Err(err) = app.request_vst3_pack_preview(file.clone(), dialog.export_settings, false) {
                            dialog.preview_error = Some((file.file_name, err));
                        }
                    }
                    EditorAction::ApplyTrimToAll => {}
                }
            }

            if let Some(error) = &dialog.error {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(error).size(11.0).color(p.error)).wrap());
            }
        });
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let live_plan = dialog.live_plan();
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
                    dialog.error = None;
                    match review::Review::begin(app, dialog.request(folder)) {
                        Ok(review) => dialog.review = Some(review),
                        Err(error) => dialog.error = Some(error),
                    }
                    ctx.request_repaint();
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
    if !dialog.exporting && (close || !open) {
        app.cancel_vst3_pack_preview();
        *slot = None;
    }
    status
}

impl PackDialog {
    fn request(&self, folder: PathBuf) -> PackRequest {
        PackRequest { preset_name: self.name.trim().to_owned(), folder, files: self.live_plan(), replace: false, export_settings: self.export_settings }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{
        Harness,
        kittest::{NodeT, Queryable},
    };

    fn sample_row(name: &str, note: u8, set: SampleSet, hit: Hitsound, index: u32) -> PackRow {
        PackRow {
            name: name.into(),
            note: Some(note),
            channel: 9,
            target: Some(SampleIdentity::Standard { set, sound: Sound::Hit(hit), index: CustomIndex::new(index) }),
            velocity: 100,
            gain_db: 0.0,
        }
    }

    #[test]
    fn late_preview_plays_only_for_the_requested_velocity_and_routing() {
        let mut dialog = PackDialog::new("Kit", vec![sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1)]);
        let file = &dialog.live_plan()[0];
        let name = &file.file_name;
        dialog.seed_preview_cache(name, file.render_signature(), vec![vec![0.4; 8820]]);
        assert!(dialog.audition_pcm(name).is_some());
        dialog.rows[0].velocity = 45;
        assert!(dialog.audition_pcm(name).is_none());
        dialog.rows[0].velocity = 100;
        dialog.rows[0].note = Some(38);
        assert!(dialog.audition_pcm(name).is_none());
        dialog.rows[0].note = Some(36);
        dialog.rows[0].gain_db = -3.;
        assert!(dialog.audition_pcm(name).is_some());
    }

    #[test]
    fn alternate_take_uses_a_free_slot_without_changing_the_original() {
        let mut dialog = PackDialog::new("Kit", vec![sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1)]);
        dialog.add_take();
        assert_eq!(dialog.selected_row, Some(1));
        dialog.rows[1].velocity = 45;
        let files = dialog.live_plan();
        assert_eq!(files[0].layers[0].velocity, 100);
        assert_eq!(files[1].layers[0].velocity, 45);
        assert_eq!(files[1].file_name, "drum-hitnormal2.wav");
    }

    #[test]
    fn replacement_review_keeps_the_selected_layers_and_preset() {
        let mut dialog = PackDialog::new("Reviewed", vec![sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1)]);
        let request = dialog.request(PathBuf::from("pack"));
        dialog.rows[0].velocity = 42;
        dialog.name = "Edited".into();
        assert_eq!(request.preset_name, "Reviewed");
        assert_eq!(request.files[0].layers[0].velocity, 100);
        assert_ne!(request.files, dialog.live_plan());
        assert!(!request.replace);
    }

    fn grid_harness() -> Harness<'static, (Vec<PackRow>, Option<usize>)> {
        let row = sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1);
        Harness::builder().with_size(egui::vec2(640.0, 500.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
            |ui, (rows, selected): &mut (Vec<PackRow>, Option<usize>)| {
                rows_grid(ui, rows, selected, false);
            },
            (vec![row], Some(0)),
        )
    }

    fn dialog_harness() -> Harness<'static, PackDialog> {
        let rows = vec![
            sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1),
            sample_row("Snare", 38, SampleSet::Drum, Hitsound::Clap, 1),
            sample_row("Sub Kick", 35, SampleSet::Drum, Hitsound::Normal, 1),
        ];
        let mut dialog = PackDialog::new("Test Kit", rows);
        // Seed Kick + Sub Kick layered raw cache so the waveform & live meters render immediately.
        dialog.seed_preview_cache("drum-hitnormal.wav", vec![(9, 36, 100), (9, 35, 100)], vec![vec![0.4; 4410 * 2], vec![0.2; 4410 * 2]]);
        Harness::builder().with_size(egui::vec2(860.0, 620.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
            |ui, dialog: &mut PackDialog| {
                body_contents(ui, dialog, false, None);
            },
            dialog,
        )
    }

    #[test]
    fn each_instrument_shows_its_pre_filled_sound_and_the_sound_can_be_changed() {
        let mut harness = grid_harness();
        harness.run();
        assert!(harness.query_all_by_label("Kick").count() >= 1, "the instrument is listed");
        let combo = harness.get_by_role(egui::accesskit::Role::ComboBox);
        assert_eq!(combo.accesskit_node().value().as_deref(), Some("drum-hitnormal"), "its pre-filled sound is shown");
        combo.click();
        harness.run_steps(2);
        harness.get_by_label("soft-hitclap").click();
        harness.run_steps(2);
        let target = harness.state().0[0].target.clone();
        assert_eq!(target, Some(SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) }));
        assert_eq!(vst3_pack::plan_pack(&harness.state().0)[0].file_name, "soft-hitclap.wav");
    }

    #[test]
    fn selecting_rows_updates_sample_editor_and_apply_trim_to_all_propagates_settings() {
        let mut harness = dialog_harness();
        harness.run();

        // Kick is selected initially; right pane shows its layered file and live waveform meters.
        assert_eq!(harness.state().selected_row, Some(0));
        assert!(harness.query_by_label_contains("Layered (2 instruments): Kick + Sub Kick").is_some());
        assert!(harness.query_by_label_contains("Duration: 100 ms").is_some());

        // Clicking Snare's row button updates selected_row and switches the right pane to drum-hitclap.wav.
        harness.get_by_role_and_label(egui::accesskit::Role::Button, "Snare").click();
        harness.run_steps(2);
        assert_eq!(harness.state().selected_row, Some(1));
        assert!(harness.query_all_by_label("drum-hitclap.wav").next().is_some());
        assert!(harness.query_by_label_contains("Layered (2 instruments)").is_none());

        // Verify Sample Editor sliders are mounted and toggle Auto-trim via real checkbox click.
        for slider_label in ["Gain (dB)", "Start offset (ms)", "Max length (ms)", "Fade-in (ms)", "Fade-out (ms)"] {
            assert!(
                harness.query_by_role_and_label(egui::accesskit::Role::Slider, slider_label).is_some(),
                "Sample Editor should display slider {slider_label:?}"
            );
        }
        harness.get_by_label("Auto-trim leading silence").click();
        harness.run_steps(2);
        assert!(harness.state().sample_settings.get("drum-hitclap.wav").is_some_and(|s| s.auto_trim_silence));

        // Tweak Snare's Gain dB, Start offset, Max length, Fade-in, and Fade-out, then click "Apply trim & fade to all".
        {
            let state = harness.state_mut();
            state.rows[1].gain_db = -6.0;
            let s = state.sample_settings.entry("drum-hitclap.wav".to_owned()).or_default();
            s.start_offset_ms = 15;
            s.max_length_ms = 800;
            s.fade_in_ms = 5;
            s.fade_out_ms = 45;
            s.eq_db[1] = 3;
            s.compressor = true;
        }
        harness.run_steps(2);
        harness.get_by_label("Apply trim & fade to all").click();
        harness.run_steps(2);

        let plan = harness.state().live_plan();
        assert_eq!(plan.len(), 2);
        for file in &plan {
            assert!(file.settings.auto_trim_silence);
            assert_eq!(file.settings.start_offset_ms, 15);
            assert_eq!(file.settings.max_length_ms, 800);
            assert_eq!(file.settings.fade_in_ms, 5);
            assert_eq!(file.settings.fade_out_ms, 45);
            let clap = file.file_name == "drum-hitclap.wav";
            assert_eq!(file.settings.compressor, clap);
            assert_eq!(file.settings.eq_db[1], if clap { 3 } else { 0 });
        }

        // Switching back to Sub Kick (layered onto drum-hitnormal.wav) sees the propagated settings
        // and updates live waveform meters in <1 ms on CPU.
        harness.get_by_role_and_label(egui::accesskit::Role::Button, "Sub Kick").click();
        harness.run_steps(2);
        assert_eq!(harness.state().selected_row, Some(2));
        assert!(harness.query_by_label_contains("Layered (2 instruments): Kick + Sub Kick").is_some());
        assert!(harness.query_by_label_contains("Duration: 85 ms").is_some(), "100 ms clip minus 15 ms offset -> 85 ms");

        // Reset defaults resets only drum-hitnormal.wav while drum-hitclap.wav keeps its settings.
        harness.get_by_label("Reset defaults").click();
        harness.run_steps(2);
        let plan_after_reset = harness.state().live_plan();
        assert_eq!(plan_after_reset[0].settings, PackSampleSettings::default());
        assert_eq!(plan_after_reset[1].settings.max_length_ms, 800);

        // Switching Normalize mode through the top ComboBox updates export_settings.
        harness
            .query_all_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("Per-sample + Gain"))
            .next()
            .expect("Normalize ComboBox")
            .click();
        harness.run_steps(2);
        harness.get_by_label("Whole-kit").click();
        harness.run_steps(2);
        assert_eq!(harness.state().export_settings.normalize_mode, PackNormalizeMode::WholeKit);

        // Reset 0 dB resets Snare's gain back to 0.0.
        harness.get_by_role_and_label(egui::accesskit::Role::Button, "Snare").click();
        harness.run_steps(2);
        harness.get_by_label("Reset 0 dB").click();
        harness.run_steps(2);
        assert!((harness.state().rows[1].gain_db - 0.0).abs() < 1e-6);

        // Conservative WAV size estimate renders alongside the external-folder note.
        assert!(harness.query_by_label_contains("Max un-trimmed WAV estimate:").is_some());
        assert!(harness.query_by_label_contains("external folder, mapset unchanged").is_some());
    }
}
