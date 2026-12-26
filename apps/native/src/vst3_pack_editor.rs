//! Right side of the hitsound pack maker: the Sample Editor on the current sound, and the cache of
//! instrument renders it works from.

use super::PackDialog;
use crate::sample_editor::{self, SampleEditorUiState};
use dawsu_application::{
    Application,
    bounce_plan::vst3_pack::{self, MAX_LENGTH_MS, PACK_SAMPLE_RATE, PackExportSettings, PackFile},
    osz_budget,
    sample_editor::AudioClip,
};
use eframe::egui::{self, RichText};

type Signature = Vec<(u8, u8, u8)>;

/// A render asked for, and why it failed.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RenderRequest {
    pub file_name: String,
    pub signature: Signature,
}

impl RenderRequest {
    pub(super) fn new(file: &PackFile) -> Self {
        Self { file_name: file.file_name.clone(), signature: file.render_signature() }
    }
}

/// Enough for a large kit; the oldest render that the current drum does not need makes room.
const MAX_CACHED_RAW_RENDERS: usize = 48;
/// Sounds are rendered ahead up to this many samples (about three minutes of stereo).
const MAX_AHEAD_SAMPLES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
struct RawCacheEntry {
    file_name: String,
    render_signature: Signature,
    raw_layers: Vec<Vec<f32>>,
}

#[derive(Debug, Default)]
pub struct PreviewCache {
    raw: Vec<RawCacheEntry>,
}

impl PreviewCache {
    /// Makes room for a render of `file_name` when the cache is full. When all renders are of files
    /// `in_use`, the cache grows.
    pub(super) fn make_room(&mut self, file_name: &str, in_use: &[PackFile]) {
        if self.raw.len() >= MAX_CACHED_RAW_RENDERS
            && !self.has_any(file_name)
            && let Some(oldest) = self.raw.iter().position(|e| !in_use.iter().any(|f| f.file_name == e.file_name))
        {
            self.raw.remove(oldest);
        }
    }

    pub fn insert(&mut self, file_name: String, render_signature: Signature, raw_layers: Vec<Vec<f32>>) {
        self.raw.retain(|e| e.file_name != file_name);
        self.raw.push(RawCacheEntry { file_name, render_signature, raw_layers });
    }

    /// The raw layers of `file`, unless its instruments or velocities changed since the render.
    pub fn fresh(&self, file: &PackFile) -> Option<&[Vec<f32>]> {
        let signature = file.render_signature();
        self.raw.iter().find(|e| e.file_name == file.file_name && e.render_signature == signature).map(|e| e.raw_layers.as_slice())
    }

    pub fn has_any(&self, file_name: &str) -> bool {
        self.raw.iter().any(|e| e.file_name == file_name)
    }

    /// Whether another sound can be rendered ahead without pushing out one that is in use.
    fn has_room(&self) -> bool {
        self.raw.len() < MAX_CACHED_RAW_RENDERS && self.raw.iter().flat_map(|e| &e.raw_layers).map(Vec::len).sum::<usize>() < MAX_AHEAD_SAMPLES
    }

    /// The most the pack's WAVs can take: full length for a sound that was not rendered yet.
    pub fn estimated_wav_bytes(&self, plan: &[PackFile]) -> u64 {
        plan.iter()
            .map(|file| {
                let stretch = f64::from(file.recipe.time_stretch.max(1.0));
                let ms = self.fresh(file).map_or(f64::from(MAX_LENGTH_MS), |layers| {
                    let frames = layers.iter().map(|l| l.len() / 2).max().unwrap_or(0);
                    (frames as f64 * 1000.0 / f64::from(PACK_SAMPLE_RATE)).min(f64::from(MAX_LENGTH_MS))
                });
                osz_budget::pack_wav_upper_bound_bytes(&[(ms * stretch).ceil() as u32], PACK_SAMPLE_RATE)
            })
            .sum()
    }
}

/// `file` and the other files of its drum: they set how loud each other is.
pub(super) fn with_siblings(dialog: &PackDialog, file: &PackFile) -> Vec<PackFile> {
    if file.piece.is_none() {
        return vec![file.clone()];
    }
    dialog.live_plan().into_iter().filter(|other| other.piece == file.piece).collect()
}

/// What the open editor was made from; a change opens the sound again.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorKey {
    file_name: String,
    /// The notes and gains of the sound and the other sounds of its drum.
    sounds: Vec<(Signature, Vec<u32>)>,
    export_settings: PackExportSettings,
}

impl EditorKey {
    fn new(file: &PackFile, siblings: &[PackFile], export_settings: PackExportSettings) -> Self {
        let sound = |f: &PackFile| (f.render_signature(), f.layers.iter().map(|l| l.gain_db.to_bits()).collect());
        Self { file_name: file.file_name.clone(), sounds: siblings.iter().map(sound).collect(), export_settings }
    }
}

/// The next sound to render: the current one first, then the others of its drum, then the list.
pub(super) fn next_render(dialog: &PackDialog) -> Option<PackFile> {
    let missing = |file: &PackFile| dialog.preview_cache.fresh(file).is_none() && dialog.render_error(file).is_none();
    let current = dialog.current_file().and_then(|file| if missing(&file) { Some(file) } else { with_siblings(dialog, &file).into_iter().find(missing) });
    current.or_else(|| dialog.preview_cache.has_room().then(|| dialog.live_plan().into_iter().find(missing)).flatten())
}

pub(super) fn render_next(app: &mut Application, dialog: &mut PackDialog) {
    if app.drum_vst().is_none() || app.vst3_pack_preview_running() || app.sample_preset_job_running() {
        return;
    }
    let Some(file) = next_render(dialog) else { return };
    let request = RenderRequest::new(&file);
    match app.request_vst3_pack_preview(file) {
        Ok(_) => dialog.rendering = Some(request),
        Err(error) => dialog.failed.push((request, error)),
    }
}

/// Plays the current sound: with its edits when it is rendered, else right away on the loaded kit.
/// An edited sound that is not rendered yet plays as soon as it is.
pub(super) fn audition(app: &mut Application, dialog: &mut PackDialog) {
    let Some(file) = dialog.current_file() else { return };
    let plain = file.recipe.is_default() && file.layers.iter().all(|layer| layer.gain_db == 0.0);
    if plain
        && dialog.preview_cache.fresh(&file).is_none()
        && let Some(kit) = app.drum_vst().filter(|kit| kit.is_enabled())
    {
        for layer in &file.layers {
            kit.preview(layer.note, layer.velocity);
        }
        dialog.play_when_ready = false;
        return;
    }
    dialog.play_when_ready = true;
}

pub(super) fn sync(ctx: &egui::Context, app: &mut Application, dialog: &mut PackDialog) {
    let Some(file) = dialog.current_file() else {
        dialog.play_when_ready = false;
        if dialog.editor_key.take().is_some() {
            app.sample_editor_stop();
        }
        return;
    };
    let siblings = with_siblings(dialog, &file);
    let key = EditorKey::new(&file, &siblings, dialog.export_settings);
    let other_file = dialog.editor_key.as_ref().is_none_or(|k| k.file_name != key.file_name);
    // A drag on velocity or gain opens the sound again when it ends.
    if ctx.input(|i| i.pointer.any_down()) && !other_file {
        return;
    }
    // Its loudness depends on the other sounds of its drum, so it waits for them.
    let waiting = siblings.iter().any(|f| dialog.preview_cache.fresh(f).is_none() && dialog.render_error(f).is_none());
    let Some(raw) = dialog.preview_cache.fresh(&file).filter(|_| !waiting) else {
        if dialog.editor_key.take().is_some() {
            app.sample_editor_stop();
        }
        if dialog.render_error(&file).is_some() {
            dialog.play_when_ready = false;
        }
        return;
    };
    if dialog.editor_key.as_ref() != Some(&key) || !app.sample_editor_is_kit_sound() {
        if dialog.render_error(&file).is_some() {
            dialog.play_when_ready = false;
            return;
        }
        let rendered = siblings.iter().filter_map(|f| Some((f, dialog.preview_cache.fresh(f)?)));
        let level = file.piece.as_ref().and_then(|_| vst3_pack::piece_level(rendered));
        let samples = vst3_pack::pack_source(&file, raw, PACK_SAMPLE_RATE, dialog.export_settings, level).pcm_stereo;
        dialog.source_frames = samples.len() / 2;
        let recipe = vst3_pack::fitted_recipe(&file.recipe, dialog.source_frames, PACK_SAMPLE_RATE);
        let clip = AudioClip { samples, channels: 2, sample_rate: PACK_SAMPLE_RATE };
        if let Err(error) = app.open_kit_sound_editor(file.names.join(" + "), clip, recipe) {
            dialog.failed.push((RenderRequest::new(&file), error));
            return;
        }
        dialog.editor_key = Some(key);
    } else {
        // Undo, or an edit made outside the editor.
        let recipe = vst3_pack::fitted_recipe(&file.recipe, dialog.source_frames, PACK_SAMPLE_RATE);
        if app.kit_sound_recipe() != Some(&recipe) {
            app.sample_editor_set_recipe(recipe, false);
        }
    }
    if std::mem::take(&mut dialog.play_when_ready) {
        app.sample_editor_play_from(0.0);
    }
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut Application, dialog: &mut PackDialog, state: &mut SampleEditorUiState) {
    let p = crate::theme::palette();
    let Some(file) = dialog.current_file() else {
        let text = match dialog.selected_row.and_then(|i| dialog.rows.get(i)) {
            Some(row) if row.note.is_none() => "This sound has no MIDI note to play.",
            Some(_) => "This sound is skipped. Pick an osu! file to use it.",
            None => "Pick a sound to edit it.",
        };
        empty(ui, text);
        return;
    };
    let files = dialog.selected_files().len();
    ui.horizontal(|ui| {
        let title = if files > 1 { format!("Editing {files} files") } else { file.names.join(" + ") };
        ui.label(RichText::new(title).font(crate::theme::semibold(15.0)).color(if files > 1 { p.accent_text() } else { p.text }));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(&file.file_name).size(11.5).color(p.muted));
        });
    });
    let note = if files > 1 {
        format!("You hear {}. Each control you change is set on all {files} files.", file.names.join(" + "))
    } else if file.names.len() > 1 {
        format!("{} sounds are layered into this file.", file.names.len())
    } else {
        "Edits are used when you make the pack.".to_owned()
    };
    ui.label(RichText::new(note).size(11.0).color(p.secondary));
    ui.add_space(6.0);

    let open = app.sample_editor_is_kit_sound() && dialog.editor_key.as_ref().is_some_and(|k| k.file_name == file.file_name);
    if !open {
        if let Some(error) = dialog.render_error(&file).map(str::to_owned) {
            ui.add_space(60.0);
            let mut again = false;
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(error).color(p.error));
                ui.add_space(8.0);
                again = ui.button("Try again").clicked();
            });
            if again {
                let request = RenderRequest::new(&file);
                dialog.failed.retain(|(failed, _)| *failed != request);
            }
        } else if app.drum_vst().is_some() {
            ui.add_space(80.0);
            ui.vertical_centered(|ui| {
                ui.spinner();
                ui.label(RichText::new("Rendering the sound…").color(p.muted));
            });
        } else {
            empty(ui, "Load a Drum VST3 instrument to hear and edit this sound.");
        }
        return;
    }
    let before = app.kit_sound_recipe().cloned();
    let edited = dialog.selected_files().iter().any(|f| dialog.edits.contains_key(f));
    if sample_editor::show_kit_sound(ui, app, state, edited) {
        dialog.reset_selected_edits();
    } else if let (Some(before), Some(after)) = (before, app.kit_sound_recipe())
        && before != *after
    {
        dialog.apply_edit(&before, after);
    }
}

fn empty(ui: &mut egui::Ui, text: &str) {
    ui.add_space(110.0);
    ui.vertical_centered(|ui| ui.label(RichText::new(text).color(crate::theme::palette().muted)));
}
