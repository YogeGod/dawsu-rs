//! Synthetic sound in sample time. No decoder, map offset, or reference labels enter analyze.
use dawsu_timing::{Analysis, Line, analyze};
use std::f32::consts::TAU;

fn run(samples: &[f32], channels: usize, rate: u32) -> Analysis {
    let answer = analyze(samples, channels, rate, &|| false, &|_| {}).unwrap();
    for lines in [&answer.pulse, &answer.lines] {
        assert!(lines.windows(2).all(|p| p[0].time_ms < p[1].time_ms));
        assert!(lines.iter().all(|l| l.time_ms.is_finite() && l.time_ms.fract() == 0. && (100.0..=2000.0).contains(&l.beat_ms) && l.meter > 0));
    }
    assert!(answer.attacks.iter().all(|a| a.time_ms.is_finite() && a.strength.is_finite()));
    assert!(answer.margins.iter().all(|m| m.start_ms < m.end_ms && m.count.is_finite() && m.phase.is_finite()));
    answer
}

// A short click followed by a damped drum. Alternate low and high hits, accent beat one.
fn drums(rate: u32, intervals: impl IntoIterator<Item = f64>) -> (Vec<f32>, Vec<f64>) {
    let mut time = 173.;
    let mut beats = Vec::new();
    for interval in intervals {
        beats.push(time);
        time += interval;
    }
    let frame = |ms: f64| (ms * f64::from(rate) / 1000.).round() as usize;
    let mut samples = vec![0.; frame(time)];
    for (i, &ms) in beats.iter().enumerate() {
        let hz = if i % 2 == 0 { 80. } else { 225. };
        let level = [1., 0.7, 0.85, 0.7][i % 4];
        for (j, x) in samples[frame(ms)..].iter_mut().take(frame(75.)).enumerate() {
            let t = j as f32 / rate as f32;
            *x = level * (TAU * hz * t).cos() * (-65. * t).exp();
        }
    }
    (samples, beats)
}

fn check_grid(lines: &[Line], beats: &[f64]) {
    check_alignment(lines, beats, 13.);
}

fn check_alignment(lines: &[Line], beats: &[f64], tolerance: f64) {
    assert!(!lines.is_empty());
    let mut misses = Vec::new();
    for &ms in beats {
        let i = lines.partition_point(|l| l.time_ms <= ms).saturating_sub(1);
        let l = lines[i];
        let nearest = l.time_ms + ((ms - l.time_ms) / l.beat_ms).round() * l.beat_ms;
        if (ms - nearest).abs() > tolerance {
            misses.push(ms);
        }
    }
    assert!(misses.is_empty(), "missed {misses:?} on {lines:?}");
}

#[test]
fn fixed_grid_at_an_odd_sample_rate() {
    let (samples, beats) = drums(11_025, [500.; 24]);
    let found = run(&samples, 1, 11_025);
    check_grid(&found.pulse, &beats);
    check_alignment(&found.lines, &beats, 1.);
    assert!(found.lines.iter().all(|l| (l.beat_ms - 500.).abs() < 1.), "{:?}", found.lines);
    assert!(!found.margins.is_empty());
    for ms in beats {
        assert!(found.attacks.iter().any(|a| (a.time_ms - ms).abs() <= 4.), "missing attack at {ms}");
    }
}

#[test]
fn stereo_keeps_one_sided_and_opposite_polarity_hits() {
    let (samples, beats) = drums(22_050, [500.; 16]);
    for (left, right) in [(1., 0.), (0., 1.), (1., -1.)] {
        let stereo: Vec<_> = samples.iter().flat_map(|x| [left * x, right * x]).collect();
        let found = run(&stereo, 2, 22_050);
        check_alignment(&found.lines, &beats, 1.);
    }
}

#[test]
fn silence_and_short_noise_do_not_make_a_clock() {
    let mut seed = 17_u32;
    let noise: Vec<_> = (0..32_000)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as i32 as f32 / i32::MAX as f32
        })
        .collect();
    // Longer noise can yield a spurious pulse. Check safety and repeatability independently.
    assert_eq!(run(&noise, 1, 8000), run(&noise, 1, 8000));
    for samples in [&noise[..15_000], &[0.; 32000]] {
        let found = run(samples, 1, 8000);
        assert!(found.pulse.is_empty() && found.lines.is_empty() && found.margins.is_empty());
    }
}

#[test]
fn eight_concurrent_callers_match_a_single_run() {
    let (samples, beats) = drums(8000, [500.; 12]);
    let reference = run(&samples, 1, 8000);
    check_grid(&reference.pulse, &beats);
    std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..8).map(|_| scope.spawn(|| run(&samples, 1, 8000))).collect();
        for job in jobs {
            assert_eq!(job.join().unwrap(), reference);
        }
    });
}

#[test]
fn slow_acceleration() {
    let (samples, beats) = drums(22_050, (0..64).map(|i| 532. - f64::from(i)));
    let found = run(&samples, 1, 22_050);
    check_alignment(&found.lines, &beats, 3.);
}

#[test]
fn tempo_change() {
    let (samples, beats) = drums(8000, [500.; 32].into_iter().chain([400.; 32]));
    let found = run(&samples, 1, 8000);
    check_alignment(&found.lines, &beats, 1.);
    check_grid(&found.pulse, &beats[..32]);
    check_grid(&found.pulse, &beats[32..]);
    assert!((found.lines.first().unwrap().beat_ms - 500.).abs() < 1.);
    assert!((found.lines.last().unwrap().beat_ms - 400.).abs() < 1.);
}

#[test]
fn low_rate_refinement_preserves_phase() {
    let (samples, beats) = drums(8000, [500.; 12]);
    let found = run(&samples, 1, 8000);
    check_grid(&found.pulse, &beats);
    check_alignment(&found.lines, &beats, 1.);
}

#[test]
fn refinement_preserves_tempo_change() {
    let (samples, beats) = drums(22_050, [500.; 32].into_iter().chain([400.; 32]));
    let found = run(&samples, 1, 22_050);
    assert!(found.lines.iter().any(|line| line.time_ms == beats[32] && (line.beat_ms - 400.).abs() < 1.));
    check_alignment(&found.lines, &beats[..32], 1.);
    check_alignment(&found.lines, &beats[32..], 1.);
}
