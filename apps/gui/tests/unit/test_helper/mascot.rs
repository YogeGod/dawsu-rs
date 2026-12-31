use super::*;

const MOODS: [Mood; 5] = [Mood::Idle, Mood::Thinking, Mood::Recording, Mood::Picking { toward: 1.0 }, Mood::Picking { toward: -1.0 }];
const REACTIONS: [Reaction; 2] = [Reaction::BugSaved, Reaction::StepPassed];
const FACES: [Face; 9] = [Face::Idle1, Face::Idle2, Face::Hover, Face::Thinking, Face::Recording, Face::Picking, Face::BugSaved, Face::StepPassed, Face::Click];

/// `pose_in` sampled every 1/240 s from `from` to `to`.
fn samples_in(from: f64, to: f64, mood: Mood) -> impl Iterator<Item = (f64, Pose)> {
    let steps = ((to - from) * 240.0) as usize;
    (0..=steps).map(move |i| {
        let now = from + i as f64 / 240.0;
        (now, pose_in(now, None, mood))
    })
}

fn samples(from: f64, to: f64) -> impl Iterator<Item = (f64, Pose)> {
    samples_in(from, to, Mood::Idle)
}

#[test]
fn active_drum_moves_at_sixty_hz_without_snapping_at_the_beat() {
    assert!(next_repaint(1.0, None) <= Duration::from_secs_f64(1.0 / 60.0));
    for mood in MOODS {
        let hit = mood.beat_secs();
        let before = pose_in(hit - 0.0001, None, mood);
        let after = pose_in(hit, None, mood);
        assert!((before.stretch - after.stretch).length() < 0.005, "{mood:?} snaps at impact");
    }
}

#[test]
fn each_mood_shows_its_own_face_all_the_time() {
    let expected = [Face::Thinking, Face::Recording, Face::Picking, Face::Picking];
    for (mood, face) in MOODS.into_iter().skip(1).zip(expected) {
        assert!(samples_in(0.0, 10.0, mood).all(|(now, p)| p.face == face && mood.face(now) == face), "{mood:?} keeps its face between beats");
    }
    assert!(samples(0.0, 10.0).all(|(_, p)| matches!(p.face, Face::Idle1 | Face::Idle2)), "idle shows only the two idle frames");
    assert_eq!(Reaction::BugSaved.face(), Face::BugSaved);
    assert_eq!(Reaction::StepPassed.face(), Face::StepPassed);
}

#[test]
fn idle_hits_change_sides_every_half_second() {
    assert_eq!(hit_side(0.1, Mood::Idle), -1.0);
    assert_eq!(hit_side(0.6, Mood::Idle), 1.0);
}

#[test]
fn each_stick_hit_squashes_then_springs_back() {
    let on_hit = pose(2.5, None).stretch.y;
    let rebound = pose(2.58, None).stretch.y;
    assert!(on_hit < 0.94, "squashed on the hit: {on_hit}");
    assert!(rebound > on_hit + 0.06, "springs back: {rebound}");
    assert!(pose(2.5, None).lift.abs() < 0.01, "lands on the hit");
    assert!(pose(2.75, None).lift > 2.5, "bobs up between hits");
}

#[test]
fn the_motion_stays_small_and_never_jumps_in_any_mood() {
    for mood in MOODS {
        let mut last: Option<Pose> = None;
        for (now, p) in samples_in(0.0, 60.0, mood) {
            assert!((-0.01..20.0).contains(&p.lift), "{mood:?} lift at {now}: {}", p.lift);
            assert!(p.tilt.abs() < 0.3, "{mood:?} tilt at {now}: {}", p.tilt);
            assert!((0.85..1.15).contains(&p.stretch.x) && (0.85..1.15).contains(&p.stretch.y), "{mood:?} stretch at {now}: {:?}", p.stretch);
            if let Some(prev) = last {
                assert!((p.lift - prev.lift).abs() < 1.0, "{mood:?} lift jumps at {now}");
                assert!((p.tilt - prev.tilt).abs() < 0.03, "{mood:?} tilt jumps at {now}");
                assert!((p.shift - prev.shift).abs() < 0.1, "{mood:?} shift jumps at {now}");
            }
            last = Some(p);
        }
    }
}

#[test]
fn a_goofy_hop_happens_in_every_window() {
    for window in 0..8 {
        let from = f64::from(window) * GOOF_EVERY;
        let highest = samples(from, from + GOOF_EVERY).map(|(_, p)| p.lift).fold(0.0_f32, f32::max);
        assert!(highest > 5.0, "window {window} has a hop: {highest}");
    }
}

#[test]
fn thinking_beats_slowly_and_tilts_its_head_without_goofing() {
    assert_eq!(hit_side(0.1, Mood::Thinking), -1.0);
    assert_eq!(hit_side(0.6, Mood::Thinking), -1.0, "still the first hit at 0.6 s");
    assert_eq!(hit_side(1.0, Mood::Thinking), 1.0);
    let tilts: Vec<f32> = samples_in(0.0, 1.8, Mood::Thinking).map(|(_, p)| p.tilt).collect();
    let (low, high) = tilts.iter().fold((f32::MAX, f32::MIN), |(l, h), t| (l.min(*t), h.max(*t)));
    assert!(high - low > 0.15, "the head tilts side to side: {low}..{high}");
    let highest = samples_in(0.0, 7.0 * GOOF_EVERY, Mood::Thinking).map(|(_, p)| p.lift).fold(0.0_f32, f32::max);
    assert!(highest < 2.0, "no goofy hops while thinking: {highest}");
}

#[test]
fn the_squash_follows_each_moods_own_beat() {
    // (mood, a stick hit of this mood, the most it may stand there, a time that is a hit only at the idle beat)
    for (mood, hit, squashed, off) in [(Mood::Thinking, 1.8, 0.97, 0.5), (Mood::Recording, 0.75, 0.92, 0.6)] {
        let on_hit = pose_in(hit, None, mood).stretch.y;
        let between = pose_in(off, None, mood).stretch.y;
        assert!(on_hit < squashed, "{mood:?} squashes on its hit at {hit}: {on_hit}");
        assert!(between > 0.975, "{mood:?} does not squash at {off}: {between}");
    }
}

#[test]
fn thinking_dots_hop_in_turn() {
    let highest = |i| (0..216).map(|s| dot_hop(f64::from(s) / 240.0, i)).fold(0.0_f32, f32::max);
    for i in 0..3 {
        assert!(highest(i) > 3.5, "dot {i} hops");
    }
    assert!(dot_hop(0.1, 0) > dot_hop(0.1, 2), "the first dot leads");
}

#[test]
fn recording_drums_fast_and_stays_focused() {
    assert_eq!(hit_side(0.1, Mood::Recording), -1.0);
    assert_eq!(hit_side(0.3, Mood::Recording), 1.0, "a hit every 0.25 s");
    let highest = samples_in(0.0, 7.0 * GOOF_EVERY, Mood::Recording).map(|(_, p)| p.lift).fold(0.0_f32, f32::max);
    assert!(highest < 2.0, "no goofy hops while recording: {highest}");
}

#[test]
fn picking_stands_on_tiptoes_and_leans_toward_the_pointer() {
    let now = 3.3;
    let right = pose_in(now, None, Mood::Picking { toward: 1.0 });
    let left = pose_in(now, None, Mood::Picking { toward: -1.0 });
    let middle = pose_in(now, None, Mood::Picking { toward: 0.0 });
    assert!(right.tilt > middle.tilt + 0.1 && left.tilt < middle.tilt - 0.1, "leans toward the pointer");
    assert!(middle.lift > pose(now, None).lift + 2.0, "on tiptoes");
    assert_eq!(pose_in(now, None, Mood::Picking { toward: 9.0 }), right, "the lean has a limit");
}

#[test]
fn it_redraws_at_60_fps_and_every_frame_during_a_reply_bounce() {
    assert_eq!(next_repaint(10.2, Some(10.0)), Duration::ZERO);
    assert!((next_repaint(11.01, Some(10.0)).as_secs_f64() - FRAME_SECS).abs() < 1e-9);
    assert!((next_repaint(100.0, None).as_secs_f64() - FRAME_SECS).abs() < 1e-9);
}

#[test]
fn a_reply_bounces_the_mascot_for_one_second_then_it_stops() {
    assert!(pose(10.1, Some(10.0)).lift > pose(10.1, None).lift + 1.0);
    assert!(pose(10.1, Some(10.0)).stretch.y > pose(10.1, None).stretch.y, "stretches on the way up");
    assert_eq!(pose(11.01, Some(10.0)), pose(11.01, None));
}

#[test]
fn hovering_wiggles_then_perks_up_until_the_pointer_leaves() {
    let mut touch = Touch::default();
    touch.hover(5.0, true);
    assert!(touch.moving(5.1));
    assert!(pose(5.05, None).touched(5.05, &touch).tilt != pose(5.05, None).tilt, "it tilts while wiggling");
    touch.hover(5.2, true);
    assert_eq!(touch.hover_from, Some(5.0), "staying on the mascot does not restart the wiggle");
    assert!(!touch.moving(5.7), "the wiggle ends after 0.6 s");
    let held = pose(5.7, None).touched(5.7, &touch);
    assert_eq!(held.tilt, pose(5.7, None).tilt, "no wiggle after 0.6 s");
    assert!((held.lift - pose(5.7, None).lift - 2.0).abs() < 1e-4, "stands taller while hovered");
    for mood in MOODS {
        assert_eq!(pose_in(5.7, None, mood).touched(5.7, &touch).face, Face::Hover, "the hover face over {mood:?}");
    }
    let saved = Some(React { kind: Reaction::BugSaved, from: 5.5 });
    assert_eq!(pose(5.7, None).reacted(5.7, saved).touched(5.7, &touch).face, Face::BugSaved, "a reaction keeps its face under the pointer");
    touch.hover(6.0, false);
    assert_eq!(pose(6.0, None).touched(6.0, &touch), pose(6.0, None), "rests once the pointer leaves");
    touch.hover(6.5, true);
    assert_eq!(touch.hover_from, Some(6.5), "coming back starts a new wiggle");
}

#[test]
fn a_click_shows_both_sticks_with_a_pop_and_a_jump_then_idles_again() {
    let touch = Touch { click_from: Some(2.0), ..Touch::default() };
    let p = pose(2.0, None).touched(2.0, &touch);
    assert_eq!(p.face, Face::Click);
    assert!((p.scale - 1.08).abs() < 1e-6, "full pop at the click");
    assert!(pose(2.175, None).touched(2.175, &touch).lift > pose(2.175, None).lift + 8.0, "jumps");
    assert!(pose(2.3, None).touched(2.3, &touch).scale < 1.01, "the pop eases back");
    assert!(touch.moving(2.3));
    assert!(!touch.moving(2.36));
    assert_eq!(pose(2.36, None).touched(2.36, &touch), pose(2.36, None));
    let reacting = Some(React { kind: Reaction::BugSaved, from: 1.5 });
    assert_eq!(pose(2.0, None).reacted(2.0, reacting).touched(2.0, &touch).face, Face::Click, "a click shows over a reaction");
}

#[test]
fn dragging_swings_it_within_limits() {
    let base = pose(4.0, None);
    assert!((base.dangled(0.2).tilt - base.tilt - 0.2).abs() < 1e-6);
    assert!((base.dangled(5.0).tilt - base.tilt - MAX_SWING).abs() < 1e-6, "the swing has a limit");
    assert!(base.dangled(-0.3).stretch.y > base.stretch.y, "stretches as it swings");
    assert_eq!(base.dangled(0.0), base);
}

#[test]
fn a_saved_bug_makes_it_cheer_then_it_stops() {
    let saved = Some(React { kind: Reaction::BugSaved, from: 20.0 });
    let cheer = pose(20.3, None).reacted(20.3, saved);
    assert_eq!(cheer.face, Face::BugSaved, "happy tears");
    assert!(cheer.lift > pose(20.3, None).lift + 8.0, "a big hop");
    assert_eq!(pose(21.6, None).reacted(21.6, saved), pose(21.6, None), "stops after 1.6 s");
    assert_eq!(pose(21.3, None).reacted(21.3, None), pose(21.3, None));
}

#[test]
fn each_reaction_shows_its_face_over_every_mood_then_the_mood_face_returns() {
    for kind in REACTIONS {
        let started = React { kind, from: 30.0 };
        assert!(started.running(30.0) && started.running(31.59) && !started.running(31.6));
        let react = Some(started);
        for mood in MOODS {
            for now in [30.0, 30.1, 30.4, 31.0, 31.59] {
                assert_eq!(pose_in(now, None, mood).reacted(now, react).face, kind.face(), "{kind:?} over {mood:?} at {now}");
            }
            for now in [29.99, 30.0 + REACT_SECS, 32.0, 40.0] {
                assert_eq!(pose_in(now, None, mood).reacted(now, react), pose_in(now, None, mood), "{kind:?} over {mood:?} is over at {now}");
            }
        }
    }
}

#[test]
fn a_reaction_crouches_hops_and_settles_without_jumps() {
    let steps = (REACT_SECS * 240.0) as usize;
    let motion: Vec<(f64, f64, f64)> = (0..=steps).map(|i| react_motion(i as f64 / 240.0)).collect();
    let near_zero = |m: (f64, f64, f64)| m.0.abs() < 0.05 && m.1.abs() < 0.005 && m.2.abs() < 0.005;
    assert!(near_zero(motion[0]) && near_zero(react_motion(REACT_SECS)), "starts and ends at rest");
    assert!(react_motion(REACT_CROUCH / 2.0).1 > 0.08, "crouches first");
    assert!(react_motion(REACT_CROUCH + REACT_HOP / 2.0).0 > 10.0, "then hops");
    assert!(react_motion(REACT_CROUCH + REACT_HOP + 0.06).1 > 0.05, "lands with a squash");
    for (i, pair) in motion.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        assert!((a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 0.02 && (a.2 - b.2).abs() < 0.03, "jumps at step {i}: {a:?} -> {b:?}");
        assert!((-0.01..15.0).contains(&b.0) && b.1.abs() < 0.12 && b.2.abs() < 0.15, "stays small at step {i}: {b:?}");
    }
}

#[test]
fn every_face_is_fitted_into_the_same_box_on_its_bottom_centre() {
    let rect = egui::Rect::from_min_size(pos2(10.0, 20.0), SIZE);
    for face in FACES {
        let picture = image::load_from_memory(picture(face).1).expect("face decodes");
        let fitted = fit(rect, vec2(picture.width() as f32, picture.height() as f32));
        assert!(rect.expand(1e-3).contains_rect(fitted), "{face:?} stays in the box: {fitted:?}");
        assert!((fitted.center_bottom() - rect.center_bottom()).length() < 1e-3, "{face:?} stands on the bottom centre");
        assert!((fitted.width() - SIZE.x).abs() < 1e-3 || (fitted.height() - SIZE.y).abs() < 1e-3, "{face:?} fills one side");
        let shape = fitted.width() / fitted.height();
        assert!((shape - picture.width() as f32 / picture.height() as f32).abs() < 1e-3, "{face:?} keeps its shape");
    }
    let small = egui::Rect::from_min_size(pos2(0.0, 0.0), SMALL);
    assert!((fit(small, vec2(512.0, 345.0)).width() - SMALL.x).abs() < 1e-3, "the small face fits the same way");
}
