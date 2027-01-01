use super::*;
#[test]
fn late_starts_and_uneven_channels_of_a_sample_are_measured() {
    assert!(matches!(measure(&[1., 0.5, 0., 0.5], 2000, 2).0, Some(SampleHealthIssue::StereoImbalance { ratio: 2., .. })));
    assert!(matches!(measure(&[f32::NAN, 1.], 1000, 2).0, Some(SampleHealthIssue::SilentChannel { side: "left" })));
    assert!(measure(&[0., 0.], 1000, 2).0.is_none());
    assert_eq!(measure(&[0., 0., 0., 0., 0., 1.], 1000, 1), (None, Some((5, 5))));
    assert_eq!(measure(&[0.01, 0.01, 0.01, 0.01, 0.01, 1.], 1000, 1), (None, Some((5, 0))));
    // An attack that builds up, and a sound before the silence.
    assert_eq!(measure(&[0.25, 0.25, 0.25, 0.25, 0.25, 1.], 1000, 1).1, Some((2, 0)));
    assert_eq!(measure(&[0.01, 0., 0., 0., 0., 0., 1.], 1000, 1).1, Some((6, 0)));
    // A last part shorter than a millisecond does not count.
    assert_eq!(measure(&[0.1, 0.1, 0., 0., 1., 0.], 2000, 2), (None, Some((0, 0))));
    let mut pcm = [0.; 45];
    pcm[44] = 1.;
    assert_eq!(measure(&pcm, 44100, 1), (None, None));
    // Below 1 kHz there is no millisecond to measure.
    assert_eq!(measure(&[1.], 1, 1), (None, None));
}
