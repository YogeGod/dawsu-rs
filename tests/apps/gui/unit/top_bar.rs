use super::{CHIP_FLOOR, SEARCH_FULL_W, SEARCH_GAP, SEARCH_ICON_W, SearchPillMode, centered_offset, fold_menus, search_pill_layout};

#[test]
fn menus_fold_when_they_would_push_the_transport_off_centre_with_hysteresis() {
    // Menus 300 px wide from x=150: they, the gaps and the 120 px name end at 150+300+24+12+120+16 = 622.
    // A 528 px transport centred on 960 starts at 696: room 74, no fold.
    assert!(!fold_menus(false, 150.0, 300.0, 528.0, 960.0));
    // Centred on 800 (1600 px window) it starts at 536: no room, fold.
    assert!(fold_menus(false, 150.0, 300.0, 528.0, 800.0));
    // Room 10 px: an unfolded bar stays unfolded, a folded one stays folded (needs 16 px).
    assert!(!fold_menus(false, 150.0, 300.0, 528.0, 896.0));
    assert!(fold_menus(true, 150.0, 300.0, 528.0, 896.0));
    assert!(!fold_menus(true, 150.0, 300.0, 528.0, 904.0));
}

#[test]
fn centered_offset_centres_when_it_fits_and_clamps_inside_the_slot() {
    // 1920 window: slot 700..1700, 528 px transport centred on 960 -> left edge 696, clamped to 700.
    assert_eq!(centered_offset(700.0, 1000.0, 528.0, 960.0), 0.0);
    // Slot 300..1700: left edge 696 -> offset 396.
    assert_eq!(centered_offset(300.0, 1400.0, 528.0, 960.0), 396.0);
    // Transport wider than the slot: pinned to the slot's left edge.
    assert_eq!(centered_offset(300.0, 400.0, 528.0, 960.0), 0.0);
    // Centre past the slot's right side: the transport ends at the slot's right edge.
    assert_eq!(centered_offset(0.0, 600.0, 528.0, 900.0), 72.0);
}

#[test]
fn search_pill_shrinks_and_hides_before_squeezing_map_chip_below_floor() {
    // Overview (non-editor) always hides the command palette trigger.
    assert_eq!(search_pill_layout(500.0, false), (SearchPillMode::Hidden, 290.0));
    // Wide gap: full Search… Ctrl+K pill + generous map chip.
    let (mode, chip) = search_pill_layout(340.0, true);
    assert_eq!(mode, SearchPillMode::Full);
    assert!(chip >= 160.0 && chip + SEARCH_GAP + SEARCH_FULL_W <= 340.0 + 0.5);
    // Medium gap: icon-only button + map chip >= CHIP_FLOOR.
    let (mode, chip) = search_pill_layout(210.0, true);
    assert_eq!(mode, SearchPillMode::Icon);
    assert!(chip >= CHIP_FLOOR && chip + SEARCH_GAP + SEARCH_ICON_W <= 210.0 + 0.5);
    // Tight gap: hides before map chip would drop under CHIP_FLOOR.
    let (mode, chip) = search_pill_layout(140.0, true);
    assert_eq!(mode, SearchPillMode::Hidden);
    assert_eq!(chip, 140.0);
}
