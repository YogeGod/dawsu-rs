//! What plays under a copied hit that is drawn without a hitnormal: a silent one, or the one that
//! `CopyOptions::addition_only_normal` names. The sounds chosen to play alone are looked up as the
//! open difficulty has them: under the target's sample sets two different sounds can become one.

use super::{CopyOptions, hitnormal, retarget};
use crate::index_packing::{AdditionOnlyNormal, only_additions};
use crate::model::{Moment, Place, legacy_sample};
use crate::rules::{self, Plays};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_osu_format::FolderIndex;
use std::collections::HashSet;

pub(super) struct Under<'a> {
    options: &'a CopyOptions,
    /// The hits of the open difficulty, as the numbers in `sources` count them.
    from: &'a [&'a Moment],
    folder_files: &'a [String],
    folder: FolderIndex<'a>,
    is_silent: &'a mut dyn FnMut(&str) -> bool,
    /// The hits of the target that play without a hitnormal because of a chosen sound.
    pub(super) silent: HashSet<Place>,
}

impl<'a> Under<'a> {
    pub(super) fn new(options: &'a CopyOptions, from: &'a [&'a Moment], folder_files: &'a [String], is_silent: &'a mut dyn FnMut(&str) -> bool) -> Self {
        Self { options, from, folder_files, folder: FolderIndex::new(folder_files), is_silent, silent: HashSet::new() }
    }

    /// Whether `lane` is a silent hitnormal that the mapper wants no target to get.
    pub(super) fn is_unwanted(&mut self, lane: &SampleIdentity) -> bool {
        self.options.never_silent_hitnormals
            && !matches!(lane, SampleIdentity::Standard { sound, .. } if *sound != Sound::Hit(Hitsound::Normal))
            && self.plays_silence(lane)
    }

    fn plays_silence(&mut self, lane: &SampleIdentity) -> bool {
        match rules::resolve_one(&legacy_sample(lane), self.folder_files).plays {
            Plays::BeatmapFile(file) => (self.is_silent)(&file),
            _ => false,
        }
    }

    /// Notes whether the hit at `place` plays alone. `sources` land on it, `lanes` are all it plays,
    /// and `state` is the set and number of its timing line.
    pub(super) fn note<'l>(&mut self, place: Place, sources: &[usize], state: (SampleSet, u32), lanes: impl Iterator<Item = &'l SampleIdentity>) -> bool {
        let Some(chosen) = self.options.silent_lanes.as_ref().filter(|chosen| !chosen.is_empty() && !self.options.never_silent_hitnormals) else {
            return false;
        };
        let lanes: Vec<&SampleIdentity> = lanes.collect();
        if !only_additions(lanes.iter().copied()) {
            return false;
        }
        let silent = sources.iter().any(|&source| {
            let own: Vec<SampleIdentity> = self.from[source].hits().cloned().collect();
            let mapped = if self.options.copy_sample_sets { own.clone() } else { retarget(&own, state.0, state.1) };
            own.iter().zip(&mapped).any(|(own, mapped)| chosen.contains(own) && lanes.contains(&mapped))
        });
        if silent {
            self.silent.insert(place);
        }
        silent
    }

    /// Gives a hit with only additions the hitnormal it needs in `lanes`. One that plays alone gets
    /// none: its blank file is chosen with the whole mapset available.
    pub(super) fn complete(&mut self, place: Place, sources: &[usize], state: (SampleSet, u32), lanes: &mut Vec<SampleIdentity>) {
        if self.note(place, sources, state, lanes.iter()) {
            return;
        }
        let before = lanes.len();
        apply_addition_only_normal(lanes, state.0, self.options.addition_only_normal, &self.folder);
        // A chosen sound can have a blank at that number. The skin's own hitnormal is never blank.
        if self.options.silent_lanes.is_some()
            && lanes.len() > before
            && let Some(SampleIdentity::Standard { set, .. }) = lanes.first().cloned()
            && self.plays_silence(&lanes[0])
        {
            lanes[0] = hitnormal(set, 0);
        }
    }
}

/// Applies `AdditionOnlyNormal` when a matched moment carries only additions (whistle/finish/clap)
/// and no hitnormal or custom sample file.
fn apply_addition_only_normal(lanes: &mut Vec<SampleIdentity>, target_set: SampleSet, policy: AdditionOnlyNormal, folder: &FolderIndex) {
    if policy == AdditionOnlyNormal::Difficulty || lanes.is_empty() {
        return;
    }
    let has_normal_or_file = lanes.iter().any(|l| matches!(l, SampleIdentity::File(_) | SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }));
    if has_normal_or_file {
        return;
    }
    let first_addition = lanes.iter().find_map(|l| match l {
        SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap), index } => Some((*set, index.get())),
        _ => None,
    });
    let Some((addition_set, add_index)) = first_addition else {
        return;
    };
    match policy.resolve_normal_set(target_set, addition_set) {
        Some(resolved_set) => {
            lanes.insert(0, hitnormal(resolved_set, add_index));
        }
        None => {
            let number = |lane: &SampleIdentity| if let SampleIdentity::Standard { index, .. } = lane { index.get() } else { 0 };
            let from_skin = |lane: &SampleIdentity| match lane {
                SampleIdentity::Standard { set, sound: Sound::Hit(role), index } => rules::standard_plays_skin(folder, *set, *role, index.get() as i32),
                _ => false,
            };
            // Additions of the player's skin, also at a number without a file, play with its
            // hitnormal. Custom ones are resolved during staging, with the whole mapset available.
            if lanes.iter().all(from_skin) {
                // They keep a number that the hitnormal can share, so the hit needs no green line of
                // its own. For 0 and 1 that is up to the timing line it gets (`native_skin_fallback`).
                let normal = hitnormal(target_set, add_index);
                let shared = add_index > 1 && lanes.iter().all(|lane| number(lane) == add_index) && from_skin(&normal);
                for lane in lanes.iter_mut().filter(|lane| !shared && number(lane) > 1) {
                    let SampleIdentity::Standard { index, .. } = lane else { continue };
                    *index = CustomIndex::new(0);
                }
                lanes.insert(0, if shared { normal } else { hitnormal(target_set, 0) });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::own_changes::{OwnChanges, Parts};
    use super::super::{CopyCollisionPolicy, CopyOutcome, TargetOutcome, TargetPlan, copy_hitsounds_with_silence};
    use super::*;
    use crate::model::MomentId;
    use crate::test_hits::{skin, std};
    use crate::{Decompiled, Hitsounds, ProblemKind, decompile};
    use dawsu_osu_format::OsuFile;

    type Drawn<'a> = &'a [(f64, &'a [(SampleIdentity, i32)])];

    fn map(times: impl Iterator<Item = f64>) -> OsuFile {
        let objects: String = times.map(|ms| format!("256,192,{ms},1,0,0:0:0:0:\n")).collect();
        let text = format!("osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,2,0,80,1,0\n[HitObjects]\n{objects}");
        OsuFile::read(text.into_bytes()).file
    }

    fn read(file: &OsuFile, folder: &[String]) -> Hitsounds {
        let Decompiled::Done(hits) = decompile(file, folder, &|| false, &mut |_, _| {}) else { panic!("decompile") };
        hits
    }

    fn snare() -> SampleIdentity {
        std(SampleSet::Drum, Hitsound::Clap, 5)
    }

    fn ghost() -> SampleIdentity {
        std(SampleSet::Drum, Hitsound::Clap, 6)
    }

    fn hat() -> SampleIdentity {
        std(SampleSet::Drum, Hitsound::Whistle, 5)
    }

    fn only(lanes: &[SampleIdentity]) -> CopyOptions {
        CopyOptions { addition_only_normal: AdditionOnlyNormal::Difficulty, silent_lanes: Some(lanes.iter().cloned().collect()), ..CopyOptions::default() }
    }

    /// Copies `drawn` onto plain circles at `targets`. `blanks` are silent files of the mapset.
    fn copy(drawn: Drawn<'_>, targets: &[f64], blanks: &[&str], options: &CopyOptions) -> TargetPlan {
        let mut folder: Vec<String> = ["drum-hitclap5.wav", "drum-hitclap6.wav", "drum-hitwhistle5.wav"].map(String::from).to_vec();
        folder.extend(blanks.iter().map(|name| name.to_string()));
        let source = map(drawn.iter().map(|(ms, _)| *ms));
        let mut hits = read(&source, &folder);
        for (at, (_, layers)) in drawn.iter().enumerate() {
            hits.set_moment_state(MomentId(at), layers[0].1, layers.to_vec());
        }
        let target = [map(targets.iter().copied())];
        let mut silent = |name: &str| blanks.contains(&name);
        let CopyOutcome::Targets(mut plans) = copy_hitsounds_with_silence(&hits, &source, &target, &folder, options, &mut silent, &|| false, &mut |_, _| {})
        else {
            panic!("copy")
        };
        let TargetOutcome::Planned(plan) = plans.remove(0) else { panic!("not planned") };
        *plan
    }

    fn silent(plan: &TargetPlan) -> Vec<f64> {
        plan.expected_hitsounds.moments().iter().filter(|moment| plan.silent.contains(&moment.place())).map(|moment| moment.time().ms()).collect()
    }

    fn planned(plan: &TargetPlan, moment: usize) -> Vec<SampleIdentity> {
        plan.expected_hitsounds.moments()[moment].hits().cloned().collect()
    }

    #[test]
    fn only_hits_with_a_chosen_sound_and_no_hitnormal_are_silent() {
        let skin_snare = skin(SampleSet::Drum, Hitsound::Clap);
        let drawn: Drawn = &[
            (1000.0, &[(snare(), 80)]),
            (2000.0, &[(hat(), 80)]),
            (3000.0, &[(snare(), 80), (hat(), 80)]),
            (4000.0, &[(snare(), 80), (skin(SampleSet::Soft, Hitsound::Normal), 80)]),
            (5000.0, &[(ghost(), 80)]),
            (6000.0, &[(skin_snare.clone(), 80)]),
            (7000.0, &[(snare(), 80), (hat(), 30)]),
            (8000.0, &[(snare(), 80), (SampleIdentity::File("kick.wav".into()), 80)]),
        ];
        let times = [1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0];
        let plan = copy(drawn, &times, &[], &only(&[snare(), skin_snare.clone()]));
        assert_eq!(silent(&plan), [1000.0, 3000.0, 6000.0, 7000.0]);
        assert_eq!(planned(&plan, 5), [skin_snare], "no hitnormal of the skin comes along");
        assert_eq!(silent(&copy(drawn, &times, &[], &only(&[]))), [0.0; 0]);
        assert_eq!(silent(&copy(drawn, &times, &[], &CopyOptions::default())), [0.0; 0], "without a choice the policy decides alone");
        let never = CopyOptions { never_silent_hitnormals: true, ..only(&[snare()]) };
        assert_eq!(silent(&copy(drawn, &times, &[], &never)), [0.0; 0]);
    }

    /// Hits that land on one object: together they play alone, and one that gives way has no say.
    #[test]
    fn hits_that_share_an_object_are_decided_by_the_ones_that_stay() {
        let near: Drawn = &[(1000.0, &[(snare(), 80)]), (1003.0, &[(hat(), 40)])];
        let merged = copy(near, &[1000.0], &[], &only(&[snare()]));
        assert!(matches!(merged.problems.as_slice(), [problem] if matches!(problem.kind, ProblemKind::NeedsSampleMix(_))), "two volumes need a mix");
        assert_eq!(silent(&merged), [1000.0]);
        let later = CopyOptions { collision_policy: CopyCollisionPolicy::LaterWins, ..only(&[snare()]) };
        assert_eq!(silent(&copy(near, &[1000.0], &[], &later)), [0.0; 0], "only the hat is left");
        let normal: Drawn = &[(1000.0, &[(snare(), 80)]), (1000.0, &[(skin(SampleSet::Soft, Hitsound::Normal), 40)])];
        assert_eq!(silent(&copy(normal, &[1000.0], &[], &only(&[snare()]))), [0.0; 0]);
    }

    /// With the target's own sets and numbers the snare and its ghost note are one sound.
    #[test]
    fn two_sounds_that_become_one_in_the_target_are_told_apart() {
        let options = CopyOptions { copy_sample_sets: false, ..only(&[snare()]) };
        let plan = copy(&[(1000.0, &[(snare(), 80)]), (2000.0, &[(ghost(), 80)])], &[1000.0, 2000.0], &[], &options);
        assert_eq!(planned(&plan, 0), planned(&plan, 1));
        assert_eq!(silent(&plan), [1000.0]);
    }

    /// The mapper took the snare out of this target, so only the hat lands there.
    #[test]
    fn a_chosen_sound_that_a_change_of_the_mapper_keeps_out_silences_nothing() {
        let drawn: Drawn = &[(1000.0, &[(snare(), 80), (hat(), 80)])];
        for (chosen, expected) in [(snare(), vec![]), (hat(), vec![1000.0])] {
            let own_changes = vec![OwnChanges::from_entries([((0, 0), Parts::CLAP)])];
            let plan = copy(drawn, &[1000.0], &[], &CopyOptions { own_changes, ..only(&[chosen]) });
            assert_eq!((planned(&plan, 0), silent(&plan)), (vec![hat()], expected));
        }
    }

    /// The others get what the map asks for, and never the blank file of a chosen sound.
    #[test]
    fn the_other_hits_play_over_the_hitnormal_the_map_asks_for() {
        let drawn: Drawn = &[(1000.0, &[(snare(), 80)]), (2000.0, &[(hat(), 80)])];
        let options = CopyOptions { addition_only_normal: AdditionOnlyNormal::SkinDrum, ..only(&[snare()]) };
        for (blanks, number) in [(vec![], 5), (vec!["drum-hitnormal5.wav"], 0)] {
            let plan = copy(drawn, &[1000.0, 2000.0], &blanks, &options);
            let mut expected = vec![std(SampleSet::Drum, Hitsound::Normal, number), hat()];
            expected.sort();
            let mut hits = planned(&plan, 1);
            hits.sort();
            assert_eq!((planned(&plan, 0), hits), (vec![snare()], expected));
            assert_eq!(silent(&plan), [1000.0]);
        }
    }
}
