//! Non-modal Sample Editor session state, coalesced async rendering, auditioning,
//! live osu! RC inspection, and Undo-backed bounce actions.

use crate::Application;
use crate::lane_edit::StagedSample;
use crate::media_preview::ListenOwner;
use crate::sample_checks::{SampleHealthReport, encode_pcm16_wav, inspect_pcm, silent_wav_44};
use dawsu_audio::AudioClip;
use dawsu_foundation::{SampleIdentity, Sound};
pub use dawsu_sample_editor::{
    FadeCurve, LayerBRecipe, MAX_DURATION_SECS, MAX_STRETCHED_DURATION_SECS, NormalizeMode, OSU_SAFE_TRUE_PEAK_DB, SampleEditError, SampleEditRecipe,
    SampleMetrics, WaveformSummary, build_waveform_summary, render_sample, render_sample_with_layer,
};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Instant;

const MAX_UNDO_STEPS: usize = 64;
const WAVEFORM_COLUMNS: usize = 512;

/// Sentinel error returned when bouncing silent output (`peak < -90 dBFS`) without explicit confirmation.
pub const SILENT_OUTPUT_CONFIRM_ERR: &str = "Output is silent (below -90 dBFS). Confirm to bounce a standard 44-byte silent WAV.";

/// Origin of the sample currently loaded in the Sample Editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SampleEditTarget {
    Lane { map_path: PathBuf, doc_generation: u64, lane: SampleIdentity, label: String, can_replace: bool },
    StandaloneFile { path: PathBuf, label: String },
}

impl SampleEditTarget {
    pub fn label(&self) -> &str {
        match self {
            SampleEditTarget::Lane { label, .. } | SampleEditTarget::StandaloneFile { label, .. } => label,
        }
    }

    pub fn can_replace_lane(&self) -> bool {
        matches!(self, SampleEditTarget::Lane { can_replace: true, .. })
    }
}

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
    /// within 0.5 ms of the trim start (or the trim result is unclear, then `false`).
    pub leading_silence_trims_nothing: bool,
}

struct RenderOutcome {
    generation: u64,
    result: Result<RenderSuccess, String>,
}

struct RenderSuccess {
    clip: Arc<AudioClip>,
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
    open: bool,
    revision: u64,
    generation: u64,
    target: Option<SampleEditTarget>,
    source_clip: Option<Arc<AudioClip>>,
    source_waveform: WaveformSummary,
    edited_clip: Option<Arc<AudioClip>>,
    edited_waveform: WaveformSummary,
    layer_b_clip: Option<Arc<AudioClip>>,
    layer_b_label: Option<String>,
    layer_b_aligned: Option<Arc<AudioClip>>,
    layer_b_waveform: WaveformSummary,
    metrics: Option<SampleMetrics>,
    health: Option<SampleHealthReport>,
    recipe: SampleEditRecipe,
    undo: VecDeque<SampleEditRecipe>,
    redo: Vec<SampleEditRecipe>,
    ab_original: bool,
    looping: bool,
    view_start_frac: f32,
    view_end_frac: f32,
    error: Option<String>,
    render_rx: Option<mpsc::Receiver<RenderOutcome>>,
    pending_rerender: bool,
    play_when_ready: Option<f32>,
    headless_playback: Option<(Instant, f64, f64, bool)>,
}

impl SampleEditorState {
    pub(crate) fn is_rendering(&self) -> bool {
        self.render_rx.is_some()
    }

    fn bump(&mut self) {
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
        self.generation = self.generation.wrapping_add(1);
        self.target = None;
        self.source_clip = None;
        self.source_waveform = WaveformSummary::default();
        self.edited_clip = None;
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
        self.bump();
    }
}

fn lane_display_label(lane: &SampleIdentity) -> String {
    match lane {
        SampleIdentity::File(name) => Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| name.clone()),
        SampleIdentity::Standard { set, sound, index } => {
            dawsu_hitsounding::rules::sample_file_name(*set, *sound, *index).unwrap_or_else(|| format!("{set:?}-{sound:?}"))
        }
    }
}

fn clean_stem(label: &str) -> String {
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
        let doc = self.document.as_ref().ok_or("Open a difficulty first.")?;
        let lane = doc.composer.lanes.get(lane_row).ok_or("That lane does not exist.")?.clone();
        let map_path = doc.path.clone();
        let doc_generation = self.document_generation;
        let clip = self.clip_for_lane(&lane).cloned().ok_or_else(|| format!("No playable audio clip loaded for {}.", lane_display_label(&lane)))?;
        let can_replace = !matches!(lane, SampleIdentity::Standard { sound: Sound::Slider(_), .. });
        let label = lane_display_label(&lane);
        let target = SampleEditTarget::Lane { map_path, doc_generation, lane, label, can_replace };
        self.open_sample_editor_with_clip(target, clip)
    }

    /// Opens the floating Sample Editor for a standalone audio file on disk.
    pub fn open_sample_editor_for_file(&mut self, path: &Path) -> Result<(), String> {
        let clip = dawsu_audio::decode(path)?;
        let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
        let target = SampleEditTarget::StandaloneFile { path: path.to_path_buf(), label };
        self.open_sample_editor_with_clip(target, clip)
    }

    fn open_sample_editor_with_clip(&mut self, target: SampleEditTarget, clip: Arc<AudioClip>) -> Result<(), String> {
        let frames = clip.samples.len() / clip.channels.max(1);
        if frames == 0 {
            return Err("Sample has no audio frames.".into());
        }
        let duration_secs = frames as f64 / clip.sample_rate.max(1) as f64;
        if duration_secs > MAX_DURATION_SECS + 1e-6 {
            return Err(format!("Sample is {duration_secs:.1}s long (maximum supported length is {MAX_DURATION_SECS:.0}s)."));
        }

        self.sample_editor_stop();
        self.sample_editor.clear();
        self.sample_editor.open = true;
        self.sample_editor.target = Some(target);
        self.sample_editor.source_waveform = build_waveform_summary(&clip, 0.0, 1.0, WAVEFORM_COLUMNS);
        self.sample_editor.source_clip = Some(clip);
        self.sample_editor.bump();
        self.schedule_sample_editor_render();
        Ok(())
    }

    /// Closes the Sample Editor, cancelling pending renders and stopping only Sample Editor audition playback.
    pub fn close_sample_editor(&mut self) {
        self.sample_editor_stop();
        if self.sample_editor.open || self.sample_editor.render_rx.is_some() {
            self.sample_editor.clear();
        }
    }

    pub fn sample_editor_is_open(&self) -> bool {
        self.sample_editor.open
    }

    pub fn sample_editor_revision(&self) -> u64 {
        self.sample_editor.revision
    }

    pub fn sample_editor_snapshot(&self) -> Option<SampleEditorSnapshot> {
        if !self.sample_editor.open {
            return None;
        }
        let target = self.sample_editor.target.as_ref()?;
        let source_duration_ms = self.sample_editor.source_clip.as_ref().map_or(0.0, |c| c.duration_ms());
        let (is_playing, playhead_frac) = self.sample_editor_playback_state();
        let available_lanes = self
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
            revision: self.sample_editor.revision,
            target_label: target.label().to_string(),
            can_replace_lane: target.can_replace_lane() && self.document.is_some(),
            can_bounce_new_lane: self.document.is_some(),
            recipe: self.sample_editor.recipe.clone(),
            is_dirty: !self.sample_editor.recipe.is_default() || self.sample_editor.layer_b_clip.is_some(),
            can_undo: !self.sample_editor.undo.is_empty(),
            can_redo: !self.sample_editor.redo.is_empty(),
            ab_original: self.sample_editor.ab_original,
            looping: self.sample_editor.looping,
            is_playing,
            playhead_frac,
            rendering: self.sample_editor.render_rx.is_some(),
            error: self.sample_editor.error.clone(),
            source_waveform: self.sample_editor.source_waveform.clone(),
            edited_waveform: self.sample_editor.edited_waveform.clone(),
            layer_b_label: self.sample_editor.layer_b_label.clone(),
            layer_b_waveform: self.sample_editor.layer_b_waveform.clone(),
            available_lanes,
            metrics: self.sample_editor.metrics,
            health: self.sample_editor.health.clone(),
            source_duration_ms,
            view_start_frac: self.sample_editor.view_start_frac,
            view_end_frac: self.sample_editor.view_end_frac,
            leading_silence_trims_nothing: self.leading_silence_trims_nothing(),
        })
    }

    /// Whether the last render had "Remove leading silence" on and still started at the manual trim
    /// start. Only a finished, error-free, non-silent render counts. With zero-crossing snap and a
    /// manual start above 0 the snap moves the start too, so the answer is unclear: `false`.
    fn leading_silence_trims_nothing(&self) -> bool {
        let editor = &self.sample_editor;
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
        if !self.sample_editor.open {
            return;
        }
        let next = recipe.sanitized();
        if next == self.sample_editor.recipe {
            return;
        }
        if record_undo {
            let prev = self.sample_editor.recipe.clone();
            self.sample_editor.push_undo(prev);
        }
        self.sample_editor.recipe = next;
        self.sample_editor.error = None;
        self.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    /// Records a single undo checkpoint explicitly (e.g. when a slider drag starts).
    pub fn sample_editor_push_undo_checkpoint(&mut self, previous: SampleEditRecipe) {
        if self.sample_editor.open {
            self.sample_editor.push_undo(previous.sanitized());
            self.sample_editor.bump();
        }
    }

    pub fn sample_editor_undo(&mut self) {
        if !self.sample_editor.open {
            return;
        }
        let Some(prev) = self.sample_editor.undo.pop_back() else { return };
        let current = std::mem::replace(&mut self.sample_editor.recipe, prev);
        self.sample_editor.redo.push(current);
        self.sample_editor.error = None;
        self.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    pub fn sample_editor_redo(&mut self) {
        if !self.sample_editor.open {
            return;
        }
        let Some(next) = self.sample_editor.redo.pop() else { return };
        let current = std::mem::replace(&mut self.sample_editor.recipe, next);
        if self.sample_editor.undo.len() >= MAX_UNDO_STEPS {
            self.sample_editor.undo.pop_front();
        }
        self.sample_editor.undo.push_back(current);
        self.sample_editor.error = None;
        self.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    pub fn sample_editor_reset(&mut self) {
        self.sample_editor_set_recipe(SampleEditRecipe::default(), true);
    }

    pub fn sample_editor_set_ab_original(&mut self, original: bool) {
        if !self.sample_editor.open || self.sample_editor.ab_original == original {
            return;
        }
        let was_playing = self.sample_editor_playback_state().0;
        self.sample_editor.ab_original = original;
        self.sample_editor.bump();
        if was_playing {
            self.sample_editor_play_from(0.0);
        }
    }

    pub fn sample_editor_set_looping(&mut self, looping: bool) {
        if !self.sample_editor.open || self.sample_editor.looping == looping {
            return;
        }
        self.sample_editor.looping = looping;
        self.sample_editor.bump();
    }

    /// Loads a second sample (Layer B) from disk into the open Sample Editor without touching `view_revision`.
    pub fn sample_editor_load_layer_b_file(&mut self, path: &Path) -> Result<(), String> {
        if !self.sample_editor.open {
            return Err("Open a sample in the Sample Editor first.".into());
        }
        let clip = dawsu_audio::decode(path)?;
        let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
        self.set_layer_b_clip(clip, label)
    }

    /// Loads a second sample (Layer B) from an existing difficulty lane via `clip_for_lane`.
    pub fn sample_editor_load_layer_b_lane(&mut self, lane_row: usize) -> Result<(), String> {
        if !self.sample_editor.open {
            return Err("Open a sample in the Sample Editor first.".into());
        }
        let doc = self.document.as_ref().ok_or("Open a difficulty first.")?;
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
        self.sample_editor.layer_b_clip = Some(clip);
        self.sample_editor.layer_b_label = Some(label);
        self.sample_editor.error = None;
        self.sample_editor.bump();
        self.schedule_sample_editor_render();
        Ok(())
    }

    /// Removes Layer B from the Sample Editor and re-renders Layer A alone.
    pub fn sample_editor_clear_layer_b(&mut self) {
        if !self.sample_editor.open || self.sample_editor.layer_b_clip.is_none() {
            return;
        }
        self.sample_editor.layer_b_clip = None;
        self.sample_editor.layer_b_label = None;
        self.sample_editor.layer_b_aligned = None;
        self.sample_editor.layer_b_waveform = WaveformSummary::default();
        self.sample_editor.recipe.layer_b = LayerBRecipe::default();
        self.sample_editor.bump();
        self.schedule_sample_editor_render();
    }

    pub fn sample_editor_set_zoom(&mut self, start_frac: f32, end_frac: f32) {
        if !self.sample_editor.open {
            return;
        }
        let s = start_frac.clamp(0.0, 0.99);
        let e = end_frac.clamp((s + 0.01).min(1.0), 1.0);
        self.sample_editor.view_start_frac = s;
        self.sample_editor.view_end_frac = e;
        if let Some(src) = &self.sample_editor.source_clip {
            self.sample_editor.source_waveform = build_waveform_summary(src, s, e, WAVEFORM_COLUMNS);
        }
        if let Some(ed) = &self.sample_editor.edited_clip {
            self.sample_editor.edited_waveform = build_waveform_summary(ed, s, e, WAVEFORM_COLUMNS);
        }
        if let Some(lb) = &self.sample_editor.layer_b_aligned {
            self.sample_editor.layer_b_waveform = build_waveform_summary(lb, s, e, WAVEFORM_COLUMNS);
        }
        self.sample_editor.bump();
    }

    pub fn sample_editor_play_from(&mut self, norm_pos: f32) {
        if !self.sample_editor.open {
            return;
        }
        let clip = if self.sample_editor.ab_original {
            self.sample_editor.source_clip.clone()
        } else if let Some(ed) = self.sample_editor.edited_clip.clone() {
            Some(ed)
        } else {
            self.sample_editor.play_when_ready = Some(norm_pos.clamp(0.0, 1.0));
            return;
        };
        let Some(clip) = clip else { return };
        let frames = clip.samples.len() / clip.channels.max(1);
        if frames == 0 {
            return;
        }
        let start_frac = norm_pos.clamp(0.0, 1.0);
        let start_frame = f64::from(start_frac) * (frames.saturating_sub(1)) as f64;
        let looping = self.sample_editor.looping;
        self.stop_media_preview();
        self.listen_owner = ListenOwner::SampleEditor;
        if let Some(audio) = &self.audio {
            self.sample_editor.headless_playback = None;
            audio.listen_from(Some(clip), start_frame, looping);
        } else {
            let dur_ms = clip.duration_ms().max(1.0);
            let start_ms = f64::from(start_frac) * dur_ms;
            self.sample_editor.headless_playback = Some((Instant::now(), start_ms, dur_ms, looping));
        }
        self.sample_editor.bump();
    }

    pub fn sample_editor_stop(&mut self) {
        self.sample_editor.play_when_ready = None;
        self.sample_editor.headless_playback = None;
        if self.listen_owner == ListenOwner::SampleEditor {
            self.listen_owner = ListenOwner::None;
            if let Some(audio) = &self.audio {
                audio.listen(None);
            }
            self.sample_editor.bump();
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
        if self.listen_owner != ListenOwner::SampleEditor {
            return (false, None);
        }
        if let Some(audio) = &self.audio {
            if let Some((pos_ms, dur_ms)) = audio.listen_progress()
                && dur_ms > 0.0
            {
                return (true, Some((pos_ms / dur_ms).clamp(0.0, 1.0) as f32));
            }
            return (false, None);
        }
        if let Some((started, start_ms, dur_ms, looping)) = self.sample_editor.headless_playback {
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

    fn schedule_sample_editor_render(&mut self) {
        let Some(source) = self.sample_editor.source_clip.clone() else { return };
        if self.sample_editor.render_rx.is_some() {
            self.sample_editor.pending_rerender = true;
            return;
        }
        self.sample_editor.pending_rerender = false;
        self.sample_editor.generation = self.sample_editor.generation.wrapping_add(1);
        let generation = self.sample_editor.generation;
        let recipe = self.sample_editor.recipe.clone();
        let layer_b = self.sample_editor.layer_b_clip.clone();
        let label = self.sample_editor.target.as_ref().map_or_else(|| "sample.wav".into(), |t| t.label().to_string());
        let view_start = self.sample_editor.view_start_frac;
        let view_end = self.sample_editor.view_end_frac;
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("dawsu-sample-editor".into()).spawn(move || {
            let result = render_sample_with_layer(&source, layer_b.as_deref(), &recipe).map_err(|e| e.to_string()).map(|rendered| {
                let waveform = build_waveform_summary(&rendered.clip, view_start, view_end, WAVEFORM_COLUMNS);
                let layer_b_waveform =
                    rendered.layer_b_aligned.as_ref().map(|b| build_waveform_summary(b, view_start, view_end, WAVEFORM_COLUMNS)).unwrap_or_default();
                let health = inspect_rendered(&label, &rendered.clip);
                RenderSuccess {
                    clip: Arc::new(rendered.clip),
                    metrics: rendered.metrics,
                    waveform,
                    layer_b_aligned: rendered.layer_b_aligned.map(Arc::new),
                    layer_b_waveform,
                    view_start,
                    view_end,
                    health,
                }
            });
            let _ = tx.send(RenderOutcome { generation, result });
        });
        match spawned {
            Ok(_) => self.sample_editor.render_rx = Some(rx),
            Err(err) => {
                self.sample_editor.error = Some(format!("Sample Editor render worker unavailable: {err}"));
                self.sample_editor.bump();
            }
        }
    }

    pub(crate) fn poll_sample_editor(&mut self) {
        if self.listen_owner == ListenOwner::SampleEditor && !self.sample_editor_playback_state().0 {
            self.listen_owner = ListenOwner::None;
            self.sample_editor.headless_playback = None;
        }
        let received = match self.sample_editor.render_rx.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(outcome) => Some(Ok(outcome)),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
            },
            None => None,
        };
        let Some(received) = received else { return };
        self.sample_editor.render_rx = None;
        match received {
            Ok(outcome) if outcome.generation == self.sample_editor.generation => {
                match outcome.result {
                    Ok(ok) => {
                        let zoom_changed =
                            (ok.view_start - self.sample_editor.view_start_frac).abs() > 1e-5 || (ok.view_end - self.sample_editor.view_end_frac).abs() > 1e-5;
                        let waveform = if zoom_changed {
                            build_waveform_summary(&ok.clip, self.sample_editor.view_start_frac, self.sample_editor.view_end_frac, WAVEFORM_COLUMNS)
                        } else {
                            ok.waveform
                        };
                        let layer_b_waveform = if zoom_changed {
                            ok.layer_b_aligned
                                .as_ref()
                                .map(|b| build_waveform_summary(b, self.sample_editor.view_start_frac, self.sample_editor.view_end_frac, WAVEFORM_COLUMNS))
                                .unwrap_or_default()
                        } else {
                            ok.layer_b_waveform
                        };
                        self.sample_editor.edited_clip = Some(ok.clip);
                        self.sample_editor.metrics = Some(ok.metrics);
                        self.sample_editor.edited_waveform = waveform;
                        self.sample_editor.layer_b_aligned = ok.layer_b_aligned;
                        self.sample_editor.layer_b_waveform = layer_b_waveform;
                        self.sample_editor.health = Some(ok.health);
                        self.sample_editor.error = None;
                    }
                    Err(err) => {
                        self.sample_editor.error = Some(err);
                    }
                }
                self.sample_editor.bump();
            }
            Ok(_) => {}
            Err(()) => {
                self.sample_editor.error = Some("Sample render stopped unexpectedly.".into());
                self.sample_editor.bump();
            }
        }
        if self.sample_editor.pending_rerender {
            self.schedule_sample_editor_render();
        } else if let Some(start_frac) = self.sample_editor.play_when_ready.take() {
            self.sample_editor_play_from(start_frac);
        }
    }

    fn render_and_encode_current(&self, allow_silent: bool) -> Result<(Vec<u8>, Arc<AudioClip>), String> {
        let source = self.sample_editor.source_clip.as_ref().ok_or("No sample loaded in Sample Editor.")?;
        let rendered = render_sample_with_layer(source, self.sample_editor.layer_b_clip.as_deref(), &self.sample_editor.recipe).map_err(|e| e.to_string())?;
        if rendered.metrics.is_silent {
            if !allow_silent {
                return Err(SILENT_OUTPUT_CONFIRM_ERR.into());
            }
            let bytes = silent_wav_44(rendered.clip.sample_rate, rendered.clip.channels);
            let clip = Arc::new(AudioClip { samples: Vec::new(), channels: rendered.clip.channels, sample_rate: rendered.clip.sample_rate });
            return Ok((bytes, clip));
        }
        let bytes = encode_pcm16_wav(&rendered.clip.samples, rendered.clip.sample_rate, rendered.clip.channels)?;
        Ok((bytes, Arc::new(rendered.clip)))
    }

    /// Bounces the edited sample into its target lane via Undo-backed pending staging.
    pub fn sample_editor_bounce_replace_lane(&mut self, allow_silent: bool) -> Result<SampleIdentity, String> {
        if self.is_busy() || self.is_stroke_open() {
            return Err("Finish the current operation before bouncing a sample.".into());
        }
        let (map_path, doc_generation, expected_lane, can_replace) = match self.sample_editor.target.as_ref() {
            Some(SampleEditTarget::Lane { map_path, doc_generation, lane, can_replace, .. }) => (map_path.clone(), *doc_generation, lane.clone(), *can_replace),
            Some(SampleEditTarget::StandaloneFile { .. }) => {
                return Err("Standalone files cannot replace a lane directly; use Bounce to new lane or Save WAV copy.".into());
            }
            None => return Err("Open a sample in the Sample Editor first.".into()),
        };
        if !can_replace {
            return Err("Slider body samples cannot be replaced here; use Bounce to new lane or Save WAV copy.".into());
        }
        let lane_row = {
            let doc = self.document.as_ref().ok_or("Open a difficulty first.")?;
            if doc.path != map_path || self.document_generation != doc_generation {
                return Err("The open difficulty changed while editing this sample.".into());
            }
            doc.composer.lanes.iter().position(|l| l == &expected_lane).ok_or("The target lane was removed or changed.")?
        };

        let (bytes, clip) = self.render_and_encode_current(allow_silent)?;
        let groups = self.drum_row_groups.clone();
        let replacement = self.replace_lane_with_staged(lane_row, StagedSample { ext: "wav".into(), bytes, clip }, groups.as_ref())?;
        if let Some(doc) = self.document.as_ref()
            && let Some(row) = doc.composer.lanes.iter().position(|l| l == &replacement)
        {
            self.active_lane = row;
        }
        if let Some(SampleEditTarget::Lane { lane, label, .. }) = self.sample_editor.target.as_mut() {
            *lane = replacement.clone();
            *label = lane_display_label(&replacement);
        }
        self.status = "Bounced edited sample into lane (Ctrl+Z to undo)".into();
        self.sync_audio();
        self.refresh_recovery_edit();
        self.bump_view_revision();
        self.sample_editor.bump();
        Ok(replacement)
    }

    /// Bounces the edited sample into a brand-new custom lane in the active difficulty.
    pub fn sample_editor_bounce_to_new_lane(&mut self, allow_silent: bool) -> Result<SampleIdentity, String> {
        if self.is_busy() || self.is_stroke_open() {
            return Err("Finish the current operation before bouncing a sample.".into());
        }
        if self.document.is_none() {
            return Err("Open a difficulty first.".into());
        }
        let stem = self.sample_editor.target.as_ref().map(|t| clean_stem(t.label())).ok_or("Open a sample in the Sample Editor first.")?;
        let (bytes, clip) = self.render_and_encode_current(allow_silent)?;
        let (name, _) = {
            let doc = self.document.as_ref().ok_or("Open a difficulty first.")?;
            crate::layers::create_custom_file_name(doc, &stem, "wav", &bytes)?
        };
        let identity = SampleIdentity::File(name.clone());
        self.document.as_mut().ok_or("Open a difficulty first.")?.pending.add(&name, &bytes)?;
        self.register_samples(vec![(name.clone(), clip)], false);
        if let Some(doc) = self.document.as_mut() {
            doc.composer.history.update_external(|hits| hits.set_lane_hidden(&identity, true));
            doc.composer.show_lane(&identity);
        }
        self.restore_active_lane(Some(identity.clone()));
        self.status = format!("Bounced edited sample to new lane {name}");
        self.sync_audio();
        self.refresh_recovery_edit();
        self.bump_view_revision();
        Ok(identity)
    }

    /// Writes the edited sample as a 16-bit PCM WAV file via atomic `safe_write`.
    pub fn sample_editor_bounce_save_wav(&mut self, dest: &Path, allow_silent: bool) -> Result<(), String> {
        let (bytes, _) = self.render_and_encode_current(allow_silent)?;
        dawsu_foundation::safe_write::write_new(dest, &bytes).map_err(|e| format!("Saving {}: {e}", dest.display()))?;
        let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dest.display().to_string());
        self.record_output_save(format!("Saved edited WAV to {name}"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, SliderSound};
    use std::time::Duration;

    fn sine_wav(freq: f64, frames: usize, amp: f32) -> Vec<u8> {
        let samples: Vec<f32> = (0..frames).map(|i| (2.0 * std::f64::consts::PI * freq * i as f64 / 44_100.0).sin() as f32 * amp).collect();
        encode_pcm16_wav(&samples, 44_100, 1).unwrap()
    }

    fn open_test_map(name: &str) -> (dawsu_test_support::Scratch, Application, PathBuf) {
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
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.document().is_none() || app.has_active_background_jobs() {
            app.poll();
            assert!(Instant::now() < deadline, "timed out opening map");
            std::thread::sleep(Duration::from_millis(5));
        }
        (scratch, app, osu_path)
    }

    fn wait_for_render(app: &mut Application) -> SampleEditorSnapshot {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.poll();
            if let Some(snap) = app.sample_editor_snapshot()
                && !snap.rendering
                && snap.metrics.is_some()
            {
                return snap;
            }
            assert!(Instant::now() < deadline, "timed out waiting for sample editor render");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn ranking_checks_follow_pending_bounce_and_undo() {
        fn short_sample(checks: &mut crate::rc_audit::Checks, app: &Application) -> bool {
            let deadline = Instant::now() + Duration::from_secs(10);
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

        let rev_before = app.view_revision;
        app.open_sample_editor_for_lane(row).unwrap();
        let snap1 = wait_for_render(&mut app);
        assert!(snap1.can_replace_lane);
        assert_eq!(app.view_revision, rev_before, "opening sample editor must not bump Application::view_revision");

        let rev1 = app.sample_editor_revision();
        app.sample_editor_set_recipe(SampleEditRecipe { gain_db: 6.0, trim_start_ms: 10.0, ..Default::default() }, true);
        let snap2 = wait_for_render(&mut app);
        assert!(app.sample_editor_revision() > rev1);
        assert_eq!(app.view_revision, rev_before, "recipe edits must not bump Application::view_revision");
        assert!(snap2.metrics.unwrap().frames < before_clip_len);

        // Bounce & Replace lane updates lane + audio; single Ctrl+Z Undo restores original lane.
        let replaced = app.sample_editor_bounce_replace_lane(false).unwrap();
        assert_ne!(replaced, clap);
        assert!(app.clip_for_lane(&replaced).unwrap().samples.len() < before_clip_len);

        app.undo_with_layout().unwrap();
        assert_eq!(app.clip_for_lane(&clap).unwrap().samples.len(), before_clip_len);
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
        assert_eq!(app.listen_owner, ListenOwner::None);
    }

    #[test]
    fn phase_d2_and_d3_render_without_bumping_view_revision_and_bounce_cleanly() {
        let (scratch, mut app, _osu) = open_test_map("se-d2-d3-app");
        let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
        let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane");
        let rev_before = app.view_revision;
        app.open_sample_editor_for_lane(row).unwrap();
        let _ = wait_for_render(&mut app);

        // Phase D2: pitch + EQ + compressor renders with positive GR and zero view_revision bump.
        app.sample_editor_set_recipe(
            SampleEditRecipe {
                pitch_semitones: 5.0,
                eq_mid_db: 4.0,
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
        assert_eq!(app.view_revision, rev_before);

        // Phase D3: load Layer B from disk, apply offset, verify waveform + bounce + clear.
        let layer_b_path = scratch.path("layer_b.wav");
        std::fs::write(&layer_b_path, sine_wav(880.0, 4410, 0.3)).unwrap();
        app.sample_editor_load_layer_b_file(&layer_b_path).unwrap();
        let snap_lb = wait_for_render(&mut app);
        assert_eq!(snap_lb.layer_b_label.as_deref(), Some("layer_b.wav"));
        assert!(!snap_lb.layer_b_waveform.columns.is_empty());
        assert_eq!(app.view_revision, rev_before);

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
}
