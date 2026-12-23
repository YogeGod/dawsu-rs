//! Which sounds a difficulty's lanes play, and how far its hitsounds go.

use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_hitsounding::Hitsounds;
use dawsu_osu_format::OsuFile;
use std::collections::BTreeMap;

/// A difficulty's sounds. Empty for a difficulty whose hits cannot be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffSounds {
    /// The lanes' sounds in slot order: bit `n` of an `OverviewHit` is `lanes[n]`. Name one with
    /// `crate::lane_name`.
    pub lanes: Vec<SampleIdentity>,
    /// How many hitsounds the difficulty has (see `is_hitsound`): one for each moment that plays
    /// one, each slider whistle and each storyboard sample.
    pub hitsounds: usize,
    /// When the last of them sounds; a slider whistle sounds until its slider ends.
    pub last_hitsound_ms: Option<f64>,
}

/// A hit the mapper chose, not the plain hitnormal every object has: a whistle, finish or clap, a
/// hitnormal with a number of its own, or a sample file the object names itself. `usual` is the
/// number the difficulty's hitnormals mostly have: a timing line can give one to every object, so
/// it says nothing. Numbers 0 and 1 are osu!'s own hitnormal and never do.
fn is_hitsound(lane: &SampleIdentity, usual: u32) -> bool {
    match lane {
        SampleIdentity::File(_) => true,
        SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), index, .. } => index.get() > 1 && index.get() != usual,
        SampleIdentity::Standard { sound, .. } => matches!(sound, Sound::Hit(_)),
    }
}

/// The number most hitnormals of the difficulty have; the lowest one when several are as common.
fn usual_number(h: &Hitsounds) -> u32 {
    let mut counts = BTreeMap::<u32, usize>::new();
    for lane in h.moments().iter().flat_map(|m| m.hits()) {
        if let SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), index, .. } = lane {
            *counts.entry(index.get()).or_default() += 1;
        }
    }
    counts.into_iter().rev().max_by_key(|(_, count)| *count).map_or(1, |(number, _)| number)
}

impl DiffSounds {
    pub(super) fn of(h: &Hitsounds, file: &OsuFile, lanes: Vec<SampleIdentity>) -> Self {
        let usual = usual_number(h);
        let moments = h.moments().iter().filter(|m| m.hits().any(|lane| is_hitsound(lane, usual))).map(|m| m.time().ms());
        let whistles = h.bodies().iter().filter(|b| b.whistle()).map(|b| b.end().ms());
        let samples = file.storyboard_samples();
        let samples = samples.iter().map(|s| s.time);
        let (mut hitsounds, mut last_hitsound_ms) = (0, None::<f64>);
        for ms in moments.chain(whistles).chain(samples) {
            hitsounds += 1;
            last_hitsound_ms = Some(last_hitsound_ms.map_or(ms, |last| last.max(ms)));
        }
        Self { lanes, hitsounds, last_hitsound_ms }
    }
}

#[cfg(test)]
mod tests {
    use super::super::lanes::{MASK_LANES, hits_and_lanes_of};
    use super::*;
    use dawsu_hitsounding::{Decompiled, decompile};

    /// Red line at 0 with 500 ms beats; a slider of 100 px lasts 500 ms at 1.0x and SV 1.
    fn sounds(events: &str, objects: &str) -> DiffSounds {
        with_lines("0,500,4,1,0,100,1,0", events, objects)
    }

    fn with_lines(lines: &str, events: &str, objects: &str) -> DiffSounds {
        let text = format!(
            "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:Hard\n[Difficulty]\nSliderMultiplier:1\nSliderTickRate:1\n[Events]\n{events}\n[TimingPoints]\n{lines}\n[HitObjects]\n{objects}\n"
        );
        let file = OsuFile::read(text.into_bytes()).file;
        let Decompiled::Done(h) = decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!("osu!standard decompiles") };
        DiffSounds::of(&h, &file, hits_and_lanes_of(&h).1)
    }

    fn names(s: &DiffSounds) -> Vec<String> {
        s.lanes.iter().map(crate::lane_name).collect()
    }

    #[test]
    fn plain_hitnormals_are_no_hitsounds() {
        let s = sounds("", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,1,0:0:0:0:");
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (0, None));
        assert_eq!(names(&s), ["normal-hitnormal"]);
    }

    #[test]
    fn lanes_are_in_slot_order() {
        // The clap sounds first, so it is slot 0's neighbour; the drum whistle comes last.
        let s = sounds("", "256,192,1000,1,8,0:0:0:0:\n256,192,2000,1,0,2:0:0:0:\n256,192,3000,1,2,0:3:0:0:");
        assert_eq!(names(&s), ["normal-hitnormal", "normal-hitclap", "soft-hitnormal", "drum-hitwhistle"]);
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (2, Some(3000.0)));
    }

    #[test]
    fn a_hitnormal_with_a_number_of_its_own_is_a_hitsound() {
        // Number 1 is the map's default sample set; number 14 was picked for this hit.
        let s = sounds("", "256,192,1000,1,0,3:0:1:0:\n256,192,2000,1,0,3:0:14:0:\n256,192,3000,1,0,3:0:0:0:");
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(2000.0)));
        assert!(names(&s).contains(&"drum-hitnormal14".to_string()), "{:?}", s.lanes);
    }

    /// Review of PR 333: a map with only plain hits whose timing line has number 69 was "Done".
    #[test]
    fn the_number_of_the_timing_line_is_no_hitsound() {
        let plain = "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n256,192,3000,1,0,0:0:0:0:";
        for number in [2, 14, 69] {
            let s = with_lines(&format!("0,500,4,2,{number},100,1,0"), "", plain);
            assert_eq!((s.hitsounds, s.last_hitsound_ms), (0, None), "number {number}");
        }
        // A part with another number was chosen; so is one hit's own number, and a clap.
        let s = with_lines("0,500,4,2,2,100,1,0\n2900,-100,4,2,3,100,0,0", "", plain);
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(3000.0)));
        let s = with_lines("0,500,4,2,2,100,1,0", "", &format!("{plain}\n256,192,4000,1,8,0:0:0:0:\n256,192,5000,1,0,0:0:0:0:"));
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(4000.0)));
    }

    #[test]
    fn as_many_of_two_numbers_makes_the_lower_one_usual() {
        let s = with_lines("0,500,4,2,2,100,1,0\n1900,-100,4,2,5,100,0,0", "", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:");
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(2000.0)));
    }

    #[test]
    fn a_sample_file_on_an_object_is_a_hitsound() {
        let s = sounds("", "256,192,1000,1,0,0:0:0:70:kick.wav\n256,192,2000,1,0,0:0:0:0:");
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(1000.0)));
        assert!(names(&s).contains(&"kick.wav".to_string()), "{:?}", s.lanes);
    }

    #[test]
    fn slider_ends_and_repeats_count_on_their_own() {
        // Head plain, repeat with a clap (at 1500), tail plain (at 2000).
        let s = sounds("", "0,0,1000,2,0,L|100:0,2,100,0|8|0,0:0|0:0|0:0,0:0:0:0:");
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(1500.0)));
        // A finish on the tail.
        let s = sounds("", "0,0,1000,2,0,L|100:0,1,100,0|4,0:0|0:0,0:0:0:0:");
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(1500.0)));
    }

    #[test]
    fn a_slider_whistle_sounds_until_the_slider_ends() {
        // The object's own whistle with plain edges is the slide whistle only.
        let s = sounds("", "0,0,1000,2,2,L|100:0,1,100,0|0,0:0|0:0,0:0:0:0:");
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(1500.0)));
    }

    #[test]
    fn storyboard_samples_count() {
        let s = sounds("Sample,4000,0,\"crash.wav\",80", "256,192,1000,1,8,0:0:0:0:");
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (2, Some(4000.0)));
    }

    #[test]
    fn the_last_slot_names_its_first_lane() {
        let objects: Vec<String> = (0..70).map(|i| format!("256,192,{},1,0,0:0:0:70:s{i:02}.wav", 1000 + i * 100)).collect();
        let s = sounds("", &objects.join("\n"));
        assert_eq!(s.lanes.len(), MASK_LANES);
        assert_eq!(s.hitsounds, 70);
    }
}
