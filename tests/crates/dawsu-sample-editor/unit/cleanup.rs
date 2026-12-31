use super::*;

#[test]
fn the_shown_true_peak_counts_what_lies_between_the_samples_of_a_quiet_sound() {
    // A sine of 0.8 whose samples all lie at 0.57, between its peaks.
    let samples = (0..128).map(|i| ((f64::from(i) * std::f64::consts::FRAC_PI_2) + std::f64::consts::FRAC_PI_4).sin() as f32 * 0.8).collect();
    let clip = AudioClip { samples, channels: 1, sample_rate: 48_000 };
    let shown = render_sample(&clip, &SampleEditRecipe { safety_limiter: false, ..Default::default() }).unwrap().metrics;
    assert!((shown.sample_peak_db + 4.95).abs() < 0.05, "sample peak {}", shown.sample_peak_db);
    assert!((shown.true_peak_dbtp + 1.9).abs() < 0.15, "true peak {} dBTP", shown.true_peak_dbtp);
}
