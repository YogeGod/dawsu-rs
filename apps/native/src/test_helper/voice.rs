//! Two short Japanese mascot lines, embedded as mono signed 16-bit little-endian PCM.
//! The app's audition output is transient and never enters a map, sample bank or export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Greeting,
    BugSaved,
}

impl Line {
    const RATE: u32 = 24_000;

    fn stereo(self) -> Vec<f32> {
        let bytes: &[u8] = match self {
            Self::Greeting => include_bytes!("../../assets/test_helper/greeting.pcm"),
            Self::BugSaved => include_bytes!("../../assets/test_helper/bug.pcm"),
        };
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&b| {
                let sample = f32::from(i16::from_le_bytes(b)) / 32768.;
                [sample, sample]
            })
            .collect()
    }

    pub(super) fn play(self, native: &crate::Native) {
        native.app.play_preview_clip(&self.stereo(), Self::RATE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clips_are_short_audible_and_have_headroom() {
        for (line, range) in [(Line::Greeting, 0.2..0.9), (Line::BugSaved, 1.5..4.0)] {
            let pcm = line.stereo();
            assert!(range.contains(&(pcm.len() as f32 / (2 * Line::RATE) as f32)));
            assert!(pcm.as_chunks::<2>().0.iter().all(|s| s[0] == s[1]));
            let peak = pcm.iter().map(|x| x.abs()).fold(0., f32::max);
            assert!((0.05..0.9).contains(&peak));
        }
    }
}
