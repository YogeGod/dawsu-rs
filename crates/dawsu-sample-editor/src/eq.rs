//! PRE 12/24 dB/oct Butterworth/Linkwitz-Riley HP/LP cut filters and 4-band RBJ Parametric EQ.

use crate::recipe::{EqBandKind, FilterSlope, SampleEditRecipe};
use std::f64::consts::{FRAC_1_SQRT_2, PI};

#[derive(Clone, Copy)]
struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl BiquadCoeffs {
    fn clamp_freq(sr: f64, freq_hz: f64) -> f64 {
        let hi = (sr * 0.45).max(20.0);
        freq_hz.clamp(20.0, hi)
    }

    fn high_pass(sr: f64, freq_hz: f64, q: f64) -> Self {
        let fc = Self::clamp_freq(sr, freq_hz);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        Self { b0: ((1.0 + cos_w0) * 0.5) / a0, b1: (-(1.0 + cos_w0)) / a0, b2: ((1.0 + cos_w0) * 0.5) / a0, a1: (-2.0 * cos_w0) / a0, a2: (1.0 - alpha) / a0 }
    }

    fn low_pass(sr: f64, freq_hz: f64, q: f64) -> Self {
        let fc = Self::clamp_freq(sr, freq_hz);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        Self { b0: ((1.0 - cos_w0) * 0.5) / a0, b1: (1.0 - cos_w0) / a0, b2: ((1.0 - cos_w0) * 0.5) / a0, a1: (-2.0 * cos_w0) / a0, a2: (1.0 - alpha) / a0 }
    }

    fn notch(sr: f64, freq_hz: f64, q: f64) -> Self {
        let fc = Self::clamp_freq(sr, freq_hz);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        Self { b0: 1.0 / a0, b1: (-2.0 * cos_w0) / a0, b2: 1.0 / a0, a1: (-2.0 * cos_w0) / a0, a2: (1.0 - alpha) / a0 }
    }

    fn low_shelf(sr: f64, freq_hz: f64, q: f64, gain_db: f64) -> Self {
        let fc = Self::clamp_freq(sr, freq_hz);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        Self {
            b0: (a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha)) / a0,
            b1: (2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0,
            b2: (a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha)) / a0,
            a1: (-2.0 * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0,
            a2: ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha) / a0,
        }
    }

    fn peaking(sr: f64, freq_hz: f64, q: f64, gain_db: f64) -> Self {
        let fc = Self::clamp_freq(sr, freq_hz);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha / a;
        Self { b0: (1.0 + alpha * a) / a0, b1: (-2.0 * cos_w0) / a0, b2: (1.0 - alpha * a) / a0, a1: (-2.0 * cos_w0) / a0, a2: (1.0 - alpha / a) / a0 }
    }

    fn high_shelf(sr: f64, freq_hz: f64, q: f64, gain_db: f64) -> Self {
        let fc = Self::clamp_freq(sr, freq_hz);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        Self {
            b0: (a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha)) / a0,
            b1: (-2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0,
            b2: (a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha)) / a0,
            a1: (2.0 * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0,
            a2: ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha) / a0,
        }
    }

    /// Evaluates squared magnitude `|H(e^{j w})|^2` at digital angular frequency `w = 2*pi*f/sr`.
    fn magnitude_sq(self, w: f64) -> f64 {
        let cos_w = w.cos();
        let sin_w = w.sin();
        let cos_2w = (2.0 * w).cos();
        let sin_2w = (2.0 * w).sin();
        let num_re = self.b0 + self.b1 * cos_w + self.b2 * cos_2w;
        let num_im = -self.b1 * sin_w - self.b2 * sin_2w;
        let den_re = 1.0 + self.a1 * cos_w + self.a2 * cos_2w;
        let den_im = -self.a1 * sin_w - self.a2 * sin_2w;
        let num = num_re * num_re + num_im * num_im;
        let den = (den_re * den_re + den_im * den_im).max(1e-24);
        num / den
    }
}

fn collect_active_biquads(sr: f64, recipe: &SampleEditRecipe) -> Vec<BiquadCoeffs> {
    let mut stages = Vec::with_capacity(8);
    if sr < 44.5 {
        return stages;
    }
    if recipe.pre_hp_enabled {
        let c = BiquadCoeffs::high_pass(sr, f64::from(recipe.pre_hp_freq_hz), FRAC_1_SQRT_2);
        stages.push(c);
        if recipe.pre_hp_slope == FilterSlope::Slope24 {
            stages.push(c);
        }
    }
    if recipe.pre_lp_enabled {
        let c = BiquadCoeffs::low_pass(sr, f64::from(recipe.pre_lp_freq_hz), FRAC_1_SQRT_2);
        stages.push(c);
        if recipe.pre_lp_slope == FilterSlope::Slope24 {
            stages.push(c);
        }
    }
    if recipe.eq_enabled {
        for band in &recipe.eq_bands {
            if !band.enabled {
                continue;
            }
            if band.kind.uses_gain() && band.gain_db.abs() <= 0.05 {
                continue;
            }
            let freq = f64::from(band.freq_hz);
            let q = f64::from(band.q);
            let gain = f64::from(band.gain_db);
            let coeffs = match band.kind {
                EqBandKind::Peak => BiquadCoeffs::peaking(sr, freq, q, gain),
                EqBandKind::LowShelf => BiquadCoeffs::low_shelf(sr, freq, q, gain),
                EqBandKind::HighShelf => BiquadCoeffs::high_shelf(sr, freq, q, gain),
                EqBandKind::HighPass => BiquadCoeffs::high_pass(sr, freq, q),
                EqBandKind::LowPass => BiquadCoeffs::low_pass(sr, freq, q),
                EqBandKind::Notch => BiquadCoeffs::notch(sr, freq, q),
            };
            stages.push(coeffs);
        }
    }
    stages
}

fn process_biquad_interleaved(samples: &mut [f32], channels: usize, frames: usize, c: BiquadCoeffs) {
    let mut z1 = [0.0_f64; 2];
    let mut z2 = [0.0_f64; 2];
    let ch = channels.min(2);
    for f in 0..frames {
        let base = f * channels;
        for ch_idx in 0..ch {
            let x = f64::from(samples[base + ch_idx]);
            let y = c.b0 * x + z1[ch_idx];
            z1[ch_idx] = c.b1 * x - c.a1 * y + z2[ch_idx];
            z2[ch_idx] = c.b2 * x - c.a2 * y;
            samples[base + ch_idx] = if y.is_finite() { y as f32 } else { 0.0 };
        }
    }
}

/// Applies enabled PRE HP/LP filters and active 4-band parametric EQ in place.
/// Exact zero-op bypass when all filters are off and all active gain bands are within 0.05 dB of 0.
pub fn apply_filters_and_eq(samples: &mut [f32], channels: usize, sample_rate: u32, recipe: &SampleEditRecipe) {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    if frames == 0 {
        return;
    }
    let sr = f64::from(sample_rate.max(1));
    let stages = collect_active_biquads(sr, recipe);
    for stage in stages {
        process_biquad_interleaved(samples, ch, frames, stage);
    }
}

/// Evaluates the composite EQ + PRE filter magnitude response in dB at each frequency in `freqs_hz`.
/// Uses the exact same biquad chain as `apply_filters_and_eq` and clamps Notch nulls so output is always finite.
pub fn evaluate_eq_response_db(recipe: &SampleEditRecipe, sample_rate: u32, freqs_hz: &[f32]) -> Vec<f32> {
    let sanitized = recipe.sanitized();
    let sr = f64::from(sample_rate.max(1));
    let stages = collect_active_biquads(sr, &sanitized);
    if stages.is_empty() {
        return vec![0.0; freqs_hz.len()];
    }
    freqs_hz
        .iter()
        .map(|&f| {
            let f_clamped = f64::from(f).clamp(1.0, sr * 0.499);
            let w = 2.0 * PI * f_clamped / sr;
            let mut total_mag_sq = 1.0_f64;
            for stage in &stages {
                total_mag_sq *= stage.magnitude_sq(w);
            }
            let db = 10.0 * total_mag_sq.max(1e-12).log10();
            if db.is_finite() { db as f32 } else { -120.0 }
        })
        .collect()
}
