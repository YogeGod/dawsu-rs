//! Custom sample index allocation, mix filename reservation, and reuse matching.

use crate::mixdown::{MixFormat, RoleOutput, role_waves_digest};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound, digest::sha256_hex};
use dawsu_hitsounding::{
    Hitsounds, MomentId, ObjectId, Place,
    rules::{read_sample_file_name, slot_name},
};
use dawsu_osu_format::{LineId, OsuFile, check_map_path};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

pub fn mix_place(place: Place) -> Option<(ObjectId, Option<usize>)> {
    match place {
        Place::Circle(id) | Place::SpinnerEnd(id) => Some((id, None)),
        Place::SliderNode { object, node } => Some((object, Some(node))),
        Place::NoObject => None,
    }
}

pub fn replace_moment_with_volume(target: &mut Hitsounds, moment: MomentId, samples: impl IntoIterator<Item = SampleIdentity>, volume: i32) {
    for identity in target.moment(moment).hits().cloned().collect::<Vec<_>>() {
        target.remove_hit(moment, &identity);
    }
    for sample in samples {
        target.add_hit(moment, sample);
    }
    // The layer volumes are baked relative to `volume`.
    target.set_volume(moment, volume);
}

/// The normal set of the timing line `place`'s object reads.
pub fn timing_set(file: &OsuFile, listing: &[String], sections: &mut Option<HashMap<LineId, Option<String>>>, place: Place) -> SampleSet {
    if sections.is_none() {
        *sections = Some(match dawsu_hitsounding::rules::answer(file, listing) {
            dawsu_hitsounding::rules::Answer::Objects(list) => list.into_iter().map(|a| (a.line, a.sample_point.map(|p| p.bank))).collect(),
            dawsu_hitsounding::rules::Answer::UnsupportedMode { .. } => HashMap::new(),
        });
    }
    let line = mix_place(place).map(|(object, _)| object.line());
    let bank = line.and_then(|line| sections.as_ref()?.get(&line).cloned().flatten());
    match bank.as_deref() {
        Some("soft") => SampleSet::Soft,
        Some("drum") => SampleSet::Drum,
        _ => SampleSet::Normal,
    }
}

pub fn indexed_name(index: u32, format: MixFormat) -> String {
    format!("normal-hitnormal{index}.{}", format.extension())
}

/// Returns `true` iff `name` is a safe mapset-relative path inside `root` whose on-disk bytes equal `wav`.
pub fn has_contents(root: &Path, name: &str, wav: &[u8]) -> bool {
    if check_map_path(name).is_err() {
        return false;
    }
    let Ok(canonical_root) = root.canonicalize() else {
        return false;
    };
    let Ok(child) = canonical_root.join(name.replace('\\', "/")).canonicalize() else {
        return false;
    };
    if !child.starts_with(&canonical_root) {
        return false;
    }
    fs::read(child).is_ok_and(|bytes| bytes == wav)
}

pub fn name_is_reserved(name: &str, names: &BTreeSet<String>) -> bool {
    let lower = name.to_ascii_lowercase();
    if names.contains(&lower) {
        return true;
    }
    let stem = lower.strip_suffix(".wav").or_else(|| lower.strip_suffix(".ogg")).or_else(|| lower.strip_suffix(".mp3")).unwrap_or(&lower);
    ["wav", "ogg", "mp3"].into_iter().any(|extension| names.contains(&format!("{stem}.{extension}")))
}

pub fn reserve_name(stem: &str, extension: &str, names: &mut BTreeSet<String>) -> Result<String, String> {
    let name = (1..=u32::MAX)
        .map(|number| format!("{stem}{number}.{extension}"))
        .find(|name| !name_is_reserved(name, names))
        .ok_or("No safe sample filename is available for this mix.")?;
    names.insert(name.clone());
    Ok(name)
}

/// The indexes with a hitnormal file of any set, which files without a hitnormal must not reuse:
/// osu! would play that file instead of the skin's (lazer 131fe72 LegacySkin.cs:609-633).
/// Empty when `has_hitnormal`, since the written hitnormal replaces it.
pub fn hitnormal_indexes_in(files: &[String], has_hitnormal: bool) -> BTreeSet<u32> {
    if has_hitnormal {
        return BTreeSet::new();
    }
    files
        .iter()
        .filter_map(|name| match read_sample_file_name(name.rsplit(['/', '\\']).next()?)? {
            SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), index, .. } => Some(index.get()),
            _ => None,
        })
        .collect()
}

pub fn reusable_export_index(
    root: &Path,
    listing: &[String],
    waves: &[(SampleSet, Hitsound, Vec<u8>)],
    format: MixFormat,
    previous: &BTreeSet<&str>,
) -> Option<u32> {
    let (bank, role, _) = waves.first()?;
    let prefix = slot_name(*bank, *role);
    let suffix = format!(".{}", format.extension());
    let hitnormals = hitnormal_indexes_in(listing, waves.iter().any(|(_, role, _)| *role == Hitsound::Normal));
    previous.iter().filter_map(|name| name.strip_prefix(prefix)?.strip_suffix(&suffix)?.parse::<u32>().ok()).find(|index| {
        *index > 1
            && *index <= i32::MAX as u32
            && !hitnormals.contains(index)
            && waves.iter().all(|(bank, role, wav)| {
                let name = format!("{}{index}{suffix}", slot_name(*bank, *role));
                previous.contains(name.as_str()) && has_contents(root, &name, wav)
            })
    })
}

pub struct IndexedMixes {
    reserved: BTreeSet<u32>,
    next: u32,
    reuse: BTreeSet<u32>,
    /// Persistent map of mix content SHA-256 hex -> preferred custom index.
    schema: BTreeMap<String, u32>,
    /// Indices claimed by entries in `schema` so newly inserted mixes skip over them.
    schema_indices: BTreeSet<u32>,
}

impl IndexedMixes {
    pub fn from_expected_file(reserved: BTreeSet<u32>, expected: &OsuFile, start_index: u32, schema: BTreeMap<String, u32>) -> Self {
        let reuse = expected.timing_points().iter().filter_map(|point| point.sample_index()).filter(|index| *index > 1).map(|index| index as u32).collect();
        let schema_indices = schema.values().copied().filter(|&index| index > 1 && index <= i32::MAX as u32).collect();
        Self { reserved, next: start_index.max(2), reuse, schema, schema_indices }
    }

    pub fn reserve_index(&mut self, index: u32) {
        self.reserved.insert(index);
    }

    pub fn extend_reuse(&mut self, indexes: impl IntoIterator<Item = u32>) {
        self.reuse.extend(indexes);
    }

    pub fn into_schema(self) -> BTreeMap<String, u32> {
        self.schema
    }

    pub fn allocate_export(
        &mut self,
        root: &Path,
        listing: &[String],
        waves: &[(SampleSet, Hitsound, Vec<u8>)],
        format: MixFormat,
        previous: &BTreeSet<&str>,
    ) -> Result<(u32, bool), String> {
        let digest = role_waves_digest(waves, format);
        if let Some(reused) = reusable_export_index(root, listing, waves, format, previous) {
            self.reserved.insert(reused);
            self.schema.insert(digest, reused);
            self.schema_indices.insert(reused);
            return Ok((reused, true));
        }
        if let Some(&preferred) = self.schema.get(&digest)
            && preferred > 1
            && preferred <= i32::MAX as u32
        {
            let suffix = format!(".{}", format.extension());
            let hitnormals = hitnormal_indexes_in(listing, waves.iter().any(|(_, role, _)| *role == Hitsound::Normal));
            if !hitnormals.contains(&preferred)
                && waves.iter().all(|(bank, role, wav)| {
                    let name = format!("{}{preferred}{suffix}", slot_name(*bank, *role));
                    has_contents(root, &name, wav)
                })
            {
                self.reserved.insert(preferred);
                return Ok((preferred, true));
            }
            if !self.reserved.contains(&preferred) {
                self.reserved.insert(preferred);
                return Ok((preferred, false));
            }
        }
        let index = self.reserve_unclaimed()?;
        self.schema.insert(digest, index);
        self.schema_indices.insert(index);
        Ok((index, false))
    }

    pub fn allocate(&mut self, root: &Path, wav: &[u8], format: MixFormat) -> Result<(u32, bool), String> {
        let digest = sha256_hex(wav);
        // A referenced mix belongs to the version we read. Revalidate it when publishing.
        if let Some(&existing) = self.reuse.iter().find(|index| has_contents(root, &indexed_name(**index, format), wav)) {
            self.reserved.insert(existing);
            self.schema.insert(digest, existing);
            self.schema_indices.insert(existing);
            return Ok((existing, true));
        }
        if let Some(&preferred) = self.schema.get(&digest)
            && preferred > 1
            && preferred <= i32::MAX as u32
        {
            if has_contents(root, &indexed_name(preferred, format), wav) {
                self.reserved.insert(preferred);
                return Ok((preferred, true));
            }
            if !self.reserved.contains(&preferred) {
                self.reserved.insert(preferred);
                return Ok((preferred, false));
            }
        }
        let index = self.reserve_unclaimed()?;
        self.schema.insert(digest, index);
        self.schema_indices.insert(index);
        Ok((index, false))
    }

    /// An index whose files already hold exactly these role files, or a free one. Without a
    /// hitnormal file the index must have no hitnormal file of any set, or osu! plays that
    /// instead of the skin's (lazer 131fe72 LegacySkin.cs:609-633). A free index has no file at all.
    pub fn allocate_roles(&mut self, root: &Path, listing: &[String], files: &[RoleOutput]) -> Result<(u32, bool), String> {
        let hitnormals = hitnormal_indexes_in(listing, files.iter().any(|(_, role, _, _)| *role == Hitsound::Normal));
        if let Some(&existing) = self.reuse.iter().find(|index| {
            !hitnormals.contains(index)
                && files.iter().all(|(set, role, extension, bytes)| has_contents(root, &format!("{}{index}.{extension}", slot_name(*set, *role)), bytes))
        }) {
            return Ok((existing, true));
        }
        Ok((self.reserve()?, false))
    }

    /// Reserves the next free index, skipping both occupied indices and indices reserved by
    /// `schema_indices` for other known mixes. Falls back to `reserve()` if needed.
    pub fn reserve_unclaimed(&mut self) -> Result<u32, String> {
        let mut candidate = self.next;
        while candidate <= i32::MAX as u32 && (self.reserved.contains(&candidate) || self.schema_indices.contains(&candidate)) {
            candidate += 1;
        }
        if candidate <= i32::MAX as u32 {
            self.reserved.insert(candidate);
            self.next = candidate + 1;
            return Ok(candidate);
        }
        self.reserve()
    }

    pub fn reserve(&mut self) -> Result<u32, String> {
        while self.next <= i32::MAX as u32 && self.reserved.contains(&self.next) {
            self.next += 1;
        }
        if self.next > i32::MAX as u32 {
            return Err("No safe sample index is available for this mix.".into());
        }
        self.reserved.insert(self.next);
        Ok(self.next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_index_below_two_clamps_to_two() {
        let empty = OsuFile::read(Vec::new()).file;
        let mut from_zero = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 0, BTreeMap::new());
        assert_eq!(from_zero.reserve().unwrap(), 2);
        let mut from_one = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 1, BTreeMap::new());
        assert_eq!(from_one.reserve_unclaimed().unwrap(), 2);
    }

    #[test]
    fn has_contents_rejects_path_traversal_and_matches_in_root_files() {
        let scratch = dawsu_test_support::Scratch::new("mix-index-has-contents");
        let root = scratch.path("mapset");
        fs::create_dir(&root).unwrap();
        let outside = scratch.path("outside.wav");
        fs::write(&outside, b"SECRET").unwrap();
        fs::write(root.join("inside.wav"), b"INSIDE").unwrap();

        assert!(has_contents(&root, "inside.wav", b"INSIDE"));
        assert!(!has_contents(&root, "inside.wav", b"OTHER"));
        assert!(!has_contents(&root, "../outside.wav", b"SECRET"));
        assert!(!has_contents(&root, &outside.to_string_lossy(), b"SECRET"));
        assert!(!has_contents(&root, "missing.wav", b""));
    }

    #[test]
    fn export_index_schema_keeps_unchanged_mix_indices_stable_across_reexports() {
        let scratch = dawsu_test_support::Scratch::new("mix-index-schema-stability");
        let root = scratch.path("mapset");
        fs::create_dir(&root).unwrap();
        let empty = OsuFile::read(Vec::new()).file;

        let mix_a = vec![1u8, 2, 3, 4];
        let mix_b = vec![5u8, 6, 7, 8];
        let mix_new_earlier = vec![9u8, 10, 11, 12];

        // First export: mix_a and mix_b get custom indices 100 and 101.
        let mut first = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 100, BTreeMap::new());
        let (idx_a_1, reuse_a_1) = first.allocate(&root, &mix_a, MixFormat::Wav16).unwrap();
        let (idx_b_1, reuse_b_1) = first.allocate(&root, &mix_b, MixFormat::Wav16).unwrap();
        assert_eq!((idx_a_1, reuse_a_1), (100, false));
        assert_eq!((idx_b_1, reuse_b_1), (101, false));
        let schema_after_first = first.into_schema();
        assert_eq!(schema_after_first.get(&sha256_hex(&mix_a)), Some(&100));
        assert_eq!(schema_after_first.get(&sha256_hex(&mix_b)), Some(&101));

        // Second export in a clean folder: a brand-new mix is inserted EARLIER
        // in the timeline before mix_a and mix_b. With export_index_schema, mix_new_earlier skips
        // 100 and 101 (taking 102) so mix_a stays 100 and mix_b stays 101.
        let mut second = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 100, schema_after_first);
        let (idx_new, _) = second.allocate(&root, &mix_new_earlier, MixFormat::Wav16).unwrap();
        let (idx_a_2, _) = second.allocate(&root, &mix_a, MixFormat::Wav16).unwrap();
        let (idx_b_2, _) = second.allocate(&root, &mix_b, MixFormat::Wav16).unwrap();
        assert_eq!(idx_new, 102, "new mix inserted earlier must skip schema-claimed indices");
        assert_eq!(idx_a_2, 100, "unchanged mix_a keeps custom index 100");
        assert_eq!(idx_b_2, 101, "unchanged mix_b keeps custom index 101");

        // Also verify export-role allocation preserves custom indices across sessions.
        let waves_old = vec![(SampleSet::Soft, Hitsound::Clap, mix_a.clone())];
        let waves_new = vec![(SampleSet::Soft, Hitsound::Clap, mix_new_earlier.clone())];
        let mut exp1 = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, BTreeMap::new());
        let (old_idx_1, _) = exp1.allocate_export(&root, &[], &waves_old, MixFormat::Wav16, &BTreeSet::new()).unwrap();
        assert_eq!(old_idx_1, 2);
        let exp_schema = exp1.into_schema();

        let mut exp2 = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, exp_schema);
        let (new_idx_2, _) = exp2.allocate_export(&root, &[], &waves_new, MixFormat::Wav16, &BTreeSet::new()).unwrap();
        let (old_idx_2, _) = exp2.allocate_export(&root, &[], &waves_old, MixFormat::Wav16, &BTreeSet::new()).unwrap();
        assert_eq!(new_idx_2, 3);
        assert_eq!(old_idx_2, 2);
    }
}
