use super::*;
use dawsu_editor::tempo::TimingSection;
use dawsu_editor::tools::{ToolBox, ToolKind};
use dawsu_foundation::{CustomIndex, SampleSet};
use dawsu_hitsounding::{Decompiled, Place, decompile};
use dawsu_osu_format::OsuFile;

pub(crate) fn empty_composer() -> Composer {
    let f = OsuFile::read(b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n".to_vec()).file;
    let Decompiled::Done(h) = decompile(&f, &[], &|| false, &mut |_, _| {}) else { panic!("empty fixture") };
    Composer::new(h)
}

#[test]
fn large_drag_matches_linear_destinations() {
    let mut h = empty_composer().hitsounds().clone();
    for i in (0..5000).rev() {
        h.add_moment(SongTime::from_ms(f64::from(i * 20)), 80);
    }
    h.add_moment(SongTime::from_ms(10.), 90);
    h.add_moment(SongTime::from_ms(20.), 90);
    let mut reference = h.clone();
    let times = [15., 5., 20., 100010., 100012.].into_iter().chain((0..5000).map(|i| f64::from(i * 20 + 7)));
    let start = std::time::Instant::now();
    let expected: Vec<_> = times.clone().map(|t| destination_at(&mut reference, t, 80, 5.)).collect();
    let linear = start.elapsed();
    let start = std::time::Instant::now();

    let mut index = drag_index::DragIndex::new(&h);
    let actual: Vec<_> = times.map(|t| index.destination(&mut h, t, 80)).collect();
    let indexed = start.elapsed();
    eprintln!("5000 drag destinations linear {linear:?} indexed {indexed:?}");
    assert!(indexed < linear / 2);
    assert_eq!(actual, expected);
    assert_eq!(h.moments().len(), reference.moments().len());
}

#[test]
fn recorded_drum_edit_keeps_strength_on_copy_move_drag_and_quantize() {
    let lane = lane_normal();
    let mut c = empty_composer();
    c.add(1000., lane.clone(), 42, 0.);
    let strike = dawsu_hitsounding::model::DrumStrike { velocity: 68, row_id: Some("kick".into()) };
    c.apply("Record", |h| {
        assert!(h.set_strike(MomentId(0), &lane, strike.clone()));
    });
    let check = |c: &Composer| {
        let key = c.selected.primary().unwrap();
        let moment = c.hitsounds().moment(MomentId(key.moment));
        assert_eq!(moment.strike(&lane), Some(&strike));
        assert_eq!(moment.hit_volume(&lane), 42);
    };
    c.copy();
    assert_eq!(c.paste(1520.).added, 1);
    check(&c);
    c.move_selected(100., None, 0.);
    check(&c);
    let keys = c.selected_keys_in_order();
    c.begin("Drag");
    c.move_by_in_view(&keys, 50., 0, None);
    c.commit();
    check(&c);
    c.quantize_with_strength(100.0);
    check(&c);
}

#[test]
fn large_drag_keeps_one_step_undo() {
    let lane = lane_normal();
    let mut h = empty_composer().hitsounds().clone();
    for i in 0..5000 {
        let id = h.add_moment(SongTime::from_ms(f64::from(i * 20)), 80);
        h.add_hit(id, lane.clone());
    }
    let mut composer = Composer::new(h);
    let keys: Vec<_> = (0..5000).map(|moment| HitKey { moment, lane: lane.clone() }).collect();
    composer.selected.replace(keys.clone());
    composer.begin("Move");
    let start = std::time::Instant::now();
    composer.move_by_in_view(&keys, 7., 0, None);
    let first = start.elapsed();
    let start = std::time::Instant::now();
    composer.move_by_in_view(&keys, 2., 0, None);
    eprintln!("5000 selected hits first {first:?}, next {:?}", start.elapsed());
    composer.commit();
    assert_eq!(composer.selected.items().len(), 5000);
    for key in composer.selected.items() {
        assert_eq!(composer.hitsounds().moments()[key.moment].time().ms() % 20., 9.);
    }
    composer.undo();
    assert_eq!(composer.hitsounds().moments().len(), 5000);
    assert_eq!(composer.selected_keys_in_order(), keys);
    composer.redo();
    assert_eq!(composer.hitsounds().moments().len(), 10000);
}

fn lane_normal() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) }
}

fn lane_clap() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) }
}

/// T3 (build 3 findings 14, 64): paste onto a lane-time that already has a hit keeps that hit,
/// says so, and selects only the hits that exist.
#[test]
fn paste_onto_an_existing_hit_keeps_it_and_reports_the_skip() {
    let mut composer = empty_composer();
    let clap = lane_clap();
    composer.add(1000.0, clap.clone(), 80, 5.0);
    composer.add(1500.0, clap.clone(), 40, 5.0);
    composer.select_all();
    composer.copy();

    let report = composer.paste(1500.0);

    assert_eq!(report, PasteReport { added: 1, skipped: 1 });
    let at = |ms: f64| composer.hitsounds().moments().iter().position(|m| (m.time().ms() - ms).abs() < 1.0);
    let kept = at(1500.0).unwrap();
    assert_eq!(composer.hitsounds().moments()[kept].hit_volume(&clap), 40, "the existing hit keeps its volume");
    let new = at(2000.0).expect("the second hit lands at 2000 ms");
    assert_eq!(composer.selected_keys_in_order(), vec![HitKey { moment: new, lane: clap.clone() }], "only the pasted hit is selected");
}

/// T3 in default mode: the existing hit keeps its color and volume (no smart-swap over it).
#[test]
fn default_mode_paste_onto_an_existing_hit_keeps_its_color_and_volume() {
    let mut composer = empty_composer();
    composer.default_hitsound_mode = true;
    let clap = lane_clap();
    composer.add(1000.0, clap.clone(), 80, 5.0);
    composer.add(1500.0, clap.clone(), 40, 5.0);
    let at = |c: &Composer, ms: f64| c.hitsounds().moments().iter().position(|m| (m.time().ms() - ms).abs() < 1.0).unwrap();
    let (first, kept) = (at(&composer, 1000.0), at(&composer, 1500.0));
    composer.apply("colors", |h| {
        h.set_hit_color(dawsu_hitsounding::MomentId(first), &clap, Some("#FF0000"));
        h.set_hit_color(dawsu_hitsounding::MomentId(kept), &clap, Some("#00FF00"));
    });
    let kept_color = composer.hitsounds().moments()[kept].hit_color(&clap).map(str::to_owned);
    assert!(kept_color.is_some(), "the fixture hit has a color");
    let kept_volume = composer.hitsounds().moments()[kept].hit_volume(&clap);
    composer.selected.replace([HitKey { moment: first, lane: clap.clone() }]);
    composer.copy();

    let report = composer.paste(1500.0);

    assert_eq!(report, PasteReport { added: 0, skipped: 1 });
    let kept = at(&composer, 1500.0);
    assert_eq!(composer.hitsounds().moments()[kept].hit_color(&clap).map(str::to_owned), kept_color, "the existing hit keeps its color");
    assert_eq!(composer.hitsounds().moments()[kept].hit_volume(&clap), kept_volume, "the existing hit keeps its volume");
    assert!(composer.selected_keys_in_order().is_empty(), "nothing new was placed, so nothing is selected");
}

/// T4 (build 3 finding 40): the whistle shares the hit's custom index, and its lane gets a row.
#[test]
fn a_whistle_on_an_index_2_hit_adds_its_lane_row() {
    let mut composer = empty_composer();
    let normal2 = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) };
    let whistle2 = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(2) };
    composer.add(1000.0, normal2, 80, 5.0);
    assert!(composer.toggle_selection_addition(Hitsound::Whistle));
    assert!(composer.hitsounds().moments()[0].has_hit(&whistle2));
    assert!(composer.lanes.contains(&whistle2), "the new lane has a composer row");
    let rows = composer.lanes.len();
    composer.undo();
    assert_eq!(composer.lanes.len(), rows - 1, "undo leaves no empty lane row behind");
    assert!(!composer.lanes.contains(&whistle2));
    composer.redo();
    assert!(composer.lanes.contains(&whistle2), "redo shows the lane row again");
}

#[test]
fn undo_and_redo_of_a_drag_select_its_hits_unless_others_were_picked() {
    let mut c = empty_composer();
    let lane = lane_normal();
    c.add(100., lane.clone(), 95, 5.);
    c.add(200., lane.clone(), 95, 5.);
    let original: Vec<_> = (0..2).map(|moment| HitKey { moment, lane: lane.clone() }).collect();
    c.selected.replace(original.clone());
    c.begin("Move");
    c.move_by_in_view(&original, 30., 0, None);
    c.move_by_in_view(&original, 35., 0, None);
    c.commit();
    let moved = c.selected.snapshot();
    assert_eq!(moved.0.len(), 2);
    assert_ne!(moved.0, original);
    c.undo();
    assert_eq!(c.selected_keys_in_order(), original);
    c.redo();
    assert_eq!(c.selected.snapshot(), moved);
    c.selected.clear();
    c.undo();
    assert!(c.selected.is_empty());
    c.redo();
    assert!(c.selected.is_empty());

    {
        let mut c = empty_composer();
        let lane = lane_normal();
        let first = HitKey { moment: 0, lane: lane.clone() };
        let other = HitKey { moment: 1, lane: lane.clone() };
        c.add(100., lane.clone(), 95, 5.);
        c.add(200., lane, 90, 5.);
        let drag = |c: &mut Composer, key: &HitKey| {
            c.selected.replace([key.clone()]);
            c.begin("Move");
            c.move_by_in_view(std::slice::from_ref(key), 30., 0, None);
            c.commit();
        };
        drag(&mut c, &first);
        c.selected.replace([other.clone()]);
        c.undo();
        assert_eq!(c.selected.primary(), Some(&other));
        // New drag reuses both the abandoned history position and destination ID.
        drag(&mut c, &other);
        c.undo();
        assert_eq!(c.selected.primary(), Some(&other));
        c.redo();
        assert_eq!(c.selected.primary().unwrap().moment, 2);
    }
}

#[test]
fn undo_and_redo_preserve_surviving_selection() {
    let mut composer = empty_composer();
    let normal = lane_normal();
    let clap = lane_clap();
    composer.add(100.0, normal.clone(), 80, 5.0);
    composer.add(200.0, clap.clone(), 80, 5.0);

    let k1 = HitKey { moment: 0, lane: normal.clone() };
    let k2 = HitKey { moment: 1, lane: clap.clone() };
    composer.selected.replace([k1.clone(), k2.clone()]);

    composer.undo();
    let after_undo = composer.selected_keys_in_order();
    assert_eq!(after_undo, vec![k1.clone()]);

    composer.redo();
    let after_redo = composer.selected_keys_in_order();
    assert_eq!(after_redo, vec![k1]);
}

#[test]
fn draw_paint_inserts_dense_hits_under_10ms_apart() {
    let mut composer = empty_composer();
    let lane = lane_normal();
    composer.lanes = vec![lane];
    // Fast tempo (500 BPM => 120 ms/beat) with 1/16 snap => 7.5 ms step (< 10 ms).
    composer.tempo = TempoMap::new(vec![TimingSection { start: SongTime::from_ms(0.0), beat_length_ms: 120.0, beats_per_bar: 4 }]);
    composer.spacing = SnapSpacing::fraction(16).unwrap();

    let mut tools = ToolBox::new();
    tools.select_tool(ToolKind::Draw, &mut composer);

    tools.down(&mut composer, PointerInput::at(0.0, 0));
    tools.moved(&mut composer, PointerInput::at(15.0, 0));
    tools.up(&mut composer, PointerInput::at(15.0, 0));

    assert_eq!(composer.hitsounds().moments().len(), 3);
}

#[test]
fn set_moment_volume_at_updates_nearest_moment_and_supports_undo() {
    let mut composer = empty_composer();
    let normal = lane_normal();
    composer.add(1000.0, normal.clone(), 80, 5.0);
    composer.add(2000.0, normal, 80, 5.0);

    // Updates the nearest moment within 5 ms without requiring selection, clamping to 5..100.
    assert!(composer.set_moment_volume_at(1002.0, 42, None));
    assert_eq!(composer.hitsounds().moments()[0].reference_volume(), 42);
    assert_eq!(composer.hitsounds().moments()[1].reference_volume(), 80);

    assert!(composer.set_moment_volume_at(2000.0, 1, None));
    assert_eq!(composer.hitsounds().moments()[1].reference_volume(), 5);

    // Undo reverts the last inline volume edit cleanly.
    composer.undo();
    assert_eq!(composer.hitsounds().moments()[1].reference_volume(), 80);

    // Missing moment returns false cleanly.
    assert!(!composer.set_moment_volume_at(9999.0, 50, None));

    {
        let mut composer = empty_composer();
        let normal = lane_normal();
        let clap = lane_clap();
        composer.add(100.0, normal.clone(), 80, 5.0);
        composer.add(100.0, clap.clone(), 80, 5.0);
        composer.selected.replace([HitKey { moment: 0, lane: normal.clone() }, HitKey { moment: 0, lane: clap.clone() }]);

        let scope = BTreeSet::from([clap.clone()]);
        assert!(composer.volume_for_lanes(55, false, Some(&scope)), "one lane of a moment without an object");
        let m = composer.hitsounds().moment(MomentId(0));
        assert_eq!(m.place(), Place::NoObject, "one lane of a moment without an object");
        assert_eq!(m.hit_volume(&clap), 55, "one lane of a moment without an object");
        assert_eq!(m.hit_volume(&normal), 80, "one lane of a moment without an object");
    }
}

#[test]
fn set_moment_volume_at_collapses_uniform_overrides_after_floor_clamp() {
    let mut composer = empty_composer();
    let normal = lane_normal();
    let clap = lane_clap();
    composer.add(1000.0, normal.clone(), 80, 5.0);
    composer.add(1000.0, clap.clone(), 80, 5.0);
    assert!(composer.set_moment_volume_at(1000.0, 40, Some(&BTreeSet::from([clap.clone()]))));
    assert!(composer.hitsounds().moments()[0].has_hit_volume_overrides());

    // Moving moment volume to the floor clamps both hits to SAVED_VOLUME_FLOOR (5), so
    // per-hit overrides are now uniform and must collapse cleanly.
    assert!(composer.set_moment_volume_at(1000.0, 5, None));
    let moment = &composer.hitsounds().moments()[0];
    assert_eq!(moment.volume(), dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR);
    assert!(!moment.has_hit_volume_overrides(), "uniform floor-clamped hits must collapse overrides");
}

#[test]
fn nudge_ms_moves_by_exact_one_millisecond_without_merging_nearby_hits() {
    let mut composer = empty_composer();
    let normal = lane_normal();
    composer.add(1000.0, normal.clone(), 80, 0.0);
    composer.add(1002.0, normal.clone(), 80, 0.0);
    assert_eq!(composer.hitsounds().moments().len(), 2);
    composer.selected.replace([HitKey { moment: 0, lane: normal.clone() }]);

    composer.nudge_ms(1.0);
    assert!(composer.hitsounds().moments().iter().any(|m| (m.time().ms() - 1001.0).abs() < 1e-6 && m.has_hit(&normal)));
    assert!(composer.hitsounds().moments().iter().any(|m| (m.time().ms() - 1002.0).abs() < 1e-6 && m.has_hit(&normal)));

    composer.nudge_ms(-2.0);
    assert!(composer.hitsounds().moments().iter().any(|m| (m.time().ms() - 999.0).abs() < 1e-6 && m.has_hit(&normal)));
    composer.undo();
    assert!(composer.hitsounds().moments().iter().any(|m| (m.time().ms() - 1001.0).abs() < 1e-6 && m.has_hit(&normal)));
}

#[test]
fn cancel_move_stroke_restores_selection_without_out_of_bounds_panic() {
    use dawsu_editor::tools::{PointerInput, ToolBox, ToolKind};

    let mut composer = empty_composer();
    let normal = lane_normal();
    let clap = lane_clap();
    composer.add(1000.0, normal.clone(), 80, 0.0);
    composer.add(1000.0, clap.clone(), 80, 0.0);
    assert_eq!(composer.hitsounds().moments().len(), 1);
    composer.selected.replace([HitKey { moment: 0, lane: normal.clone() }]);

    let mut tools = ToolBox::new();
    tools.select_tool(ToolKind::Select, &mut composer);
    let mut down = PointerInput::at(1000.0, 0);
    down.x = 100.0;
    down.y = 10.0;
    tools.down(&mut composer, down);
    // Dragging `normal` to 2000 ms creates a second moment (index 1) and updates `selected` to moment 1.
    let mut drag = PointerInput::at(2000.0, 0);
    drag.x = 300.0;
    drag.y = 10.0;
    tools.moved(&mut composer, drag);
    assert_eq!(composer.hitsounds().moments().len(), 2);

    // Esc mid-Move cancels the transaction (back to 1 moment) and must restore valid selection.
    tools.cancel(&mut composer);
    assert_eq!(composer.hitsounds().moments().len(), 1);
    assert!(
        composer.selected.items().iter().all(|k| k.moment < composer.hitsounds().moments().len()),
        "cancelled Move stroke must not leave out-of-bounds moment index in selection"
    );
    // Next edit on selection must not panic.
    composer.nudge_ms(10.0);
}
