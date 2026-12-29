use super::*;

const X: [f64; 10] = [5., 508., 999., 1504., 1999., 2499., 2920., 3330., 3745., 4158.];

#[test]
fn s1_endpoint_and_slot_searches() {
    let w = [1.; 10];
    let reduced = simplify::reduce(&X, &w, &X, 70., &|| false).unwrap();
    for (a, b) in reduced.iter().zip([5., 503.8, 1002.6, 1501.4, 2000.2, 2499., 2913.75, 3328.5, 3743.25, 4158.]) {
        assert!((a - b).abs() < 1e-8);
    }
    let times = series(10, |i| X[i] + (i % 4) as f64);
    assert_eq!(slotfit::optimize(&X, &times, &w, &|| false).unwrap(), [5., 507., 1003., 1504., 2001., 2500., 2920., 3333., 3746., 4159.]);
}

#[test]
fn s1_sheet_keeps_phase_reset() {
    let lines = sheet::layout(&X, &[1.; 10], &[(1, 4), (5, 3), (8, 3)], &|| false);
    assert_eq!(lines, vec![Line::new(5., 503., 4), Line::new(508., 492., 4), Line::new(1000., 1502. / 3., 4), Line::new(2502., 1657. / 4., 3)]);
    assert!(sheet::layout(&[0., 30.], &[1.; 2], &[], &|| false).is_empty());
}

#[test]
fn s1_meter_and_phase_on_periodic_features() {
    let value = |i: usize| (i * 37 % 157) as f64 / 157.;
    let q = Features {
        n: 16000,
        s: series(16000, value),
        a: series(16000, value),
        col: std::array::from_fn(|j| series(4000, |i| value(j * 4000 + i))),
        energy: (0..4000).map(|i| std::array::from_fn(|j| value(i * 8 + j))).collect(),
        chroma: (0..1000).map(|i| std::array::from_fn(|j| value(i * 24 + j))).collect(),
        ..Features::default()
    };
    let x = series(32, |i| i as f64 * 500.);
    assert_eq!(bars::suggest(&q, &x, &|| false), vec![(0, 6), (6, 6), (12, 6), (18, 6), (24, 6), (30, 6)]);
    let v = parity::votes(&q, &x, &|| false).unwrap();
    for (i, e) in [(0, 0.02640932), (10, 0.16682145), (22, 1.11306837), (31, -0.67805069)] {
        assert!((v[i] - e).abs() < 1e-7, "{i}: {}", v[i]);
    }
}

#[test]
fn stable_anchor_and_cancellation() {
    let a = [5., 500., 0., 0., 0.2, 0., 0., 0., 0., 0.];
    let x = series(40, |i| 5. + 500. * i as f64);
    assert!(steady::stay(&x, &a));
    assert_eq!(steady::position(&a, 20000.), (5., 500.));
    assert!(simplify::reduce(&x, &[1.; 40], &x, 155., &|| true).is_none());
}

#[test]
fn s1_compact_steady_and_moving_with_focused_edges() {
    let value = |i: usize| (i * 37 % 157) as f64 / 157.;
    let mut q = Features {
        n: 36000,
        s: series(36000, value),
        a: series(36000, value),
        col: std::array::from_fn(|j| series(9000, |i| value(j * 9000 + i))),
        energy: (0..9000).map(|i| std::array::from_fn(|j| value(i * 8 + j))).collect(),
        chroma: (0..2250).map(|i| std::array::from_fn(|j| value(i * 24 + j))).collect(),
        ..Features::default()
    };
    for moving in [false, true] {
        let coarse = series(72, |i| 7. + i as f64 * 500. - if moving { i.saturating_sub(32) as f64 * 70. } else { 0. });
        q.t = series(72, |i| coarse[i] + (i % 4) as f64);
        q.w = vec![1.; 72];
        q.edge = (q.t.clone(), vec![4.; 72], vec![1.; 72]);
        q.crisp = (vec![0.85; 72], series(72, |i| q.t[i] + 0.5));
        let votes = parity::votes(&q, &coarse, &|| false).unwrap();
        let expected = if moving { -0.22640257 } else { 0.42669951 };
        assert!((votes[46] - expected).abs() < 1e-6, "{}", votes[46]);
        let path = Path { coarse, anchors: vec![[7., 500., 0., 0., 0.2, 0., 0., 0., 0., 0.]] };
        let expected =
            if moving { vec![Line::new(7., 500., 6), Line::new(16007., 430., 6), Line::new(17727., 15483. / 36., 6)] } else { vec![Line::new(1007., 500., 6)] };
        assert_eq!(compact(&q, path, &|| false), expected);
    }
}

#[test]
fn final_fit_stops_inside_the_dense_search() {
    let q = Features { n: 65000, ..Default::default() };
    let coarse = series(130, |i| i as f64 * 500.);
    let calls = std::cell::Cell::new(0);
    let cancel = || {
        calls.set(calls.get() + 1);
        calls.get() == 3
    };
    // Empty attacks leave only the entry check and the search's 64-beat checks.
    assert!(fixed(&q, &(vec![], vec![]), &coarse, None, &cancel).is_none());
    assert_eq!(calls.get(), 3);
}
