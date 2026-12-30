//! Short, level-independent attack descriptors. No file or browser state.
use dawsu_audio::AudioClip;

#[derive(Clone, Debug)]
pub struct AttackWave {
    pub duration_ms: f64,
    pub file_ms: f64,
    pub onset_ms: f64,
    pub peaks: std::sync::Arc<[f32]>,
}

#[derive(Clone, Debug)]
pub struct Attack {
    pub wave: AttackWave,
    spectrum: [f32; 96],
    envelope: [f32; 8],
}

impl Attack {
    pub fn similarity(&self, other: &Self) -> f32 {
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        (0.8 * dot(&self.spectrum, &other.spectrum) + 0.2 * dot(&self.envelope, &other.envelope)).clamp(0., 1.)
    }
}

fn normalize(values: &mut [f32]) -> Option<()> {
    let length = values.iter().map(|x| x * x).sum::<f32>().sqrt();
    if !length.is_finite() || length == 0. {
        return None;
    }
    for v in values {
        *v /= length;
    }
    Some(())
}

/// Supply a complete clip. Count from the first to last frame crossing -60 dBFS
/// on any channel in 1 ms blocks with at least three such frames. Ignore lone spikes.
pub fn measure(clip: &AudioClip, window_ms: u32) -> Option<Attack> {
    let (ch, rate) = (clip.channels, clip.sample_rate as usize);
    if !(1..=8).contains(&ch) || !(8000..=192000).contains(&rate) || !(5..=100).contains(&window_ms) || !clip.samples.len().is_multiple_of(ch) {
        return None;
    }
    let frames = clip.samples.len() / ch;
    let block = rate.div_ceil(1000);
    let mut onset = None;
    let mut end = 0;
    for (i, chunk) in clip.samples.chunks(block * ch).enumerate() {
        let mut count = 0;
        let mut first = 0;
        let mut last = 0;
        for (j, frame) in chunk.chunks_exact(ch).enumerate() {
            if frame.iter().any(|s| !s.is_finite()) {
                return None;
            }
            if frame.iter().any(|s| s.abs() >= 0.001) {
                if count == 0 {
                    first = j;
                }
                count += 1;
                last = j;
            }
        }
        if count >= 3 {
            onset.get_or_insert(i * block + first);
            end = i * block + last + 1;
        }
    }
    let start = onset?;
    let n = rate * window_ms as usize / 1000;
    let mut spectrum = [0.; 96];
    let mut envelope = [0.; 8];
    // Sum channel powers so out-of-phase stereo attacks don't disappear.
    let mut fft = vec![(0., 0.); n.next_power_of_two()];
    for channel in 0..ch {
        fft.fill((0., 0.));
        for (i, bin) in fft.iter_mut().take(n.min(frames - start)).enumerate() {
            let x = clip.samples[(start + i) * ch + channel];
            envelope[i * 8 / n] += x * x;
            bin.0 = x;
        }
        crate::fft32::fft_radix2_inplace(&mut fft);
        for (i, &(re, im)) in fft.iter().take(fft.len() / 2 + 1).enumerate() {
            let hz = (i * rate) as f32 / fft.len() as f32;
            // Different sample rates put the same tone on slightly different FFT bins.
            // Share energy across adjacent bands to avoid a hard boundary there.
            let band = ((1. + hz / 150.).log2() * 13.).min(95.);
            let low = band as usize;
            let power = re * re + im * im;
            spectrum[low] += power * (1. - band.fract());
            spectrum[(low + 1).min(95)] += power * band.fract();
        }
    }
    for x in spectrum.iter_mut().chain(&mut envelope) {
        *x = x.sqrt();
    }
    normalize(&mut spectrum)?;
    normalize(&mut envelope)?;
    let wave = AttackWave {
        duration_ms: (end - start) as f64 * 1000. / rate as f64,
        file_ms: clip.duration_ms(),
        onset_ms: start as f64 * 1000. / rate as f64,
        peaks: clip.peaks(192).into(),
    };
    Some(Attack { wave, spectrum, envelope })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hit(rate: u32, lead: usize, duration: usize, hz: f32, gain: f32) -> AudioClip {
        let samples = (0..rate as usize / 3)
            .map(|i| {
                let t = i as f32 / rate as f32 - lead as f32 / 1000.;
                if (0.0..duration as f32 / 1000.).contains(&t) { gain * (t * hz * std::f32::consts::TAU).cos() } else { 0. }
            })
            .collect();
        AudioClip { samples, sample_rate: rate, channels: 1 }
    }
    #[test]
    fn attack_match_aligns_levels_rates_and_ignores_padding() {
        let reference = measure(&hit(48000, 0, 215, 440., 0.2), 25).unwrap();
        let short = measure(&hit(44100, 41, 90, 440., 0.8), 25).unwrap();
        let wrong = measure(&hit(48000, 0, 90, 3100., 0.2), 25).unwrap();
        assert!((short.wave.duration_ms - 90.).abs() < 0.1);
        assert!(reference.wave.duration_ms > 214.);
        assert!((short.wave.onset_ms - 41.).abs() < 0.1);
        assert!(short.wave.peaks[0] == 0. && short.wave.peaks[40] > 0.9);
        assert!(reference.similarity(&short) > 0.95);
        assert!(reference.similarity(&wrong) < 0.5);
    }
    #[test]
    fn attack_match_silence_repeat_and_isolated_spike() {
        assert!(measure(&hit(48000, 0, 90, 440., 0.0009), 25).is_none());
        let mut clip = hit(48000, 0, 90, 440., 0.8);
        clip.samples[9600..10080].fill(0.003);
        clip.samples[12000] = 0.1;
        assert!((measure(&clip, 25).unwrap().wave.duration_ms - 210.).abs() < 0.1);
    }
}
