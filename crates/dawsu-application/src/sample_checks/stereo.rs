//! Behavioral reference: Mapset Verifier 7a4c18d by Naxesss and Mapset Verifier contributors (GPL-3.0).
use super::SampleHealthIssue;
// MV pin 7a4c18d: AudioPeakAccumulator.cs:19-58, CheckHitSoundImbalance.cs:136-205,
// CheckHitSoundDelay.cs:138-184. Fractional frames belong to the next millisecond.
pub(super) fn measure(samples: &[f32], rate: u32, channels: usize) -> (Option<SampleHealthIssue>, Option<(usize, usize)>) {
    if channels == 0 || rate == 0 {
        return (None, None);
    }
    let mut sums = [0f64; 2];
    let mut strengths = Vec::new();
    let mut start = 0;
    let mut ms = 1;
    let frames = samples.len() / channels;
    while start < frames {
        let end = ((ms as f64 * (rate as f64 / 1000.)) as usize).min(frames);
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
        ms += 1;
    }
    let max = strengths.iter().copied().fold(0., f32::max);
    if max == 0. {
        return (None, None);
    }
    let delay = strengths.iter().take_while(|&&p| p < max * 0.5).count();
    let silent = strengths[..delay].iter().filter(|&&p| p < 0.001).count();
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
    fn peaks_and_delays() {
        assert!(matches!(measure(&[1., 0.5, 0., 0.5], 2000, 2).0, Some(SampleHealthIssue::StereoImbalance { ratio: 2., .. })));
        assert!(matches!(measure(&[f32::NAN, 1.], 1000, 2).0, Some(SampleHealthIssue::SilentChannel { side: "left" })));
        assert!(measure(&[0., 0.], 1000, 2).0.is_none());
        assert_eq!(measure(&[0., 0., 0., 0., 0., 1.], 1000, 1), (None, Some((5, 5))));
        assert_eq!(measure(&[0.01, 0.01, 0.01, 0.01, 0.01, 1.], 1000, 1), (None, Some((5, 0))));
    }
}
