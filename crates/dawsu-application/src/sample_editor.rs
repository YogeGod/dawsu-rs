//! Non-modal Sample Editor session state, coalesced async rendering, auditioning,
//! live osu! RC inspection, and Undo-backed bounce actions.

use crate::Application;
use crate::media_preview::ListenOwner;
use crate::mixer_fx::AvailableEffectView;
use crate::sample_checks::{SampleHealthReport, inspect_pcm};
pub use crate::sample_editor_bounce::SampleBounceTarget;
pub use crate::sample_editor_target::SampleEditTarget;
use crate::sample_editor_vst::SampleEditorVstState;
pub use crate::sample_editor_vst::{MAX_SAMPLE_EDITOR_VST3, SampleEditorFxSlotView};
use crate::sample_editor_vst_chain::VstSlotRunReport;
pub use dawsu_audio::AudioClip;
use dawsu_foundation::{SampleIdentity, Sound};
pub use dawsu_sample_editor::{
    EqBand, EqBandKind, FadeCurve, FilterSlope, LayerBRecipe, MAX_DURATION_SECS, MAX_STRETCHED_DURATION_SECS, NormalizeMode, OSU_SAFE_TRUE_PEAK_DB,
    SampleEditError, SampleEditRecipe, SampleMetrics, WaveformSummary, build_waveform_summary, default_eq_bands, evaluate_eq_response_db, finalize_post_fx,
    render_pre_fx, render_sample, render_sample_with_layer,
};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc};
use std::time::Instant;

const MAX_UNDO_STEPS: usize = 64;
const WAVEFORM_COLUMNS: usize = 512;

/// Sentinel error returned when bouncing silent output (`peak < -90 dBFS`) without explicit confirmation.
pub const SILENT_OUTPUT_CONFIRM_ERR: &str = "Output is silent (below -90 dBFS). Confirm to bounce a standard 44-byte silent WAV.";

/// UI snapshot of the Sample Editor (read without touching `Application::view_revision`).
#[derive(Debug, Clone)]
pub struct SampleEditorSnapshot {
    pub open: bool,
    pub revision: u64,
    pub target_label: String,
    pub can_replace_lane: bool,
    pub can_bounce_new_lane: bool,
    pub recipe: SampleEditRecipe,
    pub is_dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub ab_original: bool,
    pub looping: bool,
    pub is_playing: bool,
    pub playhead_frac: Option<f32>,
    pub rendering: bool,
    pub error: Option<String>,
    pub source_waveform: WaveformSummary,
    pub edited_waveform: WaveformSummary,
    pub layer_b_label: Option<String>,
    pub layer_b_waveform: WaveformSummary,
    pub available_lanes: Vec<(usize, String)>,
    pub metrics: Option<SampleMetrics>,
    pub health: Option<SampleHealthReport>,
    pub source_duration_ms: f64,
    pub view_start_frac: f32,
    pub view_end_frac: f32,
    /// "Remove leading silence" is on, but the last render trimmed nothing: the sound starts
    /// at the trim start (or the trim result is unclear, then `false`).
    pub leading_silence_trims_nothing: bool,
    pub vst3_slots: Vec<SampleEditorFxSlotView>,
    /// Whether `vst3_slots` is the lane's list in the Mixer, which Reset leaves alone.
    pub shared_with_mixer: bool,
    pub available_effects: Vec<AvailableEffectView>,
    pub vst3_sidecar_available: bool,
    pub vst3_loading: bool,
    pub bouncing: bool,
    pub pending_silent_bounce: Option<SampleBounceTarget>,
}

enum RenderResult {
    Ready(Box<RenderSuccess>),
    Cancelled,
    Err(String),
}

struct RenderOutcome {
    generation: u64,
    result: RenderResult,
    slot_reports: Vec<VstSlotRunReport>,
}

struct RenderSuccess {
    clip: Arc<AudioClip>,
    /// `clip` without the effects, which the Mixer adds when the timeline plays the lane.
    lane_clip: Arc<AudioClip>,
    metrics: SampleMetrics,
    waveform: WaveformSummary,
    layer_b_aligned: Option<Arc<AudioClip>>,
    layer_b_waveform: WaveformSummary,
    view_start: f32,
    view_end: f32,
    health: SampleHealthReport,
}

#[derive(Default)]
pub(crate) struct SampleEditorState {
    pub(crate) open: bool,
    pub(crate) revision: u64,
    pub(crate) session_id: u64,
    pub(crate) generation: u64,
    pub(crate) target: Option<SampleEditTarget>,
    pub(crate) source_clip: Option<Arc<AudioClip>>,
    source_waveform: WaveformSummary,
    edited_clip: Option<Arc<AudioClip>>,
    lane_clip: Option<Arc<AudioClip>>,
    edited_waveform: WaveformSummary,
    pub(crate) layer_b_clip: Option<Arc<AudioClip>>,
    layer_b_label: Option<String>,
    layer_b_aligned: Option<Arc<AudioClip>>,
    layer_b_waveform: WaveformSummary,
    metrics: Option<SampleMetrics>,
    health: Option<SampleHealthReport>,
    pub(crate) recipe: SampleEditRecipe,
    undo: VecDeque<SampleEditRecipe>,
    redo: Vec<SampleEditRecipe>,
    pub(crate) ab_original: bool,
    pub(crate) looping: bool,
    view_start_frac: f32,
    view_end_frac: f32,
    pub(crate) error: Option<String>,
    render_rx: Option<mpsc::Receiver<RenderOutcome>>,
    pub(crate) pending_rerender: bool,
    play_when_ready: Option<f32>,
    headless_playback: Option<(Instant, f64, f64, bool)>,
    pub(crate) last_live_vst_rerender: Option<Instant>,
    pub(crate) vst: SampleEditorVstState,
}

impl SampleEditorState {
    pub(crate) fn is_rendering(&self) -> bool {
        self.render_rx.is_some()
    }

    pub(crate) fn is_bouncing(&self) -> bool {
        self.vst.is_bouncing()
    }

    pub(crate) fn has_active_work(&self) -> bool {
        self.render_rx.is_some() || self.vst.is_loading() || self.vst.is_bouncing()
    }

    pub(crate) fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn push_undo(&mut self, previous: SampleEditRecipe) {
        if self.undo.back() == Some(&previous) {
            return;
        }
        if self.undo.len() >= MAX_UNDO_STEPS {
            self.undo.pop_front();
        }
        self.undo.push_back(previous);
        self.redo.clear();
    }

    fn clear(&mut self) {
        self.open = false;
        self.session_id = self.session_id.wrapping_add(1);
        self.generation = self.generation.wrapping_add(1);
        self.target = None;
        self.source_clip = None;
        self.source_waveform = WaveformSummary::default();
        self.edited_clip = None;
        self.lane_clip = None;
        self.edited_waveform = WaveformSummary::default();
        self.layer_b_clip = None;
        self.layer_b_label = None;
        self.layer_b_aligned = None;
        self.layer_b_waveform = WaveformSummary::default();
        self.metrics = None;
        self.health = None;
        self.recipe = SampleEditRecipe::default();
        self.undo.clear();
        self.redo.clear();
        self.ab_original = false;
        self.looping = false;
        self.view_start_frac = 0.0;
        self.view_end_frac = 1.0;
        self.error = None;
        self.render_rx = None;
        self.pending_rerender = false;
        self.play_when_ready = None;
        self.headless_playback = None;
        self.last_live_vst_rerender = None;
        self.bump();
    }
}

pub(crate) fn lane_display_label(lane: &SampleIdentity) -> String {
    match lane {
        SampleIdentity::File(name) => Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| name.clone()),
        SampleIdentity::Standard { set, sound, index } => {
            dawsu_hitsounding::rules::sample_file_name(*set, *sound, *index).unwrap_or_else(|| format!("{set:?}-{sound:?}"))
        }
    }
}

pub(crate) fn clean_stem(label: &str) -> String {
    let stem = Path::new(label).file_stem().and_then(|s| s.to_str()).unwrap_or("sample").trim();
    if stem.is_empty() { "sample".into() } else { format!("{stem}_edit") }
}

fn inspect_rendered(label: &str, clip: &AudioClip) -> SampleHealthReport {
    let frames = clip.samples.len() / clip.channels.max(1);
    let projected_wav_bytes = 44usize.saturating_add(frames.saturating_mul(clip.channels.max(1)).saturating_mul(2));
    inspect_pcm(label, &clip.samples, clip.sample_rate, clip.channels, projected_wav_bytes, true)
}

impl Application {
    /// Opens the floating Sample Editor for the timeline lane at `lane_row`.
    /// Always loads the true beatmap/skin clip via `clip_for_lane` (never playback-only skin overrides).
    pub fn open_sample_editor_for_lane(&mut self, lane_row: usize) -> Result<(), String> {
        let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let lane = doc.composer.lanes.get(lane_row).ok_or("That lane does not exist.")?.clone();
        let map_path = doc.path.clone();
        let doc_generation = self.doc_session.document_generation;
        let clip = self.clip_for_lane(&lane).cloned().ok_or_else(|| format!("No playable audio clip loaded for {}.", lane_display_label(&lane)))?;
        let can_replace = !matches!(lane, SampleIdentity::Standard { sound: Sound::Slider(_), .. });
        let label = lane_display_label(&lane);
        let target = SampleEditTarget::Lane { map_path, doc_generation, lane, label, can_replace };
        self.open_sample_editor_with_clip(target, clip, SampleEditRecipe::default())
    }

    pub fn open_sample_editor_for_file(&mut self, path: &Path) -> Result<(), String> {
        let clip = dawsu_audio::decode(path)?;
        let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
        let target = SampleEditTarget::StandaloneFile { path: path.to_path_buf(), label };
        self.open_sample_editor_with_clip(target, clip, SampleEditRecipe::default())
    }

    pub(crate) fn open_sample_editor_with_clip(&mut self, target: SampleEditTarget, clip: Arc<AudioClip>, recipe: SampleEditRecipe) -> Result<(), String> {
        let frames = clip.samples.len() / clip.channels.max(1);
        if frames == 0 {
            return Err("Sample has no audio frames.".into());
        }
        let duration_secs = frames as f64 / clip.sample_rate.max(1) as f64;
        if duration_secs > MAX_DURATION_SECS + 1e-6 {
            return Err(format!("Sample is {duration_secs:.1}s long (maximum supported length is {MAX_DURATION_SECS:.0}s)."));
        }

        self.sample_editor_stop();
        self.unload_sample_editor_vst3();
        self.editor_view.sample_editor.clear();
        self.editor_view.sample_editor.open = true;
        self.editor_view.sample_editor.vst.sidecar_available = self.plugins.vst3.is_sidecar_available();
        self.editor_view.sample_editor.target = Some(target);
        self.editor_view.sample_editor.recipe = recipe.sanitized();
        self.editor_view.sample_editor.source_waveform = build_waveform_summary(&clip, 0.0, 1.0, WAVEFORM_COLUMNS);
        self.editor_view.sample_editor.source_clip = Some(clip);
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
        Ok(())
    }

    /// Closes the Sample Editor, cancelling pending renders and stopping only Sample Editor audition playback.
    pub fn close_sample_editor(&mut self) {
        let had_lane = matches!(self.editor_view.sample_editor.target, Some(SampleEditTarget::Lane { .. }));
        self.sample_editor_stop();
        self.unload_sample_editor_vst3();
        if self.editor_view.sample_editor.open || self.editor_view.sample_editor.render_rx.is_some() {
            self.editor_view.sample_editor.clear();
        }
        // The session the pack maker set aside closes too.
        if let Some(aside) = self.editor_view.sample_editor_aside.take() {
            self.editor_view.sample_editor = *aside;
            self.close_sample_editor();
        }
        if had_lane && !self.jobs.async_jobs.mapset_overview.playback.export_preview {
            self.sync_audio();
        }
    }

    /// Live playback-only clip override while the Sample Editor is open for a lane in the active
    /// difficulty and A/B Original is off. Never consulted by Save, Export, Bounce, or RC checks.
    pub(crate) fn sample_editor_live_lane_clip(&self, hits: &dawsu_hitsounding::Hitsounds, played: &SampleIdentity) -> Option<&Arc<AudioClip>> {
        if !self.editor_view.sample_editor.open || self.editor_view.sample_editor.ab_original {
            return None;
        }
        let Some(SampleEditTarget::Lane { doc_generation, lane, .. }) = &self.editor_view.sample_editor.target else {
            return None;
        };
        if *doc_generation != self.doc_session.document_generation {
            return None;
        }
        let target_played = hits.lane(lane)?.plays_as();
        if &target_played != played {
            return None;
        }
        self.editor_view.sample_editor.lane_clip.as_ref()
    }

    pub fn sample_editor_is_open(&self) -> bool {
        self.editor_view.sample_editor.open
    }

    pub fn sample_editor_revision(&self) -> u64 {
        self.editor_view.sample_editor.revision
    }

    pub fn sample_editor_snapshot(&self) -> Option<SampleEditorSnapshot> {
        if !self.editor_view.sample_editor.open {
            return None;
        }
        let target = self.editor_view.sample_editor.target.as_ref()?;
        let source_duration_ms = self.editor_view.sample_editor.source_clip.as_ref().map_or(0.0, |c| c.duration_ms());
        let (is_playing, playhead_frac) = self.sample_editor_playback_state();
        let vst3_slots = self.sample_editor_vst3_slot_views();
        let available_lanes = self
            .doc_session
            .document
            .as_ref()
            .map(|doc| {
                doc.composer
                    .lanes
                    .iter()
                    .enumerate()
                    .filter(|(_, lane)| self.clip_for_lane(lane).is_some())
                    .map(|(row, lane)| (row, lane_display_label(lane)))
                    .collect()
            })
            .unwrap_or_default();
        Some(SampleEditorSnapshot {
            open: true,
            revision: self.editor_view.sample_editor.revision,
            target_label: target.label().to_string(),
            can_replace_lane: target.can_replace_lane() && self.doc_session.document.is_some(),
            can_bounce_new_lane: self.doc_session.document.is_some(),
            recipe: self.editor_view.sample_editor.recipe.clone(),
            is_dirty: !self.editor_view.sample_editor.recipe.is_default() || self.editor_view.sample_editor.layer_b_clip.is_some() || !vst3_slots.is_empty(),
            can_undo: !self.editor_view.sample_editor.undo.is_empty(),
            can_redo: !self.editor_view.sample_editor.redo.is_empty(),
            ab_original: self.editor_view.sample_editor.ab_original,
            looping: self.editor_view.sample_editor.looping,
            is_playing,
            playhead_frac,
            rendering: self.editor_view.sample_editor.render_rx.is_some(),
            error: self.editor_view.sample_editor.error.clone(),
            source_waveform: self.editor_view.sample_editor.source_waveform.clone(),
            edited_waveform: self.editor_view.sample_editor.edited_waveform.clone(),
            layer_b_label: self.editor_view.sample_editor.layer_b_label.clone(),
            layer_b_waveform: self.editor_view.sample_editor.layer_b_waveform.clone(),
            available_lanes,
            metrics: self.editor_view.sample_editor.metrics,
            health: self.editor_view.sample_editor.health.clone(),
            source_duration_ms,
            view_start_frac: self.editor_view.sample_editor.view_start_frac,
            view_end_frac: self.editor_view.sample_editor.view_end_frac,
            leading_silence_trims_nothing: self.leading_silence_trims_nothing(),
            vst3_slots,
            shared_with_mixer: matches!(target, SampleEditTarget::Lane { .. }),
            available_effects: self.sample_editor_available_effects(),
            vst3_sidecar_available: self.editor_view.sample_editor.vst.sidecar_available,
            vst3_loading: self.editor_view.sample_editor.vst.is_loading() || self.jobs.async_jobs.is_adding_mixer_fx(),
            bouncing: self.editor_view.sample_editor.vst.is_bouncing(),
            pending_silent_bounce: self.editor_view.sample_editor.vst.pending_silent_bounce.clone(),
        })
    }

    /// Whether the last render had "Remove leading silence" on and still started at the manual trim
    /// start. Only a finished, error-free, non-silent render counts. With zero-crossing snap and a
    /// manual start above 0 the snap moves the start too, so the answer is unclear: `false`.
    fn leading_silence_trims_nothing(&self) -> bool {
        let editor = &self.editor_view.sample_editor;
        let recipe = &editor.recipe;
        let Some(metrics) = editor.metrics else { return false };
        if !recipe.remove_leading_silence || editor.render_rx.is_some() || editor.error.is_some() || metrics.is_silent {
            return false;
        }
        if recipe.zero_cross_snap && recipe.trim_start_ms > 0.0 {
            return false;
        }
        let manual_start = ((f64::from(recipe.trim_start_ms) * f64::from(metrics.sample_rate)) / 1000.0).round() as usize;
        metrics.trim_start_frame <= manual_start
    }

    /// Updates the Sample Editor recipe without bumping `Application::view_revision`.
    pub fn sample_editor_set_recipe(&mut self, recipe: SampleEditRecipe, record_undo: bool) {
        if !self.editor_view.sample_editor.open {
            return;
        }
        let next = recipe.sanitized();
        if next == self.editor_view.sample_editor.recipe {
            return;
        }
        if record_undo {
            let prev = self.editor_view.sample_editor.recipe.clone();
            self.editor_view.sample_editor.push_undo(prev);
        }
        self.editor_view.sample_editor.recipe = next;
        self.editor_view.sample_editor.error = None;
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    /// Records one undo step for a drag that ended. A drag that changed nothing is no step and keeps Redo.
    pub fn sample_editor_push_undo_checkpoint(&mut self, previous: SampleEditRecipe) {
        let previous = previous.sanitized();
        if self.editor_view.sample_editor.open && previous != self.editor_view.sample_editor.recipe {
            self.editor_view.sample_editor.push_undo(previous);
            self.editor_view.sample_editor.bump();
        }
    }

    pub fn sample_editor_undo(&mut self) {
        if !self.editor_view.sample_editor.open {
            return;
        }
        let Some(prev) = self.editor_view.sample_editor.undo.pop_back() else { return };
        let current = std::mem::replace(&mut self.editor_view.sample_editor.recipe, prev);
        self.editor_view.sample_editor.redo.push(current);
        self.editor_view.sample_editor.error = None;
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    pub fn sample_editor_redo(&mut self) {
        if !self.editor_view.sample_editor.open {
            return;
        }
        let Some(next) = self.editor_view.sample_editor.redo.pop() else { return };
        let current = std::mem::replace(&mut self.editor_view.sample_editor.recipe, next);
        if self.editor_view.sample_editor.undo.len() >= MAX_UNDO_STEPS {
            self.editor_view.sample_editor.undo.pop_front();
        }
        self.editor_view.sample_editor.undo.push_back(current);
        self.editor_view.sample_editor.error = None;
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    pub fn sample_editor_reset(&mut self) {
        if !self.editor_view.sample_editor.open {
            return;
        }
        let had_vst = !self.sample_editor_vst3_slot_views().is_empty()
            || self.editor_view.sample_editor.vst.is_loading()
            || self.editor_view.sample_editor.vst.is_bouncing()
            || self.editor_view.sample_editor.vst.pending_silent_bounce.is_some();
        let had_layer_b = self.editor_view.sample_editor.layer_b_clip.is_some();
        let had_recipe = !self.editor_view.sample_editor.recipe.is_default();
        self.unload_sample_editor_vst3();
        self.editor_view.sample_editor.layer_b_clip = None;
        self.editor_view.sample_editor.layer_b_label = None;
        self.editor_view.sample_editor.layer_b_aligned = None;
        self.editor_view.sample_editor.layer_b_waveform = WaveformSummary::default();
        if had_recipe {
            let prev = self.editor_view.sample_editor.recipe.clone();
            self.editor_view.sample_editor.push_undo(prev);
            self.editor_view.sample_editor.recipe = SampleEditRecipe::default();
        }
        if had_vst || had_layer_b || had_recipe {
            self.editor_view.sample_editor.error = None;
            self.editor_view.sample_editor.bump();
            self.schedule_sample_editor_render();
        }
    }

    pub fn sample_editor_set_ab_original(&mut self, original: bool) {
        if !self.editor_view.sample_editor.open || self.editor_view.sample_editor.ab_original == original {
            return;
        }
        let (was_playing, frac) = self.sample_editor_playback_state();
        self.editor_view.sample_editor.ab_original = original;
        self.editor_view.sample_editor.bump();
        if was_playing {
            self.play_sample_editor_clip_now(frac.unwrap_or(0.0));
        }
        if matches!(self.editor_view.sample_editor.target, Some(SampleEditTarget::Lane { doc_generation, .. }) if doc_generation == self.doc_session.document_generation)
            && !self.jobs.async_jobs.mapset_overview.playback.export_preview
        {
            self.sync_audio();
        }
    }

    pub fn sample_editor_set_looping(&mut self, looping: bool) {
        if !self.editor_view.sample_editor.open || self.editor_view.sample_editor.looping == looping {
            return;
        }
        let (was_playing, frac) = self.sample_editor_playback_state();
        self.editor_view.sample_editor.looping = looping;
        self.editor_view.sample_editor.bump();
        if was_playing {
            self.play_sample_editor_clip_now(frac.unwrap_or(0.0));
        }
    }

    /// Loads a second sample (Layer B) from disk into the open Sample Editor without touching `view_revision`.
    pub fn sample_editor_load_layer_b_file(&mut self, path: &Path) -> Result<(), String> {
        if !self.editor_view.sample_editor.open {
            return Err("Open a sample in the Sample Editor first.".into());
        }
        let clip = dawsu_audio::decode(path)?;
        let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
        self.set_layer_b_clip(clip, label)
    }

    /// Loads a second sample (Layer B) from an existing difficulty lane via `clip_for_lane`.
    pub fn sample_editor_load_layer_b_lane(&mut self, lane_row: usize) -> Result<(), String> {
        if !self.editor_view.sample_editor.open {
            return Err("Open a sample in the Sample Editor first.".into());
        }
        let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let lane = doc.composer.lanes.get(lane_row).ok_or("That lane does not exist.")?.clone();
        let clip = self.clip_for_lane(&lane).cloned().ok_or_else(|| format!("No playable audio clip loaded for {}.", lane_display_label(&lane)))?;
        self.set_layer_b_clip(clip, lane_display_label(&lane))
    }

    fn set_layer_b_clip(&mut self, clip: Arc<AudioClip>, label: String) -> Result<(), String> {
        let frames = clip.samples.len() / clip.channels.max(1);
        if frames == 0 {
            return Err("Layer B sample has no audio frames.".into());
        }
        let duration_secs = frames as f64 / clip.sample_rate.max(1) as f64;
        if duration_secs > MAX_DURATION_SECS + 1e-6 {
            return Err(format!("Layer B sample is {duration_secs:.1}s long (maximum supported length is {MAX_DURATION_SECS:.0}s)."));
        }
        self.editor_view.sample_editor.layer_b_clip = Some(clip);
        self.editor_view.sample_editor.layer_b_label = Some(label);
        self.editor_view.sample_editor.error = None;
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
        Ok(())
    }

    /// Removes Layer B from the Sample Editor and re-renders Layer A alone.
    pub fn sample_editor_clear_layer_b(&mut self) {
        if !self.editor_view.sample_editor.open || self.editor_view.sample_editor.layer_b_clip.is_none() {
            return;
        }
        self.editor_view.sample_editor.layer_b_clip = None;
        self.editor_view.sample_editor.layer_b_label = None;
        self.editor_view.sample_editor.layer_b_aligned = None;
        self.editor_view.sample_editor.layer_b_waveform = WaveformSummary::default();
        self.editor_view.sample_editor.recipe.layer_b = LayerBRecipe::default();
        self.editor_view.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    pub fn sample_editor_set_zoom(&mut self, start_frac: f32, end_frac: f32) {
        if !self.editor_view.sample_editor.open {
            return;
        }
        let s = start_frac.clamp(0.0, 0.99);
        let e = end_frac.clamp((s + 0.01).min(1.0), 1.0);
        self.editor_view.sample_editor.view_start_frac = s;
        self.editor_view.sample_editor.view_end_frac = e;
        if let Some(src) = &self.editor_view.sample_editor.source_clip {
            self.editor_view.sample_editor.source_waveform = build_waveform_summary(src, s, e, WAVEFORM_COLUMNS);
        }
        if let Some(ed) = &self.editor_view.sample_editor.edited_clip {
            self.editor_view.sample_editor.edited_waveform = build_waveform_summary(ed, s, e, WAVEFORM_COLUMNS);
        }
        if let Some(lb) = &self.editor_view.sample_editor.layer_b_aligned {
            self.editor_view.sample_editor.layer_b_waveform = build_waveform_summary(lb, s, e, WAVEFORM_COLUMNS);
        }
        self.editor_view.sample_editor.bump();
    }

    pub fn sample_editor_play_from(&mut self, norm_pos: f32) {
        if !self.editor_view.sample_editor.open {
            return;
        }
        if !self.editor_view.sample_editor.ab_original && self.sample_editor_has_open_vst3_editor() {
            self.editor_view.sample_editor.play_when_ready = Some(norm_pos.clamp(0.0, 1.0));
            self.schedule_sample_editor_render();
            return;
        }
        self.play_sample_editor_clip_now(norm_pos);
    }

    fn play_sample_editor_clip_now(&mut self, norm_pos: f32) {
        if !self.editor_view.sample_editor.open {
            return;
        }
        let clip = if self.editor_view.sample_editor.ab_original {
            self.editor_view.sample_editor.source_clip.clone()
        } else if let Some(ed) = self.editor_view.sample_editor.edited_clip.clone() {
            Some(ed)
        } else {
            self.editor_view.sample_editor.play_when_ready = Some(norm_pos.clamp(0.0, 1.0));
            return;
        };
        let Some(clip) = clip else { return };
        let frames = clip.samples.len() / clip.channels.max(1);
        if frames == 0 {
            return;
        }
        let start_frac = norm_pos.clamp(0.0, 1.0);
        let start_frame = f64::from(start_frac) * (frames.saturating_sub(1)) as f64;
        let looping = self.editor_view.sample_editor.looping;
        self.stop_media_preview();
        self.playback.listen_owner = ListenOwner::SampleEditor;
        if let Some(audio) = &self.playback.audio {
            self.editor_view.sample_editor.headless_playback = None;
            audio.listen_from(Some(clip), start_frame, looping);
        } else {
            let dur_ms = clip.duration_ms().max(1.0);
            let start_ms = f64::from(start_frac) * dur_ms;
            self.editor_view.sample_editor.headless_playback = Some((Instant::now(), start_ms, dur_ms, looping));
        }
        self.editor_view.sample_editor.bump();
    }

    pub fn sample_editor_stop(&mut self) {
        self.editor_view.sample_editor.play_when_ready = None;
        self.editor_view.sample_editor.headless_playback = None;
        if self.playback.listen_owner == ListenOwner::SampleEditor {
            self.playback.listen_owner = ListenOwner::None;
            if let Some(audio) = &self.playback.audio {
                audio.listen(None);
            }
            self.editor_view.sample_editor.bump();
        }
    }

    pub fn sample_editor_toggle_play(&mut self) {
        if self.sample_editor_playback_state().0 {
            self.sample_editor_stop();
        } else {
            self.sample_editor_play_from(0.0);
        }
    }

    fn sample_editor_playback_state(&self) -> (bool, Option<f32>) {
        if self.playback.listen_owner != ListenOwner::SampleEditor {
            return (false, None);
        }
        if let Some(audio) = &self.playback.audio {
            if let Some((pos_ms, dur_ms)) = audio.listen_progress()
                && dur_ms > 0.0
            {
                return (true, Some((pos_ms / dur_ms).clamp(0.0, 1.0) as f32));
            }
            return (false, None);
        }
        if let Some((started, start_ms, dur_ms, looping)) = self.editor_view.sample_editor.headless_playback {
            let elapsed = started.elapsed().as_secs_f64() * 1000.0;
            let pos = start_ms + elapsed;
            if looping && dur_ms > 0.0 {
                return (true, Some(((pos % dur_ms) / dur_ms).clamp(0.0, 1.0) as f32));
            }
            if pos < dur_ms {
                return (true, Some((pos / dur_ms).clamp(0.0, 1.0) as f32));
            }
        }
        (false, None)
    }

    pub(crate) fn schedule_sample_editor_render(&mut self) {
        let Some(source) = self.editor_view.sample_editor.source_clip.clone() else { return };
        if self.editor_view.sample_editor.vst.is_bouncing() {
            self.editor_view.sample_editor.pending_rerender = true;
            return;
        }
        if self.editor_view.sample_editor.render_rx.is_some() {
            self.editor_view.sample_editor.pending_rerender = true;
            self.editor_view.sample_editor.vst.render_cancel.store(true, Ordering::Release);
            return;
        }
        self.editor_view.sample_editor.pending_rerender = false;
        self.editor_view.sample_editor.vst.signal_cancel();
        let cancel = Arc::clone(&self.editor_view.sample_editor.vst.render_cancel);
        self.editor_view.sample_editor.generation = self.editor_view.sample_editor.generation.wrapping_add(1);
        let generation = self.editor_view.sample_editor.generation;
        let recipe = self.editor_view.sample_editor.recipe.clone();
        let layer_b = self.editor_view.sample_editor.layer_b_clip.clone();
        let effects = self.sample_editor_job_effects();
        let label = self.editor_view.sample_editor.target.as_ref().map_or_else(|| "sample.wav".into(), |t| t.label().to_string());
        let view_start = self.editor_view.sample_editor.view_start_frac;
        let view_end = self.editor_view.sample_editor.view_end_frac;
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("dawsu-sample-editor".into()).spawn(move || {
            let outcome = match render_pre_fx(&source, layer_b.as_deref(), &recipe) {
                Err(e) => RenderOutcome { generation, result: RenderResult::Err(e.to_string()), slot_reports: Vec::new() },
                Ok(pre) => match effects.run(pre.clip.clone(), &cancel) {
                    None => RenderOutcome { generation, result: RenderResult::Cancelled, slot_reports: Vec::new() },
                    Some((fx_clip, slot_reports)) => {
                        let without_effects = (!effects.is_empty()).then(|| Arc::new(finalize_post_fx(pre.clone(), None, &recipe).clip));
                        let rendered = finalize_post_fx(pre, (!effects.is_empty()).then_some(fx_clip), &recipe);
                        let waveform = build_waveform_summary(&rendered.clip, view_start, view_end, WAVEFORM_COLUMNS);
                        let layer_b_waveform =
                            rendered.layer_b_aligned.as_ref().map(|b| build_waveform_summary(b, view_start, view_end, WAVEFORM_COLUMNS)).unwrap_or_default();
                        let health = inspect_rendered(&label, &rendered.clip);
                        let clip = Arc::new(rendered.clip);
                        RenderOutcome {
                            generation,
                            result: RenderResult::Ready(Box::new(RenderSuccess {
                                lane_clip: without_effects.unwrap_or_else(|| Arc::clone(&clip)),
                                clip,
                                metrics: rendered.metrics,
                                waveform,
                                layer_b_aligned: rendered.layer_b_aligned.map(Arc::new),
                                layer_b_waveform,
                                view_start,
                                view_end,
                                health,
                            })),
                            slot_reports,
                        }
                    }
                },
            };
            let _ = tx.send(outcome);
        });
        match spawned {
            Ok(_) => self.editor_view.sample_editor.render_rx = Some(rx),
            Err(err) => {
                self.editor_view.sample_editor.error = Some(format!("Sample Editor render worker unavailable: {err}"));
                self.editor_view.sample_editor.bump();
            }
        }
    }

    pub(crate) fn poll_sample_editor(&mut self) {
        self.poll_sample_editor_vst3();
        if self.playback.listen_owner == ListenOwner::SampleEditor && !self.sample_editor_playback_state().0 {
            self.playback.listen_owner = ListenOwner::None;
            self.editor_view.sample_editor.headless_playback = None;
        }
        let received = match self.editor_view.sample_editor.render_rx.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(outcome) => Some(Ok(outcome)),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
            },
            None => None,
        };
        let Some(received) = received else { return };
        let se = &mut self.editor_view.sample_editor;
        se.render_rx = None;
        let mut rendered_ready = false;
        match received {
            Ok(outcome) if outcome.generation == se.generation => {
                se.vst.apply_slot_reports(&outcome.slot_reports);
                match outcome.result {
                    RenderResult::Ready(ok) => {
                        let zoom_changed = (ok.view_start - se.view_start_frac).abs() > 1e-5 || (ok.view_end - se.view_end_frac).abs() > 1e-5;
                        let waveform =
                            if zoom_changed { build_waveform_summary(&ok.clip, se.view_start_frac, se.view_end_frac, WAVEFORM_COLUMNS) } else { ok.waveform };
                        let layer_b_waveform = if zoom_changed {
                            ok.layer_b_aligned
                                .as_ref()
                                .map(|b| build_waveform_summary(b, se.view_start_frac, se.view_end_frac, WAVEFORM_COLUMNS))
                                .unwrap_or_default()
                        } else {
                            ok.layer_b_waveform
                        };
                        se.edited_clip = Some(ok.clip);
                        se.lane_clip = Some(ok.lane_clip);
                        se.metrics = Some(ok.metrics);
                        se.edited_waveform = waveform;
                        se.layer_b_aligned = ok.layer_b_aligned;
                        se.layer_b_waveform = layer_b_waveform;
                        se.health = Some(ok.health);
                        se.error = None;
                        rendered_ready = true;
                    }
                    RenderResult::Cancelled => {}
                    RenderResult::Err(err) => {
                        se.error = Some(err);
                    }
                }
                se.bump();
            }
            Ok(_) => {}
            Err(()) => {
                se.error = Some("Sample render stopped unexpectedly.".into());
                se.bump();
            }
        }
        if rendered_ready && !self.editor_view.sample_editor.ab_original {
            if matches!(self.editor_view.sample_editor.target, Some(SampleEditTarget::Lane { doc_generation, .. }) if doc_generation == self.doc_session.document_generation)
                && !self.jobs.async_jobs.mapset_overview.playback.export_preview
            {
                self.sync_audio();
            }
            if self.editor_view.sample_editor.looping
                && self.editor_view.sample_editor.play_when_ready.is_none()
                && let (true, frac) = self.sample_editor_playback_state()
            {
                self.play_sample_editor_clip_now(frac.unwrap_or(0.0));
            }
        }
        if self.editor_view.sample_editor.pending_rerender {
            self.schedule_sample_editor_render();
        } else if let Some(start_frac) = self.editor_view.sample_editor.play_when_ready.take() {
            self.play_sample_editor_clip_now(start_frac);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::sample_checks::encode_pcm16_wav;
    use crate::tests::{poll_until, until};
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, SliderSound};
    use std::path::PathBuf;
    use std::time::Duration;

    fn sine_wav(freq: f64, frames: usize, amp: f32) -> Vec<u8> {
        let samples: Vec<f32> = (0..frames).map(|i| (2.0 * std::f64::consts::PI * freq * i as f64 / 44_100.0).sin() as f32 * amp).collect();
        encode_pcm16_wav(&samples, 44_100, 1).unwrap()
    }

    pub(crate) fn open_test_map(name: &str) -> (dawsu_test_support::Scratch, Application, PathBuf) {
        let scratch = dawsu_test_support::Scratch::new(name);
        let map_dir = scratch.path("mapset");
        std::fs::create_dir_all(&map_dir).unwrap();
        let osu_path = map_dir.join("test.osu");
        std::fs::write(map_dir.join("normal-hitclap.wav"), sine_wav(440.0, 4410, 0.4)).unwrap();
        std::fs::write(map_dir.join("normal-sliderslide.wav"), sine_wav(220.0, 4410, 0.3)).unwrap();
        let osu = "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle: Test\nArtist: A\nCreator: C\nVersion: Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,1,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";
        std::fs::write(&osu_path, osu).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(crate::OpenSource::Map(osu_path.clone()));
        until(&mut app, "the map", |app| app.document().is_some() && !app.has_active_background_jobs());
        (scratch, app, osu_path)
    }

    fn wait_for_render(app: &mut Application) -> SampleEditorSnapshot {
        poll_until(app, "the render", |app| app.sample_editor_snapshot().is_some_and(|snap| !snap.rendering && snap.metrics.is_some()));
        app.sample_editor_snapshot().unwrap()
    }

    #[test]
    fn ranking_checks_follow_pending_bounce_and_undo() {
        fn short_sample(checks: &mut crate::rc_audit::Checks, app: &Application) -> bool {
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                if let Some(report) = checks.poll(app)
                    && !checks.checking()
                {
                    return report.findings.iter().any(|row| row.message.contains("under 25 ms"));
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let (_scratch, mut app, path) = open_test_map("rc-bounce");
        let original = std::fs::read(&path).unwrap();
        let mut checks = crate::rc_audit::Checks::default();
        assert!(!short_sample(&mut checks, &app));
        let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
        let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).unwrap();
        app.open_sample_editor_for_lane(row).unwrap();
        wait_for_render(&mut app);
        app.sample_editor_set_recipe(SampleEditRecipe { trim_start_ms: 85.0, ..Default::default() }, true);
        wait_for_render(&mut app);
        app.sample_editor_bounce_replace_lane(false).unwrap();
        assert!(short_sample(&mut checks, &app));
        app.undo_with_layout().unwrap();
        assert!(!short_sample(&mut checks, &app));
        assert_eq!(std::fs::read(path).unwrap(), original);
    }

    #[test]
    fn recipe_edits_do_not_bump_view_state_token_and_bounce_reverts_in_one_undo() {
        let (_scratch, mut app, _osu) = open_test_map("se-bounce-undo");
        let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
        let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane");
        let before_clip_len = app.clip_for_lane(&clap).unwrap().samples.len();

        let rev_before = app.editor_view.view_revision;
        app.open_sample_editor_for_lane(row).unwrap();
        let snap1 = wait_for_render(&mut app);
        assert!(snap1.can_replace_lane);
        assert_eq!(app.editor_view.view_revision, rev_before, "opening sample editor must not bump Application::view_revision");

        let rev1 = app.sample_editor_revision();
        app.sample_editor_set_recipe(SampleEditRecipe { gain_db: 6.0, trim_start_ms: 10.0, ..Default::default() }, true);
        let snap2 = wait_for_render(&mut app);
        assert!(app.sample_editor_revision() > rev1);
        assert_eq!(app.editor_view.view_revision, rev_before, "recipe edits must not bump Application::view_revision");
        assert!(snap2.metrics.unwrap().frames < before_clip_len);

        // Bounce & Replace lane updates lane + audio; single Ctrl+Z Undo restores original lane.
        let replaced = app.sample_editor_bounce_replace_lane(false).unwrap();
        assert_ne!(replaced, clap);
        assert!(app.clip_for_lane(&replaced).unwrap().samples.len() < before_clip_len);

        app.undo_with_layout().unwrap();
        assert_eq!(app.clip_for_lane(&clap).unwrap().samples.len(), before_clip_len);
    }

    #[test]
    fn a_drag_that_changes_nothing_keeps_redo() {
        let (_scratch, mut app, osu) = open_test_map("se-empty-drag");
        app.open_sample_editor_for_file(&osu.with_file_name("normal-hitclap.wav")).unwrap();
        app.sample_editor_set_recipe(SampleEditRecipe { gain_db: 4.0, ..Default::default() }, true);
        app.sample_editor_undo();
        let unchanged = app.sample_editor_snapshot().unwrap().recipe;
        assert_eq!(unchanged.gain_db, 0.0);
        app.sample_editor_push_undo_checkpoint(unchanged);
        assert!(!app.sample_editor_snapshot().unwrap().can_undo, "there is nothing to undo");
        app.sample_editor_redo();
        assert_eq!(app.sample_editor_snapshot().unwrap().recipe.gain_db, 4.0, "Redo brings the edit back");
    }

    #[test]
    fn uses_clip_for_lane_even_when_skin_only_enabled_and_refuses_slider_body_replace() {
        let (_scratch, mut app, _osu) = open_test_map("se-skin-slider");
        app.set_skin_sounds_only(true);
        let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
        let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane");
        app.open_sample_editor_for_lane(row).unwrap();
        let snap = wait_for_render(&mut app);
        // Our synthetic normal-hitclap.wav is exactly 4410 frames @ 44.1 kHz (~100 ms).
        assert!((snap.source_duration_ms - 100.0).abs() < 2.0, "expected mapset clip_for_lane (100 ms), got {}", snap.source_duration_ms);

        // Slider body lane must open read-only for replace.
        let slider = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Slider(SliderSound::Slide), index: CustomIndex::new(1) };
        if let Some(srow) = app.document().unwrap().composer.lanes.iter().position(|l| l == &slider) {
            app.open_sample_editor_for_lane(srow).unwrap();
            let ssnap = wait_for_render(&mut app);
            assert!(!ssnap.can_replace_lane);
            assert!(app.sample_editor_bounce_replace_lane(false).is_err());
        }
    }

    #[test]
    fn close_document_tears_down_sample_editor_and_save_wav_writes_valid_file() {
        let (scratch, mut app, _osu) = open_test_map("se-close-save");
        let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
        let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane");
        app.open_sample_editor_for_lane(row).unwrap();
        let _ = wait_for_render(&mut app);
        app.sample_editor_play_from(0.0);
        assert!(app.sample_editor_snapshot().unwrap().is_playing);

        let out_wav = scratch.path("exported_edit.wav");
        app.sample_editor_bounce_save_wav(&out_wav, false).unwrap();
        let decoded = dawsu_audio::decode(&out_wav).unwrap();
        assert_eq!(decoded.sample_rate, 44_100);
        assert!(!decoded.samples.is_empty());

        app.close_document();
        assert!(!app.sample_editor_is_open());
        assert_eq!(app.playback.listen_owner, ListenOwner::None);
    }

    #[test]
    fn phase_d2_and_d3_render_without_bumping_view_revision_and_bounce_cleanly() {
        let (scratch, mut app, _osu) = open_test_map("se-d2-d3-app");
        let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
        let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane");
        let rev_before = app.editor_view.view_revision;
        app.open_sample_editor_for_lane(row).unwrap();
        let _ = wait_for_render(&mut app);

        // Phase D2: pitch + EQ + compressor renders with positive GR and zero view_revision bump.
        let mut eq_bands = default_eq_bands();
        eq_bands[1].gain_db = 4.0;
        app.sample_editor_set_recipe(
            SampleEditRecipe {
                pitch_semitones: 5.0,
                eq_bands,
                comp_enabled: true,
                comp_threshold_db: -24.0,
                comp_ratio: 6.0,
                comp_attack_ms: 1.0,
                ..Default::default()
            },
            true,
        );
        let snap_d2 = wait_for_render(&mut app);
        assert!(snap_d2.metrics.unwrap().comp_peak_gr_db > 1.0);
        assert_eq!(app.editor_view.view_revision, rev_before);

        // Phase D3: load Layer B from disk, apply offset, verify waveform + bounce + clear.
        let layer_b_path = scratch.path("layer_b.wav");
        std::fs::write(&layer_b_path, sine_wav(880.0, 4410, 0.3)).unwrap();
        app.sample_editor_load_layer_b_file(&layer_b_path).unwrap();
        let snap_lb = wait_for_render(&mut app);
        assert_eq!(snap_lb.layer_b_label.as_deref(), Some("layer_b.wav"));
        assert!(!snap_lb.layer_b_waveform.columns.is_empty());
        assert_eq!(app.editor_view.view_revision, rev_before);

        let mut layered_recipe = snap_lb.recipe.clone();
        layered_recipe.layer_b.offset_ms = 25.0;
        app.sample_editor_set_recipe(layered_recipe, true);
        let snap_off = wait_for_render(&mut app);
        assert!(snap_off.metrics.unwrap().duration_ms > 120.0);

        let replaced = app.sample_editor_bounce_replace_lane(false).unwrap();
        assert_ne!(replaced, clap);
        app.sample_editor_clear_layer_b();
        let snap_cleared = wait_for_render(&mut app);
        assert!(snap_cleared.layer_b_label.is_none());
        assert!(snap_cleared.layer_b_waveform.columns.is_empty());
    }

    #[test]
    fn leading_silence_says_nothing_to_trim_only_for_a_fast_onset() {
        let scratch = dawsu_test_support::Scratch::new("se-leading-silence-nothing");
        let fast = scratch.path("fast.wav");
        std::fs::write(&fast, sine_wav(440.0, 4410, 0.4)).unwrap();
        let mut late_samples = vec![0.0f32; 2205];
        late_samples.extend((0..4410).map(|i| (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 44_100.0).sin() as f32 * 0.4));
        let late = scratch.path("late.wav");
        std::fs::write(&late, encode_pcm16_wav(&late_samples, 44_100, 1).unwrap()).unwrap();
        let mut app = Application::headless();

        app.open_sample_editor_for_file(&fast).unwrap();
        assert!(!wait_for_render(&mut app).leading_silence_trims_nothing, "the box is off: no message");
        app.sample_editor_set_recipe(SampleEditRecipe { remove_leading_silence: true, ..Default::default() }, true);
        assert!(wait_for_render(&mut app).leading_silence_trims_nothing, "a fast onset trims nothing");

        app.open_sample_editor_for_file(&late).unwrap();
        wait_for_render(&mut app);
        app.sample_editor_set_recipe(SampleEditRecipe { remove_leading_silence: true, ..Default::default() }, true);
        let snap = wait_for_render(&mut app);
        assert!(snap.metrics.unwrap().trim_start_frame > 0, "50 ms of silence is trimmed");
        assert!(!snap.leading_silence_trims_nothing, "a trimmed start shows no message");
    }

    fn leading_on() -> SampleEditRecipe {
        SampleEditRecipe { remove_leading_silence: true, ..Default::default() }
    }

    #[test]
    fn leading_silence_message_stays_off_for_a_silent_render() {
        let scratch = dawsu_test_support::Scratch::new("se-leading-silence-silent");
        let path = scratch.path("silent.wav");
        std::fs::write(&path, encode_pcm16_wav(&[0.0f32; 4410], 44_100, 1).unwrap()).unwrap();
        let mut app = Application::headless();
        app.open_sample_editor_for_file(&path).unwrap();
        wait_for_render(&mut app);
        app.sample_editor_set_recipe(leading_on(), true);
        let snap = wait_for_render(&mut app);
        assert!(snap.metrics.unwrap().is_silent, "a file of zeros renders silent");
        assert!(!snap.leading_silence_trims_nothing, "a silent render shows no message");
    }

    #[test]
    fn leading_silence_message_waits_for_the_render_to_end() {
        let scratch = dawsu_test_support::Scratch::new("se-leading-silence-rendering");
        let path = scratch.path("fast.wav");
        std::fs::write(&path, sine_wav(440.0, 4410, 0.4)).unwrap();
        let mut app = Application::headless();
        app.open_sample_editor_for_file(&path).unwrap();
        wait_for_render(&mut app);
        app.sample_editor_set_recipe(leading_on(), true);
        // No poll yet: the render is still running and the metrics are from the box-off render.
        let snap = app.sample_editor_snapshot().unwrap();
        assert!(snap.rendering && snap.metrics.is_some());
        assert!(!snap.leading_silence_trims_nothing, "a running render shows no message");
        assert!(wait_for_render(&mut app).leading_silence_trims_nothing, "the finished render shows it");
    }

    #[test]
    fn leading_silence_message_stays_off_after_a_render_error() {
        let scratch = dawsu_test_support::Scratch::new("se-leading-silence-error");
        let path = scratch.path("long.wav");
        // 16 s: stretched x4 it is over the 60 s maximum, so the render fails.
        std::fs::write(&path, sine_wav(440.0, 44_100 * 16, 0.4)).unwrap();
        let mut app = Application::headless();
        app.open_sample_editor_for_file(&path).unwrap();
        wait_for_render(&mut app);
        app.sample_editor_set_recipe(leading_on(), true);
        assert!(wait_for_render(&mut app).leading_silence_trims_nothing, "a fast onset trims nothing");
        app.sample_editor_set_recipe(SampleEditRecipe { time_stretch: 4.0, ..leading_on() }, true);
        let snap = wait_for_render(&mut app);
        assert!(snap.error.is_some(), "the x4 stretch fails");
        assert!(!snap.leading_silence_trims_nothing, "a render error shows no message");
    }

    #[test]
    fn leading_silence_message_shows_for_a_peak_between_minus_90_and_minus_60_db() {
        let scratch = dawsu_test_support::Scratch::new("se-leading-silence-quiet");
        let path = scratch.path("quiet.wav");
        // About -75 dB: not silent (-90 dB), but under the -60 dB onset level, so nothing is trimmed.
        std::fs::write(&path, sine_wav(440.0, 4410, 10f32.powf(-75.0 / 20.0))).unwrap();
        let mut app = Application::headless();
        app.open_sample_editor_for_file(&path).unwrap();
        wait_for_render(&mut app);
        app.sample_editor_set_recipe(leading_on(), true);
        let snap = wait_for_render(&mut app);
        let metrics = snap.metrics.unwrap();
        assert!(!metrics.is_silent, "-75 dB is not silent: {}", metrics.sample_peak_db);
        assert_eq!(metrics.trim_start_frame, 0, "no sample reaches the onset level");
        assert!(snap.leading_silence_trims_nothing, "a quiet sample with no onset trims nothing: the message shows");
    }

    #[test]
    fn leading_silence_message_follows_a_manual_start_above_0() {
        let scratch = dawsu_test_support::Scratch::new("se-leading-silence-manual-start");
        let tone = |i: usize| (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 44_100.0).sin() as f32 * 0.4;
        // 20 ms of silence, then a tone: a manual start of 30 ms is past it, one of 10 ms is not.
        let mut samples = vec![0.0f32; 882];
        samples.extend((0..4410).map(tone));
        let path = scratch.path("late.wav");
        std::fs::write(&path, encode_pcm16_wav(&samples, 44_100, 1).unwrap()).unwrap();
        let mut app = Application::headless();
        app.open_sample_editor_for_file(&path).unwrap();
        wait_for_render(&mut app);

        let leading =
            |trim_start_ms: f32, zero_cross_snap: bool| SampleEditRecipe { remove_leading_silence: true, trim_start_ms, zero_cross_snap, ..Default::default() };
        app.sample_editor_set_recipe(leading(30.0, false), true);
        assert!(wait_for_render(&mut app).leading_silence_trims_nothing, "snap off, start past the onset: nothing to trim");
        app.sample_editor_set_recipe(leading(10.0, false), true);
        assert!(!wait_for_render(&mut app).leading_silence_trims_nothing, "snap off, start before the onset: the silence is trimmed");
        app.sample_editor_set_recipe(leading(30.0, true), true);
        assert!(!wait_for_render(&mut app).leading_silence_trims_nothing, "snap on, start above 0: unclear, so no message");
    }

    #[test]
    fn live_fx_updates_loop_playback_and_map_playback_without_mutating_persisted_lane_clip() {
        let (_scratch, mut app, _) = open_test_map("se-live-fx-loop-and-map");
        let clap = app
            .document()
            .unwrap()
            .composer
            .hitsounds()
            .moment(dawsu_hitsounding::MomentId(0))
            .hits()
            .find(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. }))
            .expect("clap hit on moment 0")
            .clone();
        let clap_row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane row");
        let original_len = app.clip_for_lane(&clap).unwrap().samples.len();

        app.open_sample_editor_for_lane(clap_row).unwrap();
        wait_for_render(&mut app);

        // 1. Start looped audition and change time_stretch -> looping playback hot-swaps to the new duration.
        app.sample_editor_set_looping(true);
        app.sample_editor_play_from(0.0);
        let initial_dur = app.editor_view.sample_editor.headless_playback.expect("headless loop active").2;
        assert!(app.editor_view.sample_editor.headless_playback.unwrap().3, "loop flag active");

        app.sample_editor_set_recipe(SampleEditRecipe { time_stretch: 2.0, ..Default::default() }, true);
        wait_for_render(&mut app);

        let updated = app.editor_view.sample_editor.headless_playback.expect("loop playback stays active after FX render");
        assert!(updated.3, "loop remains active");
        assert!(updated.2 > initial_dur * 1.8, "looping playback hot-swapped to 2x stretched clip: {initial_dur} -> {}", updated.2);

        // 2. Map playback (`playback_clip` / `scheduled_sounds`) and lane audition hear the live edited clip.
        let live_playback_len = app.listen_clip_for_lane(&clap).unwrap().samples.len();
        assert!(live_playback_len > original_len * 18 / 10, "live lane playback uses edited clip");
        let scheduled_clap_len =
            app.scheduled_sounds(app.document().unwrap()).into_iter().find(|s| s.clip.samples.len() == live_playback_len).map(|s| s.clip.samples.len());
        assert_eq!(scheduled_clap_len, Some(live_playback_len), "map playback schedule uses live edited clip");

        // Persisted clip used by Save/Export/Bounce is completely untouched.
        assert_eq!(app.clip_for_lane(&clap).unwrap().samples.len(), original_len);

        // 3. Toggling A/B Original switches map playback back to the original clip immediately.
        app.sample_editor_set_ab_original(true);
        assert_eq!(app.listen_clip_for_lane(&clap).unwrap().samples.len(), original_len);
        app.sample_editor_set_ab_original(false);
        assert_eq!(app.listen_clip_for_lane(&clap).unwrap().samples.len(), live_playback_len);

        // 4. Closing Sample Editor without bouncing reverts map playback to the original clip.
        app.close_sample_editor();
        assert_eq!(app.listen_clip_for_lane(&clap).unwrap().samples.len(), original_len);
    }
}
