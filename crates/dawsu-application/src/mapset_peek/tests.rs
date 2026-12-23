use super::*;
use crate::mapset_overview::RowStatus;
use crate::{OpenSource, Preferences};
use dawsu_test_support::Scratch;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, SystemTime};

/// A difficulty with one circle each second from 1000 ms; the first `claps` of them are claps.
fn write_diff(folder: &Path, version: &str, moments: usize, claps: usize) -> PathBuf {
    write_numbered(folder, version, moments, claps, 0)
}

/// The same with sample number `number` on its timing line.
fn write_numbered(folder: &Path, version: &str, moments: usize, claps: usize, number: u32) -> PathBuf {
    let objects: String = (0..moments).map(|i| format!("256,192,{},1,{},0:0:0:0:\n", 1000 + i * 1000, if i < claps { 8 } else { 0 })).collect();
    let path = folder.join(format!("A - S (m) [{version}].osu"));
    let text = format!(
        "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:{version}\nCreator:m\n[TimingPoints]\n0,500,4,1,{number},100,1,0\n[HitObjects]\n{objects}"
    );
    std::fs::write(&path, text).unwrap();
    path
}

fn mapset(scratch: &Scratch, name: &str, diffs: &[(&str, usize, usize)]) -> PathBuf {
    let folder = scratch.path("Songs").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    for (version, moments, claps) in diffs {
        write_diff(&folder, version, *moments, *claps);
    }
    folder
}

fn app(scratch: &Scratch) -> Application {
    Application::create(Preferences::default(), false, None, None, false, scratch.path("data"))
}

fn until(app: &mut Application, what: &str, mut done: impl FnMut(&mut Application) -> bool) {
    for _ in 0..5000 {
        app.poll();
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for {what}");
}

fn read_all(app: &mut Application, folders: &[PathBuf]) {
    app.show_mapset_peeks(folders);
    until(app, "the peeks", |a| !a.mapset_peeks_in_flight());
}

fn versions(app: &Application, folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = app.mapset_peek(folder).unwrap().rows.iter().map(|r| r.version.clone()).collect();
    names.sort();
    names
}

fn state(app: &Application, folder: &Path) -> MapState {
    app.mapset_peek(folder).unwrap().progress.state
}

fn revision(app: &Application, folder: &Path, version: &str) -> u64 {
    app.mapset_peek(folder).unwrap().rows.iter().find(|r| r.version == version).unwrap().revision
}

/// Every file with its bytes and time.
fn snapshot(folder: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let files = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
    files.map(|p| (p.clone(), (std::fs::read(&p).unwrap(), std::fs::metadata(&p).unwrap().modified().unwrap()))).collect()
}

#[test]
fn reads_every_difficulty_of_a_closed_mapset_and_writes_nothing() {
    let scratch = Scratch::new("peek-reads");
    let done = mapset(&scratch, "1 Done", &[("Hard", 30, 30), ("Easy", 10, 10)]);
    let half = mapset(&scratch, "2 Half", &[("Hard", 30, 0), ("Hitsounds", 12, 12)]);
    let plain = mapset(&scratch, "3 Plain", &[("Hard", 30, 0)]);
    std::fs::write(plain.join("Broken.osu"), b"not a map").unwrap();
    let before: Vec<_> = [&done, &half, &plain].map(|f| snapshot(f)).into();
    let mut app = app(&scratch);
    assert!(app.mapset_peek(&done).is_none());
    read_all(&mut app, &[done.clone(), half.clone(), plain.clone()]);
    assert_eq!(versions(&app, &done), ["Easy", "Hard"]);
    assert_eq!([&done, &half, &plain].map(|f| state(&app, f)), [MapState::Done, MapState::Unfinished, MapState::NoHitsounds]);
    let progress = &app.mapset_peek(&half).unwrap().progress;
    assert_eq!((progress.last_hitsound_ms, progress.moments_left), (Some(12_000.0), 18));
    let broken = app.mapset_peek(&plain).unwrap().rows.iter().find(|r| r.version == "Broken").unwrap().clone();
    assert!(matches!(broken.status, RowStatus::Unreadable { .. }), "{:?}", broken.status);
    assert_eq!([&done, &half, &plain].map(|f| snapshot(f)).to_vec(), before, "the mapsets are untouched");
    assert!(app.document().is_none(), "nothing was opened");
}

/// Review of PR 333: a number on the timing line made plain hits count, and a hitsound difficulty
/// that could not be read counted as none.
#[test]
fn plain_hits_with_a_numbered_timing_line_and_an_empty_hitsound_file() {
    let scratch = Scratch::new("peek-numbered");
    let [plain, half, empty] = ["Plain", "Half", "Empty"].map(|name| mapset(&scratch, name, &[]));
    write_numbered(&plain, "Hard", 100, 0, 2);
    write_numbered(&half, "Hard", 100, 50, 2);
    write_diff(&empty, "Hard", 30, 0);
    std::fs::write(empty.join("A - S (m) [Hitsounds].osu"), b"").unwrap();
    let mut app = app(&scratch);
    let sets = [plain, half, empty];
    read_all(&mut app, &sets);
    assert_eq!(sets.each_ref().map(|s| state(&app, s)), [MapState::NoHitsounds, MapState::Unfinished, MapState::Unknown]);
}

#[test]
fn a_check_that_finds_nothing_new_changes_nothing() {
    let scratch = Scratch::new("peek-same");
    let set = mapset(&scratch, "Set", &[("Easy", 10, 0), ("Hard", 30, 30)]);
    let mut app = app(&scratch);
    read_all(&mut app, std::slice::from_ref(&set));
    let before = (app.editor_view.view_revision, peek_revision(&app, &set));
    app.recheck_mapset_peeks();
    app.show_mapset_peeks(std::slice::from_ref(&set));
    until(&mut app, "the second check", |a| !a.mapset_peeks_in_flight());
    assert_eq!((app.editor_view.view_revision, peek_revision(&app, &set)), before);
    // A difficulty that is gone does change it.
    std::fs::remove_file(set.join("A - S (m) [Easy].osu")).unwrap();
    app.recheck_mapset_peeks();
    app.show_mapset_peeks(std::slice::from_ref(&set));
    until(&mut app, "the third check", |a| !a.mapset_peeks_in_flight());
    assert_eq!(versions(&app, &set), ["Hard"]);
    assert!(app.editor_view.view_revision > before.0 && peek_revision(&app, &set) > before.1);
}

#[test]
fn rows_arrive_one_by_one_and_the_window_never_waits() {
    let scratch = Scratch::new("peek-held");
    let set = mapset(&scratch, "Set", &[("Easy", 10, 10), ("Hard", 30, 0), ("Normal", 20, 0)]);
    let mut app = app(&scratch);
    app.jobs.async_jobs.mapset_peek.hold.store(true, SeqCst);
    app.show_mapset_peeks(std::slice::from_ref(&set)); // Returns while the worker is held.
    until(&mut app, "the first row", |a| a.mapset_peek(&set).is_some_and(|p| p.rows.len() == 1));
    for _ in 0..20 {
        app.show_mapset_peeks(std::slice::from_ref(&set));
        std::thread::sleep(Duration::from_millis(1));
    }
    let peek = app.mapset_peek(&set).unwrap();
    assert_eq!((peek.rows.len(), peek.progress.state), (1, MapState::Checking), "one difficulty is not the whole mapset");
    assert!(app.mapset_peeks_in_flight() && app.has_active_background_jobs());
    let (view, peeked) = (app.editor_view.view_revision, peek_revision(&app, &set));
    app.jobs.async_jobs.mapset_peek.hold.store(false, SeqCst);
    until(&mut app, "the rest", |a| !a.mapset_peeks_in_flight());
    assert_eq!(state(&app, &set), MapState::Unfinished);
    assert!(app.editor_view.view_revision > view && peek_revision(&app, &set) > peeked);
}

#[test]
fn a_difficulty_that_cannot_be_read_is_no_change_either() {
    let scratch = Scratch::new("peek-same-broken");
    let set = mapset(&scratch, "Set", &[("Hard", 30, 30)]);
    std::fs::write(set.join("Broken.osu"), b"").unwrap();
    let mut app = app(&scratch);
    read_all(&mut app, std::slice::from_ref(&set));
    assert_eq!(app.mapset_peek(&set).unwrap().rows.len(), 2);
    let before = (app.editor_view.view_revision, peek_revision(&app, &set));
    app.recheck_mapset_peeks();
    app.show_mapset_peeks(std::slice::from_ref(&set));
    until(&mut app, "the second check", |a| !a.mapset_peeks_in_flight());
    assert_eq!((app.editor_view.view_revision, peek_revision(&app, &set)), before);
}

fn peek_revision(app: &Application, folder: &Path) -> u64 {
    app.mapset_peek(folder).unwrap().revision
}

#[test]
fn coming_back_into_view_reads_only_what_changed() {
    let scratch = Scratch::new("peek-again");
    let set = mapset(&scratch, "Set", &[("Easy", 10, 0), ("Hard", 30, 0), ("Old", 5, 0)]);
    let mut app = app(&scratch);
    read_all(&mut app, std::slice::from_ref(&set));
    assert_eq!(state(&app, &set), MapState::NoHitsounds);
    let (easy, hard) = (revision(&app, &set, "Easy"), revision(&app, &set, "Hard"));
    // Saving over a difficulty leaves the folder's own date alone, so each file is looked at.
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&set, "Hard", 30, 30);
    write_diff(&set, "New", 20, 0);
    std::fs::remove_file(set.join("A - S (m) [Old].osu")).unwrap();
    app.show_mapset_peeks(std::slice::from_ref(&set));
    assert!(!app.mapset_peeks_in_flight(), "still on screen: not checked every frame");
    app.show_mapset_peeks(&[]);
    app.show_mapset_peeks(std::slice::from_ref(&set));
    assert_eq!(state(&app, &set), MapState::NoHitsounds, "the last answer stays while it is checked again");
    until(&mut app, "the second check", |a| !a.mapset_peeks_in_flight());
    assert_eq!(versions(&app, &set), ["Easy", "Hard", "New"]);
    assert_eq!(state(&app, &set), MapState::Done);
    assert_eq!(revision(&app, &set, "Easy"), easy, "an unchanged file is not read again");
    assert!(revision(&app, &set, "Hard") > hard);
}

#[test]
fn a_mapset_that_scrolls_away_is_dropped_and_read_when_it_is_back() {
    let scratch = Scratch::new("peek-scroll");
    let sets: Vec<PathBuf> = (0..5).map(|i| mapset(&scratch, &format!("Set {i}"), &[("Easy", 10, 0), ("Hard", 30, 30)])).collect();
    let mut app = app(&scratch);
    app.jobs.async_jobs.mapset_peek.hold.store(true, SeqCst);
    app.show_mapset_peeks(&sets[..4]);
    until(&mut app, "two running checks", |a| sets[..2].iter().all(|s| a.mapset_peek(s).unwrap().rows.len() == 1));
    app.show_mapset_peeks(&sets[4..]);
    app.jobs.async_jobs.mapset_peek.hold.store(false, SeqCst);
    until(&mut app, "the set on screen", |a| !a.mapset_peeks_in_flight());
    assert_eq!(state(&app, &sets[4]), MapState::Done);
    for set in &sets[..4] {
        assert_eq!(state(&app, set), MapState::Checking, "{}", set.display());
    }
    assert!(sets[2..4].iter().all(|s| app.mapset_peek(s).unwrap().rows.is_empty()), "a waiting check never starts");
    read_all(&mut app, &sets);
    assert!(sets.iter().all(|s| state(&app, s) == MapState::Done));
}

#[test]
fn one_folder_has_one_peek_whatever_its_spelling() {
    let scratch = Scratch::new("peek-spelling");
    let set = mapset(&scratch, "Set", &[("Hard", 30, 30)]);
    let canonical = set.canonicalize().unwrap(); // `\\?\...` on Windows
    let mut spellings = vec![set.clone(), canonical.clone()];
    if cfg!(windows) {
        spellings.push(PathBuf::from(set.to_string_lossy().to_uppercase()));
        spellings.push(PathBuf::from(set.to_string_lossy().replace('\\', "/")));
    }
    let mut app = app(&scratch);
    read_all(&mut app, &spellings);
    assert_eq!(app.jobs.async_jobs.mapset_peek.entries.len(), 1);
    for spelling in &spellings {
        assert_eq!(state(&app, spelling), MapState::Done, "{}", spelling.display());
        assert_eq!(app.mapset_peek(spelling).unwrap().rows.len(), 1);
    }
}

#[test]
fn a_mapset_with_250_difficulties() {
    let scratch = Scratch::new("peek-many");
    let set = mapset(&scratch, "Set", &[]);
    for i in 0..250 {
        write_diff(&set, &format!("Diff {i:03}"), 10, 10);
    }
    let mut app = app(&scratch);
    read_all(&mut app, std::slice::from_ref(&set));
    assert_eq!(app.mapset_peek(&set).unwrap().rows.len(), 250);
    assert_eq!(state(&app, &set), MapState::Done);
}

#[test]
fn old_mapsets_are_forgotten_but_never_one_on_screen() {
    let scratch = Scratch::new("peek-memory");
    // Missing folders are enough: they are checked, and hold nothing.
    let folders: Vec<PathBuf> = (0..KEPT + 40).map(|i| scratch.path(&format!("Songs/{i}"))).collect();
    let mut app = app(&scratch);
    for screen in folders.chunks(20) {
        read_all(&mut app, screen);
    }
    assert_eq!(app.jobs.async_jobs.mapset_peek.entries.len(), KEPT);
    assert!(app.mapset_peek(&folders[0]).is_none(), "the oldest went");
    assert!(app.mapset_peek(folders.last().unwrap()).is_some());
    assert_eq!(state(&app, folders.last().unwrap()), MapState::Unknown, "a missing folder is no answer");
    read_all(&mut app, &folders);
    assert!(folders.iter().all(|f| app.mapset_peek(f).is_some()), "everything on screen stays");
}

#[test]
fn a_crash_in_the_reader_ends_the_check_and_the_next_one_works() {
    let scratch = Scratch::new("peek-crash");
    let sets: Vec<PathBuf> = (0..4).map(|i| mapset(&scratch, &format!("Set {i}"), &[("Hard", 30, 30)])).collect();
    let mut app = app(&scratch);
    app.jobs.async_jobs.mapset_peek.crash.store(true, SeqCst);
    read_all(&mut app, &sets);
    let states: Vec<MapState> = sets.iter().map(|s| state(&app, s)).collect();
    assert_eq!(states.iter().filter(|s| **s == MapState::Unknown).count(), 1, "{states:?}");
    assert_eq!(states.iter().filter(|s| **s == MapState::Done).count(), 3, "{states:?}");
    app.recheck_mapset_peeks();
    until(&mut app, "the next check", |a| !a.mapset_peeks_in_flight());
    assert!(sets.iter().all(|s| state(&app, s) == MapState::Done));
}

#[test]
fn a_save_checks_the_mapsets_on_screen_again() {
    let scratch = Scratch::new("peek-save");
    let set = mapset(&scratch, "Set", &[("Hard", 30, 0)]);
    let mut app = app(&scratch);
    app.open_now(OpenSource::Map(set.join("A - S (m) [Hard].osu")));
    until(&mut app, "the open", |a| !a.jobs.busy);
    read_all(&mut app, std::slice::from_ref(&set));
    let volume = |app: &Application| app.mapset_peek(&set).unwrap().rows[0].hits[0].1;
    assert_eq!(volume(&app), 100);
    let history = &mut app.doc_session.document.as_mut().unwrap().composer.history;
    let edit = history.apply("Volume", true, |hits| {
        hits.set_volume(dawsu_hitsounding::MomentId(0), 40);
        Ok::<_, ()>(())
    });
    edit.unwrap();
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(volume(&app), 100, "a peek shows the saved file");
    app.save();
    until(&mut app, "the save and the check after it", |a| !a.jobs.busy && !a.mapset_peeks_in_flight());
    assert_eq!(volume(&app), 40, "{:?}", app.shell.error);
}

/// Review of PR 333: these two write difficulties without a `JobResult`.
#[test]
fn shared_base_and_keysound_jobs_check_the_mapsets_on_screen_again() {
    let scratch = Scratch::new("peek-other-jobs");
    let set = mapset(&scratch, "Set", &[("Hard", 30, 0)]);
    let mut app = app(&scratch);
    read_all(&mut app, std::slice::from_ref(&set));
    assert_eq!(state(&app, &set), MapState::NoHitsounds);

    std::thread::sleep(Duration::from_millis(40));
    let written = write_diff(&set, "Hard", 30, 20);
    let (tx, rx) = mpsc::channel();
    app.jobs.async_jobs.shared_base_apply_all = Some(rx);
    let output = crate::base_layer::SharedBaseApplyAllJobOutput {
        doc_generation: 0,
        base_path: set.join("base.json"),
        started_base_revision: 0,
        updated_sibling_stamps: vec![written],
        pending_overrides_to_merge: BTreeMap::new(),
        outcome: Err("only the check matters here".into()),
    };
    assert!(tx.send(output).is_ok());
    until(&mut app, "the check after Shared Base", |a| state(a, &set) == MapState::Unfinished);

    until(&mut app, "the end of it", |a| !a.mapset_peeks_in_flight());
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&set, "Hard", 30, 30);
    let (tx, rx) = mpsc::channel();
    app.jobs.async_jobs.keysounds_bounce = Some(rx);
    assert!(tx.send(Err("only the check matters here".into())).is_ok());
    until(&mut app, "the check after keysounds", |a| state(a, &set) == MapState::Done);

    // The Shared Base worker crashed halfway: some difficulties can be written.
    until(&mut app, "the end of that", |a| !a.mapset_peeks_in_flight());
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&set, "Hard", 30, 0);
    let (tx, rx) = mpsc::channel();
    app.jobs.async_jobs.shared_base_apply_all = Some(rx);
    drop(tx);
    until(&mut app, "the check after a crash", |a| state(a, &set) == MapState::NoHitsounds);
}
