use super::*;
#[test]
fn attack_builds_across_bins() {
    assert_eq!(measure(&[0.25, 0.25, 0.25, 0.25, 0.25, 1.], 1000, 1).1, Some((2, 0)));
}
#[test]
fn fading_signal_is_not_pure_silence() {
    assert_eq!(measure(&[0.01, 0., 0., 0., 0., 0., 1.], 1000, 1).1, Some((6, 0)));
}
#[test]
fn partial_bins_do_not_affect_delay_or_balance() {
    assert_eq!(measure(&[0.1, 0.1, 0., 0., 1., 0.], 2000, 2), (None, Some((0, 0))));
    let mut pcm = [0.; 45];
    pcm[44] = 1.;
    assert_eq!(measure(&pcm, 44100, 1), (None, None));
}
#[test]
fn sub_khz_audio_has_no_ms_measurement() {
    assert_eq!(measure(&[1.], 1, 1), (None, None));
}
#[test]
fn peaks_and_delays() {
    assert!(matches!(measure(&[1., 0.5, 0., 0.5], 2000, 2).0, Some(SampleHealthIssue::StereoImbalance { ratio: 2., .. })));
    assert!(matches!(measure(&[f32::NAN, 1.], 1000, 2).0, Some(SampleHealthIssue::SilentChannel { side: "left" })));
    assert!(measure(&[0., 0.], 1000, 2).0.is_none());
    assert_eq!(measure(&[0., 0., 0., 0., 0., 1.], 1000, 1), (None, Some((5, 5))));
    assert_eq!(measure(&[0.01, 0.01, 0.01, 0.01, 0.01, 1.], 1000, 1), (None, Some((5, 0))));
}
