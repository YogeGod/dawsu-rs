use super::*;

#[test]
fn copy_checks_cancellation_between_blocks() {
    let checks = std::cell::Cell::new(0);
    let cancel = || {
        checks.set(checks.get() + 1);
        checks.get() == 3
    };
    let samples = vec![0.25; 4 * 32768];
    assert_eq!(copy_pcm(&samples, 0, &cancel).unwrap_err(), CANCELLED);
}

#[test]
fn copy_pads_both_ends_and_refuses_impossible_sizes() {
    assert_eq!(copy_pcm(&[0.25, -0.5], 2, &|| false).unwrap(), [0., 0., 0.25, -0.5, 0., 0.]);
    for pad in [usize::MAX, usize::MAX / 2, usize::MAX / 4] {
        assert!(copy_pcm(&[1., 1.], pad, &|| false).is_err());
    }
}

#[test]
fn quiet_opposite_stereo_between_loud_passages() {
    let rate = 44100;
    let mut pcm = vec![0.; rate * 2 * 6];
    for ms in (0..6000).step_by(50) {
        let i = ms * rate / 1000 * 2;
        if !(2000..4000).contains(&ms) {
            pcm[i..i + 500].fill(0.9);
        } else if ms % 250 == 0 {
            pcm[i..i + 2].copy_from_slice(&[0.000002, -0.000002]);
        }
    }
    let original = crate::analyze(&pcm, 2, rate as u32, &|| false, &|_| {}).unwrap();
    assert!(original.attacks.iter().filter(|h| (2087.31..=3901.2).contains(&h.time_ms)).count() < 7);
    pcm[0] = f32::NAN; // outside even the padding
    let (_, hits) = scan(&pcm, 2, rate as u32, Some((2087.31, 3901.2)), Focus::All, &|| false, &|_| {}).unwrap();
    assert_eq!(hits.len(), 7, "{hits:?}");
    for (i, h) in hits.iter().enumerate() {
        assert!((h.time_ms - (2250 + i * 250) as f64).abs() < 2. && (0.5..=1.25).contains(&h.strength), "{h:?}");
    }
}

#[test]
fn short_bursts_follow_the_selected_band() {
    let mut pcm = vec![0.; 16000];
    for (start, hz) in [(4000, 80.), (12000, 3600.)] {
        for (i, v) in pcm[start..start + 1200].iter_mut().enumerate() {
            *v = (std::f32::consts::TAU * hz * i as f32 / 16000.).sin() * (1. - i as f32 / 1200.);
        }
    }
    for (focus, wanted, other) in [(Focus::Bass, 250., 750.), (Focus::High, 750., 250.)] {
        let (lines, hits) = scan(&pcm, 1, 16000, None, focus, &|| false, &|_| {}).unwrap();
        assert!(lines.is_empty());
        assert!(hits.iter().any(|h| (h.time_ms - wanted).abs() < 5. && h.strength > 0.5), "{hits:?}");
        assert!(!hits.iter().any(|h| (h.time_ms - other).abs() < 10. && h.strength > 0.2), "{hits:?}");
    }
}

#[test]
fn tiny_clip_silence_and_cancel() {
    let mut pcm = vec![0.; 800];
    assert!(scan(&pcm, 1, 8000, None, Focus::All, &|| false, &|_| {}).unwrap().1.is_empty());
    pcm[400] = 1.;
    let (_, hits) = scan(&pcm, 1, 8000, None, Focus::All, &|| false, &|_| {}).unwrap();
    assert!(hits.iter().any(|h| (h.time_ms - 50.).abs() < 2.));
    assert_eq!(scan(&pcm, 1, 8000, None, Focus::Bass, &|| true, &|_| {}).unwrap_err(), crate::CANCELLED);
}

#[test]
fn lines_and_hits_share_the_exact_crop_origin() {
    let rate = 11025;
    let mut pcm = vec![0.; rate * 16];
    for i in 0..24 {
        pcm[2 * rate + i * rate / 2] = 0.75;
    }
    let (lines, hits) = scan(&pcm, 1, rate as u32, Some((3013.25, 13015.75)), Focus::All, &|| false, &|_| {}).unwrap();
    let origin = (3013.25_f64 * 11.025).floor() / 11.025 - 1000.;
    assert!(!lines.is_empty());
    assert!(lines.iter().all(|l| (l.time_ms - origin - (l.time_ms - origin).round()).abs() < 1e-8));
    assert!((hits[0].time_ms - 3500.).abs() < 2.);
    assert!((hits.last().unwrap().time_ms - 13000.).abs() < 2.);
}
