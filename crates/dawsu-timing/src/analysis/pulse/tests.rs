use super::*;

// Frozen S1, forty impulses with a nine-beat jitter cycle and five-beat accents.
fn clicks() -> Features {
    let mut q = Features { n: 12800, s: vec![0.; 12800], col: std::array::from_fn(|_| vec![0.; 3200]), ..Default::default() };
    for i in 0..40 {
        let t = 99 + i * 320 + i * 7 % 9;
        let w = 0.65 + 0.08 * (i % 5) as f64;
        q.s[t] = w as f32 as f64;
        q.t.push(t as f64);
        q.w.push(w);
        for (j, c) in q.col.iter_mut().enumerate() {
            c[t / 4] = w * (j + 1) as f64 / 8.;
        }
    }
    q.a = q.s.clone();
    q.edge = (q.t.clone(), q.w.iter().map(|w| w * 4.).collect(), q.w.clone());
    q
}
#[test]
fn response_and_motion() {
    let q = clicks();
    let y = image(q.n, &q.t, &q.w, 5., 1.45, 0.22, &|| false).unwrap();
    for (v, w) in y[99..102].iter().zip([0.29412319, 0.28946221, 0.27600527]) {
        assert!((v - w).abs() < 1e-8);
    }
    let u: Vec<_> = q.t[..7].iter().map(|t| t - 5.).collect();
    assert_eq!(fit(q.n, &q.t, &q.w, &u, &|| false).unwrap(), [100., 424., 743., 1062., 1381., 1703., 2025.]);
}
#[test]
fn reference_path() {
    let q = clicks();
    let p = track(&q, &|| false).unwrap();
    let expected = [
        100, 424, 744, 1064, 1384, 1704, 2024, 2340, 2660, 2980, 3304, 3624, 3944, 4264, 4584, 4904, 5220, 5540, 5860, 6184, 6504, 6824, 7144, 7464, 7784,
        8100, 8420, 8740, 9064, 9384, 9704, 10024, 10344, 10664, 10980, 11300, 11620, 11944, 12264, 12584,
    ];
    assert_eq!(p.coarse, expected.map(f64::from));
    for (v, w) in p.anchors[0].iter().zip([102.279794, 320.035024, 4., 1.80607294, 0.628784428, 2.12094209, 0.584127514, 0., 0., 0.]) {
        assert!((v - w).abs() < 1e-6, "{v} vs {w}");
    }
}
#[test]
fn refusal_and_cancellation() {
    assert!(track(&Features::default(), &|| false).is_none());
    assert!(track(&clicks(), &|| true).is_none());
}

fn accents(n: usize, period: usize, group: usize, weak: f64) -> Features {
    let mut q = Features { n, s: vec![0.; n], col: std::array::from_fn(|_| vec![0.; 1 + n / 4]), ..Default::default() };
    for (i, t) in (100..n - 100).step_by(period).enumerate() {
        let w = if i % group == 0 { 1. } else { weak };
        q.s[t] = w as f32 as f64;
        q.t.push(t as f64);
        q.w.push(w);
        for (j, c) in q.col.iter_mut().enumerate() {
            c[t / 4] = w * (j + 1) as f64 / 8.;
        }
        if group == 3 {
            for c in &mut q.col[4..] {
                c[t / 4] = 0.;
            }
            q.col[1][t / 4] = if i % 3 == 0 { 1. } else { 0.04 };
        }
    }
    q.a = q.s.clone();
    q.edge = (q.t.clone(), q.w.iter().map(|w| w * 4.).collect(), q.w.clone());
    q
}
#[test]
fn sparse_halves_and_safe_triplets() {
    // S1 choices sparse and three_2, respectively.
    for (q, n, d) in [(accents(25001, 320, 2, 0.52), 39, 640.), (accents(25601, 200, 3, 0.72), 43, 600.)] {
        let p = track(&q, &|| false).unwrap();
        assert_eq!(p.coarse, series(n, |i| 100. + i as f64 * d));
        assert!(p.anchors.is_empty());
    }
}
#[test]
fn splice_keeps_matching_boundaries() {
    let x = series(31, |i| i as f64 * 400.);
    let y = series(41, |i| i as f64 * 300.);
    let result = switches::join(&x, &y, &[(2500., 9400.)]).unwrap();
    assert_eq!(result, [&x[..7], &y[9..32], &x[24..]].concat());
}
#[test]
fn related_rates_require_real_passages() {
    let anchors = [[0., 400., 4., 1., 0., 0., 0., 0., 0., 0.], [0., 600., 4., 2., 0., 0., 0., 0., 0., 0.]];
    let mut x = series(32, |i| i as f64 * 400.);
    assert!(meter::related(&x, &anchors).is_none());
    x.extend(series(20, |i| 12400. + (i + 1) as f64 * 600.));
    assert_eq!(meter::related(&x, &anchors), Some(anchors[1]));
}
