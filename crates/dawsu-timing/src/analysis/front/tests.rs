use super::*;

fn close(x: f64, expected: f64) {
    assert!((x - expected).abs() < 1e-6, "{x} vs {expected}");
}

#[test]
fn s1_opposite_stereo_clicks_at_44100() {
    let mut samples = vec![0.; 2 * 44107];
    for ms in [125., 347., 811.] {
        let i = (ms * 44.1_f64).round_ties_even() as usize + 2;
        samples[2 * i..2 * i + 2].copy_from_slice(&[0.75, -0.75]);
    }
    let q = describe(Audio { samples: &samples, channels: 2, rate: 44100 }, &|| false).unwrap();
    assert_eq!((q.n, q.energy.len(), q.chroma.len()), (1000, 251, 63));
    assert_eq!(q.t.len(), 3);
    close(q.t[0], 121.49661582);
    close(q.w[0], 1.20177362);
    assert_eq!((q.s[121], q.a[121]), (1.2021484375, 1.16796875));
    assert_eq!(q.edge.2, [4.; 3]);
    close(q.edge.0[0], 124.48792044);
    close(q.edge.1[0], 25.21628356);
    close(q.crisp.0[0], 0.99882169);
    close(q.crisp.1[0], 124.68788862);
    close(combine(&q).1[0], 1.03025540);
    close(focus(&q).0[0], 124.52791407);
    close(focus(&q).1[0], 0.99925933);
    assert_eq!(q.energy[31], [0.31298828125; 8]);
    assert_eq!(q.chroma[8][0], 0.7587890625);
    for (field, expected) in q.col.iter().zip([1.48046875, 0.51513672, 1.11328125, 1.22167969, -0.70019531, 0.00396347, 0.00367165, 0.00349617]) {
        close(field[31], expected);
    }
}

#[test]
fn short_silence_and_cancellation() {
    let audio = Audio { samples: &[0.; 801], channels: 1, rate: 8000 };
    let q = describe(audio, &|| false).unwrap();
    assert_eq!(q.col[0], vec![0.; 26]);
    assert!(q.t.is_empty() && focus(&q).0.is_empty());
    assert!(describe(audio, &|| true).is_none());
}

#[test]
fn mix_prefers_right_on_tie_and_keeps_unmatched_attacks() {
    let q = Features { t: vec![10., 16., 30.], w: vec![1., 2., 3.], edge: (vec![13., 25.], vec![2., 2.], vec![0., 0.]), ..Features::default() };
    let (t, w) = combine(&q);
    assert_eq!(t, [10., 13., 25., 30.]);
    for (x, y) in w.into_iter().zip([0.15, 1.15, 0.85, 0.45]) {
        close(x, y);
    }
}

#[test]
fn s1_low_rate_has_only_two_upper_bands() {
    let mut samples = vec![0.; 2 * 8007];
    for ms in [125, 347, 811] {
        let i = ms * 8 + 2;
        samples[2 * i..2 * i + 2].copy_from_slice(&[0.75, -0.75]);
    }
    let audio = Audio { samples: &samples, channels: 2, rate: 8000 };
    let q = describe(audio, &|| false).unwrap();
    assert_eq!(q.edge.2, [2.; 3]);
    close(q.edge.0[0], 123.91120437);
    close(q.crisp.1[0], 123.95480963);
    assert_eq!(q.energy[31][7], 0.);
    close(q.col[1][31], 0.45629883);
    close(q.col[7][31], 0.00277519);
    let calls = std::cell::Cell::new(0);
    let cancel = || {
        calls.set(calls.get() + 1);
        calls.get() >= 4
    };
    assert!(describe(audio, &cancel).is_none());
}
