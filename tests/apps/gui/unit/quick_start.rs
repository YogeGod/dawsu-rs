use super::*;
use crate::tour_catalog::{TourMode, extended_steps, guided_steps};
use std::collections::HashSet;

#[test]
fn guided_and_extended_tours_cover_all_modes_with_clean_copy() {
    let guided = guided_steps(Some("3"));
    assert_eq!(guided.len(), GUIDED_STEP_COUNT);
    assert!(guided.iter().any(|s| s.stage.mode == TourMode::Drums), "Guided tour must cover Drums");
    assert!(guided.iter().any(|s| s.stage.mode == TourMode::Keysounds), "Guided tour must cover Keysounds");
    assert!(guided[6].body.contains("Draw (3)"));

    let extended = extended_steps(Some("3"));
    assert_eq!(extended.len(), EXTENDED_STEP_COUNT);
    assert!(extended.iter().any(|s| s.stage.mode == TourMode::Overview), "Extended tour must cover Overview");
    assert!(extended.iter().any(|s| s.stage.mode == TourMode::Drums), "Extended tour must cover Drums");
    assert!(extended.iter().any(|s| s.stage.mode == TourMode::Keysounds), "Extended tour must cover Keysounds");
    assert!(extended.iter().any(|s| s.stage.mixer), "Extended tour must cover Mixer");

    for (label, list) in [("guided", &guided), ("extended", &extended)] {
        let mut slugs = HashSet::new();
        for (i, s) in list.iter().enumerate() {
            assert!(slugs.insert(s.slug), "{label} duplicate slug at {}", i + 1);
            assert!(!s.title.trim().is_empty());
            assert!(s.body.len() >= 80 && s.body.len() <= 340, "{label} step {} body len {}", i + 1, s.body.len());
            let lower = format!("{} {}", s.title, s.body).to_ascii_lowercase();
            for forbidden in ["logic pro", "cubase", "ableton", "reaper", "fl studio", "bitwig", "ipad", "apple"] {
                assert!(!lower.contains(forbidden), "{label} step {} mentions forbidden brand '{forbidden}'", i + 1);
            }
        }
    }
    assert_eq!(clamp_step(0.0, GUIDED_STEP_COUNT), 1);
    assert_eq!(clamp_step(999.0, EXTENDED_STEP_COUNT), EXTENDED_STEP_COUNT);
    assert!(should_auto_open(true, false, false));
    assert!(!should_auto_open(true, false, true));
}

#[test]
fn the_tour_card_stays_in_the_window_and_off_the_control_it_shows() {
    let screen = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1280.0, 720.0));
    let cases = [
        (Rect::from_min_size(Pos2::new(16.0, 8.0), vec2(220.0, 36.0)), CardSide::Below),
        (Rect::from_min_size(Pos2::new(1020.0, 8.0), vec2(240.0, 36.0)), CardSide::Below),
        (Rect::from_min_size(Pos2::new(0.0, 140.0), vec2(240.0, 480.0)), CardSide::Right),
        (Rect::from_min_size(Pos2::new(980.0, 140.0), vec2(300.0, 480.0)), CardSide::Left),
        (Rect::from_min_size(Pos2::new(0.0, 650.0), vec2(1280.0, 70.0)), CardSide::Above),
    ];
    for (hole, side) in cases {
        let (card, _) = place_card(screen, hole, side, 384.0, 186.0);
        assert!(screen.contains_rect(card), "card {card:?} escaped screen {screen:?}");
        assert!(!card.intersect(hole).is_positive(), "card {card:?} overlapped hole {hole:?}");
    }
    // The dark part leaves the control free.
    {
        let screen = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1600.0, 900.0));
        let hole = Rect::from_min_max(Pos2::new(400.0, 100.0), Pos2::new(620.0, 148.0));
        let bands = scrim_rects(screen, hole);
        let total_area: f32 = bands.iter().map(|r| r.width().max(0.0) * r.height().max(0.0)).sum();
        let expected_area = screen.width() * screen.height() - hole.width() * hole.height();
        assert!((total_area - expected_area).abs() < 1.0);
        for band in bands {
            assert!(!band.intersect(hole).is_positive());
        }
    }
}
