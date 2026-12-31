use super::*;

#[test]
fn attack_times_measure_the_silence_and_the_late_impact() {
    // 1 kHz rate: 12 frames of silence, a soft rise, then the peak at frame 20.
    let mut s = vec![0.0_f32; 40];
    s[12] = 0.01;
    s[16] = 0.2;
    s[20] = -0.8;
    let t = attack_times(&s, 1, 1_000);
    assert_eq!((t.lead_ms, t.impact_ms), (12.0, 20.0));
    let stereo: Vec<f32> = s.iter().flat_map(|v| [0.0, *v]).collect();
    assert_eq!(attack_times(&stereo, 2, 1_000), t, "frames, not samples");
    assert_eq!(attack_times(&[0.0001; 8], 1, 1_000), AttackTimes::default(), "silence has no attack");
    assert_eq!(attack_times(&[], 1, 0), AttackTimes::default());
}

#[test]
fn a_click_lands_in_its_own_column_and_keeps_its_sign() {
    // 1,000 silent frames, a negative click at frame 500, stereo.
    let mut s = vec![0.0_f32; 2_000];
    s[1_000] = -0.5;
    s[1_001] = 0.25;
    let w = WaveColumns::from_samples(&s, 2, 100);
    assert_eq!(w.len(), 100);
    assert_eq!(w.min[50], -64, "the negative half stays negative (-0.5 * 127 rounded away from 0)");
    assert_eq!(w.max[50], 32);
    assert!(w.rms[50] > 0);
    assert!(w.min[..50].iter().chain(&w.max[..50]).all(|v| *v == 0), "silence before the click is flat");
}

#[test]
fn a_quiet_sample_never_rounds_to_zero_and_nan_counts_as_silence() {
    let w = WaveColumns::from_samples(&[0.001, f32::NAN, f32::INFINITY, -0.001], 1, 4);
    assert_eq!(w.max, [1, 0, 0, -1]);
    assert_eq!(w.min, [1, 0, 0, -1]);
}

#[test]
fn fewer_frames_than_columns_fill_every_column() {
    let w = WaveColumns::from_samples(&[0.5, -0.5], 1, 8);
    assert_eq!(w.max, [64, 64, 64, 64, -64, -64, -64, -64]);
    assert_eq!(WaveColumns::from_samples(&[], 2, 3), WaveColumns { min: vec![0; 3], max: vec![0; 3], rms: vec![0; 3] });
}

#[test]
fn folding_keeps_extremes_and_stretching_repeats() {
    let w = WaveColumns { min: vec![-10, 0, -127, 0], max: vec![10, 127, 0, 5], rms: vec![255, 0, 255, 0] };
    let folded = w.fold(2);
    assert_eq!(folded.len(), 2);
    assert_eq!((folded[0].min, folded[0].max), (-10.0 / 127.0, 1.0));
    assert_eq!((folded[1].min, folded[1].max), (-1.0, 5.0 / 127.0));
    assert!((folded[0].rms - (0.5_f32).sqrt()).abs() < 1e-6);
    let wide = w.fold(8);
    assert_eq!(wide[0], wide[1]);
    assert_eq!(wide[2].max, 1.0);
    assert!(WaveColumns::default().fold(3).iter().all(|p| p.max == 0.0));
}

#[test]
fn song_levels_keep_a_click_in_place_at_every_zoom() {
    // 10 s at 8 kHz mono: silence, then a negative click at 2.5 s.
    let rate = 8_000;
    let mut s = vec![0.0_f32; 10 * rate as usize];
    s[20_000] = -0.75;
    let levels = WaveLevels::from_samples(&s, 1, rate);
    assert_eq!(levels.duration_ms, 10_000.0);
    assert_eq!(levels.levels[0].len(), 40_000, "0.25 ms columns");
    assert!(levels.levels.len() == 3 && levels.levels.last().unwrap().len() >= LEVEL_MIN_COLUMNS);
    for ms_per_px in [0.05, 0.3, 1.0, 5.0, 20.0] {
        let width = 200;
        let start = 2_500.0 - 100.0 * ms_per_px;
        let px = levels.pixels(start, ms_per_px, width);
        let first = px.iter().position(|p| p.is_some_and(|p| p.min < 0.0)).expect("the click shows");
        assert!((first as i64 - 100).abs() <= 1, "click at pixel {first} at {ms_per_px} ms/px");
        assert!(px[..first].iter().all(|p| p.is_some_and(|p| p.max == 0.0 && p.min == 0.0)), "flat before the attack");
        assert!((px[first].unwrap().min + 0.75).abs() < 0.01, "the click keeps its depth and sign");
    }
    let edge = levels.pixels(-10.0, 1.0, 20);
    assert!(edge[..10].iter().all(Option::is_none) && edge[10].is_some(), "before the audio is empty");
    assert!(levels.pixels(10_000.0, 1.0, 3).iter().all(Option::is_none), "after the audio is empty");
    assert!(WaveLevels::from_samples(&[], 2, 44_100).pixels(0.0, 1.0, 2).iter().all(Option::is_none));
}
