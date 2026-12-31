//! A single hit ends at an exact frame. No resampling, zero-crossing snap or mastering.
use dawsu_audio::AudioClip;

pub fn cut(source: &AudioClip, frames: usize) -> Result<AudioClip, String> {
    let rate = source.sample_rate;
    let channels = source.channels;
    let fade = (rate as usize * 12 + 500) / 1000;
    if !(1..=2).contains(&channels)
        || !(8000..=48000).contains(&rate)
        || frames < fade
        || frames > rate as usize * 30
        || frames >= source.samples.len() / channels
    {
        return Err("Choose an end at least 12 ms in, before the end of a mono or stereo sample (8–48 kHz).".into());
    }
    Ok(shorten(source, frames))
}

/// A later trigger never extends a sample or fades one that finished naturally.
pub fn cut_for_trigger(original: &AudioClip, after_ms: f64) -> Result<AudioClip, String> {
    if original.channels == 0
        || original.sample_rate == 0
        || !original.samples.len().is_multiple_of(original.channels)
        || !after_ms.is_finite()
        || after_ms < 0.
    {
        return Err("Invalid sample format or trigger time.".into());
    }
    let frames = dawsu_audio::choke::frames(after_ms, original.sample_rate);
    if frames >= original.samples.len() / original.channels {
        return Ok(original.clone());
    }
    Ok(shorten(original, frames))
}

fn shorten(source: &AudioClip, frames: usize) -> AudioClip {
    let channels = source.channels;
    let rate = source.sample_rate;
    let mut samples = source.samples[..frames * channels].to_vec();
    for (i, frame) in samples.chunks_exact_mut(channels).enumerate() {
        let gain = dawsu_audio::choke::gain(i, frames, rate);
        for value in frame {
            *value = if value.is_finite() { *value * gain } else { 0. };
        }
    }
    AudioClip { samples, channels, sample_rate: rate }
}
#[cfg(test)]
#[path = "../../../tests/crates/dawsu-sample-editor/unit/hit_tail_choke_tests.rs"]
mod choke_tests;
