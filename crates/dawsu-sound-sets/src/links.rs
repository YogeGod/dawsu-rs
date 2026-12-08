//! Placed sets in the map: the link record kept in dawsu!'s project, which placements still link
//! something, and small placement helpers.

use dawsu_foundation::{SampleIdentity, digest::sha256_hex};
use serde::{Deserialize, Serialize};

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
