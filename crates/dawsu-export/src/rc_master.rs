//! Ranking Criteria mastering for the mix files dawsu! makes: headroom instead of clipping, the
//! official 44-byte blank for a silent file, and each file's own leading silence trimmed, with
//! notes for what could not be fixed.
//!
//! Default osu! sounds and files passed through as they are never come here: they stay byte copies.

use crate::mixdown::{MIX_CHANNELS, MIX_SAMPLE_RATE, MixFormat, encode_format, mix};
use dawsu_audio::{AudioClip, ScheduledSound};
use dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV;
use std::path::Path;
use std::sync::Arc;

/// Below -90 dBFS a mix is silent and becomes the 44-byte blank.
pub const SILENCE_PEAK: f32 = 3.162_277_7e-5;
/// Below this peak (-40 dBFS, Mapset Verifier's silence line) a mix is kept but noted.
pub const QUIET_PEAK: f32 = 0.01;
/// Leading samples under -60 dBFS count as silence for the trim.
pub const TRIM_THRESHOLD: f32 = 1.0e-3;
/// The loudest part should start within 5 ms (measured where the file first reaches half its peak).
pub const MAX_IMPACT_MS: f64 = 5.0;
/// A non-silent file is at least 25 ms long and 1024 bytes (osu!stable skips smaller files).
pub const MIN_DURATION_MS: f64 = 25.0;
pub const MIN_FILE_BYTES: usize = 1024;
/// Highest true peak a WAV mix keeps: -0.3 dBTP.
pub const WAV_CEILING: f32 = 0.966_050_9;
/// Highest true peak an OGG mix keeps: -1.0 dBTP, room for the encoder's overshoot.
pub const OGG_CEILING: f32 = 0.891_250_9;

/// What mastering did to one file, or could not fix, for the review and Save lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MixNotes {
    /// Leading silence cut from the start of the file.
    pub trimmed_ms: f64,
    /// Where the file first reaches half its peak, when that is still later than 5 ms.
    pub late_impact_ms: Option<f64>,
    /// The file peaks below 1 %: kept, not swapped for the blank.
    pub quiet: bool,
    /// How much quieter than drawn the sound plays, after headroom the volume could not make up.
    pub quieter_db: f32,
}

/// One file after mastering, before encoding.
pub struct Finished {
    pub pcm: Vec<f32>,
    /// The same sound as 2.4.0 wrote it, with up to 0.5 ms of silence before the hit, when that differs.
    pub with_margin: Option<Vec<f32>>,
    pub silent: bool,
    pub notes: MixNotes,
}

pub const fn ceiling(format: MixFormat) -> f32 {
    match format {
        MixFormat::OggVorbis => OGG_CEILING,
        MixFormat::Wav16 | MixFormat::Wav32f => WAV_CEILING,
    }
}

/// The cues mixed like `mix`, but never clamped: when the mix could reach full scale, every gain
/// is divided by a power of two and the result multiplied back, so the overshoot stays measurable.
/// A mix that stays under full scale is `mix`'s exact output.
pub fn mix_unclamped(cues: Vec<ScheduledSound>, cancel: &dyn Fn() -> bool) -> Result<Vec<f32>, String> {
    let worst: f32 = cues.iter().map(|cue| cue.gain.abs() * cue.clip.samples.iter().fold(0.0_f32, |p, s| if s.is_finite() { p.max(s.abs()) } else { p })).sum();
    if worst < 0.999 {
        return mix(cues, cancel);
    }
    // Twice the worst sum leaves room for interpolation overshoot; a power of two scales exactly.
    let factor = 2.0_f32.powi((worst * 2.0).log2().ceil() as i32);
    let quiet = cues.into_iter().map(|cue| ScheduledSound { gain: cue.gain / factor, ..cue }).collect();
    Ok(mix(quiet, cancel)?.into_iter().map(|sample| sample * factor).collect())
}

/// The true peak of interleaved mix PCM.
pub fn true_peak(pcm: &[f32]) -> f32 {
    dawsu_audio::true_peak_4x_interleaved(pcm, MIX_CHANNELS, 0, pcm.len() / MIX_CHANNELS)
}

/// How far a file must be turned down so its true peak stays at or under `ceiling` (1 = not at all).
pub fn headroom(pcm: &[f32], ceiling: f32) -> f32 {
    let peak = true_peak(pcm);
    if peak > ceiling { ceiling / peak } else { 1.0 }
}

fn frames_for_ms(ms: f64) -> usize {
    (ms * f64::from(MIX_SAMPLE_RATE) / 1000.0).round() as usize
}

fn ms_for_frames(frames: usize) -> f64 {
    frames as f64 * 1000.0 / f64::from(MIX_SAMPLE_RATE)
}

fn first_frame(pcm: &[f32], level: f32) -> Option<usize> {
    pcm.chunks(MIX_CHANNELS).position(|frame| frame.iter().any(|sample| sample.abs() >= level))
}

/// Turns `pcm` down by `scale`, then trims its own leading silence, notes a late
/// impact or a quiet file, and pads it to 25 ms and 1024 bytes. A silent result is marked for the blank.
pub fn finish(mut pcm: Vec<f32>, scale: f32) -> Finished {
    for sample in &mut pcm {
        if !sample.is_finite() {
            *sample = 0.0;
        }
        if scale < 1.0 {
            *sample *= scale;
        }
    }
    pcm.truncate(pcm.len() / MIX_CHANNELS * MIX_CHANNELS);
    let peak = pcm.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
    let mut notes = MixNotes::default();
    if peak < SILENCE_PEAK {
        return Finished { pcm: Vec::new(), with_margin: None, silent: true, notes };
    }
    notes.quiet = peak < QUIET_PEAK;
    // No margin before the hit: half a ms already shows as a 1 ms delay in Mapset Verifier. A few
    // frames are the wave's own start, so a file on time stays as it is.
    // Relative to the peak, so the cut never reaches into the attack of a quiet file.
    let start = first_frame(&pcm, TRIM_THRESHOLD.min(peak * TRIM_THRESHOLD)).filter(|&first| first > dawsu_audio::hit_start::ON_TIME_FRAMES).unwrap_or(0);
    let margin_start = first_frame(&pcm, TRIM_THRESHOLD).map_or(0, |first| first.saturating_sub(frames_for_ms(0.5)));
    let mut with_margin = (margin_start != start).then(|| pcm[margin_start * MIX_CHANNELS..].to_vec());
    pcm.drain(..start * MIX_CHANNELS);
    notes.trimmed_ms = ms_for_frames(start);
    let impact = ms_for_frames(first_frame(&pcm, peak * 0.5).unwrap_or(0));
    notes.late_impact_ms = (impact > MAX_IMPACT_MS).then_some(impact);
    let min_frames = frames_for_ms(MIN_DURATION_MS).max((MIN_FILE_BYTES - STANDARD_SILENT_WAV.len()).div_ceil(MIX_CHANNELS * 2));
    for file in std::iter::once(&mut pcm).chain(&mut with_margin) {
        if file.len() < min_frames * MIX_CHANNELS {
            file.resize(min_frames * MIX_CHANNELS, 0.0);
        }
    }
    Finished { pcm, with_margin, silent: false, notes }
}

/// The file's extension and bytes: the official 44-byte blank `.wav` for silence, whatever `format`.
pub fn encode(finished: &Finished, format: MixFormat) -> Result<(&'static str, Vec<u8>), String> {
    if finished.silent { Ok(("wav", STANDARD_SILENT_WAV.to_vec())) } else { Ok((format.extension(), encode_format(&finished.pcm, format)?)) }
}

/// The bytes 2.4.0 wrote for this file, when they differ.
pub fn encode_with_margin(finished: &Finished, format: MixFormat) -> Result<Option<Vec<u8>>, String> {
    finished.with_margin.as_ref().map(|pcm| encode_format(pcm, format)).transpose()
}

/// The extension a staged file of `format` has: `.wav` for the blank, else the format's own.
pub fn extension_of(bytes: &[u8], format: MixFormat) -> &'static str {
    if bytes == STANDARD_SILENT_WAV { "wav" } else { format.extension() }
}

/// Whether `path` is a WAV with no audio frames (a 44-byte blank), which the decoder refuses.
pub fn is_blank_file(path: &Path) -> bool {
    dawsu_audio::probe_metadata(path).is_ok_and(|meta| meta.codec == dawsu_audio::AudioCodec::Wav && meta.duration_ms <= 0.0)
}

/// Decodes `path`; a 44-byte blank, which has no frames to decode, mixes as one silent frame.
pub fn decode_or_blank(path: &Path, cancel: &dyn Fn() -> bool) -> Result<Arc<AudioClip>, String> {
    dawsu_audio::decode_with_cancel(path, cancel).or_else(|error| {
        if is_blank_file(path) {
            Ok(Arc::new(AudioClip { samples: vec![0.0; MIX_CHANNELS], channels: MIX_CHANNELS, sample_rate: MIX_SAMPLE_RATE }))
        } else {
            Err(error)
        }
    })
}

/// One file mastered on its own: turned down to the format's ceiling (the volume is not raised),
/// trimmed, padded, or the blank.
pub fn master(cues: Vec<ScheduledSound>, format: MixFormat, cancel: &dyn Fn() -> bool) -> Result<crate::mixdown::RenderedMix, String> {
    let pcm = mix_unclamped(cues, cancel)?;
    let scale = headroom(&pcm, ceiling(format));
    let mut finished = finish(pcm, scale);
    finished.notes.quieter_db = if finished.silent { 0.0 } else { quieter_db(scale) };
    let (extension, bytes) = encode(&finished, format)?;
    Ok(crate::mixdown::RenderedMix { bytes, extension, with_margin: encode_with_margin(&finished, format)?, notes: finished.notes })
}

/// The loss in dB of playing at `ratio` of the drawn loudness (0 when nothing is lost).
pub fn quieter_db(ratio: f32) -> f32 {
    if ratio < 0.999 { -20.0 * ratio.log10() } else { 0.0 }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-export/unit/rc_master.rs"]
mod tests;
