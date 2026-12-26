//! P3-05 S4: volume curve state, storage, undo and background persist
//! (`mapset_overview/volume_curves.rs`). Copied fixtures in a scratch folder only.

use super::*;
use crate::mapset_overview::volume_curves::{CURVE_HISTORY_CAP, CurveLoad, Curves, storage_path};
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};
use dawsu_hitsounding::volume_group::{CurveEdit, GroupMode};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering::SeqCst;

fn map(version: &str, mode: i32) -> String {
    format!(
        "osu file format v14\n[General]\nMode:{mode}\nSampleSet:Normal\n[Metadata]\nVersion:{version}\nCreator:m\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n"
    )
}

fn diff_name(version: &str) -> String {
    format!("Artist - Song (m) [{version}].osu")
}

fn write_diff(folder: &Path, version: &str, mode: i32) -> PathBuf {
    let path = folder.join(diff_name(version));
    std::fs::write(&path, map(version, mode)).unwrap();
    path
}

fn poll_until(app: &mut Application, what: &str, mut done: impl FnMut(&mut Application) -> bool) {
    for _ in 0..5000 {
        app.poll();
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for {what}");
}

fn open_map(app: &mut Application, path: &Path) {
    app.open_now(OpenSource::Map(path.to_path_buf()));
    poll_until(app, "the open", |a| !a.jobs.busy);
    app.poll(); // the overview follows the open document on the next poll
}

/// Shows the panel and waits until the curves and every row are there.
fn show_and_load(app: &mut Application, rows: usize) {
    poll_until(app, "the curves to load", |a| {
        a.request_mapset_overview(true, None);
        a.volume_curves().load_state() != CurveLoad::Loading && a.mapset_overview().rows.len() == rows
    });
}

/// Waits until every edit is on disk and no write runs.
fn settle_writes(app: &mut Application) {
    poll_until(app, "the curves write", |a| !a.volume_curves().is_dirty() && !a.volume_curves().is_writing());
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..5000 {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for {what}");
}

fn add(time_ms: i64, volume: u32) -> CurveEdit {
    CurveEdit::Add { time_ms, volume, curve: CurveKind::Linear }
}

fn points(app: &Application, version: &str) -> Vec<(i64, u32)> {
    app.volume_curves().curve(Path::new(&diff_name(version))).map(|e| e.points.iter().map(|p| (p.time_ms, p.volume)).collect()).unwrap_or_default()
}

fn file_curves(path: &Path) -> Curves {
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(value["version"], 1);
    serde_json::from_value(value["curves"].clone()).unwrap()
}

struct Set {
    scratch: Scratch,
    folder: PathBuf,
    paths: Vec<PathBuf>,
    app: Application,
}

impl Set {
    fn curves_path(&self) -> PathBuf {
        storage_path(&self.scratch.path("data").join("projects"), &self.folder)
    }

    fn path(&self, version: &str) -> PathBuf {
        self.folder.join(diff_name(version))
    }
}

/// A mapset `Songs/Set` with `diffs` (version, mode); the first is opened. `before_open` runs
/// first (to seed a curves file).
fn set_with(name: &str, diffs: &[(&str, i32)], before_open: impl FnOnce(&Path, &Path), visible: bool) -> Set {
    let scratch = Scratch::new(name);
    let folder = scratch.path("Songs/Set");
    std::fs::create_dir_all(&folder).unwrap();
    let paths: Vec<PathBuf> = diffs.iter().map(|(v, m)| write_diff(&folder, v, *m)).collect();
    before_open(&scratch.path("data").join("projects"), &folder);
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    open_map(&mut app, &paths[0]);
    if visible {
        show_and_load(&mut app, diffs.len());
    }
    Set { scratch, folder, paths, app }
}

fn set(name: &str, diffs: &[(&str, i32)]) -> Set {
    set_with(name, diffs, |_, _| {}, true)
}

const THREE: &[(&str, i32)] = &[("Hard", 0), ("Easy", 0), ("Normal", 0)];

/// Every file under `root` with its bytes.
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                stack.push(path);
            } else {
                // A file another part of the app keeps locked (a log) is compared by length.
                let bytes = std::fs::read(&path).unwrap_or_else(|_| format!("locked {}", entry.metadata().unwrap().len()).into_bytes());
                out.insert(path.clone(), bytes);
            }
        }
    }
    out
}

fn write_file(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn curves_load_once_per_folder_change_not_per_frame() {
    let mut s = set("vc-load-once", THREE);
    let gates = s.app.volume_curve_gates();
    assert_eq!(gates.loads.load(SeqCst), 1);
    for _ in 0..50 {
        s.app.request_mapset_overview(true, None);
        s.app.poll();
    }
    // Another difficulty of the same folder: no reload.
    let easy = s.path("Easy");
    open_map(&mut s.app, &easy);
    for _ in 0..50 {
        s.app.request_mapset_overview(true, None);
    }
    assert_eq!(gates.loads.load(SeqCst), 1, "same folder reads the file once");
    let other = s.scratch.path("Songs/Other");
    std::fs::create_dir_all(&other).unwrap();
    let other_map = write_diff(&other, "Hard", 0);
    open_map(&mut s.app, &other_map);
    show_and_load(&mut s.app, 1);
    for _ in 0..50 {
        s.app.request_mapset_overview(true, None);
    }
    assert_eq!(gates.loads.load(SeqCst), 2, "a folder change reads once more");
}

#[test]
fn curves_load_off_the_ui_thread() {
    let s = set("vc-load-thread", THREE);
    let threads = s.app.volume_curve_gates().threads.lock().unwrap().clone();
    let loads: Vec<_> = threads.iter().filter(|(w, _)| *w == "load").collect();
    assert_eq!(loads.len(), 1);
    assert_ne!(loads[0].1, std::thread::current().id());
}

#[test]
fn edits_refused_until_loaded() {
    let mut s = set_with("vc-refused-until-loaded", THREE, |_, _| {}, false);
    let hard = s.path("Hard");
    for _ in 0..10 {
        s.app.request_mapset_overview(false, None);
    }
    assert_eq!(s.app.volume_curves().load_state(), CurveLoad::Loading, "a hidden panel loads nothing");
    assert!(!s.app.volume_curve_edit(&hard, add(1000, 50)));
    let gates = s.app.volume_curve_gates();
    gates.load_permits.store(0, SeqCst);
    for _ in 0..20 {
        s.app.request_mapset_overview(true, None);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(s.app.volume_curves().load_state(), CurveLoad::Loading);
    assert!(!s.app.volume_curve_edit(&hard, add(1000, 50)), "refused while the load runs");
    gates.load_permits.store(usize::MAX, SeqCst);
    show_and_load(&mut s.app, 3);
    assert_eq!(s.app.volume_curves().load_state(), CurveLoad::Ready);
    assert!(s.app.volume_curve_edit(&hard, add(1000, 50)));
    assert_eq!(points(&s.app, "Hard"), vec![(1000, 50)]);
}

#[test]
fn edit_bumps_view_revision() {
    let mut s = set("vc-view-revision", THREE);
    let before = s.app.view_state_token();
    assert!(s.app.volume_curve_edit(&s.path("Hard"), add(1000, 50)));
    assert_ne!(s.app.view_state_token(), before);
    let before = s.app.view_state_token();
    assert!(s.app.volume_curve_undo());
    assert_ne!(s.app.view_state_token(), before);
}

#[test]
fn curve_edit_returns_before_persist_completes() {
    let mut s = set("vc-edit-returns", THREE);
    let gates = s.app.volume_curve_gates();
    gates.write_permits.store(0, SeqCst);
    assert!(s.app.volume_curve_edit(&s.path("Hard"), add(1000, 50)));
    assert_eq!(points(&s.app, "Hard"), vec![(1000, 50)], "memory changes at once");
    poll_until(&mut s.app, "the write to start", |a| a.volume_curve_gates().writes_held.load(SeqCst) == 1);
    assert!(s.app.volume_curves().is_writing());
    assert!(!s.curves_path().exists(), "the write is held: nothing on disk yet");
    assert_eq!(gates.writes_done.load(SeqCst), 0);
    gates.write_permits.store(usize::MAX, SeqCst);
    settle_writes(&mut s.app);
    assert_eq!(file_curves(&s.curves_path())[&diff_name("Hard").to_lowercase()].points.len(), 1);
    let writes: Vec<_> = gates.threads.lock().unwrap().iter().filter(|(w, _)| *w == "write").map(|(_, t)| *t).collect();
    assert!(!writes.is_empty() && writes.iter().all(|t| *t != std::thread::current().id()));
}

#[test]
fn edits_during_inflight_write_are_coalesced_into_one_more_write() {
    let mut s = set("vc-coalesce", THREE);
    let gates = s.app.volume_curve_gates();
    gates.write_permits.store(0, SeqCst);
    let hard = s.path("Hard");
    assert!(s.app.volume_curve_edit(&hard, add(1000, 50)));
    poll_until(&mut s.app, "the first write", |a| a.volume_curve_gates().writes_held.load(SeqCst) == 1);
    for (i, v) in [40, 30, 20].into_iter().enumerate() {
        assert!(s.app.volume_curve_edit(&hard, add(2000 + i as i64, v)));
        for _ in 0..10 {
            s.app.poll();
        }
    }
    assert_eq!(gates.writes_held.load(SeqCst), 1, "one write at a time");
    gates.write_permits.store(usize::MAX, SeqCst);
    settle_writes(&mut s.app);
    for _ in 0..20 {
        s.app.poll();
    }
    assert_eq!(gates.writes_done.load(SeqCst), 2, "three edits during the write give exactly one more write");
    let on_disk = file_curves(&s.curves_path());
    assert_eq!(&on_disk, s.app.volume_curves().curves(), "the latest snapshot wins");
    assert_eq!(on_disk[&diff_name("Hard").to_lowercase()].points.len(), 4);
}

#[test]
fn one_gesture_is_one_undo_step() {
    let mut s = set("vc-one-step", THREE);
    let hard = s.path("Hard");
    assert!(s.app.volume_curve_edit(&hard, add(1000, 50)));
    assert!(s.app.volume_curve_edit(&hard, CurveEdit::Move { from_ms: 1000, to_ms: 1500, volume: 70 }));
    assert_eq!(points(&s.app, "Hard"), vec![(1500, 70)]);
    assert!(s.app.volume_curve_undo());
    assert_eq!(points(&s.app, "Hard"), vec![(1000, 50)], "one undo reverts the whole drag");
    assert!(s.app.volume_curve_undo());
    assert!(points(&s.app, "Hard").is_empty());
    assert!(!s.app.volume_curves().can_undo());
    assert!(!s.app.volume_curve_undo());
    assert!(!s.app.volume_curve_edit(&hard, CurveEdit::Remove { time_ms: 1000 }), "an edit that changes nothing is no step");
    assert!(!s.app.volume_curves().can_undo());
}

#[test]
fn undo_redo_restore_all_grouped_rows() {
    let mut s = set("vc-undo-group", THREE);
    let (hard, easy) = (s.path("Hard"), s.path("Easy"));
    assert!(s.app.volume_curve_edit(&easy, add(1000, 40)));
    s.app.set_group_editing(Some(GroupMode::Absolute));
    assert!(s.app.volume_curve_edit(&hard, add(2000, 60)));
    let grouped = vec![(2000, 60)];
    for v in ["Hard", "Easy", "Normal"] {
        assert_eq!(points(&s.app, v), grouped, "{v}");
    }
    assert!(s.app.volume_curve_undo());
    assert_eq!(points(&s.app, "Easy"), vec![(1000, 40)]);
    assert!(points(&s.app, "Hard").is_empty() && points(&s.app, "Normal").is_empty());
    assert!(s.app.volume_curve_redo());
    for v in ["Hard", "Easy", "Normal"] {
        assert_eq!(points(&s.app, v), grouped, "{v}");
    }
    assert!(!s.app.volume_curve_redo());
    // Relative: one gesture on every row, one undo.
    s.app.set_group_editing(Some(GroupMode::Relative));
    let before = s.app.volume_curves().curves().clone();
    assert!(s.app.volume_curve_edit(&hard, add(2000, 30)));
    assert_ne!(s.app.volume_curves().curves(), &before);
    assert!(s.app.volume_curve_undo());
    assert_eq!(s.app.volume_curves().curves(), &before);
}

#[test]
fn history_is_capped_at_100() {
    let mut s = set("vc-history-cap", THREE);
    let hard = s.path("Hard");
    for i in 0..(CURVE_HISTORY_CAP as i64 + 5) {
        assert!(s.app.volume_curve_edit(&hard, add(i * 10, 50)));
    }
    let mut undos = 0;
    while s.app.volume_curve_undo() {
        undos += 1;
    }
    assert_eq!(undos, 100);
    assert_eq!(points(&s.app, "Hard").len(), 5, "the 5 oldest steps fell off the history");
}

#[test]
fn folder_change_flushes_dirty_curves() {
    let mut s = set("vc-flush", THREE);
    let gates = s.app.volume_curve_gates();
    gates.write_permits.store(0, SeqCst);
    let hard = s.path("Hard");
    assert!(s.app.volume_curve_edit(&hard, add(1000, 50)));
    poll_until(&mut s.app, "the first write", |a| a.volume_curve_gates().writes_held.load(SeqCst) == 1);
    assert!(s.app.volume_curve_edit(&hard, add(2000, 30)), "dirty while the first write runs");
    let latest = s.app.volume_curves().curves().clone();
    let path = s.curves_path();
    let other = s.scratch.path("Songs/Other");
    std::fs::create_dir_all(&other).unwrap();
    let other_map = write_diff(&other, "Hard", 0);
    open_map(&mut s.app, &other_map);
    assert!(s.app.volume_curves().curves().is_empty());
    gates.write_permits.store(usize::MAX, SeqCst);
    // The file may be mid-replace while polled: a failed read or parse just means "not yet".
    wait_for("the flush", || {
        std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|value| serde_json::from_value::<Curves>(value["curves"].clone()).ok())
            .is_some_and(|curves| curves == latest)
    });
    assert_eq!(file_curves(&path), latest, "the flushed file is version 1 with the latest curves");
    let threads = gates.threads.lock().unwrap().clone();
    let flush: Vec<_> = threads.iter().filter(|(w, _)| *w == "flush").collect();
    assert_eq!(flush.len(), 1);
    assert_ne!(flush[0].1, std::thread::current().id(), "the flush runs off the UI thread");
    // Back in the first folder, the flushed curves load.
    open_map(&mut s.app, &s.paths[0].clone());
    show_and_load(&mut s.app, 3);
    assert_eq!(s.app.volume_curves().curves(), &latest);
}

/// Closing dawsu! right after another mapset opened waits for the curves of the one before, too.
#[test]
fn closing_waits_for_the_curves_of_the_mapset_before() {
    let mut s = set("vc-close-after-switch", THREE);
    let gates = s.app.volume_curve_gates();
    gates.write_permits.store(0, SeqCst);
    let hard = s.path("Hard");
    assert!(s.app.volume_curve_edit(&hard, add(1000, 50)));
    let other = s.scratch.path("Songs/Other");
    std::fs::create_dir_all(&other).unwrap();
    let other_map = write_diff(&other, "Hard", 0);
    open_map(&mut s.app, &other_map);
    poll_until(&mut s.app, "the next load to start", |a| {
        a.request_mapset_overview(true, None);
        a.volume_curve_gates().threads.lock().unwrap().iter().filter(|(what, _)| *what == "load").count() == 2
    });
    let permits = gates.write_permits.clone();
    let disk = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        permits.store(usize::MAX, SeqCst);
    });
    s.app.save_volume_curves_now().unwrap();
    assert!(s.curves_path().exists(), "dawsu! would close before the curves are written");
    assert_eq!(file_curves(&s.curves_path()).values().map(|curve| curve.points.len()).sum::<usize>(), 1);
    disk.join().unwrap();
}

/// Closing dawsu! during a write saves what changed since that write began.
#[test]
fn closing_saves_a_point_that_is_newer_than_the_running_write() {
    let mut s = set("vc-close-during-write", THREE);
    let gates = s.app.volume_curve_gates();
    gates.write_permits.store(0, SeqCst);
    let hard = s.path("Hard");
    assert!(s.app.volume_curve_edit(&hard, add(1000, 50)));
    s.app.poll();
    assert!(s.app.volume_curves().is_writing());
    assert!(s.app.volume_curve_edit(&hard, add(2000, 40)));
    let permits = gates.write_permits.clone();
    let disk = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        permits.store(usize::MAX, SeqCst);
    });
    s.app.save_volume_curves_now().unwrap();
    assert!(!s.app.volume_curves().is_dirty());
    assert_eq!(file_curves(&s.curves_path()).values().map(|curve| curve.points.len()).sum::<usize>(), 2);
    disk.join().unwrap();
}

#[test]
fn folder_change_drops_state_and_history() {
    let mut s = set("vc-drop", THREE);
    let hard = s.path("Hard");
    assert!(s.app.volume_curve_edit(&hard, add(1000, 50)));
    s.app.set_group_editing(Some(GroupMode::Absolute));
    settle_writes(&mut s.app);
    let other = s.scratch.path("Songs/Other");
    std::fs::create_dir_all(&other).unwrap();
    let other_map = write_diff(&other, "Hard", 0);
    open_map(&mut s.app, &other_map);
    let vc = s.app.volume_curves();
    assert!(vc.curves().is_empty() && !vc.can_undo() && !vc.can_redo() && vc.group().is_none());
    assert_eq!(vc.load_state(), CurveLoad::Loading);
    open_map(&mut s.app, &s.paths[0].clone());
    show_and_load(&mut s.app, 3);
    assert_eq!(points(&s.app, "Hard"), vec![(1000, 50)]);
    assert!(!s.app.volume_curves().can_undo(), "the history does not come back");
}

#[test]
fn missing_file_gives_empty_curves() {
    let mut s = set("vc-missing", THREE);
    assert_eq!(s.app.volume_curves().load_state(), CurveLoad::Ready);
    assert!(s.app.volume_curves().curves().is_empty());
    assert!(s.app.volume_curves().status().is_none());
    for _ in 0..20 {
        s.app.poll();
    }
    assert!(!s.curves_path().exists(), "loading writes nothing");
}

#[test]
fn corrupt_file_is_kept_aside_before_first_write() {
    let corrupt = b"{ \"version\": 1, \"curves\": { not json".to_vec();
    let bytes = corrupt.clone();
    let mut s = set_with("vc-corrupt", THREE, move |projects, folder| write_file(&storage_path(projects, folder), &bytes), true);
    assert_eq!(s.app.volume_curves().load_state(), CurveLoad::Ready);
    assert!(s.app.volume_curves().curves().is_empty());
    let status = s.app.volume_curves().status().unwrap().to_string();
    assert!(status.starts_with("Volume curves file was unreadable; kept as volume-curves-"), "{status}");
    let projects = s.scratch.path("data").join("projects");
    let aside: Vec<PathBuf> = std::fs::read_dir(&projects).unwrap().map(|e| e.unwrap().path()).filter(|p| p.to_string_lossy().contains(".corrupt-")).collect();
    assert_eq!(aside.len(), 1);
    let name = aside[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(status.ends_with(&name) && name.ends_with(".json"), "{name}");
    assert_eq!(std::fs::read(&aside[0]).unwrap(), corrupt);
    assert!(!s.curves_path().exists(), "renamed before anything writes");
    assert!(s.app.volume_curve_edit(&s.path("Hard"), add(1000, 50)));
    settle_writes(&mut s.app);
    assert_eq!(file_curves(&s.curves_path()).len(), 1);
    assert_eq!(std::fs::read(&aside[0]).unwrap(), corrupt, "the kept file is never overwritten");
}

#[test]
fn newer_version_file_is_read_only_and_never_overwritten() {
    let newer = br#"{"version":2,"curves":{"artist - song (m) [hard].osu":{"points":[{"timeMs":0,"volume":50,"curve":"bezier"}]}},"extra":true}"#.to_vec();
    let bytes = newer.clone();
    let mut s = set_with("vc-newer", THREE, move |projects, folder| write_file(&storage_path(projects, folder), &bytes), true);
    assert_eq!(s.app.volume_curves().load_state(), CurveLoad::ReadOnly);
    assert_eq!(s.app.volume_curves().status(), Some("Volume curves were saved by a newer dawsu!; editing is off"));
    let hard = s.path("Hard");
    assert!(!s.app.volume_curve_edit(&hard, add(1000, 50)));
    assert!(!s.app.volume_curve_undo() && !s.app.volume_curve_redo());
    for _ in 0..20 {
        s.app.poll();
    }
    let other = s.scratch.path("Songs/Other");
    std::fs::create_dir_all(&other).unwrap();
    let other_map = write_diff(&other, "Hard", 0);
    open_map(&mut s.app, &other_map);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(std::fs::read(s.curves_path()).unwrap(), newer, "read-only never writes, not even on a flush");
    assert!(s.app.volume_curve_gates().writes_held.load(SeqCst) == 0 && s.app.volume_curve_gates().writes_done.load(SeqCst) == 0);
}

#[test]
fn loaded_points_are_normalised() {
    let file = br#"{"version":1,"curves":{"Artist - Song (m) [HARD].osu":{"points":[
        {"timeMs":3000,"volume":500},
        {"timeMs":1000,"volume":0,"curve":"step"},
        {"timeMs":2000,"volume":40},
        {"timeMs":2000,"volume":70}
    ]}}}"#
        .to_vec();
    let s = set_with("vc-normalise", THREE, move |projects, folder| write_file(&storage_path(projects, folder), &file), true);
    let env = s.app.volume_curves().curve(&s.path("Hard")).cloned().unwrap();
    assert_eq!(
        env,
        VolumeEnvelope {
            points: vec![
                VolumePoint { time_ms: 1000, volume: 6, curve: CurveKind::Step },
                VolumePoint { time_ms: 2000, volume: 70, curve: CurveKind::Linear },
                VolumePoint { time_ms: 3000, volume: 100, curve: CurveKind::Linear },
            ]
        }
    );
    assert_eq!(s.app.volume_curves().curves().keys().collect::<Vec<_>>(), vec!["artist - song (m) [hard].osu"]);
}

#[test]
fn curve_edit_never_writes_an_osu_file() {
    let mut s = set("vc-no-osu-write", THREE);
    let root = s.scratch.dir().to_path_buf();
    // The open's own background work (the original-file snapshots) finishes first. Its
    // `snapshot-meta.json` is written last, so wait for it, then for a stable tree.
    let snapshots = root.join("data/original-snapshots");
    let snapshot_done = || std::fs::read_dir(&snapshots).map(|dirs| dirs.flatten().any(|d| d.path().join("snapshot-meta.json").is_file())).unwrap_or(false);
    let mut ready = false;
    for _ in 0..200 {
        s.app.poll();
        if snapshot_done() {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(ready, "timed out waiting for the original-file snapshot");
    let mut before = tree(&root);
    let mut stable = false;
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(50));
        s.app.poll();
        let now = tree(&root);
        if now == before {
            stable = true;
            break;
        }
        before = now;
    }
    assert!(stable, "timed out waiting for the scratch tree to settle");
    let (hard, easy) = (s.path("Hard"), s.path("Easy"));
    s.app.set_group_editing(Some(GroupMode::Relative));
    assert!(s.app.volume_curve_edit(&easy, add(1000, 50)));
    assert!(s.app.volume_curve_edit(&hard, add(1000, 30)));
    assert!(s.app.volume_curve_undo());
    assert!(s.app.volume_curve_redo());
    settle_writes(&mut s.app);
    let after = tree(&root);
    let changed: Vec<&PathBuf> = after.iter().filter(|(p, b)| before.get(*p) != Some(*b)).map(|(p, _)| p).collect();
    let removed: Vec<&PathBuf> = before.keys().filter(|p| !after.contains_key(*p)).collect();
    assert_eq!(changed, vec![&s.curves_path()], "the curves file is the only file written");
    assert!(removed.is_empty(), "{removed:?}");
    for p in &s.paths {
        assert_eq!(before[p], after[p], "{p:?}");
    }
}

#[test]
fn shared_base_envelopes_are_not_read_as_levels() {
    let base = br#"{"version":1,"enabled":true,"source_difficulty":null,"moments":[],
        "volume_envelope":{"points":[{"timeMs":1000,"volume":40}]},
        "volume_envelopes_by_diff":{"artist - song (m) [hard].osu":{"points":[{"timeMs":1000,"volume":30}]}}}"#
        .to_vec();
    let bytes = base.clone();
    let mut s = set_with(
        "vc-not-base",
        THREE,
        move |projects, folder| {
            let path = crate::base_layer::storage_path(projects, &folder.join(diff_name("Hard"))).unwrap();
            write_file(&path, &bytes);
        },
        true,
    );
    assert_eq!(s.app.volume_curves().load_state(), CurveLoad::Ready);
    assert!(s.app.volume_curves().curves().is_empty(), "Shared Base envelopes are not Levels");
    assert!(s.app.volume_curve_edit(&s.path("Hard"), add(2000, 50)));
    settle_writes(&mut s.app);
    let base_path = crate::base_layer::storage_path(&s.scratch.path("data").join("projects"), &s.path("Hard")).unwrap();
    assert_ne!(base_path, s.curves_path());
    assert_eq!(std::fs::read(base_path).unwrap(), base, "the Shared Base file is untouched");
}

#[test]
fn state_survives_row_refresh() {
    let mut s = set("vc-row-refresh", THREE);
    let easy = s.path("Easy");
    assert!(s.app.volume_curve_edit(&easy, add(1000, 50)));
    let revisions: Vec<u64> = s.app.mapset_overview().rows.iter().map(|r| r.revision).collect();
    std::thread::sleep(Duration::from_millis(30));
    std::fs::write(&easy, map("Easy", 0).replace("2000,1,0", "3000,1,0")).unwrap();
    s.app.refresh_overview_rows_for_tests();
    poll_until(&mut s.app, "the row refresh", |a| {
        a.request_mapset_overview(true, None);
        a.mapset_overview().rows.iter().map(|r| r.revision).collect::<Vec<_>>() != revisions && !a.mapset_overview_in_flight()
    });
    assert_eq!(points(&s.app, "Easy"), vec![(1000, 50)]);
    assert!(s.app.volume_curve_undo(), "the history survives too");
    assert!(points(&s.app, "Easy").is_empty());
    assert!(s.app.volume_curve_redo());
    assert!(s.app.volume_curve_edit(&easy, add(2000, 60)), "editing works after the refresh");
}

#[test]
fn edit_for_unknown_or_unsupported_row_is_refused() {
    let mut s = set("vc-unsupported", &[("Hard", 0), ("Taiko", 1), ("Easy", 0)]);
    let taiko = s.path("Taiko");
    let row = s.app.mapset_overview().rows.iter().find(|r| r.version == "Taiko").cloned().unwrap();
    assert!(matches!(row.status, crate::mapset_overview::RowStatus::UnsupportedMode { mode: 1 }));
    let before = s.app.view_state_token();
    assert!(!s.app.volume_curve_edit(&taiko, add(1000, 50)), "taiko row");
    assert!(!s.app.volume_curve_edit(&s.folder.join("Nope.osu"), add(1000, 50)), "unknown row");
    assert!(!s.app.volume_curve_edit(Path::new(""), add(1000, 50)), "no file name");
    assert_eq!(s.app.view_state_token(), before);
    assert!(!s.app.volume_curves().can_undo());
    s.app.set_group_editing(Some(GroupMode::Absolute));
    assert!(s.app.volume_curve_edit(&s.path("Hard"), add(1000, 50)));
    assert!(points(&s.app, "Taiko").is_empty(), "a grouped edit skips the unsupported row");
    assert_eq!(points(&s.app, "Easy"), vec![(1000, 50)]);
}
