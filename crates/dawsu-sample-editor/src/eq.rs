//! Phase D2 12 dB/oct Butterworth HP/LP filters and 3-band RBJ EQ.

use crate::recipe::SampleEditRecipe;
use std::f64::consts::{FRAC_1_SQRT_2, PI};

const LOW_SHELF_HZ: f64 = 120.0;
const HIGH_SHELF_HZ: f64 = 6_000.0;
const MID_PEAK_Q: f64 = 1.0;

#[derive(Clone, Copy)]
struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl BiquadCoeffs {
    fn high_pass(sr: f64, freq_hz: f64) -> Self {
        let fc = freq_hz.clamp(20.0, sr * 0.45);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        Self { b0: ((1.0 + cos_w0) * 0.5) / a0, b1: (-(1.0 + cos_w0)) / a0, b2: ((1.0 + cos_w0) * 0.5) / a0, a1: (-2.0 * cos_w0) / a0, a2: (1.0 - alpha) / a0 }
    }

    fn low_pass(sr: f64, freq_hz: f64) -> Self {
        let fc = freq_hz.clamp(20.0, sr * 0.45);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        Self { b0: ((1.0 - cos_w0) * 0.5) / a0, b1: (1.0 - cos_w0) / a0, b2: ((1.0 - cos_w0) * 0.5) / a0, a1: (-2.0 * cos_w0) / a0, a2: (1.0 - alpha) / a0 }
    }

    fn low_shelf(sr: f64, freq_hz: f64, gain_db: f64) -> Self {
        let fc = freq_hz.clamp(20.0, sr * 0.45);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 * 0.5 * 2.0_f64.sqrt(); // S = 1.0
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
        let fc = freq_hz.clamp(20.0, sr * 0.45);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        Self { b0: (1.0 + alpha * a) / a0, b1: (-2.0 * cos_w0) / a0, b2: (1.0 - alpha * a) / a0, a1: (-2.0 * cos_w0) / a0, a2: (1.0 - alpha / a) / a0 }
    }

    fn high_shelf(sr: f64, freq_hz: f64, gain_db: f64) -> Self {
        let fc = freq_hz.clamp(20.0, sr * 0.45);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 * 0.5 * 2.0_f64.sqrt(); // S = 1.0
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

/// Applies enabled HP/LP filters and non-zero 3-band RBJ EQ in place.
/// Exact zero-op bypass when all filters are off and all band gains are within 0.05 dB of 0.
pub fn apply_filters_and_eq(samples: &mut [f32], channels: usize, sample_rate: u32, recipe: &SampleEditRecipe) {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    if frames == 0 {
        return;
    }
    let sr = f64::from(sample_rate.max(1));
    if recipe.hp_enabled {
        process_biquad_interleaved(samples, ch, frames, BiquadCoeffs::high_pass(sr, f64::from(recipe.hp_freq_hz)));
    }
    if recipe.lp_enabled {
        process_biquad_interleaved(samples, ch, frames, BiquadCoeffs::low_pass(sr, f64::from(recipe.lp_freq_hz)));
    }
    if recipe.eq_low_db.abs() > 0.05 {
        process_biquad_interleaved(samples, ch, frames, BiquadCoeffs::low_shelf(sr, LOW_SHELF_HZ, f64::from(recipe.eq_low_db)));
    }
    if recipe.eq_mid_db.abs() > 0.05 {
        process_biquad_interleaved(samples, ch, frames, BiquadCoeffs::peaking(sr, f64::from(recipe.eq_mid_freq_hz), MID_PEAK_Q, f64::from(recipe.eq_mid_db)));
    }
    if recipe.eq_high_db.abs() > 0.05 {
        process_biquad_interleaved(samples, ch, frames, BiquadCoeffs::high_shelf(sr, HIGH_SHELF_HZ, f64::from(recipe.eq_high_db)));
    }
}
