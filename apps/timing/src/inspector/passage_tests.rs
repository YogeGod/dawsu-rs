use super::*;
use dawsu_timing_session::Session;
use egui_kittest::{Harness, kittest::Queryable};

#[test]
fn split_uses_the_selected_triplet_and_undo_restores_the_sheet() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-triplet-inspector"));
    session.demo();
    session.seek(835.);
    let before = session.song.as_ref().unwrap().sheet.clone();
    let mut h = Harness::builder()
        .with_size([268., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.inspector(ui), TimingApp::new(session));
    h.run();
    assert!(h.query_by_label("Split 2/3").is_none());
    h.state_mut().timeline.set_divisor(3);
    h.run();
    let cue = h.get_by_label("Split 2/3").rect();
    assert!(cue.right() <= 268. && cue.bottom() <= 600.);
    let _ = h.get_by_label("Beat 2 of 4");
    h.get_by_label("Split").click();
    h.run();
    let sheet = &h.state().session.song.as_ref().unwrap().sheet;
    assert!(sheet.lines.iter().any(|line| (line.time_ms - 2500. / 3.).abs() < 1e-6));
    assert!(h.query_by_label("Split 2/3").is_none());
    h.state_mut().session.undo();
    assert_eq!(h.state().session.song.as_ref().unwrap().sheet, before);
}

#[test]
fn released_passage_reveals_both_choices_once_in_a_short_inspector() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-passage-inspector"));
    session.demo();
    let mut h = Harness::builder().with_size([268., 340.]).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, app: &mut TimingApp| {
            egui::ScrollArea::vertical().show(ui, |ui| app.inspector(ui));
        },
        TimingApp::new(session),
    );
    h.run_steps(24);
    assert!(h.query_by_label("Re-time selection").is_none());
    let _ = h.get_by_label("incl. locks");
    let top = h.get_by_label("Attack colors").rect().top();
    let pointer =
        |pressed| egui::Event::PointerButton { pos: egui::pos2(1., 1.), button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::SHIFT };
    h.event(pointer(true));
    h.state_mut().timeline.selection = Some((2400., 14950.));
    h.run_steps(24);
    assert_eq!(h.get_by_label("Attack colors").rect().top(), top);
    h.event(pointer(false));
    h.run_steps(24);
    for label in ["Re-time selection", "Fit keeps the beat count.", "Fit closer to drums", "Make this one red line", "Clear"] {
        let rect = h.get_by_label(label).rect();
        assert!(rect.top() >= 0. && rect.bottom() <= 340. && rect.right() <= 268., "{label} {rect:?}");
    }
    h.get_by_label("Attack colors").scroll_to_me();
    h.run_steps(24);
    assert!(h.get_by_label("Attack colors").rect().top() >= 0.);
    h.state_mut().timeline.selection = Some((2500., 14500.));
    h.run_steps(24);
    h.get_by_label("Re-time selection").click();
    h.run_steps(24);
    assert!(h.state().retime.is_some());
    assert_eq!(h.state().timeline.selection, Some((2500., 14500.)));
}

#[test]
fn split_preview_matches_free_and_snapped_targets_and_keeps_meter_controls_in_reach() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-split-preview"));
    session.demo();
    session.seek(6720.);
    let mut h = Harness::builder()
        .with_size([268., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.inspector(ui), TimingApp::new(session));
    h.run();
    let _ = h.get_by_label("Split on map beat");
    let _ = h.get_by_label("6500.000 ms");
    h.get_by_label("Split").click();
    h.run();
    assert!(h.state().session.song.as_ref().unwrap().sheet.lines.iter().any(|line| line.time_ms == 6500.));
    h.state_mut().session.undo();
    h.state_mut().session.seek(6720.);
    h.state_mut().timeline.set_divisor(3);
    h.run();
    for label in ["Split 1/3", "6666.667 ms", "May shift later beats", "Set meter", "Accents"] {
        let rect = h.get_by_label(label).rect();
        assert!(rect.right() <= 268. && rect.bottom() <= 600., "{label} {rect:?}");
    }
    h.state_mut().session.seek(6510.);
    h.run();
    let _ = h.get_by_label("6500.000 ms");
    assert!(h.query_by_label("May shift later beats").is_none());
    h.get_by_label("Accents").click();
    h.run();
    assert!(h.state().meter_editor.is_some());
}
