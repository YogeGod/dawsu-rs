//! Behavioral reference: Mapset Verifier 7a4c18d by Naxesss and Mapset Verifier contributors (GPL-3.0).
use super::SampleHealthIssue;
// MV pin 7a4c18d: AudioPeakAccumulator.cs:19-58, CheckHitSoundImbalance.cs:136-205,
// CheckHitSoundDelay.cs:138-184. Fractional frames belong to the next millisecond.
pub(super) fn measure(samples: &[f32], rate: u32, channels: usize) -> (Option<SampleHealthIssue>, Option<(usize, usize)>) {
    // Below 1 kHz whole milliseconds can contain no frames at all.
    if channels == 0 || rate < 1000 {
        return (None, None);
    }
    let mut sums = [0f64; 2];
    let frames = samples.len() / channels;
    let frames_per_ms = f64::from(rate) / 1000.;
    let complete_ms = (frames as f64 / frames_per_ms) as usize;
    let mut strengths = Vec::with_capacity(complete_ms);
    let mut start = 0;
    for ms in 1..=complete_ms {
        let end = ((ms as f64 * frames_per_ms) as usize).min(frames);
        let mut peak = [0f32; 2];
        for frame in samples[start * channels..end * channels].chunks_exact(channels) {
            for (p, s) in peak.iter_mut().zip(frame) {
                if s.is_finite() {
                    *p = p.max(s.abs())
                }
            }
        }
        for (sum, p) in sums.iter_mut().zip(peak) {
            *sum += f64::from(p)
        }
        strengths.push(peak[0] + peak[1]);
        start = end;
    }
    let max = strengths.iter().copied().fold(0., f32::max);
    if max == 0. {
        return (None, None);
    }
    // An attack can build over several milliseconds. Count silence only
    // after the contribution from earlier bins has faded away.
    let mut strength = 0.;
    let mut silent = 0;
    let mut delay = 0;
    for peak in strengths {
        strength += peak;
        if strength >= max * 0.5 {
            break;
        }
        strength *= 0.95;
        if strength < 0.001 {
            silent += 1;
            strength = 0.;
        }
        delay += 1;
    }
    let [l, r] = sums.map(|x| x as f32);
    let ratio = l.max(r) / l.min(r);
    let issue = if channels < 2 {
        None
    } else if l.min(r) == 0. {
        Some(SampleHealthIssue::SilentChannel { side: if l == 0. { "left" } else { "right" } })
    } else if ratio >= 2. {
        Some(SampleHealthIssue::StereoImbalance { ratio, louder: if l > r { "left" } else { "right" } })
    } else {
        None
    };
    (issue, Some((delay, silent)))
}
#[cfg(test)]
mod tests {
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
}
