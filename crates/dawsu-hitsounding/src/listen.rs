//! How loud and for how long each game plays a sound. The numbers are measured, not
//! copied: `tools/play-rules` holds the test map and the script, and the wiki the full table.

use crate::rules::{ClientRules, played_volume};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};

impl ClientRules {
    /// The gain of a sound of `lane` at `volume`. osu!stable plays nothing below 8%, turns hitnormals,
    /// whistles and claps down, and cuts the result to a whole percent.
    pub fn gain(self, lane: &SampleIdentity, volume: i32) -> f64 {
        let percent = match self {
            Self::Stable => volume.clamp(8, 100) * stable_loudness(lane) / 100,
            Self::Lazer => played_volume(volume),
        };
        f64::from(percent) / 100.0
    }

    /// How often one file rings at once. One more start stops the oldest.
    pub fn rings_at_once(self) -> usize {
        // osu!lazer's source says 6 (`SAMPLE_CONCURRENCY`), its recording with Auto 5. Its editor has no limit.
        if self == Self::Stable { 8 } else { 5 }
    }
}

/// In percent. A file named on a circle, finishes and the sounds of a slider play at full loudness.
fn stable_loudness(lane: &SampleIdentity) -> i32 {
    match lane {
        SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. } => 80,
        SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Whistle | Hitsound::Clap), .. } => 85,
        _ => 100,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::{CustomIndex, SampleSet, SliderSound};

    fn lane(sound: Sound) -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Soft, sound, index: CustomIndex::new(2) }
    }

    /// What the two osu!stable recordings of 23 December 2026 gave: set volume, heard volume in
    /// percent of the same sound at 100%.
    #[test]
    fn stable_is_as_loud_as_in_the_recordings() {
        let normal = [(100, 100.0), (90, 90.0), (70, 70.1), (50, 49.9), (30, 30.0), (10, 10.0), (8, 7.5), (6, 7.5), (5, 7.5), (1, 7.5)];
        let clap = [(100, 100.0), (90, 89.4), (80, 80.0), (70, 69.3), (50, 49.4), (30, 29.3), (10, 9.4), (8, 7.1), (1, 7.1)];
        for (sound, heard) in [(Hitsound::Normal, &normal[..]), (Hitsound::Clap, &clap[..])] {
            let lane = lane(Sound::Hit(sound));
            for &(volume, expected) in heard {
                let percent = ClientRules::Stable.gain(&lane, volume) / ClientRules::Stable.gain(&lane, 100) * 100.0;
                assert!((percent - expected).abs() < 0.25, "{sound:?} at {volume}%: {percent}, recorded {expected}");
            }
        }
        // The loudness of each sound over the hitnormal.
        let over_normal = |lane: &SampleIdentity| ClientRules::Stable.gain(lane, 100) / 0.8;
        for (sound, recorded) in [
            (Sound::Hit(Hitsound::Whistle), 1.062),
            (Sound::Hit(Hitsound::Clap), 1.057),
            (Sound::Hit(Hitsound::Finish), 1.247),
            (Sound::Slider(SliderSound::Tick), 1.237),
            (Sound::Slider(SliderSound::Slide), 1.251),
            (Sound::Slider(SliderSound::Whistle), 1.228),
        ] {
            // Higher tones read up to 2% low: osu! converts them from 44.1 to 48 kHz.
            assert!((over_normal(&lane(sound)) - recorded).abs() < 0.025, "{sound:?}");
        }
        assert!((over_normal(&SampleIdentity::File("named.wav".into())) - 1.249).abs() < 0.01);
    }

    #[test]
    fn lazer_plays_every_sound_as_set_down_to_five_percent() {
        for sound in [Sound::Hit(Hitsound::Normal), Sound::Hit(Hitsound::Clap), Sound::Slider(SliderSound::Slide)] {
            assert_eq!([100, 50, 5, 1].map(|volume| ClientRules::Lazer.gain(&lane(sound), volume)), [1.0, 0.5, 0.05, 0.05]);
        }
    }
}
