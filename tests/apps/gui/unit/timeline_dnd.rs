use super::*;
use crate::lanes::LaneIcon;
use crate::timeline::Row;

fn sample_row(can_replace: bool) -> Row {
    Row {
        key: "k".into(),
        keys: vec!["k".into()],
        colour_key: "Skin|normal-hitnormal".into(),
        member_colour_keys: vec!["Skin|normal-hitnormal".into()],
        icon: LaneIcon::Normal,
        group: Some("normal"),
        can_add_layer: true,
        remove: Some(true),
        can_replace,
        default_name: "Hit".into(),
        source_key: "k".into(),
        ..crate::inspector::tests::row("Hit", "Normal", &[], &[])
    }
}

/// Two rows of 40 px from y 200 on, with the header from x 100 to 340.
fn two_row_geometry() -> LaneDropGeometry {
    LaneDropGeometry {
        timeline: Rect::from_min_max(Pos2::new(100.0, 80.0), Pos2::new(900.0, 700.0)),
        outer: Rect::from_min_max(Pos2::new(100.0, 200.0), Pos2::new(900.0, 500.0)),
        time_left: 340.0,
        rows_top: 200.0,
        row_h: 40.0,
        first_slot: 0,
        last_slot: 1,
    }
}

/// Rows of 40 px from y 100 on, with a 250 px header at the left edge.
fn header_250_geometry(last_slot: usize) -> LaneDropGeometry {
    LaneDropGeometry {
        timeline: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(800.0, 600.0)),
        outer: Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(800.0, 400.0)),
        time_left: 250.0,
        rows_top: 100.0,
        row_h: 40.0,
        first_slot: 0,
        last_slot,
    }
}

#[test]
fn a_dropped_sound_lands_on_the_lane_under_it_and_nowhere_else() {
    let geom = two_row_geometry();
    let lanes = Lanes { rows: vec![sample_row(false), sample_row(true)], header: vec![HeaderRow::Lane(0), HeaderRow::Lane(1)], ..Default::default() };
    // Non-replaceable row (e.g. slider slide) returns None even with allow_add_new=true.
    assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 220.0), true), None);
    // Outside timeline rect (e.g. Browser or Inspector) returns None.
    assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(50.0, 220.0), true), None);
    // Replaceable row returns ReplaceRow.
    assert!(matches!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 260.0), true), Some(DropTarget::ReplaceRow { lane_idx: 1, .. })));
    // Empty space below rows returns AddNewLane.
    assert!(matches!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 320.0), true), Some(DropTarget::AddNewLane { .. })));
    // Lower timeline area below lanes (e.g. volume lane when lanes fill viewport) returns AddNewLane when allowed.
    assert!(matches!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 560.0), true), Some(DropTarget::AddNewLane { .. })));
    assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(400.0, 560.0), false), None);
    // An empty drum row takes the sound itself.
    {
        let geom = two_row_geometry();
        let lanes = Lanes {
            rows: vec![sample_row(true)],
            header: vec![HeaderRow::Lane(0), HeaderRow::Drum { name: "Crash".into(), index: Some(4) }],
            ..Default::default()
        };
        assert!(matches!(
            hit_test_lane_drop(&geom, &lanes, Pos2::new(180.0, 260.0), false),
            Some(DropTarget::ReplaceDrumRow { header_slot: 1, drum_row_index: 4, .. })
        ));
        assert!(matches!(hit_test_lane_drop(&geom, &lanes, Pos2::new(180.0, 220.0), false), Some(DropTarget::ReplaceRow { lane_idx: 0, .. })));
        // Empty space below drum rows does not add unrelated lanes when allow_add_new is false.
        assert_eq!(hit_test_lane_drop(&geom, &lanes, Pos2::new(180.0, 320.0), false), None);
    }
    // A file whose name ends the name of a damaged one was added.
    let status = "Added 1 of 3 samples. Not added: soft-clap.mp3 (the file is damaged), kick.mp3 (the file is damaged).";
    let (_, tail) = status.split_once("Not added:").unwrap();
    let failed = ["clap.mp3", "soft-clap.mp3", "kick.mp3"].map(|name| was_not_added(tail, name));
    assert_eq!(failed, [false, true, true], "clap.mp3, soft-clap.mp3, kick.mp3");
}

#[test]
fn only_the_handle_and_the_name_start_a_lane_drag() {
    let geom = header_250_geometry(0);
    let draggable = |row: &Row, x: f32| in_lane_reorder_zone_with_merge(&geom, row, x, None);
    let mut row = sample_row(true);
    row.family_head = true;
    row.vst = Some(true);
    // Left handle strip (< 60) is draggable; M/S (62..114) is not.
    assert!(draggable(&row, 20.0));
    assert!(!draggable(&row, 70.0));
    // Family fold arrow (120..134) must not start a reorder drag.
    assert!(!draggable(&row, 126.0));
    // Name zone (134..right-2) is draggable (right = 250-4-22-18-30 = 176).
    assert!(draggable(&row, 150.0));
    // VST tag (176..206) must not start a reorder drag.
    assert!(!draggable(&row, 185.0));
    // Without the VST tag the name zone grows to the + button (right = 250-4-22-18 = 206):
    // the name is draggable, + (206..224) and − (224..246) are not.
    row.vst = None;
    assert!(draggable(&row, 185.0));
    assert!(!draggable(&row, 210.0));
    assert!(!draggable(&row, 230.0));
    // Nor does the merge pill.
    {
        let geom = header_250_geometry(0);
        let row = sample_row(true);
        let with_merge = crate::timeline::header_layout::header_slots_with_merge(geom.outer.left(), geom.time_left, &row, 4);
        let badge = with_merge.merge_badge.expect("merge pill fits at 250 px");
        assert!(in_lane_reorder_zone_with_merge(&geom, &row, (with_merge.slots.name_left + with_merge.slots.name_right) * 0.5, Some(badge)));
        assert!(!in_lane_reorder_zone_with_merge(&geom, &row, (badge.0 + badge.1) * 0.5, Some(badge)));
    }
}

#[test]
fn resolve_reorder_target_handles_contiguous_and_non_contiguous_multi_lane_blocks() {
    let geom = header_250_geometry(3);
    let make_row = |key: &str| {
        let mut r = sample_row(true);
        r.colour_key = key.into();
        r
    };
    let lanes = Lanes {
        rows: vec![make_row("a"), make_row("b"), make_row("c"), make_row("d")],
        header: vec![HeaderRow::Lane(0), HeaderRow::Lane(1), HeaderRow::Lane(2), HeaderRow::Lane(3)],
        ..Default::default()
    };

    // Contiguous block [a, b]: dropping above a, between a/b, or before c is a no-op; before d or after d moves.
    let contiguous = LaneReorderDrag {
        moving_lanes: vec![0, 1],
        moving_keys: vec!["a".into(), "b".into()],
        group: Some("normal"),
        origin_y: 120.0,
        dragging: true,
        target: None,
    };
    assert_eq!(resolve_reorder_target(&contiguous, &geom, &lanes, 105.0, false), None);
    assert_eq!(resolve_reorder_target(&contiguous, &geom, &lanes, 145.0, false), None);
    assert_eq!(resolve_reorder_target(&contiguous, &geom, &lanes, 185.0, false), None);
    let before_d = resolve_reorder_target(&contiguous, &geom, &lanes, 225.0, false).expect("move before d");
    assert_eq!((before_d.target_key.as_str(), before_d.after), ("d", false));
    let after_d = resolve_reorder_target(&contiguous, &geom, &lanes, 255.0, false).expect("move after d");
    assert_eq!((after_d.target_key.as_str(), after_d.after), ("d", true));

    // Non-contiguous block [a, c]: dropping right above c still uses non-moving anchor "d".
    let non_contig = LaneReorderDrag {
        moving_lanes: vec![0, 2],
        moving_keys: vec!["a".into(), "c".into()],
        group: Some("normal"),
        origin_y: 120.0,
        dragging: true,
        target: None,
    };
    let above_c = resolve_reorder_target(&non_contig, &geom, &lanes, 185.0, false).expect("collapse [a, c] before d");
    assert_eq!((above_c.target_key.as_str(), above_c.after), ("d", false));
    let top = resolve_reorder_target(&non_contig, &geom, &lanes, 105.0, false).expect("collapse [a, c] before b");
    assert_eq!((top.target_key.as_str(), top.after), ("b", false));
}

#[test]
fn drum_rows_moves_preserves_block_order_in_all_four_directions() {
    let apply = |mut order: Vec<usize>, moves: &[(usize, usize)]| -> Vec<usize> {
        for &(from, to) in moves {
            let item = order.remove(from);
            order.insert(to, item);
        }
        order
    };
    // Contiguous [0, 1] after 3 -> [2, 3, 0, 1]
    assert_eq!(apply(vec![0, 1, 2, 3], &drum_rows_moves_by_index(3, &[0, 1], 3, true)), vec![2, 3, 0, 1]);
    // Contiguous [2, 3] before 0 -> [2, 3, 0, 1]
    assert_eq!(apply(vec![0, 1, 2, 3], &drum_rows_moves_by_index(3, &[2, 3], 0, false)), vec![2, 3, 0, 1]);
    // Non-contiguous [0, 2] before 1 -> [0, 2, 1, 3]
    assert_eq!(apply(vec![0, 1, 2, 3], &drum_rows_moves_by_index(3, &[0, 2], 1, false)), vec![0, 2, 1, 3]);
    // Non-contiguous [0, 2] after 1 -> [1, 0, 2, 3]
    assert_eq!(apply(vec![0, 1, 2, 3], &drum_rows_moves_by_index(3, &[0, 2], 1, true)), vec![1, 0, 2, 3]);
}

#[test]
fn an_unfolded_drum_is_one_place_to_drop_a_lane_next_to() {
    let row = |key: &str, layer: bool| Row { colour_key: key.into(), layer, ..sample_row(true) };
    let lanes = Lanes {
        rows: vec![row("kick", false), row("snare", false), row("rim", true), row("ghost", true), row("ride", false)],
        header: (0..5).map(HeaderRow::Lane).collect(),
        ..Default::default()
    };
    let geom = LaneDropGeometry {
        outer: egui::Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(1000.0, 300.0)),
        time_left: 200.0,
        rows_top: 100.0,
        row_h: 40.0,
        first_slot: 0,
        last_slot: 4,
        ..Default::default()
    };
    let drag = |lane_idx: usize, key: &str| LaneReorderDrag {
        moving_lanes: vec![lane_idx],
        moving_keys: vec![key.into()],
        group: None,
        origin_y: 0.0,
        dragging: true,
        target: None,
    };
    let above = resolve_reorder_target(&drag(4, "ride"), &geom, &lanes, 165.0, true).expect("above the drum");
    assert_eq!((above.target_key.as_str(), above.after, above.line_y), ("snare", false, 140.0));
    // Below its middle the lane lands after all of its sounds, before the ride.
    let below = resolve_reorder_target(&drag(0, "kick"), &geom, &lanes, 235.0, true).expect("below the drum");
    assert_eq!((below.target_key.as_str(), below.after, below.line_y), ("ride", false, 260.0));
}
