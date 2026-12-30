use super::*;
use dawsu_timing_session::Session;
use egui_kittest::{Harness, kittest::Queryable};

#[test]
fn review_separates_flags_and_routine_checks_on_one_row() {
    for width in [260., 310.] {
        let mut session = Session::silent(std::env::temp_dir().join("timing-review-counts"));
        session.demo();
        let doc = session.song.as_mut().unwrap();
        doc.checks = (0..116)
            .map(|i| dawsu_timing_session::Check { time_ms: f64::from(i) * 100., reason: "Listen".into(), severity: if i < 41 { 1. } else { 1.5 } })
            .collect();
        let mut h = Harness::builder()
            .with_size([width, 440.])
            .with_context_setup(crate::theme::apply)
            .build_ui_state(|ui, app: &mut TimingApp| app.inspector(ui), TimingApp::new(session));
        h.run();
        let title = h.get_by_label("Review").rect();
        let mut last = title;
        for label in ["2 red lines", "75 flags", "41 routine"] {
            let rect = h.get_by_label(label).rect();
            assert!(rect.left() > last.right() && rect.right() <= width - 5., "{label} {rect:?}");
            assert!(rect.top() < title.bottom() && rect.bottom() > title.top());
            last = rect;
        }
    }
}

#[test]
fn review_counts_follow_revision_and_song_even_when_the_check_total_stays_equal() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-review-refresh"));
    session.demo();
    let doc = session.song.as_mut().unwrap();
    doc.checks = vec![dawsu_timing_session::Check { time_ms: 500., reason: "Check the count".into(), severity: 1. }];
    let mut h = Harness::builder()
        .with_size([268., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.inspector(ui), TimingApp::new(session));
    h.run();
    let _ = h.get_by_label("0 flags");
    let _ = h.get_by_label("1 routine");
    let doc = h.state_mut().session.song.as_mut().unwrap();
    doc.checks[0].severity = 2.;
    doc.revision += 1;
    let revision = doc.revision;
    h.run();
    let _ = h.get_by_label("1 flag");
    let _ = h.get_by_label("0 routine");
    h.state_mut().session.demo();
    let doc = h.state_mut().session.song.as_mut().unwrap();
    doc.revision = revision;
    doc.checks = vec![dawsu_timing_session::Check { time_ms: 500., reason: "Check the count".into(), severity: 1. }];
    h.run();
    let _ = h.get_by_label("0 flags");
    let _ = h.get_by_label("1 routine");
}

#[test]
fn compact_review_keeps_the_beat_target_and_tempo_actions_in_view() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-compact-review"));
    session.demo();
    session.seek(6500.);
    session.edit(Edit::Split { at_ms: 6500. });
    let mut h = Harness::builder().with_size([260., 440.]).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, app: &mut TimingApp| {
            egui::ScrollArea::vertical().show(ui, |ui| app.inspector(ui));
        },
        TimingApp::new(session),
    );
    h.run();
    let review = h.get_by_label("Review").rect();
    let beat = h.get_by_label("Map beat").rect();
    let tempo = h.get_by_label("Tempo").rect();
    assert!(review.bottom() < beat.top() && beat.bottom() < tempo.top());
    let target = h.get_by_label("6500.000 ms").rect();
    assert!(target.right() >= 240. && target.left() > h.get_by_label("Split on map beat").rect().right());
    for label in ["Next to check   N", "Set BPM", "Set meter", "Accents"] {
        let rect = h.get_by_label(label).rect();
        assert!(rect.right() <= 260. && rect.bottom() <= 440., "{label} {rect:?}");
    }
}

#[test]
fn compact_scope_and_meter_actions_stay_inside_the_scroll_gutter() {
    let mut session = Session::silent(std::env::temp_dir().join("timing-compact-scroll"));
    session.demo();
    let mut h = Harness::builder().with_size([260., 440.]).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, (app, right): &mut (TimingApp, f32)| {
            let scroll = &mut ui.spacing_mut().scroll;
            scroll.floating = false;
            scroll.bar_width = 5.;
            scroll.bar_inner_margin = 3.;
            scroll.bar_outer_margin = 0.;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                *right = ui.available_rect_before_wrap().right();
                app.inspector(ui);
            });
        },
        (TimingApp::new(session), 0.),
    );
    h.run_steps(24);
    for label in ["Later", "Whole song", "From here", "Set BPM", "Set meter", "Accents"] {
        let rect = h.get_by_label(label).rect();
        assert!(rect.right() <= h.state().1 + 0.1, "{label} {rect:?} crosses {}", h.state().1);
    }
    for (first, last) in [("Whole song", "From here"), ("Set meter", "Accents")] {
        assert!(h.get_by_label(first).rect().right() < h.get_by_label(last).rect().left());
    }
}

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
