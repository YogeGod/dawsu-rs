//! Owner Q11 (2026-12-10, extended to Copy, Export and Generate on 2026-12-11): a write re-makes
//! only the mixes that changed. A hit whose earlier (pre-mastering) files are still on disk where
//! the map refers to them keeps them, their name, index and volume, so mastering never rewrites a
//! mapset's existing sounds on its own. The same goes for files 2.4.0 mastered with 0.5 ms of silence
//! before the hit.

use super::{Assets, IndexedMixes, StagedMix};
use dawsu_audio::{AudioClip, ScheduledSound};
use dawsu_export::MixFormat;
use dawsu_export::mixdown::{
    MIX_CHANNELS, MIX_SAMPLE_RATE, RenderedMix, RenderedRoleWaves, RoleCues, RoleOutput, encode_format, mix_layers_unmastered, mix_roles_unmastered,
    render_layers, render_plain, render_role_merge, render_role_merge_unmastered, render_roles,
};
use dawsu_export::rc_master::{self, MixNotes};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::{Hitsounds, Lane, compile::RoleMerge};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

/// Seeds `mixes` with standard role files already staged by earlier target difficulties. Not with a
/// blank hitnormal beside the mapper's own sound: more files at that index would change other hits.
pub(super) fn seed_staged_roles(mixes: &mut IndexedMixes, already_staged: &[StagedMix]) {
    for index in already_staged.iter().filter(|mix| mix.is_blank_hitnormal()).filter_map(|mix| mix.index) {
        mixes.silence_index(index);
    }
    let made: BTreeSet<u32> = already_staged.iter().filter(|mix| !mix.is_blank_hitnormal()).filter_map(|mix| mix.index).collect();
    let seeded: Vec<_> = already_staged
        .iter()
        .filter_map(|mix| {
            let index = mix.index.filter(|i| *i > 1 && made.contains(i))?;
            let name = mix.path.file_name()?.to_str()?;
            let ext = mix.path.extension()?.to_str()?.to_ascii_lowercase();
            match dawsu_hitsounding::rules::read_sample_file_name(name)? {
                SampleIdentity::Standard { set, sound: Sound::Hit(role), .. } => Some((index, set, role, ext, mix.wav.clone())),
                _ => None,
            }
        })
        .collect();
    if !seeded.is_empty() {
        mixes.seed_planned_roles(&seeded);
    }
}

/// The keep rule itself: the mastered render, unless it is not on disk yet and an earlier one is:
/// 2.4.0's (`with_margin`) or the unmastered one.
fn mastered_unless_earlier_on_disk<T: Clone>(
    mastered: T,
    on_disk: impl Fn(&T) -> bool,
    with_margin: impl FnOnce(T) -> T,
    earlier: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if on_disk(&mastered) {
        return Ok(mastered);
    }
    let margin = with_margin(mastered.clone());
    if on_disk(&margin) {
        return Ok(margin);
    }
    let earlier = earlier()?;
    Ok(if on_disk(&earlier) { earlier } else { mastered })
}

/// `mix` with the bytes 2.4.0 wrote for it.
fn as_2_4_0(mut mix: RenderedMix) -> RenderedMix {
    if let Some(bytes) = mix.with_margin.take() {
        mix.bytes = bytes;
    }
    mix
}

/// A mix as dawsu! encoded it before mastering: the clamped sound as it is, or through the "Auto-fix
/// samples" box's trim (WAV only), in the format's extension.
fn earlier_file(pcm: &[f32], format: MixFormat, auto_fix: bool) -> Result<RenderedMix, String> {
    let bytes = if auto_fix && format == MixFormat::Wav16 {
        crate::sample_checks::auto_fix_wav_pcm(pcm, MIX_SAMPLE_RATE, MIX_CHANNELS)?.wav
    } else {
        encode_format(pcm, format)?
    };
    Ok(RenderedMix { bytes, extension: format.extension(), with_margin: None, notes: MixNotes::default() })
}

/// One file of `layers` (`render_layers`), or the earlier one when only that is `on_disk`.
#[allow(clippy::too_many_arguments)]
pub(super) fn layers(
    source: &Hitsounds,
    target: Option<&Hitsounds>,
    layers: &[(SampleIdentity, i32)],
    resolve: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>,
    format: MixFormat,
    silent_normal_index: Option<u32>,
    auto_fix: bool,
    cancel: &dyn Fn() -> bool,
    on_disk: impl Fn(&RenderedMix) -> bool,
) -> Result<RenderedMix, String> {
    let mastered = render_layers(source, target, layers, resolve, clips, format, silent_normal_index, cancel)?;
    mastered_unless_earlier_on_disk(mastered, on_disk, as_2_4_0, || {
        earlier_file(&mix_layers_unmastered(source, target, layers, resolve, clips, silent_normal_index, cancel)?, format, auto_fix)
    })
}

/// Generate's role files (`render_roles`), or the earlier ones when only those are `on_disk`.
pub(super) fn roles(
    roles: Vec<RoleCues>,
    format: MixFormat,
    auto_fix: bool,
    cancel: &dyn Fn() -> bool,
    on_disk: impl Fn(&RenderedRoleWaves) -> bool,
) -> Result<RenderedRoleWaves, String> {
    let earlier = roles.clone();
    let with_margin = |roles: RenderedRoleWaves| roles.into_iter().map(|(bank, role, mix)| (bank, role, as_2_4_0(mix))).collect();
    mastered_unless_earlier_on_disk(render_roles(roles, format, cancel)?, on_disk, with_margin, || {
        mix_roles_unmastered(earlier, cancel)?.into_iter().map(|(bank, role, pcm)| Ok((bank, role, earlier_file(&pcm, format, auto_fix)?))).collect()
    })
}

/// Generate's slider audio file, mastered, or the earlier plain mix when only that is `on_disk`.
/// One default sound alone is encoded as it is, never mastered.
pub(crate) fn slider_file(
    cues: Vec<ScheduledSound>,
    default_only: bool,
    format: MixFormat,
    cancel: &dyn Fn() -> bool,
    on_disk: impl Fn(&RenderedMix) -> bool,
) -> Result<RenderedMix, String> {
    if default_only {
        return render_plain(cues, format, cancel);
    }
    let earlier = cues.clone();
    mastered_unless_earlier_on_disk(rc_master::master(cues, format, cancel)?, on_disk, as_2_4_0, || render_plain(earlier, format, cancel))
}

/// One moment's per-role files, ready to place on an index.
#[derive(Clone)]
pub(super) struct Merged {
    pub(super) volume: i32,
    /// Each output's position in `RoleMerge::files`.
    pub(super) orig_indices: Vec<usize>,
    pub(super) outputs: Vec<RoleOutput>,
    /// Each output's bytes as 2.4.0 wrote them, when they differ.
    with_margin: Vec<Option<Vec<u8>>>,
    pub(super) notes: Vec<MixNotes>,
    pub(super) skin_slots: BTreeSet<(SampleSet, Hitsound)>,
    pub(super) needs_skin_hitnormal: bool,
}

impl Merged {
    /// These files with the bytes 2.4.0 wrote.
    pub(super) fn into_2_4_0(mut self) -> Self {
        for (output, bytes) in self.outputs.iter_mut().zip(self.with_margin.drain(..)) {
            if let Some(bytes) = bytes {
                output.3 = bytes;
            }
        }
        self
    }

    fn on_disk(&self, assets: &Assets, indexes: &IndexedMixes) -> bool {
        indexes.reusable_roles(assets.root, assets.folder_files, &assets.folder_index, &self.outputs, &self.skin_slots, self.needs_skin_hitnormal).is_some()
    }

    /// The index of these files on disk among `candidates`.
    fn found_at(&self, assets: &Assets, indexes: &IndexedMixes, candidates: impl IntoIterator<Item = u32>) -> Option<u32> {
        let (root, listing, folder) = (assets.root, assets.folder_files, &assets.folder_index);
        indexes.reusable_roles_at(candidates, root, listing, folder, &self.outputs, &self.skin_slots, self.needs_skin_hitnormal)
    }
}

/// The mastered files, unless they are not on disk yet and the earlier unmastered ones are: at an
/// index the map refers to, or (Copy and Generate) on a circle at `earlier_at` when mastering
/// changed them. A found earlier index joins the reuse set.
#[allow(clippy::too_many_arguments)]
pub(super) fn merge(
    assets: &Assets,
    indexes: &mut IndexedMixes,
    earlier_at: &BTreeSet<u32>,
    target: &Hitsounds,
    merge: &RoleMerge,
    object_normal: SampleSet,
    resolve: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>,
    skip_same_slot_skin: bool,
    restoring: bool,
    silence: bool,
    cancel: &dyn Fn() -> bool,
) -> Result<Merged, String> {
    let shortened = restoring || merge.files.iter().any(|file| super::shortened::contains(assets.source, assets.pending, &file.layers));
    let render = |mastered: bool, clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>| -> Result<Merged, String> {
        let render = if mastered { render_role_merge } else { render_role_merge_unmastered };
        let mut rendered = if shortened {
            super::shortened::render(assets, target, merge, resolve, clips, skip_same_slot_skin, cancel)?
        } else {
            render(assets.source, target, merge, resolve, clips, skip_same_slot_skin, &assets.folder_index, cancel)?
        };
        if silence {
            // The blank has no source layers. Include it in reuse and packing decisions.
            rendered.files.push((merge.files.len(), (object_normal, Hitsound::Normal, "wav".into(), crate::STANDARD_SILENT_WAV.to_vec())));
            rendered.with_margin.push(None);
            rendered.notes.push(MixNotes::default());
        }
        let needs_skin_hitnormal = !rendered.files.iter().any(|(_, (_, role, _, _))| *role == Hitsound::Normal);
        if !merge.has_hitnormal() && !silence {
            rendered.skin_slots.insert((object_normal, Hitsound::Normal));
        }
        let (orig_indices, outputs) = rendered.files.into_iter().unzip();
        Ok(Merged {
            volume: rendered.volume,
            orig_indices,
            outputs,
            with_margin: rendered.with_margin,
            notes: rendered.notes,
            skin_slots: rendered.skin_slots,
            needs_skin_hitnormal,
        })
    };
    let mastered = render(true, clips)?;
    if shortened || !indexes.can_reuse() && earlier_at.is_empty() {
        return Ok(mastered);
    }
    // On a circle only files mastering changed are this rule's to keep: an unchanged write's files
    // there stay Copy's own business (`earlier_roles`).
    let mastered_outputs = mastered.outputs.clone();
    let on_circle = |merged: &Merged| (merged.outputs != mastered_outputs).then(|| merged.found_at(assets, indexes, earlier_at.iter().copied())).flatten();
    let kept = mastered_unless_earlier_on_disk(
        mastered,
        |merged| merged.on_disk(assets, indexes) || on_circle(merged).is_some(),
        Merged::into_2_4_0,
        || render(false, clips),
    )?;
    if !kept.on_disk(assets, indexes)
        && let Some(index) = on_circle(&kept)
    {
        indexes.extend_reuse([index]);
    }
    Ok(kept)
}

/// Copy and Export (R-EXPORT-REPEAT-INDEX, 2026-12-12): the earlier index among the target's
/// circles (`earlier_at`) and the reuse set where this hit already plays as the write would leave
/// it. Every file that is not a default copy (the write may leave those out) is on disk there
/// with the same bytes, and each copy's slot has no file there, so osu! plays the skin's default
/// sound, the copy's own sound. A repeat Export then keeps its own index (and holds a copy back
/// on it again) instead of taking a new one. With no copies, only keep files of an earlier Export.
/// When a copy was written there before, hold that copy at a new index
/// (`a_left_out_default_copy_never_moves_unlisted`).
#[allow(clippy::too_many_arguments)]
pub(super) fn earlier_roles(
    assets: &Assets,
    indexes: &IndexedMixes,
    roles: &super::RoleMerges<'_>,
    target: &Hitsounds,
    merge: &RoleMerge,
    merged: &Merged,
    layers: &[(SampleIdentity, i32)],
) -> Option<u32> {
    let Merged { volume, orig_indices, outputs, skin_slots, needs_skin_hitnormal, .. } = merged;
    let (volume, needs_skin_hitnormal) = (*volume, *needs_skin_hitnormal);
    // The same rule that marks the staged files (`default_copies::mark`), on a throwaway copy.
    let mut probe: Vec<super::StagedMix> = outputs
        .iter()
        .map(|(_, _, _, bytes)| super::StagedMix {
            path: PathBuf::new(),
            wav: bytes.clone(),
            reuse: false,
            overwrite_digest: None,
            index: None,
            notes: MixNotes::default(),
            default_copy: None,
        })
        .collect();
    crate::default_copies::mark(
        &mut probe,
        orig_indices.iter().map(|&i| merge.files.get(i).map_or(&[][..], |f| f.layers.as_slice())),
        volume,
        [assets.source, target],
        layers,
    );
    let (copies, kept): (Vec<_>, Vec<_>) = outputs.iter().zip(&probe).partition(|(_, mix)| mix.default_copy.is_some());
    let earlier_at = &roles.earlier_at;
    if kept.is_empty() {
        return None;
    }
    if copies.is_empty() {
        // The manifest alone is never proof: the target must still use the index, the files
        // must match byte for byte and the same slots must still play the skin.
        if roles.exported.is_empty() {
            return None;
        }
        let ours = earlier_at.iter().copied().filter(|index| {
            outputs.iter().all(|(set, role, ext, _)| {
                let slot = crate::export_settings::slot_name(*set, *role);
                roles.exported.contains(format!("{slot}{index}.{ext}").as_str())
            })
        });
        return merged.found_at(assets, indexes, ours);
    }
    let kept: Vec<RoleOutput> = kept.into_iter().map(|(output, _)| output.clone()).collect();
    let mut slots = skin_slots.clone();
    slots.extend(copies.iter().map(|((set, role, _, _), _)| (*set, *role)));
    let (root, listing, folder) = (assets.root, assets.folder_files, &assets.folder_index);
    indexes
        .reusable_roles_at(earlier_at.iter().copied(), root, listing, folder, &kept, &slots, needs_skin_hitnormal)
        .or_else(|| indexes.reusable_roles(root, listing, folder, &kept, &slots, needs_skin_hitnormal))
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // Lists a scratch mapset folder.
#[path = "../../../../tests/crates/dawsu-application/unit/mixes/keep.rs"]
mod tests;
