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
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    /// A stereo 3 kHz hit after `silence` frames, rising over `attack` ms.
    fn hit(silence: usize, attack: f32) -> Vec<f32> {
        let mut pcm = vec![0.0; silence * 2];
        pcm.extend((0..8_820).flat_map(|i| {
            let ms = i as f32 / 44.1;
            let v = ((ms + 0.01) / attack).min(1.0) * (-ms / 40.0).exp() * (ms * 3.0 * std::f32::consts::TAU + 0.5).sin();
            [0.8 * v, 0.6 * v]
        }));
        pcm
    }

    #[test]
    fn only_the_silence_is_cut_and_the_hit_stays_as_it_is() {
        for (silence, attack, delay) in [(22, 0.01, 0), (529, 0.01, 0), (22, 8.0, 2), (529, 300.0, 2)] {
            let dry = hit(silence, attack);
            let mut wet = dry.clone();
            assert!(cut_leading_silence(&mut wet, 2));
            assert!(wet == dry[silence * 2..], "sample for sample");
            assert!(delay_ms(&dry, 2, RATE) > delay_ms(&wet, 2, RATE) || silence < 45);
            assert_eq!(delay_ms(&wet, 2, RATE) > 0, delay > 0, "a natural attack is kept, delay {}", delay_ms(&wet, 2, RATE));
            assert!(!cut_leading_silence(&mut wet, 2), "a sound on time is left alone");
        }
    }

    #[test]
    fn half_a_ms_of_padding_is_what_mapset_verifier_shows_as_1_ms() {
        // A click: its first 0.4 ms is quieter than half the peak, which 0.5 ms of padding pushes past the first ms.
        let mut padded = vec![0.0; 22 * 2];
        padded.extend((0..4_410).flat_map(|i| [0.9 * (i as f32 / 60.0).min(1.0) * (-(i as f32) / 900.0).exp() + 0.001; 2]));
        assert_eq!(delay_ms(&padded, 2, RATE), 1);
        cut_leading_silence(&mut padded, 2);
        assert_eq!(delay_ms(&padded, 2, RATE), 0);
    }

    #[test]
    fn silence_and_broken_samples_are_safe() {
        for mut pcm in [Vec::new(), vec![0.0; 900], vec![f32::NAN; 900], vec![0.1; 7]] {
            let before = pcm.len();
            assert!(!cut_leading_silence(&mut pcm, 2) && pcm.len() == before);
            assert_eq!(delay_ms(&pcm, 2, RATE), 0);
        }
    }
}
