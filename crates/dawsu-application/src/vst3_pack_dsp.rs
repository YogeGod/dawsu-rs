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

/// Converts linear amplitude to dBFS (`<= 0` or non-finite -> `-inf`).
pub fn linear_to_dbfs(linear: f32) -> f32 {
    if linear.is_finite() && linear > 0.0 { 20.0 * linear.log10() } else { f32::NEG_INFINITY }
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

/// RMS amplitude across an interleaved stereo buffer (treating non-finite values as `0.0`).
pub fn clip_rms(stereo: &[f32]) -> f32 {
    if stereo.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = stereo
        .iter()
        .map(|&s| {
            let v = if s.is_finite() { f64::from(s) } else { 0.0 };
            v * v
        })
        .sum();
    (sum_sq / stereo.len() as f64).sqrt() as f32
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
mod tests {
    use super::*;
    use crate::bounce_plan::vst3_pack::PackFile;

    fn make_file(name: &str, layers: Vec<PackLayer>, recipe: SampleEditRecipe) -> PackFile {
        PackFile {
            file_name: name.into(),
            slot_key: format!("BeatmapFile|{name}"),
            names: (0..layers.len()).map(|i| format!("Inst {i}")).collect(),
            layers,
            recipe,
            piece: None,
        }
    }

    fn layer(note: u8, gain_db: f32) -> PackLayer {
        PackLayer { channel: 9, note, velocity: 100, gain_db }
    }

    fn constant_stereo(frames: usize, amp: f32) -> Vec<f32> {
        vec![amp; frames * 2]
    }

    #[test]
    fn per_sample_then_gain_minus_6_db_is_half_peak_of_0_db() {
        let rate = RATE;
        let recipe = SampleEditRecipe::default();
        let f_zero = make_file("kick.wav", vec![layer(36, 0.0)], recipe.clone());
        let f_minus6 = make_file("snare.wav", vec![layer(38, -6.0206)], recipe.clone());
        let raw = vec![vec![tone(200, 0.2)], vec![tone(200, 0.2)]];
        let export = PackExportSettings { normalize_mode: PackNormalizeMode::PerSampleThenGain, target_peak_dbfs: -1.0 };

        let shaped = shape_pack_clips(&[f_zero, f_minus6], &raw, rate, export).unwrap();
        assert!(shaped.silent_indices.is_empty());
        let p0 = clip_peak(&shaped.clips[0]);
        let p1 = clip_peak(&shaped.clips[1]);
        let target = db_to_linear(-1.0);
        assert!((p0 - target).abs() < 1e-4, "0 dB should hit target ceiling {target}, got {p0}");
        assert!((p1 - target * 0.5).abs() < 1e-3, "-6 dB should be half the peak of 0 dB ({} vs {})", p1, target * 0.5);
    }

    #[test]
    fn per_sample_then_gain_positive_boost_clamps_safely_at_unity() {
        let rate = 1_000;
        let recipe = SampleEditRecipe::default();
        let f = make_file("kick.wav", vec![layer(36, 6.0)], recipe.clone());
        let raw = vec![vec![constant_stereo(200, 0.25)]];
        let export = PackExportSettings { normalize_mode: PackNormalizeMode::PerSampleThenGain, target_peak_dbfs: -1.0 };

        let shaped = shape_pack_clips(&[f], &raw, rate, export).unwrap();
        assert!(shaped.clips[0].iter().all(|s| s.is_finite() && (-1.0..=1.0).contains(s)));
        assert!(clip_peak(&shaped.clips[0]) <= db_to_linear(-0.3) + 1e-4, "+6 dB from -1 dBFS meets the safety limiter, as in the preview");
    }

    #[test]
    fn layered_files_respect_per_instrument_gain_across_all_normalize_modes() {
        let rate = 1_000;
        let recipe = SampleEditRecipe::default();
        // Non-overlapping impulses so we can read each layer's exact peak after mixing:
        // Layer 0 active in frames 0..50 at 0.4; Layer 1 active in frames 50..100 at 0.4.
        let mut l0 = vec![0.0f32; 100 * 2];
        let mut l1 = vec![0.0f32; 100 * 2];
        for f in 0..50 {
            l0[f * 2] = 0.4;
            l0[f * 2 + 1] = 0.4;
        }
        for f in 50..100 {
            l1[f * 2] = 0.4;
            l1[f * 2 + 1] = 0.4;
        }
        // Layer 0 at -3 dB, Layer 1 at -9.0206 dB (6.0206 dB quieter -> exact 0.5 ratio).
        let file = make_file("drum-hitnormal.wav", vec![layer(36, -3.0), layer(35, -9.0206)], recipe.clone());

        for mode in PackNormalizeMode::ALL {
            let export = PackExportSettings { normalize_mode: mode, target_peak_dbfs: -1.0 };
            let shaped = shape_pack_clips(std::slice::from_ref(&file), &[vec![l0.clone(), l1.clone()]], rate, export).unwrap();
            assert!(shaped.silent_indices.is_empty(), "mode {mode:?} should not be silent");
            let clip = &shaped.clips[0];
            let p_layer0 = clip_peak(&clip[..50 * 2]);
            let p_layer1 = clip_peak(&clip[50 * 2..]);
            assert!(((p_layer1 / p_layer0) - 0.5).abs() < 1e-3, "mode {mode:?}: layer 1 should be 6 dB below layer 0 ({p_layer1} / {p_layer0})");
            if mode == PackNormalizeMode::PerSampleThenGain {
                let want = db_to_linear(-4.0); // target -1.0 dBFS + max_layer_gain -3.0 dB
                assert!((p_layer0 - want).abs() < 1e-3, "PerSampleThenGain max layer peak should land at -4 dBFS ({want}), got {p_layer0}");
            }
        }
    }

    #[test]
    fn whole_kit_preserves_relative_loudness_and_gain_tweaks_across_files() {
        let rate = 1_000;
        let recipe = SampleEditRecipe::default();
        // File 0 natural peak 0.8 at 0 dB -> 0.8
        // File 1 natural peak 0.4 at 0 dB -> 0.4 (half of File 0)
        // File 2 natural peak 0.4 at +6.0206 dB -> ~0.8 (matches File 0 after per-instrument gain!)
        let files = vec![
            make_file("kick.wav", vec![layer(36, 0.0)], recipe.clone()),
            make_file("hat.wav", vec![layer(42, 0.0)], recipe.clone()),
            make_file("snare.wav", vec![layer(38, 6.0206)], recipe.clone()),
        ];
        let raw = vec![vec![constant_stereo(100, 0.8)], vec![constant_stereo(100, 0.4)], vec![constant_stereo(100, 0.4)]];
        let export = PackExportSettings { normalize_mode: PackNormalizeMode::WholeKit, target_peak_dbfs: -1.0 };

        let shaped = shape_pack_clips(&files, &raw, rate, export).unwrap();
        assert!(shaped.silent_indices.is_empty());
        let p_kick = clip_peak(&shaped.clips[0]);
        let p_hat = clip_peak(&shaped.clips[1]);
        let p_snare = clip_peak(&shaped.clips[2]);
        let target = db_to_linear(-1.0);
        assert!((p_kick - target).abs() < 1e-3, "loudest file hits target ceiling");
        assert!(((p_hat / p_kick) - 0.5).abs() < 1e-3, "natural relative loudness preserved");
        assert!((p_snare - p_kick).abs() < 1e-3, "per-instrument +6 dB gain lifts snare to match kick");
    }

    const RATE: u32 = 44_100;

    fn tone(ms: usize, amp: f32) -> Vec<f32> {
        (0..RATE as usize * ms / 1000).flat_map(|i| [amp * (i as f32 * 0.06).sin(); 2]).collect()
    }

    fn off() -> PackExportSettings {
        PackExportSettings { normalize_mode: PackNormalizeMode::Off, ..Default::default() }
    }

    #[test]
    fn an_edited_file_exports_what_the_sample_editor_plays() {
        let mut recipe = SampleEditRecipe { comp_enabled: true, fade_in_ms: 12.0, trim_start_ms: 20.0, ..Default::default() };
        recipe.eq_bands[0].gain_db = -6.0;
        let file = make_file("kit.wav", vec![layer(36, 0.0)], recipe.clone());
        let raw = vec![tone(400, 0.7)];
        // Without edits and boosted into the limiter, too.
        let loud = make_file("loud.wav", vec![layer(36, 9.0)], SampleEditRecipe::default());
        for (file, export) in [(&file, off()), (&file, PackExportSettings::default()), (&loud, PackExportSettings::default())] {
            let samples = pack_source(file, &raw, RATE, export, None).pcm_stereo;
            let clip = dawsu_audio::AudioClip { samples: samples.clone(), channels: 2, sample_rate: RATE };
            let heard = dawsu_sample_editor::render_sample(&clip, &file.recipe).unwrap();
            let exported = shape_pack_clips(std::slice::from_ref(file), std::slice::from_ref(&raw), RATE, export).unwrap();
            assert!(exported.clips[0] == heard.clip.samples && exported.clips[0] != samples);
        }
    }

    #[test]
    fn per_sample_brings_the_sound_to_the_target_peak_and_the_editor_gain_counts_from_there() {
        let peak = |gain_db: f32| {
            let file = make_file("kick.wav", vec![layer(36, 0.0)], SampleEditRecipe { gain_db, ..Default::default() });
            clip_peak(&shape_pack_clips(&[file], &[vec![tone(400, 0.05)]], RATE, PackExportSettings::default()).unwrap().clips[0])
        };
        assert!((peak(0.0) - db_to_linear(-1.0)).abs() < 1e-3, "{}", peak(0.0));
        assert!((peak(-6.0) - db_to_linear(-7.0)).abs() < 2e-3, "{}", peak(-6.0));
    }

    #[test]
    fn the_sounds_of_one_drum_keep_their_loudness_against_each_other() {
        let of = |piece: Option<&str>, name: &str, gain_db: f32| PackFile {
            piece: piece.map(Into::into),
            ..make_file(name, vec![layer(38, gain_db)], SampleEditRecipe::default())
        };
        let peaks = |files: &[PackFile]| -> Vec<f32> {
            let raw = [vec![tone(400, 0.8)], vec![tone(400, 0.2)], vec![tone(400, 0.1)]];
            shape_pack_clips(files, &raw[..files.len()], RATE, PackExportSettings::default()).unwrap().clips.iter().map(|c| clip_peak(c)).collect()
        };
        let target = db_to_linear(-1.0);
        let near = |a: f32, b: f32| assert!((a - b).abs() < 2e-3, "{a} is not {b}");
        let snare = peaks(&[of(Some("Snare"), "hit.wav", 0.0), of(Some("Snare"), "ghost.wav", 0.0), of(None, "kick.wav", 0.0)]);
        near(snare[0], target);
        near(snare[1], target / 4.0);
        near(snare[2], target);
        // Turning the main hit down leaves the ghost note alone.
        let turned = peaks(&[of(Some("Snare"), "hit.wav", -6.0206), of(Some("Snare"), "ghost.wav", 0.0)]);
        near(turned[0], target / 2.0);
        near(turned[1], target / 4.0);
        let apart = peaks(&[of(Some("Snare"), "hit.wav", 0.0), of(Some("Ride"), "bell.wav", 0.0)]);
        near(apart[1], target);
    }

    #[test]
    fn a_trim_made_for_a_long_sound_never_silences_a_short_one() {
        let hat = |start: f32, end: Option<f32>| {
            let recipe = SampleEditRecipe { trim_start_ms: start, trim_end_ms: end, ..Default::default() };
            let file = make_file("hat.wav", vec![layer(42, 0.0)], recipe);
            let shaped = shape_pack_clips(&[file], &[vec![tone(120, 0.5)]], RATE, off()).unwrap();
            assert!(shaped.silent_indices.is_empty());
            shaped.clips[0].len() / 2 * 1000 / RATE as usize
        };
        assert!((119..=120).contains(&hat(500.0, None)), "a start past its end is left out");
        assert!((119..=120).contains(&hat(0.0, Some(2_000.0))));
        assert!((44..=56).contains(&hat(80.0, Some(50.0))));
        assert!((95..=105).contains(&hat(20.0, None)), "a trim that fits is kept");
        // The length counts without the silence the instrument plays before the hit.
        let mut late = vec![0.0; RATE as usize / 1000 * 60 * 2];
        late.extend(tone(80, 0.5));
        let file = make_file("hat.wav", vec![layer(42, 0.0)], SampleEditRecipe { trim_start_ms: 100.0, ..Default::default() });
        let clip = &shape_pack_clips(&[file], &[vec![late]], RATE, off()).unwrap().clips[0];
        assert!((79..=80).contains(&(clip.len() / 2 * 1000 / RATE as usize)), "{}", clip.len());
    }

    #[test]
    fn a_cymbal_that_rings_for_nine_seconds_is_kept_whole() {
        let file = make_file("crash.wav", vec![layer(49, 0.0)], SampleEditRecipe::default());
        let source = pack_source(&file, &[constant_stereo(9_000, 0.5)], 1_000, off(), None);
        assert!(!source.cut);
        assert_eq!(source.pcm_stereo.len(), 9_000 * 2);
        assert!((source.pcm_stereo[8_985 * 2] - 0.5).abs() < 1e-6, "only the 10 ms end fade");
    }

    #[test]
    fn a_sound_still_ringing_at_the_render_limit_is_reported_and_fades_out_gently() {
        let file = make_file("crash.wav", vec![layer(49, 0.0)], SampleEditRecipe::default());
        // Soft raw render: the tail is under -60 dBFS but only 40 dB below the hit, so it is heard once normalized.
        let mut soft = constant_stereo(10_000, 0.0005);
        soft[..20].fill(0.05);
        assert!(pack_source(&file, &[soft], 1_000, off(), None).cut);
        let clip = pack_source(&file, &[constant_stereo(10_000, 0.5)], 1_000, off(), None);
        assert!(clip.cut);
        assert!((clip.pcm_stereo[9_740 * 2] - 0.5).abs() < 1e-6, "untouched before the fade");
        assert!((clip.pcm_stereo[9_875 * 2] - 0.25).abs() < 0.01, "halfway down a 250 ms fade");
        // Trimming the end shorter is the mapper's choice, so nothing is reported.
        let raw = vec![vec![tone(10_000, 0.5)]];
        let mut file = file;
        assert_eq!(shape_pack_clips(std::slice::from_ref(&file), &raw, RATE, off()).unwrap().cut_indices, [0]);
        file.recipe.trim_end_ms = Some(800.0);
        assert!(shape_pack_clips(&[file], &raw, RATE, off()).unwrap().cut_indices.is_empty());
    }

    #[test]
    fn a_full_length_render_with_an_inaudible_end_is_not_reported() {
        // A loud kick layered with a quiet cymbal that is inaudible next to it after 10 s.
        let kick = constant_stereo(400, 0.9);
        let mut cymbal = constant_stereo(10_000, 0.0002);
        cymbal[..200].fill(0.05);
        let file = make_file("kick.wav", vec![layer(36, 0.0), layer(49, 0.0)], SampleEditRecipe::default());
        for mode in PackNormalizeMode::ALL {
            let export = PackExportSettings { normalize_mode: mode, ..Default::default() };
            let shaped = shape_pack_clips(std::slice::from_ref(&file), &[vec![kick.clone(), cymbal.clone()]], 1_000, export).unwrap();
            assert!(shaped.cut_indices.is_empty(), "{mode:?}");
        }
        let mut silence_after = constant_stereo(10_000, 0.0);
        silence_after[..5_000 * 2].fill(0.5);
        assert!(!pack_source(&file, &[silence_after], 1_000, off(), None).cut);
    }

    #[test]
    fn a_group_edit_copies_only_the_changed_control_and_keeps_the_balance() {
        let old = SampleEditRecipe { fade_in_ms: 3.0, gain_db: 1.0, ..Default::default() };
        let mut new = SampleEditRecipe { fade_out_ms: 40.0, gain_db: -2.0, trim_end_ms: Some(500.0), ..old.clone() };
        new.eq_bands[2].gain_db = 4.0;
        let mut other = SampleEditRecipe { reverse: true, gain_db: -5.0, ..Default::default() };
        other.eq_bands[0].gain_db = 6.0;
        let merged = apply_recipe_change(&other, &old, &new);
        let mut want = SampleEditRecipe { reverse: true, gain_db: -8.0, fade_out_ms: 40.0, trim_end_ms: Some(500.0), ..Default::default() };
        want.eq_bands[0].gain_db = 6.0;
        want.eq_bands[2].gain_db = 4.0;
        assert_eq!(merged, want);
        assert_eq!(apply_recipe_change(&other, &new, &new), other, "no change, no edit");
        let broken = SampleEditRecipe { fade_in_ms: f32::NAN, gain_db: f32::NAN, ..new.clone() };
        let merged = apply_recipe_change(&other, &old, &broken);
        assert_eq!((merged.fade_out_ms, merged.gain_db), (40.0, -6.0), "one broken value does not drop the rest");
    }

    #[test]
    fn non_finite_inputs_are_sanitized_to_zero_before_and_after_dsp() {
        let rate = 1_000;
        let recipe = SampleEditRecipe::default();
        let file = make_file("kick.wav", vec![layer(36, f32::NAN)], recipe.clone());
        let mut raw_clip = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0];
        raw_clip.extend(constant_stereo(60, 0.5));
        raw_clip.push(f32::NAN); // odd trailing sample too

        for mode in PackNormalizeMode::ALL {
            let export = PackExportSettings { normalize_mode: mode, target_peak_dbfs: f32::NAN };
            let shaped = shape_pack_clips(std::slice::from_ref(&file), &[vec![raw_clip.clone()]], rate, export).unwrap();
            assert!(shaped.silent_indices.is_empty(), "valid frames survive sanitization in {mode:?}");
            assert!(shaped.clips[0].len().is_multiple_of(2));
            assert!(shaped.clips[0].iter().all(|s| s.is_finite() && (-1.0..=1.0).contains(s)), "all samples finite & clamped in {mode:?}");
        }
    }
}
