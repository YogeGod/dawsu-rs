use super::{Audio, Features};
use crate::analysis::numeric::{half, resample};
use crate::analysis::plan::Plan;
use std::f64::consts::TAU;

const BLOCK: usize = 3500;
const OVERLAP: usize = 280;
const EDGES: [f64; 9] = [25., 135., 270., 500., 950., 1750., 3200., 5500., 12000.];

struct Spectrum<'a> {
    audio: Audio<'a>,
    decay: usize,
    rate: f64,
    frames: usize,
}

impl Spectrum<'_> {
    fn center(&self, k: usize) -> usize {
        (((k * 4) as f64 * 0.001 * self.rate).round_ties_even() as usize).min(self.frames)
    }

    // Read only samples needed by this batch, retaining all ten zero crossings
    // on both sides of the resampling filter and its global sample phase.
    fn channel(&self, ch: usize, start: usize, end: usize, cancel: &dyn Fn() -> bool) -> Option<(usize, Vec<f32>)> {
        let lo = start.saturating_sub(10);
        let hi = (end + 10).min(self.frames);
        let channels = self.audio.channels;
        let segment = &self.audio.samples[lo * self.decay * channels..(hi * self.decay).min(self.audio.frames()) * channels];
        let x: Vec<_> = segment.iter().skip(ch).step_by(channels).copied().collect();
        Some((lo, if self.decay == 1 { x } else { resample(&x, 1, self.decay, cancel)? }))
    }

    fn magnitudes(&self, indices: std::ops::Range<usize>, step: usize, win: &[f32], cancel: &dyn Fn() -> bool) -> Option<Vec<f32>> {
        let n = win.len();
        let plan = Plan::new(n);
        let bins = n / 2 + 1;
        let mut power = vec![0f32; indices.len() * bins];
        let mut re = vec![0.; n];
        let mut im = vec![0.; n];
        let start = self.center(indices.start * step).saturating_sub(n / 2);
        let end = self.center((indices.end - 1) * step) + n / 2;
        for ch in 0..self.audio.channels {
            if cancel() {
                return None;
            }
            let (offset, x) = self.channel(ch, start, end, cancel)?;
            for (i, row) in indices.clone().zip(power.chunks_exact_mut(bins)) {
                if i % 64 == 0 && cancel() {
                    return None;
                }
                let center = self.center(i * step) - offset;
                let pad = (n / 2).saturating_sub(center);
                let first = center.saturating_sub(n / 2);
                re.fill(0.);
                im.fill(0.);
                for ((v, w), sample) in re[pad..].iter_mut().zip(&win[pad..]).zip(&x[first..]) {
                    *v = f64::from(sample * w);
                }
                plan.run(&mut re, &mut im);
                for ((v, &r), &b) in row.iter_mut().zip(&re).zip(&im) {
                    let (r, b) = (r as f32, b as f32);
                    *v += r * r + b * b;
                }
            }
        }
        for v in &mut power {
            *v = (*v / self.audio.channels as f32).sqrt();
            if !v.is_finite() {
                return None;
            }
        }
        Some(power)
    }
}

fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.5 - 0.5 * (TAU * i as f64 / (n - 1) as f64).cos()) as f32).collect()
}

// Each FFT bin contributes to at most one column. Retain the float32
// normalization of the two sparse basis matrices.
fn basis<const N: usize>(n: usize, rate: f64, chroma: bool) -> Vec<(usize, usize, f32)> {
    let mut count = [0f32; N];
    let mut weights = Vec::new();
    let step = 1. / (n as f64 * (1. / rate));
    for bin in 0..=n / 2 {
        let hz = bin as f64 * step;
        let field = if chroma {
            if hz <= 39. || hz >= 2700. {
                continue;
            }
            let pitch = (12. * (hz / 440.).log2()).round_ties_even() as i32 + 69;
            pitch.rem_euclid(12) as usize + if hz > 260. { 12 } else { 0 }
        } else {
            let Some(b) = EDGES.windows(2).position(|w| hz >= w[0] && hz < w[1]) else { continue };
            b
        };
        count[field] += 1.;
        weights.push((bin, field, 1.));
    }
    for (_, field, w) in &mut weights {
        *w /= if chroma { count[*field].powf(0.35) } else { count[*field] };
    }
    weights
}

pub(super) fn bands(audio: Audio<'_>, q: &mut Features, cancel: &dyn Fn() -> bool) -> Option<Vec<[f64; 8]>> {
    let decay = (f64::from(audio.rate) / 23500.).round_ties_even().max(1.) as usize;
    let rate = f64::from(audio.rate) / decay as f64;
    let frames = audio.frames().div_ceil(decay);
    let spec = Spectrum { audio, rate, frames, decay };
    let len = (1000. * frames as f64 / rate / 4.).ceil() as usize;
    let n = 1usize << (rate * 0.023).max(64.).log2().round_ties_even() as usize;
    let bins = n / 2 + 1;
    let win = hann(n);
    let weights = basis::<8>(n, rate, false);
    let mut novel = vec![[0.; 8]; len];
    q.energy.reserve(len);
    for start in (0..len).step_by(BLOCK) {
        let lo = start.saturating_sub(OVERLAP);
        let end = (start + BLOCK).min(len);
        let hi = (end + OVERLAP).min(len);
        let mut values = spec.magnitudes(lo..hi, 1, &win, cancel)?;
        for row in values.chunks_exact(bins).take(end - lo).skip(start - lo) {
            let mut e = [0f32; 8];
            for &(bin, b, w) in &weights {
                e[b] += row[bin] * w;
            }
            q.energy.push(e.map(|x| half(f64::from(x.ln_1p()))));
        }
        normalize(&mut values, bins, cancel)?;
        for (j, out) in novel[start..end].iter_mut().enumerate() {
            let i = start + j - lo;
            if i < 2 {
                continue;
            }
            let mut flux = [0f32; 8];
            let now = &values[i * bins..][..bins];
            let earlier = &values[(i - 2) * bins..][..bins];
            let rise = |lag: usize, k: usize| {
                let row = &values[(i - lag) * bins..][..bins];
                let peak = row[k - 1].max(row[k]).max(row[(k + 1).min(bins - 1)]);
                (now[k] - peak).max(0.)
            };
            for &(k, b, w) in &weights {
                let v = if b < 2 {
                    if k >= 8 {
                        continue;
                    }
                    (now[k] - earlier[k]).max(0.)
                } else {
                    rise(2, k) + if i >= 5 { 0.5 * rise(5, k) } else { 0. }
                };
                flux[b] += v * w;
            }
            *out = flux.map(|x| half(f64::from(x)));
        }
    }
    let win = hann(n * 4);
    let weights = basis::<24>(n * 4, rate, true);
    let count = len.div_ceil(4);
    q.chroma.reserve(count);
    for start in (0..count).step_by(1024) {
        let values = spec.magnitudes(start..(start + 1024).min(count), 4, &win, cancel)?;
        for row in values.chunks_exact(n * 2 + 1) {
            let mut chord = [0f32; 24];
            for &(k, b, w) in &weights {
                chord[b] += row[k] * w;
            }
            let chord = chord.map(|x| half(f64::from(x)));
            if chord.iter().any(|v| !v.is_finite()) {
                return None;
            }
            q.chroma.push(chord);
        }
    }
    Some(novel)
}

// NumPy averages the local spectrum in float32, with eight partial
// sums per leaf. Small rounding differences can survive the novelty calculation.
fn spectral_sum(x: &[f32]) -> f32 {
    if x.len() > 128 {
        let mid = x.len() / 16 * 8;
        return spectral_sum(&x[..mid]) + spectral_sum(&x[mid..]);
    }
    let (blocks, tail) = x.as_chunks::<8>();
    let mut partial = [0f32; 8];
    for block in blocks {
        for (s, v) in partial.iter_mut().zip(block) {
            *s += v;
        }
    }
    let [a, b, c, d, e, f, g, h] = partial;
    tail.iter().fold(((a + b) + (c + d)) + ((e + f) + (g + h)), |s, x| s + x)
}

// scipy.ndimage.uniform_filter1d along time, nearest boundary, width 385.
// Keep the original amplitude until it has left the running sum.
fn normalize(values: &mut [f32], bins: usize, cancel: &dyn Fn() -> bool) -> Option<()> {
    let len = values.len() / bins;
    let mut sum = vec![0f64; bins];
    let mut smooth = vec![0f32; bins];
    let mut history = vec![0f32; 193 * bins];
    for i in 0usize..385 {
        let at = i.saturating_sub(192).min(len - 1) * bins;
        for (s, &v) in sum.iter_mut().zip(&values[at..]) {
            *s += f64::from(v);
        }
    }
    for i in 0..len {
        if i % 256 == 0 && cancel() {
            return None;
        }
        if i > 0 {
            let old = (i.saturating_sub(193) % 193) * bins;
            let new = (i + 192).min(len - 1) * bins;
            for k in 0..bins {
                sum[k] += f64::from(values[new + k]) - f64::from(history[old + k]);
            }
        }
        let row = &mut values[i * bins..][..bins];
        history[i % 193 * bins..][..bins].copy_from_slice(row);
        for (v, s) in smooth.iter_mut().zip(&sum) {
            *v = (*s / 385.) as f32;
        }
        let avg = spectral_sum(&smooth) / bins as f32;
        for (v, &s) in row.iter_mut().zip(&smooth) {
            *v = (*v / (0.16 * s + 0.015 * avg + 2e-5)).ln_1p();
        }
    }
    Some(())
}
