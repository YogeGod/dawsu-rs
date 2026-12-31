//! The mapper's own default osu! hitsound for single rows of one drum map, over the drum sound
//! defaults of [`crate::drums_kits`]. One allocator serves the preview, Apply, Rebuild and loading.

use crate::drums::{DrumFamily, DrumMap, DrumRow};
use crate::drums_kits::{DrumSoundTable, changed_family_lanes, osu_lane_key};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use std::collections::{BTreeMap, HashSet};

/// Drum map id, then [`row_choice_key`], to the name of an osu! hitsound (`soft-hitclap2`).
pub type DrumRowChoices = BTreeMap<String, BTreeMap<String, String>>;

/// The id every auto-detected drum map had in older versions, so it says nothing about which one it
/// is. The rows of a detected drum map are numbered in the order they were found.
pub const AUTO_DETECTED_KIT_ID: &str = "d0000000-0000-4000-8000-000000000001";
/// How the id of each row that Auto-detect made starts.
pub const DETECTED_ROW_PREFIX: &str = "d0000001-0000-4000-8000-";
/// The highest custom index a choice can name, as in Drum Map Setup's osu! lane list.
const MAX_INDEX: u32 = 99;

/// What a row's own default is stored under: its id. The next Auto-detect can give the number of a
/// detected row to another drum, so there the name belongs to it.
pub fn row_choice_key(map: &DrumMap, row: &DrumRow) -> String {
    let is_detected = map.id == AUTO_DETECTED_KIT_ID || row.id.starts_with(DETECTED_ROW_PREFIX);
    if is_detected { format!("{}|{}", row.id, row.name.to_lowercase()) } else { row.id.clone() }
}

/// Reads `soft-hitclap2`. Index 1 is the mapset's file without a number, which no default gives out.
pub(crate) fn choice_lane(name: &str) -> Option<SampleIdentity> {
    let key = format!("Skin|{name}");
    let lane = DrumFamily::osu_lane_of_key(&key)?;
    let SampleIdentity::Standard { index, .. } = &lane else { return None };
    (index.get() != 1 && index.get() <= MAX_INDEX && osu_lane_key(&lane).as_deref() == Some(key.as_str())).then_some(lane)
}

/// Drops what an old or edited preferences file has that is no osu! hitsound.
pub fn clean_row_choices(choices: &mut DrumRowChoices) {
    for rows in choices.values_mut() {
        rows.retain(|_, name| choice_lane(name).is_some());
    }
    choices.retain(|_, rows| !rows.is_empty());
}

impl DrumSoundTable {
    /// The same table with the mapper's choices for single rows.
    pub fn with_row_choices(mut self, choices: DrumRowChoices) -> Self {
        self.rows = choices;
        self
    }

    /// The mapper's own default of `row`, if there is one.
    pub fn row_choice(&self, map: &DrumMap, row: &DrumRow) -> Option<SampleIdentity> {
        self.rows.get(&map.id)?.get(&row_choice_key(map, row)).and_then(|name| choice_lane(name))
    }
}

/// `wanted` when it is free, else the first free index of the same sound.
fn free_lane(wanted: &SampleIdentity, used: &HashSet<SampleIdentity>) -> SampleIdentity {
    let SampleIdentity::Standard { set, sound, .. } = *wanted else { return wanted.clone() };
    std::iter::once(0)
        .chain(2..)
        .map(|index| SampleIdentity::Standard { set, sound, index: CustomIndex::new(index) })
        .find(|lane| !used.contains(lane))
        .expect("custom indexes never run out")
}

/// The default osu! hitsound of each of `rows` (indexes into the drum map), all different and none
/// in `taken`. The family rule is worked out for all of them first, so a row with a default of its
/// own never changes what a row without one gets.
pub fn default_lanes_for_rows(map: &DrumMap, rows: &[usize], taken: &HashSet<SampleIdentity>, table: &DrumSoundTable) -> Vec<SampleIdentity> {
    let names: Vec<_> = rows.iter().map(|&i| map.rows[i].drum_name()).collect();
    let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
    let mut lanes = DrumFamily::osu_lanes_with(&names, taken, table);
    let choices: Vec<Option<SampleIdentity>> = rows.iter().map(|&i| table.row_choice(map, &map.rows[i])).collect();
    let mut used = taken.clone();
    used.extend(lanes.iter().zip(&choices).filter(|(_, choice)| choice.is_none()).map(|(lane, _)| lane.clone()));
    // Every choice that is free keeps its index before a busy one looks for another.
    let mut busy = Vec::new();
    for (at, choice) in choices.into_iter().enumerate() {
        let Some(choice) = choice else { continue };
        if used.insert(choice.clone()) {
            lanes[at] = choice;
        } else {
            busy.push((at, choice));
        }
    }
    for (at, choice) in busy {
        lanes[at] = free_lane(&choice, &used);
        used.insert(lanes[at].clone());
    }
    lanes
}

/// The osu! hitsound the mapper chose for the drum family of each of `rows`, for the first row that
/// asks for it. `None` for a row with a default of its own or on a dawsu! default.
pub fn chosen_family_lanes(map: &DrumMap, rows: &[usize], table: &DrumSoundTable) -> Vec<Option<SampleIdentity>> {
    let names: Vec<_> = rows.iter().map(|&i| map.rows[i].drum_name()).collect();
    let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
    let mut seen = HashSet::new();
    let asked = changed_family_lanes(&names, table).into_iter().zip(rows);
    asked.map(|(lane, &i)| lane.filter(|_| table.row_choice(map, &map.rows[i]).is_none()).filter(|lane| seen.insert(lane.clone()))).collect()
}

/// What to store when the mapper picks `sound` for `row`: its first index that no other row of the
/// drum map has as its default, so the pick moves no other row.
pub fn row_choice_for(map: &DrumMap, row: usize, (set, sound): (SampleSet, Hitsound), table: &DrumSoundTable) -> String {
    let all: Vec<usize> = (0..map.rows.len()).collect();
    let lanes = default_lanes_for_rows(map, &all, &HashSet::new(), table);
    let used: HashSet<SampleIdentity> = lanes.into_iter().enumerate().filter(|(i, _)| *i != row).map(|(_, lane)| lane).collect();
    let wanted = SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) };
    crate::rules::lane_name(&free_lane(&wanted, &used))
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/drums_row_defaults.rs"]
mod tests;
