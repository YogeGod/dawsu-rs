use super::*;

const MOODS: [Mood; 5] = [Mood::Idle, Mood::Thinking, Mood::Recording, Mood::Picking { toward: 1.0 }, Mood::Picking { toward: -1.0 }];

/// `pose_in` sampled every 1/240 s from `from` to `to`.
fn samples_in(from: f64, to: f64, mood: Mood) -> impl Iterator<Item = (f64, Pose)> {
    let steps = ((to - from) * 240.0) as usize;
    (0..=steps).map(move |i| {
        let now = from + i as f64 / 240.0;
        (now, pose_in(now, None, mood))
    })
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
