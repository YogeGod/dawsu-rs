//! S1 scoreline. Choose the count and beat position before inferring the bars.
mod barplan;
mod evidence;
mod features;
mod meter;
mod reading;
mod tables;
#[cfg(test)]
mod tests;

use crate::{
    Line, Margin,
    analysis::{Audio, valid},
};

pub(crate) fn refine(audio: Audio<'_>, lines: &[Line], cancel: &dyn Fn() -> bool) -> (Vec<Line>, Vec<Margin>) {
    let end = audio.duration_ms();
    let attempt = || {
        if end < 6000. || !valid(lines) || cancel() {
            return None;
        }
        let mix = Mix::new(audio, cancel)?;
        let (beats, constant, margins) = reading::choose(mix, lines, cancel)?;
        if beats.len() < 10 || beats.windows(2).any(|p| !(100. - 1e-6..=2000. + 1e-6).contains(&(p[1] - p[0]))) || cancel() {
            return None;
        }
        let sound = features::extract(mix, &beats, cancel)?;
        let bars = meter::group(&beats, &sound, cancel)?;
        let result = barplan::represent(&beats, &bars, constant, cancel)?;
        valid(&result).then_some((result, margins))
    };
    attempt().unwrap_or_else(|| (lines.to_vec(), vec![Margin { start_ms: 0., end_ms: end.ceil(), count: 0., phase: 0. }]))
}

// Decide once for both spectra. Only use the left channel if the stereo mean
// loses at least 60 dB of power relative to the channels themselves.
#[derive(Clone, Copy)]
struct Mix<'a> {
    audio: Audio<'a>,
    left_only: bool,
}

impl<'a> Mix<'a> {
    fn new(audio: Audio<'a>, cancel: &dyn Fn() -> bool) -> Option<Self> {
        let (mut sum, mut power) = (0., 0.);
        if audio.channels == 2 {
            for block in audio.samples.chunks(16384) {
                if cancel() {
                    return None;
                }
                for &[l, r] in block.as_chunks::<2>().0 {
                    let (l, r) = (f64::from(l), f64::from(r));
                    sum += (l + r).powi(2);
                    power += l * l + r * r;
                }
            }
        }
        Some(Self { audio, left_only: power > 0. && sum <= 2e-6 * power })
    }

    fn mono(self, dec: usize, cancel: &dyn Fn() -> bool) -> Option<Vec<f32>> {
        let width = self.audio.channels * dec;
        let mut out = Vec::with_capacity(self.audio.frames() / dec);
        for block in self.audio.samples.chunks((8192 / dec).max(1) * width) {
            if cancel() {
                return None;
            }
            out.extend(block.chunks_exact(width).map(|chunk| {
                if self.left_only {
                    chunk.iter().step_by(2).sum::<f32>() / dec as f32
                } else {
                    // S1 sums interleaved samples before dividing, even when decimating.
                    chunk.iter().sum::<f32>() / width as f32
                }
            }));
        }
        Some(out)
    }
}

fn best(x: &[f64]) -> usize {
    (1..x.len()).fold(0, |i, j| if x[j] > x[i] { j } else { i })
}

fn gap(scores: impl Iterator<Item = f64>) -> f64 {
    let (mut top, mut runner) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for v in scores {
        if v > top {
            runner = top;
            top = v
        } else if v > runner {
            runner = v
        }
    }
    (top - runner).max(0.)
}
