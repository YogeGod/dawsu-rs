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
#[path = "../../../tests/crates/dawsu-hitsounding/unit/listen.rs"]
mod tests;
