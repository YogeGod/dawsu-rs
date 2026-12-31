//! The cue list (hitsound domain Responsibility 23): what the audio engine plays for a difficulty,
//! built from its lanes, hits and moments with unsaved edits included, as loud as osu!stable plays them.

use crate::listen::{CENTRE_X, gain, sides};
use crate::model::{Hitsounds, Place};
use dawsu_foundation::{Cue, SampleIdentity};

/// The cues of `hitsounds`, in time order. Lanes in `muted` are left out, and while `soloed` is
/// not empty every lane not in it is left out too.
pub fn cue_list(hitsounds: &Hitsounds, muted: &[SampleIdentity], soloed: &[SampleIdentity]) -> Vec<Cue> {
    cue_list_filtered(hitsounds, muted, soloed, |_, _| false)
}

/// Like [`cue_list`], except per-hit `(moment_idx, lane)` pairs for which `is_hit_muted` returns
/// `true` are left out before lanes resolve to their played sample.
pub fn cue_list_filtered(
    hitsounds: &Hitsounds,
    muted: &[SampleIdentity],
    soloed: &[SampleIdentity],
    is_hit_muted: impl Fn(usize, &SampleIdentity) -> bool,
) -> Vec<Cue> {
    tagged_cues(hitsounds, muted, soloed, is_hit_muted, |_, _| ()).into_iter().map(|(cue, ())| cue).collect()
}

/// Preserve per-hit identity across plays_as resolution and the stable time sort.
/// Slider bodies and ticks have no independent moment key.
pub fn tagged_cues<T: Default>(
    hitsounds: &Hitsounds,
    muted: &[SampleIdentity],
    soloed: &[SampleIdentity],
    is_hit_muted: impl Fn(usize, &SampleIdentity) -> bool,
    tag: impl Fn(usize, &SampleIdentity) -> T,
) -> Vec<(Cue, T)> {
    let audible = |lane: &SampleIdentity| !muted.contains(lane) && (soloed.is_empty() || soloed.contains(lane));
    let plays = |lane: &SampleIdentity| hitsounds.lane(lane).map_or_else(|| lane.clone(), |l| l.plays_as());

    let mut cues = Vec::new();
    for (moment_idx, m) in hitsounds.moments().iter().enumerate() {
        let sides = sides(place_x(hitsounds, m.place()));
        for lane in m.hits().filter(|l| audible(l) && !is_hit_muted(moment_idx, l)) {
            let key = tag(moment_idx, lane);
            cues.push((Cue::new(m.time(), plays(lane), gain(lane, m.hit_volume(lane)), None).with_sides(sides), key));
        }
    }
    for b in hitsounds.bodies() {
        if audible(b.slide()) {
            let mut parts = vec![(b.start(), plays(b.slide()))];
            // The slide goes on where the new number has no lane, or plays the same sample.
            for (at, lane) in b.slide_changes() {
                if let Some(sample) = hitsounds.lane(&lane).map(|lane| lane.plays_as()).filter(|sample| *sample != parts[parts.len() - 1].1) {
                    parts.push((at, sample));
                }
            }
            let ends: Vec<_> = parts.iter().skip(1).map(|(at, _)| *at).chain([b.end()]).collect();
            for ((start, sample), end) in parts.into_iter().zip(ends) {
                cues.push((Cue::new(start, sample, gain(b.slide(), b.volume()), Some(end)), T::default()));
            }
        }
        let whistle = b.whistle_lane();
        if b.whistle() && audible(&whistle) {
            cues.push((Cue::new(b.start(), plays(&whistle), gain(&whistle, b.volume()), Some(b.end())), T::default()));
        }
        for (time, lane, volume) in b.tick_events() {
            if audible(lane) {
                cues.push((Cue::new(time, plays(lane), gain(lane, volume), None), T::default()));
            }
        }
    }
    cues.sort_by(|a, b| a.0.time().ms().total_cmp(&b.0.time().ms()));
    cues
}

/// Recorded for circles. A slider's start, reverses and end are taken to do the same; its slide and
/// ticks stay in the middle.
fn place_x(hitsounds: &Hitsounds, place: Place) -> f32 {
    let (object, end) = match place {
        Place::Circle(object) | Place::SpinnerEnd(object) => (object, 0),
        Place::SliderNode { object, node } => (object, node % 2),
        Place::NoObject => return CENTRE_X,
    };
    hitsounds.object_xs.get(&object).map_or(CENTRE_X, |xs| xs[end])
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/cues.rs"]
mod tests;
