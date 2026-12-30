//! Restores editable gains after a Save that encoded them in native fields or a mix.
use super::{Document, sample_path};
use crate::{
    mixes::StagedMix,
    pending::{Pending, listing},
    project::{lane_identity, lane_key},
};
use dawsu_foundation::{SampleIdentity, digest::sha256_hex};
use dawsu_hitsounding::{Decompiled, Hitsounds, Moment, MomentId, Place, decompile};
use dawsu_osu_format::{LineId, OsuFile};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

pub(crate) mod follow;
pub(crate) mod refresh;

pub(crate) const DOWNGRADE_WARNING: &str = "This project keeps separate hits within one millisecond. Older builds cannot read it. Use a copy if you downgrade.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Revision {
    pub(super) map_digest: String,
    moments: Vec<AuthoredMoment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) split_loose: Option<Vec<crate::project::ProjectHit>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) split_ownership: Option<crate::project::HsCircleOwnership>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct AuthoredMoment {
    object: usize,
    node: Option<usize>,
    time_bits: u64,
    // Source precision only. time_bits still verifies the actual decoded circle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authored_time_bits: Option<u64>,
    default_volume: i32,
    sources: Vec<Voice>,
    output: Vec<Voice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    source_moments: Vec<SourceMoment>,
}

impl AuthoredMoment {
    /// Whether the hit plays the `recorded` sounds `now`. One it plays from its own file, not
    /// through a mix, may have new audio under the same name: it is still the hit the mapper drew.
    /// So may a default sound, also in a mix, which stays as it was rendered.
    fn same_sounds(&self, now: &[Voice], recorded: &[Voice], new: &MayBeNew) -> bool {
        let same = |a: &Voice, b: &Voice| (&a.lane, a.volume, &a.digest) == (&b.lane, b.volume, &b.digest);
        let unmixed = |voice: &Voice| [&self.sources, &self.output].iter().all(|voices| voices.iter().any(|v| same(v, voice)));
        same_voices(now, recorded, new, |now, then| new.files.contains(&then.lane) && unmixed(then) && now.same_hit(then))
    }
}

/// Which recorded sounds may have other audio now.
struct MayBeNew {
    /// The lanes that play a file of the map that is there.
    files: std::collections::BTreeSet<String>,
    /// Another computer, or another default sounds folder, has other default sounds.
    defaults: bool,
}

fn same_voices(now: &[Voice], recorded: &[Voice], new: &MayBeNew, replaced: impl Fn(&Voice, &Voice) -> bool) -> bool {
    let same = |now: &Voice, then: &Voice| now.same_hit(then) && (now.digest == then.digest || new.defaults && now.skin && then.is_default());
    now.len() == recorded.len() && now.iter().zip(recorded).all(|(now, then)| same(now, then) || replaced(now, then))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SourceMoment {
    time_bits: u64,
    default_volume: i32,
    voices: Vec<Voice>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Voice {
    pub(crate) lane: String,
    volume: i32,
    pub(crate) digest: String,
    /// It played the default sound, not a file of the map. Older builds ignore the field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    skin: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    strike: Option<dawsu_hitsounding::model::DrumStrike>,
}

impl Voice {
    /// The same hit, whatever audio it plays.
    fn same_hit(&self, other: &Voice) -> bool {
        (&self.lane, self.volume, &self.strike) == (&other.lane, other.volume, &other.strike)
    }

    /// A record from before `skin` says it only for index 0, which never plays a file of the map.
    fn is_default(&self) -> bool {
        self.skin || self.lane.starts_with("Skin|")
    }
}

/// Says which of the sounds a hit was layered from, `then`, is another one or gone `now`.
fn changed_sample(now: &[Voice], then: &[Voice], time: f64) -> String {
    let changed = then.iter().find(|then| !now.iter().any(|now| (&now.lane, &now.digest) == (&then.lane, &then.digest)));
    let name = changed.map_or("", |voice| voice.lane.split_once('|').map_or(&*voice.lane, |(_, name)| name));
    format!("An original sample changed: {name}, played at {}", dawsu_sound_sets::links::clock(time))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Recovery {
    current: Option<Revision>,
    pending: Option<Revision>,
    before: Option<String>,
    /// Only present between staging and committing a rule edit. A clear is an explicit empty set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) staged_rules: Option<crate::project::choke::Staged>,
    /// The record of the opened map when osu! saved it since, made out of `current`. It is never
    /// stored: `current` stays until the next Save.
    #[serde(skip)]
    followed: Option<Revision>,
    /// Hits of `current` could not follow.
    #[serde(skip)]
    left_behind: bool,
}

impl Revision {
    pub(super) fn split(&self) -> bool {
        self.moments.iter().any(|m| !m.source_moments.is_empty())
    }
}

impl Recovery {
    pub(crate) fn resolve_rules(&mut self, map: &Path, rules: &mut dawsu_hitsounding::choke::Rules) -> Result<(), String> {
        let Some(staged) = self.staged_rules.take() else { return Ok(()) };
        let (Some(before), Some(after)) = (&self.before, &self.pending) else { return Err("Incomplete staged sample stop rules.".into()) };
        let digest = crate::document::sample_digest(map)?;
        // An unchanged map can commit the new editor state only with the session write.
        if &digest != before {
            if digest != after.map_digest {
                return Err("The difficulty changed during a Save of sample stop rules.".into());
            }
            *rules = staged.0;
        }
        Ok(())
    }

    pub(super) fn split_for(&self, bytes: &[u8]) -> bool {
        self.has_collisions() && self.for_digest(&sha256_hex(bytes)).is_some_and(Revision::split)
    }

    pub(super) fn split_loose(&self, bytes: &[u8]) -> Option<&[crate::project::ProjectHit]> {
        self.for_digest(&sha256_hex(bytes))?.split_loose.as_deref()
    }

    pub(crate) fn has_collisions(&self) -> bool {
        self.current.iter().chain(&self.pending).any(Revision::split)
    }

    /// Only attribute a mix to sources recorded for this exact map revision.
    pub(crate) fn layers(&self, digest: &str) -> impl Iterator<Item = (f64, f64, &Voice, &[Voice])> {
        self.for_digest(digest).into_iter().flat_map(|revision| &revision.moments).flat_map(|moment| {
            let rendered = f64::from_bits(moment.time_bits);
            let authored = f64::from_bits(moment.authored_time_bits.unwrap_or(moment.time_bits));
            let flat = moment.sources.iter().map(move |voice| (authored, voice));
            let split = moment.source_moments.iter().flat_map(|group| group.voices.iter().map(move |voice| (f64::from_bits(group.time_bits), voice)));
            flat.chain(split)
                .filter(move |(_, v)| !v.skin && !moment.output.iter().any(|out| out.digest == v.digest))
                .map(move |(time, voice)| (rendered, time, voice, moment.output.as_slice()))
        })
    }

    fn for_digest(&self, digest: &str) -> Option<&Revision> {
        self.stored(digest).or_else(|| self.followed.as_ref().filter(|revision| revision.map_digest == digest))
    }

    fn stored(&self, digest: &str) -> Option<&Revision> {
        self.pending
            .as_ref()
            .filter(|revision| revision.map_digest == digest && self.before.as_deref() != Some(digest))
            .or_else(|| self.current.as_ref().filter(|revision| revision.map_digest == digest))
    }

    /// True when `revision` is already stored for `bytes`, so writing it again changes nothing.
    pub(super) fn is_current(&self, bytes: &[u8], revision: &Revision) -> bool {
        self.stored(&sha256_hex(bytes)) == Some(revision)
    }

    /// True when Save must store a record for `bytes`, even an empty one: it takes the place of
    /// hits stored for this map or for an earlier version of it.
    pub(super) fn is_replaced_by_a_save_of(&self, bytes: &[u8]) -> bool {
        self.has_authored_for(bytes) || self.is_elsewhere(&sha256_hex(bytes))
    }

    pub(super) fn has_authored_for(&self, bytes: &[u8]) -> bool {
        self.for_digest(&sha256_hex(bytes)).is_some_and(|revision| !revision.moments.is_empty())
    }

    // A verified reopen makes the editable sources the baseline, so a later
    // Save can reuse the compiled mix without staging any WAV. Carry those
    // locations forward only for the matching map and unedited moments.
    pub(super) fn retained_mixes(&self, bytes: &[u8], hits: &Hitsounds) -> Locations {
        self.mixed_hits(bytes, hits).into_iter().filter_map(|(_, id)| location(hits.moment(id).place())).collect()
    }

    /// HS rebuilds a shared circle from its separate editor times even on an
    /// unchanged Save. Keep its verified mix, including the volume at which
    /// older versions played it. A new circle can use the same WAV at a
    /// different volume, so this choice must stay out of the mix cache.
    pub(super) fn keep_split_mixes(
        &self,
        input: &RevisionInput<'_>,
        mixes: &crate::mixes::MixFiles,
        target: &mut Hitsounds,
        problems: &mut Vec<dawsu_hitsounding::SaveProblem>,
    ) -> Result<(), String> {
        let Some((base, circles)) = input.hs_circles else { return Ok(()) };
        let Some(previous) = self.stored(&sha256_hex(input.file.original_bytes())) else { return Ok(()) };
        let Some(ownership) = &previous.split_ownership else { return Ok(()) };
        let owned = ownership.verified_lines(input.file);
        let objects = input.file.hit_objects();
        let groups = dawsu_hitsounding::hs::hs_groups(base, input.hits);
        let mut sources = Assets::new(input.root, input.pending, input.defaults, &[]);
        let mut outputs = Assets::new(input.root, input.pending, input.defaults, &[]);
        let by_place: std::collections::HashMap<_, _> = target.moments().iter().enumerate().map(|(i, m)| (m.place(), MomentId(i))).collect();
        let mut kept = BTreeMap::new();
        'groups: for saved in previous.moments.iter().filter(|s| !s.source_moments.is_empty()) {
            let Some(object) = objects.get(saved.object) else { continue };
            // A restored named layer can also carry gain compensation in the numbered WAV.
            // Rebuilding it with ordinary volume ratios on a later save would undo that gain.
            if !owned.contains(&object.line())
                || !saved
                    .source_moments
                    .iter()
                    .flat_map(|m| &m.voices)
                    .any(|voice| voice.skin || matches!(lane_identity(&voice.lane), Some(SampleIdentity::File(_))))
            {
                continue;
            }
            let time = dawsu_foundation::SongTime::from_ms(f64::from_bits(saved.time_bits));
            let at = dawsu_hitsounding::hs::hs_group_time(base, time);
            let (Some(&line), Some(members)) = (circles.get(&at), groups.get(&at)) else { continue };
            // A removed trigger leaves no variant in the new input to reveal the previous cut.
            if mixes.previous_cuts.contains_key(&line)
                || members.len() != saved.source_moments.len()
                || saved.output.is_empty()
                || saved.output.iter().any(|v| v.skin)
            {
                continue;
            }
            for (&id, old) in members.iter().zip(&saved.source_moments) {
                let hit = input.hits.moment(id);
                if hit.time().ms().to_bits() != old.time_bits || hit.volume() != old.default_volume || sources.voices(input.hits, hit)? != old.voices {
                    continue 'groups;
                }
            }
            let mut layers = Vec::new();
            for voice in &saved.output {
                let Some(lane) = lane_identity(&voice.lane) else { continue 'groups };
                if outputs.voice(target, &lane, voice.volume).as_ref().ok() != Some(voice) {
                    continue 'groups;
                }
                layers.push((lane, voice.volume));
            }
            kept.insert(line, (saved.output[0].volume, layers));
        }
        problems.retain(|problem| {
            let Place::Circle(circle) = problem.place else { return true };
            let Some((volume, layers)) = kept.remove(&circle.line()) else { return true };
            // An addition alone must still follow the current Silent hitnormals setting.
            let dawsu_hitsounding::ProblemKind::NeedsSampleMix(drawn) = &problem.kind else { return true };
            if !dawsu_hitsounding::compile::merge_roles(drawn).has_hitnormal() {
                return true;
            }
            let Some(&id) = by_place.get(&problem.place) else { return true };
            target.set_moment_state(id, volume, layers);
            false
        });
        Ok(())
    }

    pub(super) fn stage(&mut self, before: &[u8], after: Revision) {
        let digest = sha256_hex(before);
        if let Some(current) = self.for_digest(&digest) {
            self.current = Some(current.clone());
        }
        self.before = Some(digest);
        self.pending = Some(after);
        (self.followed, self.left_behind) = (None, false);
    }

    pub(super) fn promote(&mut self, written: &[u8]) {
        let digest = sha256_hex(written);
        if self.pending.as_ref().is_some_and(|pending| pending.map_digest == digest) {
            self.current = self.pending.take();
            self.staged_rules = None;
            self.before = None;
        }
    }
}

pub(super) fn location(place: Place) -> Option<(LineId, Option<usize>)> {
    match place {
        Place::Circle(id) | Place::SpinnerEnd(id) => Some((id.line(), None)),
        Place::SliderNode { object, node } => Some((object.line(), Some(node))),
        Place::NoObject => None,
    }
}

struct Assets<'a> {
    root: &'a Path,
    pending: &'a Pending,
    defaults: &'a Path,
    default_files: Vec<String>,
    staged: &'a [StagedMix],
    digests: BTreeMap<SampleIdentity, String>,
}

impl<'a> Assets<'a> {
    fn new(root: &'a Path, pending: &'a Pending, defaults: &'a Path, staged: &'a [StagedMix]) -> Self {
        Self { root, pending, defaults, default_files: crate::pending::sample_folder(defaults), staged, digests: BTreeMap::new() }
    }

    fn voice(&mut self, hits: &Hitsounds, sample: &SampleIdentity, volume: i32) -> Result<Voice, String> {
        let digest = if let Some(digest) = self.digests.get(sample) {
            digest.clone()
        } else {
            let lane = hits.lane(sample).ok_or("Missing sample lane in gain recovery")?;
            let digest = if let dawsu_hitsounding::LaneSource::File(name) = &lane.source
                && let Some(staged) = self.staged.iter().find(|mix| mix.path.file_name().is_some_and(|base| base == name.as_str()))
            {
                staged.digest()
            } else {
                let path = sample_path(lane, self.root, self.pending, self.defaults, &self.default_files)?;
                sha256_hex(&fs::read(&path).map_err(|error| format!("Reading {}: {error}", path.display()))?)
            };
            self.digests.insert(sample.clone(), digest.clone());
            digest
        };
        let skin = hits.lane(sample).is_some_and(|lane| lane.source == dawsu_hitsounding::LaneSource::Skin);
        Ok(Voice { lane: lane_key(sample), volume, digest, skin, strike: None })
    }

    fn voices(&mut self, hits: &Hitsounds, moment: &Moment) -> Result<Vec<Voice>, String> {
        moment
            .hits()
            .map(|sample| {
                let mut voice = self.voice(hits, sample, moment.hit_volume(sample))?;
                voice.strike = moment.strike(sample).cloned();
                Ok(voice)
            })
            .collect()
    }
}

pub(super) type Locations = std::collections::BTreeSet<(LineId, Option<usize>)>;

/// The hits drawn without a hitnormal that have an object.
pub(super) fn drawn_alone(hits: &Hitsounds) -> Locations {
    let alone = |moment: &&Moment| dawsu_hitsounding::index_packing::only_additions(moment.hits());
    hits.moments().iter().filter(alone).filter_map(|moment| location(moment.place())).collect()
}

pub(super) type Remapped = BTreeMap<(LineId, Option<usize>), u64>;

pub(super) struct Captured {
    voices: BTreeMap<(LineId, Option<usize>), (i32, Vec<Voice>)>,
    groups: BTreeMap<(LineId, Option<usize>), Vec<SourceMoment>>,
    mixed: Locations,
    remapped: Remapped,
}

pub(super) struct RevisionInput<'a> {
    pub hits: &'a Hitsounds,
    pub file: &'a OsuFile,
    pub root: &'a Path,
    pub pending: &'a Pending,
    pub defaults: &'a Path,
    pub staged: &'a [StagedMix],
    pub hs_circles: Option<(&'a OsuFile, &'a BTreeMap<i64, LineId>)>,
}

impl Captured {
    /// Keep authored voices when the map cannot represent their volumes or
    /// individual samples. This includes ordinary lanes and sound sets.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn read(hits: &Hitsounds, root: &Path, pending: &Pending, defaults: &Path, mixed: &Locations) -> Result<Self, String> {
        Self::read_with_hs(hits, root, pending, defaults, mixed, None, &Remapped::new())
    }

    /// Native `.osu` encodes any uniform-volume moment cleanly regardless of `moment.volume()`,
    /// so gain recovery is only needed when hits in the same moment play at differing volumes.
    fn has_differing_hit_volumes(moment: &dawsu_hitsounding::Moment) -> bool {
        let mut vols = moment.hits().map(|lane| moment.hit_volume(lane));
        vols.next().is_some_and(|first| vols.any(|v| v != first))
    }

    /// Aggregates `(lane -> hit_volume)` across all non-empty moments in an HS group, returning
    /// `None` if any lane appears more than once (a reopened circle cannot hold duplicate lanes).
    fn hs_group_gains(hits: &Hitsounds, group_indices: &[usize]) -> Option<BTreeMap<SampleIdentity, i32>> {
        let mut grouped = BTreeMap::new();
        for &idx in group_indices {
            let moment = hits.moment(MomentId(idx));
            for lane in moment.hits() {
                if grouped.insert(lane.clone(), moment.hit_volume(lane)).is_some() {
                    return None;
                }
            }
        }
        (!grouped.is_empty()).then_some(grouped)
    }

    fn hs_group_has_differing(hits: &Hitsounds, group_indices: &[usize]) -> bool {
        group_indices.iter().any(|&idx| Self::has_differing_hit_volumes(hits.moment(MomentId(idx))))
    }

    /// Checks before compile whether HS-mode `Place::NoObject` groups would require gain recovery
    /// so projectless Saves refuse early instead of panicking during `PreparedSave::apply`.
    pub(super) fn needs_hs_no_object_recovery(hits: &Hitsounds, base: &OsuFile) -> bool {
        let mut groups: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
        for (i, moment) in hits.moments().iter().enumerate() {
            if moment.place() == Place::NoObject && moment.hits().next().is_some() {
                let time = dawsu_hitsounding::hs::hs_group_time(base, moment.time());
                groups.entry(time).or_default().push(i);
            }
        }
        groups.into_values().any(|indices| Self::hs_group_has_differing(hits, &indices) && Self::hs_group_gains(hits, &indices).is_some())
    }

    /// Only editor-owned HS circles can substitute the authored voices for the
    /// decoded ones. An addition alone may decode with an implicit normal, and
    /// uniform layers can be rendered under a different shared sample index.
    pub(super) fn remapped_circles(
        input: &RevisionInput<'_>,
        owned: &std::collections::BTreeSet<LineId>,
        files: &[String],
        cancel: &dyn Fn() -> bool,
    ) -> Result<Remapped, String> {
        let Some((base, circles)) = input.hs_circles else { return Ok(Remapped::new()) };
        let Decompiled::Done(decoded) = decompile(input.file, files, cancel, &mut |_, _| {}) else {
            return Err("Could not verify HS circle samples".into());
        };
        let mut groups = BTreeMap::<LineId, Vec<usize>>::new();
        for (i, moment) in input.hits.moments().iter().enumerate() {
            let line = match moment.place() {
                Place::Circle(id) => id.line(),
                Place::NoObject => {
                    let Some(&line) = circles.get(&dawsu_hitsounding::hs::hs_group_time(base, moment.time())) else { continue };
                    line
                }
                _ => continue,
            };
            if owned.contains(&line) && moment.hits().next().is_some() {
                groups.entry(line).or_default().push(i);
            }
        }
        let mut changed = Remapped::new();
        for moment in decoded.moments() {
            if let Place::Circle(id) = moment.place()
                && let Some(indices) = groups.get(&id.line())
                // A single record cannot represent separate editor times that
                // rounded onto one circle. Leave their existing mix handling intact.
                && indices.len() == 1
            {
                let authored = input.hits.moment(MomentId(indices[0]));
                if authored.time() != moment.time()
                    || !authored.hits().map(|lane| (lane, authored.hit_volume(lane))).eq(moment.hits().map(|lane| (lane, moment.hit_volume(lane))))
                {
                    changed.insert((id.line(), None), authored.time().ms().to_bits());
                }
            }
        }
        Ok(changed)
    }

    pub(super) fn read_with_hs(
        hits: &Hitsounds,
        root: &Path,
        pending: &Pending,
        defaults: &Path,
        mixed: &Locations,
        hs_circles: Option<(&OsuFile, &BTreeMap<i64, LineId>)>,
        remapped: &Remapped,
    ) -> Result<Self, String> {
        let mut assets = Assets::new(root, pending, defaults, &[]);
        let mut voices = BTreeMap::new();
        let mut no_object_groups: BTreeMap<(LineId, Option<usize>), Vec<usize>> = BTreeMap::new();
        // A single authored addition can also have two outputs, including its silent hitnormal.
        for (i, moment) in hits.moments().iter().enumerate() {
            if let Some(location) = location(moment.place()) {
                if moment.has_strikes()
                    || remapped.contains_key(&location)
                    || Self::has_differing_hit_volumes(moment)
                    || mixed.contains(&location) && moment.hits().next().is_some()
                {
                    voices.insert(location, (moment.volume(), assets.voices(hits, moment)?));
                }
            } else if let Some((base, circles)) = hs_circles
                && moment.hits().next().is_some()
                && let Some(line) = circles.get(&dawsu_hitsounding::hs::hs_group_time(base, moment.time()))
            {
                no_object_groups.entry((*line, None)).or_default().push(i);
            }
        }
        let mut groups = BTreeMap::new();
        for (location, group_indices) in no_object_groups {
            if group_indices.windows(2).any(|pair| hits.moment(MomentId(pair[0])).time() != hits.moment(MomentId(pair[1])).time()) {
                let mut sources = Vec::new();
                for i in group_indices {
                    let moment = hits.moment(MomentId(i));
                    sources.push(SourceMoment {
                        time_bits: moment.time().ms().to_bits(),
                        default_volume: moment.volume(),
                        voices: assets.voices(hits, moment)?,
                    });
                }
                if sources.iter().map(|s| s.time_bits).collect::<std::collections::BTreeSet<_>>().len() != sources.len() {
                    return Err("Separate repeated hits at the exact same time before saving this group.".into());
                }
                voices.insert(location, (sources[0].default_volume, Vec::new()));
                groups.insert(location, sources);
                continue;
            }
            // A single reopened Circle moment cannot hold duplicate lanes cleanly.
            let Some(grouped) = Self::hs_group_gains(hits, &group_indices) else {
                continue;
            };
            let has_differing = Self::hs_group_has_differing(hits, &group_indices);
            let mixed_sources = mixed.contains(&location) && !grouped.is_empty();
            if remapped.contains_key(&location) || has_differing || mixed_sources || group_indices.iter().any(|&i| hits.moment(MomentId(i)).has_strikes()) {
                let default_volume =
                    if group_indices.len() == 1 { hits.moment(MomentId(group_indices[0])).volume() } else { grouped.values().copied().max().unwrap_or(100) };
                let group_voices = grouped
                    .into_iter()
                    .map(|(sample, volume)| {
                        let mut voice = assets.voice(hits, &sample, volume)?;
                        voice.strike = group_indices.iter().find_map(|&i| hits.moment(MomentId(i)).strike(&sample)).cloned();
                        Ok(voice)
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                voices.insert(location, (default_volume, group_voices));
            }
        }
        Ok(Self { voices, groups, mixed: mixed.clone(), remapped: remapped.clone() })
    }

    pub(super) fn needs_recovery(&self) -> bool {
        !self.voices.is_empty()
    }

    pub(super) fn revision(
        self,
        input: &RevisionInput<'_>,
        cancel: &dyn Fn() -> bool,
        audio: &mut BTreeMap<std::path::PathBuf, String>,
    ) -> Result<Revision, String> {
        let RevisionInput { hits, file, root, pending, defaults, staged, hs_circles } = *input;
        let map_digest = sha256_hex(&file.to_bytes());
        if self.voices.is_empty() {
            return Ok(Revision { map_digest, split_ownership: None, split_loose: None, moments: Vec::new() });
        }
        // Re-fingerprint source assets after mixing so a stale input cannot certify a saved mix.
        let checked = Self::read_with_hs(hits, root, pending, defaults, &self.mixed, hs_circles, &self.remapped)?;
        if self.voices != checked.voices || self.groups != checked.groups {
            return Err("A source sample changed while preparing gain recovery".into());
        }
        let mut listing = listing(root, pending)?;
        listing.extend(staged.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)));
        let Decompiled::Done(decoded) = decompile(file, &listing, cancel, &mut |_, _| {}) else {
            return Err("Could not verify the output for gain recovery".into());
        };
        let ordinal: BTreeMap<_, _> = file.hit_objects().iter().enumerate().map(|(i, object)| (object.line(), i)).collect();
        let mut assets = Assets::new(root, pending, defaults, staged);
        let mut moments = Vec::with_capacity(self.voices.len());
        for moment in decoded.moments() {
            let Some((object, node)) = location(moment.place()) else { continue };
            let Some((default_volume, sources)) = self.voices.get(&(object, node)) else { continue };
            if cancel() {
                return Err("Save cancelled".into());
            }
            let authored_time_bits = self.remapped.get(&(object, node)).copied().filter(|bits| *bits != moment.time().ms().to_bits());
            let source_moments = self.groups.get(&(object, node)).cloned().unwrap_or_default();
            let object = *ordinal.get(&object).ok_or("Saved hit has no object ordinal")?;
            let output = assets.voices(&decoded, moment)?;
            if !source_moments.is_empty() {
                for (model, voice) in source_moments.iter().flat_map(|group| &group.voices).map(|v| (hits, v)).chain(output.iter().map(|v| (&decoded, v))) {
                    let sample = lane_identity(&voice.lane).ok_or("Unknown source lane")?;
                    let lane = model.lane(&sample).ok_or("Missing source lane")?;
                    let path = if let dawsu_hitsounding::LaneSource::File(name) = &lane.source
                        && let Some(mix) =
                            staged.iter().find(|mix| mix.path.file_name().is_some_and(|file| file == name.as_str()) && mix.digest() == voice.digest)
                    {
                        mix.path.clone()
                    } else {
                        sample_path(lane, root, pending, defaults, &assets.default_files)?
                    };
                    if audio.insert(path, voice.digest.clone()).is_some_and(|prior| prior != voice.digest) {
                        return Err("Two source versions require the same audio file".into());
                    }
                }
            }
            moments.push(AuthoredMoment {
                object,
                node,
                time_bits: moment.time().ms().to_bits(),
                authored_time_bits,
                default_volume: *default_volume,
                sources: sources.clone(),
                source_moments,
                output,
            });
        }
        if moments.len() != self.voices.len() {
            return Err("Some edited gains have no matching output moment".into());
        }
        Ok(Revision { map_digest, split_ownership: None, split_loose: None, moments })
    }
}

/// The moments of `file` that play one of the mixes this Save renders (`staged`).
/// Pending files the Save writes are not mixes, so `staged` holds only the mixes.
pub(super) fn mixed_locations(file: &OsuFile, root: &Path, pending: &Pending, staged: &[StagedMix], cancel: &dyn Fn() -> bool) -> Result<Locations, String> {
    let names: Vec<String> = staged.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
    if names.is_empty() {
        return Ok(Locations::new());
    }
    let mut listing = listing(root, pending)?;
    listing.extend(names.iter().cloned());
    let Decompiled::Done(decoded) = decompile(file, &listing, cancel, &mut |_, _| {}) else {
        return Err("Could not read back the written difficulty".into());
    };
    // Save's merged files are numbered samples, so a hit plays one when its lane reads that file.
    let plays_staged = |lane: &SampleIdentity| match lane {
        SampleIdentity::File(name) => names.contains(name),
        _ => decoded.lane(lane).is_some_and(|lane| matches!(&lane.source, dawsu_hitsounding::LaneSource::File(name) if names.contains(name))),
    };
    Ok(decoded.moments().iter().filter(|moment| moment.hits().any(plays_staged)).filter_map(|moment| location(moment.place())).collect())
}

pub(super) fn restore(document: &mut Document, recovery: &Recovery, defaults: &Path) -> Result<(), String> {
    let digest = sha256_hex(document.file.original_bytes());
    let revision = match recovery.for_digest(&digest) {
        Some(revision) => revision,
        None if recovery.current.iter().chain(recovery.pending.iter()).any(|r| !r.moments.is_empty()) => {
            return Err("The difficulty changed outside dawsu!".into());
        }
        None => return Ok(()),
    };
    if revision.moments.is_empty() {
        return Ok(());
    }
    let objects = document.file.hit_objects();
    let root = document.path.parent().ok_or("Missing mapset folder")?;
    let original = document.composer.hitsounds();
    // Only a file that is there can be a new version. After an interrupted save, which leaves a
    // pending record, new audio can belong to hits this record does not have.
    let settled = recovery.pending.is_none();
    let files = original
        .lanes()
        .iter()
        .filter(|lane| settled && matches!(lane.source, dawsu_hitsounding::LaneSource::File(_)))
        .map(|lane| lane_key(&lane.identity))
        .collect();
    let new = MayBeNew { files, defaults: settled };
    let by_location: BTreeMap<_, _> =
        original.moments().iter().enumerate().filter_map(|(index, moment)| Some((location(moment.place())?, MomentId(index)))).collect();
    let mut restored = original.clone();
    let mut output_assets = Assets::new(root, &document.pending, defaults, &[]);
    let mut source_assets = Assets::new(root, &document.pending, defaults, &[]);

    let mut seen = std::collections::BTreeSet::new();
    if revision.split() != revision.split_loose.is_some() || revision.split() != revision.split_ownership.is_some() {
        return Err("Incomplete combined hit recovery record".into());
    }
    let split = revision.split_ownership.as_ref().map(|o| o.verified_lines(&document.file)).unwrap_or_default();
    for saved in &revision.moments {
        if !seen.insert((saved.object, saved.node)) {
            return Err("Duplicate recovery location".into());
        }
        let object = objects.get(saved.object).ok_or("Saved hit object is missing")?;
        let id = *by_location.get(&(object.line(), saved.node)).ok_or("Saved hit point is missing")?;
        let moment = original.moment(id);
        let output = output_assets.voices(original, moment)?;
        if moment.time().ms().to_bits() != saved.time_bits || !saved.same_sounds(&output, &saved.output, &new) {
            if let Some(source) = saved.sources.iter().find(|source| output.iter().any(|played| played.lane == source.lane && played.digest != source.digest)) {
                return Err(changed_sample(&output, std::slice::from_ref(source), moment.time().ms()));
            }
            return Err("A rendered sample or its hit point changed".into());
        }
        if !saved.source_moments.is_empty() {
            if !saved.sources.is_empty()
                || saved.authored_time_bits.is_some()
                || !matches!(moment.place(), Place::Circle(_))
                || !saved.source_moments.windows(2).any(|w| w[0].time_bits != w[1].time_bits)
            {
                return Err("Ambiguous source moments".into());
            }
            // Keep the original object index for autosave and the other recovery records.
            // HS compile removes the empty owned circle and writes the loose group once.
            restored.restore_moment_hits(id, moment.volume(), []);
            if !split.contains(&object.line()) {
                return Err("Missing verified ownership for a source group".into());
            }
            let mut keys = std::collections::BTreeSet::new();
            for group in &saved.source_moments {
                if !keys.insert(group.time_bits) {
                    return Err("Ambiguous repeated source time".into());
                }
                let time = dawsu_foundation::SongTime::from_ms(f64::from_bits(group.time_bits));
                if !time.ms().is_finite()
                    || (time.ms() - moment.time().ms()).abs() > 0.5
                    || dawsu_hitsounding::hs::hs_group_time(&document.file, time) != dawsu_hitsounding::hs::hs_group_time(&document.file, moment.time())
                    || group.voices.is_empty()
                    || !(0..=100).contains(&group.default_volume)
                {
                    return Err("Invalid source moment for this circle".into());
                }
                let loose = restored.add_moment(time, group.default_volume);
                let sources = restore_voices(&mut restored, loose, group.default_volume, &group.voices, &mut source_assets)?;
                if !same_voices(&sources, &group.voices, &new, |_, _| false) {
                    return Err(changed_sample(&sources, &group.voices, time.ms()));
                }
            }
            continue;
        }
        if let Some(bits) = saved.authored_time_bits {
            let time = dawsu_foundation::SongTime::from_ms(f64::from_bits(bits));
            if !restored.restore_hs_circle_time(id, time, &document.file) {
                return Err("Saved time does not match the HS circle".into());
            }
        }
        let sources = restore_voices(&mut restored, id, saved.default_volume, &saved.sources, &mut source_assets)?;
        // The compiler starts with the actual .osu, whose hit may still point to a cut.
        // Leave that baseline in place so removing a rule or its final trigger writes the
        // full sample again even when nobody edited this particular hit.
        if restored
            .moment(id)
            .hits()
            .any(|lane| matches!(restored.lane(lane).map(|l| l.plays_as()), Some(SampleIdentity::File(name)) if restored.choke_rules().contains_key(&name)))
        {
            restored.compare_with(id, moment);
        }
        if !saved.same_sounds(&sources, &saved.sources, &new) {
            return Err(changed_sample(&sources, &saved.sources, moment.time().ms()));
        }
    }
    if revision.split() {
        document.owned_hs_circles.extend(split);
    }
    // Keep these available in the file browser and Setup. Unassigned output
    // voices should not become instruments just because osu! played a mix.
    document.recovered_outputs = revision
        .moments
        .iter()
        .flat_map(|m| m.output.iter().filter(|v| !m.sources.iter().chain(m.source_moments.iter().flat_map(|group| &group.voices)).any(|s| s.lane == v.lane)))
        .filter_map(|v| lane_identity(&v.lane))
        .collect();
    document.composer.history.update_external(|hits| *hits = restored.clone());
    document.composer.lanes = restored.lanes().iter().map(|lane| lane.identity.clone()).collect();
    Ok(())
}

/// Puts `voices` back on the moment and reads them as they play now.
fn restore_voices(restored: &mut Hitsounds, id: MomentId, volume: i32, voices: &[Voice], assets: &mut Assets<'_>) -> Result<Vec<Voice>, String> {
    let sources = voices
        .iter()
        .map(|voice| {
            let lane = lane_identity(&voice.lane).ok_or("Invalid stored sample identity")?;
            Ok((lane, voice.volume))
        })
        .collect::<Result<Vec<_>, String>>()?;
    restored.restore_moment_hits(id, volume, sources);
    for voice in voices {
        if let Some(strike) = &voice.strike
            && !restored.set_strike(id, &lane_identity(&voice.lane).ok_or("Invalid drum lane")?, strike.clone())
        {
            return Err("Invalid recorded drum hit".into());
        }
    }
    assets.voices(restored, restored.moment(id))
}
