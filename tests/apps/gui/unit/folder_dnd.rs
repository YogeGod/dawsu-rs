use super::{moved_order, resolve_folder_target};

fn v(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn moving_a_folder_puts_it_at_the_insertion_point() {
    let shown = v(&["normal", "soft", "drum"]);
    assert_eq!(moved_order(&shown, "drum", 0), v(&["drum", "normal", "soft"]));
    assert_eq!(moved_order(&shown, "normal", 3), v(&["soft", "drum", "normal"]));
    assert_eq!(moved_order(&shown, "normal", 2), v(&["soft", "normal", "drum"]));
}

#[test]
fn folders_without_shown_lanes_keep_a_place_after_the_rest() {
    assert_eq!(moved_order(&v(&["normal", "soft"]), "soft", 0), v(&["soft", "normal", "drum"]));
}

#[test]
fn dragging_folder_past_tall_expanded_folder_snaps_at_header_and_bottom_midpoints() {
    // Normal (1 row: 0..30), Soft (tall 11 rows: 30..360), Drum (3 rows: 360..450).
    let row_h = 30.0;
    let spans = vec![("normal".to_owned(), 0.0, 30.0), ("soft".to_owned(), 30.0, 360.0), ("drum".to_owned(), 360.0, 450.0)];

    // Dragging Normal DOWN just past Soft's header midpoint (30 + 15 = 45) snaps past Soft immediately!
    assert_eq!(resolve_folder_target(&spans, 0, 46.0, row_h), Some((2, 360.0)));
    // Dragging Normal DOWN past Drum's header midpoint (360 + 15 = 375) snaps to the very end.
    assert_eq!(resolve_folder_target(&spans, 0, 376.0, row_h), Some((3, 450.0)));

    // Dragging Drum UP just past Soft's bottom-row midpoint (360 - 15 = 345) promotes above Soft immediately!
    assert_eq!(resolve_folder_target(&spans, 2, 344.0, row_h), Some((1, 30.0)));
    // Dragging Drum UP past Normal's bottom-row midpoint (30 - 15 = 15) promotes to the very top.
    assert_eq!(resolve_folder_target(&spans, 2, 14.0, row_h), Some((0, 0.0)));
}

#[test]
fn cycled_folder_color_steps_only_when_wheel_hits_the_folder_row() {
    let mut lanes = crate::timeline::Lanes::default();
    let swatches = crate::colour::palette();
    // Outside vertical bounds or no wheel event: ignored.
    assert_eq!(super::cycled_folder_color(None, 100.0, 30.0, &lanes, "normal"), None);
    assert_eq!(super::cycled_folder_color(Some((99.5, 1)), 100.0, 30.0, &lanes, "normal"), None);
    assert_eq!(super::cycled_folder_color(Some((130.0, 1)), 100.0, 30.0, &lanes, "normal"), None);

    // Inside bounds: cycles None -> first swatch -> second swatch, and back up -> None -> last swatch.
    let first = super::cycled_folder_color(Some((115.0, 1)), 100.0, 30.0, &lanes, "normal").unwrap();
    assert_eq!(first.as_deref(), Some(swatches[0].as_str()));
    lanes.folder_colours.insert("normal".into(), first.unwrap());

    let second = super::cycled_folder_color(Some((115.0, 1)), 100.0, 30.0, &lanes, "normal").unwrap();
    assert_eq!(second.as_deref(), Some(swatches[1].as_str()));

    let cleared = super::cycled_folder_color(Some((115.0, -1)), 100.0, 30.0, &lanes, "normal").unwrap();
    assert_eq!(cleared, None);
    lanes.folder_colours.remove("normal");

    let wrapped = super::cycled_folder_color(Some((115.0, -1)), 100.0, 30.0, &lanes, "normal").unwrap();
    assert_eq!(wrapped.as_deref(), Some(swatches[swatches.len() - 1].as_str()));
}

#[test]
fn paint_folder_timeline_lane_draws_tint_fill_and_sample_set_label_inside_timeline() {
    use super::{paint_folder_timeline_lane, resolved_lane_timeline_tint};
    use eframe::egui::{self, Pos2, Rect, Shape};

    let time_left = 248.0;
    let right = 920.0;
    let top = 120.0;
    let row_h = 30.0;
    let expected_lane = Rect::from_min_max(Pos2::new(time_left, top), Pos2::new(right, top + row_h));

    for (group, want_label, hex) in [("soft", "Soft", Some("#388ada")), ("normal", "Normal", Some("#d04932")), ("drum", "Drum", None)] {
        let mut lanes = crate::timeline::Lanes::default();
        if let Some(c) = hex {
            lanes.folder_colours.insert(group.to_owned(), c.to_owned());
        }
        let ctx = egui::Context::default();
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 400.0))), ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            paint_folder_timeline_lane(ui.painter(), time_left, right, top, row_h, &lanes, group);
        });
        out.textures_delta.clear();

        let mut found_fill = false;
        let mut found_label = false;
        let expected_fill = hex.map_or_else(|| crate::theme::palette().panel.gamma_multiply(0.55), |c| crate::colour::colour32(c, 0x24));
        for cs in &out.shapes {
            assert!(
                cs.clip_rect.left() >= time_left - 0.01 && cs.clip_rect.right() <= right + 0.01,
                "{group}: shape clip {:?} escaped timeline {time_left}..{right}",
                cs.clip_rect
            );
            match &cs.shape {
                Shape::Rect(r) if r.rect == expected_lane && r.fill == expected_fill => {
                    found_fill = true;
                }
                Shape::Text(t) if t.galley.text() == want_label => {
                    let bb = t.visual_bounding_rect();
                    assert!(
                        bb.left() >= time_left && bb.right() <= right && bb.top() >= top && bb.bottom() <= top + row_h,
                        "{group}: label {want_label:?} bbox {bb:?} outside {expected_lane:?}"
                    );
                    found_label = true;
                }
                _ => {}
            }
        }
        assert!(found_fill, "{group}: expected folder band fill across {expected_lane:?}");
        assert!(found_label, "{group}: expected sample-set label {want_label:?} inside timeline");
    }

    // Child lanes inherit a softer folder tint when uncoloured; own colour always wins.
    let mut lanes = crate::timeline::Lanes::default();
    lanes.folder_colours.insert("soft".into(), "#388ada".into());
    assert_eq!(resolved_lane_timeline_tint(None, Some("soft"), &lanes, false), Some(crate::colour::colour32("#388ada", 0x0D)));
    assert_eq!(resolved_lane_timeline_tint(None, Some("soft"), &lanes, true), Some(crate::colour::colour32("#388ada", 0x1A)));
    assert_eq!(resolved_lane_timeline_tint(Some("#d04932"), Some("soft"), &lanes, false), Some(crate::colour::colour32("#d04932", 0x14)));
    assert_eq!(resolved_lane_timeline_tint(None, Some("normal"), &lanes, false), None);
}
