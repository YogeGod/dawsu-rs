//! Hits, volume points and read maps for the tests in `src/`.

use crate::volume_envelope::{CurveKind, VolumePoint};
use crate::{Decompiled, Hitsounds, decompile};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_osu_format::OsuFile;

/// One of osu!'s hitsounds under a custom index; 0 is the skin's.
pub(crate) fn std(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
}

/// One of the skin's hitsounds.
pub(crate) fn skin(set: SampleSet, sound: Hitsound) -> SampleIdentity {
    std(set, sound, 0)
}

/// One of the skin's hitsounds in the Normal set.
pub(crate) fn skin_normal(sound: Hitsound) -> SampleIdentity {
    skin(SampleSet::Normal, sound)
}

/// The hitsounds of a map whose folder holds no samples.
pub(crate) fn dec(file: &OsuFile) -> Hitsounds {
    match decompile(file, &[], &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => panic!("unexpected decompile outcome: {other:?}"),
    }
}

pub(crate) fn pt(time_ms: i64, volume: u32, curve: CurveKind) -> VolumePoint {
    VolumePoint { time_ms, volume, curve }
}
