use super::*;
use egui_kittest::{Harness, kittest::Queryable};

fn editor(snap: bool) -> Harness<'static, TimingApp> {
    let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join("timing-meter-ui"));
    session.demo();
    session.seek(835.);
    let mut app = TimingApp::new(session);
    if snap {
        app.timeline.set_divisor(3);
    }
    app.open_meter();
    let mut h = Harness::builder()
        .with_size([1000., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.show_meter(ui.ctx()), app);
    h.run();
    h
}

#[test]
fn group_marks_require_every_level_and_the_original_click_count() {
    let mut levels = vec![4, 2, 3, 2, 3, 2, 2];
    assert_eq!(matching_group(7, &levels), Some(&[2, 4][..]));
    for i in 0..levels.len() {
        let old = levels[i];
        levels[i] = 1;
        assert_eq!(matching_group(7, &levels), None);
        levels[i] = old;
    }
    levels.push(2);
    assert_eq!(matching_group(7, &levels), None);
    assert_eq!(matching_group(6, &[4, 2, 2, 3, 2, 2]), Some(&[3][..]));
}

#[test]
fn both_tabs_name_the_current_local_draft_without_promising_a_demo_save() {
    let mut h = editor(false);
    h.get_by_label("Practice only · M / Shift+M");
    for (path, label) in [(None, "Local draft for this song · M / Shift+M"), (Some("Example.osu"), "Local draft for this map · M / Shift+M")] {
        let app = h.state_mut();
        let doc = app.session.song.as_mut().unwrap();
        doc.is_demo = false;
        Arc::make_mut(&mut doc.source).map_path = path.map(Into::into);
        app.open_meter();
        h.run();
        for tab in ["Pattern", "Click sounds"] {
            h.get_by_label(tab).click();
            h.run();
            let hint = h.get_by_label(label).rect();
            let tabs = h.get_by_label("Click sounds").rect();
            assert!(hint.left() >= tabs.right() && hint.right() <= 1000. && tabs.y_range().contains(hint.center().y));
        }
    }
}

#[test]
fn compact_preview_explains_the_selected_scope_across_tabs() {
    let mut h = editor(false);
    h.get_by_label("P · Loops the first bar of the song · Stop restores playback");
    for label in ["From here", "Click sounds", "Preview"] {
        h.get_by_label(label).click();
        h.run();
        let hint = h.get_by_label("P · Loops the first bar of this section · Stop restores playback").rect();
        assert!(hint.right() < h.get_by_label("Cancel").rect().left());
    }
    h.get_by_label("Stop preview").click();
    h.run();
}

#[test]
fn preview_shows_the_first_bar_time_before_leaving_the_cursor() {
    let mut h = editor(false);
    for (scope, time) in [("Whole song", 500.), ("From here", 1000.)] {
        h.get_by_label(scope).click();
        h.run();
        let label = format!("From {}", clock(time));
        let start = h.get_by_label(&label).rect();
        assert_eq!(h.state().session.player.position_ms(), 835.);
        h.get_by_label("Preview").click();
        h.run();
        assert_eq!(h.state().session.loop_range().unwrap().0, time);
        assert_eq!(h.get_by_label(&label).rect().left(), start.left());
        h.get_by_label("Stop preview").click();
        h.run();
    }
}

#[test]
fn untimed_sound_editor_does_not_promise_a_loop_at_zero() {
    let mut h = editor(false);
    let app = h.state_mut();
    let doc = app.session.song.as_mut().unwrap();
    doc.sheet.lines.clear();
    doc.beats.clear();
    app.open_click_sounds();
    h.run();
    h.get_by_label("Set a beat to preview the first bar.");
    assert!(h.query_by_label("From 00:00.000").is_none());
}

#[test]
fn low_tom_describes_strikes_under_each_voice_without_changing_family() {
    let mut h = editor(false);
    for label in ["Click sounds", "Set Low tom"] {
        h.get_by_label(label).click();
        h.run();
    }
    for (row, strike) in [("Strong", "Hard tom hit"), ("Accent", "Tom accent"), ("Normal", "Tom hit"), ("Soft", "Tom tap")] {
        let subtitle = h.get_by_label(strike).rect();
        let family = h.get_by_label(&format!("{row} family")).rect();
        assert!(family.y_range().contains(subtitle.center().y));
        assert!(subtitle.right() < h.get_by_label(&format!("Audition {row}")).rect().left());
    }
    assert_eq!(h.state().meter_editor.as_ref().unwrap().setup.preset_kit(), Some(ClickKit::Tom));
}

#[test]
fn narrow_editor_applies_grouped_clicks_and_undo_restores_map() {
    let mut h = editor(false);
    for label in ["Whole song", "From here", "/32", "7/8", "Preview", "Apply", "Cancel"] {
        let r = h.get_by_label(label).rect();
        assert!(r.left() >= 0. && r.top() >= 0. && r.right() <= 1000. && r.bottom() <= 600., "{label}: {r:?}");
    }
    for label in ["7/8", "3+2+2", "Apply"] {
        h.get_by_label(label).click();
        h.run();
    }
    let session = &mut h.state_mut().session;
    assert_eq!(session.song.as_ref().unwrap().track.whole.as_ref().unwrap().accents, [4, 2, 2, 3, 2, 3, 2]);
    session.undo();
    assert!(session.song.as_ref().unwrap().track.is_empty());
}

#[test]
fn section_uses_selected_grid_and_escape_discards_keyboard_edits() {
    let mut h = editor(true);
    for label in ["From here", "7/8"] {
        h.get_by_label(label).click();
        h.run();
    }
    for key in [Key::ArrowRight, Key::Num0] {
        h.key_press(key);
        h.run();
    }
    let section = &h.state().meter_editor.as_ref().unwrap().draft.changes[0];
    assert!((section.time_ms - 2500. / 3.).abs() < 1e-6);
    assert_eq!(section.signature.accents[1], 0);
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().meter_editor.is_none());
    assert!(h.state().session.song.as_ref().unwrap().track.is_empty());
}

#[test]
fn switching_scope_keeps_other_sections_and_removal_is_local() {
    let mut h = editor(false);
    for label in ["7/8", "From here", "5/8", "Whole song", "6/8"] {
        h.get_by_label(label).click();
        h.run();
    }
    let draft = &h.state().meter_editor.as_ref().unwrap().draft;
    assert_eq!(draft.whole.as_ref().unwrap().numerator, 6);
    assert_eq!(draft.changes[0].time_ms, 1000.);
    assert_eq!(draft.changes[0].signature.numerator, 5);
    for label in ["From here", "Remove change", "Apply"] {
        h.get_by_label(label).click();
        h.run();
    }
    let track = &h.state().session.song.as_ref().unwrap().track;
    assert_eq!(track.whole.as_ref().unwrap().numerator, 6);
    assert!(track.changes.is_empty());
}

#[test]
fn preview_cancel_restores_transport_without_committing_the_draft() {
    let mut h = editor(false);
    h.state_mut().session.player.set_gains(0.5, 0.);
    h.get_by_label("7/8").click();
    h.run();
    h.key_press(Key::P);
    h.run();
    assert!(h.state().session.previewing_meter());
    assert_eq!(h.state().session.loop_range(), Some((500., 2250.)));
    h.get_by_label("Cancel").click();
    h.run();
    let session = &h.state().session;
    assert!(!session.previewing_meter());
    assert_eq!(session.player.position_ms(), 835.);
    assert!(!session.can_undo());
    assert!(session.song.as_ref().unwrap().track.is_empty());
}

#[test]
fn explicit_same_meter_is_local_and_reset_requires_confirmation() {
    let mut h = editor(false);
    for label in ["4/4", "Reset to map", "Keep"] {
        h.get_by_label(label).click();
        h.run();
    }
    assert!(h.state().meter_editor.as_ref().unwrap().draft.whole.is_some());
    for label in ["Reset to map", "Clear all changes"] {
        h.get_by_label(label).click();
        h.run();
    }
    assert!(h.state().meter_editor.as_ref().unwrap().draft.is_empty());
}

#[test]
fn density_cap_and_fast_paint_are_bounded() {
    assert_eq!(max_clicks(32, 4), 32);
    assert_eq!(max_clicks(3, 32), 3);
    assert_eq!(max_clicks(7, 16), 14);
    let mut levels = [2; 7];
    pattern::paint(&mut levels, (5, 4), (1, 0));
    assert_eq!(levels, [2, 0, 1, 2, 3, 4, 2]);
}

#[test]
fn accent_diamonds_leave_room_for_the_selected_outline() {
    for steps in 1..=32 {
        let width = (650. - 72.) / steps as f32;
        let height = (166. - 29.) / 5.;
        let diameter = 2. * pattern::radius(width, height);
        assert!((15.0..=21.0).contains(&diameter));
        assert!(diameter + 3. <= width.min(height));
        if steps <= 27 {
            assert!(diameter >= 18.);
        }
    }
    assert_eq!(pattern::radius(60., 17.), 7.);
    assert_eq!(pattern::radius(2., 25.), 0.);
    assert_eq!([0, 1, 2, 3, 4].map(accent_color), [DIM, CYAN, TEAL, VIOLET, BRIGHT]);
}

#[test]
fn click_only_is_local_to_this_preview_and_never_starts_playback() {
    let mut h = editor(false);
    h.get_by_label("Click only").click();
    h.run();
    assert!(h.state().meter_editor.as_ref().unwrap().click_only);
    assert!(!h.state().session.player.is_playing());
    assert!(!h.state().session.previewing_meter());
    h.get_by_label("Click sounds").click();
    h.run();
    h.key_press(Key::P);
    h.run();
    assert!(h.state().session.previewing_meter());
    for label in ["Stop preview", "Click only", "Apply", "Cancel"] {
        let rect = h.get_by_label(label).rect();
        assert!(rect.right() <= 1000. && rect.bottom() <= 600., "{label}: {rect:?}");
    }
    h.get_by_label("Click only").click();
    h.run();
    assert!(!h.state().meter_editor.as_ref().unwrap().click_only);
    assert!(h.state().session.previewing_meter());
    h.get_by_label("Click only").click();
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().session.previewing_meter());
    assert_eq!(h.state().session.player.position_ms(), 835.);
    assert!(!h.state().session.can_undo());
    h.state_mut().open_click_sounds();
    h.run();
    assert!(!h.state().meter_editor.as_ref().unwrap().click_only);
}

#[test]
fn sound_tab_auditions_without_transport_and_previews_map_then_cancels() {
    let mut h = editor(false);
    h.state_mut().open_click_sounds();
    h.run();
    for label in ["Pattern", "Set Woodblock", "Audition Strong", "Audition Accent", "Audition Normal", "Audition Soft", "Reset Soft", "Apply", "Cancel"] {
        let r = h.get_by_label(label).rect();
        assert!(r.left() >= 0. && r.top() >= 0. && r.right() <= 1000. && r.bottom() <= 600., "{label}: {r:?}");
    }
    for label in ["Set Woodblock", "Audition Soft", "Audition Soft"] {
        h.get_by_label(label).click();
        h.run();
    }
    assert_eq!(h.state().session.player.position_ms(), 835.);
    assert!(!h.state().session.player.is_playing());
    assert_eq!(h.state().meter_editor.as_ref().unwrap().setup.preset_kit(), Some(ClickKit::Block));
    h.key_press(Key::P);
    h.run();
    assert!(h.state().session.previewing_meter());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().meter_editor.is_none());
    assert!(!h.state().session.previewing_meter());
    assert!(h.state().session.song.as_ref().unwrap().click_setup.is_default());
    assert!(!h.state().session.can_undo());
}

#[test]
fn mixed_voices_and_pattern_share_one_undo() {
    let mut h = editor(false);
    for label in ["7/8", "Click sounds", "Set Pocket kit", "Soft family", "Soft Cowbell", "Pattern", "Apply"] {
        h.get_by_label(label).click();
        h.run();
    }
    let doc = h.state().session.song.as_ref().unwrap();
    assert_eq!(doc.track.whole.as_ref().unwrap().numerator, 7);
    assert_eq!(doc.click_setup.slots[0].kit, ClickKit::Bell);
    assert_eq!(doc.click_setup.slots[3].kit, ClickKit::DrumKit);
    assert_eq!(doc.click_setup.preset_kit(), None);
    h.state_mut().session.undo();
    let doc = h.state().session.song.as_ref().unwrap();
    assert!(doc.track.is_empty() && doc.click_setup.is_default());
}

#[test]
fn analysis_refreshes_first_sheet_without_losing_dialog_edits() {
    use egui_kittest::kittest::NodeT;

    let mut h = editor(false);
    let app = h.state_mut();
    let doc = app.session.song.as_mut().unwrap();
    let lines = std::mem::take(&mut doc.sheet.lines);
    let beats = std::mem::take(&mut doc.beats);
    app.open_meter();
    h.run();
    for label in ["7/8", "Click sounds", "Set Sticks"] {
        h.get_by_label(label).click();
        h.run();
    }
    let doc = h.state_mut().session.song.as_mut().unwrap();
    doc.sheet.lines = lines;
    doc.beats = beats;
    doc.revision += 1;
    h.run();
    let e = h.state().meter_editor.as_ref().unwrap();
    assert_eq!(e.anchor, 500.);
    assert_eq!(e.here, Some(1000.));
    assert_eq!(e.draft.whole.as_ref().unwrap().numerator, 7);
    assert_eq!(e.setup.preset_kit(), Some(ClickKit::Stick));
    let doc = h.state_mut().session.song.as_mut().unwrap();
    doc.click_setup = ClickSetup::preset(ClickKit::Oak);
    doc.revision += 1;
    h.run();
    assert!(h.get_by_label("Apply").accesskit_node().is_disabled());
    assert_eq!(h.state().session.song.as_ref().unwrap().click_setup.preset_kit(), Some(ClickKit::Oak));
    assert!(h.state().meter_editor.is_some());
}

#[test]
fn audition_outline_only_follows_a_recent_request_in_this_view() {
    assert!(!sounds::active(None, 1., 10));
    assert!(sounds::active(Some((1., 10)), 1.1, 11));
    assert!(!sounds::active(Some((1., 10)), 1.16, 11));
    assert!(!sounds::active(Some((1., 10)), 1.1, 12));
}

#[test]
fn voice_columns_stay_aligned_across_names_and_pitch_extremes() {
    let mut h = editor(false);
    h.state_mut().open_click_sounds();
    let slots = &mut h.state_mut().meter_editor.as_mut().unwrap().setup.slots;
    slots[0].pitch = -12;
    slots[2].kit = ClickKit::Tambourine;
    slots[3].volume = 9;
    h.run();
    for column in ["Audition {}", "{} family", "{} pitch", "{} volume", "Reset {}"] {
        let [first, rest @ ..] = ["Strong", "Accent", "Normal", "Soft"].map(|name| h.get_by_label(&column.replace("{}", name)).rect().left());
        for x in rest {
            assert!((first - x).abs() < 1., "{column}: {first} vs {x}");
        }
    }
}

#[test]
fn audition_requests_only_the_clicked_level_and_reset_preserves_its_family() {
    let mut setup = ClickSetup::preset(ClickKit::Rim);
    setup.slots[2].pitch = -12;
    setup.slots[2].volume = 40;
    let mut h = Harness::builder().with_size([1000., 600.]).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, state: &mut (ClickSetup, Vec<u8>)| {
            if let Some(level) = sounds::show(ui, &mut state.0) {
                state.1.push(level);
            }
        },
        (setup, Vec::new()),
    );
    h.run();
    assert!(h.state().1.is_empty());
    for label in ["Audition Accent", "Audition Accent", "Audition Strong", "Reset Accent"] {
        h.get_by_label(label).click();
        h.run();
    }
    assert_eq!(h.state().1, [3, 3, 4]);
    assert_eq!(h.state().0.preset_kit(), Some(ClickKit::Rim));
}
