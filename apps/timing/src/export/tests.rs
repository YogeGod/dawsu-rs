use super::*;
use dawsu_timing_session::{MeterChange, Session, Signature};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

#[test]
fn export_hints_only_describe_the_selected_meters() {
    let mut track = MeterTrack { whole: Some(Signature::plain(7, 8)), changes: vec![] };
    let hints = meter::Hints::new(&track);
    assert_eq!(hints.exact, "7/8 becomes 7/4 at twice the BPM. Bar lines stay in place.");
    assert!(!hints.split.contains("Other"));
    assert!(!hints.split.contains("/32"));
    track.whole = Some(Signature::plain(5, 16));
    assert!(meter::Hints::new(&track).exact.contains("5/16 becomes 5/4 at 4×"));
    track.changes.push(MeterChange { time_ms: 500., signature: Signature::plain(7, 8) });
    let mixed = meter::Hints::new(&track);
    assert!(mixed.split.contains("Other"));
    assert!(mixed.exact.contains("/16"));
    assert!(!mixed.exact.contains("/32"));
    track.changes.push(MeterChange { time_ms: 1000., signature: Signature::plain(9, 32) });
    let fast = meter::Hints::new(&track);
    assert!(fast.exact.contains("75 BPM") && fast.split.contains("75 BPM"));
}

#[test]
fn map_slider_impact_and_errors_stay_above_the_scroll_area() {
    let mut app = example();
    let d = app.session.song.as_mut().unwrap();
    d.is_demo = false;
    Arc::make_mut(&mut d.source).map_path = Some("Test.osu".into());
    let p = app.preview.as_mut().unwrap();
    p.source = d.source.clone();
    p.impact = Some(Ok(CopyImpact { lines: p.lines.to_vec(), changed_sliders: 1, total_sliders: 1, extended: false }));
    let mut h = Harness::builder()
        .with_size([1000., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.show_preview(ui.ctx()), app);
    h.run();
    let warning = "1 slider may change duration or tail sounds. Hit object starts stay fixed.";
    assert!(h.get_by_label(warning).rect().bottom() <= h.get_by_label("Difficulty · Test.osu").rect().top());
    h.state_mut().preview.as_mut().unwrap().impact = Some(Err("Invalid timing.".into()));
    h.step();
    h.run();
    assert!(h.query_by_label(warning).is_none());
    assert!(h.get_by_label("Cannot save as .osu. Invalid timing.").rect().bottom() <= h.get_by_label("Difficulty · Test.osu").rect().top());
}

fn example() -> TimingApp {
    let mut session = Session::silent(std::env::temp_dir().join(format!("timing-meter-preview-{}", std::process::id())));
    session.demo();
    session.set_meter_track(MeterTrack { whole: Some(Signature::plain(7, 8)), changes: vec![] }).unwrap();
    let mut app = TimingApp::new(session);
    app.open_preview();
    app
}

#[test]
fn converted_copy_uses_only_the_current_worker_result() {
    let mut app = example();
    app.session.shift_ms = 23.75;
    app.open_preview();
    let d = app.session.song.as_ref().unwrap();
    let p = app.preview.as_mut().unwrap();
    for mode in [MeterExport::Exact, MeterExport::Split7] {
        p.start(d, mode);
        assert!(p.copy_text.is_none());
        let result = p.worker.take().unwrap().recv().unwrap();
        let (tx, rx) = mpsc::channel();
        tx.send(result).unwrap();
        p.worker = Some(rx);
        p.poll(&egui::Context::default());
        assert_eq!(p.copy_text.as_ref(), Some(&app.session.timing_text_with_meter(mode).unwrap()));
    }
    p.start(d, MeterExport::Map);
    assert!(p.copy_text.is_none());
}

#[test]
fn export_controls_stay_put_while_the_projection_arrives() {
    for size in [[1440., 810.], [1000., 600.]] {
        let mut app = example();
        let d = app.session.song.as_mut().unwrap();
        d.is_demo = false;
        Arc::make_mut(&mut d.source).audio_path = "song.ogg".into();
        let p = app.preview.as_mut().unwrap();
        p.source = d.source.clone();
        let mut h = Harness::builder()
            .with_size(size)
            .with_context_setup(crate::theme::apply)
            .build_ui_state(|ui, app: &mut TimingApp| app.show_preview(ui.ctx()), app);
        h.run();
        let labels = ["3/4 + 4/4", "Copy red lines", "Save as .osu...", "Close"];
        let initial = labels.map(|label| h.get_by_label(label).rect());
        for mode in [MeterExport::Map, MeterExport::Split7] {
            let app = h.state_mut();
            let p = app.preview.as_mut().unwrap();
            p.start(app.session.song.as_ref().unwrap(), mode);
            let result = p.worker.take().unwrap().recv().unwrap().unwrap();
            let (send, receive) = mpsc::channel();
            p.worker = Some(receive);
            for answer in [None, Some(result)] {
                if let Some(answer) = answer {
                    send.send(Ok(answer)).unwrap();
                }
                h.step();
                h.run();
                for (label, before) in labels.into_iter().zip(initial) {
                    let rect = h.get_by_label(label).rect();
                    assert!((rect.center() - before.center()).length() <= 1., "{label}: {before:?} -> {rect:?}");
                    assert!(rect.bottom() <= size[1]);
                }
                let name = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Difficulty").rect();
                assert!(name.top() > initial[0].bottom() && name.bottom() < initial[1].top());
            }
        }
    }
}

#[test]
fn converted_preview_keeps_the_input_snapshot_and_rejects_late_answers() {
    let mut app = example();
    let d = app.session.song.as_mut().unwrap();
    let p = app.preview.as_mut().unwrap();
    assert_eq!(p.mode, MeterExport::Map);
    p.start(d, MeterExport::Exact);
    let old = p.worker.take().unwrap();
    p.start(d, MeterExport::Split7);
    let exact = old.recv().unwrap().unwrap();
    assert_eq!(exact.impact.lines[0].bpm(), 240.);
    assert!(p.impact.is_none());
    let split = p.worker.take().unwrap().recv().unwrap().unwrap();
    assert_eq!(split.impact.lines[0].meter, 3);
    assert_eq!(split.impact.lines[0].time_ms, (500. - p.shift).round());
    assert!(p.matches(d, p.shift));
    d.track.whole.as_mut().unwrap().accents[1] = 4;
    assert!(!p.matches(d, p.shift));
}

#[test]
fn paired_labels_identify_absolute_second_bar_starts() {
    let app = example();
    let d = app.session.song.as_ref().unwrap();
    let lines = export_file_lines(&d.sheet.lines, &d.track, d.duration_ms, MeterExport::Split7, 23.).unwrap();
    let pair = Pair::local(d).unwrap().with_split(&lines);
    assert_eq!(meter::bar_start_label(pair.local), "Bar 2 starts at 2250.00 ms");
    assert_eq!(meter::bar_start_label(pair.split), "Bar 2 starts at 2000.00 ms");
    assert_eq!(meter::bar_start_label(None), "No second bar");
}

#[test]
fn real_pair_follows_tempo_and_stops_at_a_signature_change() {
    let mut app = example();
    let d = app.session.song.as_mut().unwrap();
    let pair = |d: &Document| {
        let lines = export_lines(&d.sheet.lines, &d.track, d.duration_ms, MeterExport::Split7).unwrap();
        Pair::local(d).unwrap().with_split(&lines)
    };
    let first = pair(d);
    assert_eq!((first.start, first.split, first.local, first.end), (500., Some(2000.), Some(2250.), 4000.));
    d.track.whole = None;
    d.track.changes =
        vec![MeterChange { time_ms: 7500., signature: Signature::plain(7, 8) }, MeterChange { time_ms: 9750., signature: Signature::plain(4, 4) }];
    d.count = dawsu_timing_session::MeterPlan::project(&d.track, &d.sheet.lines, &d.beats, d.duration_ms);
    let partial = pair(d);
    assert_eq!((partial.start, partial.split, partial.local, partial.end), (7500., Some(8900.), Some(9100.), 9750.));
}

#[test]
fn converted_actions_wait_for_success_and_map_still_allows_copy() {
    let mut app = example();
    let d = app.session.song.as_mut().unwrap();
    d.is_demo = false;
    Arc::make_mut(&mut d.source).audio_path = "song.ogg".into();
    let p = app.preview.as_mut().unwrap();
    p.source = d.source.clone();
    p.mode = MeterExport::Exact;
    let (tx, rx) = mpsc::channel();
    p.worker = Some(rx);
    let mut h = Harness::builder()
        .with_size([1000., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.show_preview(ui.ctx()), app);
    let actions = ["Save as .osu...", "New .osz...", "Copy red lines"];
    h.run();
    for label in ["Match bars", "3/4 + 4/4"] {
        let _ = h.get_by_label(label);
    }
    for failed in [false, true] {
        if failed {
            tx.send(Err("Too fast for this map".into())).unwrap();
            h.step();
            h.run();
            let _ = h.get_by_label("Too fast for this map");
        }
        for label in actions {
            assert!(h.get_by_label(label).accesskit_node().is_disabled());
        }
    }
    h.get_by_label("Keep map timing").click();
    h.run();
    assert!(!h.get_by_label("Copy red lines").accesskit_node().is_disabled());
    h.get_by_label("3/4 + 4/4").click();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        h.step();
        let p = h.state().preview.as_ref().unwrap();
        if p.mode == MeterExport::Split7 && p.worker.is_none() {
            assert_eq!(p.pair.as_ref().unwrap().split, Some(2000.));
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    h.run();
    for label in actions {
        let button = h.get_by_label(label);
        assert!(!button.accesskit_node().is_disabled() && button.rect().bottom() <= 600.);
    }
}

#[test]
fn split_summary_distinguishes_mixed_output_from_an_unfinished_first_bar() {
    let mut lines = vec![Line::new(0., 500., 3), Line::new(500., 400., 3)];
    lines[1].omit_first_bar = true;
    assert_eq!(output_summary(&lines, MeterExport::Split7), "3/4");
    lines.push(Line::new(1300., 400., 4));
    assert_eq!(output_summary(&lines, MeterExport::Split7), "3/4\u{a0}+\u{a0}4/4 …");
    lines.push(Line::new(2900., 400., 5));
    assert_eq!(output_summary(&lines, MeterExport::Split7), "3/4\u{a0}+\u{a0}4/4 …");
    assert_eq!(output_summary(&lines, MeterExport::Map), "3/4 …");
    lines[2].omit_first_bar = true;
    assert_eq!(output_summary(&lines, MeterExport::Split7), "3/4 …");
}

#[test]
fn pair_delta_uses_the_two_actual_starts_and_skips_a_cut_short_pair() {
    let mut app = example();
    let d = app.session.song.as_mut().unwrap();
    let delta = |d: &Document| {
        let lines = export_lines(&d.sheet.lines, &d.track, d.duration_ms, MeterExport::Split7).unwrap();
        Pair::local(d).unwrap().with_split(&lines).difference()
    };
    assert_eq!(delta(d).as_deref(), Some("250.00 ms earlier"));
    d.track.whole = None;
    d.track.changes = vec![MeterChange { time_ms: 7500., signature: Signature::plain(7, 8) }];
    d.count = dawsu_timing_session::MeterPlan::project(&d.track, &d.sheet.lines, &d.beats, d.duration_ms);
    assert_eq!(delta(d).as_deref(), Some("200.00 ms earlier"));
    d.duration_ms = 9750.;
    assert_eq!(delta(d), None);
    d.duration_ms = 8800.;
    assert_eq!(delta(d), None);
}

#[test]
fn meter_summary_requires_complete_alternating_pairs() {
    let summary = |meters: &[u8]| {
        let lines: Vec<_> = meters.iter().enumerate().map(|(i, &meter)| Line::new(i as f64 * 1500., 500., meter)).collect();
        meter_summary(&lines)
    };
    assert_eq!(summary(&[]), "—");
    assert_eq!(summary(&[7]), "7/4");
    assert_eq!(summary(&[7, 7]), "7/4");
    assert_eq!(summary(&[3]), "3/4");
    assert_eq!(summary(&[3, 4, 3, 4]), "3/4\u{a0}+\u{a0}4/4");
    assert_eq!(summary(&[3, 4, 3]), "3/4 …");
    assert_eq!(summary(&[3, 4, 5, 4]), "3/4 …");
    assert_eq!(summary(&[4, 3]), "4/4 …");
}

#[test]
fn preview_summarizes_reopened_pairs_and_resets_to_demo_sheet() {
    let mut app = example();
    let d = app.session.song.as_mut().unwrap();
    Arc::make_mut(&mut d.source).map_lines = vec![Line::new(0., 500., 3), Line::new(1500., 500., 4)];
    let mut p = Preview::new(d, 0.);
    assert_eq!(p.original_meter, "3/4\u{a0}+\u{a0}4/4");
    p.start(d, MeterExport::Exact);
    let result = p.worker.take().unwrap().recv().unwrap();
    let (tx, rx) = mpsc::channel();
    tx.send(result).unwrap();
    p.worker = Some(rx);
    p.poll(&egui::Context::default());
    assert_eq!(p.output_meter, "7/4");
    p.start(d, MeterExport::Map);
    assert_eq!(p.output_meter, meter_summary(&d.sheet.lines));
}
