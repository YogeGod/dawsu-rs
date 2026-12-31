use super::*;
use dawsu_editor::keys::Mods;
use dawsu_editor::tools::PointerSurface;
use dawsu_editor_composer::HitKey;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
use dawsu_hitsounding::{Decompiled, decompile};
use dawsu_osu_format::OsuFile;
use std::collections::BTreeSet;

fn clap() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) }
}

/// Two circles. At 1000: hitnormal 80 at the moment's own volume, clap 50 with its own volume.
fn normal_80_clap_50() -> (Composer, SampleIdentity) {
    let map = OsuFile::read(
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n"
            .to_vec(),
    )
    .file;
    let Decompiled::Done(hits) = decompile(&map, &[], &|| false, &mut |_, _| {}) else {
        panic!("fixture");
    };
    let mut c = Composer::new(hits);
    let normal = c.hitsounds().moments()[0].hits().next().unwrap().clone();
    c.add(1000.0, clap(), 80, 5.0);
    c.volume_for_lanes(80, false, None);
    assert!(c.volume_for_lanes(50, false, Some(&BTreeSet::from([clap()]))));
    (c, normal)
}

fn bar(time: f64, value: f64, mods: Mods) -> PointerInput {
    PointerInput { row_value: Some(value), surface: PointerSurface::ValueLane, mods, ..PointerInput::at(time, 0) }
}

fn normal_and_clap(c: &Composer, normal: &SampleIdentity) -> (i32, i32) {
    let moment = &c.hitsounds().moments()[0];
    (moment.hit_volume(normal), moment.hit_volume(&clap()))
}

#[test]
fn dragging_a_bar_moves_every_lane_together_and_a_lane_stopped_at_5_stays_there_after_release() {
    let (mut c, normal) = normal_80_clap_50();
    let mut stroke = ControllerStroke::start(&mut c, bar(1000.0, 90.0, Mods::NONE), 1.0, None, None, ToolKind::Select).unwrap();
    assert_eq!(normal_and_clap(&c, &normal), (90, 60));
    stroke.apply(&mut c, bar(1000.0, 100.0, Mods::NONE));
    assert_eq!(normal_and_clap(&c, &normal), (100, 70));
    stroke.apply(&mut c, bar(1000.0, 20.0, Mods::NONE));
    assert_eq!(normal_and_clap(&c, &normal), (20, 5), "the clap stops at 5");
    stroke.finish(&mut c, bar(1000.0, 90.0, Mods::NONE));
    assert_eq!(normal_and_clap(&c, &normal), (90, 60), "within one drag the clap gets its difference back");

    // After the drag ends, a lane that stopped at 5 keeps 5 as its new volume.
    let mut down = ControllerStroke::start(&mut c, bar(1000.0, 20.0, Mods::NONE), 1.0, None, None, ToolKind::Select).unwrap();
    down.finish(&mut c, bar(1000.0, 20.0, Mods::NONE));
    assert_eq!(normal_and_clap(&c, &normal), (20, 5));
    let mut up = ControllerStroke::start(&mut c, bar(1000.0, 90.0, Mods::NONE), 1.0, None, None, ToolKind::Select).unwrap();
    up.finish(&mut c, bar(1000.0, 90.0, Mods::NONE));
    assert_eq!(normal_and_clap(&c, &normal), (90, 75));
    c.undo();
    c.undo();
    assert_eq!(normal_and_clap(&c, &normal), (90, 60));
}

#[test]
fn ctrl_dragging_several_bars_spreads_every_sound_around_their_mean() {
    let (mut c, normal) = normal_80_clap_50();
    c.selected.replace([HitKey { moment: 0, lane: clap() }, HitKey { moment: 1, lane: normal.clone() }]);
    let second = |c: &Composer| c.hitsounds().moments()[1].hit_volume(&normal);
    let at = |y: f64| PointerInput { y, ..bar(1000.0, 80.0, Mods::CTRL) };
    // The mean of 80, 50 and 100 is 76.7; moving up 60 px doubles each sound's distance from it.
    let mut stroke = ControllerStroke::start(&mut c, at(0.0), 1.0, None, None, ToolKind::Select).unwrap();
    stroke.apply(&mut c, at(-60.0));
    assert_eq!((normal_and_clap(&c, &normal), second(&c)), ((83, 23), 100));
    stroke.finish(&mut c, at(30.0));
    assert_eq!((normal_and_clap(&c, &normal), second(&c)), ((78, 63), 88));
    c.undo();
    assert_eq!((normal_and_clap(&c, &normal), second(&c)), ((80, 50), 100));

    // Moving up 180 px puts each sound 4 times as far from the mean, which would take the clap
    // to -30: a spread never takes a sound under 5%.
    let mut stroke = ControllerStroke::start(&mut c, at(0.0), 1.0, None, None, ToolKind::Select).unwrap();
    stroke.finish(&mut c, at(-180.0));
    assert_eq!((normal_and_clap(&c, &normal), second(&c)), ((90, 5), 100));
}

#[test]
fn dragging_several_bars_moves_each_moment_by_its_own_change() {
    let (mut c, normal) = normal_80_clap_50();
    c.selected.replace([HitKey { moment: 0, lane: clap() }, HitKey { moment: 1, lane: normal.clone() }]);
    let second = |c: &Composer| c.hitsounds().moments()[1].volume();
    assert_eq!(second(&c), 100);
    let mut stroke = ControllerStroke::start(&mut c, bar(1000.0, 80.0, Mods::NONE), 1.0, None, None, ToolKind::Select).unwrap();
    stroke.apply(&mut c, bar(1000.0, 90.0, Mods::NONE));
    assert_eq!((normal_and_clap(&c, &normal), second(&c)), ((90, 60), 100));
    stroke.finish(&mut c, bar(1000.0, 20.0, Mods::NONE));
    assert_eq!((normal_and_clap(&c, &normal), second(&c)), ((20, 5), 40));
}

/// `normal_80_clap_50` after its hitnormal is deleted: the moment keeps 80, the clap plays at 50.
fn clap_50_at_a_moment_of_80() -> Composer {
    let (mut c, normal) = normal_80_clap_50();
    c.selected.replace([HitKey { moment: 0, lane: normal }]);
    c.remove_selected();
    assert_eq!((c.hitsounds().moments()[0].volume(), c.hitsounds().moments()[0].hit_volume(&clap())), (80, 50));
    c
}

#[test]
fn dragging_a_bar_no_hit_plays_at_moves_from_the_hit_that_plays() {
    let mut c = clap_50_at_a_moment_of_80();
    let clap_volume = |c: &Composer| c.hitsounds().moments()[0].hit_volume(&clap());
    let mut stroke = ControllerStroke::start(&mut c, bar(1000.0, 80.0, Mods::NONE), 1.0, None, None, ToolKind::Select).unwrap();
    assert_eq!(clap_volume(&c), 80, "the moment's own 80 is not where the clap plays");
    stroke.finish(&mut c, bar(1000.0, 90.0, Mods::NONE));
    assert_eq!(clap_volume(&c), 90);
    c.undo();
    assert_eq!(clap_volume(&c), 50);

    // Several bars move by the pointer's change from where each one plays.
    let normal = c.hitsounds().moments()[1].hits().next().unwrap().clone();
    c.selected.replace([HitKey { moment: 0, lane: clap() }, HitKey { moment: 1, lane: normal }]);
    let second = |c: &Composer| c.hitsounds().moments()[1].volume();
    let mut stroke = ControllerStroke::start(&mut c, bar(1000.0, 80.0, Mods::NONE), 1.0, None, None, ToolKind::Select).unwrap();
    assert_eq!((clap_volume(&c), second(&c)), (50, 100), "a click without a move changes nothing");
    stroke.finish(&mut c, bar(1000.0, 70.0, Mods::NONE));
    assert_eq!((clap_volume(&c), second(&c)), (40, 90));
}

#[test]
fn painting_bars_moves_every_lane_together_and_keeps_their_difference() {
    let (mut c, normal) = normal_80_clap_50();
    let mut stroke = ControllerStroke::start(&mut c, bar(900.0, 20.0, Mods::ALT), 1.0, None, None, ToolKind::Select).unwrap();
    stroke.apply(&mut c, bar(1100.0, 20.0, Mods::ALT));
    assert_eq!(normal_and_clap(&c, &normal), (20, 5), "the clap stops at 5");
    stroke.apply(&mut c, bar(1100.0, 90.0, Mods::ALT));
    stroke.finish(&mut c, bar(900.0, 90.0, Mods::ALT));
    assert_eq!(normal_and_clap(&c, &normal), (90, 60), "painting back over it in the same stroke");
    assert_eq!(c.hitsounds().moments()[1].volume(), 100, "the stroke never reached the second circle");
}

#[test]
fn painting_two_moments_in_one_stroke_moves_each_from_its_own_start() {
    let (mut c, normal) = normal_80_clap_50();
    c.add(1500.0, clap(), 80, 5.0);
    assert!(c.volume_for_lanes(90, false, Some(&BTreeSet::from([clap()]))));
    let second = |c: &Composer| {
        let moment = &c.hitsounds().moments()[1];
        (moment.hit_volume(&normal), moment.hit_volume(&clap()))
    };
    assert_eq!((normal_and_clap(&c, &normal), second(&c)), ((80, 50), (100, 90)));
    let mut stroke = ControllerStroke::start(&mut c, bar(900.0, 20.0, Mods::ALT), 1.0, None, None, ToolKind::Select).unwrap();
    stroke.apply(&mut c, bar(1600.0, 20.0, Mods::ALT));
    assert_eq!((normal_and_clap(&c, &normal), second(&c)), ((20, 5), (20, 10)));
    stroke.apply(&mut c, bar(1600.0, 60.0, Mods::ALT));
    stroke.finish(&mut c, bar(900.0, 60.0, Mods::ALT));
    assert_eq!((normal_and_clap(&c, &normal), second(&c)), ((60, 30), (60, 50)));
    c.undo();
    assert_eq!((normal_and_clap(&c, &normal), second(&c)), ((80, 50), (100, 90)), "one stroke is one undo step");
}

#[test]
fn scoped_alt_paint_only_changes_lanes_in_scope() {
    let (mut c, normal) = normal_80_clap_50();
    let scope = BTreeSet::from([normal.clone()]);
    let mut stroke = ControllerStroke::start(&mut c, bar(900.0, 25.0, Mods::ALT), 1.0, Some(&scope), Some(&normal), ToolKind::Select).unwrap();
    stroke.finish(&mut c, bar(1100.0, 25.0, Mods::ALT));
    assert_eq!(normal_and_clap(&c, &normal), (25, 50), "unscoped clap stays at 50");
    c.undo();
    assert_eq!(normal_and_clap(&c, &normal), (80, 50));
}

#[test]
fn draw_tool_paints_smoothly_handles_click_in_place_and_cancels_empty_drag() {
    let (mut c, normal) = normal_80_clap_50();
    let scope = BTreeSet::from([normal.clone()]);
    // Empty-space sweep with Draw tool leaves history clean (cancels rather than committing).
    let before_undo = c.history.can_undo();
    let mut empty = ControllerStroke::start(&mut c, bar(200.0, 30.0, Mods::NONE), 1.0, Some(&scope), Some(&normal), ToolKind::Draw).unwrap();
    empty.finish(&mut c, bar(400.0, 60.0, Mods::NONE));
    assert_eq!(c.history.can_undo(), before_undo);
    assert_eq!((c.hitsounds().moments()[0].hit_volume(&normal), c.hitsounds().moments()[1].hit_volume(&normal)), (80, 100));

    // Vertical drag at exact bar timestamp updates live on every frame (no 1-frame ramp lag).
    let mut exact = ControllerStroke::start(&mut c, bar(1000.0, 40.0, Mods::NONE), 0.2, Some(&scope), Some(&normal), ToolKind::Draw).unwrap();
    assert_eq!(c.hitsounds().moments()[0].hit_volume(&normal), 40);
    exact.apply(&mut c, bar(1000.0, 90.0, Mods::NONE));
    assert_eq!(c.hitsounds().moments()[0].hit_volume(&normal), 90);
    exact.apply(&mut c, bar(1000.0, 20.0, Mods::NONE));
    assert_eq!(c.hitsounds().moments()[0].hit_volume(&normal), 20);
    exact.finish(&mut c, bar(1000.0, 20.0, Mods::NONE));
    c.undo();
    assert_eq!(c.hitsounds().moments()[0].hit_volume(&normal), 80);

    // Click 6 px off-center (30 ms at zoom 0.2) + 1 px wobble stays smoothly anchored until unanchored.
    let mut tap = ControllerStroke::start(&mut c, bar(1030.0, 40.0, Mods::NONE), 0.2, Some(&scope), Some(&normal), ToolKind::Draw).unwrap();
    assert_eq!(c.hitsounds().moments()[0].hit_volume(&normal), 40);
    tap.apply(&mut c, bar(1035.0, 55.0, Mods::NONE));
    assert_eq!(c.hitsounds().moments()[0].hit_volume(&normal), 55);
    tap.finish(&mut c, bar(1035.0, 55.0, Mods::NONE));
    c.undo();
    assert_eq!(c.hitsounds().moments()[0].hit_volume(&normal), 80);

    // Fast horizontal Draw sweep interpolates both moments in one undo step.
    let mut sweep = ControllerStroke::start(&mut c, bar(900.0, 20.0, Mods::NONE), 1.0, Some(&scope), Some(&normal), ToolKind::Draw).unwrap();
    sweep.finish(&mut c, bar(1600.0, 90.0, Mods::NONE));
    assert_eq!(c.hitsounds().moments()[0].hit_volume(&normal), 30);
    assert_eq!(c.hitsounds().moments()[1].hit_volume(&normal), 80);
    c.undo();
    assert_eq!((c.hitsounds().moments()[0].hit_volume(&normal), c.hitsounds().moments()[1].hit_volume(&normal)), (80, 100));
}

#[test]
fn direct_segment_grab_between_bars_drags_adjacent_endpoints_preserving_slope() {
    let (mut c, normal) = normal_80_clap_50();
    let scope = BTreeSet::from([normal.clone()]);
    // Moment 0 is at 1000 ms (80%), moment 1 is at 1500 ms (100%). Midpoint 1250 ms expects ~90%.
    // Clicking far outside the +/-12 tolerance does not grab the segment.
    assert!(ControllerStroke::start(&mut c, bar(1250.0, 40.0, Mods::NONE), 1.0, Some(&scope), Some(&normal), ToolKind::Select).is_none());
    let mut stroke = ControllerStroke::start(&mut c, bar(1250.0, 88.0, Mods::NONE), 1.0, Some(&scope), Some(&normal), ToolKind::Select).unwrap();
    assert_eq!((c.hitsounds().moments()[0].hit_volume(&normal), c.hitsounds().moments()[1].hit_volume(&normal)), (80, 100));
    stroke.finish(&mut c, bar(1250.0, 68.0, Mods::NONE));
    assert_eq!((c.hitsounds().moments()[0].hit_volume(&normal), c.hitsounds().moments()[1].hit_volume(&normal)), (60, 80));
    assert_eq!(c.hitsounds().moments()[0].hit_volume(&clap()), 50, "unscoped clap stays at 50");
    c.undo();
    assert_eq!((c.hitsounds().moments()[0].hit_volume(&normal), c.hitsounds().moments()[1].hit_volume(&normal)), (80, 100));
}

fn normal_index_2() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) }
}

/// Default mode. At 1000: hitnormal and clap at 100, a kept index-2 hit at 30. At 1500: hitnormal at 100.
fn default_mode_with_kept_hit() -> (Composer, SampleIdentity) {
    let map = OsuFile::read(
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n"
            .to_vec(),
    )
    .file;
    let Decompiled::Done(hits) = decompile(&map, &[], &|| false, &mut |_, _| {}) else {
        panic!("fixture");
    };
    let mut c = Composer::new(hits);
    c.default_hitsound_mode = true;
    let normal = c.hitsounds().moments()[0].hits().next().unwrap().clone();
    c.apply("fixture", |h| {
        h.add_hit_with_volume(MomentId(0), clap(), 100);
        h.add_hit_with_volume(MomentId(0), normal_index_2(), 30);
    });
    (c, normal)
}

/// The (hitnormal, clap, kept) volumes at 1000.
fn skin_and_kept(c: &Composer, normal: &SampleIdentity) -> (i32, i32, i32) {
    let moment = &c.hitsounds().moments()[0];
    (moment.hit_volume(normal), moment.hit_volume(&clap()), moment.hit_volume(&normal_index_2()))
}

/// Fix round 1 item 1: in Default mode a Volume-lane drag, paint or spread sets the skin hits
/// as one group; the kept index-2 hit keeps its own volume unless the stroke is on its row.
#[test]
fn default_mode_volume_strokes_keep_the_kept_hit_volume() {
    let (mut c, normal) = default_mode_with_kept_hit();
    let drag = |c: &mut Composer, value: f64, mods: Mods, scope: Option<&BTreeSet<SampleIdentity>>| {
        let mut stroke = ControllerStroke::start(c, bar(1000.0, value, mods), 1.0, scope, None, ToolKind::Select).unwrap();
        stroke.finish(c, bar(1000.0, value, mods));
    };
    drag(&mut c, 70.0, Mods::NONE, None);
    assert_eq!(skin_and_kept(&c, &normal), (70, 70, 30), "a drag sets the skin hits only");
    c.undo();
    assert_eq!(skin_and_kept(&c, &normal), (100, 100, 30), "undo restores the drag");
    drag(&mut c, 60.0, Mods::ALT, None);
    assert_eq!(skin_and_kept(&c, &normal), (60, 60, 30), "a paint sets the skin hits only");
    c.undo();
    drag(&mut c, 50.0, Mods::NONE, Some(&BTreeSet::from([normal.clone()])));
    assert_eq!(skin_and_kept(&c, &normal), (50, 50, 30), "a drag on the hitnormal row keeps the skin hits one volume");
    c.undo();
    drag(&mut c, 50.0, Mods::NONE, Some(&BTreeSet::from([normal_index_2()])));
    assert_eq!(skin_and_kept(&c, &normal), (100, 100, 50), "a drag on the kept row sets the kept hit only");
    c.undo();
    assert_eq!(skin_and_kept(&c, &normal), (100, 100, 30));
    // A drag on the hitnormal and kept rows moves both by the drag; the clap follows the hitnormal.
    let both = BTreeSet::from([normal.clone(), normal_index_2()]);
    let mut stroke = ControllerStroke::start(&mut c, bar(1000.0, 90.0, Mods::NONE), 1.0, Some(&both), Some(&normal), ToolKind::Select).unwrap();
    stroke.finish(&mut c, bar(1000.0, 90.0, Mods::NONE));
    assert_eq!(skin_and_kept(&c, &normal), (90, 90, 20), "a drag on both rows moves both");
    c.undo();
    // Only the kept hit selected: an unscoped drag on its bar sets that hit only.
    c.selected.replace([HitKey { moment: 0, lane: normal_index_2() }]);
    drag(&mut c, 50.0, Mods::NONE, None);
    assert_eq!(skin_and_kept(&c, &normal), (100, 100, 50), "a drag with only the kept hit selected sets that hit only");
    c.undo();
    assert_eq!(skin_and_kept(&c, &normal), (100, 100, 30));

    assert!(c.set_moment_volume_at(1500.0, 50, None));
    c.selected.replace([HitKey { moment: 0, lane: normal.clone() }, HitKey { moment: 1, lane: normal.clone() }]);
    let at = |y: f64| PointerInput { y, ..bar(1000.0, 80.0, Mods::CTRL) };
    // Down 60 px pulls every spread sound onto the mean of 100, 100 and 50 (83); the kept hit is not one.
    let mut spread = ControllerStroke::start(&mut c, at(0.0), 1.0, None, None, ToolKind::Select).unwrap();
    spread.finish(&mut c, at(60.0));
    assert_eq!((skin_and_kept(&c, &normal), c.hitsounds().moments()[1].hit_volume(&normal)), ((83, 83, 30), 83), "a spread keeps the kept hit at 30");
    c.undo();
    assert_eq!(skin_and_kept(&c, &normal), (100, 100, 30));
}

/// Fix round 2 (tests#2 M2): in Default mode a segment grab between the bars at 1000 and 1500
/// is a moment edit on both bars: the skin hits move, the kept hit stays at 30, even when the
/// kept hit is the only hit selected.
#[test]
fn default_mode_segment_grab_keeps_the_kept_hit_volume() {
    let (mut c, normal) = default_mode_with_kept_hit();
    c.selected.replace([HitKey { moment: 0, lane: normal_index_2() }]);
    let at_1500 = |c: &Composer| c.hitsounds().moments()[1].hit_volume(&normal);
    let mut stroke =
        ControllerStroke::start(&mut c, bar(1250.0, 100.0, Mods::NONE), 1.0, None, None, ToolKind::Select).expect("a click on the segment grabs it");
    stroke.finish(&mut c, bar(1250.0, 70.0, Mods::NONE));
    assert_eq!((skin_and_kept(&c, &normal), at_1500(&c)), ((70, 70, 30), 70), "a segment grab keeps the kept hit at 30");
    c.undo();
    assert_eq!((skin_and_kept(&c, &normal), at_1500(&c)), ((100, 100, 30), 100), "undo restores both bars");
}
