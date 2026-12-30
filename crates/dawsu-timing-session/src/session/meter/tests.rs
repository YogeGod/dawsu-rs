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
fn click_only_switches_live_without_restarting_or_changing_the_draft() {
    let mut s = demo();
    s.seek(1100.);
    s.loop_bar(true);
    s.player.set_gains(0.37, 0.81);
    let before = s.snapshot();
    s.set_preview_click_only(true);
    assert_eq!(s.player.gains(), (0.37, 0.81));
    assert!(!s.player.is_playing());
    s.preview_meter_mix(&custom(), muted_kit(), 3000., true).unwrap();
    assert_eq!(s.player.gains(), (0., 0.81));
    s.player.seek(2810.);
    let clock = s.player.tap_clock();
    for (solo, gain) in [(false, 0.37), (true, 0.)] {
        s.set_preview_click_only(solo);
        assert_eq!(s.player.gains(), (gain, 0.81));
        assert_eq!(s.player.tap_clock(), clock);
        assert_eq!(s.player.position_ms(), 2810.);
        assert_eq!(s.loop_range(), Some((2250., 4000.)));
    }
    s.stop_meter_preview();
    assert_eq!(s.player.gains(), (0.37, 0.81));
    assert_eq!(s.player.position_ms(), 1100.);
    assert_eq!(s.loop_range(), Some((500., 2500.)));
    assert!(!s.player.is_playing());
    assert_eq!(s.snapshot(), before);
}

#[test]
fn solo_retry_uses_original_mix_and_restores_muted_cue_on_error_or_apply() {
    let mut s = demo();
    s.seek(900.);
    s.player.set_gains(0.42, 0.);
    s.player.play(true);
    s.preview_meter_mix(&custom(), muted_kit(), 3000., true).unwrap();
    assert_eq!(s.player.gains(), (0., 0.65));
    s.preview_meter(&custom(), 3000.).unwrap();
    assert_eq!(s.player.gains(), (0.42, 0.65));
    s.set_preview_click_only(true);
    assert!(s.preview_meter_mix(&custom(), muted_kit(), f64::NAN, true).is_err());
    assert_eq!(s.player.gains(), (0.42, 0.));
    assert_eq!(s.player.position_ms(), 900.);
    assert!(s.player.is_playing() && !s.previewing_meter());
    s.preview_meter_mix(&custom(), muted_kit(), 3000., true).unwrap();
    s.set_meter_and_sound(custom(), muted_kit()).unwrap();
    assert_eq!(s.player.gains(), (0.42, 0.));
    assert_eq!(s.player.position_ms(), 900.);
    assert!(s.player.is_playing() && !s.previewing_meter());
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

fn muted_kit() -> ClickSetup {
    let mut setup = ClickSetup::preset(ClickKit::Oak);
    setup.slots[1] = ClickSlot { kit: ClickKit::Hat, pitch: -6, volume: 0 };
    setup
}

#[test]
fn sound_and_pattern_share_one_edit_without_affecting_map_output() {
    let mut s = demo();
    let original = s.snapshot().unwrap();
    let text = s.timing_text().unwrap();
    let json = serde_json::to_value(&original).unwrap();
    assert!(json.get("click_setup").is_none());
    assert_eq!(serde_json::from_value::<Entry>(json).unwrap(), original);
    s.set_meter_and_sound(custom(), muted_kit()).unwrap();
    s.set_meter_and_sound(custom(), muted_kit()).unwrap();
    assert_eq!(s.timing_text().unwrap(), text);
    s.undo();
    assert_eq!(s.snapshot().unwrap(), original);
    assert!(!s.can_undo());
    s.redo();
    assert_eq!(s.snapshot().unwrap().click_setup, muted_kit());
    s.set_meter_track(MeterTrack::default()).unwrap();
    assert_eq!(s.snapshot().unwrap().click_setup, muted_kit());
}

#[test]
fn waiting_sound_only_survives_reopen_and_automatic_timing() {
    let root = folder();
    let mut s = open_waiting(root.clone());
    s.set_meter_and_sound(MeterTrack::default(), muted_kit()).unwrap();
    assert!(s.auto_apply);
    s.flush().unwrap();
    drop(s);
    let mut s = open_waiting(root);
    assert_eq!(s.snapshot().unwrap().click_setup, muted_kit());
    assert!(!s.saving());
    s.set_meter_and_sound(MeterTrack::default(), ClickSetup::default()).unwrap();
    let lines = vec![Line::new(500., 500., 4)];
    s.analyzed(Analysis { lines: lines.clone(), ..Default::default() });
    s.undo();
    assert_eq!(s.snapshot().unwrap().sheet.lines, lines);
    assert_eq!(s.snapshot().unwrap().click_setup, muted_kit());
}

#[test]
fn timed_analysis_keeps_sound_preview_and_invalid_retry_restores_transport() {
    let mut s = demo();
    s.seek(700.);
    s.player.set_gains(0.25, 0.);
    let rev = s.song.as_ref().unwrap().revision;
    let bare = MeterTrack::default();
    s.preview_meter_with_sound(&bare, muted_kit(), 3000.).unwrap();
    let range = s.loop_range();
    let position = s.player.position_ms();
    s.analyzed(Analysis::default());
    let doc = s.song.as_ref().unwrap();
    assert!(doc.revision > rev && doc.analysis.attacks.is_empty());
    assert!(s.previewing_meter() && s.player.is_playing());
    assert_eq!(s.loop_range(), range);
    assert_eq!(s.player.position_ms(), position);
    let mut bad = muted_kit();
    bad.slots[0].volume = 101;
    assert!(s.preview_meter_with_sound(&bare, bad, 4000.).is_err());
    assert!(!s.previewing_meter() && !s.player.is_playing());
    assert_eq!(s.loop_range(), None);
    assert_eq!(s.player.position_ms(), 700.);
    assert_eq!(s.player.gains(), (0.25, 0.));
    assert!(s.set_meter_and_sound(custom(), bad).is_err());
    assert!(!s.can_undo());
    let mut entry = s.snapshot().unwrap();
    assert!(entry.click_setup.is_default());
    entry.click_setup = bad;
    let hash = "a".repeat(64);
    let store = Store::open(&s.root, &hash).unwrap();
    assert!(store.save("song".into(), entry.clone()).is_err());
    drop(store);
    let book = serde_json::json!({"version":1,"audio_hash":hash,"entries":{"song":entry}});
    let path = s.root.join("timing").join(format!("{hash}.json"));
    std::fs::write(&path, book.to_string()).unwrap();
    assert!(Store::open(&s.root, &hash).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), book.to_string());
}
