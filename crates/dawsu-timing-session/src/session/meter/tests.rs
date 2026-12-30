use super::*;
use crate::session::tests::folder;

fn custom() -> MeterTrack {
    MeterTrack { whole: Some(Signature::plain(7, 8)), changes: vec![] }
}

fn demo() -> Session {
    let mut s = Session::silent(folder());
    s.demo();
    s
}

#[test]
fn local_meter_loops_and_converts_only_on_request() {
    let mut s = demo();
    s.seek(501.);
    s.loop_bar(true);
    let initial = s.snapshot().unwrap();
    let map = s.timing_text().unwrap();
    s.set_meter_track(custom()).unwrap();
    s.set_meter_track(custom()).unwrap();
    assert_eq!(s.loop_range(), Some((500., 2250.)));
    assert_eq!(s.snapshot().unwrap().sheet, initial.sheet);
    assert_eq!(s.timing_text().unwrap(), map);
    assert_eq!(s.timing_text_with_meter(MeterExport::Map).unwrap(), map);
    for mode in [MeterExport::Exact, MeterExport::Split7] {
        let d = s.song.as_ref().unwrap();
        let lines = export_lines(&d.sheet.lines, &d.track, d.duration_ms, mode).unwrap();
        assert_eq!(s.timing_text_with_meter(mode).unwrap(), source::timing_text(&lines, s.shift_ms).unwrap());
    }
    s.undo();
    assert_eq!(s.snapshot().unwrap(), initial);
    assert_eq!(s.loop_range(), Some((500., 2500.)));
    s.redo();
    assert_eq!(s.loop_range(), Some((500., 2250.)));
}

#[test]
fn section_shift_is_atomic_and_undoable() {
    let mut s = demo();
    let section = |time_ms| MeterTrack { whole: None, changes: vec![MeterChange { time_ms, signature: Signature::plain(5, 16) }] };
    s.set_meter_track(section(5100.)).unwrap();
    s.edit(Edit::Shift { delta_ms: 10 });
    assert_eq!(s.snapshot().unwrap().track, section(5110.));
    s.undo();
    assert_eq!(s.snapshot().unwrap().track, section(5100.));
    s.set_meter_track(section(3600000.)).unwrap();
    let before = s.snapshot();
    s.edit(Edit::Shift { delta_ms: 1 });
    assert!(s.error.is_some());
    assert_eq!(s.snapshot(), before);
    s.undo();
    assert_eq!(s.snapshot().unwrap().track, section(5100.));
}

#[test]
fn cursor_follows_actual_mix_attack_only_when_parked() {
    let mut s = demo();
    let doc = s.song.as_mut().unwrap();
    doc.analysis.attacks = vec![Attack { time_ms: 6514.5, strength: 1. }];
    let drag = Edit::DragBeat { from_ms: 6500., to_ms: 6512., lock: false };
    s.seek(6500.);
    s.edit(drag.clone());
    assert_eq!(s.player.position_ms(), 6514.5);
    s.undo();
    assert_eq!(s.player.position_ms(), 6500.);
    s.redo();
    assert_eq!(s.player.position_ms(), 6514.5);
    s.seek(7200.);
    s.undo();
    assert_eq!(s.player.position_ms(), 7200.);
    s.edit(drag.clone());
    assert_eq!(s.player.position_ms(), 7200.);
    s.undo();
    s.seek(6500.);
    s.player.play(true);
    s.edit(drag);
    assert_eq!(s.player.position_ms(), 6500.);
}

#[test]
fn repeated_preview_restores_first_transport_and_never_authors_edits() {
    let mut s = demo();
    s.seek(1000.);
    s.loop_bar(true);
    s.player.set_gains(0.3, 0.);
    s.player.play(true);
    let before = s.snapshot();
    s.preview_meter(&custom(), 700.).unwrap();
    assert_eq!(s.loop_range(), Some((500., 2250.)));
    assert!(s.player.gains().1 > 0.);
    s.preview_meter(&custom(), 3000.).unwrap();
    assert_eq!(s.loop_range(), Some((2250., 4000.)));
    s.player.play(false);
    s.poll();
    assert!(!s.previewing_meter());
    assert_eq!(s.player.position_ms(), 1000.);
    assert_eq!(s.loop_range(), Some((500., 2500.)));
    assert_eq!(s.player.gains(), (0.3, 0.));
    assert!(s.player.is_playing());
    assert_eq!(s.snapshot(), before);
    assert!(!s.can_undo());
    s.player.play(false);
    s.preview_meter(&custom(), 3000.).unwrap();
    s.set_meter_track(custom()).unwrap();
    assert!(!s.previewing_meter());
    assert!(!s.player.is_playing());
    assert_eq!(s.player.gains(), (0.3, 0.));
    assert_eq!(s.loop_range(), Some((500., 2250.)));
}

#[test]
fn invalid_preview_and_close_leave_transport_alone() {
    let mut s = demo();
    s.seek(5200.);
    let mut invalid = custom();
    invalid.whole.as_mut().unwrap().accents[0] = 5;
    assert!(s.preview_meter(&invalid, 500.).is_err());
    assert!(s.preview_meter(&custom(), f64::NAN).is_err());
    assert!(s.set_meter_track(invalid).is_err());
    assert!(!s.previewing_meter());
    assert_eq!(s.player.position_ms(), 5200.);
    s.preview_meter(&custom(), 500.).unwrap();
    assert!(s.poll_close().unwrap());
    assert!(!s.previewing_meter());
    assert_eq!(s.player.position_ms(), 5200.);
    assert!(!s.player.is_playing());
}

fn open_waiting(root: PathBuf) -> Session {
    let mut s = Session::silent(root);
    let doc = Document::demo();
    let mut source = Arc::unwrap_or_clone(doc.source);
    source.audio_hash = "a".repeat(64);
    source.map_key = "b".repeat(64);
    let store = Store::open(&s.root, &source.audio_hash).unwrap();
    s.incoming = Some(Incoming::Song(Box::new(Loaded { source, waveform: doc.waveform, store: Some(Arc::new(store)), preference: DEFAULT_SHIFT_MS })));
    s.switch_when_saved();
    s
}

#[test]
fn waiting_track_survives_flush_analysis_and_history() {
    let root = folder();
    let mut s = open_waiting(root.clone());
    s.set_meter_track(custom()).unwrap();
    assert!(s.auto_apply);
    s.flush().unwrap();
    drop(s);
    let mut s = open_waiting(root.clone());
    assert_eq!(s.snapshot().unwrap().track, custom());
    assert!(s.auto_apply);
    s.set_meter_track(MeterTrack::default()).unwrap();
    s.undo();
    let lines = vec![Line::new(500., 500., 4)];
    s.analyzed(Analysis { lines: lines.clone(), ..Default::default() });
    s.redo();
    assert_eq!(s.snapshot().unwrap().sheet.lines, lines);
    assert!(s.snapshot().unwrap().track.is_empty());
    s.undo();
    assert_eq!(s.snapshot().unwrap().sheet.lines, lines);
    s.flush().unwrap();
    drop(s);
    let s = open_waiting(root);
    assert_eq!(s.song.as_ref().unwrap().bar_range(501.), Some((500., 2250.)));
    assert!(!s.auto_apply);
}

#[test]
fn legacy_draft_omits_track_and_invalid_data_is_rejected() {
    let mut entry = demo().snapshot().unwrap();
    let old = serde_json::to_value(&entry).unwrap();
    assert!(old.get("track").is_none());
    assert_eq!(serde_json::from_value::<Entry>(old).unwrap(), entry);
    entry.track = custom();
    let mut bad = serde_json::to_value(&entry).unwrap();
    bad["track"]["unknown"] = true.into();
    assert!(serde_json::from_value::<Entry>(bad).is_err());
    let root = folder();
    let hash = "c".repeat(64);
    let store = Store::open(&root, &hash).unwrap();
    entry.track.whole.as_mut().unwrap().accents[0] = 5;
    assert!(store.save("song".into(), entry.clone()).is_err());
    drop(store);
    let book = serde_json::json!({"version":1,"audio_hash":hash,"entries":{"song":entry}});
    let path = root.join("timing").join(format!("{hash}.json"));
    std::fs::write(&path, book.to_string()).unwrap();
    assert!(Store::open(&root, &hash).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), book.to_string());
}

#[test]
fn preview_interruptions_restore_muted_click_and_parked_position() {
    let mut s = demo();
    s.seek(6500.);
    s.player.set_gains(0.55, 0.);
    for action in 0..5 {
        s.preview_meter(&custom(), 1000.).unwrap();
        match action {
            0 => s.edit(Edit::Shift { delta_ms: 1 }),
            1 => s.undo(),
            2 => s.redo(),
            3 => s.export(s.root.join("unused.osz"), String::new(), String::new()),
            _ => {
                s.needs_analysis = true;
                assert!(s.start_retime(None, Focus::All).is_err());
            }
        }
        assert!(!s.previewing_meter());
        assert_eq!(s.player.position_ms(), 6500.);
        assert_eq!(s.player.gains(), (0.55, 0.));
        assert!(!s.player.is_playing());
    }
    s.preview_meter(&custom(), 1000.).unwrap();
    s.demo();
    assert!(!s.previewing_meter());
    assert_eq!(s.player.gains(), (0.55, 0.));
    assert_eq!(s.player.position_ms(), 0.);
}

#[test]
fn conversion_failure_reaches_both_workers_without_creating_files() {
    let mut s = open_waiting(folder());
    s.analyzed(Analysis { lines: vec![Line::new(500., 500., 4)], ..Default::default() });
    s.set_meter_track(MeterTrack { whole: Some(Signature::plain(7, 32)), changes: vec![] }).unwrap();
    let expected = s.timing_text_with_meter(MeterExport::Exact).unwrap_err();
    assert!(s.timing_text().is_ok());
    for osu in [true, false] {
        let path = s.root.join(if osu { "copy.osu" } else { "copy.osz" });
        if osu {
            s.save_as_osu_with_meter(path.clone(), String::new(), String::new(), String::new(), MeterExport::Exact);
        } else {
            s.export_with_meter(path.clone(), String::new(), String::new(), String::new(), MeterExport::Exact);
        }
        assert!(s.export_running());
        assert_eq!(s.flush().unwrap_err(), expected);
        assert!(!path.exists());
    }
}

#[test]
fn a_precise_seek_after_a_drag_cancels_cursor_following() {
    let mut s = demo();
    s.seek(6499.5);
    s.edit(Edit::DragBeat { from_ms: 6500., to_ms: 6514.5, lock: true });
    assert_eq!(s.player.position_ms(), 6514.5);
    s.seek(6514.);
    s.undo();
    assert_eq!(s.player.position_ms(), 6514.);
    s.seek(6500.);
    s.redo();
    assert_eq!(s.player.position_ms(), 6500.);
}
