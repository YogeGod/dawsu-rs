//! How loud, how long and from which side a sound plays: as osu!stable does it. The numbers are
//! measured, not copied: `tools/play-rules` holds the test map and the script, the FAQ the table.

use dawsu_foundation::{Hitsound, SampleIdentity, Sound};

/// The middle of the playfield, where a sound is as loud on both sides.
pub const CENTRE_X: f32 = 256.0;

/// How often one file rings at once. One more start stops the oldest.
pub const RINGS_AT_ONCE: usize = 8;

/// The gain of a sound of `lane` at `volume`. A volume under 8% counts as 8%, hitnormals, whistles
/// and claps are turned down, and the result is cut to a whole percent.
pub fn gain(lane: &SampleIdentity, volume: i32) -> f64 {
    f64::from(volume.clamp(8, 100) * loudness(lane) / 100) / 100.0
}

/// The gain of the left and the right side for an object at `x`: the far side goes down in a straight
/// line, to 0.6 at the edge.
pub fn sides(x: f32) -> [f32; 2] {
    let off = (x.clamp(0.0, 512.0) - CENTRE_X) / CENTRE_X * 0.4;
    [1.0 - off.max(0.0), 1.0 + off.min(0.0)]
}

/// In percent. A file named on a circle, finishes and the sounds of a slider play at full loudness.
fn loudness(lane: &SampleIdentity) -> i32 {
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
    fn sounds_are_as_loud_as_in_the_recordings() {
        let normal = [(100, 100.0), (90, 90.0), (70, 70.1), (50, 49.9), (30, 30.0), (10, 10.0), (8, 7.5), (6, 7.5), (5, 7.5), (1, 7.5)];
        let clap = [(100, 100.0), (90, 89.4), (80, 80.0), (70, 69.3), (50, 49.4), (30, 29.3), (10, 9.4), (8, 7.1), (1, 7.1)];
        for (sound, heard) in [(Hitsound::Normal, &normal[..]), (Hitsound::Clap, &clap[..])] {
            let lane = lane(Sound::Hit(sound));
            for &(volume, expected) in heard {
                let percent = gain(&lane, volume) / gain(&lane, 100) * 100.0;
                assert!((percent - expected).abs() < 0.25, "{sound:?} at {volume}%: {percent}, recorded {expected}");
            }
        }
        // The loudness of each sound over the hitnormal.
        let over_normal = |lane: &SampleIdentity| gain(lane, 100) / 0.8;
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
    fn the_far_side_is_turned_down() {
        for (x, expected) in [(0.0, [1.0, 0.6]), (128.0, [1.0, 0.8]), (256.0, [1.0, 1.0]), (384.0, [0.8, 1.0]), (512.0, [0.6, 1.0]), (900.0, [0.6, 1.0])] {
            let sides = super::sides(x);
            assert!((sides[0] - expected[0]).abs() < 1e-6 && (sides[1] - expected[1]).abs() < 1e-6, "{x}: {sides:?}");
        }
    }
}
