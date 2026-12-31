use super::*;
use dawsu_hitsounding::drums::BUILTIN_DRUM_MAPS;

fn map(lanes: [&str; 2]) -> DrumMap {
    let mut map = read_dawsudrum(BUILTIN_DRUM_MAPS[0].1).unwrap();
    map.rows.truncate(2);
    for (row, lane) in map.rows.iter_mut().zip(lanes) {
        row.lane = Some(lane.into());
    }
    map
}

fn lanes_on_disk(unsaved: &UnsavedLanes, now: &DrumMap) -> Vec<String> {
    let json = unsaved.as_on_disk(Some(&write_dawsudrum(now).unwrap())).unwrap();
    read_dawsudrum(&json).unwrap().rows.into_iter().map(|row| row.lane.unwrap()).collect()
}

const A: &str = "Skin|soft-hitclap";
const B: &str = "Skin|drum-hitnormal";
const C: &str = "Skin|soft-hitfinish";

#[test]
fn a_swap_goes_back_and_a_lane_picked_since_or_another_drum_map_stays() {
    let (before, after) = (map([A, B]), map([B, A]));
    let mut unsaved = UnsavedLanes::default();
    unsaved.add(LaneMove::between(&before, &after));
    assert_eq!(lanes_on_disk(&unsaved, &after), [A, B]);
    assert_eq!(lanes_on_disk(&unsaved, &map([C, A])), [C, B]);
    let other = DrumMap { id: "aaaaaaaa-0000-4000-8000-000000000009".into(), ..after.clone() };
    assert_eq!(lanes_on_disk(&unsaved, &other), [B, A]);
    assert_eq!(unsaved.as_on_disk(None), None);
    assert_eq!(unsaved.as_on_disk(Some("{")).as_deref(), Some("{"), "what can't be read stays as it is");
}

#[test]
fn undo_while_a_save_runs_waits_for_the_next_save() {
    let (before, after) = (map([A, B]), map([C, B]));
    let there = LaneMove::between(&before, &after);
    let back: Vec<_> = there.iter().map(LaneMove::back).collect();
    let mut unsaved = UnsavedLanes::default();
    unsaved.add(there.clone());
    unsaved.save_starts();
    unsaved.add(back.clone());
    assert_eq!(lanes_on_disk(&unsaved, &before), [A, B], "the Save has not written yet");
    unsaved.save_wrote();
    assert_eq!(unsaved.moves(), back);
    assert_eq!(lanes_on_disk(&unsaved, &before), [C, B], "the map has the moved hits");
    unsaved.add(there);
    assert!(unsaved.moves().is_empty());
}
