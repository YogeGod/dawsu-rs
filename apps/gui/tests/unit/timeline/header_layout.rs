use super::*;

fn row(remove: bool, add: bool, vst: bool, family_head: bool) -> Row {
    Row {
        family: family_head.then(|| "normal-hitclap".to_string()),
        family_head,
        can_add_layer: add,
        remove: remove.then_some(true),
        vst: vst.then_some(true),
        ..crate::inspector::tests::row("", "", &[], &[])
    }
}

/// No control at the end may start before S (or the fold arrow) ends.
fn clear_of_start(s: &HeaderSlots, left: f32, family_head: bool) {
    let fixed_end = if family_head && s.arrow.is_some() { left + 134.0 } else { s.solo + 24.0 };
    for x in [s.minus, s.plus, s.vst].into_iter().flatten() {
        assert!(x >= fixed_end, "a control at {x} sits on M/S or the fold arrow (ends at {fixed_end}): {s:?}");
    }
}

#[test]
fn design_c_compact_lane_controls_leave_a_name_and_a_drag_target() {
    for family in [false, true] {
        for vst in [false, true] {
            let s = header_slots(195., 335., &row(true, true, vst, family));
            assert!(s.mute >= 225. && s.solo >= s.mute + 18.);
            assert!(s.name_left >= s.solo + 18.);
            assert!(s.name_right - s.name_left >= if vst { 18. } else { 48. }, "{s:?}");
            assert_eq!(s.arrow.is_some(), family);
            assert_eq!(s.vst.is_some(), vst);
            assert!(s.vst.unwrap_or(335.) >= s.name_right);
        }
    }
}

#[test]
fn end_controls_never_cover_mute_and_solo_on_any_header_width() {
    for width in [170.0, 190.0, 210.0, 230.0, 250.0] {
        for (remove, add, vst, head) in
            [(true, true, false, false), (true, true, true, false), (true, false, true, true), (false, false, true, false), (true, true, true, true)]
        {
            let s = header_slots(0.0, width, &row(remove, add, vst, head));
            clear_of_start(&s, 0.0, head);
        }
    }
}

/// The VST tag is a lane's only drum VST3 bypass control: no header width may hide it (reviewer
/// M1, fix round 1). − stays beside it on every lane but a family's main lane, where it gives
/// way to the fold arrow on a narrow header (owner decision R-UX-TIMELINE, 2026-12-06), and on
/// any lane whose name is short once + gave way (R-UX-LANE-NAME-NARROW, review fix round 1).
#[test]
fn the_vst_tag_shows_on_every_header_width_and_minus_beside_it() {
    for width in [170.0, 190.0, 210.0, 230.0, 250.0] {
        for head in [false, true] {
            let s = header_slots(0.0, width, &row(true, true, true, head));
            assert!(s.vst.is_some(), "{width} px, family head {head}: {s:?}");
            if head {
                assert!(s.arrow.is_some(), "a family's main lane keeps its fold arrow: {width} px: {s:?}");
            } else {
                assert!(s.minus.is_some() || s.plus.is_none(), "− gives way only after +: {width} px: {s:?}");
            }
            if let (Some(vst), Some(minus)) = (s.vst, s.minus) {
                assert!(vst + 26.0 <= minus, "the tag (26 px) stays clear of −: {s:?}");
            }
        }
    }
}

/// A family's main lane routed through the drum VST3 on a narrow header: − gives way (the lane
/// menu removes the lane too), the fold arrow and the VST tag stay (owner decision
/// R-UX-TIMELINE, 2026-12-06).
#[test]
fn minus_gives_way_to_the_fold_arrow_on_a_narrow_vst_family_head() {
    let s = header_slots(0.0, 170.0, &row(true, true, true, true));
    assert!(s.arrow.is_some() && s.vst.is_some() && s.minus.is_none(), "{s:?}");
    let mid = header_slots(0.0, 190.0, &row(true, true, true, true));
    assert!(mid.minus.is_some() || mid.plus.is_none(), "+ gives way before −: {mid:?}");
    clear_of_start(&s, 0.0, true);
    let wide = header_slots(0.0, 250.0, &row(true, true, true, true));
    assert!(wide.arrow.is_some() && wide.vst.is_some() && wide.minus.is_some(), "a wide header keeps all three: {wide:?}");
    // A lane that is not a family's main lane keeps − where its name has room; on a narrow
    // header − gives way to the name there too (R-UX-LANE-NAME-NARROW, review fix round 1).
    let plain = header_slots(0.0, 250.0, &row(true, true, true, false));
    assert!(plain.minus.is_some() && plain.arrow.is_none(), "{plain:?}");
    let narrow = header_slots(0.0, 180.0, &row(true, true, true, false));
    assert!(narrow.minus.is_none() && narrow.vst.is_some() && narrow.arrow.is_none(), "{narrow:?}");
    // At 170 px not even one character would show, so − stays beside the tag (ux_smoke).
    let floor = header_slots(0.0, 170.0, &row(true, true, true, false));
    assert!(floor.minus.is_some() && floor.vst.is_some(), "{floor:?}");
}

#[test]
fn the_layout_matches_the_old_fixed_offsets_on_a_wide_header() {
    let s = header_slots(10.0, 260.0, &row(true, true, false, false));
    assert_eq!((s.minus, s.plus), (Some(234.0), Some(216.0)));
    assert_eq!((s.mute, s.solo, s.name_left, s.name_right), (72.0, 100.0, 126.0, 214.0));
}

/// At a 180 px lane header (1000 px window) every lane name was cut to a bare "…" while + and
/// − kept their room. Laid out as `timeline::show` paints it (13 px semibold, 6 px kept), the
/// name now shows its first characters: + gives way, then −; the lane menu adds and removes.
#[test]
fn a_lane_name_stays_readable_at_a_narrow_header() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx);
    ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let painter = ui.painter().clone();
        let shown = |s: &HeaderSlots, name: &str| -> String {
            let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), crate::theme::semibold(13.0), egui::Color32::WHITE);
            job.wrap = egui::text::TextWrapping::truncate_at_width((s.name_right - s.name_left - 6.0).max(8.0));
            painter.layout_job(job).rows[0].glyphs.iter().map(|g| g.chr).filter(|c| *c != '…').collect()
        };
        // Every header width (170 to 250 px).
        for width in (170..=250).map(|w| w as f32) {
            // A plain lane keeps about four characters from a 180 px header on (three at
            // the 170 px floor); a family's main lane, beside its fold arrow, keeps two
            // from 180 px on and more than a bare "…" at 170 px. A drum VST lane keeps its
            // 30 px tag (its only bypass control), so with + and − gone its name shows one
            // character from 180 px, two from 190 px and four from 206 px; below 180 px
            // not even one fits and − stays.
            let (w4, w2) = (width >= 180.0, width >= 190.0);
            let vst_least = if width >= 206.0 {
                4
            } else if w2 {
                2
            } else if w4 {
                1
            } else {
                0
            };
            for (head, vst, least) in [(false, false, if w4 { 4 } else { 3 }), (true, false, if w4 { 2 } else { 1 }), (false, true, vst_least)] {
                let mut lane = row(true, true, vst, head);
                lane.name = "Normal hitclap".into();
                let s = header_slots(0.0, width, &lane);
                let text = shown(&s, &lane.name);
                assert!(text.chars().count() >= least, "{width} px header, head {head}, VST {vst}: {text:?} at {s:?}");
                clear_of_start(&s, 0.0, head);
                if head {
                    assert!(s.arrow.is_some(), "the fold arrow stays: {s:?}");
                }
                if width <= 180.0 {
                    assert!(s.plus.is_none(), "+ gives way first: {s:?}");
                }
            }
        }
        // The case the review saw: with + and − beside it the name was only "…".
        let s = layout_slots(0.0, crate::timeline::header_width(1000.0), &row(true, true, false, false), true, true);
        assert_eq!(shown(&s, "Normal hitclap"), "", "the test covers the bare ellipsis: {s:?}");
    });
    out.textures_delta.clear();
}

/// The + and − buttons keep their place where the name has room.
#[test]
fn plus_and_minus_stay_where_the_name_has_room() {
    let wide = header_slots(0.0, 250.0, &row(true, true, false, false));
    assert!(wide.plus.is_some() && wide.minus.is_some() && wide.name_right - wide.name_left >= NAME_W, "{wide:?}");
    let vst_wide = header_slots(0.0, 250.0, &row(true, true, true, false));
    assert!(vst_wide.minus.is_some() && vst_wide.vst.is_some(), "{vst_wide:?}");
    let mid = header_slots(0.0, 200.0, &row(true, true, false, false));
    assert!(mid.minus.is_some() && mid.plus.is_none(), "at 200 px only + gives way: {mid:?}");
}

#[test]
fn mute_and_solo_fit_short_lanes() {
    assert_eq!(mute_solo_side(30.0), 24.0);
    assert_eq!(mute_solo_side(20.0), 18.0, "a 20 px lane keeps M/S inside it");
}

#[test]
fn only_ctrl_alt_wheel_recolors_a_lane() {
    let cmd = egui::Modifiers::COMMAND;
    let ctrl = egui::Modifiers::CTRL;
    assert_eq!(header_wheel_step(cmd, -1.0), None, "Command alone zooms, never recolors");
    assert_eq!(header_wheel_step(ctrl, -1.0), None, "Ctrl alone zooms, never recolors");
    assert_eq!(header_wheel_step(cmd.plus(egui::Modifiers::ALT), -1.0), Some(1));
    assert_eq!(header_wheel_step(cmd.plus(egui::Modifiers::ALT), 1.0), Some(-1));
    assert_eq!(header_wheel_step(ctrl.plus(egui::Modifiers::ALT), -1.0), Some(1));
    assert_eq!(header_wheel_step(ctrl.plus(egui::Modifiers::ALT), 1.0), Some(-1));
    assert_eq!(header_wheel_step(ctrl.plus(egui::Modifiers::ALT), 0.0), None);
    assert_eq!(header_wheel_step(egui::Modifiers::ALT, 1.0), None);
}

#[test]
fn the_default_lanes_row_counts_the_hidden_lanes() {
    assert_eq!(show_default_lanes_label(12), "Show 12 default lanes");
    assert_eq!(show_default_lanes_label(3), "Show 3 default lanes");
    assert_eq!(show_default_lanes_label(1), "Show 1 default lane");
}

#[test]
fn header_slots_with_merge_reserves_pill_when_room_exists_and_yields_when_narrow() {
    let wide = header_slots_with_merge(0.0, 250.0, &row(true, true, false, false), 3);
    let (bl, br) = wide.merge_badge.expect("pill fits on wide header");
    assert!(bl >= wide.slots.name_right && br <= wide.slots.plus.unwrap());
    assert_eq!(header_slots_with_merge(0.0, 250.0, &row(true, true, false, false), 0).merge_badge, None);

    let cramped = header_slots_with_merge(0.0, 170.0, &row(true, true, true, true), 3);
    assert_eq!(cramped.merge_badge, None, "pill yields on cramped VST+family head header");
    assert!(cramped.slots.vst.is_some() && cramped.slots.arrow.is_some());
}
