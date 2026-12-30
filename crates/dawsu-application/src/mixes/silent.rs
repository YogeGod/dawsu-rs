//! Choose the implicit hitnormal without changing any other difficulty's playback.
use super::{Assets, MixFiles, RoleMerges, StagedMix, name_is_reserved, replace_moment_with_volume, sample_path};
use crate::STANDARD_SILENT_WAV;
use crate::sample_checks::is_blank_wav;
use crate::silent_switch::{SilentHitnormals, own_file};
use dawsu_export::mix_index::{IndexedMixes, timing_set as resolve_timing_set};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::compile::{MixReason, merge_roles, mix_reason};
use dawsu_hitsounding::index_packing::only_additions;
use dawsu_hitsounding::{Hitsounds, LaneSource, MomentId, Place, rules};
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeSet, HashSet};

static OFF: SilentHitnormals = SilentHitnormals::Off;
static ALL: SilentHitnormals = SilentHitnormals::All;

/// Which hits of one written difficulty get a blank hitnormal.
#[derive(Clone, Copy)]
pub(crate) enum Rule<'a> {
    /// By the sounds of the hit.
    Sounds(&'a SilentHitnormals),
    /// These, as Copy found them: its hits can play under other sets and numbers than drawn.
    Places(&'a HashSet<Place>),
}

#[derive(Clone, Copy)]
pub(crate) struct Silence<'a> {
    pub(crate) rule: Rule<'a>,
    /// Hitnormals that the other difficulties of the same write will play: no blank may replace one.
    pub(crate) others: &'a [SampleIdentity],
}

impl<'a> Silence<'a> {
    pub(crate) fn by_sounds(silent: &'a SilentHitnormals) -> Self {
        Self { rule: Rule::Sounds(silent), others: &[] }
    }

    /// Whether the hit at `place` with these sounds plays without a hitnormal.
    pub(super) fn silences(&self, source: &Hitsounds, place: Place, layers: &[(SampleIdentity, i32)]) -> bool {
        let sounds = || layers.iter().map(|(lane, _)| lane);
        match self.rule {
            Rule::Sounds(silent) => silent.silences(source, sounds()),
            Rule::Places(places) => places.contains(&place) && only_additions(sounds()),
        }
    }
}

impl Default for Silence<'_> {
    fn default() -> Self {
        Self::by_sounds(&OFF)
    }
}

/// `None` is the switch off; else it is on, with [`Silence::others`].
impl<'a> From<Option<&'a [SampleIdentity]>> for Silence<'a> {
    fn from(others: Option<&'a [SampleIdentity]>) -> Self {
        others.map_or_else(Self::default, |others| Self { others, ..Self::by_sounds(&ALL) })
    }
}

/// The set, name and bytes of a blank hitnormal.
pub(super) type Blank = (SampleSet, String, Vec<u8>);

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
        reserved.extend(crate::pending::shared::saved_kit_names(assets.root, assets.pending.ledger().as_ref(), assets.folder_files)?.into_keys());
        reserved.extend(assets.pending.active_kit.iter().cloned());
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

    /// The object keeps its own set, so that it gets its hitnormal back when Silent hitnormals goes
    /// off. Another set stands in for it only when that name is in use, always the same one.
    /// `heard`: hitnormals that hits mixed before this one play.
    pub(super) fn choose<'s>(
        &self,
        assets: &Assets,
        staged: impl Iterator<Item = &'s StagedMix> + Clone,
        heard: &BTreeSet<SampleIdentity>,
        index: u32,
        object: SampleSet,
    ) -> Option<Blank> {
        [object, SampleSet::Soft, SampleSet::Normal, SampleSet::Drum].into_iter().find_map(|set| self.of_set(assets, staged.clone(), heard, index, set))
    }

    /// The blank there already, or a new one when nothing plays that name.
    fn of_set<'s>(
        &self,
        assets: &Assets,
        mut staged: impl Iterator<Item = &'s StagedMix>,
        heard: &BTreeSet<SampleIdentity>,
        index: u32,
        set: SampleSet,
    ) -> Option<Blank> {
        let name = rules::sample_file_name(set, Sound::Hit(Hitsound::Normal), CustomIndex::new(index))?;
        let stem = name.strip_suffix(".wav")?;
        if self.pending.contains(stem) || name_is_reserved(&name, &self.pending) || self.existing.contains(stem) {
            return None;
        }
        if let Some(m) = staged.find(|m| m.path.file_stem().is_some_and(|s| s.to_str().is_some_and(|s| s.eq_ignore_ascii_case(stem)))) {
            // The name as it is on disk, also when it has capitals.
            return is_blank_wav(&m.wav).then(|| Some((set, m.path.file_name()?.to_str()?.to_owned(), m.wav.clone()))).flatten();
        }
        if self.existing.contains(&name) {
            let actual = assets.folder_files.iter().find(|n| n.eq_ignore_ascii_case(&name))?;
            // osu! may find another file for it first, such as one in the Gameplay folder.
            if rules::standard_plays(&assets.folder_index, set, Hitsound::Normal, index as i32).is_none_or(|played| played != *actual) {
                return None;
            }
            let path = crate::safe_child(assets.root, actual).ok()?;
            std::fs::metadata(&path).ok().filter(|m| m.len() == 44)?;
            return std::fs::read(path).ok().filter(|bytes| is_blank_wav(bytes)).map(|bytes| (set, actual.clone(), bytes));
        }
        let free = !self.reserved.contains("*")
            && !heard.contains(&hitnormal(set, index))
            && !self.reserved.contains(stem)
            && !name_is_reserved(&name, &self.reserved)
            && !name_is_reserved(&name, &self.existing)
            && rules::standard_plays_skin(&assets.folder_index, set, Hitsound::Normal, index as i32);
        free.then(|| (set, name, STANDARD_SILENT_WAV.to_vec()))
    }
}

fn hitnormal(set: SampleSet, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(index) }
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

/// Whether these sounds are the mapper's own additions of one set and index. They can keep their
/// files beside a blank hitnormal, so nothing is mixed.
pub(crate) fn needs_only_blank(source: &Hitsounds, layers: &[(SampleIdentity, i32)]) -> bool {
    merge_roles(layers).files.len() == layers.len()
        && matches!(mix_reason(layers), Some(MixReason::NoHitnormal))
        && layers.iter().all(|(lane, _)| own_file(source, lane))
}

impl MixFiles {
    /// Lets a moment with only the mapper's own additions of one set and index keep their files,
    /// beside a blank hitnormal at that index. False when no set there is free for a blank.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn silence_with_blank(
        &mut self,
        roles: &mut RoleMerges<'_>,
        assets: &Assets,
        indexes: &mut IndexedMixes,
        target: &mut Hitsounds,
        moment: MomentId,
        place: Place,
        layers: &[(SampleIdentity, i32)],
        file: &OsuFile,
    ) -> Result<bool, String> {
        if !roles.silence.silences(assets.source, place, layers) || !needs_only_blank(assets.source, layers) {
            return Ok(false);
        }
        let merge = merge_roles(layers);
        let SampleIdentity::Standard { index, .. } = &layers[0].0 else { return Ok(false) };
        let object_normal = self.object_normal(roles, assets, target, moment, place, file, true)?;
        let Some((set, name, bytes)) = self.blank(roles, assets, target, index.get(), object_normal)? else { return Ok(false) };
        indexes.silence_index(index.get());
        if !self.staged.iter().chain(roles.already_staged).any(|m| m.path == assets.root.join(&name)) {
            self.staged.push(StagedMix::indexed_bytes(assets.root, &name, index.get(), bytes));
        }
        replace_moment_with_volume(target, moment, merge.hits(index.get(), set), layers[0].1);
        Ok(true)
    }

    /// The blank hitnormal for an object of `set` beside additions at `index`.
    fn blank(&self, roles: &mut RoleMerges<'_>, assets: &Assets, target: &Hitsounds, index: u32, set: SampleSet) -> Result<Option<Blank>, String> {
        if roles.blanks.is_none() {
            roles.blanks = Some(Blanks::read(assets, target, roles.silence.others, roles.already_staged)?);
        }
        Ok(roles.blanks.as_ref().and_then(|blanks| blanks.choose(assets, self.staged.iter().chain(roles.already_staged), &roles.heard, index, set)))
    }

    /// The hitnormal set of the moment's object, a hit of `file`. The problem moment kept its old
    /// line, so its hitnormal shows it. A sample file has no set: then it is the timing line's. So
    /// it is for a hit that is heard and has a blank of an earlier write, which can stand in for another set.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn object_normal(
        &self,
        roles: &mut RoleMerges<'_>,
        assets: &Assets,
        target: &Hitsounds,
        moment: MomentId,
        place: Place,
        file: &OsuFile,
        silent: bool,
    ) -> Result<SampleSet, String> {
        let own = target.moment(moment).hits().find_map(|lane| match lane {
            SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index } => Some((*set, index.get(), lane)),
            _ => None,
        });
        if let Some((set, _, lane)) = own
            && (silent || !*roles.blank_normals.entry(lane.clone()).or_insert_with(|| plays_blank(assets, target, lane)))
        {
            return Ok(set);
        }
        let line = resolve_timing_set(file, assets.folder_files, &mut roles.sections, place);
        match own {
            Some((set, index, _)) if set != line && self.blank(roles, assets, target, index, line)?.is_none_or(|(blank, ..)| blank != set) => Ok(set),
            _ => Ok(line),
        }
    }
}

fn plays_blank(assets: &Assets, target: &Hitsounds, lane: &SampleIdentity) -> bool {
    let Some(lane) = target.lane(lane).filter(|lane| matches!(lane.source, LaneSource::File(_))) else { return false };
    sample_path(lane, assets.root, assets.pending, assets.defaults, &assets.defaults_list)
        .is_ok_and(|path| std::fs::read(path).is_ok_and(|bytes| is_blank_wav(&bytes)))
}
