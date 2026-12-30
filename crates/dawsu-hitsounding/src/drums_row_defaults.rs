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
mod tests {
    use super::*;
    use crate::drums::DrumKind;
    use crate::test_hits::std as lane;
    use Hitsound::{Clap, Finish, Normal};
    use SampleSet::{Drum, Soft};

    fn row(id: &str, name: &str) -> DrumRow {
        DrumRow {
            id: id.into(),
            name: name.into(),
            lane: None,
            slot: None,
            midi_note: Some(38),
            choke_group: None,
            input_note: None,
            midi_channel: None,
            strength: None,
            input_velocity: None,
            snap_divisor: None,
            muted: false,
            piece: None,
            kind: DrumKind::from_name(name),
            color: None,
        }
    }

    fn map(names: &[&str]) -> DrumMap {
        let rows = names.iter().enumerate().map(|(i, name)| row(&format!("r{i}"), name)).collect();
        DrumMap { id: "kit".into(), name: "Kit".into(), rows, audio: Vec::new() }
    }

    fn table(choices: &[(&str, &str, &str)]) -> DrumSoundTable {
        let mut all = DrumRowChoices::new();
        for (map, row, name) in choices {
            all.entry((*map).into()).or_default().insert((*row).into(), (*name).into());
        }
        DrumSoundTable::default().with_row_choices(all)
    }

    fn lanes(map: &DrumMap, table: &DrumSoundTable, taken: &[SampleIdentity]) -> Vec<SampleIdentity> {
        let all: Vec<usize> = (0..map.rows.len()).collect();
        default_lanes_for_rows(map, &all, &taken.iter().cloned().collect(), table)
    }

    #[test]
    fn without_own_defaults_the_rows_follow_the_family_rules() {
        let kit = map(&["Kick", "Snare", "Snare Ghost", "Blorp"]);
        let names: Vec<&str> = kit.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(lanes(&kit, &DrumSoundTable::default(), &[]), DrumFamily::osu_lanes_with(&names, &HashSet::new(), &DrumSoundTable::default()));
    }

    /// The Snare, its Ghost and a second Ghost on one pitch: only the chosen one changes.
    #[test]
    fn a_rows_own_default_changes_no_other_row() {
        let kit = map(&["Kick", "Snare", "Snare Ghost", "Snare Ghost", "Crash", "Crash 2"]);
        let before = lanes(&kit, &DrumSoundTable::default(), &[]);
        for (at, _) in kit.rows.iter().enumerate() {
            let name = row_choice_for(&kit, at, (Drum, Finish), &DrumSoundTable::default());
            let after = lanes(&kit, &table(&[("kit", &kit.rows[at].id, &name)]), &[]);
            for (other, lane) in after.iter().enumerate() {
                if other == at {
                    assert_eq!(*lane, self::lane(Drum, Finish, 0));
                } else {
                    assert_eq!(*lane, before[other], "row {other} after a choice for row {at}");
                }
            }
        }
    }

    #[test]
    fn a_busy_choice_takes_the_next_index_and_a_free_one_keeps_its_own() {
        let kit = map(&["Kick", "Snare", "Bell", "Block"]);
        assert_eq!(row_choice_for(&kit, 2, (Drum, Normal), &DrumSoundTable::default()), "drum-hitnormal2", "the Kick has the first");
        let table = table(&[("kit", "r2", "drum-hitnormal"), ("kit", "r3", "drum-hitnormal2")]);
        let got = lanes(&kit, &table, &[]);
        assert_eq!(got[0], lane(Drum, Normal, 0));
        assert_eq!(got[3], lane(Drum, Normal, 2), "its own index, though the row above is still looking");
        assert_eq!(got[2], lane(Drum, Normal, 3));
        assert_eq!(lanes(&kit, &table, &[lane(Drum, Normal, 2)])[3], lane(Drum, Normal, 4), "a taken index is never given out");
        assert_eq!(got.iter().collect::<HashSet<_>>().len(), got.len());
    }

    #[test]
    fn two_rows_can_swap_their_sounds() {
        let kit = map(&["Kick", "Snare"]);
        let table = table(&[("kit", "r0", "soft-hitclap"), ("kit", "r1", "drum-hitnormal")]);
        assert_eq!(lanes(&kit, &table, &[]), [lane(Soft, Clap, 0), lane(Drum, Normal, 0)]);
    }

    #[test]
    fn a_choice_belongs_to_one_drum_map_and_survives_a_new_name() {
        let own = table(&[("kit", "r0", "soft-hitclap3")]);
        let mut kit = map(&["Kick"]);
        kit.rows[0].name = "Boom".into();
        assert_eq!(lanes(&kit, &own, &[]), [lane(Soft, Clap, 3)]);
        kit.id = "another".into();
        assert_eq!(own.row_choice(&kit, &kit.rows[0]), None);
        // The first row found in another mapset has the same id.
        let mut found = map(&["Kick"]);
        found.id = AUTO_DETECTED_KIT_ID.into();
        let own = table(&[(AUTO_DETECTED_KIT_ID, "r0|kick", "soft-hitclap3")]);
        assert_eq!(own.row_choice(&found, &found.rows[0]), Some(lane(Soft, Clap, 3)));
        found.rows[0].name = "Snare".into();
        assert_eq!(own.row_choice(&found, &found.rows[0]), None);
    }

    #[test]
    fn a_detected_row_keeps_its_default_by_number_and_name_in_its_own_drum_map() {
        let mut found = map(&["Kick", "Snare"]);
        for (n, row) in found.rows.iter_mut().enumerate() {
            row.id = format!("{DETECTED_ROW_PREFIX}{n:012x}");
        }
        let key = row_choice_key(&found, &found.rows[1]);
        let own = table(&[("kit", &key, "soft-hitclap3")]);
        found.rows.swap(0, 1);
        assert_eq!(own.row_choice(&found, &found.rows[0]), Some(lane(Soft, Clap, 3)), "it moves with its row");
        assert_eq!(own.row_choice(&found, &found.rows[1]), None);
        found.id = "another".into();
        assert_eq!(own.row_choice(&found, &found.rows[0]), None);
    }

    #[test]
    fn only_a_changed_family_sound_is_chosen_and_only_once() {
        let kit = map(&["Kick", "Kick 2", "Snare", "Ride", "Bell"]);
        let all = [0, 1, 2, 3, 4];
        assert_eq!(chosen_family_lanes(&kit, &all, &DrumSoundTable::default()), vec![None; 5]);
        let choices = [("kick", "normal-hitnormal"), ("ride", "drum-hitfinish")].map(|(id, name)| (id.to_owned(), name.to_owned()));
        let changed = DrumSoundTable::with_choices(&choices.into());
        let chosen = [Some(lane(SampleSet::Normal, Normal, 0)), None, None, Some(lane(Drum, Finish, 0)), None];
        assert_eq!(chosen_family_lanes(&kit, &all, &changed), chosen);
        let own = DrumRowChoices::from([("kit".to_owned(), BTreeMap::from([("r3".to_owned(), "soft-hitclap3".to_owned())]))]);
        assert_eq!(chosen_family_lanes(&kit, &all, &changed.with_row_choices(own))[3], None, "the row's own default goes first");
    }

    #[test]
    fn only_osu_hitsounds_are_kept() {
        let mut choices = DrumRowChoices::new();
        let bad = ["auto", "soft-hitclap1", "soft-hitclap02", "soft-hitclap100", "drum-sliderslide", "kick.wav", ""];
        choices.insert("a".into(), bad.iter().map(|name| (format!("row {name}"), (*name).to_string())).collect());
        choices.insert("b".into(), [("r".to_string(), "soft-hitclap99".to_string())].into());
        clean_row_choices(&mut choices);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices["b"]["r"], "soft-hitclap99");
    }
}
