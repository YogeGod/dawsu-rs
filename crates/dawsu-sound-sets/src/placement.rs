//! Pure placement, D6b moved-hitnormal snapshot planning, and rerender update planning for sound
//! sets. Reads sample files only via caller-supplied path resolvers; writes nothing to disk.

use crate::links::{clock, folder_index, is_hitnormal};
use crate::snapshot::{SnapshotEntry, SnapshotFile};
use dawsu_foundation::{SampleIdentity, digest::sha256_hex};
use dawsu_hitsounding::rules::{lane_identity, lane_name, read_sample_file_name, set_word};
pub use dawsu_hitsounding::sound_sets::MOMENT_HITNORMAL;
use dawsu_hitsounding::sound_sets::{Snapshot, SoundSet, SoundSetPlacement, placement_hits, plan_snapshot};
use dawsu_hitsounding::{Hitsounds, Lane, LaneSource, MomentId};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// A moment's own hitnormal (D6b) read from disk to carry onto a placed additions-only set's index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HitnormalAsset {
    pub bank: String,
    pub extension: String,
    pub bytes: Vec<u8>,
}

/// A previously moved moment hitnormal (D6b) to carry to a new index during Update / Volume / Reset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedHitnormal {
    pub lane: SampleIdentity,
    pub bank: String,
    pub extension: String,
    pub bytes: Vec<u8>,
}

/// What placing a set does to the moment's own hitnormal (mapped 1-to-1 to composer's `SetHitnormal`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HitnormalRule {
    Keep,
    ReplaceWithSet,
    Reindex(SampleIdentity),
}

/// One member hit of a sound set: `(member_id, lane, volume)`.
pub type MemberHit = (String, SampleIdentity, i32);

/// One placement update: `(placement_id, set_digest, gain, hits)`.
pub type PlacementUpdate = (u64, String, i32, Vec<MemberHit>);

/// Pure result of planning a new placement's snapshot and hitnormal move (D6b).
pub struct PlannedPlacementSnapshot {
    pub snapshot: Snapshot,
    pub writes: Vec<(String, Vec<u8>)>,
    /// Populated only when `!writes.is_empty()` so reused snapshots avoid hashing up to 64 MB of audio.
    pub entry: Option<SnapshotEntry>,
    pub extra_name: Option<String>,
    pub hits: Vec<MemberHit>,
    pub hitnormal: HitnormalRule,
}

/// Pure result of planning an Update / Volume / Reset snapshot with its moved hitnormals (D6b).
pub struct PlannedUpdateSnapshot {
    pub set: SoundSet,
    pub writes: Vec<(String, Vec<u8>)>,
    /// Populated only when `!writes.is_empty() && build_entry`.
    pub entry: Option<SnapshotEntry>,
    pub lanes: BTreeMap<SampleIdentity, SampleIdentity>,
    pub extra_names: Vec<String>,
}

/// The one hitnormal on `moment` that no placement added, as its bank, extension and bytes (D6b).
/// Returns `(None, Some(note))` when the sample file is missing or unreadable, so that moment
/// saves as a mix instead of blocking placement.
pub fn find_unplaced_hitnormal(
    hits: &Hitsounds,
    moment: Option<MomentId>,
    resolve_sample: impl Fn(&Lane) -> Result<PathBuf, String>,
) -> (Option<HitnormalAsset>, Option<String>) {
    let Some(moment) = moment else { return (None, None) };
    let placed = hits.placed_lanes(moment);
    let normals: Vec<_> = hits.moment(moment).hits().filter(|lane| !placed.contains(*lane) && is_hitnormal(lane)).collect();
    let [lane] = normals.as_slice() else { return (None, None) };
    let SampleIdentity::Standard { set, .. } = lane else { return (None, None) };
    let Some(model) = hits.lane(lane) else { return (None, None) };
    let skipped = || Some(format!("The {} under it wasn't found, so that moment saves as a mix.", lane_name(lane)));
    let Ok(path) = resolve_sample(model) else {
        return (None, skipped());
    };
    let Some(extension) = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).filter(|e| matches!(e.as_str(), "wav" | "ogg" | "mp3")) else {
        return (None, skipped());
    };
    let Ok(bytes) = std::fs::read(&path) else { return (None, skipped()) };
    (Some(HitnormalAsset { bank: set_word(*set).to_string(), extension, bytes }), None)
}

/// Reads the moved hitnormals (D6b) of every live placement of `set_id` via `resolve_file`.
pub fn collect_moved_hitnormals(hits: &Hitsounds, set_id: &str, resolve_file: impl Fn(&str) -> Result<PathBuf, String>) -> Result<Vec<MovedHitnormal>, String> {
    let mut moved: Vec<MovedHitnormal> = Vec::new();
    for p in hits.placements().iter().filter(|p| p.set_id == set_id && hits.is_placement_live(p)) {
        let Some(a) = p.applied.iter().find(|a| a.member_id == MOMENT_HITNORMAL) else { continue };
        if moved.iter().any(|m| m.lane == a.lane) {
            continue;
        }
        let (SampleIdentity::Standard { set, .. }, Some(LaneSource::File(name))) = (&a.lane, hits.lane(&a.lane).map(|l| &l.source)) else {
            continue;
        };
        let extension = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        let bytes = std::fs::read(resolve_file(name)?).map_err(|_| format!("Could not read {name}. Check that another program is not using it."))?;
        moved.push(MovedHitnormal { lane: a.lane.clone(), bank: set_word(*set).to_string(), extension, bytes });
    }
    Ok(moved)
}

/// A snapshot set's hits at `gain`: `(member_id, lane, volume)`.
pub fn member_hits(set: &SoundSet, gain: i32) -> Result<Vec<MemberHit>, String> {
    placement_hits(set, gain)
        .into_iter()
        .zip(&set.members)
        .map(|((key, volume), m)| {
            let lane = lane_identity(&key).ok_or_else(|| format!("{} is not a sample file name", m.lane.name))?;
            Ok((m.id.clone(), lane, volume))
        })
        .collect()
}

/// The hits one placement plays from `set` (on its mapset files) at `gain`, carrying along its
/// moved hitnormal on `moved` lanes when the set has no hitnormal of its own.
pub fn placement_member_hits(
    set: &SoundSet,
    gain: i32,
    placement: &SoundSetPlacement,
    moved: &BTreeMap<SampleIdentity, SampleIdentity>,
) -> Result<Vec<MemberHit>, String> {
    let mut hits = member_hits(set, gain)?;
    if !hits.iter().any(|(_, lane, _)| is_hitnormal(lane))
        && let Some(a) = placement.applied.iter().find(|a| a.member_id == MOMENT_HITNORMAL)
    {
        hits.push((MOMENT_HITNORMAL.to_string(), moved.get(&a.lane).cloned().unwrap_or_else(|| a.lane.clone()), a.volume));
    }
    Ok(hits)
}

/// Plans a placement's snapshot and optional D6b moment hitnormal move. If a reused `previous`
/// snapshot clashes with a different hitnormal file on disk at the set's index, clears `previous`
/// and replans once against `files`/`used`. Only builds `SnapshotEntry` when `!writes.is_empty()`.
pub fn plan_placement_snapshot(
    set: &SoundSet,
    audio: &str,
    files: &[String],
    used: &BTreeSet<u32>,
    previous: &mut Option<SoundSet>,
    own_hitnormal: Option<&HitnormalAsset>,
    existing: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<PlannedPlacementSnapshot, String> {
    let set_has_hitnormal = set.members.iter().any(|m| m.slot.ends_with("-hitnormal"));
    loop {
        let snapshot = plan_snapshot(set, files, used, previous.as_ref(), existing).map_err(|e| format!("{}: {e}", set.name))?;
        let mut writes = snapshot.files.clone();
        let mut extra_name = None;
        if let Some(asset) = own_hitnormal {
            let index = match read_sample_file_name(&snapshot.set.members[0].lane.name) {
                Some(SampleIdentity::Standard { index, .. }) => index.get(),
                _ => return Err("The set's files have no sample index.".into()),
            };
            let name = format!("{}-hitnormal{index}.{}", asset.bank, asset.extension);
            match existing(&name) {
                Some(on_disk) if sha256_hex(&on_disk) == sha256_hex(&asset.bytes) => {}
                Some(_) if snapshot.files.is_empty() && previous.is_some() => {
                    *previous = None;
                    continue;
                }
                _ => writes.push((name.clone(), asset.bytes.clone())),
            }
            extra_name = Some(name);
        }
        let hits = member_hits(&snapshot.set, 100)?;
        let hitnormal = match (&extra_name, set_has_hitnormal) {
            (_, true) => HitnormalRule::ReplaceWithSet,
            (Some(name), false) => HitnormalRule::Reindex(read_sample_file_name(name).ok_or("The copied hitnormal has no sample name.")?),
            (None, false) => HitnormalRule::Keep,
        };
        let entry = (!writes.is_empty()).then(|| {
            let extra_file = extra_name.iter().map(|name| SnapshotFile {
                member_id: MOMENT_HITNORMAL.into(),
                name: name.clone(),
                sha256: sha256_hex(&own_hitnormal.expect("an extra file has bytes").bytes),
            });
            SnapshotEntry {
                set_id: set.id.clone(),
                audio: audio.to_string(),
                files: snapshot
                    .set
                    .members
                    .iter()
                    .map(|m| SnapshotFile { member_id: m.id.clone(), name: m.lane.name.clone(), sha256: sha256_hex(&m.audio) })
                    .chain(extra_file)
                    .collect(),
                done: false,
            }
        });
        return Ok(PlannedPlacementSnapshot { snapshot, writes, entry, extra_name, hits, hitnormal });
    }
}

/// Plans an Update / Volume / Reset snapshot with all moved hitnormals (D6b).
///
/// Only retries internally with `*previous = None` when `snapshot.files.is_empty()` (the set was
/// actually reused from `previous`); if `!snapshot.files.is_empty()` and a concurrent file appeared
/// on disk at `index`, the file is added to `writes` so the caller's outer disk-race retry re-reads
/// fresh `files` and `used` instead of splitting set and moved hitnormal across mismatched indices.
#[allow(clippy::too_many_arguments)]
pub fn plan_update_snapshot(
    set: &SoundSet,
    audio: &str,
    files: &[String],
    used: &BTreeSet<u32>,
    previous: &mut Option<SoundSet>,
    moved: &[MovedHitnormal],
    build_entry: bool,
    existing: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<PlannedUpdateSnapshot, String> {
    loop {
        let snapshot = plan_snapshot(set, files, used, previous.as_ref(), existing).map_err(|e| format!("{}: {e}", set.name))?;
        member_hits(&snapshot.set, 100)?;
        let index = match snapshot.set.members.first().and_then(|m| read_sample_file_name(&m.lane.name)) {
            Some(SampleIdentity::Standard { index, .. }) => index.get(),
            _ => return Err("The set's files have no sample index.".into()),
        };
        let mut writes = snapshot.files.clone();
        let mut lanes = BTreeMap::new();
        let mut extra: Vec<(String, &Vec<u8>)> = Vec::new();
        let mut clash_on_reused = false;
        let mut occupied = used.clone();
        occupied.extend(files.iter().filter_map(|f| folder_index(f)));
        occupied.extend(snapshot.set.members.iter().filter_map(|m| folder_index(&m.lane.name)));
        for item in moved {
            let mut at = index;
            let name = loop {
                let name = format!("{}-hitnormal{at}.{}", item.bank, item.extension);
                match (extra.iter().find(|(n, _)| *n == name), existing(&name)) {
                    // Another moved hitnormal with the same sound: one file.
                    (Some((_, planned)), _) if *planned == &item.bytes => break name,
                    // Already in the mapset with this sound.
                    (None, Some(on_disk)) if sha256_hex(&on_disk) == sha256_hex(&item.bytes) => break name,
                    // Never overwritten: a reused snapshot is copied again whole at a new index.
                    (None, Some(_)) if at == index && snapshot.files.is_empty() && previous.is_some() => {
                        clash_on_reused = true;
                        break name;
                    }
                    // Fresh snapshot hit a concurrent external file at `index`: queue write so
                    // outer disk-race check re-reads fresh folder listing instead of splitting.
                    (None, Some(_)) if at == index && !snapshot.files.is_empty() => {
                        writes.push((name.clone(), item.bytes.clone()));
                        break name;
                    }
                    (None, None) => {
                        writes.push((name.clone(), item.bytes.clone()));
                        break name;
                    }
                    // Taken by another sound: this hitnormal gets its own index.
                    _ => {
                        at = (2u32..).find(|i| !occupied.contains(i)).expect("an index is free");
                        occupied.insert(at);
                    }
                }
            };
            let target = read_sample_file_name(&name).ok_or("The moved hitnormal has no sample name.")?;
            lanes.insert(item.lane.clone(), target);
            if !extra.iter().any(|(n, _)| *n == name) {
                extra.push((name, &item.bytes));
            }
        }
        if clash_on_reused {
            *previous = None;
            continue;
        }
        let entry = (build_entry && !writes.is_empty()).then(|| SnapshotEntry {
            set_id: set.id.clone(),
            audio: audio.to_string(),
            files: snapshot
                .set
                .members
                .iter()
                .map(|m| SnapshotFile { member_id: m.id.clone(), name: m.lane.name.clone(), sha256: sha256_hex(&m.audio) })
                .chain(extra.iter().map(|(name, bytes)| SnapshotFile {
                    member_id: MOMENT_HITNORMAL.into(),
                    name: name.clone(),
                    sha256: sha256_hex(bytes.as_slice()),
                }))
                .collect(),
            done: false,
        });
        let extra_names = extra.into_iter().map(|(name, _)| name).collect();
        return Ok(PlannedUpdateSnapshot { set: snapshot.set, writes, entry, lanes, extra_names });
    }
}

/// Builds the placement-update tuples for `Composer::update_placements` during Update or Volume.
pub fn plan_rerender_updates(
    placements: &[SoundSetPlacement],
    snapshot: &SoundSet,
    digest: &str,
    lanes: &BTreeMap<SampleIdentity, SampleIdentity>,
    only: Option<(u64, i32)>,
    wrote: bool,
) -> Result<Vec<PlacementUpdate>, String> {
    placements
        .iter()
        .filter(|p| match only {
            None => true,
            Some((id, _)) => p.id == id || (wrote && p.set_digest == digest),
        })
        .map(|p| {
            let gain = only.filter(|(id, _)| *id == p.id).map_or(p.gain, |(_, gain)| gain);
            Ok((p.id, digest.to_string(), gain, placement_member_hits(snapshot, gain, p, lanes)?))
        })
        .collect()
}

/// Formats the status-line suffix when hand-placed hitnormals kept a set's new hitnormal out.
pub fn format_kept_hitnormals_note(kept: &[f64]) -> String {
    if kept.is_empty() { String::new() } else { format!(" Kept your own hitnormal at {}.", kept.iter().map(|ms| clock(*ms)).collect::<Vec<_>>().join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::audio_checksum;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_hitsounding::sound_sets::{Kept, SetLane, SetMember, SetSource};

    fn wav(frame: i16) -> Vec<u8> {
        let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
        wav.extend(frame.to_le_bytes());
        wav
    }

    fn clap_set(name_on_disk: &str) -> SoundSet {
        SoundSet {
            id: "9e7b1d18-3186-4778-9a6a-b6baef95cbe7".into(),
            name: "Clap only".into(),
            members: vec![SetMember {
                id: "aaaaaaaa-0000-4000-8000-000000000000".into(),
                original_key: "BeatmapFile|drum-hitclap.wav".into(),
                lane: SetLane { source: SetSource::File, name: name_on_disk.into(), missing: false, kept: Kept::default() },
                slot: "drum-hitclap".into(),
                volume: 80,
                audio: wav(4000),
                kept: Kept::default(),
            }],
            library_id: None,
            kept: Kept::default(),
        }
    }

    #[test]
    fn reused_snapshot_with_d6b_clash_retries_at_fresh_index_and_clears_previous() {
        let set = clap_set("drum-hitclap.wav");
        let audio = audio_checksum(&set);
        let mut previous = Some(clap_set("drum-hitclap2.wav"));
        let files = vec!["drum-hitclap2.wav".to_string(), "soft-hitnormal2.wav".to_string()];
        let moved = vec![MovedHitnormal {
            lane: SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) },
            bank: "soft".into(),
            extension: "wav".into(),
            bytes: wav(9000),
        }];
        let existing = |name: &str| match name {
            "drum-hitclap2.wav" => Some(wav(4000)),
            "soft-hitnormal2.wav" => Some(wav(1111)), // different bytes on disk -> clash!
            _ => None,
        };
        let planned = plan_update_snapshot(&set, &audio, &files, &BTreeSet::new(), &mut previous, &moved, true, &existing).unwrap();
        assert!(previous.is_none(), "clash on reused snapshot clears previous");
        assert_eq!(planned.set.members[0].lane.name, "drum-hitclap3.wav");
        assert_eq!(planned.extra_names, vec!["soft-hitnormal3.wav"]);
        assert!(planned.entry.is_some());
    }

    #[test]
    fn fresh_snapshot_concurrent_disk_file_at_index_queues_write_for_outer_retry_without_splitting() {
        let set = clap_set("drum-hitclap.wav");
        let audio = audio_checksum(&set);
        let mut previous = None;
        let files: Vec<String> = Vec::new();
        let moved = vec![MovedHitnormal {
            lane: SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(1) },
            bank: "soft".into(),
            extension: "wav".into(),
            bytes: wav(9000),
        }];
        // Simulate another program writing soft-hitnormal2.wav after `files` was listed.
        let existing = |name: &str| (name == "soft-hitnormal2.wav").then(|| wav(7777));
        let planned = plan_update_snapshot(&set, &audio, &files, &BTreeSet::new(), &mut previous, &moved, true, &existing).unwrap();
        assert_eq!(planned.set.members[0].lane.name, "drum-hitclap2.wav");
        assert_eq!(planned.extra_names, vec!["soft-hitnormal2.wav"], "must stay on index 2 so outer retry re-reads folder");
        assert!(planned.writes.iter().any(|(n, _)| n == "soft-hitnormal2.wav"));
    }

    #[test]
    fn reused_snapshot_and_dry_run_skip_snapshot_entry_construction() {
        let set = clap_set("drum-hitclap.wav");
        let audio = audio_checksum(&set);
        let mut previous = Some(clap_set("drum-hitclap2.wav"));
        let files = vec!["drum-hitclap2.wav".to_string()];
        let existing = |name: &str| (name == "drum-hitclap2.wav").then(|| wav(4000));
        let reused = plan_placement_snapshot(&set, &audio, &files, &BTreeSet::new(), &mut previous, None, &existing).unwrap();
        assert!(reused.writes.is_empty());
        assert!(reused.entry.is_none());

        let mut none_prev = None;
        let dry_run = plan_update_snapshot(&set, &audio, &[], &BTreeSet::new(), &mut none_prev, &[], false, &|_| None).unwrap();
        assert!(!dry_run.writes.is_empty());
        assert!(dry_run.entry.is_none(), "build_entry=false must skip SnapshotEntry hashing");
    }
}
