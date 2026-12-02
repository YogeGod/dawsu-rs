use std::num::{NonZeroU8, NonZeroU32};
use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};

/// An Ogg Vorbis stream of interleaved samples at the mix sample rate.
/// Uses a fixed stream serial so identical mixes produce byte-identical files for reuse.
pub fn encode_mix_ogg(samples: &[f32], sample_rate: u32) -> Result<Vec<u8>, String> {
    const STREAM_SERIAL: i32 = 1;
    const QUALITY: f32 = 0.6;
    const BLOCK_FRAMES: usize = 1024;
    const CHANNELS: usize = 2;

    let sample_rate = NonZeroU32::new(sample_rate).ok_or("Invalid sample rate")?;
    let channels = NonZeroU8::new(CHANNELS as u8).expect("CHANNELS > 0");
    let mut encoder =
        VorbisEncoderBuilder::new_with_serial(sample_rate, channels, Vec::new(), STREAM_SERIAL)
            .bitrate_management_strategy(VorbisBitrateManagementStrategy::QualityVbr {
                target_quality: QUALITY,
            })
            .build()
            .map_err(|error| format!("Could not initialize Ogg Vorbis encoder: {error}"))?;

    if samples.is_empty() {
        encoder
            .encode_audio_block([&[0.0_f32][..], &[0.0_f32][..]])
            .map_err(|error| format!("Could not encode Ogg Vorbis audio: {error}"))?;
    } else {
        let mut left = Vec::with_capacity(BLOCK_FRAMES);
        let mut right = Vec::with_capacity(BLOCK_FRAMES);
        for chunk in samples.chunks(BLOCK_FRAMES * CHANNELS) {
            left.clear();
            right.clear();
            for frame in chunk.as_chunks::<CHANNELS>().0 {
                left.push(frame[0]);
                right.push(frame[1]);
            }
            if !left.is_empty() {
                encoder
                    .encode_audio_block([left.as_slice(), right.as_slice()])
                    .map_err(|error| format!("Could not encode Ogg Vorbis audio: {error}"))?;
            }
        }
    }

    encoder
        .finish()
        .map_err(|error| format!("Could not finish Ogg Vorbis stream: {error}"))
}

/// Encodes interleaved stereo f32 PCM into Ogg Vorbis bytes reusing `vorbis_rs`.
pub fn encode_vorbis_ogg(interleaved_stereo: &[f32], sample_rate: u32) -> Result<Vec<u8>, String> {
    if !(8_000..=192_000).contains(&sample_rate) {
        return Err(format!(
            "Unsupported Ogg Vorbis sample rate: {sample_rate} Hz (expected 8000–192000 Hz)"
        ));
    }
    let frames = interleaved_stereo.len() / 2;
    if frames == 0 {
        return Err("Cannot encode empty audio clip to Ogg Vorbis".to_string());
    }
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for pair in interleaved_stereo.as_chunks::<2>().0 {
        let l = if pair[0].is_finite() {
            pair[0].clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let r = if pair[1].is_finite() {
            pair[1].clamp(-1.0, 1.0)
        } else {
            0.0
        };
        left.push(l);
        right.push(r);
    }
    let mut out = Vec::new();
    let sr = NonZeroU32::new(sample_rate).ok_or("Invalid sample rate")?;
    let ch = NonZeroU8::new(2).ok_or("Invalid channel count")?;
    let mut encoder = VorbisEncoderBuilder::new_with_serial(sr, ch, &mut out, 0)
        .bitrate_management_strategy(VorbisBitrateManagementStrategy::QualityVbr {
            target_quality: 0.5,
        })
        .build()
        .map_err(|e| format!("Vorbis encoder build failed: {e}"))?;
    encoder
        .encode_audio_block([left.as_slice(), right.as_slice()])
        .map_err(|e| format!("Vorbis encode failed: {e}"))?;
    encoder
        .finish()
        .map_err(|e| format!("Vorbis finish failed: {e}"))?;
    Ok(out)
}
