use super::*;
use crate::session::tests::folder;

#[test]
fn editor_models_follow_editor_precedence_and_stay_out_of_overridden_profiles() {
    let root = std::env::temp_dir().join("timing");
    let local = root.with_file_name("local");
    let xdg = root.with_file_name("xdg");
    let home = root.with_file_name("home");
    let resolve = |vars: &[(&str, &std::path::Path)]| editor_root(&root, |key| vars.iter().find(|(k, _)| *k == key).map(|(_, p)| p.to_path_buf()));
    let vars: &[(&str, &std::path::Path)] = &[("DAWSU_TIMING_DATA", &root), ("LOCALAPPDATA", &local), ("XDG_DATA_HOME", &xdg), ("HOME", &home)];
    assert_eq!(resolve(vars), None);
    assert_eq!(resolve(&vars[1..]), Some(local.join("dawsu-rs")));
    assert_eq!(resolve(&vars[2..]), Some(xdg.join("dawsu")));
    assert_eq!(resolve(&vars[3..]), Some(home.join(".local/share/dawsu")));
    assert_eq!(resolve(&[]), None);
    assert_eq!(resolve(&[("LOCALAPPDATA", std::path::Path::new("relative")), ("HOME", &home)]), None);
    assert_eq!(resolve(&[("DAWSU_TIMING_DATA", &local), ("HOME", &home)]), Some(home.join(".local/share/dawsu")));
}

fn song() -> Session {
    let mut s = Session::silent(folder());
    s.demo();
    s.song.as_mut().unwrap().is_demo = false;
    s
}

fn inject(s: &mut Session, result: Result<Option<Monitor>, String>) {
    s.drums.source = Arc::downgrade(&s.song.as_ref().unwrap().source);
    s.drums.job = Some(Job::start(move |_| result));
}

fn drain(s: &mut Session) {
    let start = Instant::now();
    while s.drums.job.is_some() || s.retime_progress().is_some() {
        assert!(start.elapsed() < Duration::from_secs(30));
        s.poll();
        std::thread::yield_now();
    }
}

fn scan(s: &mut Session) -> Comparison {
    s.start_retime(Some((500., 8500.)), Focus::Bass).unwrap();
    drain(s);
    s.comparison().unwrap().clone()
}

#[test]
fn different_monitor_changes_only_detail_and_listening() {
    let mut s = song();
    let before = scan(&mut s);
    assert!(!before.attacks.is_empty());
    let doc = s.song.as_ref().unwrap();
    let source = doc.source.clone();
    let revision = doc.revision;
    let text = s.timing_text().unwrap();
    let mix = doc.waveform.pixels(0., 10., 800);
    let mut samples = vec![0.; 16 * 8000];
    samples[800] = 1.;
    let clip = Arc::new(AudioClip { samples, channels: 1, sample_rate: 8000 });
    inject(&mut s, Ok(Some(Monitor::new(clip))));
    drain(&mut s);
    assert_eq!(s.drum_status(), DrumStatus::Ready);
    s.cancel_drums();
    assert!(!s.song.as_ref().unwrap().drum_solo());
    assert!(!s.player.is_playing());
    s.set_drum_solo(true).unwrap();
    let after = scan(&mut s);
    assert_eq!(before.attacks, after.attacks);
    assert_eq!(before.current, after.current);
    assert_eq!(after.choices.len(), 4);
    for (a, b) in before.choices.iter().zip(&after.choices) {
        assert_eq!((a.method, a.stats, &a.sheet), (b.method, b.stats, &b.sheet));
    }
    let doc = s.song.as_ref().unwrap();
    assert!(Arc::ptr_eq(&source, &doc.source));
    assert_eq!(doc.revision, revision);
    assert_eq!(doc.snap(504.), Some(500.));
    assert_eq!(doc.waveform.pixels(0., 10., 800), mix);
    assert_ne!(doc.display_waveform().pixels(0., 10., 800), mix);
    assert_eq!(s.timing_text().unwrap(), text);
    assert!(!s.can_undo() && !s.saving());
    s.cancel_retime();
    s.edit(Edit::Shift { delta_ms: 5 });
    s.undo();
    assert!(s.song.as_ref().unwrap().drum_solo());
    s.drop_drums();
    assert_eq!(s.drum_status(), DrumStatus::Off);
    let doc = s.song.as_ref().unwrap();
    assert!(std::ptr::eq(doc.display_waveform(), &doc.waveform));
}

#[test]
fn cancelled_workers_drain_before_retry_and_cannot_publish_on_close_or_switch() {
    let mut s = song();
    assert!(s.drums.editor.is_none());
    inject(&mut s, Ok(None));
    assert!(s.start_drums(false).is_err());
    assert!(!s.drums.job.as_ref().unwrap().cancelled());
    s.cancel_drums();
    assert!(s.start_drums(false).is_err());
    drain(&mut s);
    assert_eq!(s.drum_status(), DrumStatus::Off);
    inject(&mut s, Err("late failure".into()));
    assert!(s.poll_close().unwrap());
    assert!(s.drums.job.as_ref().unwrap().cancelled());
    drain(&mut s);
    assert_eq!(s.drum_status(), DrumStatus::Off);
    inject(&mut s, Ok(None));
    s.demo();
    assert!(s.drums.job.as_ref().unwrap().cancelled());
    drain(&mut s);
    assert_eq!(s.drum_status(), DrumStatus::Off);
    assert!(s.start_drums(false).is_err());
}

#[test]
fn consent_failure_and_stale_results_never_enable_solo() {
    let mut s = song();
    s.start_drums(false).unwrap();
    assert!(matches!(s.drum_status(), DrumStatus::Running(_)));
    drain(&mut s);
    assert_eq!(s.drum_status(), DrumStatus::NeedsDownload);
    inject(&mut s, Err("unavailable".into()));
    drain(&mut s);
    assert_eq!(s.drum_status(), DrumStatus::Failed("unavailable".into()));
    assert!(s.set_drum_solo(true).is_err());
    inject(&mut s, Ok(None));
    s.song = Some(Document::demo());
    drain(&mut s);
    assert_eq!(s.drum_status(), DrumStatus::Off);
}
