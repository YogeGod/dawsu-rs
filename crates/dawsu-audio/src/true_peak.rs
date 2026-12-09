//! ITU-R BS.1770-4 4x oversampled polyphase FIR true-peak measurement.

use std::sync::OnceLock;

/// Gate 4x BS.1770 FIR evaluation to windows whose sample peak can exceed -0.3 dBTP (~-3.7 dBFS).
const TRUE_PEAK_GATE: f32 = 0.65;
const FIR_TAPS: usize = 12;
const FIR_CENTER: isize = 5;

/// Zeroth-order modified Bessel function of the first kind, used by Kaiser windows.
pub fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0_f64;
    let mut term = 1.0_f64;
    let half_x = x * 0.5;
    for k in 1..=25 {
        let kf = k as f64;
        term *= (half_x / kf) * (half_x / kf);
        sum += term;
        if term < 1e-16 * sum {
            break;
        }
    }
    sum
}

/// Three polyphase fractional-delay kernels (phases 0.25, 0.50, 0.75) of a 48-tap
/// 4x oversampling Kaiser-windowed sinc filter modeled after ITU-R BS.1770-4.
fn true_peak_fir_phases() -> &'static [[f32; FIR_TAPS]; 3] {
    static PHASES: OnceLock<[[f32; FIR_TAPS]; 3]> = OnceLock::new();
    PHASES.get_or_init(|| {
        const BETA: f64 = 5.5;
        const HALF_WIDTH: f64 = 6.0;
        let i0_beta = bessel_i0(BETA);
        let mut table = [[0.0_f32; FIR_TAPS]; 3];
        for (phase_idx, row) in table.iter_mut().enumerate() {
            let frac = (phase_idx + 1) as f64 * 0.25;
            let mut weights = [0.0_f64; FIR_TAPS];
            let mut sum = 0.0_f64;
            for (k, slot) in weights.iter_mut().enumerate() {
                let x = (k as f64 - FIR_CENTER as f64) - frac;
                let sinc = if x.abs() < 1e-12 {
                    1.0
                } else {
                    let pi_x = std::f64::consts::PI * x;
                    pi_x.sin() / pi_x
                };
                let ratio = (x / HALF_WIDTH).abs().min(1.0);
                let win = bessel_i0(BETA * (1.0 - ratio * ratio).sqrt()) / i0_beta;
                let w = sinc * win;
                *slot = w;
                sum += w;
            }
            for (dst, &w) in row.iter_mut().zip(weights.iter()) {
                *dst = (w / sum) as f32;
            }
        }
        table
    })
}

/// Computes the 4x oversampled BS.1770 true-peak linear magnitude across `start_frame..end_frame`
/// in interleaved `samples`, gating polyphase FIR evaluation on segments whose sample peak >= 0.65.
pub fn true_peak_4x_interleaved(samples: &[f32], channels: usize, start_frame: usize, end_frame: usize) -> f32 {
    if channels == 0 || start_frame >= end_frame {
        return 0.0;
    }
    let total_frames = samples.len() / channels;
    let end = end_frame.min(total_frames);
    if start_frame >= end {
        return 0.0;
    }

    let mut max_peak = 0.0_f32;
    for f in start_frame..end {
        let base = f * channels;
        for ch in 0..channels {
            let v = samples[base + ch];
            if v.is_finite() {
                max_peak = max_peak.max(v.abs());
            }
        }
    }
    if max_peak < TRUE_PEAK_GATE {
        return max_peak;
    }

    let phases = true_peak_fir_phases();
    for f in start_frame..end {
        for ch in 0..channels {
            if f >= FIR_CENTER as usize && f + FIR_TAPS - FIR_CENTER as usize <= total_frames {
                let base_start = (f - FIR_CENTER as usize) * channels + ch;
                for phase in phases {
                    let mut acc = 0.0_f32;
                    for (k, &coef) in phase.iter().enumerate() {
                        let s = samples[base_start + k * channels];
                        if s.is_finite() {
                            acc += s * coef;
                        }
                    }
                    max_peak = max_peak.max(acc.abs());
                }
            } else {
                for phase in phases {
                    let mut acc = 0.0_f32;
                    for (k, &coef) in phase.iter().enumerate() {
                        let idx = f as isize + (k as isize - FIR_CENTER);
                        if idx >= 0 && (idx as usize) < total_frames {
                            let s = samples[idx as usize * channels + ch];
                            if s.is_finite() {
                                acc += s * coef;
                            }
                        }
                    }
                    max_peak = max_peak.max(acc.abs());
                }
            }
        }
    }
    max_peak
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_intersample_true_peak_above_sample_peak() {
        // Quarter-rate sine sampled at 45-degree phases: sample peak is ~0.707, true peak is ~1.0.
        let n = 128usize;
        let samples: Vec<f32> = (0..n).map(|i| ((i as f64 * std::f64::consts::FRAC_PI_2) + std::f64::consts::FRAC_PI_4).sin() as f32).collect();
        let sample_peak = samples.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        let tp = true_peak_4x_interleaved(&samples, 1, 0, n);
        assert!(sample_peak < 0.72, "sample_peak={sample_peak}");
        assert!(tp > 0.95, "expected intersample true peak > 0.95, got {tp}");
    }

    #[test]
    fn ignores_non_finite_samples_without_producing_nan() {
        let samples = vec![0.0, 0.9, f32::NAN, f32::INFINITY, -0.9, 0.0];
        let tp = true_peak_4x_interleaved(&samples, 1, 0, samples.len());
        assert!(tp.is_finite() && tp >= 0.9, "tp={tp}");
    }

    #[test]
    fn true_peak_fir_phases_have_unit_dc_and_symmetry() {
        let phases = true_peak_fir_phases();
        for (idx, phase) in phases.iter().enumerate() {
            let sum: f32 = phase.iter().sum();
            assert!((sum - 1.0).abs() < 1e-5, "phase {idx} DC sum = {sum}");
        }
        for k in 0..FIR_TAPS {
            assert!(
                (phases[0][k] - phases[2][FIR_TAPS - 1 - k]).abs() < 1e-5,
                "phase asymmetry at tap {k}: {} vs {}",
                phases[0][k],
                phases[2][FIR_TAPS - 1 - k]
            );
        }
    }
}
