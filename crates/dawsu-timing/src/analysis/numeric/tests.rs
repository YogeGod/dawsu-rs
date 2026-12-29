use super::*;

#[test]
fn linear_statistics_handle_empty_ties_and_negative_zero() {
    assert_eq!(mean(&[]), 0.0);
    assert_eq!(median(&[]), 0.0);
    assert_eq!(percentile(&[], 50.0), 0.0);
    assert_eq!(median(&[-0.0]).to_bits(), 0);
    assert_eq!(median(&[7., 2., 2., 5.]), 3.5);
    assert_eq!(percentile(&[7., 2., 2., 5.], 75.), 5.5);
    assert!(percentile(&[1., f64::NAN], 10.).is_nan());
}

#[test]
fn filters_match_scipy_on_short_curves_and_even_windows() {
    let x = [1., 2., 4.];
    assert_eq!(uniform(&x, 8, false), [2.75, 2.5, 2.125]);
    assert_eq!(uniform(&x, 8, true), [1.875, 2.25, 2.625]);
    assert_eq!(maximum(&[4., 1., 2.], 2), [4., 4., 2.]);
    assert_eq!(maximum(&x, 9), [4.; 3]);
    for (got, expected) in gaussian(&x, 1.).iter().zip([1.485062447558065, 2.29609640370192, 3.2188411487400153]) {
        assert!((got - expected).abs() < 1e-14);
    }
    assert!(uniform(&[], 3, true).is_empty());
    assert!(maximum(&[], 3).is_empty());
    assert!(gaussian(&[], 1.).is_empty());
}

#[test]
fn half_rounds_ties_at_normal_subnormal_and_overflow_boundaries() {
    assert_eq!(half(1.0 + 2f64.powi(-11)), 1.0);
    assert_eq!(half(3.0 * 2f64.powi(-25)), 2f64.powi(-23));
    assert_eq!(half(-2f64.powi(-25)).to_bits(), (-0.0f64).to_bits());
    assert_eq!(half(65519.), 65504.);
    assert_eq!(half(-65520.), f64::NEG_INFINITY);
}

#[test]
fn resampling_keeps_phase_and_rounds_length_up() {
    let resample = |x: &[f32], up, down| resample(x, up, down, &|| false).unwrap();
    let x = [1., 2., 4.];
    assert_eq!(resample(&x, 4, 6), [0.68317384, 3.3017728]);
    assert_eq!(resample(&x, 1, 2).len(), 2);
    assert_eq!(resample(&x, 3, 3), x);
    assert!(resample(&x, 1, 0).is_empty());
    assert!(resample(&[], 2, 1).is_empty());
}

#[test]
fn resampling_discards_partial_output_on_cancellation() {
    let x = vec![0.25; 65536];
    // Stop on the second block of filter construction, output, or an equal-rate copy.
    for (up, down, stop_at) in [(16000, 44101, 2), (1, 2, 5), (1, 1, 2)] {
        let calls = std::cell::Cell::new(0);
        let cancel = || {
            calls.set(calls.get() + 1);
            calls.get() == stop_at
        };
        assert!(resample(&x, up, down, &cancel).is_none());
        assert_eq!(calls.get(), stop_at);
    }
}
