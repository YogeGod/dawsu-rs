//! Rebuild from Instrument: velocities split into sounds, and the sounds of a kit piece in one lane.

use super::drum_rebuild::{SilentProcessor, open_vst_diff, separate_lanes};
use crate::Application;
use crate::drum_view::{DrumMapAction, DrumView, RebuildKitItem, RebuildKitPreview, RebuildMode, piece_fold_key};
use crate::drum_vst::DrumVstLiveHandle;
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::drums::{DrumKind, DrumRow};
use dawsu_hitsounding::model::DrumStrike;
use dawsu_test_support::Scratch;
use std::path::PathBuf;

struct Kit {
    app: Application,
    drums: DrumView,
    map: PathBuf,
    plugin: &'static str,
}

fn instrument(scratch: &Scratch, plugin: &'static str) -> Kit {
    let (mut app, drums, map) = open_vst_diff(scratch);
    let (handle, _source) = DrumVstLiveHandle::new("t".into(), plugin.into(), "t.vst3".into(), None, true, Box::new(SilentProcessor));
    app.install_drum_vst_for_test(handle);
    app.set_normal_protection(false);
    Kit { app, drums, map, plugin }
}

/// The Garstka kit as an earlier dawsu! built it: every sound on a lane of its own.
fn old_kit(scratch: &Scratch) -> Kit {
    let mut kit = instrument(scratch, "GGD Matt Garstka");
    let preview = kit.preview();
    kit.rebuild(&preview);
    separate_lanes(&mut kit.app, &mut kit.drums, &kit.map);
    kit
}

impl Kit {
    fn preview(&mut self) -> RebuildKitPreview {
        self.drums.preview_rebuild_from_instrument(&mut self.app, &self.map, None, false).unwrap()
    }

    fn rebuild(&mut self, preview: &RebuildKitPreview) {
        self.drums.build_from_rebuild_selection(&mut self.app, &self.map, preview, self.plugin, false, Some(true)).unwrap();
    }

    fn rows(&self) -> Vec<DrumRow> {
        self.drums.active_map(&self.app).unwrap().rows.clone()
    }

    fn row(&self, name: &str) -> DrumRow {
        self.rows().into_iter().find(|r| r.name == name).unwrap_or_else(|| panic!("no {name}"))
    }

    fn lane(&self, name: &str) -> SampleIdentity {
        let row = self.row(name);
        let hits = self.app.document().unwrap().composer.hitsounds();
        let at = crate::drum_view_snapshot::resolve_row_lane_index(hits.lanes(), hits, row.lane.as_deref().unwrap()).unwrap();
        hits.lanes()[at].identity.clone()
    }

    fn put(&mut self, ms: f64, name: &str, strike: Option<DrumStrike>) {
        let lane = self.lane(name);
        self.app.doc_session.document.as_mut().unwrap().composer.apply("Test hit", |h| {
            let id = h.add_moment(SongTime::from_ms(ms), 70);
            h.add_hit_with_volume(id, lane.clone(), 70);
            if let Some(strike) = strike {
                h.set_strike(id, &lane, strike);
            }
        });
        self.drums.sync_on_document_open(&mut self.app);
    }

    /// Every hit as (time, lane, velocity).
    fn hits(&self) -> Vec<(i64, SampleIdentity, Option<u8>)> {
        let moments = self.app.document().unwrap().composer.hitsounds().moments();
        moments.iter().flat_map(|m| m.hits().map(move |l| (m.time().ms() as i64, l.clone(), m.strike(l).map(|s| s.velocity)))).collect()
    }

    fn act(&mut self, name: &str, action: impl FnOnce(usize) -> DrumMapAction) {
        let row = self.rows().iter().position(|r| r.name == name).unwrap_or_else(|| panic!("no {name}"));
        self.drums.apply_action_and_sync(&mut self.app, &self.map, action(row)).unwrap();
    }

    fn undo(&mut self) {
        self.app.undo_with_layout().unwrap();
        self.drums.sync_on_document_open(&mut self.app);
    }
}

fn item<'a>(preview: &'a mut RebuildKitPreview, name: &str) -> &'a mut RebuildKitItem {
    preview.groups.iter_mut().flat_map(|g| &mut g.items).find(|i| i.display_name == name).unwrap_or_else(|| panic!("no {name}"))
}

/// Ghost 1-45 at 30, medium 46-100 at 80 and the snare itself 101-127 at 118.
fn split_snare(preview: &mut RebuildKitPreview) {
    let snare = item(preview, "Snare");
    snare.split("Snare").unwrap();
    snare.split("Snare").unwrap();
    snare.zones.move_edge(1, 100);
    snare.zones.move_edge(0, 45);
    for (part, velocity) in [30, 80, 118].into_iter().enumerate() {
        snare.zones.set_velocity(part, velocity);
    }
}

/// Name, played strengths, velocity and lane that unfolds.
type Part = (String, Option<[u8; 2]>, Option<u8>, Option<String>);

fn snares(kit: &Kit) -> Vec<Part> {
    kit.rows().into_iter().filter(|r| r.midi_note == Some(38)).map(|r| (r.name, r.input_velocity, r.strength, r.piece)).collect()
}

#[test]
fn a_split_snare_keeps_its_row_lane_and_hits_and_a_second_rebuild_changes_nothing() {
    let scratch = Scratch::new("velocity-split");
    let mut kit = old_kit(&scratch);
    kit.put(1500.0, "Snare", None);
    let (old, hits, rows) = (kit.row("Snare"), kit.hits(), kit.rows());
    let mut preview = kit.preview();
    split_snare(&mut preview);
    kit.rebuild(&preview);

    let one_lane = Some("Snare".to_owned());
    let expected = [("Snare", [101, 127], 118), ("Snare Ghost", [1, 45], 30), ("Snare Medium", [46, 100], 80)];
    assert_eq!(snares(&kit), expected.map(|(name, range, velocity)| (name.to_owned(), Some(range), Some(velocity), one_lane.clone())));
    assert_eq!((kit.row("Snare").id, kit.row("Snare").lane), (old.id, old.lane), "the snare is the same row");
    assert_eq!(kit.hits(), hits, "no hit moves or changes");
    let lanes = ["Snare", "Snare Ghost", "Snare Medium"].map(|name| kit.lane(name));
    assert!(lanes[0] != lanes[1] && lanes[1] != lanes[2] && lanes[0] != lanes[2]);
    let clap = |lane: &SampleIdentity| matches!(lane, SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), .. });
    assert!(lanes.iter().all(clap), "each is a snare sound: {lanes:?}");
    let layout = kit.app.document().unwrap().lane_layout().cloned().unwrap();
    assert!(layout.collapsed_families.contains(&piece_fold_key("Snare")), "it starts folded");

    // Reopen the map and Rebuild: the bar shows the parts, and rebuilding is no change at all.
    let split = kit.rows();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    super::open(&mut app, kit.map.clone());
    let (handle, _source) = DrumVstLiveHandle::new("t".into(), kit.plugin.into(), "t.vst3".into(), None, true, Box::new(SilentProcessor));
    app.install_drum_vst_for_test(handle);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    let mut again = Kit { app, drums, map: kit.map.clone(), plugin: kit.plugin };
    assert_eq!(again.rows(), split);
    let mut preview = again.preview();
    let parts: Vec<_> = item(&mut preview, "Snare").zones.zones().iter().map(|z| (z.name.clone(), z.low, z.high, z.velocity)).collect();
    assert_eq!(parts, [("Snare Ghost".into(), 1, 45, 30), ("Snare Medium".into(), 46, 100, 80), ("Snare".into(), 101, 127, 118)]);
    let steps = again.app.document().unwrap().composer.history.position();
    again.rebuild(&preview);
    assert_eq!(again.rows(), split);
    assert_eq!(again.app.document().unwrap().composer.history.position(), steps, "not even an Undo step");

    kit.undo();
    assert_eq!((kit.rows(), kit.hits()), (rows, hits), "one Undo takes the split back");
}

#[test]
fn a_new_kit_has_one_lane_for_each_piece_and_the_plain_hit_is_its_main_sound() {
    let scratch = Scratch::new("velocity-new-kit");
    let mut kit = instrument(&scratch, "GGD Matt Garstka");
    let mut preview = kit.preview();
    assert!(preview.groups.iter().all(|g| g.one_lane && g.one_lane_now.is_none()));
    item(&mut preview, "Snare Cross Stick").included = true;
    kit.rebuild(&preview);
    let map = kit.drums.active_map(&kit.app).unwrap();
    let names: Vec<&str> = map.piece_rows("Snare").into_iter().map(|i| map.rows[i].name.as_str()).collect();
    assert_eq!(names, ["Snare", "Snare Cross Stick"]);
    assert!(map.rows.iter().filter(|r| r.name.starts_with("Crash")).all(|r| r.piece.is_none()), "one sound needs no lane that unfolds");
    let hats = kit.lane("Hats Tight Tip");
    let row = kit.app.document().unwrap().composer.lanes.iter().position(|l| *l == hats).unwrap();
    assert!(kit.app.drum_row_groups().unwrap().is_folded_piece(row));
}

#[test]
fn a_kit_with_separate_lanes_stays_as_it_is_until_the_mapper_ticks_one_lane() {
    let scratch = Scratch::new("velocity-old-kit");
    let mut kit = old_kit(&scratch);
    let rows = kit.rows();
    let mut preview = kit.preview();
    let hats = preview.groups.iter().position(|g| g.name == "Hats").unwrap();
    assert_eq!((preview.groups[hats].one_lane, preview.groups[hats].one_lane_now), (false, Some(false)));
    kit.rebuild(&preview);
    assert_eq!(kit.rows(), rows);
    preview.groups[hats].one_lane = true;
    kit.rebuild(&preview);
    let grouped = |kit: &Kit| kit.rows().iter().filter(|r| r.piece.is_some()).map(|r| r.name.clone()).collect::<Vec<_>>();
    assert!(grouped(&kit).len() > 5 && grouped(&kit).iter().all(|name| name.starts_with("Hats")), "{:?}", grouped(&kit));
    let lanes = |rows: Vec<DrumRow>| rows.into_iter().map(|r| (r.id, r.lane)).collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(lanes(kit.rows()), lanes(rows), "every sound keeps its lane");
}

#[test]
fn a_changed_velocity_changes_the_hits_that_had_the_old_one() {
    let scratch = Scratch::new("velocity-restrike");
    let mut kit = old_kit(&scratch);
    let mut preview = kit.preview();
    split_snare(&mut preview);
    kit.rebuild(&preview);
    let ghost = kit.row("Snare Ghost").id;
    let strike = |velocity, id: &str| Some(DrumStrike { velocity, row_id: Some(id.into()) });
    kit.put(1000.0, "Snare Ghost", strike(30, &ghost));
    kit.put(1500.0, "Snare Ghost", strike(41, &ghost));
    kit.put(2000.0, "Snare Medium", strike(80, &kit.row("Snare Medium").id));
    let (hits, rows) = (kit.hits(), kit.rows());
    let mut preview = kit.preview();
    item(&mut preview, "Snare").zones.set_velocity(0, 22);
    kit.rebuild(&preview);
    assert_eq!(kit.row("Snare Ghost").strength, Some(22));
    assert_eq!(kit.hits().iter().map(|h| h.2).collect::<Vec<_>>(), [Some(22), Some(41), Some(80)], "a recorded velocity stays");
    kit.undo();
    assert_eq!((kit.hits(), kit.rows()), (hits, rows), "one Undo for the map and its hits");
}

#[test]
fn a_part_with_hits_cannot_be_removed_and_another_one_leaves_the_map() {
    let scratch = Scratch::new("velocity-remove");
    let mut kit = old_kit(&scratch);
    let mut preview = kit.preview();
    split_snare(&mut preview);
    kit.rebuild(&preview);
    kit.put(1000.0, "Snare Ghost", None);
    for mode in [RebuildMode::Append, RebuildMode::Merge, RebuildMode::Replace] {
        let mut preview = kit.preview();
        let zones = &mut item(&mut preview, "Snare").zones;
        assert!(!zones.can_remove(0) && zones.remove(1), "the ghost note has a hit");
        kit.drums.rebuild_with_mode(&mut kit.app, &kit.map, &preview, kit.plugin, false, Some(true), mode).unwrap();
        let left: Vec<_> = snares(&kit).into_iter().map(|row| (row.0, row.1)).collect();
        assert_eq!(left, [("Snare".into(), Some([101, 127])), ("Snare Ghost".into(), Some([1, 100]))]);
        kit.undo();
        assert_eq!(snares(&kit).len(), 3);
    }
}

#[test]
fn two_crashes_of_one_group_are_two_lanes_with_a_choke_each() {
    let scratch = Scratch::new("velocity-crashes");
    let mut kit = instrument(&scratch, "GGD Invasion");
    let mut preview = kit.preview();
    preview.set_chokes(true);
    kit.rebuild(&preview);
    let map = kit.drums.active_map(&kit.app).unwrap();
    let names = |piece: &str| map.piece_rows(piece).into_iter().map(|i| map.rows[i].name.as_str()).collect::<Vec<_>>();
    assert_eq!(names("Main Crash L"), ["Main Crash L", "Main Crash L Choke"]);
    assert_eq!(names("Main Crash R"), ["Main Crash R", "Main Crash R Choke"]);
}

#[test]
fn a_part_named_ghost_note_is_still_a_snare() {
    let scratch = Scratch::new("velocity-names");
    let mut kit = instrument(&scratch, "GGD Matt Garstka");
    let mut preview = kit.preview();
    split_snare(&mut preview);
    item(&mut preview, "Snare").zones.rename(0, "  Ghost note ");
    kit.rebuild(&preview);
    assert_eq!(kit.row("Ghost note").kind, DrumKind::Snare);
    let lane = kit.lane("Ghost note");
    assert!(matches!(lane, SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), .. }), "{lane:?}");
}

#[test]
fn a_remembered_kit_brings_its_parts_and_lanes_back() {
    let scratch = Scratch::new("velocity-remembered");
    let mut kit = instrument(&scratch, "GGD Matt Garstka");
    kit.app.set_drum_vst_state_b64_for_test(Some("c3RhdGU=".into()));
    let mut preview = kit.preview();
    split_snare(&mut preview);
    kit.rebuild(&preview);
    kit.drums.remember_instrument_mapping(&kit.app).unwrap();
    let split = snares(&kit);
    let mut preview = kit.preview();
    let snare = preview.groups.iter().find(|g| g.name == "Snare").unwrap();
    assert_eq!((snare.one_lane, snare.items.len(), snare.items[0].zones.zones().len()), (true, 1, 3));
    let rows = kit.rows();
    kit.rebuild(&preview);
    assert_eq!(kit.rows(), rows, "the map has all of it already");
    // The same instrument on a map without the parts.
    kit.undo();
    preview = kit.preview();
    kit.rebuild(&preview);
    let sorted = |mut rows: Vec<_>| {
        rows.sort();
        rows
    };
    assert_eq!(sorted(snares(&kit)), sorted(split));
}

#[test]
fn a_hit_without_a_velocity_plays_the_part_of_its_lane() {
    let scratch = Scratch::new("velocity-by-lane");
    let mut kit = old_kit(&scratch);
    kit.put(1500.0, "Snare", None);
    kit.put(2000.0, "Rack Tom 1", None);
    let mut preview = kit.preview();
    split_snare(&mut preview);
    kit.rebuild(&preview);
    kit.put(2500.0, "Snare Ghost", None);
    let hits = kit.app.document().unwrap().composer.hitsounds();
    let (_, cues) = crate::app_playback::cue_schedule::build_cues(&kit.app, hits, &[], |_| None);
    let velocities: Vec<_> = cues.iter().map(|cue| (cue.at_ms as i64, cue.note, cue.velocity)).collect();
    // 70 percent volume alone would play the ghost note as a medium hit.
    assert_eq!(velocities, [(1500, 38, 118), (2000, 42, crate::drum_vst::gain_to_midi_velocity(0.7)), (2500, 38, 30)]);
}

#[test]
fn played_strengths_land_on_the_lane_of_their_part() {
    use crate::midi_record::{RecordedMidiNote, record_notes_routed};
    let scratch = Scratch::new("velocity-midi");
    let mut kit = old_kit(&scratch);
    let mut preview = kit.preview();
    split_snare(&mut preview);
    kit.rebuild(&preview);
    let lanes = ["Snare Ghost", "Snare Medium", "Snare"].map(|name| kit.lane(name));
    let notes: Vec<_> = [30, 80, 118]
        .into_iter()
        .enumerate()
        .map(|(i, velocity)| RecordedMidiNote { time_ms: 1000.0 + 500.0 * i as f64, pitch: 38, channel: 9, velocity, duration_ms: None })
        .collect();
    let routes = &kit.app.editor_view.drum_inputs.as_ref().unwrap().1;
    let composer = &mut kit.app.doc_session.document.as_mut().unwrap().composer;
    assert_eq!(record_notes_routed(&notes, composer, routes, None, None, &[]).unwrap(), 3);
    let mut got = kit.hits();
    got.sort_by_key(|hit| hit.0);
    let [ghost, medium, hard] = lanes;
    assert_eq!(got, [(1000, ghost, Some(30)), (1500, medium, Some(80)), (2000, hard, Some(118))]);
}

/// The velocities the instrument gets when the map plays, without asking for a fresh schedule.
fn scheduled(kit: &Kit) -> Vec<(i64, u8)> {
    kit.app.drum_vst().unwrap().scheduled_cues().iter().map(|cue| (cue.at_ms as i64, cue.velocity)).collect()
}

#[test]
fn playback_follows_the_parts_after_rebuild_undo_redo_and_with_the_drums_view_off() {
    let scratch = Scratch::new("velocity-schedule");
    let mut kit = old_kit(&scratch);
    kit.put(1500.0, "Snare", None);
    kit.app.sync_audio();
    let by_volume = crate::drum_vst::gain_to_midi_velocity(0.7);
    assert_eq!(scheduled(&kit), [(1500, by_volume)]);
    let mut preview = kit.preview();
    split_snare(&mut preview);
    kit.rebuild(&preview);
    assert_eq!(scheduled(&kit), [(1500, 118)], "the split is heard right away");
    kit.undo();
    assert_eq!(scheduled(&kit), [(1500, by_volume)]);
    kit.app.redo_with_layout().unwrap();
    kit.drums.sync_on_document_open(&mut kit.app);
    assert_eq!((scheduled(&kit), snares(&kit).len()), (vec![(1500, 118)], 3));
    let row = kit.rows().iter().position(|r| r.name == "Snare").unwrap();
    kit.drums.set_row_dynamics(&mut kit.app, &kit.map, row, Some(110), Some([101, 127])).unwrap();
    assert_eq!(scheduled(&kit), [(1500, 110)], "a velocity from Drum Map Setup too");
    kit.drums.toggle(&kit.app, &kit.map, false).unwrap();
    kit.drums.sync_app(&mut kit.app);
    kit.app.sync_audio();
    assert_eq!(scheduled(&kit), [(1500, 110)], "the Hitsounds view plays the same sound");
}

/// A kit split in three that the instrument preset remembers.
fn remembered_split(scratch: &Scratch) -> Kit {
    let mut kit = instrument(scratch, "GGD Matt Garstka");
    kit.app.set_drum_vst_state_b64_for_test(Some("c3RhdGU=".into()));
    let mut preview = kit.preview();
    split_snare(&mut preview);
    kit.rebuild(&preview);
    kit.drums.remember_instrument_mapping(&kit.app).unwrap();
    kit
}

#[test]
fn what_the_map_has_now_comes_before_the_remembered_kit() {
    let scratch = Scratch::new("velocity-remembered-tuned");
    let mut kit = remembered_split(&scratch);
    let splash = kit.row("Splash").lane;
    kit.act("Splash", |row_index| DrumMapAction::AssignRow { row_index, lane_key: None });
    kit.act("Snare", |row_index| DrumMapAction::AssignRow { row_index, lane_key: splash.clone() });
    kit.act("China", |row_index| DrumMapAction::SetInputNote { row_index, note: Some(99) });
    let mut preview = kit.preview();
    item(&mut preview, "Snare").zones.set_velocity(0, 22);
    kit.rebuild(&preview);
    kit.put(1000.0, "Snare Ghost", Some(DrumStrike { velocity: 22, row_id: Some(kit.row("Snare Ghost").id) }));
    let (rows, hits) = (kit.rows(), kit.hits());
    assert_eq!(kit.row("Snare").lane, splash);
    for (mode, name) in [(RebuildMode::Merge, "Merge"), (RebuildMode::Append, "Append"), (RebuildMode::Replace, "Replace")] {
        let preview = kit.preview();
        kit.drums.rebuild_with_mode(&mut kit.app, &kit.map, &preview, kit.plugin, false, Some(true), mode).unwrap();
        let settings = |rows: Vec<DrumRow>| rows.into_iter().filter(|r| r.name != "Splash").collect::<Vec<_>>();
        assert_eq!((settings(kit.rows()), kit.hits()), (settings(rows.clone()), hits.clone()), "{name}");
    }
    // Merging two parts again is a choice as well.
    let mut preview = kit.preview();
    assert!(item(&mut preview, "Snare").zones.remove(1));
    kit.rebuild(&preview);
    let mut preview = kit.preview();
    assert_eq!(item(&mut preview, "Snare").zones.zones().len(), 2);
}

#[test]
fn a_remembered_split_keeps_the_plain_hit_as_the_main_sound_on_a_new_map() {
    let scratch = Scratch::new("velocity-remembered-main");
    let mut kit = remembered_split(&scratch);
    kit.undo();
    let preview = kit.preview();
    kit.rebuild(&preview);
    let map = kit.drums.active_map(&kit.app).unwrap();
    assert_eq!(map.piece_rows("Snare").iter().map(|&i| map.rows[i].name.as_str()).next(), Some("Snare"));
    assert!(kit.app.document().unwrap().lane_layout().unwrap().collapsed_families.contains(&piece_fold_key("Snare")), "it starts folded");
}

#[test]
fn lanes_put_together_by_hand_stay_with_a_kit_remembered_before_that() {
    let scratch = Scratch::new("velocity-remembered-hand");
    let mut kit = instrument(&scratch, "GGD Matt Garstka");
    kit.app.set_drum_vst_state_b64_for_test(Some("c3RhdGU=".into()));
    let mut preview = kit.preview();
    preview.groups.iter_mut().for_each(|group| group.one_lane = false);
    kit.rebuild(&preview);
    kit.drums.remember_instrument_mapping(&kit.app).unwrap();
    let hats = kit.rows().iter().enumerate().filter(|(_, r)| r.name.starts_with("Hats")).map(|(i, _)| i).collect();
    kit.act("Snare", |_| DrumMapAction::GroupRows { rows: hats });
    let rows = kit.rows();
    let preview = kit.preview();
    kit.rebuild(&preview);
    assert_eq!(kit.rows(), rows);
}

#[test]
fn rebuilding_again_keeps_the_extra_sounds_and_leaves_the_unticked_ones_out() {
    let scratch = Scratch::new("velocity-ticks");
    let mut kit = instrument(&scratch, "GGD Matt Garstka");
    let mut preview = kit.preview();
    preview.set_chokes(true);
    item(&mut preview, "Snare Cross Stick").included = true;
    item(&mut preview, "Splash").included = false;
    kit.rebuild(&preview);
    kit.act("Snare Cross Stick", |row_index| DrumMapAction::RenameRow { row_index, name: "Side stick".into() });
    let rows = kit.rows();
    assert!(rows.iter().any(|r| r.name == "Crash Left Choke") && !rows.iter().any(|r| r.name == "Splash"));
    let mut preview = kit.preview();
    assert!(item(&mut preview, "Snare Cross Stick").included && !item(&mut preview, "Splash").included);
    kit.rebuild(&preview);
    assert_eq!(kit.rows(), rows);
}

#[test]
fn another_preset_of_the_instrument_ticks_its_own_sounds() {
    let scratch = Scratch::new("velocity-other-preset");
    let mut kit = instrument(&scratch, "GGD Matt Garstka");
    let preview = kit.preview();
    kit.rebuild(&preview);
    // The same instrument with its kick on another note.
    kit.act("Kick R", |row_index| DrumMapAction::SetMidiNote { row_index, midi_note: Some(3) });
    kit.act("Splash", |row_index| DrumMapAction::RemoveRows { row_indexes: vec![row_index] });
    let mut preview = kit.preview();
    assert!(item(&mut preview, "Kick R").included && item(&mut preview, "Splash").included);
}

#[test]
fn a_remembered_split_meets_a_map_with_a_snare_of_its_own() {
    let scratch = Scratch::new("velocity-remembered-other-map");
    let mut kit = instrument(&scratch, "GGD Matt Garstka");
    kit.app.set_drum_vst_state_b64_for_test(Some("c3RhdGU=".into()));
    let preview = kit.preview();
    kit.rebuild(&preview);
    // Remember a split of another map: the same kit with other row ids.
    let own = kit.rows();
    let other_scratch = Scratch::new("velocity-remembered-source");
    let mut other = remembered_split(&other_scratch);
    let mappings = |scratch: &Scratch| scratch.path("data").join("instrument-mappings");
    std::fs::create_dir_all(mappings(&scratch)).unwrap();
    for file in std::fs::read_dir(mappings(&other_scratch)).unwrap().map(Result::unwrap) {
        std::fs::copy(file.path(), mappings(&scratch).join(file.file_name())).unwrap();
    }
    assert!(!own.iter().any(|row| other.rows().iter().any(|r| r.id == row.id)));
    other.undo();

    kit.act("Snare", |row_index| DrumMapAction::SetInputNote { row_index, note: Some(31) });
    let mut preview = kit.preview();
    assert_eq!(item(&mut preview, "Snare").zones.zones().len(), 3, "the split is offered");
    kit.rebuild(&preview);
    let inputs: Vec<_> = kit.rows().into_iter().filter(|r| r.midi_note == Some(38)).map(|r| r.input_note).collect();
    assert_eq!(inputs, [Some(31); 3], "every part listens where the snare does");
    // Merged by the mapper: it does not come back.
    let mut preview = kit.preview();
    let zones = &mut item(&mut preview, "Snare").zones;
    assert!(zones.remove(1) && zones.remove(0));
    kit.rebuild(&preview);
    let mut preview = kit.preview();
    assert_eq!(item(&mut preview, "Snare").zones.zones().len(), 1);
}

#[test]
fn a_remembered_split_can_go_on_separate_lanes_on_a_new_map() {
    let scratch = Scratch::new("velocity-remembered-apart");
    let mut kit = remembered_split(&scratch);
    kit.undo();
    let mut preview = kit.preview();
    preview.groups.iter_mut().for_each(|group| group.one_lane = false);
    kit.rebuild(&preview);
    assert!(snares(&kit).len() == 3 && kit.rows().iter().all(|row| row.piece.is_none()), "{:?}", snares(&kit));
}

#[test]
fn a_part_split_off_listens_where_the_sound_listens() {
    let scratch = Scratch::new("velocity-in-note");
    let mut kit = old_kit(&scratch);
    kit.act("Snare", |row_index| DrumMapAction::SetInputNote { row_index, note: Some(31) });
    let mut preview = kit.preview();
    split_snare(&mut preview);
    item(&mut preview, "Snare").zones.rename(1, " ");
    kit.rebuild(&preview);
    let inputs: Vec<_> = kit.rows().into_iter().filter(|r| r.midi_note == Some(38)).map(|r| (r.name, r.input_note)).collect();
    assert_eq!(inputs, [("Snare".into(), Some(31)), ("Snare Ghost".into(), Some(31)), ("Note 38 46-100".into(), Some(31))]);
}

#[test]
fn a_new_sound_joins_its_lane_and_a_sound_taken_out_stays_out() {
    let scratch = Scratch::new("velocity-join");
    let mut kit = instrument(&scratch, "GGD Matt Garstka");
    let preview = kit.preview();
    kit.rebuild(&preview);
    kit.act("Hats Pedal Chick", |row_index| DrumMapAction::UngroupRow { row_index });
    let mut preview = kit.preview();
    item(&mut preview, "Hats Open 1").split("Hats").unwrap();
    kit.rebuild(&preview);
    assert_eq!(kit.row("Hats Open 1 Soft").piece, kit.row("Hats Open 1").piece);
    assert_eq!((kit.row("Hats Open 1").piece.as_deref(), kit.row("Hats Pedal Chick").piece), (Some("Hats"), None));
    // Its own parts share a lane of their own.
    let mut preview = kit.preview();
    item(&mut preview, "Hats Pedal Chick").split("Hats").unwrap();
    kit.rebuild(&preview);
    assert_eq!(kit.row("Hats Pedal Chick Soft").piece.as_deref(), Some("Hats Pedal Chick"));
    assert_eq!(kit.row("Hats Open 1").piece.as_deref(), Some("Hats"));
}
