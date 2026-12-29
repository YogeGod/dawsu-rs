use super::*;

#[test]
fn short_audio_keeps_clock_and_no_margin() {
    let input = [Line::new(1., 500., 4)];
    let (out, gaps) = refine(Audio { samples: &[0.; 8001], channels: 1, rate: 8000 }, &input, &|| false);
    assert_eq!(out, input);
    assert_eq!(gaps, [Margin { start_ms: 0., end_ms: 1001., count: 0., phase: 0. }]);
}

#[test]
fn margins_price_the_best_whole_alternative() {
    let (path, margin) = reading::path(&[vec![7., 0.], vec![0., 12.], vec![4., 0.]], 8.);
    assert_eq!(path, [1, 1, 1]);
    assert_eq!(margin, [1., 1., 1.]);
}

#[test]
fn interior_tempo_change_restores_next_downbeat() {
    let t = [0., 500., 1000., 1300., 1600., 1900., 2200., 2500., 2800., 3100., 3400., 3700.];
    let lines = barplan::represent(&t, &[(0, 4), (4, 4), (8, 4)], false, &|| false).unwrap();
    let mut hidden = Line::new(1000., 300., 4);
    hidden.omit_first_bar = true;
    assert_eq!(lines, [Line::new(0., 500., 4), hidden, Line::new(1600., 300., 4)]);
}

// Frozen S1 scoreline.refine, 12 seconds of synthetic impulses.
#[test]
fn alternating_impulses_select_the_reference_phase() {
    let mut samples = vec![0.; 192000];
    for i in 0..48 {
        samples[i * 4000] = [1., 0.12, 0.43, 0.08, 0.56, 0.05, 0.22, 0.07][i % 8];
    }
    let audio = Audio { samples: &samples, channels: 1, rate: 16000 };
    let (out, gaps) = refine(audio, &[Line::new(0., 500., 4)], &|| false);
    assert_eq!(out, [Line::new(1938., 500., 4)]);
    assert_eq!(gaps.len(), 1);
    assert!((gaps[0].count - 17.65358571150641).abs() < 0.001, "{gaps:?}");
    assert!((gaps[0].phase - 10.091320086083186).abs() < 0.001, "{gaps:?}");
}

// S1 ran the same stereo impulses at 8, 16, 22.05, 44.1 and 48 kHz.
// All five returned these endpoints, including two hidden changes before the first full bar.
#[test]
fn stereo_tempo_change_switches_to_triple_meter() {
    let mut samples = vec![0f32; 8000 * 36 * 2];
    for i in 0..164 {
        let start = if i < 64 { i * 2000 } else { 128000 + (i - 64) * 1600 };
        samples[start * 2] = if i < 80 { [1., 0.12, 0.43, 0.08, 0.56, 0.05, 0.22, 0.07][i % 8] } else { [0.45, 0.12, 0.8, 0.35, 0.01, 0.05][i % 6] };
        samples[(start + 9) * 2 + 1] = if i < 80 { 0.125 } else { 0.2 };
    }
    let audio = Audio { samples: &samples, channels: 2, rate: 8000 };
    let (out, gaps) = refine(audio, &[Line::new(0., 500., 4), Line::new(16000., 400., 4)], &|| false);
    let mut expected =
        [Line::new(1438., 14499. / 29., 4), Line::new(15937., 413., 4), Line::new(16350., 400., 4), Line::new(17150., 400., 4), Line::new(18750., 400., 3)];
    expected[1].omit_first_bar = true;
    expected[2].omit_first_bar = true;
    assert_eq!(out, expected);
    assert_eq!(gaps.len(), 2);
    assert_eq!((gaps[0].end_ms, gaps[1].start_ms), (16000., 16000.));
    assert!((gaps[0].count - 24.210212803915027).abs() < 0.001);
    assert!((gaps[1].count - 20.689439863458603).abs() < 0.001);
    assert!((gaps[1].phase - 33.72480155147895).abs() < 0.001);
}

#[test]
fn cancellation_during_spectra_returns_the_compact_clock() {
    let samples = vec![0.; 8000 * 8];
    let input = [Line::new(0., 500., 4)];
    let calls = std::cell::Cell::new(0);
    let (out, gaps) = refine(Audio { samples: &samples, channels: 1, rate: 8000 }, &input, &|| {
        calls.set(calls.get() + 1);
        calls.get() >= 3
    });
    assert_eq!(calls.get(), 3);
    assert_eq!(out, input);
    assert_eq!(gaps, [Margin { start_ms: 0., end_ms: 8000., count: 0., phase: 0. }]);
}

#[test]
fn continuous_inverted_stereo_keeps_mono_attacks_and_pitch() {
    let mono: Vec<f32> = (0..96000).map(|i| (i as f32 * 0.057).sin() * if i % 12000 < 2000 { 0.8 } else { 0.13 }).collect();
    let clock: Vec<_> = (0..8).map(|i| i as f64 * 250.).collect();
    let evidence = |samples: &[f32], channels| {
        let audio = Mix::new(Audio { samples, channels, rate: 48000 }, &|| false).unwrap();
        let ticks = tables::ticks(audio, &clock, &|| false).unwrap();
        let sound = features::extract(audio, &clock, &|| false).unwrap();
        (ticks, sound.tone)
    };
    let (ticks, pitch) = evidence(&mono, 1);
    assert!(ticks.iter().any(|t| t[18] > 0.));
    assert!(pitch.iter().flatten().flatten().any(|&v| v > 0.));
    for gain in [-1., -0.99999] {
        let stereo: Vec<_> = mono.iter().flat_map(|&v| [v, gain * v]).collect();
        let (actual, tone) = evidence(&stereo, 2);
        assert!(ticks == actual, "attack evidence lost at gain {gain}");
        assert!(pitch == tone, "pitch evidence lost at gain {gain}");
    }
}

#[test]
fn ordinary_stereo_keeps_s1_sum_order_and_can_stop() {
    let samples: Vec<_> = (0..40003).map(|i| (i as f32 * 0.017).sin()).chain([0.]).collect();
    let audio = Audio { samples: &samples, channels: 2, rate: 96000 };
    let mix = Mix::new(audio, &|| false).unwrap();
    for dec in [1, 2, 4] {
        let expected = samples.chunks_exact(2 * dec).map(|c| (c.iter().sum::<f32>() / c.len() as f32).to_bits());
        assert!(mix.mono(dec, &|| false).unwrap().iter().map(|x| x.to_bits()).eq(expected));
    }
    let polls = std::cell::Cell::new(0);
    let cancel = || {
        polls.set(polls.get() + 1);
        polls.get() == 2
    };
    assert!(Mix::new(audio, &cancel).is_none());
    polls.set(0);
    assert!(mix.mono(2, &cancel).is_none());
}
