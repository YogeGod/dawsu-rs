use super::*;

#[test]
fn mapper_28_the_spectrum_shows_a_tone_at_its_pitch_and_ignores_outside_audio() {
    {
        let rate = 48_000u32;
        let mut analyzer = SpectrumAnalyzer::new();
        let samples: Vec<f32> = (0..8192).map(|n| (2.0 * std::f32::consts::PI * 440.0 * n as f32 / rate as f32).sin()).collect();
        let frame = analyzer.push_samples(&samples, rate).expect("expected FFT frame");
        assert!((frame.peak_hz - 440.0).abs() < 1.0, "expected 440 Hz +-1 Hz, got {} Hz", frame.peak_hz);
        assert_eq!(frame.midi_note, Some(69));
        assert!(frame.cents.abs() <= 4, "cents={}", frame.cents);
        assert!(frame.peak_db > -3.0 && frame.peak_db <= 0.5, "peak_db={}", frame.peak_db);
    }
    for rate in [44100, 48000, 96000] {
        let mut samples = Vec::new();
        for i in 0..rate / 25 {
            let v = (std::f32::consts::TAU * 1000. * i as f32 / rate as f32).sin();
            samples.extend([v, -v]);
        }
        let spectrum = passage_spectrum(&samples, rate);
        let peak = spectrum.iter().copied().fold(-120., f32::max);
        assert!(peak.abs() < 0.5, "{peak}");
        let k = spectrum.iter().position(|v| *v == peak).unwrap();
        assert!((bin_center_hz(k) - 1000.).abs() < 40.);
        let other: Vec<_> = (0..rate / 25)
            .flat_map(|i| {
                let v = (std::f32::consts::TAU * 3000. * i as f32 / rate as f32).sin();
                [v, v]
            })
            .collect();
        assert!(passage_spectrum(&other, rate)[k] < -80.);
        samples.extend([999., 999.]);
        assert_eq!(passage_spectrum(&samples, rate), spectrum);
        samples.fill(0.);
        assert!(passage_spectrum(&samples, rate).iter().all(|v| *v <= -119.));
    }
}

#[test]
fn pink_noise_reads_flat_within_1db_with_pink_tilt() {
    // Paul Kellet economic pink-noise filter seeded deterministically; Welch-average linear
    // power across emitted hops so single-frame chi-squared variance does not mask bias.
    let rate = 48_000u32;
    let total = 48_000 * 8;
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut b0 = 0.0_f64;
    let mut b1 = 0.0_f64;
    let mut b2 = 0.0_f64;
    let mut b3 = 0.0_f64;
    let mut b4 = 0.0_f64;
    let mut b5 = 0.0_f64;
    let mut b6 = 0.0_f64;
    let mut samples = Vec::with_capacity(total);
    for _ in 0..total {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let white = ((state >> 32) as i32 as f64) / f64::from(i32::MAX);
        b0 = 0.99886 * b0 + white * 0.0555179;
        b1 = 0.99332 * b1 + white * 0.0750759;
        b2 = 0.96900 * b2 + white * 0.1538520;
        b3 = 0.86650 * b3 + white * 0.3104856;
        b4 = 0.55000 * b4 + white * 0.5329522;
        b5 = -0.7616 * b5 - white * 0.0168980;
        let pink = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362) * 0.05;
        b6 = white * 0.115926;
        samples.push(pink as f32);
    }

    let mut analyzer = SpectrumAnalyzer::new();
    let mut power_sum = [0.0_f64; SPECTRUM_BINS];
    let mut hop_count = 0usize;
    // Skip first 48_000 samples (1 s filter warmup) so the IIR pink filter is in steady state.
    for chunk in samples[48_000..].chunks(SPECTRUM_HOP) {
        if let Some(frame) = analyzer.push_samples(chunk, rate) {
            for (acc, &db) in power_sum.iter_mut().zip(frame.bins_db.iter()) {
                *acc += 10.0_f64.powf(f64::from(db) / 10.0);
            }
            hop_count += 1;
        }
    }
    assert!(hop_count > 100);

    // Check midband flatness under +3.0 dB/oct pink compensation (300 Hz..6000 Hz).
    let mut tilted_3db = Vec::new();
    for (i, &sum_p) in power_sum.iter().enumerate() {
        let hz = bin_center_hz(i);
        if (300.0..=6000.0).contains(&hz) {
            let db = (10.0 * (sum_p / hop_count as f64).log10()) as f32;
            tilted_3db.push(db + 3.0 * (hz / 1000.0).log2());
        }
    }
    let mean = tilted_3db.iter().sum::<f32>() / tilted_3db.len() as f32;
    let max_dev = tilted_3db.iter().map(|&v| (v - mean).abs()).fold(0.0_f32, f32::max);
    assert!(max_dev <= 1.0, "pink noise +3 dB/oct deviation = {max_dev} dB");
}
