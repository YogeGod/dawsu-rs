//! P3-05 S5a: the reviewed "Write volume curves" path (`mapset_overview/volume_write.rs`,
//! `output/volume_plan.rs`). Copied fixtures in a scratch folder only. The write tests run with
//! `clean_redundant_greenlines` off and on.

use super::*;
use crate::mapset_overview::volume_curves::CurveLoad;
use crate::mapset_overview::volume_write::{NOTHING_TO_WRITE, ONE_WAY, SAVE_FIRST};
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope};
use dawsu_hitsounding::volume_group::CurveEdit;
use dawsu_hitsounding::volume_raster::{RasterError, rasterize};

/// Four circles and a slider; a red line at 100 % and a green line at 90 %. `redundant` adds a green line after every
/// object that repeats the values in force.
fn map(version: &str, redundant: bool) -> String {
    let extra = if redundant { "6000,-100,4,1,0,90,0,0\n" } else { "" };
    format!(
        "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:{version}\nCreator:m\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n900,-100,4,1,0,90,0,0\n{extra}[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n256,192,3000,1,0,0:0:0:0:\n256,192,4000,1,0,0:0:0:0:\n100,100,5000,2,0,L|200:100,1,140\n"
    )
}

fn diff_name(version: &str) -> String {
    format!("Artist - Song (m) [{version}].osu")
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

struct Set {
    scratch: Scratch,
    folder: PathBuf,
    paths: Vec<PathBuf>,
    app: Application,
}

impl Set {
    fn backups(&self) -> PathBuf {
        self.scratch.path("backups")
    }

    fn bytes(&self) -> Vec<Vec<u8>> {
        self.paths.iter().map(|p| std::fs::read(p).unwrap()).collect()
    }

    fn backup_count(&self) -> usize {
        backup_files(&self.backups()).len()
    }

    /// Sets the curve of `paths[i]` to `points` (`(time, volume)`, linear).
    fn curve(&mut self, i: usize, points: &[(i64, u32)]) {
        for &(time_ms, volume) in points {
            assert!(self.app.volume_curve_edit(&self.paths[i], CurveEdit::Add { time_ms, volume, curve: CurveKind::Linear }));
        }
    }

    fn clear(&mut self, i: usize) {
        let times: Vec<i64> = self.app.volume_curves().curve(&self.paths[i]).map(|c| c.points.iter().map(|p| p.time_ms).collect()).unwrap_or_default();
        for time_ms in times {
            assert!(self.app.volume_curve_edit(&self.paths[i], CurveEdit::Remove { time_ms }));
        }
        assert!(self.app.volume_curves().curve(&self.paths[i]).is_none_or(VolumeEnvelope::is_empty));
    }

    /// Plans a Write and waits for the review (or the refusal).
    fn plan(&mut self) {
        self.app.shell.error = None;
        self.app.write_volume_curves();
        wait(&mut self.app);
    }

    fn apply(&mut self) {
        let backups = self.backups();
        self.app.apply_output_in(backups);
        wait(&mut self.app);
    }

    /// Plans, checks the review, applies, and waits until the open difficulty shows the disk.
    fn write(&mut self) {
        self.plan();
        assert!(self.app.shell.error.is_none(), "{:?}", self.app.shell.error);
        assert!(self.app.save_export.output_review.is_some());
        self.apply();
        assert!(self.app.shell.error.is_none(), "{:?}", self.app.shell.error);
        self.settle();
    }

    /// Waits until the open difficulty holds the bytes on disk (the watcher reloads it).
    fn settle(&mut self) {
        let open = self.paths[0].clone();
        poll_until(&mut self.app, "the open difficulty to reload", |a| {
            !a.jobs.busy && a.doc_session.document.as_ref().is_some_and(|d| d.file.original_bytes() == std::fs::read(&open).unwrap().as_slice())
        });
    }

    fn nothing_to_write(&mut self) {
        self.plan();
        assert_eq!(self.app.shell.error.as_deref(), Some(format!("{NOTHING_TO_WRITE}.").as_str()));
        assert!(self.app.save_export.output_review.is_none());
    }
}

/// The bytes of every backup under `root` (backups sit in one folder per mapset folder).
fn backup_files(root: &Path) -> Vec<Vec<u8>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            found.extend(backup_files(&entry.path()));
        } else if kind.is_file() {
            found.push(std::fs::read(entry.path()).unwrap());
        }
    }
    found
}

/// A mapset `Songs/Set` with one difficulty per version (the first is opened), the panel shown
/// and the curves loaded.
fn set(name: &str, versions: &[&str], clean: bool, redundant: bool) -> Set {
    let scratch = Scratch::new(name);
    let folder = scratch.path("Songs/Set");
    std::fs::create_dir_all(&folder).unwrap();
    let paths: Vec<PathBuf> = versions
        .iter()
        .map(|v| {
            let path = folder.join(diff_name(v));
            std::fs::write(&path, map(v, redundant)).unwrap();
            path
        })
        .collect();
    open_set(scratch, folder, paths, clean)
}

fn open_set(scratch: Scratch, folder: PathBuf, paths: Vec<PathBuf>, clean: bool) -> Set {
    let prefs = Preferences { clean_redundant_greenlines: clean, ..Preferences::default() };
    let mut app = Application::create(prefs, false, None, None, false, scratch.path("data"));
    app.open_now(OpenSource::Map(paths[0].clone()));
    poll_until(&mut app, "the open", |a| !a.jobs.busy);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let rows = paths.len();
    poll_until(&mut app, "the curves to load", |a| {
        a.request_mapset_overview(true, None);
        a.volume_curves().load_state() == CurveLoad::Ready && a.mapset_overview().rows.len() == rows
    });
    Set { scratch, folder, paths, app }
}

/// `(x, y, time, type)` of every hit object, in file order.
fn objects(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let objects = text.split_once("[HitObjects]").map_or("", |(_, rest)| rest);
    objects.lines().filter(|l| !l.trim().is_empty()).map(|l| l.split(',').take(4).collect::<Vec<_>>().join(",")).collect()
}

#[test]
fn write_volume_curves_plans_off_the_ui_thread() {
    for clean in [false, true] {
        let mut s = set("volume-write-thread", &["A", "B"], clean, false);
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.app.write_volume_curves();
        // The call returns at once: the plan is built on the review worker and only a poll
        // delivers it.
        assert!(s.app.jobs.busy, "planning runs on a worker");
        assert!(s.app.save_export.output_review.is_none(), "no review before the worker finishes");
        wait(&mut s.app);
        assert!(s.app.save_export.output_review.is_some(), "{:?}", s.app.shell.error);
    }
}

#[test]
fn write_volume_curves_shows_review_and_writes_nothing_before_apply() {
    for clean in [false, true] {
        let mut s = set("volume-write-review", &["A", "B"], clean, false);
        let before = s.bytes();
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 70), (3000, 70)]);
        s.plan();
        let plan = s.app.save_export.output_review.as_ref().expect("a review");
        assert_eq!(plan.label, "Write volume curves");
        assert_eq!(plan.files.len(), 2);
        assert!(plan.details.iter().any(|d| d == ONE_WAY), "{:?}", plan.details);
        assert_eq!(s.bytes(), before, "nothing is written before the review is applied");
        assert_eq!(s.backup_count(), 0);
        s.apply();
        assert!(s.app.shell.error.is_none(), "{:?}", s.app.shell.error);
        let after = s.bytes();
        assert_ne!(after[0], before[0]);
        assert_ne!(after[1], before[1]);
    }
}

#[test]
fn write_makes_backups_first() {
    for clean in [false, true] {
        let mut s = set("volume-write-backups", &["A", "B"], clean, false);
        let before = s.bytes();
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 70), (3000, 70)]);
        s.write();
        let backups = backup_files(&s.backups());
        for original in &before {
            assert!(backups.contains(original), "every written difficulty has a backup of its old bytes");
        }
        // The order (backup before the target changes) is pinned by
        // `write_without_a_backup_changes_no_file`.
    }
}

#[test]
fn second_write_changes_nothing() {
    for clean in [false, true] {
        let mut s = set("volume-write-twice", &["A", "B"], clean, false);
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 70), (2000, 30), (3000, 90)]);
        s.write();
        let first = s.bytes();
        s.nothing_to_write();
        assert_eq!(s.bytes(), first, "a second Write with the same curves changes no byte");
    }
}

#[test]
fn second_write_changes_nothing_on_a_copied_save_pack_map() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/save-pack/owner/catalyst-impetus-std.osu");
    for clean in [false, true] {
        let scratch = Scratch::new("volume-write-twice-catalyst");
        let folder = scratch.path("Songs/Set");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("catalyst.osu");
        std::fs::copy(&fixture, &path).unwrap();
        let mut s = open_set(scratch, folder, vec![path], clean);
        s.curve(0, &[(4480, 30), (60_000, 80), (120_000, 40), (200_000, 100)]);
        let before = s.bytes();
        s.write();
        let first = s.bytes();
        assert_ne!(first, before);
        assert_eq!(objects(&first[0]), objects(&before[0]));
        s.nothing_to_write();
        assert_eq!(s.bytes(), first);
    }
}

#[test]
fn clearing_a_curve_and_writing_changes_nothing() {
    for clean in [false, true] {
        let mut s = set("volume-write-clear", &["A", "B"], clean, false);
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 70), (3000, 70)]);
        s.write();
        let written = s.bytes();
        // One curve cleared: the other is already written, so nothing changes.
        s.clear(0);
        s.nothing_to_write();
        assert_eq!(s.bytes(), written, "clearing a curve restores nothing (a Write is one-way)");
        s.clear(1);
        s.nothing_to_write();
        assert_eq!(s.bytes(), written);
    }
}

#[test]
fn write_with_no_changes_says_nothing_to_write() {
    for clean in [false, true] {
        let mut s = set("volume-write-nothing", &["A", "B"], clean, false);
        let before = s.bytes();
        // No curves at all.
        s.nothing_to_write();
        // A curve at the volume already in force changes no line.
        s.curve(0, &[(1000, 90), (3000, 90)]);
        s.nothing_to_write();
        assert_eq!(s.bytes(), before);
        assert_eq!(s.backup_count(), 0);
    }
}

#[test]
fn dirty_open_diff_is_refused() {
    for clean in [false, true] {
        let mut s = set("volume-write-dirty", &["A", "B"], clean, false);
        let before = s.bytes();
        s.curve(1, &[(1000, 50), (3000, 50)]);
        s.app.doc_session.document.as_mut().unwrap().composer.apply("Draw a clap", |hits| {
            hits.add_hit(dawsu_hitsounding::MomentId(0), skin(SampleSet::Soft, Hitsound::Clap));
        });
        assert!(s.app.is_dirty());
        s.app.write_volume_curves();
        assert!(!s.app.jobs.busy, "refused before planning");
        assert_eq!(s.app.shell.error.as_deref(), Some(format!("{SAVE_FIRST}.").as_str()));
        assert!(s.app.save_export.output_review.is_none());
        assert_eq!(s.bytes(), before);
    }
}

#[test]
fn failed_self_check_writes_nothing() {
    for clean in [false, true] {
        let mut s = set("volume-write-selfcheck", &["A", "B"], clean, false);
        let before = s.bytes();
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 50), (3000, 50)]);
        s.app.write_volume_curves_with(|_, _, _| Err(RasterError::SelfCheck { time_ms: Some(1000.0), detail: "test failure".into() }));
        wait(&mut s.app);
        let error = s.app.shell.error.clone().unwrap_or_default();
        assert!(error.contains("self-check failed") && error.contains("Nothing was written"), "{error}");
        assert!(s.app.save_export.output_review.is_none(), "no plan after a failed self-check");
        assert_eq!(s.bytes(), before);
        assert_eq!(s.backup_count(), 0);
    }
}

#[test]
fn write_never_adds_moves_or_removes_objects() {
    for clean in [false, true] {
        let mut s = set("volume-write-objects", &["A", "B"], clean, true);
        let before = s.bytes();
        s.curve(0, &[(1000, 20), (2000, 90), (5000, 40)]);
        s.curve(1, &[(500, 60), (6000, 60)]);
        s.write();
        for (old, new) in before.iter().zip(s.bytes()) {
            assert_ne!(old, &new);
            assert_eq!(objects(old), objects(&new), "same objects at the same times and places");
        }
    }
}

#[test]
fn volume_write_runs_pre_write_verification() {
    for clean in [false, true] {
        let mut s = set("volume-write-verify", &["A", "B"], clean, false);
        let before = s.bytes();
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 50), (3000, 50)]);
        s.plan();
        // Tamper with the reviewed plan: drop a hit object from the second file.
        let mut plan = s.app.save_export.output_review.take().expect("a review");
        let text = String::from_utf8(plan.files[1].file.to_bytes()).unwrap();
        let cut = text.replace("256,192,4000,1,0,0:0:0:0:\n", "");
        assert_ne!(cut, text);
        plan.files[1].replace_file(dawsu_osu_format::OsuFile::read(cut.into_bytes()).file);
        s.app.save_export.output_review = Some(plan);
        s.apply();
        let error = s.app.shell.error.clone().unwrap_or_default();
        assert!(error.contains("Save verification stopped before writing"), "{error}");
        assert_eq!(s.bytes(), before, "no file is written when one fails verification");
        assert_eq!(s.backup_count(), 0);
    }
}

#[test]
fn file_changed_on_disk_after_planning_is_refused() {
    for clean in [false, true] {
        let mut s = set("volume-write-changed", &["A", "B"], clean, false);
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 50), (3000, 50)]);
        s.plan();
        assert!(s.app.save_export.output_review.is_some());
        let changed = map("B", true);
        std::fs::write(&s.paths[1], &changed).unwrap();
        let before = s.bytes();
        s.apply();
        let error = s.app.shell.error.clone().unwrap_or_default();
        assert!(error.contains("changed since this review"), "{error}");
        assert_eq!(s.bytes(), before);
        assert_eq!(std::fs::read(&s.paths[1]).unwrap(), changed.as_bytes());
    }
}

#[test]
fn redundant_lines_are_counted_with_cleanup_off_and_removed_with_cleanup_on() {
    let cleanup = |bytes: &[u8]| dawsu_hitsounding::cleanup::clean_up_green_lines(&dawsu_osu_format::OsuFile::read(bytes.to_vec()).file).removed;
    // Off: the review counts the lines and the Write keeps them.
    let mut s = set("volume-write-redundant-off", &["A"], false, true);
    s.curve(0, &[(1000, 50), (3000, 50)]);
    s.plan();
    let plan = s.app.save_export.output_review.as_ref().expect("a review");
    let n = cleanup(&plan.files[0].file.to_bytes());
    assert!(n > 0);
    let expected = format!("{n} green lines no longer change any volume; turn on Clean redundant green lines to remove them on write.");
    assert!(plan.details.contains(&expected), "{:?}", plan.details);
    s.apply();
    s.settle();
    assert_eq!(cleanup(&s.bytes()[0]), n, "cleanup off keeps them");
    // On: the Write removes them and the review says so.
    let mut s = set("volume-write-redundant-on", &["A"], true, true);
    s.curve(0, &[(1000, 50), (3000, 50)]);
    s.plan();
    let plan = s.app.save_export.output_review.as_ref().expect("a review");
    assert!(plan.details.iter().any(|d| d.starts_with("Removed ") && d.contains("redundant")), "{:?}", plan.details);
    assert!(!plan.details.iter().any(|d| d.contains("no longer change any volume")));
    s.apply();
    s.settle();
    assert_eq!(cleanup(&s.bytes()[0]), 0, "cleanup on removes them");
}

#[test]
fn save_after_volume_write_with_no_edits_changes_no_byte() {
    for clean in [false, true] {
        let mut s = set("volume-write-save", &["A", "B"], clean, false);
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 70), (3000, 70)]);
        s.write();
        let written = s.bytes();
        assert!(!s.app.is_dirty(), "the open difficulty is reloaded, not dirty");
        let backups = s.backups();
        save_through_summary(&mut s.app, backups);
        assert_eq!(s.bytes(), written, "Save after a Write with no edits changes no byte");
    }
}

#[test]
fn review_lists_lines_added_and_edited_per_difficulty() {
    for clean in [false, true] {
        let mut s = set("volume-write-lines", &["A", "B"], clean, false);
        let before = s.bytes();
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 30), (2000, 80), (4000, 60)]);
        let curves = s.app.volume_curves().curves().clone();
        s.plan();
        let plan = s.app.save_export.output_review.as_ref().expect("a review");
        let disk = crate::pending::listing(&s.folder, &crate::pending::Pending::default()).unwrap();
        for (i, path) in s.paths.iter().enumerate() {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let curve = &curves[&name.to_lowercase()];
            let raster = rasterize(&dawsu_osu_format::OsuFile::read(before[i].clone()).file, curve, &disk).unwrap();
            assert!(raster.added + raster.edited_lines > 0);
            // A second apart, no sound is too close: the line names none.
            assert!(raster.too_close.is_empty());
            let line = format!(
                "{name}: {} green lines added, {} green lines edited, {} object lines changed; {} sounds before the first timing line keep their volume.",
                raster.added,
                raster.edited_lines,
                raster.edited_objects,
                raster.before_first_line.len()
            );
            assert!(plan.details.contains(&line), "missing {line:?} in {:?}", plan.details);
        }
        assert_eq!(plan.details.iter().filter(|d| *d == ONE_WAY).count(), 1);
        // The review the native app shows lists the same lines.
        let view = crate::view::snapshot_view(&s.app, false).review.expect("a review snapshot");
        let shown = serde_json::to_value(&view).unwrap();
        assert!(shown["details"].as_array().unwrap().iter().any(|d| d == ONE_WAY), "{shown}");
    }
}

/// One difficulty `A` with these timing lines and circles, its curve set to `points` (step
/// points), and the review planned. Returns the review lines.
fn plan_cluster(name: &str, timing: &[&str], circles: &[&str], points: &[(i64, u32)]) -> Vec<String> {
    let scratch = Scratch::new(name);
    let folder = scratch.path("Songs/Set");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(diff_name("A"));
    let text = map("A", false);
    let head = text.split_once("[TimingPoints]").unwrap().0;
    let objects: Vec<String> = circles.iter().map(|t| format!("256,192,{t},1,0,0:0:0:0:")).collect();
    std::fs::write(&path, format!("{head}[TimingPoints]\n{}\n[HitObjects]\n{}\n", timing.join("\n"), objects.join("\n"))).unwrap();
    let mut s = open_set(scratch, folder, vec![path.clone()], false);
    for &(time_ms, volume) in points {
        assert!(s.app.volume_curve_edit(&path, CurveEdit::Add { time_ms, volume, curve: CurveKind::Step }));
    }
    s.plan();
    assert!(s.app.shell.error.is_none(), "{:?}", s.app.shell.error);
    s.app.save_export.output_review.as_ref().expect("a review").details.clone()
}

/// A too-close cluster plays its first sound's target: the review names the sound by its time
/// and the volume it plays, and no longer says it keeps its volume (R-RV-PACK1 choice 2).
#[test]
fn review_names_too_close_sounds_that_play_the_first_sound_s_volume() {
    // The green line at 1005.4 holds millisecond 1005, the only one between the lookups 1004.2
    // and 1005, while the 1000 ms sound still reads the line before it: one cluster.
    let details = plan_cluster(
        "volume-write-cluster-plays",
        &["0,500,4,2,0,80,1,0", "1005.4,-100,4,2,0,80,0,0"],
        &["999.2", "1000"],
        &[(999, 50), (1000, 100), (1001, 100)],
    );
    let line = details.iter().find(|d| d.starts_with(&diff_name("A"))).expect("the difficulty's line");
    assert_eq!(
        line,
        &format!(
            "{}: 1 green lines added, 0 green lines edited, 0 object lines changed; 0 sounds before the first timing line keep their volume. Too close to the sound before for their own volume, these play the volume of the first sound in their group: 1000 ms (50%).",
            diff_name("A")
        )
    );
}

/// A cluster with no free millisecond keeps the volume in force: the review names that sound as
/// keeping its volume.
#[test]
fn review_names_too_close_sounds_that_keep_their_volume() {
    // A green line at 1000.3 holds millisecond 1000: the red line's own time is taken.
    let details = plan_cluster(
        "volume-write-cluster-keeps",
        &["0,500,4,2,0,80,1,0", "1000,500,4,2,0,80,1,0", "1000.3,-100,4,2,0,70,0,0"],
        &["995.1", "1500"],
        &[(0, 50), (2000, 50)],
    );
    let line = details.iter().find(|d| d.starts_with(&diff_name("A"))).expect("the difficulty's line");
    assert_eq!(
        line,
        &format!(
            "{}: 0 green lines added, 1 green lines edited, 0 object lines changed; 0 sounds before the first timing line keep their volume. Too close to the sound before for their own volume, these keep their volume: 995.1 ms.",
            diff_name("A")
        )
    );
}

/// Step 0 measurement: planning a Write over ten copied save-pack difficulties.
#[test]
fn write_volume_curves_plans_ten_copied_difficulties() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/save-pack/owner/catalyst-impetus-std.osu");
    let scratch = Scratch::new("volume-write-ten");
    let folder = scratch.path("Songs/Set");
    std::fs::create_dir_all(&folder).unwrap();
    let paths: Vec<PathBuf> = (0..10)
        .map(|i| {
            let path = folder.join(format!("catalyst-{i}.osu"));
            std::fs::copy(&fixture, &path).unwrap();
            path
        })
        .collect();
    let mut s = open_set(scratch, folder, paths, false);
    for i in 0..10 {
        s.curve(i, &[(4480, 30), (120_000, 90)]);
    }
    let start = Instant::now();
    s.app.write_volume_curves();
    for _ in 0..60_000 {
        s.app.poll();
        if !s.app.jobs.busy {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let elapsed = start.elapsed();
    eprintln!("planning a Write over 10 copied difficulties took {elapsed:?}");
    assert!(s.app.save_export.output_review.as_ref().is_some_and(|p| p.files.len() == 10), "{:?}", s.app.shell.error);
}

#[test]
fn own_volume_circle_is_written_through_verification() {
    for clean in [false, true] {
        let scratch = Scratch::new("volume-write-own");
        let folder = scratch.path("Songs/Set");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(diff_name("A"));
        let text = map("A", false).replace("256,192,2000,1,0,0:0:0:0:", "256,192,2000,1,0,0:0:0:60:");
        std::fs::write(&path, &text).unwrap();
        let mut s = open_set(scratch, folder, vec![path], clean);
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.write();
        let after = String::from_utf8(s.bytes()[0].clone()).unwrap();
        assert!(!after.contains("256,192,2000,1,0,0:0:0:60:"), "the own volume follows the curve");
        assert_eq!(objects(after.as_bytes()), objects(text.as_bytes()));
        s.nothing_to_write();
    }
}

/// Every raw line (`\n` kept, so a lost `\r` shows) outside `[TimingPoints]` and `[HitObjects]`,
/// section headers included, in file order.
fn lines_outside_timing_and_objects(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut kept = Vec::new();
    let mut skip = false;
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        let text = String::from_utf8_lossy(line);
        let trimmed = text.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            skip = trimmed == "[TimingPoints]" || trimmed == "[HitObjects]";
            kept.push(line.to_vec());
            continue;
        }
        if !skip {
            kept.push(line.to_vec());
        }
    }
    kept
}

#[test]
fn lines_outside_timing_points_and_hit_objects_are_byte_identical_after_a_write() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/save-pack/owner/catalyst-impetus-std.osu");
    for clean in [false, true] {
        let scratch = Scratch::new("volume-write-other-lines");
        let folder = scratch.path("Songs/Set");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("catalyst.osu");
        std::fs::copy(&fixture, &path).unwrap();
        let mut s = open_set(scratch, folder, vec![path], clean);
        let before = s.bytes();
        let text = String::from_utf8_lossy(&before[0]);
        for section in ["[General]", "[Editor]", "[Metadata]", "[Difficulty]", "[Events]", "[Colours]"] {
            assert!(text.contains(section), "the fixture has {section}");
        }
        assert!(text.contains("\r\n"), "the fixture has CRLF line ends");
        s.curve(0, &[(4480, 30), (60_000, 80), (120_000, 40), (200_000, 100)]);
        s.write();
        let after = s.bytes();
        assert_ne!(after[0], before[0], "the Write changed the file");
        let (old, new) = (lines_outside_timing_and_objects(&before[0]), lines_outside_timing_and_objects(&after[0]));
        assert!(old.len() > 40, "the comparison covers the other sections");
        for (i, (a, b)) in old.iter().zip(&new).enumerate() {
            assert_eq!(a, b, "line {i} outside [TimingPoints]/[HitObjects] changed");
        }
        assert_eq!(old.len(), new.len(), "no line added or removed outside [TimingPoints]/[HitObjects]");
    }
}

#[test]
fn unreadable_folder_entry_stops_planning() {
    use crate::mapset_overview::volume_write::osu_paths;
    let ok = |name: &str| Ok((PathBuf::from(name), Ok(true)));
    // A good listing keeps the `.osu` files only.
    let found = osu_paths([ok("a.osu"), ok("b.wav"), Ok((PathBuf::from("dir.osu"), Ok(false))), ok("C.OSU")]).unwrap();
    assert_eq!(found, vec![PathBuf::from("a.osu"), PathBuf::from("C.OSU")]);
    // An entry the listing cannot read stops the plan; it is never skipped.
    let error = osu_paths([ok("a.osu"), Err(std::io::Error::other("entry gone"))]).unwrap_err();
    assert!(error.contains("entry gone") && error.contains("Nothing was written"), "{error}");
    // An `.osu` entry whose type cannot be read stops it too.
    let error = osu_paths([Ok((PathBuf::from("x.osu"), Err(std::io::Error::other("no type"))))]).unwrap_err();
    assert!(error.contains("x.osu") && error.contains("no type") && error.contains("Nothing was written"), "{error}");
}

#[test]
fn failure_in_the_middle_of_a_write_restores_the_files_already_written() {
    for clean in [false, true] {
        let mut s = set("volume-write-midway", &["A", "B"], clean, false);
        let before = s.bytes();
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 70), (3000, 70)]);
        s.plan();
        let plan = s.app.save_export.output_review.take().expect("a review");
        assert_eq!(plan.files.len(), 2);
        let (paths, originals) = (s.paths.clone(), before.clone());
        let one_written = || paths.iter().zip(&originals).any(|(p, b)| std::fs::read(p).unwrap() != *b);
        // The write stops once the first difficulty is on disk, before the second.
        let error = plan.apply(&s.backups(), &one_written).unwrap_err();
        assert!(error.contains("Previous targets were restored"), "{error}");
        assert!(s.backup_count() > 0, "the first difficulty was written before the stop");
        assert_eq!(s.bytes(), before, "the difficulty already written is restored");
    }
}

#[test]
fn failure_in_the_middle_of_a_write_names_a_file_it_could_not_restore() {
    for clean in [false, true] {
        let mut s = set("volume-write-midway-kept", &["A", "B"], clean, false);
        let before = s.bytes();
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 70), (3000, 70)]);
        s.plan();
        let plan = s.app.save_export.output_review.take().expect("a review");
        let first = plan.files[0].path.clone();
        let first_index = s.paths.iter().position(|p| p.file_name() == first.file_name()).unwrap();
        let first_before = before[first_index].clone();
        let newer = b"edited by another program".to_vec();
        // Once the first difficulty is written, another program changes it; then the write stops.
        let stop = || {
            let now = std::fs::read(&first).unwrap();
            if now == first_before {
                return false;
            }
            if now != newer {
                std::fs::write(&first, &newer).unwrap();
            }
            true
        };
        let error = plan.apply(&s.backups(), &stop).unwrap_err();
        let name = dawsu_foundation::display_path(&first);
        assert!(error.contains("were kept") && error.contains(&name), "{error}");
        assert_eq!(std::fs::read(&first).unwrap(), newer, "the newer change is kept");
        let second = 1 - first_index;
        assert_eq!(s.bytes()[second], before[second], "the second difficulty was never written");
    }
}

#[test]
fn file_that_does_not_decompile_fails_verification_closed() {
    for clean in [false, true] {
        let s = set("volume-write-new-empty", &["A", "B"], clean, false);
        let before = s.bytes();
        // A volume-only plan whose file parses as taiko: it does not decompile, so the plan
        // expects an empty difficulty (`NewEmptyDiff`); the read-back decompiles as an
        // unsupported game mode, which fails that check.
        let taiko = String::from_utf8(before[1].clone()).unwrap().replace("Mode:0", "Mode:1");
        let source = crate::output::Source::from_document(s.app.document().unwrap());
        let plan = crate::output::WritePlan::volume_only(
            &source,
            vec![(s.paths[1].clone(), dawsu_osu_format::OsuFile::read(taiko.into_bytes()).file, before[1].clone())],
            Vec::new(),
        );
        let error = plan.apply(&s.backups(), &|| false).unwrap_err();
        assert!(error.contains("Save verification stopped before writing"), "{error}");
        assert!(error.contains("unsupported game mode 1"), "{error}");
        assert_eq!(s.bytes(), before);
        assert_eq!(s.backup_count(), 0);
    }
}

#[test]
fn nothing_to_write_keeps_the_not_written_lines() {
    for clean in [false, true] {
        let mut s = set("volume-write-unsupported", &["A", "B"], clean, false);
        let before = s.bytes();
        s.curve(1, &[(1000, 50), (3000, 50)]);
        s.app.shell.error = None;
        s.app.write_volume_curves_with(|_, _, _| Err(RasterError::UnsupportedMode { mode: 1 }));
        wait(&mut s.app);
        let error = s.app.shell.error.clone().unwrap_or_default();
        let line = format!("{}: not written; volume curves are not supported for game mode 1.", diff_name("B"));
        assert!(error.starts_with(&format!("{NOTHING_TO_WRITE}.")), "{error}");
        assert!(error.contains(&line), "{error}");
        assert!(s.app.save_export.output_review.is_none());
        assert_eq!(s.bytes(), before);
    }
}

#[test]
fn write_without_a_backup_changes_no_file() {
    for clean in [false, true] {
        let mut s = set("volume-write-no-backup", &["A", "B"], clean, false);
        let before = s.bytes();
        s.curve(0, &[(1000, 50), (3000, 50)]);
        s.curve(1, &[(1000, 70), (3000, 70)]);
        s.plan();
        // The backups root is a file, so no backup can be made: the backup comes first, so no
        // difficulty is written.
        std::fs::write(s.backups(), b"not a folder").unwrap();
        s.apply();
        let error = s.app.shell.error.clone().unwrap_or_default();
        assert!(error.contains("creating the backup folder failed"), "a Write without a backup fails: {error}");
        assert_eq!(s.bytes(), before, "no difficulty changes before its backup exists");
    }
}
