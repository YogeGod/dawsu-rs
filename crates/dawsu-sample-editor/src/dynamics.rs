//! Phase D2 dual-envelope transient/punch shaper and single-band compressor.

use crate::cleanup::db_to_linear;
use crate::recipe::SampleEditRecipe;

const ENV_FLOOR: f32 = 1e-6;

/// Measured gain-reduction statistics from the compressor stage.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CompressorMetrics {
    pub peak_gr_db: f32,
    pub avg_gr_db: f32,
}

fn one_pole_coeff(ms: f32, sr: f32) -> f32 {
    let samples = (ms.max(0.05) * sr / 1000.0).max(1.0);
    (-1.0 / samples).exp()
}

/// Applies linked-stereo dual-envelope transient/punch shaping in place.
/// Exact zero-op bypass when both `attack` and `sustain` are 0.
pub fn apply_transient_shaper(samples: &mut [f32], channels: usize, sample_rate: u32, attack: f32, sustain: f32) {
    if attack.abs() < 1e-4 && sustain.abs() < 1e-4 {
        return;
    }
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    if frames == 0 {
        return;
    }
    let sr = sample_rate.max(1) as f32;
    let fast_a = one_pole_coeff(0.5, sr);
    let fast_r = one_pole_coeff(12.0, sr);
    let slow_a = one_pole_coeff(15.0, sr);
    let slow_r = one_pole_coeff(60.0, sr);
    let tail_r = one_pole_coeff(180.0, sr);

    let mut env_fast = 0.0_f32;
    let mut env_slow = 0.0_f32;
    let mut env_tail = 0.0_f32;

    for f in 0..frames {
        let base = f * ch;
        let mut level = 0.0_f32;
        for c in 0..ch {
            level = level.max(samples[base + c].abs());
        }

        let cf = if level > env_fast { fast_a } else { fast_r };
        env_fast = cf * env_fast + (1.0 - cf) * level;

        let cs = if level > env_slow { slow_a } else { slow_r };
        env_slow = cs * env_slow + (1.0 - cs) * level;

        let ct = if level > env_tail { slow_a } else { tail_r };
        env_tail = ct * env_tail + (1.0 - ct) * level;

        let denom = env_fast.max(env_slow).max(env_tail).max(ENV_FLOOR);
        // Normalized transient ratio in [0, 1] during sharp attacks, sustain ratio during decay tails.
        let atk_ratio = ((env_fast - env_slow).max(0.0) / denom).clamp(0.0, 1.0);
        let sus_ratio = ((env_tail - env_fast).max(0.0) / denom).clamp(0.0, 1.0);

        // Map attack/sustain in [-1, 1] to up to ±12 dB of smooth gain modulation.
        let gain_db = (attack * atk_ratio * 12.0) + (sustain * sus_ratio * 12.0);
        let gain = db_to_linear(gain_db).clamp(0.125, 4.0);
        for c in 0..ch {
            let v = samples[base + c] * gain;
            samples[base + c] = if v.is_finite() { v } else { 0.0 };
        }
    }
}

/// Applies linked-stereo feed-forward compression in place and returns peak/average gain reduction (dB).
/// Exact zero-op bypass when `!recipe.comp_enabled`.
pub fn apply_compressor(samples: &mut [f32], channels: usize, sample_rate: u32, recipe: &SampleEditRecipe) -> CompressorMetrics {
    if !recipe.comp_enabled {
        return CompressorMetrics::default();
    }
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    if frames == 0 {
        return CompressorMetrics::default();
    }
    let sr = sample_rate.max(1) as f32;
    let atk_coeff = one_pole_coeff(recipe.comp_attack_ms, sr);
    let rel_coeff = one_pole_coeff(recipe.comp_release_ms, sr);
    let threshold_db = recipe.comp_threshold_db;
    let ratio = recipe.comp_ratio.max(1.0);
    let slope = 1.0 - (1.0 / ratio);
    let makeup = db_to_linear(recipe.comp_makeup_db);

    let mut env = 0.0_f32;
    let mut peak_gr_db = 0.0_f32;
    let mut gr_sum = 0.0_f64;
    let mut active_gr_frames = 0usize;

    for f in 0..frames {
        let base = f * ch;
        let mut level = 0.0_f32;
        for c in 0..ch {
            level = level.max(samples[base + c].abs());
        }
        let coeff = if level > env { atk_coeff } else { rel_coeff };
        env = coeff * env + (1.0 - coeff) * level;

        let env_db = if env > ENV_FLOOR { 20.0 * env.log10() } else { -120.0 };
        let gr_db = if env_db > threshold_db {
            let g = (env_db - threshold_db) * slope;
            peak_gr_db = peak_gr_db.max(g);
            gr_sum += f64::from(g);
            active_gr_frames += 1;
            g
        } else {
            0.0
        };
        let gain = db_to_linear(-gr_db) * makeup;
        for c in 0..ch {
            let v = samples[base + c] * gain;
            samples[base + c] = if v.is_finite() { v } else { 0.0 };
        }
    }

    let avg_gr_db = if active_gr_frames > 0 { (gr_sum / active_gr_frames as f64) as f32 } else { 0.0 };
    CompressorMetrics { peak_gr_db, avg_gr_db }
}
