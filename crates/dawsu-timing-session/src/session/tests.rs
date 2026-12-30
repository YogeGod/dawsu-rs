use super::*;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn folder() -> PathBuf {
    let name =
        format!("timing-session-{}-{}-{:?}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(), std::thread::current().id());
    std::env::temp_dir().join(name)
}

fn wave(dir: &std::path::Path) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let mut wav = b"RIFF".to_vec();
    wav.extend(32036u32.to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(8000u32.to_le_bytes());
    wav.extend(16000u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(32000u32.to_le_bytes());
    wav.resize(32044, 0);
    let path = dir.join("silent.wav");
    fs::write(&path, wav).unwrap();
    path
}

fn until(s: &mut Session, done: impl Fn(&Session) -> bool) {
    let start = Instant::now();
    loop {
        s.poll();
        if done(s) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(15), "{} {:?}", s.message, s.error);
        std::thread::yield_now();
    }
}

#[test]
fn demo_edit_history_clock_and_tapping() {
    let path = folder();
    let mut s = Session::silent(path.clone());
    s.demo();
    let d = s.song.as_ref().unwrap();
    assert_eq!(d.bar_range(501.), Some((500., 2500.)));
    assert_eq!(d.snap(504.), Some(500.));
    let initial = d.sheet.clone();
    s.set_shift(20.25);
    assert_eq!(s.song.as_ref().unwrap().sheet, initial);
    s.edit(Edit::Shift { delta_ms: 5 });
    assert_eq!(s.song.as_ref().unwrap().beats.iter().find(|b| b.time_ms > 400.).unwrap().time_ms, 505.);
    s.undo();
    assert_eq!(s.song.as_ref().unwrap().sheet, initial);
    s.undo();
    assert_eq!(s.shift_ms, DEFAULT_SHIFT_MS);
    s.redo();
    assert_eq!(s.shift_ms, 20.25);
    for t in [0., 0.5, 1., 1.18, 1.5, 2.] {
        s.tap(t);
    }
    assert_eq!(s.tap(2.5), Some(120.));
    s.next_check(false);
    assert!(s.loop_range().is_some());
    s.flush().unwrap();
    assert!(!path.join("timing").exists());
    s.save_as_osu(path.join("example.osu"), String::new(), String::new());
    assert!(s.error.is_some());
    assert!(!s.saving());
}

#[test]
fn save_switch_reopen_and_concurrent_window() {
    let dir = folder();
    let path = wave(&dir);
    let original = fs::read(&path).unwrap();
    let mut s = Session::silent(dir.join("profile"));
    s.open(path.clone());
    until(&mut s, |s| s.song.is_some() || s.error.is_some());
    assert_eq!(s.error, None);
    s.edit(Edit::Tempo { at_ms: 250.25, bpm: 123.456, scope: Scope::Song });
    s.edit(Edit::Confirm { at_ms: 250.25 });
    s.set_shift(19.25);
    let expected = s.song.as_ref().unwrap().sheet.clone();
    assert!(!expected.marks.is_empty());
    let mut other = Session::silent(dir.join("profile"));
    other.open(path.clone());
    until(&mut other, |s| s.error.is_some() || s.song.is_some());
    assert!(other.song.is_none());
    s.open(path.clone());
    until(&mut s, |s| s.progress().is_none());
    assert_eq!(s.song.as_ref().unwrap().sheet, expected);
    s.edit(Edit::Shift { delta_ms: 1 });
    s.demo();
    assert!(!s.song.as_ref().unwrap().is_demo);
    s.edit(Edit::Shift { delta_ms: 2 });
    until(&mut s, |s| s.song.as_ref().unwrap().is_demo);
    drop(s);
    other.open(path.clone());
    until(&mut other, |s| s.song.is_some() || s.error.is_some());
    let d = other.song.as_ref().unwrap();
    assert_eq!(d.sheet.lines[0].time_ms, expected.lines[0].time_ms + 3.);
    assert_eq!(other.shift_ms, 19.25);
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn map_clock_draft_warning_and_explicit_replacement() {
    let dir = folder();
    let song = wave(&dir.join("map"));
    let path = song.with_file_name("test.osu");
    let map = include_str!("../../../../tests/fixtures/oracle-cases/before-first-line.osu").replace("audio.mp3", "silent.wav");
    fs::write(&path, &map).unwrap();
    let mut s = Session::silent(dir.join("profile"));
    s.open(path.clone());
    until(&mut s, |s| s.song.is_some() || s.error.is_some());
    assert_eq!(s.error, None);
    let time = 1345. + DEFAULT_SHIFT_MS;
    assert_eq!(s.song.as_ref().unwrap().sheet.lines[0].time_ms, time);
    assert!(s.timing_text().unwrap().starts_with("1345,375,"));
    s.edit(Edit::Shift { delta_ms: 5 });
    s.set_shift(20.);
    s.flush().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), map);
    let changed = map.replace("1345,375", "1400,375");
    fs::write(&path, &changed).unwrap();
    s.open(path.clone());
    until(&mut s, |s| !s.opening());
    assert!(s.message.contains("Map timing changed"), "{} {:?}", s.message, s.error);
    assert_eq!(s.song.as_ref().unwrap().sheet.lines[0].time_ms, time + 5.);
    s.use_map();
    assert_eq!(s.song.as_ref().unwrap().sheet.lines[0].time_ms, 1420.);
    assert!(s.timing_text().unwrap().starts_with("1400,375,"));
    s.undo();
    assert_eq!(s.song.as_ref().unwrap().sheet.lines[0].time_ms, time + 5.);
    assert_eq!(fs::read_to_string(path).unwrap(), changed);
}

#[test]
fn conflicting_write_blocks_switch_and_keeps_the_latest_edit() {
    let dir = folder();
    let mut s = Session::silent(dir.join("profile"));
    s.open(wave(&dir.join("input")));
    until(&mut s, |s| s.song.is_some() || s.error.is_some());
    s.edit(Edit::Downbeat { at_ms: 500. });
    s.flush().unwrap();
    let d = s.song.as_ref().unwrap();
    let path = s.root.join("timing").join(format!("{}.json", d.source.audio_hash));
    let good = fs::read(&path).unwrap();
    dawsu_foundation::safe_write::write_new(&path, b"external").unwrap();
    s.edit(Edit::Shift { delta_ms: 3 });
    s.demo();
    until(&mut s, |s| s.error.as_ref().is_some_and(|e| e.contains("Draft not saved")));
    assert!(s.saving());
    assert_eq!(s.song.as_ref().unwrap().sheet.lines[0].time_ms, 503.);
    assert!(s.flush().is_err());
    assert_eq!(fs::read(&path).unwrap(), b"external");
    dawsu_foundation::safe_write::write_new(&path, &good).unwrap();
    s.flush().unwrap();
    assert!(!s.saving());
    assert_ne!(fs::read(path).unwrap(), good);
}

#[test]
fn quitting_drains_both_in_flight_and_newer_edits() {
    let dir = folder();
    let path = wave(&dir.join("input"));
    let profile = dir.join("profile");
    let mut s = Session::silent(profile.clone());
    s.open(path.clone());
    until(&mut s, |s| s.song.is_some() || s.error.is_some());
    s.edit(Edit::Downbeat { at_ms: 500.25 });
    s.poll();
    assert!(s.writing.is_some());
    s.edit(Edit::Lock { at_ms: 500.25 });
    s.edit(Edit::Shift { delta_ms: 7 });
    let expected = s.song.as_ref().unwrap().sheet.clone();
    assert!(expected.marks[0].locked);
    drop(s);
    let mut reopened = Session::silent(profile);
    reopened.open(path);
    until(&mut reopened, |s| s.song.is_some() || s.error.is_some());
    assert_eq!(reopened.song.as_ref().unwrap().sheet, expected);
}

#[test]
fn cancelled_and_failed_open_keep_the_current_sheet() {
    let mut s = Session::silent(folder());
    s.demo();
    let rev = s.song.as_ref().unwrap().revision;
    s.open(folder());
    s.cancel();
    s.poll();
    assert!(s.progress().is_none());
    s.open(folder());
    until(&mut s, |s| s.error.is_some());
    assert_eq!(s.song.as_ref().unwrap().revision, rev);
}

#[test]
fn analysis_arriving_after_an_edit_does_not_replace_it() {
    let mut s = Session::silent(folder());
    s.demo();
    s.auto_apply = true;
    s.edit(Edit::Shift { delta_ms: 7 });
    let expected = s.song.as_ref().unwrap().sheet.clone();
    s.analyzed(Analysis { lines: vec![Line::new(0., 400., 3)], ..Analysis::default() });
    assert_eq!(s.song.as_ref().unwrap().sheet, expected);
    s.use_analysis();
    assert_eq!(s.song.as_ref().unwrap().sheet.lines[0].meter, 3);
    s.undo();
    assert_eq!(s.song.as_ref().unwrap().sheet, expected);
}

#[test]
fn replacing_timing_keeps_marks_and_locks_in_one_undo_step() {
    let mut s = Session::silent(folder());
    s.demo();
    s.edit(Edit::Lock { at_ms: 500. });
    s.edit(Edit::Confirm { at_ms: 1000. });
    let d = s.song.as_mut().unwrap();
    let original = d.sheet.clone();
    d.analysis.lines = vec![Line::new(600., 500., 4)];
    Arc::make_mut(&mut d.source).map_lines = vec![Line::new(500.5 - s.shift_ms, 507., 4)];
    s.use_analysis();
    let d = s.song.as_ref().unwrap();
    let detected = d.sheet.clone();
    assert_eq!(detected.lines, [Line::new(500., 500., 4), Line::new(600., 500., 4), Line::new(1000., 500., 4)]);
    assert_eq!(detected.marks, original.marks);
    assert_eq!(detected.tolerance_ms, original.tolerance_ms);
    assert!(s.message.contains("Added 2"));
    s.use_map();
    let mapped = s.song.as_ref().unwrap().sheet.clone();
    assert_eq!(mapped.lines, [Line::new(500.5, 507., 4)]);
    assert_eq!(mapped.marks, original.marks);
    assert_eq!(mapped.tolerance_ms, original.tolerance_ms);
    assert!(!s.message.contains("Added"));
    s.undo();
    assert_eq!(s.song.as_ref().unwrap().sheet, detected);
    assert!(s.baseline.is_empty());
    s.undo();
    assert_eq!(s.song.as_ref().unwrap().sheet, original);
    s.redo();
    s.redo();
    assert_eq!(s.song.as_ref().unwrap().sheet, mapped);
    assert_eq!(s.baseline, s.song.as_ref().unwrap().source.map_lines);
}

#[test]
fn map_replacement_refuses_an_anchor_too_close_to_a_lock_without_changing_history() {
    let mut s = Session::silent(folder());
    s.demo();
    s.edit(Edit::Lock { at_ms: 500. });
    let d = s.song.as_mut().unwrap();
    let original = d.sheet.clone();
    Arc::make_mut(&mut d.source).map_lines = vec![Line::new(500.75 - s.shift_ms, 500., 4)];
    s.use_map();
    assert!(s.error.is_some());
    assert_eq!(s.song.as_ref().unwrap().sheet, original);
    assert!(s.baseline.is_empty());
    s.undo();
    assert!(s.song.as_ref().unwrap().sheet.marks.is_empty());
}

#[test]
fn playing_seek_restarts_taps_before_the_next_poll() {
    let mut s = Session::silent(folder());
    s.demo();
    s.player.play(true);
    assert_eq!(s.tap(1.), None);
    assert_eq!(s.tap(1.5), None);
    s.seek(8500.);
    assert_eq!(s.tap(1.9), None);
    assert_eq!(s.tap(2.3), None);
    assert!((s.tap(2.7).unwrap() - 150.).abs() < 1e-6);
}

#[test]
fn taps_use_song_time_and_restart_on_transport_changes() {
    let mut s = Session::silent(folder());
    s.demo();
    s.player.set_speed(0.5);
    s.player.play(true);
    assert_eq!(s.tap(0.), None);
    assert_eq!(s.tap(1.), None);
    assert_eq!(s.tap(2.), Some(120.));
    s.player.set_speed(0.25);
    assert_eq!(s.tap(3.), None);
    assert_eq!(s.tap(7.), None);
    assert_eq!(s.tap(11.), Some(60.));
    s.player.set_speed(0.75);
    assert_eq!(s.tap(12.), None);
    assert_eq!(s.tap(13.), None);
    assert_eq!(s.tap(14.), Some(80.));
    s.player.play(false);
    assert_eq!(s.tap(15.), None);
    assert_eq!(s.tap(15.5), None);
    assert_eq!(s.tap(16.), Some(120.));
    s.player.play(true);
    assert_eq!(s.tap(16.5), None);
    assert_eq!(s.tap(17.), None);
    s.player.play(false);
    s.player.play(true);
    assert_eq!(s.tap(17.5), None);
}

#[test]
fn pending_shift_saves_only_preference_then_detection_survives_history_and_reopen() {
    let dir = folder();
    let path = wave(&dir);
    let profile = dir.join("profile");
    let mut s = Session::silent(profile.clone());
    s.open(path.clone());
    until(&mut s, |s| s.song.is_some());
    s.cancel(); // Deliver the result explicitly to control its ordering.
    let key = s.song.as_ref().unwrap().source.map_key.clone();
    s.set_shift(19.);
    s.flush().unwrap();
    assert_eq!(draft::preference(&profile).unwrap(), 19.);
    assert!(s.store.as_ref().unwrap().get(&key).is_none());
    drop(s);

    let mut s = Session::silent(profile.clone());
    s.open(path.clone());
    until(&mut s, |s| s.song.is_some());
    s.cancel();
    assert_eq!(s.shift_ms, 19.);
    s.set_shift(20.);
    s.set_shift(21.);
    s.undo();
    s.start_save(true);
    let lines = vec![Line::new(175., 500., 4)];
    s.analyzed(Analysis { lines: lines.clone(), ..Analysis::default() });
    assert_eq!(s.song.as_ref().unwrap().sheet.lines, lines);
    s.flush().unwrap();
    assert_eq!(s.store.as_ref().unwrap().get(&key).unwrap().sheet.lines, lines);
    s.undo();
    assert_eq!(s.shift_ms, 19.);
    assert_eq!(s.song.as_ref().unwrap().sheet.lines, lines);
    s.redo();
    s.redo();
    assert_eq!(s.shift_ms, 21.);
    assert_eq!(s.song.as_ref().unwrap().sheet.lines, lines);
    drop(s);
    let mut s = Session::silent(profile);
    s.open(path);
    until(&mut s, |s| s.song.is_some());
    assert_eq!(s.shift_ms, 21.);
    assert_eq!(s.song.as_ref().unwrap().sheet.lines, lines);
}

#[test]
fn untouched_detection_needs_no_draft_and_shift_then_manual_timing_wins() {
    let dir = folder();
    let path = wave(&dir);
    let mut s = Session::silent(dir.join("profile"));
    s.open(path.clone());
    until(&mut s, |s| s.song.is_some());
    s.cancel();
    let found = || Analysis { lines: vec![Line::new(175., 500., 4)], ..Analysis::default() };
    s.analyzed(found());
    assert!(!s.saving());
    s.open(path);
    until(&mut s, |s| !s.opening());
    s.cancel();
    s.set_shift(19.);
    s.edit(Edit::Downbeat { at_ms: 330. });
    let manual = s.song.as_ref().unwrap().sheet.clone();
    assert!(!manual.lines.is_empty());
    s.analyzed(found());
    assert_eq!(s.song.as_ref().unwrap().sheet, manual);
}

#[test]
fn old_empty_draft_gets_the_detected_grid_even_after_an_earlier_flush() {
    let dir = folder();
    let path = wave(&dir);
    let mut s = Session::silent(dir.join("profile"));
    s.open(path.clone());
    until(&mut s, |s| s.song.is_some());
    s.cancel();
    let key = s.song.as_ref().unwrap().source.map_key.clone();
    let blank = Entry { click_setup: Default::default(), track: Default::default(), sheet: Sheet::new(vec![]), baseline: vec![], shift_ms: 18. };
    s.store = Some(Arc::new(s.store.as_ref().unwrap().save(key.clone(), blank).unwrap()));
    s.open(path);
    until(&mut s, |s| !s.opening());
    s.cancel();
    assert_eq!(s.shift_ms, 18.);
    s.set_shift(17.);
    s.flush().unwrap();
    assert_eq!(s.store.as_ref().unwrap().get(&key).unwrap().shift_ms, 17.);
    let lines = vec![Line::new(175., 500., 4)];
    s.analyzed(Analysis { lines: lines.clone(), ..Analysis::default() });
    s.flush().unwrap();
    assert_eq!(s.store.as_ref().unwrap().get(&key).unwrap().sheet.lines, lines);
}

#[test]
fn export_running_is_independent_of_draft_writes_and_clears_on_failure() {
    let mut s = Session::silent(folder());
    s.dirty = true;
    assert!(!s.export_running());
    s.dirty = false;
    s.export_job = Some(Job::start(|_| Err("failed".into())));
    assert!(s.export_running());
    assert!(s.flush().is_err());
    assert!(!s.export_running());
}

#[test]
fn close_forces_a_throttled_save_despite_a_stale_edit_error() {
    let dir = folder();
    let mut s = Session::silent(dir.join("profile"));
    s.open(wave(&dir));
    until(&mut s, |s| s.song.is_some());
    s.edit(Edit::Downbeat { at_ms: 500. });
    s.last_save = Some(Instant::now());
    s.error = Some("Earlier edit failed".into());
    assert_eq!(s.poll_close(), Ok(false));
    assert!(s.writing.is_some());
    assert!(!s.discard_failed_draft());
    s.flush().unwrap();
    assert_eq!(s.poll_close(), Ok(true));
    assert!(!s.discard_failed_draft());
}

#[test]
fn failed_close_stays_blocked_until_retry_or_explicit_discard() {
    let dir = folder();
    let mut s = Session::silent(dir.join("profile"));
    s.open(wave(&dir));
    until(&mut s, |s| s.song.is_some());
    s.edit(Edit::Downbeat { at_ms: 500. });
    s.flush().unwrap();
    let path = s.root.join("timing").join(format!("{}.json", s.song.as_ref().unwrap().source.audio_hash));
    let good = fs::read(&path).unwrap();
    dawsu_foundation::safe_write::write_new(&path, b"external").unwrap();
    s.edit(Edit::Shift { delta_ms: 12 });
    assert_eq!(s.poll_close(), Ok(false));
    until(&mut s, |s| s.save_error().is_some());
    s.error = None; // Dismissing a banner is not consent to discard or retry.
    s.last_save = None;
    s.poll();
    assert_eq!(s.poll_close(), Ok(false));
    assert!(s.writing.is_none() && s.dirty);
    assert!(s.save_error().unwrap().contains("Draft not saved"));
    dawsu_foundation::safe_write::write_new(&path, &good).unwrap();
    s.retry_save();
    assert!(s.writing.is_some());
    s.flush().unwrap();
    assert_eq!(s.poll_close(), Ok(true));
    assert_ne!(fs::read(&path).unwrap(), good);

    dawsu_foundation::safe_write::write_new(&path, b"another change").unwrap();
    s.edit(Edit::Shift { delta_ms: 1 });
    assert_eq!(s.poll_close(), Ok(false));
    until(&mut s, |s| s.save_error().is_some());
    s.export_job = Some(Job::start(|_| Err("Export failed".into())));
    assert!(!s.discard_failed_draft());
    let start = Instant::now();
    while s.export_running() {
        assert!(start.elapsed() < Duration::from_secs(10));
        let result = s.poll_close();
        if !s.export_running() {
            assert_eq!(result, Err("Export failed".into()));
        }
    }
    assert!(s.dirty && s.save_error().is_some());
    assert!(s.discard_failed_draft());
    assert_eq!(s.poll_close(), Ok(true));
    drop(s);
    assert_eq!(fs::read(path).unwrap(), b"another change");
}

#[test]
fn closing_removes_only_the_new_window_lease() {
    let dir = folder();
    let timing = dir.join("timing");
    fs::create_dir_all(&timing).unwrap();
    let other = timing.join("window-unknown.lock");
    fs::write(&other, b"other").unwrap();
    let lease = draft::window(&dir).unwrap();
    assert_eq!(fs::read_dir(&timing).unwrap().count(), 2);
    drop(lease);
    assert_eq!(fs::read_dir(&timing).unwrap().count(), 1);
    assert_eq!(fs::read(other).unwrap(), b"other");
}
