//! Portable drum kits and destination-independent conflict planning.
use crate::drums::{DrumMap, MAX_DAWSUDRUM_BYTES};
use dawsu_foundation::SampleIdentity;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_KIT_BYTES: usize = MAX_DAWSUDRUM_BYTES;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrumKit {
    pub name: String,
    pub map: DrumMap,
    pub lanes: BTreeMap<String, KitLane>,
    pub audio: BTreeMap<String, Vec<u8>>,
    pub defaults: BTreeMap<String, String>,
    pub silent_by_drum: bool,
    pub silent_rows: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitLane {
    pub identity: SampleIdentity,
    pub slot: Option<SampleIdentity>,
    pub file: Option<String>,
}

#[derive(Default, Clone, Debug)]
pub struct Occupancy {
    /// Actual leaf to SHA-256, or empty for a file that cannot be reused.
    pub files: BTreeMap<String, String>,
    pub reserved: BTreeSet<SampleIdentity>,
    /// Existing sample-to-slot bindings that can be kept when reloading the same sound.
    pub bindings: BTreeMap<SampleIdentity, SampleIdentity>,
    pub indexes: BTreeSet<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitPlan {
    pub kit: DrumKit,
    pub changes: Vec<String>,
    pub reuse: BTreeSet<String>,
}

mod codec;
mod planner;
pub use codec::{decode, encode};
pub use planner::plan;
#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/drum_kit/tests/mod.rs"]
mod tests;

use crate::drums::{MAX_AUDIO, MAX_AUDIO_BYTES, MAX_AUDIO_TOTAL, is_valid_drum_name};
use dawsu_foundation::Sound;

fn safe_leaf(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    let device = stem.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    !stem.trim().is_empty()
        && name.len() <= 255
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && !matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !["COM", "LPT"].iter().any(|prefix| device.strip_prefix(prefix).is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s)))
        && matches!(ext.to_ascii_lowercase().as_str(), "wav" | "ogg" | "mp3")
        && !name.to_ascii_lowercase().starts_with("vst-drum-")
}

fn valid_identity(id: &SampleIdentity) -> bool {
    match id {
        SampleIdentity::File(name) => safe_leaf(name),
        SampleIdentity::Standard { sound, index, .. } => matches!(sound, Sound::Hit(_)) && index.get() <= i32::MAX as u32,
    }
}

fn validate(kit: &DrumKit) -> Result<(), String> {
    kit.map.validate().map_err(|e| e.to_string())?;
    if !kit.map.audio.is_empty() || !is_valid_drum_name(&kit.name) || kit.name.chars().any(char::is_control) {
        return Err("Invalid Drum Kit name or nested audio.".into());
    }
    let ids: BTreeSet<_> = kit.map.rows.iter().map(|r| &r.id).collect();
    if kit.lanes.keys().chain(kit.defaults.keys()).chain(&kit.silent_rows).any(|id| !ids.contains(id))
        || kit.defaults.values().any(|s| crate::drums_row_defaults::choice_lane(s).is_none())
    {
        return Err("Unknown drum row or invalid row default.".into());
    }
    let mut bindings = BTreeMap::new();
    let mut used = BTreeSet::new();
    let mut guids = BTreeSet::new();
    for row in &kit.map.rows {
        if !guids.insert(row.id.to_ascii_lowercase()) {
            return Err("Duplicate drum row ID.".into());
        }
        for key in row.lane.iter().chain(&row.slot) {
            if !key.strip_prefix("BeatmapFile|").is_some_and(safe_leaf) && crate::drums_kits::osu_lane_of_key(key).is_none() {
                return Err(format!("{} has an unsafe lane key.", row.name));
            }
        }
        let bad = || format!("{} needs a valid sample. Render the drum to a file first.", row.name);
        let lane = kit.lanes.get(&row.id);
        if lane.is_some() != row.lane.is_some() {
            return Err(bad());
        }
        let Some(lane) = lane else { continue };
        if !valid_identity(&lane.identity)
            || lane.slot.as_ref().is_some_and(|s| !valid_identity(s) || s == &lane.identity)
            || bindings.insert(&lane.identity, lane).is_some_and(|old| old != lane)
        {
            return Err(bad());
        }
        match &lane.file {
            Some(name) if kit.audio.contains_key(name) => {
                used.insert(name);
            }
            None if matches!(lane.identity, SampleIdentity::Standard { .. })
                && row.lane.as_deref().is_some_and(|k| k.starts_with("Skin|"))
                && row
                    .lane
                    .as_deref()
                    .and_then(crate::drums_kits::osu_lane_of_key)
                    .is_some_and(|id| id == lane.identity || lane.slot.as_ref() == Some(&id)) => {}
            _ => return Err(bad()),
        }
    }
    let mut names = BTreeSet::new();
    if used.len() != kit.audio.len()
        || kit.audio.len() > MAX_AUDIO
        || kit.audio.iter().any(|(n, b)| !safe_leaf(n) || !names.insert(n.to_lowercase()) || b.is_empty() || b.len() > MAX_AUDIO_BYTES)
        || kit.audio.values().map(Vec::len).sum::<usize>() > MAX_AUDIO_TOTAL
    {
        return Err("Invalid, unreferenced or oversized Drum Kit audio.".into());
    }
    Ok(())
}
