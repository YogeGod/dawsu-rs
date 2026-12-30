use crate::AudioClip;

use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::audio::well_known::CODEC_ID_VORBIS;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::packet::Packet;
use symphonia::core::units::Duration as SymphoniaDuration;

/// Maximum number of samples pre-reserved from container metadata so a
/// corrupted header frame count cannot trigger an OOM panic.
const MAX_DECODE_PRE_RESERVE_SAMPLES: usize = 120_000_000;

fn decode_pre_reserve_samples(num_frames: Option<u64>, channels: usize) -> usize {
    num_frames.map(|frames| usize::try_from(frames).unwrap_or(usize::MAX).saturating_mul(channels).min(MAX_DECODE_PRE_RESERVE_SAMPLES)).unwrap_or(0)
}

pub fn decode(path: &Path) -> Result<Arc<AudioClip>, String> {
    decode_with_cancel(path, &|| false)
}
pub fn decode_bytes(bytes: Vec<u8>, extension: Option<&str>) -> Result<Arc<AudioClip>, String> {
    decode_source(Box::new(std::io::Cursor::new(bytes)), extension, "memory", &|| false, None)
}
/// Decode an entire in-memory sample, refusing oversized audio instead of returning a prefix.
/// The limit counts interleaved f32 samples across all channels.
pub fn decode_bytes_bounded(bytes: Vec<u8>, extension: Option<&str>, max_samples: usize) -> Result<Arc<AudioClip>, String> {
    decode_source(Box::new(std::io::Cursor::new(bytes)), extension, "memory", &|| false, Some(Limit::Samples(max_samples)))
}

#[derive(Clone, Copy)]
enum Limit {
    Frames(usize),
    Samples(usize),
}

pub fn decode_prefix(path: &Path, max_frames: usize) -> Result<Arc<AudioClip>, String> {
    decode_prefix_with_cancel(path, max_frames, &|| false)
}
pub fn decode_prefix_with_cancel(path: &Path, max_frames: usize, cancel: &dyn Fn() -> bool) -> Result<Arc<AudioClip>, String> {
    let source = File::open(path).map_err(|e| format!("Opening {}: {e}", path.display()))?;
    decode_source(Box::new(source), path.extension().and_then(|s| s.to_str()), &path.display().to_string(), cancel, Some(Limit::Frames(max_frames.max(1))))
}
pub fn decode_with_cancel(path: &Path, cancel: &dyn Fn() -> bool) -> Result<Arc<AudioClip>, String> {
    let source = File::open(path).map_err(|e| format!("Opening {}: {e}", path.display()))?;
    decode_source(Box::new(source), path.extension().and_then(|s| s.to_str()), &path.display().to_string(), cancel, None)
}
fn next_track_packet(reader: &mut dyn FormatReader, track_id: u32, cancel: &dyn Fn() -> bool) -> Result<Option<Packet>, String> {
    while let Some(packet) = reader.next_packet().map_err(|e| e.to_string())? {
        if cancel() {
            return Err("Audio decoding cancelled".into());
        }
        if packet.track_id == track_id {
            return Ok(Some(packet));
        }
    }
    Ok(None)
}

fn decode_source(
    source: Box<dyn symphonia::core::io::MediaSource>,
    extension: Option<&str>,
    label: &str,
    cancel: &dyn Fn() -> bool,
    limit: Option<Limit>,
) -> Result<Arc<AudioClip>, String> {
    let mut hint = Hint::new();
    if let Some(ext) = extension {
        hint.with_extension(ext);
    }
    let mut reader = symphonia::default::get_probe()
        .probe(&hint, MediaSourceStream::new(source, Default::default()), FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| e.to_string())?;
    let track = reader.default_track(TrackType::Audio).ok_or("No audio track")?.clone();
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("Missing audio format")?.clone();
    let sample_rate = params.sample_rate.ok_or("Missing sample rate")?;
    let channels = params.channels.as_ref().map(|c| c.count()).ok_or("Missing channels")?;
    if channels == 0 || sample_rate == 0 {
        return Err("Invalid audio format".into());
    }
    let is_vorbis = params.codec == CODEC_ID_VORBIS;
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(&params, &AudioDecoderOptions::default().gapless(true)).map_err(|e| e.to_string())?;
    let mut samples = Vec::new();
    let reserve = decode_pre_reserve_samples(track.num_frames, channels);
    let max_samples = limit.map(|bound| match bound {
        Limit::Frames(frames) => frames.saturating_mul(channels),
        Limit::Samples(samples) => samples,
    });
    let reserve = max_samples.map_or(reserve, |limit| reserve.min(limit));
    if reserve > 0 {
        samples.reserve(reserve);
    }
    let check = |old: usize, count: usize| {
        if let Some(Limit::Samples(budget)) = limit
            && count > budget.saturating_sub(old)
        {
            return Err("Decoded sample exceeds the audio size limit.".to_string());
        }
        Ok(())
    };
    let max_samples = max_samples.filter(|_| matches!(limit, Some(Limit::Frames(_))));
    if is_vorbis {
        // Match osu!'s BASS Vorbis decoder: only trim at the very start and very end of the stream.
        // Symphonia's Ogg demuxer sets `packet.trim_end` on intermediate pages when granule
        // positions drift, which otherwise drops mid-stream frames and pulls songs ahead of maps.
        let mut current = next_track_packet(reader.as_mut(), track.id, cancel)?;
        let mut seen_audio = false;
        while let Some(mut packet) = current {
            let next = next_track_packet(reader.as_mut(), track.id, cancel)?;
            if next.is_some() {
                packet.trim_end = SymphoniaDuration::ZERO;
            }
            if seen_audio {
                packet.trim_start = SymphoniaDuration::ZERO;
            }
            let buffer = decoder.decode(&packet).map_err(|e| format!("Decoding {label}: {e}"))?;
            let count = buffer.samples_interleaved();
            if count > 0 {
                seen_audio = true;
                let old = samples.len();
                check(old, count)?;
                samples.resize(old + count, 0.0);
                buffer.copy_to_slice_interleaved(&mut samples[old..]);
                if let Some(limit) = max_samples
                    && samples.len() >= limit
                {
                    samples.truncate(limit);
                    break;
                }
            }
            current = next;
        }
    } else {
        while let Some(packet) = next_track_packet(reader.as_mut(), track.id, cancel)? {
            let buffer = decoder.decode(&packet).map_err(|e| format!("Decoding {label}: {e}"))?;
            let old = samples.len();
            check(old, buffer.samples_interleaved())?;
            samples.resize(old + buffer.samples_interleaved(), 0.0);
            buffer.copy_to_slice_interleaved(&mut samples[old..]);
            if let Some(limit) = max_samples
                && samples.len() >= limit
            {
                samples.truncate(limit);
                break;
            }
        }
    }
    if samples.is_empty() {
        return Err("Audio file contains no samples".into());
    }
    Ok(Arc::new(AudioClip { samples, channels, sample_rate }))
}

#[cfg(test)]
mod decode_tests {
    use super::*;

    #[test]
    fn bounded_kit_decode_refuses_truncation_and_counts_both_channels() {
        let bytes = dawsu_test_support::wav16(44_100, 2, &[1; 512]);
        assert!(decode_bytes_bounded(bytes.clone(), Some("wav"), 511).is_err());
        assert_eq!(decode_bytes_bounded(bytes, Some("wav"), 512).unwrap().samples.len(), 512);
    }

    fn write_test_pcm16_wav(path: &Path, sample_rate: u32, channels: u16, frames: usize) {
        let mut samples = Vec::new();
        for frame in 0..frames {
            for ch in 0..channels {
                samples.push(if ch == 0 { ((frame % 100) as i16) * 100 } else { -((frame % 100) as i16) * 100 });
            }
        }
        std::fs::write(path, dawsu_test_support::wav16(sample_rate, channels, &samples)).unwrap();
    }

    #[test]
    fn decode_pre_reserve_handles_missing_normal_and_corrupted_frame_counts() {
        assert_eq!(decode_pre_reserve_samples(None, 2), 0);
        assert_eq!(decode_pre_reserve_samples(Some(0), 2), 0);
        assert_eq!(decode_pre_reserve_samples(Some(48_000 * 180), 2), 48_000 * 180 * 2);
        assert_eq!(decode_pre_reserve_samples(Some(u64::MAX), 2), MAX_DECODE_PRE_RESERVE_SAMPLES);
        assert_eq!(decode_pre_reserve_samples(Some(100_000_000), 4), MAX_DECODE_PRE_RESERVE_SAMPLES);
    }

    #[test]
    fn decode_with_cancel_pre_reserves_and_decodes_pcm_wav() {
        let frames = 10_000;
        let channels = 2;
        let path = std::env::temp_dir().join(format!("dawsu_audio_g9_decode_{}.wav", std::process::id()));
        write_test_pcm16_wav(&path, 44_100, channels as u16, frames);
        let clip = decode_with_cancel(&path, &|| false);
        let _ = std::fs::remove_file(&path);
        let clip = clip.unwrap();
        assert_eq!(clip.channels, channels);
        assert_eq!(clip.sample_rate, 44_100);
        assert_eq!(clip.samples.len(), frames * channels);
        assert_eq!(clip.samples.capacity(), frames * channels);
    }

    #[test]
    fn decode_prefix_stops_at_max_frames_on_sixty_second_wav() {
        let rate = 48_000u32;
        let channels = 2u16;
        let frames = rate as usize * 10; // 10 s WAV (~1.9 MB) capped cleanly at 72,000 frames (1.5 s)
        let path = std::env::temp_dir().join(format!("dawsu_audio_prefix_{}.wav", std::process::id()));
        write_test_pcm16_wav(&path, rate, channels, frames);
        let clip = decode_prefix(&path, 72_000).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(clip.sample_rate, rate);
        assert_eq!(clip.channels, usize::from(channels));
        assert_eq!(clip.samples.len() / clip.channels, 72_000);
    }
}
