//! Layer mixing, pack normalization and Sample Editor edits for VST3 hitsound packs (`vst3_pack.rs`).

use crate::bounce_plan::{self, SILENT_PEAK_THRESHOLD};
use dawsu_audio_instruments::bounce::relative_tail_threshold;
use dawsu_sample_editor::SampleEditRecipe;
use serde_json::Value;
use std::collections::BTreeMap;

/// Minimum per-instrument gain in dB.
pub const GAIN_DB_MIN: f32 = -24.0;
/// Maximum per-instrument gain in dB.
pub const GAIN_DB_MAX: f32 = 12.0;
/// Longest pack sound (ms): as long as the offline renderer records.
pub const MAX_LENGTH_MS: u32 = super::PACK_MAX_MS;
/// Anti-click fade every sound ends with (ms).
const END_FADE_MS: u32 = 10;
/// The end fade of a sound that still rings when the renderer stops (ms).
const RINGING_FADE_MS: u32 = 250;
/// Minimum normalization target ceiling (dBFS).
pub const TARGET_PEAK_MIN_DBFS: f32 = -12.0;
/// Maximum normalization target ceiling (dBFS).
pub const TARGET_PEAK_MAX_DBFS: f32 = 0.0;
/// Default normalization target ceiling (dBFS).
pub const DEFAULT_TARGET_PEAK_DBFS: f32 = -1.0;
/// A tail this far below the sound's peak is inaudible (`-60 dB`).
const TAIL_RATIO: f32 = 0.001;
/// Quietest tail counted as audible (`-80 dBFS`), as the offline renderer's floor.
const TAIL_FLOOR: f32 = 1e-4;
/// One instrument layer rendered and mixed into a [`super::PackFile`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackLayer {
    /// Zero-based MIDI channel (GM drums: 9).
    pub channel: u8,
    /// MIDI pitch (`0..=127`).
    pub note: u8,
    /// MIDI velocity (`1..=127`).
    pub velocity: u8,
    /// Per-instrument gain in dB (`-24.0..=12.0`, default `0.0`), applied before layering.
    pub gain_db: f32,
}

impl PackLayer {
    /// Layer render signature `(channel, note, velocity)` independent of post-render DSP gain.
    pub const fn render_key(self) -> (u8, u8, u8) {
        (self.channel, self.note, self.velocity)
    }
}

/// Pack-wide normalization strategy applied when shaping output files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PackNormalizeMode {
    /// Bring each file to `target_peak_dbfs` plus its loudness gain. The Sample Editor edits come after.
    #[default]
    PerSampleThenGain,
    /// Apply per-instrument gain and shape every file, then uniformly normalize across the whole kit.
    WholeKit,
    /// Apply per-instrument gain and shape every file with no automatic normalization.
    Off,
}

impl PackNormalizeMode {
    pub const ALL: [Self; 3] = [Self::PerSampleThenGain, Self::WholeKit, Self::Off];

    pub const fn label(self) -> &'static str {
        match self {
            Self::PerSampleThenGain => "Per-sample + Gain",
            Self::WholeKit => "Whole-kit",
            Self::Off => "Off",
        }
    }
}

/// Pack-level normalization settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackExportSettings {
    pub normalize_mode: PackNormalizeMode,
    /// Sample-peak ceiling in dBFS (`-12.0..=0.0`, default `-1.0`).
    pub target_peak_dbfs: f32,
}

impl Default for PackExportSettings {
    fn default() -> Self {
        Self { normalize_mode: PackNormalizeMode::PerSampleThenGain, target_peak_dbfs: DEFAULT_TARGET_PEAK_DBFS }
    }
}

/// Shaped output clips for all files in a pack along with the indices of any silent files.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedPack {
    pub clips: Vec<Vec<f32>>,
    pub silent_indices: Vec<usize>,
    /// Files the renderer stopped while they still rang.
    pub cut_indices: Vec<usize>,
}

/// Clamps a dB gain to `[GAIN_DB_MIN, GAIN_DB_MAX]`, treating non-finite values as `0.0`.
pub fn clamp_gain_db(db: f32) -> f32 {
    if db.is_finite() { db.clamp(GAIN_DB_MIN, GAIN_DB_MAX) } else { 0.0 }
}

/// Clamps a normalization ceiling to `[TARGET_PEAK_MIN_DBFS, TARGET_PEAK_MAX_DBFS]`.
pub fn clamp_target_peak_dbfs(dbfs: f32) -> f32 {
    if dbfs.is_finite() { dbfs.clamp(TARGET_PEAK_MIN_DBFS, TARGET_PEAK_MAX_DBFS) } else { DEFAULT_TARGET_PEAK_DBFS }
}

/// Converts decibels to linear amplitude gain (`NaN`/`Inf` -> `1.0`).
pub fn db_to_linear(db: f32) -> f32 {
    if db.is_finite() { 10.0f32.powf(db / 20.0) } else { 1.0 }
}

/// Ensures stereo pair alignment and replaces any `NaN`/`Inf` samples with `0.0`.
pub fn sanitize_stereo(stereo: &mut Vec<f32>) {
    if !stereo.len().is_multiple_of(2) {
        stereo.pop();
    }
    for s in stereo.iter_mut() {
        if !s.is_finite() {
            *s = 0.0;
        }
    }
}

/// Peak absolute sample amplitude across an interleaved stereo buffer (ignoring non-finite values).
pub fn clip_peak(stereo: &[f32]) -> f32 {
    stereo.iter().fold(0.0f32, |acc, &s| if s.is_finite() { acc.max(s.abs()) } else { acc })
}

/// Replaces any non-finite samples with `0.0` and clamps every sample to `[-1.0, 1.0]`.
fn sanitize_and_clamp(stereo: &mut [f32]) {
    for s in stereo.iter_mut() {
        *s = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
    }
}

/// Mixes raw per-layer interleaved stereo buffers using `gains_linear`, sanitizing non-finite
/// inputs and outputs to `0.0` without prematurely clipping headroom before normalization.
pub fn mix_layers(raw_layers: &[Vec<f32>], gains_linear: &[f32]) -> Vec<f32> {
    let max_len = raw_layers.iter().map(|c| c.len() & !1).max().unwrap_or(0);
    let mut out = vec![0.0f32; max_len];
    for (clip, &raw_gain) in raw_layers.iter().zip(gains_linear) {
        let gain = if raw_gain.is_finite() { raw_gain } else { 0.0 };
        let len = clip.len() & !1;
        for (dst, &raw_sample) in out[..len].iter_mut().zip(&clip[..len]) {
            let sample = if raw_sample.is_finite() { raw_sample } else { 0.0 };
            let sum = *dst + sample * gain;
            *dst = if sum.is_finite() { sum } else { 0.0 };
        }
    }
    out
}

/// Fades out the last `fade_ms` linearly to exact silence.
fn fade_end(clip: &mut [f32], sample_rate: u32, fade_ms: u32) {
    let frames = clip.len() / 2;
    let len = ((f64::from(fade_ms) / 1000.0 * f64::from(sample_rate)).round() as usize).min(frames);
    if frames < 2 {
        return;
    }
    let start = frames - len;
    for f in 0..len {
        let gain = if len == frames { 1.0 - (f as f32 / (len - 1) as f32) } else { 1.0 - ((f + 1) as f32 / len as f32) };
        clip[(start + f) * 2] *= gain;
        clip[(start + f) * 2 + 1] *= gain;
    }
}

/// Scales `clip` so its peak lands on `target`; a silent clip stays as it is.
fn scale_peak_to(clip: &mut [f32], target: f32) {
    let peak = clip_peak(clip);
    if peak >= SILENT_PEAK_THRESHOLD {
        let gain = target / peak;
        clip.iter_mut().for_each(|s| *s *= gain);
    }
}

fn loudest_layer_db(file: &super::PackFile) -> f32 {
    file.layers.iter().map(|l| clamp_gain_db(l.gain_db)).fold(f32::NEG_INFINITY, f32::max)
}

/// The peak a file gets from pack normalization, `None` when its own level is kept.
fn target_peak(file: &super::PackFile, export_settings: PackExportSettings) -> Option<f32> {
    (export_settings.normalize_mode == PackNormalizeMode::PerSampleThenGain && !file.layers.is_empty())
        .then(|| db_to_linear(clamp_target_peak_dbfs(export_settings.target_peak_dbfs) + loudest_layer_db(file)))
}

/// How loud the loudest of one drum's sounds is before its own gain: they are all brought up by the
/// same amount, so a ghost note stays softer than the main hit. `None` when all are silent.
pub fn piece_level<'a>(files: impl IntoIterator<Item = (&'a super::PackFile, &'a [Vec<f32>])>) -> Option<f32> {
    let level = |(file, raw_layers): (&super::PackFile, &[Vec<f32>])| {
        if let [only] = raw_layers {
            return clip_peak(only);
        }
        let gains: Vec<f32> = file.layers.iter().map(|l| db_to_linear(clamp_gain_db(l.gain_db))).collect();
        clip_peak(&mix_layers(raw_layers, &gains)) / db_to_linear(loudest_layer_db(file))
    };
    files.into_iter().filter(|(file, _)| !file.layers.is_empty()).map(level).max_by(f32::total_cmp).filter(|&peak| peak >= SILENT_PEAK_THRESHOLD)
}

/// One file before its Sample Editor edits, and whether the renderer cut an audible tail.
#[derive(Debug, Clone, PartialEq)]
pub struct PackSource {
    pub pcm_stereo: Vec<f32>,
    pub cut: bool,
}

/// Mixes a file's layers into the sound the Sample Editor opens. Preview and export both start
/// here, so what the mapper hears is what is exported. `piece_level` is the [`piece_level`] of the
/// drum the file belongs to.
pub fn pack_source(
    file: &super::PackFile,
    raw_layers: &[Vec<f32>],
    sample_rate: u32,
    export_settings: PackExportSettings,
    piece_level: Option<f32>,
) -> PackSource {
    let gains: Vec<f32> = file.layers.iter().map(|l| db_to_linear(clamp_gain_db(l.gain_db))).collect();
    let mut clip = mix_layers(raw_layers, &gains);
    sanitize_stereo(&mut clip);
    let frames_of = |ms: u32| (f64::from(ms) / 1000.0 * f64::from(sample_rate.max(1))).round() as usize;
    let max = frames_of(MAX_LENGTH_MS);
    // Raw clips end where they fall silent, so one that fills the render was still ringing. The
    // window reaches past the renderer's 3 ms closing fade; audible is relative to the peak,
    // because normalization lifts a quiet cymbal's tail.
    let audible = relative_tail_threshold(&clip, TAIL_RATIO, TAIL_FLOOR);
    let full = clip.len() / 2 + frames_of(10) >= max;
    clip.truncate(max * 2);
    let end = (clip.len() / 2).saturating_sub(frames_of(20)) * 2;
    let cut = full && clip[end..].iter().any(|v| v.abs() >= audible);
    fade_end(&mut clip, sample_rate, if cut { RINGING_FADE_MS } else { END_FADE_MS });
    dawsu_audio::hit_start::cut_leading_silence(&mut clip, 2);
    match (target_peak(file, export_settings), piece_level) {
        (Some(_), Some(level)) => {
            let gain = db_to_linear(clamp_target_peak_dbfs(export_settings.target_peak_dbfs)) / level;
            clip.iter_mut().for_each(|s| *s *= gain);
        }
        (Some(target), None) => scale_peak_to(&mut clip, target),
        (None, _) => {}
    }
    PackSource { pcm_stereo: clip, cut }
}

/// A file's edits without a trim that would leave nothing of it. A group edit can set a trim made
/// for a long cymbal on a short hi-hat. `frames` is the length of its [`pack_source`].
pub fn fitted_recipe(recipe: &SampleEditRecipe, frames: usize, sample_rate: u32) -> SampleEditRecipe {
    let length = (frames as f64 * 1000.0 / f64::from(sample_rate.max(1))) as f32;
    let mut recipe = recipe.sanitized();
    recipe.trim_end_ms = recipe.trim_end_ms.filter(|&end| end < length);
    if recipe.trim_start_ms + 1.0 > recipe.trim_end_ms.unwrap_or(length) {
        recipe.trim_start_ms = 0.0;
    }
    recipe
}

/// Mixes, edits and normalizes every file of the pack.
pub fn shape_pack_clips(
    files: &[super::PackFile],
    raw_layer_clips: &[Vec<Vec<f32>>],
    sample_rate: u32,
    export_settings: PackExportSettings,
) -> Result<ShapedPack, String> {
    let mut clips = Vec::with_capacity(files.len());
    let mut cut_indices = Vec::new();
    let raw_of = |idx: usize| raw_layer_clips.get(idx).map_or(&[][..], Vec::as_slice);
    let mut levels: BTreeMap<&str, Option<f32>> = BTreeMap::new();
    for piece in files.iter().filter_map(|f| f.piece.as_deref()) {
        levels
            .entry(piece)
            .or_insert_with(|| piece_level(files.iter().enumerate().filter(|(_, f)| f.piece.as_deref() == Some(piece)).map(|(i, f)| (f, raw_of(i)))));
    }
    for (idx, file) in files.iter().enumerate() {
        let level = file.piece.as_deref().and_then(|piece| levels[piece]);
        let source = pack_source(file, raw_of(idx), sample_rate, export_settings, level);
        let recipe = fitted_recipe(&file.recipe, source.pcm_stereo.len() / 2, sample_rate);
        // An end the mapper trimmed is a choice, not a cut.
        if source.cut && recipe.trim_end_ms.is_none() {
            cut_indices.push(idx);
        }
        if source.pcm_stereo.is_empty() {
            clips.push(Vec::new());
            continue;
        }
        // Exactly what the Sample Editor plays, its safety limiter included.
        let clip = dawsu_audio::AudioClip { samples: source.pcm_stereo, channels: 2, sample_rate };
        let edited = dawsu_sample_editor::render_sample(&clip, &recipe).map_err(|e| format!("{}: {e}", file.file_name))?;
        clips.push(edited.clip.samples);
    }
    if export_settings.normalize_mode == PackNormalizeMode::WholeKit {
        bounce_plan::uniform_batch_normalize(&mut clips, clamp_target_peak_dbfs(export_settings.target_peak_dbfs));
    }
    clips.iter_mut().for_each(|clip| sanitize_and_clamp(clip));
    let silent_indices = (0..clips.len()).filter(|&i| clip_peak(&clips[i]) < SILENT_PEAK_THRESHOLD).collect();
    Ok(ShapedPack { clips, silent_indices, cut_indices })
}

/// Copies what changed from `old` to `new` onto `target` and leaves its other edits alone, so one
/// control can be changed on many sounds. Gain moves by the same amount and keeps their balance.
pub fn apply_recipe_change(target: &SampleEditRecipe, old: &SampleEditRecipe, new: &SampleEditRecipe) -> SampleEditRecipe {
    fn merge(target: &mut Value, old: &Value, new: &Value) {
        match (target, old, new) {
            (Value::Object(t), Value::Object(o), Value::Object(n)) => {
                for (key, value) in n {
                    if let (Some(t), Some(o)) = (t.get_mut(key), o.get(key)) {
                        merge(t, o, value);
                    }
                }
            }
            (Value::Array(t), Value::Array(o), Value::Array(n)) if t.len() == n.len() && o.len() == n.len() => {
                t.iter_mut().zip(o).zip(n).for_each(|((t, o), n)| merge(t, o, n));
            }
            (t, o, n) if o != n => *t = n.clone(),
            _ => {}
        }
    }
    let (target, old, new) = (&target.sanitized(), &old.sanitized(), &new.sanitized());
    let as_value = |r: &SampleEditRecipe| serde_json::to_value(r).unwrap_or_default();
    let mut merged = as_value(target);
    merge(&mut merged, &as_value(old), &as_value(new));
    let mut merged: SampleEditRecipe = serde_json::from_value(merged).unwrap_or_else(|_| target.clone());
    merged.gain_db = target.gain_db + (new.gain_db - old.gain_db);
    merged.sanitized()
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/vst3_pack_dsp.rs"]
mod tests;
