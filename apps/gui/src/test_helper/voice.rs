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
#[path = "../../../../tests/apps/gui/unit/test_helper/voice.rs"]
mod tests;
