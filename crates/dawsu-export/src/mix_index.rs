//! Custom sample index allocation, mix filename reservation, and reuse matching.

use crate::mixdown::{MixFormat, RoleOutput, role_waves_digest};
use crate::rc_master::extension_of;
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound, digest::sha256_hex};
use dawsu_hitsounding::{
    Hitsounds, MomentId, ObjectId, Place,
    rules::{read_sample_file_name, slot_name, standard_plays_skin},
};
use dawsu_osu_format::{FolderIndex, LineId, OsuFile, check_map_path};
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
    let (bank, role, first) = waves.first()?;
    let prefix = slot_name(*bank, *role);
    // Each file has its own extension: the 44-byte blank is `.wav` even among OGG mixes.
    let suffix = format!(".{}", extension_of(first, format));
    let hitnormals = hitnormal_indexes_in(listing, waves.iter().any(|(_, role, _)| *role == Hitsound::Normal));
    previous.iter().filter_map(|name| name.strip_prefix(prefix)?.strip_suffix(&suffix)?.parse::<u32>().ok()).find(|index| {
        *index > 1
            && *index <= i32::MAX as u32
            && !hitnormals.contains(index)
            && waves.iter().all(|(bank, role, wav)| {
                let name = format!("{}{index}.{}", slot_name(*bank, *role), extension_of(wav, format));
                previous.contains(name.as_str()) && has_contents(root, &name, wav)
            })
    })
}

struct PlannedRoleIndex {
    index: u32,
    /// `(set, role)` -> `(extension, bytes)` already staged on this fresh index in this plan.
    written: BTreeMap<(SampleSet, Hitsound), (String, Vec<u8>)>,
    /// Slots earlier moments sharing this index rely on being absent (skin fallback).
    skin_slots: BTreeSet<(SampleSet, Hitsound)>,
    /// True if any earlier moment on this index relies on skin hitnormal (blocks ANY hitnormal file).
    needs_skin_hitnormal: bool,
    /// The single `(set, extension, bytes)` hitnormal written on this index, if any.
    /// Kept to one set per index so leaving out a default hitnormal never exposes another set's hitnormal.
    hitnormal: Option<(SampleSet, String, Vec<u8>)>,
}

impl PlannedRoleIndex {
    fn is_compatible(
        &self,
        files: &[RoleOutput],
        skin_slots: &BTreeSet<(SampleSet, Hitsound)>,
        needs_skin_hitnormal: bool,
        moment_hitnormal: Option<(SampleSet, &str, &[u8])>,
    ) -> bool {
        if (needs_skin_hitnormal && self.hitnormal.is_some()) || (moment_hitnormal.is_some() && self.needs_skin_hitnormal) {
            return false;
        }
        if let (Some((es, ee, eb)), Some((ms, me, mb))) = (&self.hitnormal, moment_hitnormal)
            && (*es != ms || ee.as_str() != me || eb.as_slice() != mb)
        {
            return false;
        }
        for (set, role, ext, bytes) in files {
            let slot = (*set, *role);
            if self.skin_slots.contains(&slot) {
                return false;
            }
            if let Some((ee, eb)) = self.written.get(&slot)
                && (ee != ext || eb != bytes)
            {
                return false;
            }
        }
        !skin_slots.iter().any(|slot| self.written.contains_key(slot))
    }
}

pub struct IndexedMixes {
    reserved: BTreeSet<u32>,
    next: u32,
    reuse: BTreeSet<u32>,
    /// Persistent map of mix content SHA-256 hex -> preferred custom index.
    schema: BTreeMap<String, u32>,
    /// Indices claimed by entries in `schema` so newly inserted mixes skip over them.
    schema_indices: BTreeSet<u32>,
    /// Fresh custom indexes allocated during this plan that can safely pack compatible role files.
    planned_roles: Vec<PlannedRoleIndex>,
    /// Indexes that get a blank hitnormal in this write. The folder does not list it yet.
    silenced: BTreeSet<u32>,
}

impl IndexedMixes {
    pub fn from_expected_file(reserved: BTreeSet<u32>, expected: &OsuFile, start_index: u32, schema: BTreeMap<String, u32>) -> Self {
        let reuse = expected.timing_points().iter().filter_map(|point| point.sample_index()).filter(|index| *index > 1).map(|index| index as u32).collect();
        let schema_indices = schema.values().copied().filter(|&index| index > 1 && index <= i32::MAX as u32).collect();
        Self { reserved, next: start_index.max(2), reuse, schema, schema_indices, planned_roles: Vec::new(), silenced: BTreeSet::new() }
    }

    pub fn reserve_index(&mut self, index: u32) {
        self.reserved.insert(index);
    }

    /// A blank hitnormal goes to `index` in this write, so files that need the skin's hitnormal are
    /// no longer found there.
    pub fn silence_index(&mut self, index: u32) {
        self.reserved.insert(index);
        self.silenced.insert(index);
    }

    /// Seeds `planned_roles` from role files already staged by earlier target difficulties in the
    /// same Copy/Export plan so subsequent difficulties reuse or pack compatible slots onto those
    /// indices instead of allocating duplicate custom indices.
    ///
    /// Precondition: only call when earlier staged mixes did not omit same-slot skin additions
    /// (`skip_same_slot_skin == false`), because `skin_slots` are not carried in `staged`.
    pub fn seed_planned_roles(&mut self, staged: &[(u32, SampleSet, Hitsound, String, Vec<u8>)]) {
        let mut by_index = BTreeMap::<u32, BTreeMap<_, _>>::new();
        for (index, set, role, ext, bytes) in staged {
            if *index > 1 {
                by_index.entry(*index).or_default().insert((*set, *role), (ext.clone(), bytes.clone()));
            }
        }
        for (index, written) in by_index {
            let hitnormal = written.iter().find_map(|((set, role), (ext, bytes))| (*role == Hitsound::Normal).then(|| (*set, ext.clone(), bytes.clone())));
            self.reserved.insert(index);
            if let Some(existing) = self.planned_roles.iter_mut().find(|cand| cand.index == index) {
                existing.written.extend(written);
                if existing.hitnormal.is_none() {
                    existing.hitnormal = hitnormal;
                }
                if existing.hitnormal.is_some() {
                    existing.needs_skin_hitnormal = false;
                }
            } else {
                let needs_skin_hitnormal = hitnormal.is_none();
                self.planned_roles.push(PlannedRoleIndex { index, written, skin_slots: BTreeSet::new(), needs_skin_hitnormal, hitnormal });
            }
        }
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
        if let Some(preferred) = self.schema_export_index(root, listing, waves, format) {
            self.reserved.insert(preferred);
            return Ok((preferred, true));
        }
        let role_files: Vec<RoleOutput> = waves.iter().map(|(bank, role, wav)| (*bank, *role, extension_of(wav, format).to_string(), wav.clone())).collect();
        let moment_hitnormal =
            role_files.iter().find_map(|(set, role, ext, bytes)| (*role == Hitsound::Normal).then_some((*set, ext.as_str(), bytes.as_slice())));
        let needs_skin_hitnormal = moment_hitnormal.is_none();
        if let Some(cand) = self.planned_roles.iter_mut().find(|cand| cand.is_compatible(&role_files, &BTreeSet::new(), needs_skin_hitnormal, moment_hitnormal))
        {
            if cand.hitnormal.is_none()
                && let Some((s, e, b)) = moment_hitnormal
            {
                cand.hitnormal = Some((s, e.to_string(), b.to_vec()));
            }
            for (set, role, ext, bytes) in role_files {
                cand.written.entry((set, role)).or_insert((ext, bytes));
            }
            cand.needs_skin_hitnormal |= needs_skin_hitnormal;
            let index = cand.index;
            self.schema.insert(digest, index);
            self.schema_indices.insert(index);
            return Ok((index, false));
        }
        let index = if let Some(&preferred) = self.schema.get(&digest)
            && preferred > 1
            && preferred <= i32::MAX as u32
            && !self.reserved.contains(&preferred)
        {
            self.reserved.insert(preferred);
            preferred
        } else {
            let fresh = self.reserve_unclaimed()?;
            self.schema.insert(digest, fresh);
            self.schema_indices.insert(fresh);
            fresh
        };
        let hitnormal = moment_hitnormal.map(|(s, e, b)| (s, e.to_string(), b.to_vec()));
        let written = role_files.into_iter().map(|(set, role, ext, bytes)| ((set, role), (ext, bytes))).collect();
        self.planned_roles.push(PlannedRoleIndex { index, written, skin_slots: BTreeSet::new(), needs_skin_hitnormal, hitnormal });
        Ok((index, false))
    }

    /// The schema's index for these Generate role files, when an earlier write left them there and
    /// osu! would play them there unchanged. Changes nothing.
    fn schema_export_index(&self, root: &Path, listing: &[String], waves: &[(SampleSet, Hitsound, Vec<u8>)], format: MixFormat) -> Option<u32> {
        let preferred = *self.schema.get(&role_waves_digest(waves, format))?;
        let hitnormals = hitnormal_indexes_in(listing, waves.iter().any(|(_, role, _)| *role == Hitsound::Normal));
        (preferred > 1
            && preferred <= i32::MAX as u32
            && !hitnormals.contains(&preferred)
            && waves.iter().all(|(bank, role, wav)| has_contents(root, &format!("{}{preferred}.{}", slot_name(*bank, *role), extension_of(wav, format)), wav)))
        .then_some(preferred)
    }

    /// Whether `allocate_export` would reuse an earlier write's files for these waves. Changes nothing.
    pub fn export_on_disk(
        &self,
        root: &Path,
        listing: &[String],
        waves: &[(SampleSet, Hitsound, Vec<u8>)],
        format: MixFormat,
        previous: &BTreeSet<&str>,
    ) -> bool {
        reusable_export_index(root, listing, waves, format, previous).is_some() || self.schema_export_index(root, listing, waves, format).is_some()
    }

    /// The index an earlier write left this one-file mix on, if the expected file refers to it or
    /// the schema keeps it there. Changes nothing.
    pub fn reusable(&self, root: &Path, wav: &[u8], format: MixFormat) -> Option<u32> {
        // The 44-byte blank is `.wav` in every format.
        let name = |index: u32| format!("normal-hitnormal{index}.{}", extension_of(wav, format));
        // A referenced mix belongs to the version we read. Revalidate it when publishing.
        let referenced = self.reuse.iter().copied().find(|index| has_contents(root, &name(*index), wav));
        let kept =
            || self.schema.get(&sha256_hex(wav)).copied().filter(|&index| index > 1 && index <= i32::MAX as u32 && has_contents(root, &name(index), wav));
        referenced.or_else(kept)
    }

    pub fn allocate(&mut self, root: &Path, wav: &[u8], format: MixFormat) -> Result<(u32, bool), String> {
        let digest = sha256_hex(wav);
        if let Some(existing) = self.reusable(root, wav, format) {
            self.reserved.insert(existing);
            self.schema.insert(digest, existing);
            self.schema_indices.insert(existing);
            return Ok((existing, true));
        }
        if let Some(&preferred) = self.schema.get(&digest)
            && preferred > 1
            && preferred <= i32::MAX as u32
            && !self.reserved.contains(&preferred)
        {
            self.reserved.insert(preferred);
            return Ok((preferred, false));
        }
        let index = self.reserve_unclaimed()?;
        self.schema.insert(digest, index);
        self.schema_indices.insert(index);
        Ok((index, false))
    }

    /// Whether the expected file refers to any index an earlier write could have left files on.
    pub fn can_reuse(&self) -> bool {
        !self.reuse.is_empty()
    }

    /// The index an earlier write left these exact role files on, if the expected file refers to it
    /// and osu! would play them there unchanged. Changes nothing.
    pub fn reusable_roles(
        &self,
        root: &Path,
        listing: &[String],
        folder: &FolderIndex,
        files: &[RoleOutput],
        skin_slots: &BTreeSet<(SampleSet, Hitsound)>,
        needs_skin_hitnormal: bool,
    ) -> Option<u32> {
        self.reusable_roles_at(self.reuse.iter().copied(), root, listing, folder, files, skin_slots, needs_skin_hitnormal)
    }

    /// `reusable_roles` among `candidates` instead of the reuse set. Changes nothing.
    #[allow(clippy::too_many_arguments)]
    pub fn reusable_roles_at(
        &self,
        candidates: impl IntoIterator<Item = u32>,
        root: &Path,
        listing: &[String],
        folder: &FolderIndex,
        files: &[RoleOutput],
        skin_slots: &BTreeSet<(SampleSet, Hitsound)>,
        needs_skin_hitnormal: bool,
    ) -> Option<u32> {
        let hitnormals = hitnormal_indexes_in(listing, !needs_skin_hitnormal);
        candidates.into_iter().find(|index| {
            !hitnormals.contains(index)
                && !(needs_skin_hitnormal && self.silenced.contains(index))
                && skin_slots.iter().all(|&(s, r)| standard_plays_skin(folder, s, r, *index as i32))
                && files.iter().all(|(set, role, extension, bytes)| has_contents(root, &format!("{}{index}.{extension}", slot_name(*set, *role)), bytes))
        })
    }

    /// Reuses a compatible on-disk index (read-only), packs compatible fresh role files onto an
    /// existing `PlannedRoleIndex` in this plan, or reserves a fresh custom index `>= 2`.
    /// Returns `(index, reused_from_disk, indices_into_files_to_stage)` so fresh shared files are
    /// staged at most once per index.
    pub fn allocate_roles_packed(
        &mut self,
        root: &Path,
        listing: &[String],
        folder: &FolderIndex,
        files: &[RoleOutput],
        skin_slots: &BTreeSet<(SampleSet, Hitsound)>,
        needs_skin_hitnormal: bool,
    ) -> Result<(u32, bool, Vec<usize>), String> {
        let moment_hitnormal = files.iter().find_map(|(set, role, ext, bytes)| (*role == Hitsound::Normal).then_some((*set, ext.as_str(), bytes.as_slice())));
        if let Some(existing) = self.reusable_roles(root, listing, folder, files, skin_slots, needs_skin_hitnormal) {
            return Ok((existing, true, (0..files.len()).collect()));
        }
        if let Some(cand) = self.planned_roles.iter_mut().find(|cand| cand.is_compatible(files, skin_slots, needs_skin_hitnormal, moment_hitnormal)) {
            let mut newly_added = Vec::new();
            for (i, (set, role, ext, bytes)) in files.iter().enumerate() {
                if let std::collections::btree_map::Entry::Vacant(entry) = cand.written.entry((*set, *role)) {
                    entry.insert((ext.clone(), bytes.clone()));
                    newly_added.push(i);
                }
            }
            cand.skin_slots.extend(skin_slots.iter().copied());
            cand.needs_skin_hitnormal |= needs_skin_hitnormal;
            if cand.hitnormal.is_none()
                && let Some((s, e, b)) = moment_hitnormal
            {
                cand.hitnormal = Some((s, e.to_string(), b.to_vec()));
            }
            return Ok((cand.index, false, newly_added));
        }
        let index = self.reserve()?;
        let written = files.iter().map(|(set, role, ext, bytes)| ((*set, *role), (ext.clone(), bytes.clone()))).collect();
        self.planned_roles.push(PlannedRoleIndex {
            index,
            written,
            skin_slots: skin_slots.clone(),
            needs_skin_hitnormal,
            hitnormal: moment_hitnormal.map(|(s, e, b)| (s, e.to_string(), b.to_vec())),
        });
        Ok((index, false, (0..files.len()).collect()))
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

    /// An empty mapset folder, which goes when the `Scratch` does, and an empty map.
    fn empty_mapset(name: &str) -> (dawsu_test_support::Scratch, std::path::PathBuf, OsuFile) {
        let scratch = dawsu_test_support::Scratch::new(name);
        let root = scratch.path("mapset");
        fs::create_dir(&root).unwrap();
        (scratch, root, OsuFile::read(Vec::new()).file)
    }

    #[test]
    fn export_index_schema_keeps_unchanged_mix_indices_stable_across_reexports() {
        let (_scratch, root, empty) = empty_mapset("mix-index-schema-stability");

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

    #[test]
    fn allocate_roles_packed_packs_compatible_fresh_slots_and_deduplicates_shared_files() {
        let (_scratch, root, empty) = empty_mapset("mix-index-pack-compatible");
        let folder = FolderIndex::new(&[]);
        let mut indexes = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, BTreeMap::new());

        let m1_files = vec![(SampleSet::Soft, Hitsound::Whistle, "wav".to_string(), vec![1, 2, 3])];
        let m1_skin = BTreeSet::from([(SampleSet::Soft, Hitsound::Clap), (SampleSet::Normal, Hitsound::Normal)]);
        let (idx1, reuse1, add1) = indexes.allocate_roles_packed(&root, &[], &folder, &m1_files, &m1_skin, true).unwrap();
        assert_eq!((idx1, reuse1, add1), (2, false, vec![0]));

        // Disjoint slot + identical shared slot packs onto index 2 and stages only the new file.
        let m2_files =
            vec![(SampleSet::Soft, Hitsound::Whistle, "wav".to_string(), vec![1, 2, 3]), (SampleSet::Soft, Hitsound::Finish, "wav".to_string(), vec![4, 5, 6])];
        let m2_skin = BTreeSet::from([(SampleSet::Normal, Hitsound::Normal)]);
        let (idx2, reuse2, add2) = indexes.allocate_roles_packed(&root, &[], &folder, &m2_files, &m2_skin, true).unwrap();
        assert_eq!((idx2, reuse2, add2), (2, false, vec![1]));

        // Different bytes on same slot splits to index 3.
        let m3_files = vec![(SampleSet::Soft, Hitsound::Whistle, "wav".to_string(), vec![9, 9, 9])];
        let (idx3, reuse3, add3) = indexes.allocate_roles_packed(&root, &[], &folder, &m3_files, &m2_skin, true).unwrap();
        assert_eq!((idx3, reuse3, add3), (3, false, vec![0]));
    }

    #[test]
    fn allocate_roles_packed_enforces_bidirectional_skin_slots_and_hitnormal_rules() {
        let (_scratch, root, empty) = empty_mapset("mix-index-pack-conflicts");
        let folder = FolderIndex::new(&[]);
        let mut indexes = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, BTreeMap::new());

        // M1 writes soft-hitwhistle, needs skin soft-hitclap.
        let m1_files = vec![(SampleSet::Soft, Hitsound::Whistle, "wav".to_string(), vec![1])];
        let m1_skin = BTreeSet::from([(SampleSet::Soft, Hitsound::Clap)]);
        assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m1_files, &m1_skin, true).unwrap().0, 2);

        // M2 writes soft-hitclap -> conflicts with M1's skin_slots -> must take index 3.
        let m2_files = vec![(SampleSet::Soft, Hitsound::Clap, "wav".to_string(), vec![2])];
        assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m2_files, &BTreeSet::new(), true).unwrap().0, 3);

        // M3 needs skin soft-hitwhistle -> conflicts with M1's written slot, compatible with index 3!
        let m3_files = vec![(SampleSet::Soft, Hitsound::Finish, "wav".to_string(), vec![3])];
        let m3_skin = BTreeSet::from([(SampleSet::Soft, Hitsound::Whistle)]);
        assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m3_files, &m3_skin, true).unwrap().0, 3);

        // M4 writes normal-hitnormal -> conflicts with needs_skin_hitnormal on indexes 2 & 3 -> index 4.
        let m4_files = vec![(SampleSet::Normal, Hitsound::Normal, "wav".to_string(), vec![10])];
        assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m4_files, &BTreeSet::new(), false).unwrap().0, 4);

        // M5 writes soft-hitnormal -> single-hitnormal-set rule blocks index 4 -> index 5.
        let m5_files = vec![(SampleSet::Soft, Hitsound::Normal, "wav".to_string(), vec![11])];
        assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m5_files, &BTreeSet::new(), false).unwrap().0, 5);

        // M6 needs skin hitnormal -> cannot share index 4 or 5; shares index 2 cleanly.
        let m6_files: Vec<RoleOutput> = Vec::new();
        assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m6_files, &BTreeSet::new(), true).unwrap(), (2, false, vec![]));
    }

    #[test]
    fn allocate_export_packs_disjoint_roles_and_seed_planned_roles_reuses_across_diffs() {
        let (_scratch, root, empty) = empty_mapset("mix-index-export-packing");
        let folder = FolderIndex::new(&[]);
        let prev = BTreeSet::new();

        // Generate/Export: compatible disjoint addition roles sharing the same hitnormal pack into index 2.
        let mut export_idx = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, BTreeMap::new());
        let w1 = vec![(SampleSet::Normal, Hitsound::Normal, vec![1, 2, 3]), (SampleSet::Normal, Hitsound::Clap, vec![4, 5, 6])];
        let w2 = vec![(SampleSet::Normal, Hitsound::Normal, vec![1, 2, 3]), (SampleSet::Soft, Hitsound::Whistle, vec![10, 11])];
        assert_eq!(export_idx.allocate_export(&root, &[], &w1, MixFormat::default(), &prev).unwrap().0, 2);
        assert_eq!(export_idx.allocate_export(&root, &[], &w2, MixFormat::default(), &prev).unwrap().0, 2);
        // Conflicting normal-hitnormal bytes split to index 3.
        let w3 = vec![(SampleSet::Normal, Hitsound::Normal, vec![99])];
        assert_eq!(export_idx.allocate_export(&root, &[], &w3, MixFormat::default(), &prev).unwrap().0, 3);

        // Cross-difficulty seeding: Diff 2 sees Diff 1's staged index 2 and reuses it without duplicating.
        let mut diff2 = IndexedMixes::from_expected_file(BTreeSet::from([2]), &empty, 2, BTreeMap::new());
        diff2.seed_planned_roles(&[
            (2, SampleSet::Normal, Hitsound::Normal, "wav".to_string(), vec![1, 2, 3]),
            (2, SampleSet::Normal, Hitsound::Clap, "wav".to_string(), vec![4, 5, 6]),
        ]);
        let same_as_diff1 = vec![(SampleSet::Normal, Hitsound::Normal, "wav".to_string(), vec![1, 2, 3])];
        assert_eq!(diff2.allocate_roles_packed(&root, &[], &folder, &same_as_diff1, &BTreeSet::new(), false).unwrap(), (2, false, vec![]));
        let disjoint_on_diff2 = vec![(SampleSet::Soft, Hitsound::Finish, "wav".to_string(), vec![42])];
        assert_eq!(diff2.allocate_roles_packed(&root, &[], &folder, &disjoint_on_diff2, &BTreeSet::new(), false).unwrap(), (2, false, vec![0]));
    }

    #[test]
    fn allocate_roles_packed_rejects_on_disk_reuse_shadowed_by_ogg_or_gameplay_and_handles_empty_files() {
        let scratch = dawsu_test_support::Scratch::new("mix-index-reuse-guards");
        let root = scratch.path("mapset");
        fs::create_dir_all(root.join("Gameplay")).unwrap();
        fs::write(root.join("soft-hitwhistle2.wav"), b"WHISTLE").unwrap();
        fs::write(root.join("soft-hitclap2.ogg"), b"OGGCLAP").unwrap();
        fs::write(root.join("soft-hitwhistle3.wav"), b"WHISTLE").unwrap();
        fs::write(root.join("Gameplay").join("soft-hitclap3.wav"), b"GAMEPLAYCLAP").unwrap();

        let empty = OsuFile::read(Vec::new()).file;
        let listing = vec![
            "soft-hitwhistle2.wav".to_string(),
            "soft-hitclap2.ogg".to_string(),
            "soft-hitwhistle3.wav".to_string(),
            "Gameplay/soft-hitclap3.wav".to_string(),
        ];
        let folder = FolderIndex::new(&listing);
        let mut indexes = IndexedMixes::from_expected_file(BTreeSet::from([2, 3]), &empty, 2, BTreeMap::new());
        indexes.extend_reuse([2, 3]);

        // Both on-disk indexes 2 (.ogg) and 3 (Gameplay/) shadow soft-hitclap -> must reserve index 4.
        let files = vec![(SampleSet::Soft, Hitsound::Whistle, "wav".to_string(), b"WHISTLE".to_vec())];
        let skin = BTreeSet::from([(SampleSet::Soft, Hitsound::Clap)]);
        assert_eq!(indexes.allocate_roles_packed(&root, &listing, &folder, &files, &skin, true).unwrap(), (4, false, vec![0]));

        // Empty files on clean indexes reserves index >= 2 with zero files staged and shares on repeat.
        let mut fresh = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, BTreeMap::new());
        let empty_folder = FolderIndex::new(&[]);
        assert_eq!(fresh.allocate_roles_packed(&root, &[], &empty_folder, &[], &BTreeSet::new(), true).unwrap(), (2, false, vec![]));
        assert_eq!(fresh.allocate_roles_packed(&root, &[], &empty_folder, &[], &BTreeSet::new(), true).unwrap(), (2, false, vec![]));
    }
}
