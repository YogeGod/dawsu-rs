//! Cuts the silence before a hitsound, and measures the delay Mapset Verifier shows for it.

/// Quieter than this next to the peak (-90 dB) is silence: a 16-bit file stores it as zero. A soft
/// swell or a fade-in is louder than that and stays.
const SILENCE: f32 = 3.162_277_7e-5;
/// This many quiet frames (0.1 ms) are the wave's own start, not silence.
pub const ON_TIME_FRAMES: usize = 4;

/// The loudest sample of each ms per channel, added up over the channels. The last part of a ms is
/// left out, as in Mapset Verifier (`AudioPeakAccumulator`).
fn ms_levels(pcm: &[f32], channels: usize, sample_rate: u32) -> impl Iterator<Item = f32> + '_ {
    let per_ms = f64::from(sample_rate) / 1000.0;
    let frame = move |ms: usize| (ms as f64 * per_ms) as usize * channels;
    let count = ((pcm.len() / channels) as f64 / per_ms) as usize;
    (0..count).map(move |ms| {
        let part = &pcm[frame(ms)..frame(ms + 1)];
        (0..channels).map(|c| peak(part.iter().skip(c).step_by(channels))).sum()
    })
}

fn peak<'a>(samples: impl Iterator<Item = &'a f32>) -> f32 {
    samples.fold(0.0, |peak, s| if s.is_finite() { peak.max(s.abs()) } else { peak })
}

/// The delay in ms Mapset Verifier shows for this sound (`CheckHitSoundDelay`): how long it takes to
/// build up to half its loudest ms. A natural attack counts too, so 0 is not always possible.
pub fn delay_ms(pcm: &[f32], channels: usize, sample_rate: u32) -> usize {
    let (channels, sample_rate) = (channels.max(1), sample_rate.max(1));
    let half = ms_levels(pcm, channels, sample_rate).fold(0.0, f32::max) / 2.0;
    let mut strength = 0.0;
    for (delay, level) in ms_levels(pcm, channels, sample_rate).enumerate() {
        strength += level;
        if strength >= half {
            return delay;
        }
        strength *= 0.95;
        if strength < 0.001 {
            strength = 0.0;
        }
    }
    0
}

/// Cuts the silence before the hit, down to the sample. The hit itself is never changed, so a
/// cymbal keeps its natural attack. True when something was cut.
pub fn cut_leading_silence(pcm: &mut Vec<f32>, channels: usize) -> bool {
    let channels = channels.max(1);
    let audible = peak(pcm.iter()) * SILENCE;
    let start = pcm.chunks(channels).position(|frame| audible > 0.0 && peak(frame.iter()) >= audible);
    let start = start.filter(|&start| start > ON_TIME_FRAMES).unwrap_or(0);
    pcm.drain(..start * channels);
    start > 0
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio/unit/hit_start.rs"]
mod tests;
