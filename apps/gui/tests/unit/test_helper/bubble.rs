use super::*;

const SCREEN: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1280.0, 720.0) };
const SIZE: Vec2 = vec2(230.0, 52.0);

fn mascot_at(min: Pos2) -> Rect {
    Rect::from_min_size(min, mascot::SIZE)
}

/// Guard test for T9 item 3 (it passed before T9; `place` needed no change): wherever the
/// owner drops the mascot, its bubble sits beside it, on a side with room, and never under it.
/// A window narrower than about 604 pt (two bubbles and the mascot) can still overlap.
#[test]
fn bubble_never_covers_a_dragged_mascot_anywhere_in_the_window() {
    for screen in [SCREEN, Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0)), Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 600.0))] {
        let far = screen.max - mascot::SIZE;
        for i in 0..=20 {
            for j in 0..=10 {
                let min = pos2(far.x * i as f32 / 20.0, far.y * j as f32 / 10.0);
                let mascot = mascot_at(min);
                let spot = place(mascot, SIZE, screen);
                assert!(!spot.rect.intersects(mascot), "mascot at {min:?}: bubble {:?} covers it", spot.rect);
                assert!(screen.contains_rect(spot.rect), "mascot at {min:?}: bubble {:?} leaves {screen:?}", spot.rect);
                assert!(screen.contains(spot.tip), "the tail points inside the window");
                // Beside the mascot, never above or below it, so the panel keeps its place.
                assert!(spot.rect.bottom() > mascot.top() && spot.rect.top() < mascot.bottom(), "mascot at {min:?}: bubble beside it");
            }
        }
    }
}

#[test]
fn bubble_flips_to_the_right_near_the_left_edge() {
    let at_left = place(mascot_at(pos2(10.0, 300.0)), SIZE, SCREEN);
    assert!(!at_left.left && at_left.rect.left() > 10.0 + mascot::SIZE.x, "right of the mascot: {at_left:?}");
    let at_right = place(mascot_at(pos2(1100.0, 300.0)), SIZE, SCREEN);
    assert!(at_right.left && at_right.rect.right() < 1100.0, "left of the mascot: {at_right:?}");
    assert!(at_right.tip.x > at_right.rect.right(), "the tail points right, at the mascot");
    assert!(at_left.tip.x < at_left.rect.left(), "the tail points left, at the mascot");
}

#[test]
fn bubble_in_a_window_too_small_for_it_still_starts_inside() {
    let tiny = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0));
    let spot = place(mascot_at(pos2(40.0, 0.0)), SIZE, tiny);
    assert_eq!(spot.rect.left(), tiny.left(), "pinned to the left edge when nothing fits: {spot:?}");
    assert!(spot.rect.top() >= tiny.top(), "{spot:?}");
}

#[test]
fn bubble_expires_after_its_time_and_fades_first() {
    let b = Bubble::new(Event::BugSaved, "Short line.", 10.0);
    assert_eq!(b.secs(), BASE_SECS);
    assert!(b.shown(10.0) && b.shown(13.9));
    assert!(!b.shown(14.0) && !b.shown(9.9));
    assert_eq!(b.alpha(11.0), 1.0);
    assert!((b.alpha(13.75) - 0.5).abs() < 1e-4, "half faded: {}", b.alpha(13.75));
    assert_eq!(b.alpha(14.0), 0.0);
    let long = Bubble::new(Event::BugSaved, "x".repeat(90).leak(), 0.0);
    assert!(long.secs() > BASE_SECS && long.secs() <= MAX_SECS, "a long line stays longer: {}", long.secs());
}

#[test]
fn bubble_wakes_once_for_the_fade_then_redraws_until_gone() {
    let b = Bubble::new(Event::Reply, "Short line.", 0.0);
    let first = b.wake(1.0).unwrap().as_secs_f64();
    assert!((first - (BASE_SECS - FADE_SECS - 1.0)).abs() < 1e-9, "one wake at the fade: {first}");
    assert!((b.wake(3.7).unwrap().as_secs_f64() - FADE_FRAME_SECS).abs() < 1e-9, "30 per second in the fade");
    assert_eq!(b.wake(4.0), None, "no frames once gone");
}

#[test]
fn bubble_text_is_readable_on_its_fill() {
    let ratio = crate::schemes::contrast32(TEXT, FILL);
    assert!(ratio >= 7.0, "text contrast {ratio:.1}:1 (WCAG AAA is 7:1)");
}
