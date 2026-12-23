//! The cue list (hitsound domain Responsibility 23): what the audio engine plays for a difficulty,
//! built from its lanes, hits and moments with unsaved edits included, as loud as `client` plays them.

use crate::listen::CENTRE_X;
use crate::model::{Hitsounds, Place, with_sound};
use crate::rules::ClientRules;
use dawsu_foundation::{Cue, SampleIdentity, SliderSound, Sound};

/// The cues of `hitsounds`, in time order. Lanes in `muted` are left out, and while `soloed` is
/// not empty every lane not in it is left out too.
pub fn cue_list(hitsounds: &Hitsounds, client: ClientRules, muted: &[SampleIdentity], soloed: &[SampleIdentity]) -> Vec<Cue> {
    cue_list_filtered(hitsounds, client, muted, soloed, |_, _| false)
}

/// Like [`cue_list`], except per-hit `(moment_idx, lane)` pairs for which `is_hit_muted` returns
/// `true` are left out before lanes resolve to their played sample.
pub fn cue_list_filtered(
    hitsounds: &Hitsounds,
    client: ClientRules,
    muted: &[SampleIdentity],
    soloed: &[SampleIdentity],
    is_hit_muted: impl Fn(usize, &SampleIdentity) -> bool,
) -> Vec<Cue> {
    let audible = |lane: &SampleIdentity| !muted.contains(lane) && (soloed.is_empty() || soloed.contains(lane));
    let plays = |lane: &SampleIdentity| hitsounds.lane(lane).map_or_else(|| lane.clone(), |l| l.plays_as());
    let gain = |lane: &SampleIdentity, volume: i32| client.gain(lane, volume);

    let mut cues = Vec::new();
    for (moment_idx, m) in hitsounds.moments().iter().enumerate() {
        let sides = client.sides(place_x(hitsounds, m.place()));
        for lane in m.hits().filter(|l| audible(l) && !is_hit_muted(moment_idx, l)) {
            cues.push(Cue::new(m.time(), plays(lane), gain(lane, m.hit_volume(lane)), None).with_sides(sides));
        }
    }
    for b in hitsounds.bodies() {
        if audible(b.slide()) {
            let mut parts = vec![(b.start(), plays(b.slide()))];
            if client == ClientRules::Stable {
                // The slide goes on where the new number has no lane, or plays the same sample.
                for (at, lane) in b.slide_changes() {
                    if let Some(sample) = hitsounds.lane(&lane).map(|lane| lane.plays_as()).filter(|sample| *sample != parts[parts.len() - 1].1) {
                        parts.push((at, sample));
                    }
                }
            }
            let ends: Vec<_> = parts.iter().skip(1).map(|(at, _)| *at).chain([b.end()]).collect();
            for ((start, sample), end) in parts.into_iter().zip(ends) {
                cues.push(Cue::new(start, sample, gain(b.slide(), b.volume()), Some(end)));
            }
        }
        let whistle = b.whistle_lane();
        if b.whistle() && audible(&whistle) {
            cues.push(Cue::new(b.start(), plays(&whistle), gain(&whistle, b.volume()), Some(b.end())));
        }
        // osu!lazer plays every tick as at the start of the slider, whatever a line inside it says.
        let at_start = with_sound(b.slide(), Sound::Slider(SliderSound::Tick));
        let has_start = hitsounds.lane(&at_start).is_some();
        for (time, lane, volume) in b.tick_events() {
            let (lane, volume) = match client {
                ClientRules::Lazer => (if has_start { &at_start } else { lane }, b.volume()),
                ClientRules::Stable => (lane, volume),
            };
            if audible(lane) {
                cues.push(Cue::new(time, plays(lane), gain(lane, volume), None));
            }
        }
    }
    cues.sort_by(|a, b| a.time().ms().total_cmp(&b.time().ms()));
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
mod tests {
    use super::*;
    use crate::decompile::{Decompiled, decompile};
    use crate::model::MomentId;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_osu_format::OsuFile;

    const MINIMAL_MAP: &str = "\
osu file format v14

[General]
Mode: 0

[TimingPoints]
0,500,4,2,0,50,1,0

[HitObjects]
256,192,1000,1,0,0:0:0:0:
256,192,1500,1,0,0:0:0:0:
";

    fn sample_hitsounds(folder: &[String]) -> Hitsounds {
        let file = OsuFile::read(MINIMAL_MAP.as_bytes().to_vec()).file;
        match decompile(&file, folder, &|| false, &mut |_, _| {}) {
            Decompiled::Done(h) => h,
            other => panic!("expected hitsounds, got {other:?}"),
        }
    }

    #[test]
    fn cue_list_filtered_matches_removing_hits_and_preserves_shared_sample_lanes() {
        let folder = vec!["soft-hitclap.wav".to_owned()];
        let mut hits = sample_hitsounds(&folder);
        let clap1 = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
        let clap2 = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(2) };
        let clap3 = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(3) };
        // Both clap2 and clap3 have no numbered wav in the folder, so both resolve to the skin's
        // Soft Clap index 0. clap1 resolves to soft-hitclap.wav.
        hits.add_hit_with_volume(MomentId(0), clap2.clone(), 40);
        hits.add_hit_with_volume(MomentId(0), clap3.clone(), 80);
        hits.add_hit_with_volume(MomentId(1), clap1.clone(), 60);
        hits.add_hit_with_volume(MomentId(1), clap2.clone(), 30);

        assert_eq!(
            hits.lane(&clap2).unwrap().plays_as(),
            hits.lane(&clap3).unwrap().plays_as(),
            "test setup: both lanes must resolve to the same physical sample"
        );

        let listen_muted = [(0usize, clap2.clone()), (1usize, clap1.clone())];
        let mut cloned = hits.clone();
        for (m, lane) in &listen_muted {
            cloned.remove_hit(MomentId(*m), lane);
        }
        let expected = cue_list(&cloned, ClientRules::Lazer, &[], &[]);
        let actual = cue_list_filtered(&hits, ClientRules::Lazer, &[], &[], |m, lane| listen_muted.iter().any(|(mm, l)| *mm == m && l == lane));
        assert_eq!(actual, expected);

        // At moment 0 (1000 ms), clap2 (40%) was listen-muted, while clap3 (80%) — which resolves
        // to the exact same physical sample — must still play at 80%.
        let skin_clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
        let m0_claps: Vec<_> = actual.iter().filter(|c| c.time().ms() == 1000.0 && c.sample() == &skin_clap).collect();
        assert_eq!(m0_claps.len(), 1);
        assert_eq!(m0_claps[0].gain(), 0.8);

        // Lane mute/solo still applies alongside listen-mute.
        let normal = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) };
        let expected_muted = cue_list(&cloned, ClientRules::Lazer, std::slice::from_ref(&normal), &[]);
        let actual_muted = cue_list_filtered(&hits, ClientRules::Lazer, &[normal], &[], |m, lane| listen_muted.iter().any(|(mm, l)| *mm == m && l == lane));
        assert_eq!(actual_muted, expected_muted);
    }
}
