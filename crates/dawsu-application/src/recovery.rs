//! Working hits and lanes that can be reopened without compiling or writing the difficulty.

mod capture;
mod keysounds;
mod listed;
mod offers;
mod read;
#[cfg(test)]
mod sample_rate_tests;
mod write;

pub(super) use read::read_copy;
use read::{needs_v3, read_record};

pub(super) use keysounds::{SavedKeysounds, UnsavedKeysounds};
pub(super) use listed::{archive_copies, copies_of_others, copies_play, mapset_copies, restorable_copies};
pub(super) use offers::{KnownOffers, offers};

use super::{Document, compile_snapshot};
use crate::drum_view::{LaneMove, RESTORED};
use crate::tick_sounds::{TickChange, tick_changes};
use dawsu_editor::EditHistory;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SliderSound, SongTime, Sound, digest::sha256_hex};
use dawsu_hitsounding::{Hitsounds, MomentId};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const VERSION: u32 = 1;
/// A copy with moved drum rows. An older build would show the rows without their hits, so it must not open it.
const LANE_MOVES_VERSION: u32 = 2;
const CHOKE_VERSION: u32 = 3;
const HAS_MOVED: &str = "The difficulty has moved. Put it back at its original path and retry. Use Discard to remove this card.";
static NEXT_COPY: AtomicU64 = AtomicU64::new(0);

/// Seconds between timed recovery copies of a dirty difficulty, unless the mapper picks another.
pub const DEFAULT_AUTOSAVE_INTERVAL_SECS: u32 = 30;
/// The intervals Preferences offers; `0` is Off.
pub const AUTOSAVE_INTERVAL_CHOICES: [u32; 5] = [0, 15, 30, 60, 120];

/// Snaps a stored or sent interval to an offered choice: `0` stays Off, any other value never
/// writes more often than every 15 s.
pub fn normalize_autosave_interval_secs(secs: u32) -> u32 {
    match secs {
        0 => 0,
        1..=22 => 15,
        23..=45 => 30,
        46..=90 => 60,
        _ => 120,
    }
}

/// Whether a timed recovery copy is due: never when Off, at once after a quiet period.
pub fn autosave_due(last: Option<Instant>, now: Instant, interval_secs: u32) -> bool {
    if interval_secs == 0 {
        return false;
    }
    last.is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_secs(u64::from(interval_secs)))
}

/// What a recovery copy holds: the edit, the pending files and the HS mode it was taken at, and the
/// revision of the keysounds while they are unsaved.
pub(super) type AutosaveKey = ((u64, u64, bool), Option<u64>);

/// A timed recovery copy being written on its own thread.
pub(super) struct AutosaveJob {
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) rx: mpsc::Receiver<Result<RecoveryOffer, String>>,
    pub(super) handle: Option<std::thread::JoinHandle<()>>,
    pub(super) generation: u64,
    /// The checkpoint state the writer was handed.
    pub(super) key: AutosaveKey,
}

/// Removes a pending recovery copy; one already gone is fine.
pub(super) fn remove_copy(root: &Path, id: &str) {
    if let Ok(path) = pending_path(root, id) {
        let _ = fs::remove_file(path);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryOffer {
    pub id: String,
    pub mapset: String,
    pub difficulty: String,
    pub created_ms: u64,
    /// The difficulty the copy was made of. It is in the copy itself, not in this part of the file.
    #[serde(skip)]
    pub source: PathBuf,
}

#[derive(Clone)]
pub(super) struct Checkpoint {
    revision: u64,
    pending_revision: u64,
    mapset: String,
    difficulty: String,
    source: PathBuf,
    digest: String,
    files: Vec<String>,
    // Shared, so the copy handed to the autosave writer never copies the original bytes.
    last_save: Option<Arc<LastSave>>,
    working: WorkingSnapshot,
    pending: Vec<crate::pending::PendingSample>,
    replacements: Vec<crate::pending::PendingFile>,
    skin_returns: Vec<crate::pending::PendingSample>,
    lane_moves: Vec<LaneMove>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Record<T> {
    #[serde(deserialize_with = "read::version")]
    version: u32,
    offer: RecoveryOffer,
    checkpoint: T,
}

pub(super) type RecoveryCopy = Record<CheckpointData>;

/// What the start screen needs of a copy.
#[derive(Deserialize)]
struct SourceOnly {
    #[serde(default)]
    source: PathBuf,
}

#[derive(Serialize, Deserialize)]
pub(super) struct CheckpointData {
    #[serde(skip)]
    restored_ticks: Vec<crate::slider_body::TickOverrideStep>,
    source: PathBuf,
    digest: String,
    files: Vec<String>,
    last_save: Option<LastSave>,
    working: Working,
    /// The pending files the session kept, by name and checksum. Older builds ignore the list;
    /// copies from earlier builds have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending: Vec<crate::pending::PendingSample>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    replacements: std::collections::BTreeMap<String, Option<String>>,
    /// An Undo of a first assignment, not yet saved. Rechecked against the local ledger.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    skin_returns: Vec<crate::pending::PendingSample>,
    /// Unsaved keysounds. Older builds ignore them; copies from earlier builds have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    keysounds: Option<SavedKeysounds>,
    /// The drum rows that moved with the unsaved hits. The session file has them where they were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lane_moves: Vec<LaneMove>,
}

pub(crate) type DiskOrder = Arc<std::collections::HashMap<dawsu_hitsounding::Place, usize>>;

#[derive(Clone)]
struct WorkingSnapshot {
    saved_rules: bool,
    saved_rate: bool,
    disk_order: DiskOrder,
    hits: Hitsounds,
    row_order: Vec<SampleIdentity>,
    dirty: bool,
    hs_mode: bool,
    ticks: Vec<TickChange>,
}

#[derive(Serialize, Deserialize)]
struct MixedMoment {
    index: usize,
    time_bits: u64,
    volume: i32,
    hits: Vec<Sample>,
}

#[derive(Serialize, Deserialize)]
struct LastSave {
    /// The exact bake inputs, only for replaying the compile. Undo uses authored hits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    projected: Option<WorkingHits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ownership: Option<crate::project::HsCircleOwnership>,
    // Save can add lines or objects. Undo still uses the file the session opened.
    original: Option<Vec<u8>>,
    hits: WorkingHits,
    hs_mode: bool,
    // The hits as drawn at that Save, when it left moments out: Undo returns to them, so a Save
    // after restoring keeps them. Copies from earlier builds have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    drawn: Option<WorkingHits>,
    // Moments rewritten by sample mixing in that Save; absent when Save wrote natively.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    mixed: Vec<MixedMoment>,
    // True when that Save removed redundant green lines after compiling.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    cleaned_greenlines: bool,
    // Tick sounds changed since `original` was opened, which that Save wrote. Earlier copies have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ticks: Vec<TickChange>,
    // `[Editor] BeatDivisor` updated during Live Sync save when different from `original`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    beat_divisor: Option<u32>,
}

#[derive(Serialize, Deserialize)]
struct Working {
    hits: WorkingHits,
    row_order: Vec<Sample>,
    dirty: bool,
    hs_mode: bool,
    // Tick sounds changed since the file was opened. Earlier copies have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ticks: Vec<TickChange>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
struct SavedRules(#[serde(with = "crate::project::choke")] dawsu_hitsounding::choke::Rules);

#[derive(Serialize, Deserialize)]
struct WorkingHits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    samples_match_playback_rate: Option<bool>,
    // An explicit empty list removes rules saved before this edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    choke_rules: Option<SavedRules>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bodies: Vec<capture::SavedBody>,
    lanes: Vec<Sample>,
    /// The lane each sample shows in, when it is not its own. Copies from earlier builds do not
    /// say, and then the links of the last Save count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lane_slots: Option<Vec<(Sample, Sample)>>,
    moments: Vec<WorkingMoment>,
    // Sound set links, by moment index. Copies from earlier builds have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    placements: Vec<WorkingPlacement>,
}

#[derive(Serialize, Deserialize)]
struct WorkingPlacement {
    id: u64,
    set_id: String,
    set_digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accepted_digest: Option<String>,
    moment: usize,
    gain: i32,
    applied: Vec<WorkingApplied>,
}

#[derive(Serialize, Deserialize)]
struct WorkingApplied {
    member_id: String,
    lane: Sample,
    volume: i32,
    added: bool,
}

#[derive(Serialize, Deserialize)]
struct WorkingMoment {
    // The regular JSON float reader can round a fractional millisecond differently.
    time_bits: u64,
    volume: i32,
    hits: Vec<Sample>,
    /// Per-hit volumes aligned with `hits`, omitted when every hit matches `volume`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hit_volumes: Vec<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    strikes: Vec<Option<dawsu_hitsounding::model::DrumStrike>>,
}

// Serde adapters keep the recovery file's representation private to Application.
#[derive(Clone, Serialize, Deserialize)]
struct Sample(#[serde(with = "SampleValue")] SampleIdentity);

#[derive(Serialize, Deserialize)]
#[serde(remote = "SampleIdentity")]
enum SampleValue {
    Standard {
        #[serde(with = "SetValue")]
        set: SampleSet,
        #[serde(with = "SoundValue")]
        sound: Sound,
        #[serde(with = "IndexValue")]
        index: CustomIndex,
    },
    File(String),
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "SampleSet")]
enum SetValue {
    Normal,
    Soft,
    Drum,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Sound")]
enum SoundValue {
    Hit(#[serde(with = "HitsoundValue")] Hitsound),
    Slider(#[serde(with = "SliderSoundValue")] SliderSound),
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Hitsound")]
enum HitsoundValue {
    Normal,
    Whistle,
    Finish,
    Clap,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "SliderSound")]
enum SliderSoundValue {
    Slide,
    Whistle,
    Tick,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "CustomIndex")]
struct IndexValue(#[serde(getter = "custom_index_value")] u32);

fn custom_index_value(index: &CustomIndex) -> u32 {
    index.get()
}

impl From<IndexValue> for CustomIndex {
    fn from(value: IndexValue) -> Self {
        Self::new(value.0)
    }
}

fn replacements(document: &Document) -> Vec<crate::pending::PendingFile> {
    document.pending.files().filter(|f| f.overwrite).cloned().collect()
}

fn pending_list(document: &Document) -> Vec<crate::pending::PendingSample> {
    document.pending.files().map(|file| crate::pending::PendingSample { name: file.name.clone(), sha256: file.sha256.clone() }).collect()
}

impl Checkpoint {
    pub(super) fn new(document: &Document) -> Self {
        let metadata =
            |key: &str, fallback: &str| document.file.value("Metadata", key).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| fallback.to_owned());
        Self {
            revision: document.composer.history.version(),
            pending_revision: document.pending.revision(),
            mapset: metadata("Title", "Mapset"),
            difficulty: metadata("Version", "Difficulty"),
            source: document.path.clone(),
            digest: sha256_hex(document.file.original_bytes()),
            files: document.files.clone(),
            last_save: None,
            working: WorkingSnapshot::capture(document),
            pending: pending_list(document),
            replacements: replacements(document),
            skin_returns: document.pending.skin_returns.clone(),
            lane_moves: document.unsaved_lanes.moves().to_vec(),
        }
    }

    #[cfg(test)]
    pub(super) fn after_save(
        document: &Document,
        hits: &Hitsounds,
        drawn: &Hitsounds,
        mixed: Option<&Hitsounds>,
        cleaned_greenlines: bool,
        hs_mode: bool,
    ) -> Self {
        Self::after_save_projected(document, hits, drawn, mixed, cleaned_greenlines, hs_mode, None)
    }

    pub(super) fn after_save_projected(
        document: &Document,
        hits: &Hitsounds,
        drawn: &Hitsounds,
        mixed: Option<&Hitsounds>,
        cleaned_greenlines: bool,
        hs_mode: bool,
        projected: Option<&Hitsounds>,
    ) -> Self {
        let mut checkpoint = Self::new(document);
        let original = document.compile_base.original_bytes();
        let mixed = mixed
            .map(|target| {
                target
                    .moments()
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| m.is_changed())
                    .map(|(index, m)| MixedMoment {
                        index,
                        time_bits: m.time().ms().to_bits(),
                        volume: m.volume(),
                        hits: m.hits().cloned().map(Sample).collect(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        checkpoint.last_save = Some(Arc::new(LastSave {
            projected: projected.map(|h| WorkingHits::capture(h, &document.recovery_order)),
            ownership: crate::project::HsCircleOwnership::capture(&document.compile_base, original, &document.owned_hs_circles),
            original: (original != document.file.original_bytes()).then(|| original.to_vec()),
            hits: WorkingHits::capture(hits, &document.recovery_order),
            hs_mode,
            drawn: (drawn != hits).then(|| WorkingHits::capture(drawn, &document.recovery_order)),
            mixed,
            cleaned_greenlines,
            ticks: tick_changes(document),
            beat_divisor: crate::live_sync_ops::changed_osu_file_beat_divisor(&document.compile_base, &document.file),
        }));
        checkpoint
    }

    pub(super) fn refresh(&mut self, document: &Document) {
        if self.source != document.path {
            return;
        }
        if self.pending_revision != document.pending.revision() {
            self.pending = pending_list(document);
            self.replacements = replacements(document);
            self.skin_returns.clone_from(&document.pending.skin_returns);
            self.pending_revision = document.pending.revision();
        }
        let history = &document.composer.history;
        if !history.is_transaction_open() && (self.revision != history.version() || self.working.hs_mode != document.hs_mode) {
            self.working = WorkingSnapshot::capture(document);
            self.lane_moves = document.unsaved_lanes.moves().to_vec();
            self.revision = history.version();
        }
    }

    /// Whether `bytes` are the difficulty this edit was made on.
    pub(super) fn fits(&self, bytes: &[u8]) -> bool {
        sha256_hex(bytes) == self.digest
    }

    /// The same edit on `map`, a copy of the difficulty in a folder that can lack some files.
    pub(super) fn moved_to(mut self, map: &Path) -> Self {
        let folder = map.parent().unwrap_or(map);
        self.files.retain(|name| folder.join(name).exists());
        self.source = map.to_path_buf();
        self
    }

    pub(super) fn autosave_key(&self) -> (u64, u64, bool) {
        (self.revision, self.pending_revision, self.working.hs_mode)
    }
}

impl WorkingSnapshot {
    fn capture(document: &Document) -> Self {
        Self {
            saved_rate: document.written.samples_match_playback_rate(),
            saved_rules: !document.written.choke_rules().is_empty(),
            hits: document.composer.hitsounds().clone(),
            disk_order: document.recovery_order.clone(),
            row_order: document.composer.lanes.clone(),
            dirty: document.composer.dirty(),
            hs_mode: document.hs_mode,
            ticks: tick_changes(document),
        }
    }

    fn to_working(&self) -> Working {
        let mut hits = WorkingHits::capture(&self.hits, &self.disk_order);
        // A pending edit can undo the last Save and match the original difficulty again.
        if self.saved_rate != self.hits.samples_match_playback_rate() {
            hits.samples_match_playback_rate = Some(self.hits.samples_match_playback_rate());
        }
        if self.saved_rules && hits.choke_rules.is_none() {
            hits.choke_rules = Some(SavedRules(Default::default()));
        }
        Working { hits, row_order: self.row_order.iter().cloned().map(Sample).collect(), dirty: self.dirty, hs_mode: self.hs_mode, ticks: self.ticks.clone() }
    }
}

impl WorkingHits {
    fn apply(&self, mut base: Hitsounds, document: &Document, cancel: &AtomicBool) -> Result<Hitsounds, String> {
        if let Some(enabled) = self.samples_match_playback_rate {
            base.set_samples_match_playback_rate(enabled);
        }
        if let Some(rules) = &self.choke_rules {
            base.set_choke_rules(rules.0.clone());
        }
        for body in &self.bodies {
            body.restore(&mut base)?;
        }
        let anchored = base.moments().len();
        if self.moments.len() < anchored {
            return Err("The recovery copy is missing moments from the difficulty.".into());
        }
        for (index, saved) in self.moments.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err("Restore cancelled.".into());
            }
            let time_ms = f64::from_bits(saved.time_bits);
            if !time_ms.is_finite() {
                return Err("Invalid moment time in the recovery copy.".into());
            }
            let id = if index < anchored {
                let id = MomentId(index);
                let current = base.moment(id);
                if current.time().ms().to_bits() != saved.time_bits
                    && !(matches!(current.place(), dawsu_hitsounding::Place::Circle(object) if document.owned_hs_circles.contains(&object.line()))
                        && base.restore_hs_circle_time(id, SongTime::from_ms(time_ms), &document.compile_base))
                {
                    return Err("The recovery copy's moments do not match the difficulty.".into());
                }
                let previous: Vec<_> = base.moment(id).hits().cloned().collect();
                for lane in previous {
                    base.remove_hit(id, &lane);
                }
                base.set_volume(id, saved.volume);
                id
            } else {
                base.add_moment(SongTime::from_ms(time_ms), saved.volume)
            };
            for (hit_index, Sample(lane)) in saved.hits.iter().enumerate() {
                base.add_hit(id, lane.clone());
                if let Some(Some(strike)) = saved.strikes.get(hit_index)
                    && !base.set_strike(id, lane, strike.clone())
                {
                    return Err("Invalid drum strength in the recovery copy.".into());
                }
                if let Some(&vol) = saved.hit_volumes.get(hit_index)
                    && vol != saved.volume
                {
                    base.set_hit_volume(id, lane, vol);
                }
            }
        }
        // A lane can be empty after its last hit was deleted. Resolve it the same way
        // the editor did when it first added the hit.
        for Sample(lane) in &self.lanes {
            if base.lane(lane).is_none() {
                if base.moments().is_empty() {
                    return Err("Invalid empty lane in the recovery copy.".into());
                }
                base.add_hit(MomentId(0), lane.clone());
                base.remove_hit(MomentId(0), lane);
            }
        }
        let slots: Vec<_> = match &self.lane_slots {
            Some(slots) => slots.iter().map(|(source, slot)| (source.0.clone(), slot.0.clone())).collect(),
            None => document.composer.hitsounds().lane_slots().map(|(source, slot)| (source.clone(), slot.clone())).collect(),
        };
        base.restore_lane_slots(slots);
        base.restore_placements(
            self.placements
                .iter()
                .map(|p| dawsu_hitsounding::sound_sets::SoundSetPlacement {
                    id: p.id,
                    set_id: p.set_id.clone(),
                    set_digest: p.set_digest.clone(),
                    accepted_digest: p.accepted_digest.clone(),
                    moment: MomentId(p.moment),
                    gain: p.gain,
                    applied: p
                        .applied
                        .iter()
                        .map(|a| dawsu_hitsounding::sound_sets::Applied {
                            member_id: a.member_id.clone(),
                            lane: a.lane.0.clone(),
                            volume: a.volume,
                            added: a.added,
                        })
                        .collect(),
                })
                .collect(),
        );
        Ok(base)
    }
}

impl RecoveryCopy {
    pub(super) fn source(&self) -> &Path {
        &self.checkpoint.source
    }

    pub(super) fn id(&self) -> &str {
        &self.offer.id
    }

    pub(super) fn created_ms(&self) -> u64 {
        self.offer.created_ms
    }

    /// The session of the copy saved the difficulty before it stopped.
    pub(super) fn has_last_save(&self) -> bool {
        self.checkpoint.last_save.is_some()
    }

    pub(super) fn files(&self) -> &[String] {
        &self.checkpoint.files
    }

    pub(super) fn replacement_guard(&self, name: &str) -> Option<Option<String>> {
        self.checkpoint.replacements.get(name).cloned()
    }

    pub(super) fn verified_overwrites(&self, folder: &Path) -> Result<std::collections::BTreeSet<String>, String> {
        let mut names = std::collections::BTreeSet::new();
        for file in self.pending() {
            if let Some(before) = self.checkpoint.replacements.get(&file.name) {
                let now = crate::pending::slot_digest(folder, &file.name)?;
                if &now != before && now.as_ref() != Some(&file.sha256) {
                    return Err(format!("{} changed since autosave. Recovery kept the newer file.", file.name));
                }
                names.insert(file.name.to_ascii_lowercase());
            }
        }
        Ok(names)
    }

    pub(super) fn pending(&self) -> &[crate::pending::PendingSample] {
        &self.checkpoint.pending
    }

    pub(super) fn lane_moves(&self) -> &[LaneMove] {
        &self.checkpoint.lane_moves
    }

    pub(super) fn original(&self) -> Option<&[u8]> {
        self.checkpoint.last_save.as_ref()?.original.as_deref()
    }

    pub(super) fn verify_source(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        if path != self.source() {
            return Err(HAS_MOVED.into());
        }
        if !self.only_keysounds() && sha256_hex(bytes) != self.checkpoint.digest {
            return Err("The difficulty changed on disk. The recovery copy was kept. Use Discard to remove this card.".into());
        }
        Ok(())
    }

    /// Puts the copy's hits in `document`, which is as last saved. `base` are the hits of the
    /// difficulty as decoded, which the copy is matched against.
    pub(super) fn apply(&mut self, document: &mut Document, base: &Hitsounds, loose_hits_saved_in_project: bool, cancel: &AtomicBool) -> Result<(), String> {
        let working = &self.checkpoint.working;
        if let Some(ownership) = self.checkpoint.last_save.as_ref().and_then(|save| save.ownership.as_ref()) {
            document.owned_hs_circles = ownership.verified_lines(&document.compile_base);
            if document.owned_hs_circles.is_empty() {
                return Err("The recovered hitsound circles do not match the original difficulty.".into());
            }
        }
        let restored = working.hits.apply(base.clone(), document, cancel)?;
        let (opened, saved_ticks) = (document.compile_base.clone(), self.checkpoint.last_save.as_ref().map_or(&[][..], |save| &save.ticks));
        let saved = if let Some(last_save) = &self.checkpoint.last_save {
            let reproduce_err = || -> Result<(), String> { Err("The recovery copy could not reproduce the last saved difficulty.".into()) };
            let hits = last_save.hits.apply(base.clone(), document, cancel)?;
            crate::tick_sounds::replay(&mut document.compile_base, &last_save.ticks);
            let projection = last_save
                .projected
                .as_ref()
                .map(|saved| {
                    let mut raw = base.clone();
                    raw.set_choke_rules(Default::default());
                    saved.apply(raw, document, cancel)
                })
                .transpose()?;
            let compiled = projection.as_ref().unwrap_or(&hits);
            let (mut file, problems) =
                compile_snapshot(document, compiled, last_save.hs_mode, loose_hits_saved_in_project, &|| cancel.load(Ordering::Relaxed))?;
            // Save places mixes on green lines in both modes.
            let placement = dawsu_hitsounding::Placement::GreenLines;
            // `mixed` leaves out a mix that Save found in place, so a problem can have none. The
            // comparison with the saved bytes below still catches a mix that is missing.
            if !problems.is_empty() || !last_save.mixed.is_empty() {
                if problems.iter().any(|p| !crate::mixes::can_render(p, placement)) {
                    reproduce_err()?;
                }
                let problem_places: std::collections::BTreeSet<_> = problems.iter().filter_map(|p| crate::mixes::mix_place(p.place)).collect();
                let mut target_files = self.checkpoint.files.clone();
                target_files.extend(self.checkpoint.pending.iter().map(|p| p.name.clone()));
                target_files.sort();
                target_files.dedup();
                let mut target = match dawsu_hitsounding::decompile(&file, &target_files, &|| cancel.load(Ordering::Relaxed), &mut |_, _| {}) {
                    dawsu_hitsounding::Decompiled::Done(target) => target,
                    dawsu_hitsounding::Decompiled::Cancelled => {
                        return Err("Restore cancelled.".into());
                    }
                    dawsu_hitsounding::Decompiled::UnsupportedMode { .. } => {
                        reproduce_err()?;
                        unreachable!();
                    }
                };
                target.set_body_volumes_beside_mixes(compiled, &problems);
                let mut applied_places = std::collections::BTreeSet::new();
                for m in &last_save.mixed {
                    if m.index >= target.moments().len() {
                        reproduce_err()?;
                    }
                    let current = target.moment(MomentId(m.index));
                    if current.time().ms().to_bits() != m.time_bits {
                        reproduce_err()?;
                    }
                    let Some(place) = crate::mixes::mix_place(current.place()) else {
                        reproduce_err()?;
                        unreachable!();
                    };
                    if !problem_places.contains(&place) || !applied_places.insert(place) {
                        reproduce_err()?;
                    }
                    crate::mixes::replace_moment_with_volume(&mut target, MomentId(m.index), m.hits.iter().map(|s| s.0.clone()), m.volume);
                }
                file = match crate::tick_sounds::compile_mix(&file, &target, placement, &|| cancel.load(Ordering::Relaxed)) {
                    dawsu_hitsounding::Compiled::Done { file, problems } if problems.is_empty() => file,
                    dawsu_hitsounding::Compiled::Done { .. } => {
                        reproduce_err()?;
                        unreachable!();
                    }
                    dawsu_hitsounding::Compiled::Cancelled => {
                        return Err("Restore cancelled.".into());
                    }
                };
            }
            file = dawsu_hitsounding::cleanup::remove_superseded_same_time_green_lines(&document.file, &file).file;
            if last_save.cleaned_greenlines {
                file = dawsu_hitsounding::cleanup::clean_up_green_lines(&file).file;
            }
            if let Some(div) = last_save.beat_divisor {
                let _ = file.set_value("Editor", "BeatDivisor", &div.to_string());
            }
            crate::document::apply_sample_rate(&hits, &mut file)?;
            if file.to_bytes() != document.file.original_bytes() {
                reproduce_err()?;
            }
            // The hits the copy's last Save wrote are what a part Save leaves out goes back to.
            document.written = super::last_written(&hits, last_save.hs_mode);
            match &last_save.drawn {
                Some(drawn) => drawn.apply(base.clone(), document, cancel)?,
                None => hits,
            }
        } else {
            document.composer.hitsounds().clone()
        };
        self.checkpoint.restored_ticks = crate::tick_sounds::restore(document, opened, saved_ticks, &working.ticks);

        if working.dirty {
            document.composer.history = EditHistory::new(saved);
            document.composer.apply(RESTORED, |hits| *hits = restored);
        } else {
            document.composer.history = EditHistory::new(restored);
        }
        document.composer.lanes = working.row_order.iter().map(|s| s.0.clone()).collect();
        document.hs_mode = working.hs_mode;
        crate::pending::return_to_skin::restore(document, &self.checkpoint.skin_returns)
    }

    pub(super) fn resume(self, checkpoint: &mut Checkpoint, log: &mut crate::slider_body::TickOverrideUndoLog, opens: u64) -> String {
        let as_saved = self.only_keysounds();
        if self.checkpoint.working.dirty {
            log.restore_ticks(opens, self.checkpoint.restored_ticks);
        }
        // A difficulty that opened as usual has its last save on disk.
        if !as_saved {
            checkpoint.last_save = self.checkpoint.last_save.map(Arc::new);
        }
        self.offer.id
    }
}

fn filename_part(value: &str) -> String {
    let safe: String = value.chars().take(24).map(|c| if c.is_alphanumeric() || c == ' ' { c } else { '-' }).collect();
    let safe = safe.trim_matches([' ', '-']);
    if safe.is_empty() { "untitled".into() } else { safe.into() }
}

fn valid_id(id: &str) -> bool {
    id.strip_suffix(".json").is_some_and(|name| !name.is_empty() && name.len() <= 250 && name.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '-'))
}

pub(super) fn pending_path(root: &Path, id: &str) -> Result<PathBuf, String> {
    if !valid_id(id) {
        return Err("Invalid recovery copy identifier.".into());
    }
    Ok(root.join("recovery").join(id))
}

pub(super) fn archive(root: &Path, id: &str) -> Result<(), String> {
    let source = pending_path(root, id)?;
    let directory = root.join("recovery").join("archive");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let destination = directory.join(id);
    if destination.try_exists().map_err(|error| error.to_string())? {
        return Err("The archive already contains a copy with this name.".into());
    }
    fs::rename(source, destination).map_err(|error| error.to_string())
}

impl WorkingHits {
    /// The samples its hits play. Its lanes are left out on purpose: a lane with no hit keeps no
    /// file in the mapset, in a recovery copy as in the open difficulty (Yoge, 2026-11-21).
    fn samples(&self) -> impl Iterator<Item = &SampleIdentity> {
        self.moments
            .iter()
            .flat_map(|moment| &moment.hits)
            .chain(self.placements.iter().flat_map(|placement| placement.applied.iter().map(|applied| &applied.lane)))
            .map(|sample| &sample.0)
    }
}

#[cfg(test)]
mod tests {
    use super::listed::read_listed_copies;
    use super::*;
    use crate::pending::Pending;
    use dawsu_test_support::Scratch;

    const TEST_OSU: &[u8] = include_bytes!("../tests/project-fixture.osu");

    fn eager_record_bytes(document: &Document, checkpoint: &Checkpoint, offer: &RecoveryOffer) -> Vec<u8> {
        let eager = Record {
            version: VERSION,
            offer: offer.clone(),
            checkpoint: CheckpointData {
                restored_ticks: Vec::new(),
                source: document.path.clone(),
                digest: sha256_hex(document.file.original_bytes()),
                files: document.files.clone(),
                last_save: checkpoint.last_save.as_ref().map(|save| LastSave {
                    projected: None,
                    ownership: save.ownership.clone(),
                    original: save.original.clone(),
                    hits: WorkingHits {
                        samples_match_playback_rate: save.hits.samples_match_playback_rate,
                        choke_rules: save.hits.choke_rules.clone(),
                        bodies: save.hits.bodies.clone(),
                        lanes: save.hits.lanes.iter().map(|s| Sample(s.0.clone())).collect(),
                        lane_slots: save.hits.lane_slots.clone(),
                        moments: save
                            .hits
                            .moments
                            .iter()
                            .map(|m| WorkingMoment {
                                time_bits: m.time_bits,
                                volume: m.volume,
                                hits: m.hits.iter().map(|s| Sample(s.0.clone())).collect(),
                                hit_volumes: m.hit_volumes.clone(),
                                strikes: m.strikes.clone(),
                            })
                            .collect(),
                        placements: save
                            .hits
                            .placements
                            .iter()
                            .map(|p| WorkingPlacement {
                                id: p.id,
                                set_id: p.set_id.clone(),
                                set_digest: p.set_digest.clone(),
                                accepted_digest: p.accepted_digest.clone(),
                                moment: p.moment,
                                gain: p.gain,
                                applied: p
                                    .applied
                                    .iter()
                                    .map(|a| WorkingApplied {
                                        member_id: a.member_id.clone(),
                                        lane: Sample(a.lane.0.clone()),
                                        volume: a.volume,
                                        added: a.added,
                                    })
                                    .collect(),
                            })
                            .collect(),
                    },
                    hs_mode: save.hs_mode,
                    drawn: save.drawn.as_ref().map(|d| WorkingHits {
                        samples_match_playback_rate: d.samples_match_playback_rate,
                        choke_rules: d.choke_rules.clone(),
                        bodies: d.bodies.clone(),
                        lanes: d.lanes.iter().map(|s| Sample(s.0.clone())).collect(),
                        lane_slots: d.lane_slots.clone(),
                        moments: d
                            .moments
                            .iter()
                            .map(|m| WorkingMoment {
                                time_bits: m.time_bits,
                                volume: m.volume,
                                hits: m.hits.iter().map(|s| Sample(s.0.clone())).collect(),
                                hit_volumes: m.hit_volumes.clone(),
                                strikes: m.strikes.clone(),
                            })
                            .collect(),
                        placements: d
                            .placements
                            .iter()
                            .map(|p| WorkingPlacement {
                                id: p.id,
                                set_id: p.set_id.clone(),
                                set_digest: p.set_digest.clone(),
                                accepted_digest: p.accepted_digest.clone(),
                                moment: p.moment,
                                gain: p.gain,
                                applied: p
                                    .applied
                                    .iter()
                                    .map(|a| WorkingApplied {
                                        member_id: a.member_id.clone(),
                                        lane: Sample(a.lane.0.clone()),
                                        volume: a.volume,
                                        added: a.added,
                                    })
                                    .collect(),
                            })
                            .collect(),
                    }),
                    mixed: save
                        .mixed
                        .iter()
                        .map(|m| MixedMoment {
                            index: m.index,
                            time_bits: m.time_bits,
                            volume: m.volume,
                            hits: m.hits.iter().map(|s| Sample(s.0.clone())).collect(),
                        })
                        .collect(),
                    cleaned_greenlines: save.cleaned_greenlines,
                    ticks: save.ticks.clone(),
                    beat_divisor: save.beat_divisor,
                }),
                working: Working {
                    hits: WorkingHits::capture(document.composer.hitsounds(), &document.recovery_order),
                    row_order: document.composer.lanes.iter().cloned().map(Sample).collect(),
                    dirty: document.composer.dirty(),
                    hs_mode: document.hs_mode,
                    ticks: tick_changes(document),
                },
                pending: pending_list(document),
                replacements: Default::default(),
                skin_returns: Vec::new(),
                keysounds: None,
                lane_moves: Vec::new(),
            },
        };
        serde_json::to_vec(&eager).unwrap()
    }

    /// A map in a scratch mapset, read with its pending files under the data folder that comes with it.
    fn read_map(name: &str) -> (Scratch, PathBuf, Document) {
        let scratch = Scratch::new(name);
        let mapset = scratch.path("mapset");
        let data_root = scratch.path("data");
        fs::create_dir_all(&mapset).unwrap();
        let osu_path = mapset.join("map.osu");
        fs::write(&osu_path, TEST_OSU).unwrap();
        let mut document = Document::read(&osu_path).unwrap();
        document.pending = Pending::for_mapset(&data_root, &mapset);
        (scratch, data_root, document)
    }

    #[test]
    fn lazy_checkpoint_write_is_byte_identical_to_eager_checkpoint_data() {
        let (_scratch, data_root, mut document) = read_map("lazy-recovery-json");
        let mut checkpoint = Checkpoint::new(&document);

        let offer = checkpoint.write(&data_root).unwrap();
        let written = fs::read(pending_path(&data_root, &offer.id).unwrap()).unwrap();
        assert_eq!(written, eager_record_bytes(&document, &checkpoint, &offer));

        // Edit hits, reorder lanes, toggle hs_mode, and add a pending file.
        document.composer.apply("Add hit and override volume", |hits| {
            let id = hits.add_moment(SongTime::from_ms(1250.5), 75);
            let lane = SampleIdentity::File("snare.wav".into());
            hits.add_hit(id, lane.clone());
            hits.set_hit_volume(id, &lane, 55);
        });
        document.composer.lanes.reverse();
        document.hs_mode = true;
        document.pending.add("snare.wav", b"RIFFdemo").unwrap();
        checkpoint.refresh(&document);

        let offer = checkpoint.write(&data_root).unwrap();
        let written = fs::read(pending_path(&data_root, &offer.id).unwrap()).unwrap();
        assert_eq!(written, eager_record_bytes(&document, &checkpoint, &offer));

        // Also check after_save with drawn != compiled and after releasing pending.
        let compiled = document.composer.hitsounds().clone();
        let mut drawn = compiled.clone();
        drawn.set_volume(MomentId(0), 40);
        let mut after_save = Checkpoint::after_save(&document, &compiled, &drawn, None, false, document.hs_mode);
        document.pending.release("snare.wav");
        after_save.refresh(&document);

        let offer = after_save.write(&data_root).unwrap();
        let written = fs::read(pending_path(&data_root, &offer.id).unwrap()).unwrap();
        assert_eq!(written, eager_record_bytes(&document, &after_save, &offer));

        // And check after_save with mixed target + cleaned_greenlines populated.
        let mut mixed_target = compiled.clone();
        mixed_target.set_volume(MomentId(0), 85);
        let mut mixed_after_save = Checkpoint::after_save(&document, &compiled, &drawn, Some(&mixed_target), true, document.hs_mode);
        mixed_after_save.refresh(&document);

        let offer = mixed_after_save.write(&data_root).unwrap();
        let written = fs::read(pending_path(&data_root, &offer.id).unwrap()).unwrap();
        assert_eq!(written, eager_record_bytes(&document, &mixed_after_save, &offer));
    }

    #[test]
    fn autosave_is_due_only_after_the_configured_non_zero_interval() {
        let start = std::time::Instant::now();
        let after = |secs: u64| start + std::time::Duration::from_secs(secs);
        assert!(autosave_due(None, start, 30), "the first write after a quiet period is due at once");
        assert!(!autosave_due(None, start, 0), "Off never writes");
        assert!(!autosave_due(Some(start), after(10_000), 0));
        for interval in [15_u32, 30, 60, 120] {
            assert!(!autosave_due(Some(start), after(u64::from(interval) - 1), interval), "{interval} s");
            assert!(autosave_due(Some(start), after(u64::from(interval)), interval), "{interval} s");
        }
        // A clock that reads earlier than the last write is never due.
        assert!(!autosave_due(Some(after(5)), start, 15));
    }

    #[test]
    fn autosave_interval_normalizes_to_the_nearest_choice_and_keeps_off() {
        let cases = [
            (0, 0),
            (1, 15),
            (5, 15),
            (15, 15),
            (22, 15),
            (23, 30),
            (30, 30),
            (45, 30),
            (46, 60),
            (60, 60),
            (90, 60),
            (91, 120),
            (120, 120),
            (999, 120),
            (u32::MAX, 120),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_autosave_interval_secs(input), expected, "{input}");
        }
    }

    #[test]
    fn autosave_key_changes_with_edits_pending_files_and_hs_mode_only() {
        let (_scratch, _, mut document) = read_map("autosave-key");
        let mut checkpoint = Checkpoint::new(&document);
        let key = checkpoint.autosave_key();
        checkpoint.refresh(&document);
        assert_eq!(checkpoint.autosave_key(), key, "unchanged state keeps the key");

        document.composer.apply("Volume", |hits| hits.set_volume(MomentId(0), 40));
        checkpoint.refresh(&document);
        let edited = checkpoint.autosave_key();
        assert_ne!(edited, key);

        document.pending.add("kick.wav", b"RIFFkick").unwrap();
        checkpoint.refresh(&document);
        let pending = checkpoint.autosave_key();
        assert_ne!(pending, edited);

        document.hs_mode = !document.hs_mode;
        checkpoint.refresh(&document);
        assert_ne!(checkpoint.autosave_key(), pending);
    }

    #[test]
    fn listed_copies_skip_a_removed_file_but_not_an_unreadable_one() {
        let scratch = Scratch::new("autosave-listed-copies");
        let gone = scratch.path("gone.json");
        assert!(read_listed_copies([gone.clone()].into_iter()).unwrap().is_empty());
        let broken = scratch.path("broken.json");
        fs::write(&broken, b"not json").unwrap();
        let error = read_listed_copies([gone, broken].into_iter()).err().unwrap();
        assert!(error.contains("broken.json"), "{error}");
    }

    #[test]
    fn refresh_skips_open_transactions_and_tracks_pending_revision() {
        let (_scratch, _, mut document) = read_map("lazy-recovery-refresh");
        let mut checkpoint = Checkpoint::new(&document);
        let initial_rev = checkpoint.revision;
        let initial_pending_rev = checkpoint.pending_revision;

        // No changes: refresh is a no-op.
        checkpoint.refresh(&document);
        assert_eq!(checkpoint.revision, initial_rev);
        assert_eq!(checkpoint.pending_revision, initial_pending_rev);

        // Open transaction: edits must NOT update the checkpoint snapshot.
        document.composer.history.begin("Open stroke");
        let _ = document.composer.history.edit(true, |hits| {
            hits.set_volume(MomentId(0), 33);
            Ok::<_, std::convert::Infallible>(())
        });
        checkpoint.refresh(&document);
        assert_eq!(checkpoint.revision, initial_rev);
        assert_eq!(checkpoint.working.hits.moments()[0].volume(), 100);

        // Commit transaction: checkpoint updates on refresh.
        document.composer.history.commit();
        checkpoint.refresh(&document);
        assert_eq!(checkpoint.revision, document.composer.history.version());
        assert_eq!(checkpoint.working.hits.moments()[0].volume(), 33);

        // Pending add updates pending_revision and pending list; release updates it again.
        document.pending.add("kick.wav", b"RIFFkick").unwrap();
        checkpoint.refresh(&document);
        assert_eq!(checkpoint.pending_revision, document.pending.revision());
        assert_eq!(checkpoint.pending.len(), 1);
        assert_eq!(checkpoint.pending[0].name, "kick.wav");

        document.pending.release("kick.wav");
        checkpoint.refresh(&document);
        assert_eq!(checkpoint.pending_revision, document.pending.revision());
        assert!(checkpoint.pending.is_empty());
    }
}
