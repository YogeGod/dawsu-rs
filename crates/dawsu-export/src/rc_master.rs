//! Ranking Criteria mastering for the mix files dawsu! makes (owner decisions 2026-12-10, Q3,
//! Q10, Q12): headroom instead of clipping, the official 44-byte blank for a silent file, and
//! each file's own leading silence trimmed, with notes for what could not be fixed.
//!
//! Default osu! sounds and files passed through as they are never come here: they stay byte copies.

use crate::mixdown::{MIX_CHANNELS, MIX_SAMPLE_RATE, MixFormat, encode_format, mix};
use dawsu_audio::{AudioClip, ScheduledSound};
use dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV;
use std::path::Path;
use std::sync::Arc;

/// Below -90 dBFS a mix is silent and becomes the 44-byte blank.
pub const SILENCE_PEAK: f32 = 3.162_277_7e-5;
/// Below this peak (-40 dBFS, Mapset Verifier's silence line) a mix is kept but noted (Q12).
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
    /// The file peaks below 1 % (Q12): kept, not swapped for the blank.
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
mod tests {
    use super::*;

    fn cue(samples: Vec<f32>, gain: f32) -> ScheduledSound {
        ScheduledSound {
            at_ms: 0.0,
            end_ms: None,
            clip: Arc::new(AudioClip { samples, channels: 2, sample_rate: MIX_SAMPLE_RATE }),
            gain,
            strip_id: 0,
            shape: Default::default(),
        }
    }

    /// A stereo 1 kHz sine of `frames` frames peaking at `level`, after `silence` frames of silence.
    fn burst(silence: usize, frames: usize, level: f32) -> Vec<f32> {
        let mut pcm = vec![0.0; silence * 2];
        pcm.extend((0..frames * 2).map(|i| level * (2.0 * std::f32::consts::PI * (i / 2) as f32 / 48.0).sin()));
        pcm
    }

    fn decoded_peak(bytes: &[u8], ext: &str) -> f32 {
        let clip = dawsu_audio::decode_bytes(bytes.to_vec(), Some(ext)).unwrap();
        clip.samples.iter().fold(0.0_f32, |p, s| p.max(s.abs()))
    }

    #[test]
    fn a_mix_that_would_clip_is_turned_down_under_the_ceiling() {
        let loud = burst(0, 4800, 0.8);
        // Today's mix clamps two 0.8 sounds at full scale; mastering keeps the overshoot and turns it down.
        let pcm = mix_unclamped(vec![cue(loud.clone(), 1.0), cue(loud.clone(), 1.0)], &|| false).unwrap();
        assert!(pcm.iter().any(|s| s.abs() > 1.5), "the overshoot is measured, not clamped");
        for format in [MixFormat::Wav16, MixFormat::Wav32f] {
            let rendered = master(vec![cue(loud.clone(), 1.0), cue(loud.clone(), 1.0)], format, &|| false).unwrap();
            let peak = decoded_peak(&rendered.bytes, rendered.extension);
            assert!(peak <= WAV_CEILING + 1.0e-4, "{format:?} decoded peak {peak}");
            assert!(peak > 0.9, "turned down only as far as needed: {peak}");
            assert!(rendered.notes.quieter_db > 4.0, "{:?}", rendered.notes);
        }
        let ogg = master(vec![cue(loud.clone(), 1.0), cue(loud, 1.0)], MixFormat::OggVorbis, &|| false).unwrap();
        assert!(decoded_peak(&ogg.bytes, "ogg") <= 1.0, "an OGG mix never clips when decoded");
    }

    #[test]
    fn a_mix_that_needs_no_fix_keeps_todays_bytes() {
        let cues = || vec![cue(burst(0, 2400, 0.3), 1.0), cue(burst(0, 2400, 0.2), 0.5)];
        for format in [MixFormat::Wav16, MixFormat::Wav32f, MixFormat::OggVorbis] {
            let today = encode_format(&mix(cues(), &|| false).unwrap(), format).unwrap();
            let rendered = master(cues(), format, &|| false).unwrap();
            assert_eq!(rendered.bytes, today, "{format:?}");
            assert_eq!(rendered.notes, MixNotes::default());
        }
    }

    #[test]
    fn a_silent_mix_is_the_official_44_byte_blank_wav_in_every_format() {
        for format in [MixFormat::Wav16, MixFormat::Wav32f, MixFormat::OggVorbis] {
            let rendered = master(vec![cue(vec![0.0; 4800], 1.0), cue(vec![1.0e-6; 480], 1.0)], format, &|| false).unwrap();
            assert_eq!(rendered.bytes, STANDARD_SILENT_WAV.to_vec(), "{format:?}");
            assert_eq!(rendered.bytes.len(), 44);
            assert_eq!(rendered.extension, "wav", "{format:?}");
            assert_eq!(extension_of(&rendered.bytes, format), "wav");
        }
        assert_eq!(extension_of(&[1, 2, 3], MixFormat::OggVorbis), "ogg");
    }

    #[test]
    fn a_quiet_mix_is_kept_and_noted_not_blanked() {
        let rendered = master(vec![cue(burst(0, 2400, 0.005), 1.0)], MixFormat::Wav16, &|| false).unwrap();
        assert_ne!(rendered.bytes, STANDARD_SILENT_WAV.to_vec());
        assert!(rendered.notes.quiet);
    }

    #[test]
    fn each_file_loses_its_own_leading_silence_and_a_late_peak_is_noted() {
        // 10 ms of silence before the sound: all of it is cut, Mapset Verifier then shows no delay.
        let rendered = finish(burst(480, 2400, 0.5), 1.0);
        assert!((rendered.notes.trimmed_ms - 10.0).abs() < 0.05, "{:?}", rendered.notes);
        assert_eq!(dawsu_audio::hit_start::delay_ms(&rendered.pcm, MIX_CHANNELS, MIX_SAMPLE_RATE), 0);
        assert_eq!(rendered.notes.late_impact_ms, None);
        assert_eq!(first_frame(&rendered.pcm, TRIM_THRESHOLD), Some(0));

        // A quiet start at 2 ms and the loud part at 12 ms: the trim stops at the quiet start, the
        // layers keep their gap, and the late peak is noted.
        let mut late = burst(96, 480, 0.01);
        late.extend(burst(0, 2400, 0.8));
        let rendered = finish(late, 1.0);
        assert!((rendered.notes.trimmed_ms - 2.0).abs() < 0.1, "{:?}", rendered.notes);
        let impact = rendered.notes.late_impact_ms.expect("still late");
        assert!(impact > 9.5 && impact < 10.5, "{impact}");
    }

    #[test]
    fn a_quiet_file_keeps_its_soft_attack_and_2_4_0s_version_is_known() {
        // 10 ms of silence, then a 3 ms rise to a quiet level.
        let soft = |level: f32, frames: usize| -> Vec<f32> {
            let mut pcm = vec![0.0; 960];
            pcm.extend((0..frames).flat_map(|i| [level * ((i + 1) as f32 / 144.0).min(1.0); 2]));
            pcm
        };
        for level in [0.005, 0.0005] {
            let pcm = soft(level, 2_400);
            let finished = finish(pcm.clone(), 1.0);
            assert_eq!(finished.pcm, pcm[960..], "peak {level}: only the silence is cut");
            let first = pcm.iter().position(|s| *s >= TRIM_THRESHOLD).map_or(0, |i| i / 2 - 24);
            assert_eq!(finished.with_margin.as_deref(), Some(&pcm[first * 2..]));
        }
        let short = finish(soft(0.5, 200), 1.0);
        assert_eq!((short.pcm.len(), short.with_margin.map(|pcm| pcm.len())), (2_400, Some(2_400)), "both are padded to 25 ms");
        assert_eq!(finish(burst(0, 2_400, 0.5), 1.0).with_margin, None);
    }

    #[test]
    fn a_short_file_is_padded_to_25_ms_and_1024_bytes() {
        let rendered = master(vec![cue(burst(0, 10, 0.5), 1.0)], MixFormat::Wav16, &|| false).unwrap();
        assert!(rendered.bytes.len() >= MIN_FILE_BYTES);
        let frames = (rendered.bytes.len() - 44) / 4;
        assert!(frames as f64 >= MIN_DURATION_MS * 48.0, "{frames}");
    }

    /// Mono 44.1 kHz sources of odd length, one with NaN: mixed to 48 kHz stereo, mastered whole
    /// frames, cleaned, trimmed and padded like any other file.
    #[test]
    fn mono_44k_odd_length_and_nan_sources_master_cleanly() {
        let mono = |silence: usize, frames: usize, level: f32| -> Vec<f32> {
            let mut pcm = vec![0.0; silence];
            pcm.extend((0..frames).map(|i| level * (2.0 * std::f32::consts::PI * i as f32 / 44.1).sin()));
            pcm
        };
        let mono_cue = |samples: Vec<f32>| ScheduledSound {
            at_ms: 0.0,
            end_ms: None,
            clip: Arc::new(AudioClip { samples, channels: 1, sample_rate: 44_100 }),
            gain: 1.0,
            strip_id: 0,
            shape: Default::default(),
        };
        let mut broken = mono(441, 221, 0.9);
        broken[500] = f32::NAN;
        broken.push(f32::INFINITY);
        let pcm = mix_unclamped(vec![mono_cue(mono(441, 1101, 0.9)), mono_cue(broken)], &|| false).unwrap();
        let scale = headroom(&pcm, WAV_CEILING);
        assert!(scale < 1.0, "two 0.9 layers are turned down: {scale}");
        let finished = finish(pcm, scale);
        assert!(!finished.silent);
        assert!(finished.pcm.iter().all(|s| s.is_finite()));
        assert_eq!(finished.pcm.len() % MIX_CHANNELS, 0);
        assert!((finished.notes.trimmed_ms - 10.0).abs() < 0.1, "{:?}", finished.notes);
        assert!(finished.pcm.len() / MIX_CHANNELS >= frames_for_ms(MIN_DURATION_MS));
        let wav = encode(&finished, MixFormat::Wav16).unwrap().1;
        assert!(decoded_peak(&wav, "wav") <= WAV_CEILING + 1.0e-4);
        // An odd sample count (half a frame) is cut to whole frames before anything else.
        assert_eq!(finish(burst(0, 1200, 0.5).into_iter().chain([0.5]).collect(), 1.0).pcm.len() % MIX_CHANNELS, 0);
    }

    #[test]
    fn a_blank_file_is_recognised_on_disk() {
        let scratch = dawsu_test_support::Scratch::new("rc-master-blank");
        let blank = scratch.path("blank.wav");
        std::fs::write(&blank, STANDARD_SILENT_WAV).unwrap();
        assert!(is_blank_file(&blank));
        assert_eq!(decode_or_blank(&blank, &|| false).unwrap().samples, [0.0; MIX_CHANNELS]);
        let sound = scratch.path("sound.wav");
        std::fs::write(&sound, crate::mixdown::encode_wav16(&burst(0, 100, 0.5)).unwrap()).unwrap();
        assert!(!is_blank_file(&sound));
        assert!(decode_or_blank(&scratch.path("missing.wav"), &|| false).is_err());
    }
}
