use super::*;
use dawsu_test_support::Scratch;

#[test]
fn moving_multiple_hits_between_lanes_respects_visual_order_in_samples_and_drums_view() {
    use dawsu_editor::keys::{Key, KeyChord, Mods};
    use dawsu_editor::tools::PointerInput;

    let fixture = Scratch::new("move-lanes-visual");
    let map = fixture.path("map.osu");
    std::fs::write(&map, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").unwrap();
    let mut app = Application::headless();
    open(&mut app, map);
    let doc_path = app.document().unwrap().path.clone();
    let lanes = app.document().unwrap().composer.lanes.clone();
    assert!(lanes.len() >= 4);
    let lane3 = lanes[3].clone();
    let lane1 = lanes[1].clone();
    let lane2 = lanes[2].clone();
    {
        let doc = app.doc_session.document.as_mut().unwrap();
        doc.composer.add(1000.0, lane3.clone(), 80, 5.0);
        doc.composer.add(1500.0, lane3.clone(), 80, 5.0);
        doc.composer.selected.replace([HitKey { moment: 0, lane: lane3.clone() }, HitKey { moment: 1, lane: lane3.clone() }]);
    }
    let vis = [3usize, 1, 0, 2];

    // 1. Samples view mouse drag down from lane 3 to empty visual neighbor lane 1 (raw delta -2, visual delta +1).
    app.pointer_in_view(PointerPhase::Down, PointerInput::at(1000.0, 3), None, Some(&vis));
    let before = app.editor_view.view_revision;
    app.pointer_in_view(PointerPhase::Move, PointerInput::at(1000.0, 1), None, Some(&vis));
    assert_ne!(before, app.editor_view.view_revision);
    let revision = app.editor_view.view_revision;
    app.pointer_in_view(PointerPhase::Move, PointerInput::at(1000.0, 1), None, Some(&vis));
    assert_eq!(app.editor_view.view_revision, revision);
    app.pointer_in_view(PointerPhase::Up, PointerInput::at(1000.0, 1), None, Some(&vis));
    {
        let doc = app.document().unwrap();
        assert_eq!(doc.composer.selected.items().len(), 2);
        assert!(doc.composer.selected.items().iter().all(|k| k.lane == lane1));
        assert!(doc.composer.hitsounds().moments()[0].has_hit(&lane1));
        assert!(doc.composer.hitsounds().moments()[1].has_hit(&lane1));
    }

    // 2. Samples view navDown with key_with_lane_view moves those 2 hits cleanly onto lane 0 (index 2 in vis).
    let lane0 = lanes[0].clone();
    app.key_with_lane_view(KeyChord::new(Key::Down, Mods::NONE), doc_path.clone(), vis.to_vec(), 5000.0);
    {
        let doc = app.document().unwrap();
        assert_eq!(doc.composer.selected.items().len(), 2);
        assert!(doc.composer.selected.items().iter().all(|k| k.lane == lane0));
    }

    // 3. Drums view navDown moves selected hits across drum groups via DrumRowTarget.
    app.set_drum_row_groups(Some(crate::drum_view::DrumRowGroups {
        groups: vec![vec![0], vec![1, 2]],
        group_of_lane: std::collections::HashMap::from([(0, 0), (1, 1), (2, 1)]),
        ..Default::default()
    }));
    app.key_with_lane_view(KeyChord::new(Key::Down, Mods::NONE), doc_path, vec![0, 1], 5000.0);
    let doc = app.document().unwrap();
    assert_eq!(doc.composer.selected.items().len(), 2);
    assert!(
        doc.composer.selected.items().iter().all(|k| k.lane == lane1 || k.lane == lane2),
        "Drums view navDown should move selected hits to the next visible drum group"
    );
}

#[test]
fn drum_drag_previews_without_editing_until_release_and_cancels_cleanly() {
    use dawsu_editor::tools::PointerInput;
    let scratch = Scratch::new("defer-drum-drag");
    let map = scratch.path("map.osu");
    std::fs::write(&map, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").unwrap();
    let mut app = Application::headless();
    open(&mut app, map);
    app.set_snap(true, 4);
    let doc = app.doc_session.document.as_mut().unwrap();
    let lane = doc.composer.lanes[3].clone();
    let dest = doc.composer.lanes[1].clone();
    doc.composer.add(1000., lane.clone(), 80, 5.);
    doc.composer.selected.replace([HitKey { moment: 0, lane: lane.clone() }]);
    app.set_drum_row_groups(Some(crate::drum_view::DrumRowGroups {
        groups: vec![vec![3], vec![1, 2]],
        group_of_lane: std::collections::HashMap::from([(3, 0), (1, 1), (2, 1)]),
        ..Default::default()
    }));
    let point = |app: &mut Application, phase, ms, row| app.pointer_in_view(phase, PointerInput::at(ms, row), None, Some(&[3, 1]));
    let before = app.document().unwrap().composer.history.position();
    for finish in [PointerPhase::Cancel, PointerPhase::Up] {
        point(&mut app, PointerPhase::Down, 1000., 3);
        let version = app.document().unwrap().composer.history.version();
        for ms in [1110., 1210., 1265.] {
            point(&mut app, PointerPhase::Move, ms, 1);
            let c = &app.document().unwrap().composer;
            assert_eq!(c.history.version(), version, "a preview must not edit history");
            assert!(c.hitsounds().moments()[0].has_hit(&lane));
        }
        assert_eq!(app.drum_drag_preview(), Some((250., 1)));
        point(&mut app, finish, 1265., 1);
        assert!(app.drum_drag_preview().is_none());
        let c = &mut app.doc_session.document.as_mut().unwrap().composer;
        if matches!(finish, PointerPhase::Up) {
            assert_eq!(c.history.position(), before + 1);
            assert!(c.hitsounds().moments().iter().any(|m| m.time().ms() == 1250. && m.has_hit(&dest)));
            c.undo();
        }
        assert_eq!(c.history.position(), before);
        assert!(c.hitsounds().moments()[0].has_hit(&lane));
    }
}

#[test]
fn paused_edits_coalesce_until_play_and_live_edits_refresh() {
    let scratch = Scratch::new("deferred-edit-audio");
    let map = scratch.path("map.osu");
    std::fs::write(&map, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").unwrap();
    let mut app = Application::headless();
    open(&mut app, map);
    app.playback.simulated_playing = Some(false);
    let initial = app.playback.cached_version;
    let edit = |app: &mut Application, volume| {
        let doc = app.doc_session.document.as_mut().unwrap();
        doc.composer.apply("Change gain", |hits| {
            hits.set_volume(dawsu_hitsounding::MomentId(0), volume);
        });
        doc.composer.history.version()
    };
    for gain in [80, 60, 40] {
        assert_ne!(edit(&mut app, gain), initial);
        app.poll();
        assert_eq!(app.playback.cached_version, initial);
    }
    let final_edit = edit(&mut app, 30);
    app.play_from(0.);
    assert!(app.is_playing());
    assert_eq!(app.playback.cached_version, final_edit);
    let live_edit = edit(&mut app, 20);
    app.poll();
    assert_eq!(app.playback.cached_version, live_edit);
}

#[test]
fn the_eraser_takes_the_nearest_hit_of_a_folded_lane() {
    use dawsu_editor::tools::{PointerInput, ToolKind};
    let scratch = Scratch::new("nearest-folded-hit");
    let (mut app, _) = open_text(&scratch, "map.osu", &sample_osu("Hard", &["256,192,1000,1,0,0:0:0:0:"]));
    app.set_tool(ToolKind::Erase);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let (main, layer) = (composer.lanes[0].clone(), composer.lanes[1].clone());
    composer.add(2000.0, main.clone(), 80, 1.0);
    composer.add(2008.0, layer.clone(), 80, 1.0);
    composer.folded = [(layer, main)].into();
    let times = |app: &Application| {
        let moments = app.document().unwrap().composer.hitsounds().moments();
        moments.iter().filter(|m| m.time().ms() > 1500.0 && m.hits().next().is_some()).map(|m| m.time().ms()).collect::<Vec<_>>()
    };
    assert_eq!(times(&app), [2000.0, 2008.0]);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        app.pointer_in_view(phase, PointerInput::at(2008.0, 0), None, Some(&[0]));
    }
    assert_eq!(times(&app), [2000.0], "the click was right on the hit of the layer");
}

#[test]
fn edit_range_takes_the_lanes_as_they_stand_on_the_screen() {
    use crate::{RangeOperation, TimelineEdit};
    use dawsu_editor::tools::{PointerInput, ToolKind};
    let scratch = Scratch::new("range-visual-lanes");
    let map = scratch.path("map.osu");
    std::fs::write(&map, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").unwrap();
    let mut app = Application::headless();
    open(&mut app, map);
    app.set_tool(ToolKind::Range);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let lanes = composer.lanes[..4].to_vec();
    for lane in &lanes {
        composer.add(2000.0, lane.clone(), 80, 5.0);
    }
    // Marks the rows from lane `first` to lane `last`, deletes what is in them, and says which lanes still have their hit.
    let delete = |app: &mut Application, shown: &[usize], first, last| {
        for (phase, ms, row) in [(PointerPhase::Down, 1500.0, first), (PointerPhase::Move, 2500.0, last), (PointerPhase::Up, 2500.0, last)] {
            app.pointer_in_view(phase, PointerInput::at(ms, row), None, Some(shown));
        }
        let path = app.document().unwrap().path.clone();
        app.apply_timeline_edit(&path, TimelineEdit::Range { operation: RangeOperation::Delete, offset: 0.0 });
        let moments = app.document().unwrap().composer.hitsounds().moments();
        let hit = moments.iter().find(|m| m.time().ms() == 2000.0);
        (0..4).filter(|&lane| hit.is_some_and(|m| m.has_hit(&lanes[lane]))).collect::<Vec<_>>()
    };
    assert_eq!(delete(&mut app, &[3, 1, 0, 2], 3, 1), [0, 2], "the two upper rows are lanes 3 and 1");

    app.command("undo");
    app.set_drum_row_groups(Some(crate::drum_view::DrumRowGroups {
        groups: vec![vec![3], vec![1, 2], vec![0]],
        group_of_lane: std::collections::HashMap::from([(3, 0), (1, 1), (2, 1), (0, 2)]),
        ..Default::default()
    }));
    assert_eq!(delete(&mut app, &[3, 1, 0], 1, 1), [0, 3], "a drum row takes all its lanes");
}
