use super::*;

#[test]
fn a_dragged_ghost_keeps_its_sound_size() {
    let mut row = crate::inspector::tests::row("Ghost", "Soft", &[Some(70)], &[true]);
    row.piece = Some(PieceHits { sounds: vec![PieceSound { name: "Ghost".into(), colour: None, size: 0.5 }], of_hit: vec![0] });
    let lanes = Lanes { rows: vec![row], header: vec![HeaderRow::Lane(0)], ..Default::default() };
    let mut drag = crate::hit_paint::DragSource::default();
    drag.update(&lanes);
    let mut view = crate::timeline::View::default();
    view.motion.drum_drag = Some((500., 0));
    let mut batch = crate::timeline_paint::DiamondBatch::with_capacity(1);
    drag.paint(&mut batch, &view, &lanes, 0., 0., 30.);
    let points = batch.fill_positions();
    assert_eq!(points[1].x - points[3].x, 10.);
}

#[test]
fn a_sound_drops_the_pieces_name_only_when_something_is_left() {
    for (name, want) in [("Hats Tight Tip", "Tight Tip"), ("HATS Open", "Open"), ("Hats", "Hats"), ("Hatstand", "Hatstand"), ("Hät", "Hät"), ("Ghost", "Ghost")]
    {
        assert_eq!(name_in_piece(name, "Hats"), want);
    }
}

#[test]
fn softer_sounds_are_smaller_and_darker() {
    let light = |hex: &str| dawsu_hitsounding::colors::parse_hex_rgb(hex).unwrap().iter().map(|&c| u32::from(c)).sum::<u32>();
    let shades: Vec<u32> = [30, 80, 118].map(|v| light(&shade("#e2574c", 1, Some(v)))).to_vec();
    assert!(shades[0] < shades[1] && shades[1] < shades[2], "{shades:?}");
    assert!(hit_size(Some(30)) < hit_size(Some(80)) && hit_size(Some(127)) <= 1.0 && hit_size(None) == 1.0);
    assert_eq!(light(&shade("#e2574c", 0, None)), light("#e2574c"));
}
