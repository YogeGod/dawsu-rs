use super::*;

fn wave(f: f32) -> AudioClip {
    AudioClip { sample_rate: 48000, channels: 1, samples: (0..48000).map(|n| (2.0 * std::f32::consts::PI * f * n as f32 / 48000.0).sin()).collect() }
}

#[test]
fn frequency_colours_come_from_the_audio() {
    let bass = analyse(&wave(70.0));
    let treble = analyse(&wave(8000.0));
    let energy = |bins: &[WaveBin]| bins.iter().fold((0.0, 0.0), |(l, h), b| (l + b.low, h + b.high));
    let (l, h) = energy(&bass);
    assert!(l > h * 3.0, "bass low={l}, high={h}");
    let (l, h) = energy(&treble);
    assert!(h > l * 3.0, "treble low={l}, high={h}");
    assert!(bass.len() <= MAX_BINS);
}

#[test]
fn stereo_split_and_long_track_gaussian_resampling() {
    // Stereo: left = 0.8, right = 0.25.
    let samples = [0.8, 0.25].repeat(4800);
    let bins = analyse(&AudioClip { sample_rate: 48_000, channels: 2, samples });
    assert_eq!(bins.len(), 100);
    assert!((bins[50].amp_l - 0.8).abs() < 1e-4);
    assert!((bins[50].amp_r - 0.25).abs() < 1e-4);
    assert!((bins[50].peak - 0.8).abs() < 1e-4);

    // 60-second mono track (60,000 ms) resamples down to MAX_BINS (45,000).
    let long = AudioClip { sample_rate: 8_000, channels: 1, samples: vec![0.5; 8_000 * 60] };
    let long_bins = analyse(&long);
    assert_eq!(long_bins.len(), MAX_BINS);
    assert!((long_bins[MAX_BINS / 2].peak - 0.5).abs() < 0.02);
}

#[test]
fn impulse_in_five_minute_track_survives_the_resampling() {
    // 5-minute track @ 16 kHz = 300,000 ms (> MAX_BINS), with a single +1.0 impulse.
    let sample_rate = 16_000u32;
    let frames = sample_rate as usize * 300;
    let mut samples = vec![0.0_f32; frames];
    samples[frames / 2 + 7] = 1.0;
    let bins = analyse(&AudioClip { sample_rate, channels: 1, samples });
    assert_eq!(bins.len(), MAX_BINS);
    let max_peak = bins.iter().map(|b| b.peak).fold(0.0_f32, f32::max);
    assert!(max_peak >= 0.99, "attenuated impulse to {max_peak}");
}

#[test]
fn true_peak_detects_nyquist_inter_sample_overshoot() {
    // +0.5 dBTP fs/4 sine sampled at pi/4 offset: discrete sample magnitude ~0.749 (< 1.0),
    // continuous true peak ~1.059 (> 1.0).
    let frames = 480usize;
    let amp = 10.0_f32.powf(0.5 / 20.0);
    let samples: Vec<f32> = (0..frames).map(|n| amp * (std::f32::consts::FRAC_PI_2 * n as f32 - std::f32::consts::FRAC_PI_4).cos()).collect();
    let bins = analyse(&AudioClip { sample_rate: 48_000, channels: 1, samples });
    let mid_bin = &bins[bins.len() / 2];
    assert!(mid_bin.peak < 0.80, "discrete peak expected ~0.749, got {}", mid_bin.peak);
    assert!(mid_bin.true_peak >= 1.04 && (mid_bin.true_peak - amp).abs() < 0.02, "true_peak expected near +0.5 dBTP ({amp:.4}), got {}", mid_bin.true_peak);
}

#[test]
fn a_very_low_sample_rate_gives_one_bin_per_sample() {
    for sample_rate in [1, 40, 200, 1000] {
        assert_eq!(analyse(&AudioClip { sample_rate, channels: 1, samples: vec![0.5; 2_000] }).len(), 2_000, "{sample_rate} Hz");
    }
}
