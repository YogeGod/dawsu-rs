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
