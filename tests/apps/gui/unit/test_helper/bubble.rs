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

    let tiny = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0));
    let spot = place(mascot_at(pos2(40.0, 0.0)), SIZE, tiny);
    assert_eq!(spot.rect.left(), tiny.left(), "pinned to the left edge when nothing fits: {spot:?}");
    assert!(spot.rect.top() >= tiny.top(), "{spot:?}");
}
