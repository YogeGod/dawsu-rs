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
#[path = "../../../../tests/crates/dawsu-hitsounding/unit/copy/silence.rs"]
mod tests;
