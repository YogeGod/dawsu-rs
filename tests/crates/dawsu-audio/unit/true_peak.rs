use super::*;

#[test]
fn the_true_peak_finds_what_lies_between_the_samples_and_survives_broken_ones() {
    // Quarter-rate sine sampled at 45-degree phases: sample peak is ~0.707, true peak is ~1.0.
    let n = 128usize;
    let samples: Vec<f32> = (0..n).map(|i| ((i as f64 * std::f64::consts::FRAC_PI_2) + std::f64::consts::FRAC_PI_4).sin() as f32).collect();
    let sample_peak = samples.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
    let tp = true_peak_4x_interleaved(&samples, 1, 0, n);
    assert!(sample_peak < 0.72, "sample_peak={sample_peak}");
    assert!(tp > 0.95, "expected intersample true peak > 0.95, got {tp}");

    let samples = vec![0.0, 0.9, f32::NAN, f32::INFINITY, -0.9, 0.0];
    let tp = true_peak_4x_interleaved(&samples, 1, 0, samples.len());
    assert!(tp.is_finite() && tp >= 0.9, "tp={tp}");

    let phases = true_peak_fir_phases();
    for (idx, phase) in phases.iter().enumerate() {
        let sum: f32 = phase.iter().sum();
        assert!((sum - 1.0).abs() < 1e-5, "phase {idx} DC sum = {sum}");
    }
    for k in 0..FIR_TAPS {
        assert!((phases[0][k] - phases[2][FIR_TAPS - 1 - k]).abs() < 1e-5, "phase asymmetry at tap {k}: {} vs {}", phases[0][k], phases[2][FIR_TAPS - 1 - k]);
    }
}
