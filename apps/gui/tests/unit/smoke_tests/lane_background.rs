use super::*;
use dawsu_application::drum_view::DrumRowSnapshot;
use dawsu_hitsounding::{colors::drum_kind_color, drums::DrumKind};

/// All lane-wide fills at the header's height, excluding the header and individual notes.
fn fills(h: &Harness<'_, Native>, index: usize) -> Vec<egui::Color32> {
    let header = h.state().view.header_rects.iter().find(|(i, _)| *i == index).unwrap().1;
    h.output()
        .shapes
        .iter()
        .filter_map(|s| {
            let egui::Shape::Rect(r) = &s.shape else { return None };
            ((r.rect.left() - header.right()).abs() < 0.1
                && r.rect.width() > 300.0
                && r.rect.y_range().contains(header.center().y)
                && r.fill != egui::Color32::TRANSPARENT)
                .then_some(r.fill)
        })
        .collect()
}

#[test]
fn mapper_41_kittest_neutral_lane_background() {
    let _palette = palette_lock();
    let scratch = Scratch::new("kittest-neutral-lane");
    let (path, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, path);
    finish_opening(&mut h);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(3);

    let rows = &h.state().lanes.rows;
    let mut used = h.state().view.header_rects.iter().map(|(i, _)| *i).filter(|&i| !rows[i].hits_ms.is_empty());
    let active = used.next().unwrap();
    let selected = used.next().unwrap();
    let coloured = used.next().unwrap();
    let keys = rows[coloured].own_colour_keys();
    let (primary, other) = (rows[active].scene_row, rows[selected].scene_row);
    let app = &mut h.state_mut().app;
    assert!(app.set_lanes_color(&keys, Some("#f59e0b")).unwrap());
    app.select_box(0., 3000., &[other], false, Some(primary));
    h.run_steps(3);
    assert_eq!(h.state().app.active_lane(), primary);
    assert!(h.state().lanes.rows[selected].selected.contains(&true));
    let bg = crate::grid::editor_palette(&theme::palette()).grid_bg;
    for i in [active, selected] {
        let paint = fills(&h, i);
        assert!(paint.contains(&bg) && paint.iter().all(|&fill| fill == bg), "{i}: {paint:?}");
    }
    assert!(fills(&h, coloured).contains(&crate::colour::colour32("#f59e0b", 0x14)));
    project_file::shoot(&mut h, "mapper-41");

    let group = h.state().lanes.rows[active].group.unwrap();
    assert!(h.state_mut().app.set_folder_color(group, Some("#388ada")).unwrap());
    h.run_steps(3);
    assert!(fills(&h, active).contains(&crate::colour::colour32("#388ada", 0x1A)));

    // Same swatch in the header, different intent on the grid.
    for (kind, picked, tinted) in [(DrumKind::Other, None, false), (DrumKind::Other, Some("#9e9e9e"), true), (DrumKind::Kick, None, true)] {
        let standard = drum_kind_color(kind);
        let drum = DrumRowSnapshot {
            drum_row_index: Some(0),
            midi_note: Some(36),
            name: Some("Test drum".into()),
            row: Some(primary),
            rows: vec![primary],
            color: picked.map(str::to_owned),
            standard_color: Some(standard.into()),
            piece: None,
            strength: None,
        };
        h.state_mut().lanes = crate::timeline::drum_lanes_with(h.state().scene.as_ref().unwrap(), &[drum], &Default::default());
        h.state_mut().view.clear_cache();
        h.run_steps(2);
        assert_eq!(h.state().lanes.rows[0].colour.as_deref(), Some(standard));
        let paint = fills(&h, 0);
        assert!(paint.contains(&bg));
        if tinted {
            assert!(paint.contains(&crate::colour::colour32(standard, 0x29)), "{paint:?}");
        } else {
            assert!(paint.iter().all(|&fill| fill == bg), "{paint:?}");
        }
    }
}
