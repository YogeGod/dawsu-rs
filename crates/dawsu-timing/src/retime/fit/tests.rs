use super::*;

fn grid() -> Vec<f64> {
    (0..13).map(|i| 101.375 + i as f64 * 480.25).collect()
}

fn pins() -> Vec<bool> {
    (0..13).map(|i| matches!(i, 0 | 6 | 12)).collect()
}

fn hit(time_ms: f64, strength: f64) -> Attack {
    Attack { time_ms, strength }
}

#[test]
fn tight_tracks_strong_beats_despite_repeated_weaker_peaks() {
    let x = grid();
    let mut hits = vec![];
    for &t in &x {
        hits.extend([hit(t, 0.55); 10]);
        hits.push(hit(t + 16., 1.));
    }
    let y = optimize(Method::Tight, &x, &pins(), &[false; 12], &hits, &|| false).unwrap();
    for i in [0, 6, 12] {
        assert_eq!(y[i], x[i]);
    }
    for i in [2, 3, 4, 8, 9, 10] {
        assert!((y[i] - x[i] - 16.).abs() <= 5., "{y:?}");
    }
    assert!(y.windows(2).all(|p| p[0] < p[1]));
}

#[test]
fn flexible_reaches_quiet_triplets_and_offbeats() {
    let x = grid();
    let mut hits = vec![hit(x[0], 1.), hit(x[1], 1.)];
    for &t in &x[2..5] {
        for f in [1. / 3., 0.5, 2. / 3.] {
            hits.push(hit(t + 480.25 * f + 24., 0.35));
        }
    }
    assert_eq!(optimize(Method::Tight, &x, &pins(), &[false; 12], &hits, &|| false).unwrap(), x);
    let y = optimize(Method::Flexible, &x, &pins(), &[false; 12], &hits, &|| false).unwrap();
    for i in 2..5 {
        for f in [1. / 3., 0.5, 2. / 3.] {
            assert!((y[i] + f * (y[i + 1] - y[i]) - x[i] - 480.25 * f - 24.).abs() <= 5., "{y:?}");
        }
    }
    assert_eq!(y[6..], x[6..]);
}

#[test]
fn keep_fractional_grid_when_already_aligned() {
    let x = grid();
    let hits: Vec<_> = x.iter().map(|&t| hit(t, 1.)).collect();
    for m in [Method::Tight, Method::Flexible] {
        assert_eq!(optimize(m, &x, &pins(), &[false; 12], &hits, &|| false).unwrap(), x);
    }
}

#[test]
fn invalid_silent_or_cancelled() {
    let x = grid();
    for m in [Method::Tight, Method::Flexible] {
        for hits in [&[][..], &[hit(111., 0.), hit(215., 0.)], &[hit(111., 1.), hit(f64::NAN, 1.)]] {
            assert!(optimize(m, &x, &pins(), &[false; 12], hits, &|| false).is_err());
        }
        let hits = [hit(123., 1.), hit(600., 1.)];
        assert!(optimize(m, &x, &[], &[false; 12], &hits, &|| false).is_err());
        assert!(optimize(m, &x, &pins(), &[false; 12], &hits, &|| true).is_err());
        let mut bad = x.clone();
        bad[1] = bad[0];
        assert!(optimize(m, &bad, &pins(), &[false; 12], &hits, &|| false).is_err());
    }
}

#[test]
fn no_jitter_for_small_detector_errors() {
    let x = grid();
    let hits: Vec<_> = x.iter().enumerate().map(|(i, &t)| hit(t + if i % 2 == 0 { 2. } else { -2. }, 1.)).collect();
    for m in [Method::Tight, Method::Flexible] {
        assert_eq!(optimize(m, &x, &pins(), &[false; 12], &hits, &|| false).unwrap(), x, "{m:?}");
    }
}

#[test]
fn flexible_one_strike_per_snap_and_one_snap_per_strike() {
    // At 120 ms per beat, quarter and third snaps are just 10 ms apart.
    let a = Target { time: 35., weight: 1., fraction: 0. };
    let score = flexible(&[a, a], 0., 120., 0.);
    assert!((score - 0.92 * (1. + 0.058 / 5.)).abs() < 1e-10);
}

#[test]
fn full_velocity_budget_is_exclusive_to_flexible() {
    let x = [0., 320., 640., 960., 1280.];
    let hits = [hit(352., 1.), hit(672., 1.), hit(992., 1.)];
    let pinned = [true, false, false, false, true];
    let tight = optimize(Method::Tight, &x, &pinned, &[false; 4], &hits, &|| false).unwrap();
    let flex = optimize(Method::Flexible, &x, &pinned, &[false; 4], &hits, &|| false).unwrap();
    assert!(tight[1] - x[1] <= 19.2);
    assert!((flex[1] - 352.).abs() <= 5.);
}

#[test]
fn interrupted_beats_keep_both_ends_and_allow_fitting_on_each_side() {
    for gap in [1., 50., 2400.] {
        let times: Vec<_> = (0..14).map(|i| i as f64 * 500. + if i > 6 { gap - 500. } else { 0. }).collect();
        let hits: Vec<_> = times.iter().map(|&t| hit(t + 14., 1.)).collect();
        let mut pinned = [false; 14];
        pinned[0] = true;
        pinned[13] = true;
        let mut interrupted = [false; 13];
        interrupted[6] = true;
        for method in [Method::Tight, Method::Flexible] {
            let fit = optimize(method, &times, &pinned, &interrupted, &hits, &|| false).unwrap();
            assert_eq!(fit[6..=7], times[6..=7]);
            for i in [3, 10] {
                assert!((fit[i] - times[i] - 14.).abs() <= 5., "{method:?} {fit:?}");
            }
        }
    }
}
