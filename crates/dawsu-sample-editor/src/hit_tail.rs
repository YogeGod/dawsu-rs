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
    let mut samples = source.samples[..frames * channels].to_vec();
    for (i, frame) in samples.chunks_exact_mut(channels).enumerate() {
        let gain = ((frames - 1 - i).min(fade - 1) as f32) / (fade - 1) as f32;
        for value in frame {
            *value = if value.is_finite() { *value * gain } else { 0. };
        }
    }
    Ok(AudioClip { samples, channels, sample_rate: rate })
}
