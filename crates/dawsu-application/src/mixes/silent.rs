//! Choose the implicit hitnormal without changing any other difficulty's playback.
use super::{Assets, StagedMix, name_is_reserved};
use crate::STANDARD_SILENT_WAV;
use crate::sample_checks::is_blank_wav;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::{Hitsounds, LaneSource, rules};
use std::collections::BTreeSet;

pub(super) struct Blanks {
    reserved: BTreeSet<String>,
    pending: BTreeSet<String>,
    existing: BTreeSet<String>,
}

/// The hitnormals with a number that `hits` play. One without a number counts as number 1 beside an
/// addition that has it: when both come from the skin, the hit may be written at index 1.
pub(crate) fn numbered_hitnormals(hits: &Hitsounds) -> BTreeSet<SampleIdentity> {
    let mut found = BTreeSet::new();
    for moment in hits.moments() {
        let beside_one = moment.hits().any(|lane| matches!(lane, SampleIdentity::Standard { index, .. } if index.get() == 1));
        for lane in moment.hits() {
            if let SampleIdentity::Standard { set, sound: sound @ Sound::Hit(Hitsound::Normal), index } = lane {
                let index = if beside_one { index.get().max(1) } else { index.get() };
                if index > 0 {
                    found.insert(SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(index) });
                }
            }
        }
    }
    found
}

impl Blanks {
    /// `others`: hitnormals that other difficulties of the same write will play.
    pub(super) fn read(assets: &Assets, target: &Hitsounds, others: &[SampleIdentity], staged: &[StagedMix]) -> Result<Self, String> {
        let mut reserved = reserved_names(assets.root, assets.folder_files)?;
        // What is not on the disk yet: this difficulty, the open one, and the others of this write.
        for lane in numbered_hitnormals(target).iter().chain(&numbered_hitnormals(assets.source)).chain(others) {
            if let SampleIdentity::Standard { set, sound, index } = lane {
                reserved.extend(rules::sample_file_name(*set, *sound, *index));
            }
        }
        let mut pending = assets.pending.taken_names();
        pending.extend(staged.iter().filter(|m| !is_blank_wav(&m.wav)).filter_map(|m| m.path.file_name()?.to_str().map(str::to_ascii_lowercase)));
        let existing = assets.folder_files.iter().map(|name| name.to_ascii_lowercase()).collect();
        Ok(Self { reserved, pending, existing })
    }

    pub(super) fn choose<'s>(
        &self,
        assets: &Assets,
        staged: impl Iterator<Item = &'s StagedMix> + Clone,
        index: u32,
        object: SampleSet,
    ) -> Option<(SampleSet, String, Vec<u8>)> {
        let mut free = None;
        for set in [object, SampleSet::Soft, SampleSet::Normal, SampleSet::Drum] {
            let name = rules::sample_file_name(set, Sound::Hit(Hitsound::Normal), CustomIndex::new(index))?;
            let stem = name.strip_suffix(".wav")?;
            if self.pending.contains(stem) || name_is_reserved(&name, &self.pending) || self.existing.contains(stem) {
                continue;
            }
            if let Some(m) = staged.clone().find(|m| m.path.file_stem().is_some_and(|s| s.to_str().is_some_and(|s| s.eq_ignore_ascii_case(stem)))) {
                if is_blank_wav(&m.wav) {
                    // The name as it is on disk, also when it has capitals.
                    return Some((set, m.path.file_name()?.to_str()?.to_owned(), m.wav.clone()));
                }
                continue;
            }
            if self.existing.contains(&name) {
                let actual = assets.folder_files.iter().find(|n| n.eq_ignore_ascii_case(&name))?;
                // osu! may find another file for it first, such as one in the Gameplay folder.
                if rules::standard_plays(&assets.folder_index, set, Hitsound::Normal, index as i32).is_some_and(|played| played == *actual)
                    && let Ok(path) = crate::safe_child(assets.root, actual)
                    && std::fs::metadata(&path).is_ok_and(|m| m.len() == 44)
                    && let Ok(bytes) = std::fs::read(path)
                    && is_blank_wav(&bytes)
                {
                    return Some((set, actual.clone(), bytes));
                }
            } else if free.is_none()
                && !self.reserved.contains("*")
                && !self.reserved.contains(stem)
                && !name_is_reserved(&name, &self.reserved)
                && !name_is_reserved(&name, &self.existing)
                && rules::standard_plays_skin(&assets.folder_index, set, Hitsound::Normal, index as i32)
            {
                free = Some((set, name, STANDARD_SILENT_WAV.to_vec()));
            }
        }
        free
    }
}

pub(super) fn custom(assets: &Assets, lane: &SampleIdentity) -> bool {
    matches!(lane, SampleIdentity::Standard {index,..} if index.get()>0)
        && matches!(assets.source.lane(lane).map(|l|&l.source),Some(LaneSource::File(name)) if rules::read_sample_file_name(name).as_ref()==Some(lane))
}

fn reserved_names(root: &std::path::Path, listing: &[String]) -> Result<BTreeSet<String>, String> {
    let files = crate::layers::read_beatmap_files(root, listing)?;
    let (_, mut reserved) = crate::layers::reservations_in(files.iter().map(|(name, read)| (name.as_str(), read)))?;
    for (name, read) in files {
        if !name.to_ascii_lowercase().ends_with(".osu") {
            continue;
        }
        if !matches!(read.file.general("Mode").as_deref(), None | Some("0" | "2")) {
            // A ruleset we cannot resolve cannot safely acquire a new file.
            reserved.insert("*".into());
            continue;
        }
        reserved.extend(rules::skin_fallback_names(&read.file, listing));
    }
    Ok(reserved)
}

/// Recheck at publish, including difficulties added or changed since preview.
pub(super) fn check_shared(root: &std::path::Path, mixes: &[&StagedMix]) -> Result<(), String> {
    let listing = crate::pending::listing(root, &crate::pending::Pending::default())?;
    let folder = dawsu_osu_format::FolderIndex::new(&listing);
    let mut reserved = reserved_names(root, &listing)?;
    reserved.extend(listing.iter().map(|n| n.to_ascii_lowercase()));
    for mix in mixes {
        let name = mix.path.file_name().and_then(|n| n.to_str()).ok_or("Missing sample name")?;
        let plays_skin = match rules::read_sample_file_name(name) {
            Some(SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index }) => {
                rules::standard_plays_skin(&folder, set, Hitsound::Normal, index.get() as i32)
            }
            _ => false,
        };
        if mix.wav != STANDARD_SILENT_WAV
            || !plays_skin
            || reserved.contains("*")
            || reserved.contains(name.trim_end_matches(".wav"))
            || name_is_reserved(name, &reserved)
        {
            return Err(format!("Sample index {} is now used in this mapset. Review again before applying.", mix.index.unwrap_or_default()));
        }
    }
    Ok(())
}
