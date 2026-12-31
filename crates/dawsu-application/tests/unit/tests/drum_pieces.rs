//! Kit pieces: several sounds of one drum on a lane that unfolds.

use super::SilentProcessor;
use super::drum_rebuild::{open_vst_diff, separate_lanes};
use crate::drum_view::{DrumMapAction, DrumView, piece_fold_key};
use crate::drum_vst::DrumVstLiveHandle;
use crate::{Application, PointerPhase};
use dawsu_editor::keys::{Key, KeyChord, Mods};
use dawsu_editor::tools::{PointerInput, ToolKind};
use dawsu_editor_composer::HitKey;
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::MomentId;
use dawsu_hitsounding::model::DrumStrike;
use dawsu_test_support::Scratch;
use std::path::PathBuf;

struct Kit {
    app: Application,
    drums: DrumView,
    map: PathBuf,
    /// The drum rows, scene rows and lanes of the three grouped sounds; the first is the main one.
    rows: Vec<usize>,
    scene: Vec<usize>,
    lanes: Vec<SampleIdentity>,
}

const VELOCITIES: [u8; 3] = [80, 30, 118];

/// The Garstka kit with its first three hats (velocities 80, 30 and 118) in one folded lane.
fn grouped(scratch: &Scratch) -> Kit {
    let (mut app, mut drums, map) = open_vst_diff(scratch);
    let (handle, _source) = DrumVstLiveHandle::new("t".into(), "GGD Matt Garstka".into(), "t.vst3".into(), None, true, Box::new(SilentProcessor));
    app.install_drum_vst_for_test(handle);
    drums.build_from_instrument(&mut app, &map, Some("GGD Matt Garstka"), false, Some(true), false).unwrap();
    separate_lanes(&mut app, &mut drums, &map);
    app.set_normal_protection(false);
    let rows: Vec<usize> =
        drums.active_map(&app).unwrap().rows.iter().enumerate().filter(|(_, r)| r.name.starts_with("Hats")).map(|(i, _)| i).take(3).collect();
    for (&row, velocity) in rows.iter().zip(VELOCITIES) {
        drums.set_row_dynamics(&mut app, &map, row, Some(velocity), None).unwrap();
    }
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::GroupRows { rows: rows.clone() }).unwrap();
    let mut kit = Kit { app, drums, map, rows, scene: Vec::new(), lanes: Vec::new() };
    kit.find_lanes();
    kit
}

impl Kit {
    fn find_lanes(&mut self) {
        let shown = self.drums.build_view(&self.app, true).unwrap().drum_rows.unwrap();
        self.scene = self.rows.iter().map(|&r| shown.iter().find(|s| s.drum_row_index == Some(r)).unwrap().row.unwrap()).collect();
        self.lanes = self.scene.iter().map(|&r| self.app.document().unwrap().composer.lanes[r].clone()).collect();
    }

    fn act(&mut self, action: DrumMapAction) {
        self.drums.apply_action_and_sync(&mut self.app, &self.map, action).unwrap();
    }

    fn set_folded(&mut self, folded: bool) {
        let mut layout = self.app.document().unwrap().lane_layout().cloned().unwrap_or_default();
        if folded {
            layout.collapsed_families.insert(piece_fold_key("Hats"));
        } else {
            layout.collapsed_families.clear();
        }
        self.app.set_lane_layout(layout).unwrap();
        self.drums.sync_on_document_open(&mut self.app);
    }

    fn click(&mut self, tool: ToolKind, ms: f64, row: usize) {
        self.app.set_tool(tool);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            self.app.pointer(phase, PointerInput::at(ms, row as i32));
        }
    }

    /// Puts a hit on `lane` as the drawing tools do, with `velocity`.
    fn put(&mut self, ms: f64, lane: &SampleIdentity, velocity: Option<u8>) {
        let composer = &mut self.app.doc_session.document.as_mut().unwrap().composer;
        composer.apply("Test hit", |h| {
            let found = h.moments().iter().position(|m| (m.time().ms() - ms).abs() < 1.0).map(MomentId);
            let id = found.unwrap_or_else(|| h.add_moment(SongTime::from_ms(ms), 70));
            h.add_hit_with_volume_and_color(id, lane.clone(), 70, None);
            if let Some(velocity) = velocity {
                h.set_strike(id, lane, DrumStrike { velocity, row_id: Some("old".into()) });
            }
        });
        self.drums.sync_on_document_open(&mut self.app);
    }

    /// The grouped sounds at `ms`, each with its velocity.
    fn at(&self, ms: f64) -> Vec<(usize, Option<u8>)> {
        let hits = self.app.document().unwrap().composer.hitsounds();
        let moment = hits.moments().iter().find(|m| (m.time().ms() - ms).abs() < 1.0);
        let on = |lane: &SampleIdentity| moment.is_some_and(|m| m.has_hit(lane));
        (0..3).filter(|&i| on(&self.lanes[i])).map(|i| (i, moment.unwrap().strike(&self.lanes[i]).map(|s| s.velocity))).collect()
    }

    fn order(&self) -> Vec<String> {
        self.drums.active_map(&self.app).unwrap().rows.iter().map(|r| r.name.clone()).collect()
    }

    fn undo(&mut self) {
        self.app.undo_with_layout().unwrap();
        self.drums.sync_on_document_open(&mut self.app);
    }

    fn redo(&mut self) {
        self.app.redo_with_layout().unwrap();
        self.drums.sync_on_document_open(&mut self.app);
    }
}

/// A lane outside the piece with the custom index of the piece's sound `i`.
fn neighbour(kit: &Kit, i: usize) -> SampleIdentity {
    let SampleIdentity::Standard { index, .. } = kit.lanes[i] else { panic!("a standard lane") };
    let lane = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index };
    assert!(!kit.lanes.contains(&lane));
    lane
}

#[test]
fn a_folded_piece_is_one_group_and_its_rows_stay_one_per_sound() {
    let scratch = Scratch::new("piece-groups");
    let mut kit = grouped(&scratch);
    let groups = kit.app.drum_row_groups().unwrap();
    assert_eq!(groups.members_for_row(kit.scene[2]).unwrap(), kit.scene);
    for &row in &kit.scene {
        assert_eq!(groups.sound_members_for_row(row).unwrap(), [row], "a sample belongs to one sound");
    }
    let shown = kit.drums.build_view(&kit.app, true).unwrap().drum_rows.unwrap();
    assert_eq!(shown.iter().filter(|r| r.piece.as_deref() == Some("Hats")).count(), 3, "presets and export see every sound");
    kit.set_folded(false);
    let groups = kit.app.drum_row_groups().unwrap();
    for &row in &kit.scene {
        assert_eq!(groups.members_for_row(row).unwrap(), [row]);
    }
}

#[test]
fn right_after_unfolding_an_erase_takes_only_the_clicked_sound() {
    let scratch = Scratch::new("piece-unfold-erase");
    let mut kit = grouped(&scratch);
    for lane in kit.lanes.clone() {
        kit.put(1500.0, &lane, Some(50));
    }
    kit.set_folded(false);
    kit.click(ToolKind::Erase, 1500.0, kit.scene[1]);
    assert_eq!(kit.at(1500.0).iter().map(|h| h.0).collect::<Vec<_>>(), [0, 2]);
    kit.set_folded(true);
    kit.click(ToolKind::Erase, 1500.0, kit.scene[0]);
    assert_eq!(kit.at(1500.0), [], "a folded lane shows one mark, so one click takes it all");
}

#[test]
fn every_way_of_drawing_on_a_folded_lane_places_the_main_sound_at_its_velocity() {
    let scratch = Scratch::new("piece-draw");
    let mut kit = grouped(&scratch);
    // A sound beside it with the ghost note's index used to pull the new hit onto the ghost note.
    let beside = neighbour(&kit, 1);
    for ms in [1000.0, 2000.0, 3000.0] {
        kit.put(ms, &beside, None);
    }
    kit.app.set_snap(true, 4);
    kit.click(ToolKind::Draw, 1000.0, kit.scene[0]);
    assert!(kit.app.toggle_step_hit(kit.scene[0], 2000.0));
    assert_eq!(kit.app.paint_hits_on_lane(kit.scene[0], 3000.0, 3010.0), 1);
    for ms in [1000.0, 2000.0, 3000.0] {
        assert_eq!(kit.at(ms), [(0, Some(80))], "at {ms}");
    }
    // Unfolded, a lane gives its own velocity.
    kit.set_folded(false);
    assert!(kit.app.toggle_step_hit(kit.scene[1], 4000.0));
    assert_eq!(kit.app.paint_hits_on_lane(kit.scene[2], 5000.0, 5010.0), 1);
    assert_eq!((kit.at(4000.0), kit.at(5000.0)), (vec![(1, Some(30))], vec![(2, Some(118))]));
}

#[test]
fn a_hit_moved_sideways_on_a_folded_lane_keeps_its_sound() {
    let scratch = Scratch::new("piece-move");
    let mut kit = grouped(&scratch);
    kit.put(1000.0, &kit.lanes[1].clone(), Some(30));
    kit.put(2000.0, &kit.lanes[2].clone(), Some(118));
    let beside = neighbour(&kit, 0);
    kit.put(1500.0, &beside, None);
    kit.app.set_snap(true, 4);
    kit.app.set_tool(ToolKind::Select);
    let main = kit.scene[0] as i32;
    for (from, to) in [(1000.0, 1500.0), (1500.0, 2000.0)] {
        for (phase, ms) in [(PointerPhase::Down, from), (PointerPhase::Move, to), (PointerPhase::Up, to)] {
            kit.app.pointer(phase, PointerInput::at(ms, main));
        }
        assert!(kit.at(to).contains(&(1, Some(30))), "the ghost note moved to {to} as {:?}", kit.at(to));
    }
    assert_eq!(kit.at(2000.0), [(1, Some(30)), (2, Some(118))], "it does not swallow the rimshot there");
}

#[test]
fn a_hit_pushed_past_the_first_or_last_lane_keeps_its_sound() {
    for (name, up) in [("piece-edge-up", true), ("piece-edge-down", false)] {
        let scratch = Scratch::new(name);
        let mut kit = grouped(&scratch);
        kit.put(1000.0, &kit.lanes[1].clone(), Some(30));
        kit.put(2000.0, &kit.lanes[0].clone(), Some(80));
        kit.put(2000.0, &kit.lanes[1].clone(), Some(30));
        let ghost = kit.lanes[1].clone();
        let composer = &mut kit.app.doc_session.document.as_mut().unwrap().composer;
        let at = |ms: f64| composer.hitsounds().moments().iter().position(|m| (m.time().ms() - ms).abs() < 1.0).unwrap();
        let keys: Vec<HitKey> = [1000.0, 2000.0].map(|ms| HitKey { moment: at(ms), lane: ghost.clone() }).to_vec();
        composer.selected.replace(keys);
        // The folded lane is the only one shown, so it is the first and the last.
        let key = KeyChord::new(if up { Key::Up } else { Key::Down }, Mods::NONE);
        kit.app.key_with_lane_view(key, kit.map.clone(), vec![kit.scene[0]], 5000.0);
        assert_eq!((kit.at(1000.0), kit.at(2000.0)), (vec![(1, Some(30))], vec![(0, Some(80)), (1, Some(30))]), "{name}");
    }
}

#[test]
fn folding_moves_the_active_lane_to_the_main_sound() {
    let scratch = Scratch::new("piece-active");
    let mut kit = grouped(&scratch);
    kit.set_folded(false);
    kit.app.set_active_lane(kit.scene[2]);
    kit.drums.sync_on_document_open(&mut kit.app);
    assert_eq!(kit.app.active_lane(), kit.scene[2], "an unfolded sound can be the active lane");
    kit.set_folded(true);
    assert_eq!(kit.app.active_lane(), kit.scene[0], "Replace sample… goes to the main sound");
}

#[test]
fn a_recorded_tap_on_a_folded_lane_is_its_main_sound() {
    let scratch = Scratch::new("piece-tap");
    let mut kit = grouped(&scratch);
    // The hits of each sound with the main sound's velocity, and all of them.
    let counts = |kit: &Kit| {
        let moments = kit.app.document().unwrap().composer.hitsounds().moments();
        [0, 1, 2].map(|i| {
            let hits = moments.iter().filter(|m| m.has_hit(&kit.lanes[i]));
            (hits.clone().filter(|m| m.strike(&kit.lanes[i]).is_some_and(|s| s.velocity == 80)).count(), hits.count())
        })
    };
    let before = counts(&kit);
    assert!(kit.app.toggle_tap_recording().unwrap().armed);
    kit.app.seek(1122.0);
    assert!(kit.app.tap_lane(kit.scene[2]));
    assert_eq!(kit.app.toggle_tap_recording().unwrap().committed_taps, 1);
    let hits: Vec<_> =
        kit.app.document().unwrap().composer.hitsounds().moments().iter().map(|m| (m.time().ms(), m.hits().cloned().collect::<Vec<_>>())).collect();
    assert_eq!(counts(&kit), [(before[0].0 + 1, before[0].1 + 1), before[1], before[2]], "sounds {:?}, hits {hits:?}", kit.lanes);
}

#[test]
fn undoing_a_group_stays_in_the_view_you_are_in() {
    let scratch = Scratch::new("piece-undo-view");
    let mut kit = grouped(&scratch);
    kit.drums.open_or_toggle_and_sync(&mut kit.app, &kit.map, None, false).unwrap();
    kit.undo();
    assert!(kit.drums.active_map(&kit.app).is_none(), "still in Hitsounds");
    kit.drums.open_or_toggle_and_sync(&mut kit.app, &kit.map, None, true).unwrap();
    assert!(kit.drums.active_map(&kit.app).unwrap().rows.iter().all(|r| r.piece.is_none()), "the group is undone");
}

#[test]
fn a_hit_dragged_to_another_sound_plays_at_that_sounds_velocity() {
    let scratch = Scratch::new("piece-row-change");
    let mut kit = grouped(&scratch);
    kit.set_folded(false);
    kit.put(1000.0, &kit.lanes[0].clone(), Some(80));
    let ids: Vec<String> = kit.rows.iter().map(|&r| kit.drums.active_map(&kit.app).unwrap().rows[r].id.clone()).collect();
    kit.app.set_tool(ToolKind::Select);
    let (from, to) = (kit.scene[0] as i32, kit.scene[1] as i32);
    for (phase, row) in [(PointerPhase::Down, from), (PointerPhase::Move, to), (PointerPhase::Up, to)] {
        kit.app.pointer(phase, PointerInput::at(1000.0, row));
    }
    assert_eq!(kit.at(1000.0), [(1, Some(30))]);
    let hits = kit.app.document().unwrap().composer.hitsounds();
    let strike = hits.moments().iter().find_map(|m| m.strike(&kit.lanes[1])).unwrap();
    assert_eq!(strike.row_id.as_ref(), Some(&ids[1]), "rendered with the ghost row, not as a file of its own");
}

#[test]
fn grouping_and_reordering_are_one_undo_step_each_and_keep_later_edits() {
    let scratch = Scratch::new("piece-undo");
    let mut kit = grouped(&scratch);
    let grouped_order = kit.order();
    kit.act(DrumMapAction::MakeMainRow { row_index: kit.rows[2] });
    let reordered = kit.order();
    assert_eq!(reordered[kit.rows[0]], grouped_order[kit.rows[2]]);
    // Renaming has no Undo step of its own, so undoing the order must not take the name back.
    kit.act(DrumMapAction::RenameRow { row_index: kit.rows[0], name: "Hats Edge".into() });
    kit.undo();
    let mut expected = grouped_order.clone();
    expected[kit.rows[2]] = "Hats Edge".into();
    assert_eq!(kit.order(), expected);
    let pieces = |kit: &Kit| kit.drums.active_map(&kit.app).unwrap().rows.iter().filter(|r| r.piece.is_some()).count();
    assert_eq!(pieces(&kit), 3);
    kit.undo();
    assert_eq!((pieces(&kit), kit.order()), (0, expected.clone()));
    kit.redo();
    assert_eq!(pieces(&kit), 3);
    kit.redo();
    assert_eq!(kit.order()[kit.rows[0]], "Hats Edge");
    // A dragged folded lane sends several moves; one Undo takes them all back.
    let before = kit.order();
    let moves = kit.rows.iter().map(|&r| (r, kit.rows[0] - 1 + (r - kit.rows[0]))).collect();
    kit.act(DrumMapAction::MoveRows { moves });
    assert_ne!(kit.order(), before);
    kit.undo();
    assert_eq!(kit.order(), before);
}

#[test]
fn a_group_its_fold_and_its_main_sound_survive_reopening() {
    let scratch = Scratch::new("piece-reopen");
    let mut kit = grouped(&scratch);
    kit.act(DrumMapAction::MakeMainRow { row_index: kit.rows[1] });
    reopens_the_same(&kit, &scratch, 3);
    kit.act(DrumMapAction::UngroupRow { row_index: kit.rows[2] });
    reopens_the_same(&kit, &scratch, 2);
}

/// Opens the map again and expects the same drum map, with a folded piece of `sounds` sounds.
fn reopens_the_same(kit: &Kit, scratch: &Scratch, sounds: usize) {
    let map = kit.drums.active_map(&kit.app).unwrap().clone();
    let mut again = Application::headless_with_projects(scratch.path("data"));
    super::open(&mut again, kit.map.clone());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut again);
    assert_eq!(drums.active_map(&again).unwrap(), &map);
    let shown = drums.build_view(&again, true).unwrap().drum_rows.unwrap();
    let main = shown.iter().find(|r| r.piece.is_some()).unwrap().row.unwrap();
    assert_eq!(again.drum_row_groups().unwrap().members_for_row(main).unwrap().len(), sounds, "still folded");
}

/// Writes a WAV of `level` and puts it on the lane at scene `row`, as a dropped file does.
fn drop_file(kit: &mut Kit, scratch: &Scratch, row: usize, level: f32) {
    let wav = scratch.path(&format!("drop-{level}.wav"));
    std::fs::write(&wav, crate::sample_checks::encode_pcm16_wav(&[level; 512], 44_100, 1).unwrap()).unwrap();
    kit.app.editor_view.active_lane = row;
    let lane = kit.app.document().unwrap().composer.lanes[row].clone();
    kit.app.replace_lane_sample(&kit.map.clone(), &lane, &wav).unwrap();
    kit.drums.sync_on_document_open(&mut kit.app);
    kit.find_lanes();
}

/// [`grouped`] with a sample file of its own for each sound.
fn grouped_with_files(scratch: &Scratch) -> Kit {
    let mut kit = grouped(scratch);
    kit.set_folded(false);
    for (i, level) in [0.5, 0.1, 0.9].into_iter().enumerate() {
        let row = kit.scene[i];
        drop_file(&mut kit, scratch, row, level);
    }
    kit.set_folded(true);
    let plays: std::collections::HashSet<_> = kit.lanes.iter().map(|l| kit.app.lane_plays(l)).collect();
    assert_eq!(plays.len(), 3, "three sounds, three files");
    kit
}

#[test]
fn a_file_for_a_folded_lane_replaces_the_main_sound_only() {
    let scratch = Scratch::new("piece-replace");
    let mut kit = grouped_with_files(&scratch);
    for (i, lane) in kit.lanes.clone().iter().enumerate() {
        kit.put(1000.0, lane, Some(VELOCITIES[i]));
        kit.put(1500.0 + 500.0 * i as f64, lane, Some(VELOCITIES[i]));
    }
    let sounds = |kit: &Kit| [1000.0, 1500.0, 2000.0, 2500.0].map(|ms| kit.at(ms));
    let clip = |kit: &Kit, i: usize| kit.app.clip_for_lane(&kit.lanes[i]).unwrap().samples[0];
    let (before, clips) = (sounds(&kit), [0, 1, 2].map(|i| clip(&kit, i)));
    let main = kit.scene[0];
    drop_file(&mut kit, &scratch, main, 0.3);
    assert_eq!(sounds(&kit), before, "every sound keeps its hits and velocities");
    assert!((clip(&kit, 0) - 0.3).abs() < 0.01, "the main sound is the new file");
    assert_eq!([clip(&kit, 1), clip(&kit, 2)], clips[1..], "the others keep theirs");
}

#[test]
fn the_fader_of_a_folded_lane_keeps_the_balance_of_its_sounds() {
    let scratch = Scratch::new("piece-fader");
    let mut kit = grouped_with_files(&scratch);
    let plays: Vec<SampleIdentity> = kit.lanes.iter().map(|l| kit.app.lane_plays(l)).collect();
    kit.app.set_lane_gain(plays[1].clone(), 0.5);
    // The fader stops where the loudest sound is at 200%, so the way back keeps the balance too.
    let steps = [(0.8, [0.8, 0.4, 0.8]), (0.0, [0.0, 0.0005, 0.001]), (1.0, [1.0, 0.5, 1.0])];
    for (fader, wanted) in steps {
        let before = kit.app.editor_view.view_revision;
        crate::presentation::set_row_gain(&mut kit.app, kit.scene[0], fader);
        assert_eq!(kit.app.editor_view.view_revision, before + 1, "one fader step is one change, however many sounds move");
        let gains: Vec<f32> = plays.iter().map(|l| kit.app.lane_gain(l)).collect();
        assert!(gains.iter().zip(wanted).all(|(got, want)| (got - want).abs() < 1e-3), "fader {fader}: {gains:?}");
    }
    for (i, gain) in [0.8, 0.8, 1.6].into_iter().enumerate() {
        kit.app.set_lane_gain(plays[i].clone(), gain);
    }
    let gains = |kit: &Kit| -> Vec<f32> { plays.iter().map(|l| kit.app.lane_gain(l)).collect() };
    for (fader, wanted) in [(2.0, [1.0, 1.0, 2.0]), (0.8, [0.8, 0.8, 1.6])] {
        crate::presentation::set_row_gain(&mut kit.app, kit.scene[0], fader);
        assert!(gains(&kit).iter().zip(wanted).all(|(got, want)| (got - want).abs() < 1e-3), "fader {fader}: {:?}", gains(&kit));
    }
    // With only the main sound off, a drag brings it up level with the loudest one, however many
    // steps the drag has.
    for steps in [1, 50] {
        for (i, gain) in [0.0, 0.8, 1.6].into_iter().enumerate() {
            kit.app.set_lane_gain(plays[i].clone(), gain);
        }
        crate::presentation::set_row_gain(&mut kit.app, kit.scene[0], 0.0);
        assert_eq!(gains(&kit), [0.0, 0.8, 1.6], "a fader that is down already changes nothing");
        for step in 1..=steps {
            crate::presentation::set_row_gain(&mut kit.app, kit.scene[0], step as f32 / steps as f32);
        }
        assert!(gains(&kit).iter().zip([1.0, 0.5, 1.0]).all(|(got, want)| (got - want).abs() < 1e-3), "{steps} steps: {:?}", gains(&kit));
    }
}

#[test]
fn undoing_an_arrangement_leaves_another_kit_alone() {
    let scratch = Scratch::new("piece-undo-other-kit");
    let mut kit = grouped(&scratch);
    kit.act(DrumMapAction::LoadBuiltin { name: "GGD Matt Garstka".into() });
    kit.act(DrumMapAction::GroupRows { rows: vec![2, 3, 4] });
    kit.act(DrumMapAction::MakeMainRow { row_index: 4 });
    kit.act(DrumMapAction::LoadBuiltin { name: "GGD P5".into() });
    let other = kit.drums.active_map(&kit.app).unwrap().rows.clone();
    kit.undo();
    assert_eq!(kit.drums.active_map(&kit.app).unwrap().rows, other);

    // The same with a map that has the ids of the grouped one, as two imported files can.
    kit.act(DrumMapAction::LoadBuiltin { name: "GGD Matt Garstka".into() });
    kit.act(DrumMapAction::GroupRows { rows: vec![2, 3, 4] });
    let mut twin = kit.drums.active_map(&kit.app).unwrap().clone();
    twin.name = "Another file".into();
    twin.rows.iter_mut().for_each(|row| row.piece = Some("Its own".into()));
    let json = dawsu_hitsounding::drums::write_dawsudrum(&twin).unwrap();
    kit.app.set_saved_drum_map(Some(json.clone()), Some(true));
    kit.app.undo_with_layout().unwrap();
    assert_eq!(kit.app.saved_drum_map().0, Some(json.as_str()));
}

#[test]
fn two_sounds_with_the_same_file_stay_two_sounds() {
    let scratch = Scratch::new("piece-same-file");
    let mut kit = grouped(&scratch);
    kit.set_folded(false);
    for i in [0, 1] {
        let row = kit.scene[i];
        drop_file(&mut kit, &scratch, row, 0.5);
    }
    kit.set_folded(true);
    let groups = kit.app.drum_row_groups().unwrap();
    assert_eq!(groups.members_for_row(kit.scene[1]), groups.members_for_row(kit.scene[0]), "one folded lane");
    assert!(!groups.sound_members_for_row(kit.scene[0]).unwrap().contains(&kit.scene[1]), "each keeps its own lane");
    kit.app.set_snap(true, 4);
    kit.click(ToolKind::Draw, 1000.0, kit.scene[0]);
    assert_eq!(kit.at(1000.0), [(0, Some(80))]);
}

#[test]
fn a_deleted_sound_stays_deleted_through_song_undo_and_the_window_brings_it_back_in_its_lane() {
    let scratch = Scratch::new("piece-delete");
    let mut kit = grouped(&scratch);
    let pieces = |kit: &Kit| kit.drums.active_map(&kit.app).unwrap().rows.iter().filter(|r| r.piece.is_some()).count();
    kit.drums.track_window_edits(&kit.app);
    let before = kit.order();
    kit.act(DrumMapAction::RemoveRows { row_indexes: vec![kit.rows[1]] });
    kit.drums.track_window_edits(&kit.app);
    assert_eq!((kit.order().len(), pieces(&kit)), (before.len() - 1, 2));
    kit.drums.step_window_edits(&mut kit.app, &kit.map, false).unwrap();
    assert_eq!((kit.order(), pieces(&kit)), (before.clone(), 3));

    kit.act(DrumMapAction::RemoveRows { row_indexes: kit.rows[1..].to_vec() });
    kit.drums.track_window_edits(&kit.app);
    assert_eq!(pieces(&kit), 0, "one sound is no group");
    assert_eq!(kit.drums.window_steps(), (true, false));

    kit.undo();
    assert_eq!((kit.order().len(), pieces(&kit)), (before.len() - 2, 0), "Undo of the grouping brings no drum back");
    kit.drums.track_window_edits(&kit.app);
    assert_eq!(kit.drums.window_steps(), (false, false), "the window's Undo starts over after a song Undo");
}
