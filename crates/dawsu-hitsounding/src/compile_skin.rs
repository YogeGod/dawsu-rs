//! Skin-equivalence fallback during compilation: `SampleIdentity::Standard` lanes at index 0
//! and index 1 both play from the player's default skin whenever `LaneSource::Skin` holds and no
//! beatmap sample file shadows that slot at index 1. Treating them as one native skin hit avoids
//! false `IndexesDiffer` sample mixes when a beatmap's timing points use `sampleIndex = 1`.

use crate::compile::{Native, Slot};
use crate::model::{Hitsounds, LaneSource, Moment, SliderBody, legacy_sample};
use crate::rules::{self, saved_volume};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_osu_format::FolderIndex;

const WHISTLE: i32 = 2;
const FINISH: i32 = 4;
const CLAP: i32 = 8;

/// Falls back to native osu! encoding when `native(m)` rejected a moment solely because its
/// pure-skin standard hits split between index 0 and index 1. Returns `Err(original_reason)`
/// whenever any non-skin source, custom index `>= 2`, mismatched volume, multiple addition sets,
/// or missing hitnormal makes the moment non-native.
pub(crate) fn resolve_native(
    hitsounds: &Hitsounds,
    folder: &FolderIndex,
    point_index: i32,
    m: &Moment,
    native_res: Result<Native, crate::compile::ProblemKind>,
) -> Result<Native, crate::compile::ProblemKind> {
    if native_res.is_ok() {
        return native_res;
    }
    match native_skin_fallback(hitsounds, folder, point_index, m) {
        Some(resolved) => Ok(resolved),
        None => native_res,
    }
}

pub(crate) fn native_skin_fallback(hitsounds: &Hitsounds, folder: &FolderIndex, point_index: i32, m: &Moment) -> Option<Native> {
    let volume = m.hits().next().map_or_else(|| saved_volume(m.volume()), |lane| saved_volume(m.hit_volume(lane)));
    let mut slot: Option<SampleSet> = None;
    let mut addition: Option<SampleSet> = None;
    let mut additions = 0i32;
    let mut used = Vec::new();

    for h in m.hits() {
        if saved_volume(m.hit_volume(h)) != volume {
            return None;
        }
        let SampleIdentity::Standard { set, sound: Sound::Hit(role), index } = h else {
            return None;
        };
        if index.get() > 1 || !hitsounds.lane(h).is_some_and(|l| matches!(l.source, LaneSource::Skin)) {
            return None;
        }
        used.push((*set, *role));
        match role {
            Hitsound::Normal => {
                if slot.is_some() {
                    return None;
                }
                slot = Some(*set);
            }
            Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap => {
                if addition.is_some_and(|a| a != *set) {
                    return None;
                }
                addition = Some(*set);
                additions |= match role {
                    Hitsound::Whistle => WHISTLE,
                    Hitsound::Finish => FINISH,
                    Hitsound::Clap => CLAP,
                    Hitsound::Normal => 0,
                };
            }
        }
    }

    let slot_set = slot?;
    let can_use_point_1 = point_index == 1 && used.iter().all(|&(set, role)| rules::standard_plays_skin(folder, set, role, 1));
    let target_index = if can_use_point_1 { 1 } else { 0 };
    Some(Native { slot: Slot::Normal(slot_set), additions, addition_set: addition, index: Some(target_index), volume })
}

/// Whether a slider body plays the same sounds with its timing line at custom index `from` and at
/// `to`: its slide, its ticks when it has any, and its whistle when it is on. All three read the
/// index at the body's lookup (`rules::slider_answer`), so the green line a head shares with its
/// body may take the head's index only when this holds (owner, 2026-12-11).
pub(crate) fn body_plays_same(folder_files: &[String], body: &SliderBody, from: i32, to: i32) -> bool {
    let plays = |lane: &SampleIdentity, index: i32| match lane {
        SampleIdentity::Standard { set, sound, .. } => {
            let at = SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(index.max(0) as u32) };
            Some(rules::resolve_one(&legacy_sample(&at), folder_files).plays)
        }
        SampleIdentity::File(_) => None,
    };
    let mut lanes = vec![body.slide().clone()];
    if !body.ticks().is_empty() {
        lanes.push(body.tick().clone());
    }
    if body.whistle() {
        lanes.push(body.whistle_lane());
    }
    lanes.iter().all(|lane| plays(lane, from).is_some_and(|a| Some(a) == plays(lane, to)))
}

#[cfg(test)]
mod tests {
    use crate::compile::{Compiled, Placement, compile};
    use crate::decompile::{Decompiled, decompile};
    use crate::model::MomentId;
    use crate::verify::verify_compiled_osu;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
    use dawsu_osu_format::OsuFile;

    fn std(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
    }

    #[test]
    fn skin_index_0_and_index_1_compile_natively_with_zero_mixes() {
        let raw = concat!(
            "osu file format v14\r\n",
            "[General]\r\nMode:0\r\n",
            "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
            "[TimingPoints]\r\n0,500,4,1,1,60,1,0\r\n",
            "[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n",
        );
        let file = OsuFile::read(raw.as_bytes().to_vec()).file;
        let Decompiled::Done(mut hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else {
            panic!("decompile");
        };
        hits.add_hit(MomentId(0), std(SampleSet::Soft, Hitsound::Clap, 0));
        let Compiled::Done { file: out, problems } = compile(&file, &hits, Placement::GreenLines, &|| false, &mut |_, _| {}) else {
            panic!("compile");
        };
        assert!(problems.is_empty(), "expected native skin encoding with 0 mixes: {problems:?}");
        assert_eq!(out.timing_points().len(), 1, "must not add unnecessary green lines when point index=1 plays skin");
        verify_compiled_osu(&out.to_bytes(), &hits, &[]).unwrap();
    }

    #[test]
    fn skin_fallback_uses_index_0_when_folder_shadows_index_1() {
        let raw = concat!(
            "osu file format v14\r\n",
            "[General]\r\nMode:0\r\n",
            "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
            "[TimingPoints]\r\n0,500,4,1,1,60,1,0\r\n",
            "[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n",
        );
        let folder = vec!["soft-hitclap.wav".to_string()];
        let file = OsuFile::read(raw.as_bytes().to_vec()).file;
        let Decompiled::Done(mut hits) = decompile(&file, &folder, &|| false, &mut |_, _| {}) else {
            panic!("decompile");
        };
        // Normal comes from Skin at index 1 (no normal-hitnormal.wav), clap added from Skin index 0.
        hits.add_hit(MomentId(0), std(SampleSet::Soft, Hitsound::Clap, 0));
        let Compiled::Done { file: out, problems } = compile(&file, &hits, Placement::GreenLines, &|| false, &mut |_, _| {}) else {
            panic!("compile");
        };
        assert!(problems.is_empty(), "expected green-line index 0 fallback without mix: {problems:?}");
        verify_compiled_osu(&out.to_bytes(), &hits, &folder).unwrap();
    }
}
