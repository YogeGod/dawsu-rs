use super::*;
use crate::session::tests::folder;

fn demo() -> Session {
    let mut s = Session::silent(folder());
    s.demo();
    s
}

// Deterministic alternative independent of which methods match the demo exactly.
fn suggest(s: &mut Session) -> Sheet {
    let sheet = Sheet::new(vec![Line::new(500., 450., 4)]);
    s.retime = Preview {
        revision: s.revision,
        selected: true,
        comparison: Some(Comparison {
            range: (500., 5000.),
            current: FitStats::default(),
            attacks: vec![],
            choices: vec![OptionFit { method: Method::Tight, sheet: Some(sheet.clone()), stats: FitStats::default(), note: String::new() }],
        }),
        ..Default::default()
    };
    sheet
}

#[test]
fn silent_audition_swaps_click_in_sync_and_restores_muted_transport() {
    let mut s = demo();
    s.player.set_gains(0.37, 0.);
    s.seek(9200.);
    s.loop_bar(true);
    let old_range = s.loop_range();
    let candidate = suggest(&mut s);
    let doc = s.song.as_ref().unwrap();
    let original = doc.beats.clone();
    let revision = doc.revision;
    assert!(!s.retime_playing());
    s.audition_retime(Some(Method::Tight)).unwrap();
    assert!(s.retime_playing());
    assert_eq!(s.player.position_ms(), 500.);
    assert_eq!(s.loop_range(), Some((500., 5000.)));
    assert_eq!(s.player.scheduled_beats(), candidate.beats(16000.));
    assert!(s.player.gains().1 > 0.);
    s.player.seek(2134.);
    let clock = s.player.tap_clock();
    s.audition_retime(None).unwrap();
    assert_eq!(s.player.scheduled_beats(), original);
    assert_eq!(s.player.tap_clock(), clock);
    assert_eq!(s.player.position_ms(), 2134.);
    s.cancel_retime();
    assert!(!s.player.is_playing());
    assert_eq!(s.player.gains(), (0.37, 0.));
    assert_eq!(s.player.position_ms(), 9200.);
    assert_eq!(s.loop_range(), old_range);
    assert_eq!(s.song.as_ref().unwrap().revision, revision);
    assert!(!s.can_undo() && !s.saving());
}

#[test]
fn whole_song_starts_at_cursor_and_apply_is_one_durable_edit() {
    let mut s = demo();
    let root = s.root.clone();
    let hash = "a".repeat(64);
    s.store = Some(Arc::new(Store::open(&root, &hash).unwrap()));
    let old = s.song.as_ref().unwrap().sheet.clone();
    let candidate = suggest(&mut s);
    s.retime.selected = false;
    s.retime.comparison.as_mut().unwrap().range = (0., 16000.);
    s.seek(1234.);
    s.player.play(true);
    s.audition_retime(Some(Method::Tight)).unwrap();
    assert_eq!(s.player.position_ms(), 1234.);
    assert!(!s.saving());
    s.apply_retime(Method::Tight).unwrap();
    assert!(s.player.is_playing() && !s.retime_playing());
    assert!(s.comparison().is_none() && s.saving());
    assert_eq!(s.song.as_ref().unwrap().sheet, candidate);
    s.undo();
    assert!(!s.can_undo());
    assert_eq!(s.song.as_ref().unwrap().sheet, old);
    s.redo();
    s.flush().unwrap();
    drop(s);
    assert_eq!(Store::open(&root, &hash).unwrap().get("").unwrap().sheet, candidate);
}

#[test]
fn edit_undo_switch_and_cancel_reject_stale_suggestions() {
    let mut s = demo();
    s.start_retime(None, Focus::All).unwrap();
    s.edit(Edit::Shift { delta_ms: 10 });
    assert!(s.retime_progress().is_none());
    suggest(&mut s);
    s.undo();
    assert!(s.apply_retime(Method::Tight).is_err());
    suggest(&mut s);
    s.demo();
    assert!(s.audition_retime(None).is_err());
    s.start_retime(None, Focus::High).unwrap();
    s.cancel_retime();
    s.poll();
    assert!(s.comparison().is_none() && s.retime_progress().is_none());
    assert!(!s.can_undo());
}

#[test]
fn opening_analysis_and_exports_exclude_preview_in_both_directions() {
    let mut s = demo();
    s.incoming = Some(Incoming::Demo);
    assert!(s.start_retime(None, Focus::All).is_err());
    s.incoming = None;
    s.analyzing = Some(Job::start(|_| Ok(Analysis::default())));
    s.cancel();
    assert!(s.start_retime(None, Focus::All).is_err());
    s.analyzing = None;
    s.export_job = Some(Job::start(|_| Ok(PathBuf::new())));
    assert!(s.start_retime(None, Focus::All).is_err());
    s.export_job = None;
    suggest(&mut s);
    s.export(s.root.join("unused.osz"), String::new(), String::new());
    assert!(s.error.as_deref().unwrap().contains("preview"));
    assert!(!s.export_running());
    assert!(s.comparison().is_some());
}

#[test]
fn failed_scan_does_not_leave_an_earlier_choice_available() {
    let mut s = demo();
    suggest(&mut s);
    s.start_retime(Some((3000., 1000.)), Focus::All).unwrap();
    wait_for_scan(&mut s);
    assert!(s.retime_error().is_some());
    assert!(s.apply_retime(Method::Tight).is_err());
    assert!(!s.can_undo() && !s.saving());
    s.cancel_retime();
    assert!(s.retime_error().is_none());
}

fn wait_for_scan(s: &mut Session) {
    let start = Instant::now();
    while s.retime_progress().is_some() {
        assert!(start.elapsed() < Duration::from_secs(30));
        s.poll();
        std::thread::yield_now();
    }
}

fn hold_scan(s: &mut Session) -> std::sync::mpsc::Sender<()> {
    let (release, wait) = std::sync::mpsc::channel();
    s.retime.revision = s.song.as_ref().unwrap().revision;
    s.retime.job = Some(Job::start(move |_| {
        wait.recv_timeout(Duration::from_secs(30)).unwrap();
        Err("obsolete scan".into())
    }));
    release
}

#[test]
fn rapid_focus_changes_drain_one_worker_then_run_only_the_latest_request() {
    let mut s = demo();
    let release = hold_scan(&mut s);
    for focus in [Focus::Bass, Focus::All, Focus::High] {
        s.start_retime(Some((3000., 1000.)), focus).unwrap();
        s.poll();
        assert!(s.retime.job.as_ref().unwrap().cancelled());
        assert_eq!(s.retime_progress(), Some(0.));
        assert!(s.comparison().is_none() && s.retime_error().is_none());
    }
    s.start_retime(Some((500., 8500.)), Focus::Bass).unwrap();
    assert_eq!(s.retime.pending.as_ref().unwrap().focus, Focus::Bass);
    release.send(()).unwrap();
    wait_for_scan(&mut s);
    assert_eq!(s.comparison().unwrap().range, (500., 8500.));
    assert!(s.retime_error().is_none() && !s.saving() && !s.can_undo());
}

#[test]
fn edit_switch_cancel_and_close_drop_the_queued_scan_without_waiting() {
    for action in 0..4 {
        let mut s = demo();
        let release = hold_scan(&mut s);
        s.start_retime(None, Focus::High).unwrap();
        match action {
            0 => s.edit(Edit::Shift { delta_ms: 10 }),
            1 => s.demo(),
            2 => s.cancel_retime(),
            _ => assert!(s.poll_close().unwrap()),
        }
        assert!(s.retime_progress().is_none());
        release.send(()).unwrap();
        let start = Instant::now();
        while s.retime.job.is_some() {
            assert!(start.elapsed() < Duration::from_secs(30));
            s.poll();
            std::thread::yield_now();
        }
        assert!(s.comparison().is_none() && s.retime_error().is_none());
        assert_eq!(s.can_undo(), action == 0);
    }
}

#[test]
fn real_demo_scan_only_publishes_a_comparison() {
    let mut s = demo();
    let original = s.song.as_ref().unwrap().sheet.clone();
    s.start_retime(Some((500., 8500.)), Focus::All).unwrap();
    wait_for_scan(&mut s);
    let comparison = s.comparison().unwrap_or_else(|| panic!("{:?}", s.retime_error()));
    assert_eq!(comparison.choices.len(), 4);
    assert_eq!(s.song.as_ref().unwrap().sheet, original);
    assert!(!s.can_undo() && !s.player.is_playing() && !s.saving());
}
