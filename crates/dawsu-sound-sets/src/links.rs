//! Placed sets in the map: the link record kept in dawsu!'s project, which placements still link
//! something, and small placement helpers.

use dawsu_foundation::{SampleIdentity, digest::sha256_hex};
use dawsu_hitsounding::rules::{MINIMUM_PLAYED_VOLUME, lane_identity, project_lane_key};
use dawsu_hitsounding::sound_sets::{Applied, SoundSetPlacement};
use dawsu_hitsounding::{Hitsounds, Moment, MomentId};
use dawsu_osu_format::{LineId, OsuFile};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------- the links in the project

/// The sound set links of the last Save, kept in dawsu!'s project (`SessionSettings.sound_sets`;
/// older builds drop the field, so the links are lost but the hits stay). Like the left-out
/// moments, a record is staged before the `.osu` write and promoted after it, and names each
/// placement's moment by its object's ordinal in the written file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Links {
    pub current: Option<LinkRecord>,
    pub pending: Option<LinkRecord>,
    pub before: Option<String>,
    /// The record of the opened map when osu! saved it since, made out of `current`. Never stored.
    #[serde(skip)]
    followed: Option<LinkRecord>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkRecord {
    pub map_digest: String,
    pub placements: Vec<PlacementRecord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlacementRecord {
    pub id: u64,
    pub set_id: String,
    pub set_digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_digest: Option<String>,
    pub gain: i32,
    /// The moment's object by its ordinal in the written file, and its slider node; none for a
    /// moment with no object, found again by its time and hits.
    pub object: Option<usize>,
    pub node: Option<usize>,
    pub time_bits: u64,
    pub applied: Vec<AppliedRecord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppliedRecord {
    pub member_id: String,
    pub lane: String,
    pub volume: i32,
    pub added: bool,
}

impl Links {
    pub fn for_digest(&self, digest: &str) -> Option<&LinkRecord> {
        self.pending
            .as_ref()
            .filter(|record| record.map_digest == digest && self.before.as_deref() != Some(digest))
            .or_else(|| self.current.as_ref().filter(|record| record.map_digest == digest))
            .or_else(|| self.followed.as_ref().filter(|record| record.map_digest == digest))
    }

    /// Holds `record`, the links as they are on the opened map, unless that map has a stored one.
    /// The next Save starts from it.
    pub fn follow(&mut self, record: LinkRecord) {
        if self.for_digest(&record.map_digest).is_none() {
            self.followed = Some(record);
        }
    }

    /// True when no revision holds a link.
    pub fn is_empty(&self) -> bool {
        self.current.iter().chain(self.pending.iter()).all(|record| record.placements.is_empty())
    }

    /// Before writing `before`'s replacement: the record for the new file waits until it is written.
    pub fn stage(&mut self, before: &[u8], after: LinkRecord) {
        let digest = sha256_hex(before);
        if let Some(current) = self.for_digest(&digest) {
            self.current = Some(current.clone());
        }
        self.before = Some(digest);
        self.pending = Some(after);
        self.followed = None;
    }

    /// After the write: the staged record is the current one when it names the written bytes.
    pub fn promote(&mut self, written: &[u8]) {
        let digest = sha256_hex(written);
        if self.pending.as_ref().is_some_and(|pending| pending.map_digest == digest) {
            self.current = self.pending.take();
            self.before = None;
        }
    }

    /// When the map bytes are unchanged there is nothing to wait for.
    pub fn set_current(&mut self, record: LinkRecord) {
        self.current = Some(record);
        self.pending = None;
        self.before = None;
        self.followed = None;
    }

    /// Notes that the mapper chose Keep for `set_id` at `digest` on every link record.
    pub fn accept_version(&mut self, set_id: &str, digest: &str) {
        for record in self.current.iter_mut().chain(self.pending.iter_mut()).chain(self.followed.iter_mut()) {
            accept_placement_records(&mut record.placements, set_id, digest);
        }
    }
}

/// Marks every placement record of `set_id` as accepting library version `digest`.
pub fn accept_placement_records(records: &mut [PlacementRecord], set_id: &str, digest: &str) {
    for r in records.iter_mut().filter(|r| r.set_id == set_id) {
        r.accepted_digest = Some(digest.to_string());
    }
}

impl LinkRecord {
    pub fn is_empty(&self) -> bool {
        self.placements.is_empty()
    }
}

pub fn location(place: dawsu_hitsounding::Place) -> Option<(dawsu_osu_format::LineId, Option<usize>)> {
    use dawsu_hitsounding::Place;
    match place {
        Place::Circle(id) | Place::SpinnerEnd(id) => Some((id.line(), None)),
        Place::SliderNode { object, node } => Some((object.line(), Some(node))),
        Place::NoObject => None,
    }
}

/// A placement whose added hits were all deleted (or whose lanes were removed) links nothing any more.
pub fn placement_is_live(drawn: &dawsu_hitsounding::Hitsounds, p: &dawsu_hitsounding::sound_sets::SoundSetPlacement) -> bool {
    let added: Vec<_> = p.applied.iter().filter(|a| a.added).collect();
    added.is_empty() || added.iter().any(|a| drawn.moment(p.moment).has_hit(&a.lane))
}

/// How many of `drawn`'s placements still link something.
pub fn live_placements(drawn: &dawsu_hitsounding::Hitsounds) -> usize {
    drawn.placements().iter().filter(|p| placement_is_live(drawn, p)).count()
}

/// The custom index a folder file's name holds, whatever its extension.
pub fn folder_index(name: &str) -> Option<u32> {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    match dawsu_hitsounding::rules::read_sample_file_name(&format!("{stem}.wav"))? {
        SampleIdentity::Standard { index, .. } => Some(index.get()),
        SampleIdentity::File(_) => None,
    }
}

pub fn is_hitnormal(lane: &SampleIdentity) -> bool {
    matches!(lane, SampleIdentity::Standard { sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Normal), .. })
}

/// A song time as `mm:ss.mmm`, for messages.
pub fn clock(ms: f64) -> String {
    let rounded = ms.round().max(0.0) as u64;
    format!("{:02}:{:02}.{:03}", rounded / 60_000, rounded % 60_000 / 1000, rounded % 1000)
}

/// Sorted, deduplicated set ids that have at least one live placement in `hits`.
pub fn placed_set_ids(hits: &Hitsounds) -> Vec<String> {
    let mut ids: Vec<String> = hits.placements().iter().filter(|p| hits.is_placement_live(p)).map(|p| p.set_id.clone()).collect();
    ids.sort();
    ids.dedup();
    ids
}

/// Validates a sound-set placement volume percentage (5–100%).
pub fn validate_placement_gain(gain: i32) -> Result<(), String> {
    if gain < MINIMUM_PLAYED_VOLUME {
        return Err(format!("Volume must be at least {MINIMUM_PLAYED_VOLUME}%."));
    }
    if gain > 100 {
        return Err("Volume can be at most 100%.".into());
    }
    Ok(())
}

/// The record of `drawn`'s placements for `out`, the file this Save writes from `base`. In HS mode
/// a moment with no object is bound to the circle its group became (`circles`, by group time).
pub fn build_links(
    drawn: &Hitsounds,
    base: &OsuFile,
    out: &OsuFile,
    circles: &BTreeMap<i64, LineId>,
    hs: bool,
    kept: &[PlacementRecord],
    accepted: &BTreeMap<String, String>,
) -> LinkRecord {
    let ordinals: HashMap<_, _> = out.hit_objects().iter().enumerate().map(|(i, o)| (o.line(), i)).collect();
    let placements = drawn
        .placements()
        .iter()
        .filter(|p| placement_is_live(drawn, p))
        .map(|p| {
            let moment = drawn.moment(p.moment);
            let bound = location(moment.place())
                .or_else(|| if hs { circles.get(&dawsu_hitsounding::hs::hs_group_time(base, moment.time())).map(|line| (*line, None)) } else { None })
                .and_then(|(line, node)| Some((*ordinals.get(&line)?, node)));
            PlacementRecord {
                id: p.id,
                set_id: p.set_id.clone(),
                set_digest: p.set_digest.clone(),
                // Keep this session, unless the placement has since been updated to that version.
                accepted_digest: accepted.get(&p.set_id).filter(|d| **d != p.set_digest).cloned().or_else(|| p.accepted_digest.clone()),
                gain: p.gain,
                object: bound.map(|b| b.0),
                node: bound.and_then(|b| b.1),
                time_bits: moment.time().ms().to_bits(),
                applied: p
                    .applied
                    .iter()
                    .map(|a| AppliedRecord { member_id: a.member_id.clone(), lane: project_lane_key(&a.lane), volume: a.volume, added: a.added })
                    .collect(),
            }
        })
        .chain(kept.iter().cloned())
        .collect();
    LinkRecord { map_digest: sha256_hex(&out.to_bytes()), placements }
}

/// Outcome of matching saved project links against a reopened difficulty.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredLinks {
    /// Restored placements to apply when the map digest matched; `None` when the file changed
    /// outside dawsu! so the caller leaves existing placements untouched.
    pub placements: Option<Vec<SoundSetPlacement>>,
    /// Placements that could not be restored and stay kept in the project for future Saves (M3).
    pub kept: Vec<PlacementRecord>,
    /// User-facing warning when the map changed externally or some links could not be restored.
    pub warning: Option<String>,
}

/// Matches the project's saved link record against `file` and `hits` without mutating editor state.
/// When osu! saved the file since the last Save here, and moved all or a later part of it by `step`
/// ms, a link comes back only where exactly one hit can be the one it was on.
pub fn restore_links(file: &OsuFile, hits: &Hitsounds, links: &Links, step: i64) -> RestoredLinks {
    let digest = sha256_hex(file.original_bytes());
    let same_file = links.for_digest(&digest);
    // After a Save that was cut off before osu! saved, nothing says which side osu! had.
    let Some(record) = same_file.or(links.current.as_ref().filter(|record| links.before.is_none() && !record.is_empty())) else {
        let kept = links.current.as_ref().or(links.pending.as_ref()).map(|r| r.placements.clone()).unwrap_or_default();
        let warning = (!kept.is_empty()).then(|| {
            "The difficulty changed outside dawsu!, so its saved hit links were not restored. The hits stay; the project keeps the links.".to_string()
        });
        return RestoredLinks { placements: None, kept, warning };
    };
    let objects = file.hit_objects();
    let mut restored: Vec<SoundSetPlacement> = Vec::new();
    let mut kept = Vec::new();
    let mut missing = Vec::new();
    for saved in &record.placements {
        let time = f64::from_bits(saved.time_bits);
        let applied = saved
            .applied
            .iter()
            .map(|a| Some(Applied { member_id: a.member_id.clone(), lane: lane_identity(&a.lane)?, volume: a.volume, added: a.added }))
            .collect::<Option<Vec<_>>>();
        let holds = |m: &Moment, applied: &[Applied]| {
            let mut added = applied.iter().filter(|a| a.added).peekable();
            added.peek().is_none() || added.any(|a| m.has_hit(&a.lane))
        };
        let found = applied.and_then(|applied| {
            let moment = match saved.object {
                _ if same_file.is_none() => {
                    let stayed = saved.object.filter(|_| step != 0).and_then(|number| only_match(hits, saved, &applied, 0, Some(objects.get(number)?.line())));
                    stayed.or_else(|| only_match(hits, saved, &applied, step, None)).or_else(|| only_match(hits, saved, &applied, 0, None))
                }
                Some(ordinal) => {
                    let line = objects.get(ordinal)?.line();
                    // A kept record's ordinal may name another object now, so the time must match too.
                    hits.moments()
                        .iter()
                        .position(|m| location(m.place()) == Some((line, saved.node)) && (m.time().ms() - time).abs() < 1.0 && holds(m, &applied))
                }
                None => hits
                    .moments()
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| (m.time().ms() - time).abs() < 1.0 && holds(m, &applied))
                    .min_by(|(_, a), (_, b)| (a.time().ms() - time).abs().total_cmp(&(b.time().ms() - time).abs()))
                    .map(|(i, _)| i),
            }?;
            // Records kept from an earlier open may share an id with a newer placement.
            let id = if restored.iter().any(|p| p.id == saved.id) { restored.iter().map(|p| p.id).max().unwrap_or(0) + 1 } else { saved.id };
            Some(SoundSetPlacement {
                id,
                set_id: saved.set_id.clone(),
                set_digest: saved.set_digest.clone(),
                accepted_digest: saved.accepted_digest.clone(),
                moment: MomentId(moment),
                gain: saved.gain,
                applied,
            })
        });
        match found {
            Some(placement) => restored.push(placement),
            None => {
                missing.push(clock(time));
                kept.push(saved.clone());
            }
        }
    }
    let warning = (!missing.is_empty())
        .then(|| format!("Link not restored for the saved hit placed at {}: its hits changed. The hits stay; the project keeps the link.", missing.join(", ")));
    RestoredLinks { placements: Some(restored), kept, warning }
}

/// The one moment of a file that osu! saved since that `saved` can be on, only on the object at
/// `line` when that is given. A link on an object moves with the map by `step` ms; loose hits are
/// not in the map, so they and their links stay.
fn only_match(hits: &Hitsounds, saved: &PlacementRecord, applied: &[Applied], step: i64, line: Option<LineId>) -> Option<usize> {
    let time = f64::from_bits(saved.time_bits) + if saved.object.is_some() { step as f64 } else { 0.0 };
    let adds = applied.iter().any(|a| a.added);
    let mut found = hits.moments().iter().enumerate().filter(|(_, m)| {
        let same_place = match location(m.place()) {
            Some((on, node)) => saved.object.is_some() && node == saved.node && line.is_none_or(|line| line == on),
            None => saved.object.is_none(),
        };
        same_place && (m.time().ms() - time).abs() <= 1.0 && applied.iter().any(|a| (a.added || !adds) && m.has_hit(&a.lane))
    });
    let (index, _) = found.next()?;
    found.next().is_none().then_some(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};

    #[test]
    fn validate_placement_gain_checks_bounds() {
        assert!(validate_placement_gain(4).is_err());
        assert!(validate_placement_gain(5).is_ok());
        assert!(validate_placement_gain(100).is_ok());
        assert!(validate_placement_gain(101).is_err());
    }

    #[test]
    fn build_and_restore_links_handles_match_and_external_edit_mismatch() {
        let raw = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,8,3:0:2:60:\n";
        let file = OsuFile::read(raw.to_vec()).file;
        let folder = vec!["drum-hitnormal2.wav".to_string(), "drum-hitclap2.wav".to_string()];
        let dawsu_hitsounding::Decompiled::Done(mut hits) = dawsu_hitsounding::decompile(&file, &folder, &|| false, &mut |_, _| {}) else {
            panic!("decompile");
        };
        let clap = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(2) };
        hits.place_sound_set(MomentId(0), "set-1", "digest-1", 100, &[("m1".into(), clap.clone(), 60)]);

        let record = build_links(&hits, &file, &file, &BTreeMap::new(), false, &[], &BTreeMap::new());
        assert_eq!(record.placements.len(), 1);
        assert_eq!(record.placements[0].applied[0].lane, "Standard|drum-hitclap2.wav");

        let mut links = Links::default();
        links.set_current(record);
        let restored = restore_links(&file, &hits, &links, 0);
        assert_eq!(restored.placements.as_ref().map(Vec::len), Some(1));
        assert!(restored.kept.is_empty());
        assert!(restored.warning.is_none());

        // osu! saved the map and left the hit alone: the link is back.
        let read = |text: String| {
            let file = OsuFile::read(text.into_bytes()).file;
            let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&file, &folder, &|| false, &mut |_, _| {}) else {
                panic!("decompile");
            };
            (file, hits)
        };
        let text = std::str::from_utf8(raw).unwrap();
        let object = "256,192,1000,1,8,3:0:2:60:\n";
        let on = |restored: &RestoredLinks| restored.placements.as_ref().map(|p| p.iter().map(|p| p.moment.0).collect::<Vec<_>>());
        let (changed, now) = read(text.replace(object, &format!("100,100,500,1,0,0:0:0:0:\n{object}")));
        let followed = restore_links(&changed, &now, &links, 0);
        assert_eq!((on(&followed), followed.kept.len(), followed.warning), (Some(vec![1]), 0, None));
        assert_eq!(on(&restore_links(&changed, &now, &links, 300)), Some(vec![1]), "others moved, and it has another number");
        let (moved, now) = read(text.replace(",1000,", ",1006,"));
        assert_eq!(on(&restore_links(&moved, &now, &links, 6)), Some(vec![0]));
        let (later, now) = read(format!("{text}100,100,2300,1,0,0:0:0:0:\n"));
        assert_eq!(on(&restore_links(&later, &now, &links, 300)), Some(vec![0]), "only a later part moved");

        // Where it is not certain, the link stays kept and is named: another time, another sound,
        // two hits that could be it, no object any more.
        for changed in [text.replace(",1000,", ",1006,"), text.replace(",8,3:0:2:60:", ",0,3:0:0:60:"), format!("{text}{object}"), text.replace(object, "")] {
            let (changed, now) = read(changed);
            let missed = restore_links(&changed, &now, &links, 0);
            assert_eq!((on(&missed), missed.kept.len()), (Some(vec![]), 1));
            assert!(missed.warning.as_deref().is_some_and(|w| w.contains("Link not restored") && w.contains("00:01.000")), "{:?}", missed.warning);
        }

        // A Save was cut off before osu! saved: nothing is guessed.
        let mut cut_off = links.clone();
        cut_off.stage(raw, LinkRecord { map_digest: "new".into(), placements: Vec::new() });
        let mismatch = restore_links(&changed, &now, &cut_off, 0);
        assert!(mismatch.placements.is_none());
        assert_eq!(mismatch.kept.len(), 1);
        assert!(mismatch.warning.as_deref().is_some_and(|w| w.contains("changed outside dawsu!")));

        // Accepting a version updates both current and pending records.
        links.accept_version("set-1", "digest-2");
        assert_eq!(links.current.as_ref().unwrap().placements[0].accepted_digest.as_deref(), Some("digest-2"));
    }
}
