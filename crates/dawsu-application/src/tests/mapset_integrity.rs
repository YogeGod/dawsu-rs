//! P3-03 S3: master pick and background integrity checks in the Mapset Overview
//! (`mapset_overview/integrity.rs`). Scratch mapsets only; nothing here edits a real map.

use super::*;
use crate::mapset_overview::DiffSummary;
use crate::mapset_overview::integrity::{MasterPick, RowIntegrity, SAVE_FIRST};
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;

const CLAP: u8 = 8;

/// `objects`: `(time, hitsound bits)` circles.
fn map(version: &str, objects: &[(u32, u8)]) -> String {
    let objects: String = objects.iter().map(|(t, hs)| format!("256,192,{t},1,{hs},0:0:0:0:\n")).collect();
    format!(
        "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:{version}\nCreator:m\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n{objects}"
    )
}

fn write_diff(folder: &Path, version: &str, objects: &[(u32, u8)]) -> PathBuf {
    let path = folder.join(format!("Artist - Song (m) [{version}].osu"));
    std::fs::write(&path, map(version, objects)).unwrap();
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

fn settle(app: &mut Application) {
    poll_until(app, "the overview to settle", |a| a.overview_settled());
}

fn row(app: &Application, version: &str) -> DiffSummary {
    app.mapset_overview().rows.iter().find(|r| r.version == version).cloned().unwrap_or_else(|| panic!("no row {version}"))
}

fn integrity(app: &Application, version: &str) -> RowIntegrity {
    app.mapset_row_integrity(&row(app, version).path)
}

/// The row exists and has a report (polls may run before the rows arrive).
fn has_report(app: &Application, version: &str) -> bool {
    app.mapset_overview().rows.iter().any(|r| r.version == version && matches!(app.mapset_row_integrity(&r.path), RowIntegrity::Report(_)))
}

fn report(app: &Application, version: &str) -> Arc<dawsu_hitsounding::integrity::IntegrityReport> {
    match integrity(app, version) {
        RowIntegrity::Report(r) => r,
        other => panic!("{version}: no report: {other:?}"),
    }
}

fn not_checked(reason: &str) -> RowIntegrity {
    RowIntegrity::NotChecked(reason.into())
}

/// The child paths checked since the last call, sorted.
fn take_checked(app: &Application) -> Vec<PathBuf> {
    let mut checked = std::mem::take(&mut *app.jobs.async_jobs.mapset_overview.integrity.checked.lock().unwrap());
    checked.sort();
    checked
}

fn trigger(app: &mut Application) {
    app.overview_rerun();
}

/// Holds every job after it read its rows; `held` counts the jobs that got there.
fn hold(app: &mut Application) {
    app.jobs.async_jobs.mapset_overview.permits.store(0, SeqCst);
    app.jobs.async_jobs.mapset_overview.held.store(0, SeqCst);
}

fn release(app: &mut Application) {
    app.jobs.async_jobs.mapset_overview.permits.store(usize::MAX, SeqCst);
}

fn set_open_volume(app: &mut Application, volume: i32) {
    app.doc_session
        .document
        .as_mut()
        .unwrap()
        .composer
        .history
        .apply("Volume", true, |hits| {
            hits.set_volume(dawsu_hitsounding::MomentId(0), volume);
            Ok::<_, ()>(())
        })
        .unwrap();
}

struct Set {
    scratch: Scratch,
    folder: PathBuf,
    app: Application,
}

type Diff<'a> = (&'a str, &'a [(u32, u8)]);

/// A mapset in `Songs/Set` with `diffs`; the first one is opened and the panel is visible.
fn set(name: &str, diffs: &[Diff]) -> Set {
    let scratch = Scratch::new(name);
    let folder = scratch.path("Songs/Set");
    std::fs::create_dir_all(&folder).unwrap();
    let paths: Vec<PathBuf> = diffs.iter().map(|(v, o)| write_diff(&folder, v, o)).collect();
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    app.open_now(OpenSource::Map(paths[0].clone()));
    poll_until(&mut app, "the open", |a| !a.jobs.busy);
    app.request_mapset_overview(true, None);
    settle(&mut app);
    Set { scratch, folder, app }
}

const HS: &[(u32, u8)] = &[(1000, CLAP), (2000, 0), (3000, CLAP)];
const SAME: &[(u32, u8)] = &[(1000, CLAP), (2000, 0), (3000, CLAP)];
const NO_CLAPS: &[(u32, u8)] = &[(1000, 0), (2000, 0), (3000, 0)];

#[test]
fn hitsounds_diff_is_auto_master() {
    let s = set("integrity-auto-master", &[("Hitsounds", HS), ("Hard", NO_CLAPS), ("Easy", SAME)]);
    assert_eq!(s.app.mapset_master(), MasterPick::Auto(row(&s.app, "Hitsounds").path));
    assert_eq!(integrity(&s.app, "Hitsounds"), RowIntegrity::Master);
}

#[test]
fn two_hs_diffs_make_master_ambiguous_and_show_no_findings() {
    let s = set("integrity-ambiguous", &[("Hitsounds", HS), ("HS", HS), ("Hard", NO_CLAPS)]);
    let mut both = vec![row(&s.app, "Hitsounds").path, row(&s.app, "HS").path];
    both.sort();
    assert_eq!(s.app.mapset_master(), MasterPick::Ambiguous(both));
    for version in ["Hitsounds", "HS", "Hard"] {
        assert_eq!(integrity(&s.app, version), RowIntegrity::NoMaster, "{version}");
    }
    assert!(take_checked(&s.app).is_empty(), "no check runs without a master");
}

#[test]
fn no_hs_diff_means_no_master_until_picked() {
    let mut s = set("integrity-no-master", &[("Hard", HS), ("Easy", NO_CLAPS), ("Normal", SAME)]);
    assert_eq!(s.app.mapset_master(), MasterPick::None);
    assert_eq!(integrity(&s.app, "Easy"), RowIntegrity::NoMaster);
    let hard = row(&s.app, "Hard").path;
    s.app.set_mapset_master(Some(hard.clone()));
    assert_eq!(s.app.mapset_master(), MasterPick::User(hard));
    poll_until(&mut s.app, "the reports", |a| matches!(integrity(a, "Easy"), RowIntegrity::Report(_)));
    settle(&mut s.app);
    assert_eq!(integrity(&s.app, "Hard"), RowIntegrity::Master);
    assert_eq!(report(&s.app, "Easy").missing, 2, "Easy lacks the master's two claps");
    assert!(report(&s.app, "Normal").is_clean());
}

#[test]
fn object_less_hs_diff_is_not_auto_master() {
    // A named difficulty with no objects counts as a hitsound difficulty (`is_hs`) but has
    // nothing to copy from.
    let s = set("integrity-objectless", &[("Hard", HS), ("Hitsounds", &[]), ("Easy", NO_CLAPS)]);
    assert!(row(&s.app, "Hitsounds").is_hs);
    assert_eq!(s.app.mapset_master(), MasterPick::None);
}

#[test]
fn user_master_pick_survives_refresh_and_clears_on_folder_change() {
    let mut s = set("integrity-user-pick", &[("Hard", HS), ("Easy", NO_CLAPS)]);
    let hard = row(&s.app, "Hard").path;
    s.app.set_mapset_master(Some(hard.clone()));
    trigger(&mut s.app);
    settle(&mut s.app);
    assert_eq!(s.app.mapset_master(), MasterPick::User(hard.clone()), "the pick survives a refresh");
    // The same folder, another difficulty open: still the user's pick (now closed).
    s.app.request_open(row(&s.app, "Easy").path);
    poll_until(&mut s.app, "the switch", |a| !a.jobs.busy);
    settle(&mut s.app);
    assert_eq!(s.app.mapset_master(), MasterPick::User(hard));
    // Another folder: the pick goes.
    let other = s.scratch.path("Songs/Other");
    std::fs::create_dir_all(&other).unwrap();
    let insane = write_diff(&other, "Insane", HS);
    write_diff(&other, "Extra", NO_CLAPS);
    s.app.request_open(insane);
    poll_until(&mut s.app, "the open", |a| !a.jobs.busy);
    settle(&mut s.app);
    assert!(s.app.mapset_overview().folder.ends_with("Other"));
    assert_eq!(s.app.mapset_master(), MasterPick::None);
}

#[test]
fn every_child_gets_a_report_after_poll() {
    let mut s = set("integrity-every-child", &[("Hitsounds", HS), ("Hard", NO_CLAPS), ("Easy", SAME), ("Normal", &[(1000, CLAP), (2000, 0)])]);
    poll_until(&mut s.app, "the reports", |a| ["Hard", "Easy", "Normal"].iter().all(|v| matches!(integrity(a, v), RowIntegrity::Report(_))));
    assert_eq!(integrity(&s.app, "Hitsounds"), RowIntegrity::Master);
    let hard = report(&s.app, "Hard");
    assert_eq!((hard.missing, hard.discrepancies()), (2, 2), "{hard:?}");
    assert!(report(&s.app, "Easy").is_clean());
    // Normal lacks the object at 3000: the master's clap there has no object to land on.
    assert!(report(&s.app, "Normal").is_clean(), "{:?}", report(&s.app, "Normal"));
    assert_ne!(s.app.mapset_row_integrity_rev(&row(&s.app, "Hard").path), 0);
    let timing = s.app.mapset_integrity_timing().expect("the step logs its time");
    assert_eq!(timing.checked + timing.reused, 3);
    let mut checked = take_checked(&s.app);
    checked.dedup();
    assert_eq!(checked.len(), 3);
}

#[test]
fn master_memory_edit_triggers_integrity_job_after_debounce() {
    let mut s = set("integrity-master-edit", &[("Hitsounds", HS), ("Hard", NO_CLAPS), ("Easy", SAME)]);
    poll_until(&mut s.app, "the reports", |a| matches!(integrity(a, "Easy"), RowIntegrity::Report(_)));
    settle(&mut s.app);
    take_checked(&s.app);
    let rev = s.app.mapset_row_integrity_rev(&row(&s.app, "Easy").path);
    set_open_volume(&mut s.app, 30);
    s.app.poll();
    s.app.poll();
    assert!(take_checked(&s.app).is_empty(), "no check inside the debounce");
    std::thread::sleep(Duration::from_millis(350));
    poll_until(&mut s.app, "the re-check", |a| report(a, "Easy").volume_only == 1);
    settle(&mut s.app);
    let mut expected = vec![row(&s.app, "Hard").path, row(&s.app, "Easy").path];
    expected.sort();
    assert_eq!(take_checked(&s.app), expected, "every child is checked again, with no .osu write");
    assert!(s.app.mapset_row_integrity_rev(&row(&s.app, "Easy").path) > rev);
}

#[test]
fn child_rewritten_on_disk_rechecks_only_that_child() {
    let mut s = set("integrity-child-rewrite", &[("Hitsounds", HS), ("Hard", NO_CLAPS), ("Easy", SAME)]);
    poll_until(&mut s.app, "the reports", |a| matches!(integrity(a, "Easy"), RowIntegrity::Report(_)));
    settle(&mut s.app);
    take_checked(&s.app);
    let hard_rev = s.app.mapset_row_integrity_rev(&row(&s.app, "Hard").path);
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&s.folder, "Easy", NO_CLAPS);
    s.app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
    poll_until(&mut s.app, "the rewritten child", |a| report(a, "Easy").missing == 2);
    settle(&mut s.app);
    assert_eq!(take_checked(&s.app), vec![row(&s.app, "Easy").path]);
    assert_eq!(s.app.mapset_row_integrity_rev(&row(&s.app, "Hard").path), hard_rev, "an unchanged result keeps its rev");
}

#[test]
fn write_between_stat_and_read_is_not_cached_and_reruns() {
    let mut s = set("integrity-stale-read", &[("Hitsounds", HS), ("Easy", SAME)]);
    poll_until(&mut s.app, "the reports", |a| matches!(integrity(a, "Easy"), RowIntegrity::Report(_)));
    settle(&mut s.app);
    // The folder watch stays quiet: only the guard can ask for the rerun.
    s.app.doc_session.osu_watch.set_timings(Duration::from_secs(3600), Duration::from_secs(3600));
    s.app.poll();
    settle(&mut s.app);
    take_checked(&s.app);
    let folder = s.folder.clone();
    let mut fired = false;
    *s.app.jobs.async_jobs.mapset_overview.integrity.before_read.lock().unwrap() = Some(Box::new(move |path: &Path| {
        if !fired && path.to_string_lossy().contains("[Easy]") {
            fired = true;
            std::thread::sleep(Duration::from_millis(40));
            write_diff(&folder, "Easy", NO_CLAPS);
        }
    }));
    // Same content, new stamp: the next job misses the cache and reads Easy.
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&s.folder, "Easy", SAME);
    trigger(&mut s.app);
    // The first (stale) job already shows the new content: wait for the second read itself.
    poll_until(&mut s.app, "the rerun after the write", |a| a.jobs.async_jobs.mapset_overview.integrity.checked.lock().unwrap().len() >= 2);
    assert_eq!(report(&s.app, "Easy").missing, 2);
    settle(&mut s.app);
    let easy = row(&s.app, "Easy").path;
    assert_eq!(take_checked(&s.app), vec![easy.clone(), easy], "the child is read again after the write");
}

#[test]
fn dirty_open_child_is_not_checked() {
    let mut s = set("integrity-dirty-child", &[("Hard", NO_CLAPS), ("Hitsounds", HS), ("Easy", SAME)]);
    set_open_volume(&mut s.app, 30);
    assert_eq!(integrity(&s.app, "Hard"), not_checked(SAVE_FIRST));
    assert!(report(&s.app, "Easy").is_clean(), "the other rows keep their comparison");
}

#[test]
fn a_closed_master_is_compared_from_its_saved_file() {
    let s = set("integrity-closed-master", &[("Hard", NO_CLAPS), ("Hitsounds", HS), ("Easy", SAME)]);
    assert_eq!(s.app.mapset_master(), MasterPick::Auto(row(&s.app, "Hitsounds").path));
    assert!(!s.app.mapset_master_is_open());
    assert_eq!(integrity(&s.app, "Hitsounds"), RowIntegrity::Master);
    assert_eq!(report(&s.app, "Hard").missing, 2, "the open difficulty is compared too");
    assert!(report(&s.app, "Easy").is_clean());
    assert!(!s.app.mapset_integrity_stale());
    assert!(s.app.mapset_import_targets().is_empty(), "Copy needs the master open");
    let mut wanted = vec![row(&s.app, "Easy").path, row(&s.app, "Hard").path];
    wanted.sort();
    assert_eq!(take_checked(&s.app), wanted, "each child once, in the first job");
}

/// Without unsaved edits or other dawsu! data, it does not matter whether the master is open.
#[test]
fn an_open_and_a_closed_master_give_the_same_reports() {
    let diffs: &[Diff] = &[("Hitsounds", HS), ("Hard", NO_CLAPS), ("Easy", SAME), ("Normal", &[(1000, CLAP), (2000, CLAP)])];
    let mut s = set("integrity-open-or-closed", diffs);
    poll_until(&mut s.app, "the reports", |a| ["Hard", "Easy", "Normal"].iter().all(|v| has_report(a, v)));
    settle(&mut s.app);
    assert!(s.app.mapset_master_is_open());
    let open = ["Hard", "Normal"].map(|v| report(&s.app, v));
    s.app.request_open(row(&s.app, "Easy").path);
    poll_until(&mut s.app, "the switch", |a| !a.jobs.busy);
    settle(&mut s.app);
    assert!(!s.app.mapset_master_is_open() && !s.app.mapset_integrity_stale());
    assert_eq!(["Hard", "Normal"].map(|v| report(&s.app, v)), open);
    assert!(report(&s.app, "Easy").is_clean(), "the difficulty that is open now");
}

/// What dawsu! holds beside the `.osu` is only in the open document.
#[test]
fn unsaved_hits_count_only_while_the_master_is_open() {
    let mut s = set("integrity-unsaved-master", &[("Hitsounds", HS), ("Hard", SAME), ("Easy", SAME)]);
    s.app.jobs.async_jobs.mapset_overview.debounce = Duration::ZERO;
    set_open_volume(&mut s.app, 30);
    poll_until(&mut s.app, "the new volume", |a| has_report(a, "Hard") && !a.mapset_integrity_stale() && report(a, "Hard").volume_only == 1);
    let easy = row(&s.app, "Easy").path;
    s.app.open_now(OpenSource::Map(easy));
    poll_until(&mut s.app, "the switch", |a| !a.jobs.busy && !a.mapset_master_is_open());
    settle(&mut s.app);
    assert_eq!(report(&s.app, "Hard").volume_only, 0, "the saved file has the old volume");
}

#[test]
fn a_closed_master_written_again_is_compared_again() {
    let mut s = set("integrity-closed-rewrite", &[("Hard", NO_CLAPS), ("Hitsounds", HS), ("Easy", SAME)]);
    assert_eq!(report(&s.app, "Hard").missing, 2);
    take_checked(&s.app);
    trigger(&mut s.app);
    settle(&mut s.app);
    assert!(take_checked(&s.app).is_empty(), "nothing changed: the cache answers");
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&s.folder, "Hitsounds", &[(1000, CLAP), (2000, 0), (3000, 0)]);
    trigger(&mut s.app);
    settle(&mut s.app);
    assert_eq!(report(&s.app, "Hard").missing, 1);
    assert_eq!(report(&s.app, "Easy").extra, 1);
    assert_eq!(take_checked(&s.app).len(), 2);
    // A new sample file changes what the maps play: both are checked again.
    std::fs::write(s.folder.join("normal-hitclap9.wav"), b"RIFF").unwrap();
    trigger(&mut s.app);
    settle(&mut s.app);
    assert_eq!(take_checked(&s.app).len(), 2, "another folder listing");
}

#[test]
fn a_closed_master_that_cannot_be_read_says_so() {
    let mut s = set("integrity-closed-broken", &[("Hard", NO_CLAPS), ("Normal", HS), ("Easy", SAME)]);
    assert_eq!(s.app.mapset_master(), MasterPick::None);
    let taiko = map("Oni", HS).replace("Mode:0", "Mode:1");
    let path = s.folder.join("Artist - Song (m) [Oni].osu");
    std::fs::write(&path, taiko).unwrap();
    trigger(&mut s.app);
    settle(&mut s.app);
    s.app.set_mapset_master(Some(row(&s.app, "Oni").path));
    settle(&mut s.app);
    for version in ["Hard", "Normal", "Easy"] {
        assert_eq!(integrity(&s.app, version), not_checked("Only osu!standard difficulties are compared"), "{version}");
    }
    // Not a difficulty at all.
    std::fs::write(&path, "nothing osu! wrote").unwrap();
    trigger(&mut s.app);
    settle(&mut s.app);
    s.app.set_mapset_master(Some(path));
    settle(&mut s.app);
    assert_eq!(integrity(&s.app, "Hard"), not_checked("The main difficulty is not an osu! difficulty"));
    s.app.set_mapset_master(Some(row(&s.app, "Normal").path));
    settle(&mut s.app);
    assert_eq!(report(&s.app, "Hard").missing, 2, "any readable difficulty can be the main one");
}

#[test]
fn import_targets_are_the_flagged_children_of_the_open_master() {
    let mut s = set("integrity-import-targets", &[("Hitsounds", HS), ("Hard", NO_CLAPS), ("Easy", SAME)]);
    // [Normal] plays the master's sounds at 60 % instead of 100 %: volume only, badge ✓.
    std::fs::write(s.folder.join("Artist - Song (m) [Normal].osu"), map("Normal", SAME).replace("0,500,4,1,0,100,1,0", "0,500,4,1,0,60,1,0")).unwrap();
    trigger(&mut s.app);
    settle(&mut s.app);
    poll_until(&mut s.app, "the reports", |a| ["Hard", "Easy", "Normal"].iter().all(|v| has_report(a, v)));
    let normal = report(&s.app, "Normal");
    assert!(normal.is_clean() && normal.volume_only > 0, "{normal:?}");
    assert_eq!(s.app.mapset_import_targets(), vec![row(&s.app, "Hard").path], "only the flagged child; the clean ones and the master stay out");
    // The master closed: Copy has no source, so nothing is ticked.
    s.app.request_open(row(&s.app, "Easy").path);
    poll_until(&mut s.app, "the switch", |a| !a.jobs.busy);
    settle(&mut s.app);
    assert!(s.app.mapset_import_targets().is_empty());
}

/// Owner 2026-12-11: a child slider head on another index than the master's (master line index 1
/// at 50 %, child line index 0 at 60 %) no longer blocks Import. The row is a target, the real
/// Copy writes it, and the re-check finds it clean.
#[test]
fn slider_head_on_another_index_is_an_import_target_and_imports_clean() {
    let scratch = Scratch::new("integrity-slider-head-index");
    let folder = scratch.path("Songs/Set");
    std::fs::create_dir_all(&folder).unwrap();
    let diff = |version: &str, line: &str, object: &str| {
        let text = format!(
            "osu file format v14\n[General]\nMode:0\nSampleSet:Soft\n[Metadata]\nVersion:{version}\nCreator:m\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n{line}\n[HitObjects]\n{object}\n"
        );
        let path = folder.join(format!("Artist - Song (m) [{version}].osu"));
        std::fs::write(&path, text).unwrap();
        path
    };
    let master = diff("Hitsounds", "0,500,4,2,1,50,1,0", "256,192,1000,1,8,0:0:0:0:");
    diff("Hard", "0,500,4,2,0,60,1,0", "100,100,1000,2,0,L|300:100,1,200");
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    app.open_now(OpenSource::Map(master));
    poll_until(&mut app, "the open", |a| !a.jobs.busy);
    app.request_mapset_overview(true, None);
    poll_until(&mut app, "the report", |a| has_report(a, "Hard"));
    settle(&mut app);
    let hard = report(&app, "Hard");
    assert_eq!((hard.blocking, hard.blocking_slider_heads), (0, 0), "{hard:?}");
    assert!(hard.missing > 0, "the master's clap on the slider head: {hard:?}");
    let target = row(&app, "Hard").path;
    assert_eq!(app.mapset_import_targets(), vec![target.clone()]);

    app.copy_hitsounds(vec![target], dawsu_hitsounding::integrity::import_options());
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    app.apply_output_in(scratch.path("backups"));
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
    poll_until(&mut app, "the clean re-check", |a| report(a, "Hard").is_clean());
    assert!(app.mapset_import_targets().is_empty());
}

#[test]
fn editing_clean_open_child_flips_to_not_checked_without_a_job() {
    let mut s = set("integrity-flip", &[("Hard", NO_CLAPS), ("Hitsounds", HS)]);
    // The row results can arrive before the initial playback and volume workers.
    poll_until(&mut s.app, "initial overview workers", |a| !a.mapset_overview_in_flight());
    assert_eq!(report(&s.app, "Hard").missing, 2);
    take_checked(&s.app);
    s.app.jobs.async_jobs.mapset_overview.debounce = Duration::ZERO;
    hold(&mut s.app);
    set_open_volume(&mut s.app, 30);
    assert_eq!(integrity(&s.app, "Hard"), not_checked(SAVE_FIRST), "worked out when read");
    let rev = row(&s.app, "Hard").revision;
    for _ in 0..20 {
        s.app.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(row(&s.app, "Hard").revision > rev, "the open row was rebuilt");
    assert_eq!(integrity(&s.app, "Hard"), not_checked(SAVE_FIRST));
    assert!(!s.app.mapset_overview_in_flight(), "no job");
    assert_eq!(s.app.jobs.async_jobs.mapset_overview.held.load(SeqCst), 0, "no job reached its rows");
    assert!(take_checked(&s.app).is_empty(), "no check ran");
    release(&mut s.app);
}

#[test]
fn master_pick_during_job_discards_old_results() {
    let mut s = set("integrity-pick-during-job", &[("Hitsounds", HS), ("HS", NO_CLAPS), ("Hard", NO_CLAPS)]);
    assert!(matches!(s.app.mapset_master(), MasterPick::Ambiguous(_)));
    s.app.set_mapset_master(Some(row(&s.app, "Hitsounds").path));
    poll_until(&mut s.app, "the reports", |a| has_report(a, "Hard"));
    settle(&mut s.app);
    // A job for the open master finishes its checks while nothing polls...
    s.app.forget_overview_integrity();
    take_checked(&s.app);
    hold(&mut s.app);
    trigger(&mut s.app);
    poll_until(&mut s.app, "the held job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 1);
    release(&mut s.app);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut checked = Vec::new();
    while checked.len() < 2 {
        assert!(Instant::now() < deadline, "the job never checked the children");
        checked.extend(take_checked(&s.app));
        std::thread::sleep(Duration::from_millis(2));
    }
    std::thread::sleep(Duration::from_millis(50));
    // ...then the user picks the other (closed) master before its results are received.
    s.app.set_mapset_master(Some(row(&s.app, "HS").path));
    settle(&mut s.app);
    assert_eq!(report(&s.app, "Hard").missing, 0, "compared with [HS]; the old master's results were never applied");
    assert_eq!(report(&s.app, "Hitsounds").extra, 2);
    // Back to the open master: fresh results.
    s.app.set_mapset_master(Some(row(&s.app, "Hitsounds").path));
    poll_until(&mut s.app, "the reports", |a| has_report(a, "Hard"));
    assert_eq!(report(&s.app, "HS").missing, 2);
}

#[test]
fn open_row_rebuild_keeps_integrity() {
    let mut s = set("integrity-open-row-rebuild", &[("Hitsounds", HS), ("Hard", SAME)]);
    poll_until(&mut s.app, "the reports", |a| matches!(integrity(a, "Hard"), RowIntegrity::Report(_)));
    settle(&mut s.app);
    let before = report(&s.app, "Hard");
    let rev = row(&s.app, "Hitsounds").revision;
    s.app.jobs.async_jobs.mapset_overview.debounce = Duration::ZERO;
    hold(&mut s.app);
    set_open_volume(&mut s.app, 30);
    poll_until(&mut s.app, "the rebuilt open row", |a| row(a, "Hitsounds").revision > rev);
    assert_eq!(report(&s.app, "Hard"), before, "the rebuild keeps the child's result until the new one arrives");
    assert_eq!(integrity(&s.app, "Hitsounds"), RowIntegrity::Master);
    release(&mut s.app);
    poll_until(&mut s.app, "the new result", |a| report(a, "Hard").volume_only == 1);
}

#[test]
fn integrity_runs_when_all_stars_known_and_without_songs() {
    let mut s = set("integrity-stars-known", &[("Hitsounds", HS), ("Hard", NO_CLAPS)]);
    settle(&mut s.app);
    let stars: HashMap<PathBuf, f64> = [("Hitsounds", 5.0), ("Hard", 3.0)].into_iter().map(|(v, sr)| (row(&s.app, v).path, sr)).collect();
    s.app.set_mapset_overview_stars(stars);
    // Forget the results so only a new job can bring them back.
    s.app.forget_overview_integrity();
    take_checked(&s.app);
    assert_eq!(integrity(&s.app, "Hard"), RowIntegrity::Pending);
    trigger(&mut s.app);
    poll_until(&mut s.app, "the report", |a| matches!(integrity(a, "Hard"), RowIntegrity::Report(_)));
    assert_eq!(take_checked(&s.app), vec![row(&s.app, "Hard").path]);
}

#[test]
fn open_master_pending_sample_is_in_listing() {
    let mut s = set("integrity-pending-listing", &[("Hitsounds", HS), ("Hard", NO_CLAPS)]);
    poll_until(&mut s.app, "the reports", |a| matches!(integrity(a, "Hard"), RowIntegrity::Report(_)));
    settle(&mut s.app);
    take_checked(&s.app);
    let mut bytes = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
    bytes.extend(100i16.to_le_bytes());
    s.app.doc_session.document.as_mut().unwrap().pending.add("soft-hitclap7.wav", &bytes).unwrap();
    let d = s.app.doc_session.document.as_ref().unwrap();
    let listing = crate::mapset_overview::integrity::master_listing(d);
    assert!(listing.iter().any(|n| n == "soft-hitclap7.wav"), "{listing:?}");
    assert_eq!(listing, crate::output::Source::from_document(d).folder_files);
    // The listing is part of the master key: the child is checked again.
    poll_until(&mut s.app, "the re-check", |a| !take_checked(a).is_empty());
}

#[test]
fn adding_custom_sample_file_rechecks_all_children() {
    // Every object plays custom index 2: its file decides what the moments play.
    let custom = |version: &str| map(version, &[]) + "256,192,1000,1,8,0:0:2:0:\n256,192,2000,1,8,0:0:2:0:\n";
    let scratch = Scratch::new("integrity-sample-added");
    let folder = scratch.path("Songs/Set");
    std::fs::create_dir_all(&folder).unwrap();
    let master = folder.join("Artist - Song (m) [Hitsounds].osu");
    std::fs::write(&master, custom("Hitsounds")).unwrap();
    std::fs::write(folder.join("Artist - Song (m) [Hard].osu"), custom("Hard")).unwrap();
    std::fs::write(folder.join("Artist - Song (m) [Easy].osu"), custom("Easy")).unwrap();
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    app.open_now(OpenSource::Map(master));
    poll_until(&mut app, "the open", |a| !a.jobs.busy);
    app.request_mapset_overview(true, None);
    poll_until(&mut app, "the reports", |a| ["Hard", "Easy"].iter().all(|v| has_report(a, v)));
    settle(&mut app);
    take_checked(&app);
    wav(&folder.join("normal-hitclap2.wav"), 100);
    // No `.osu` write: only the folder watch (1 s scans) sees the new file.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut checked = Vec::new();
    while checked.len() < 2 {
        assert!(Instant::now() < deadline, "the new file never re-checked the children: {checked:?}");
        app.poll();
        checked.extend(take_checked(&app));
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&mut app);
    checked.extend(take_checked(&app));
    checked.sort();
    checked.dedup();
    let mut expected = vec![row(&app, "Hard").path, row(&app, "Easy").path];
    expected.sort();
    assert_eq!(checked, expected);
    assert!(app.doc_session.document.as_ref().unwrap().files.iter().any(|f| f == "normal-hitclap2.wav"));
    assert!(report(&app, "Hard").is_clean());
}

/// m2/m9: the integrity step's time on the save-pack catalyst pair, copied into a scratch folder
/// as 1 master + N children. Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn catalyst_integrity_step_timing() {
    const CHILDREN: usize = 6;
    let scratch = Scratch::new("integrity-catalyst-timing");
    let folder = scratch.path("Songs/Catalyst");
    std::fs::create_dir_all(&folder).unwrap();
    let master = folder.join("Arch Echo - Catalyst (Yoge God) [Hitsounds].osu");
    std::fs::write(&master, dawsu_test_support::save_pack_bytes("owner/catalyst-hitsound-diff.osu")).unwrap();
    let child = dawsu_test_support::save_pack_bytes("owner/catalyst-impetus-std.osu");
    for i in 0..CHILDREN {
        std::fs::write(folder.join(format!("Arch Echo - Catalyst (Yoge God) [Impetus {i}].osu")), &child).unwrap();
    }
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    app.open_now(OpenSource::Map(master));
    poll_until(&mut app, "the open", |a| !a.jobs.busy);
    app.request_mapset_overview(true, None);
    let started = Instant::now();
    poll_until(&mut app, "every child's result", |a| {
        a.mapset_overview().rows.len() == CHILDREN + 1
            && a.mapset_overview().rows.iter().all(|r| !matches!(a.mapset_row_integrity(&r.path), RowIntegrity::Pending | RowIntegrity::NoMaster))
    });
    let wall = started.elapsed().as_millis();
    let timing = app.mapset_integrity_timing().expect("timing");
    let some = app.mapset_overview().rows.iter().find_map(|r| app.mapset_row_integrity(&r.path).report().cloned());
    eprintln!(
        "catalyst integrity step: {} ms for {} children ({} checked, {} reused); first result after {wall} ms; blocking={:?} discrepancies={:?}",
        timing.ms,
        CHILDREN,
        timing.checked,
        timing.reused,
        some.as_ref().map(|r| r.blocking),
        some.as_ref().map(|r| r.discrepancies())
    );
    assert_eq!(timing.checked + timing.reused, CHILDREN);
}

/// S6: after a master edit the old reports stay shown until the new ones arrive; the overview
/// marks them out of date meanwhile (`mapset_integrity_stale`).
#[test]
fn master_edit_marks_shown_results_stale_until_the_recheck_lands() {
    let mut s = set("integrity-stale", &[("Hitsounds", HS), ("Hard", NO_CLAPS), ("Easy", SAME)]);
    assert!(!s.app.mapset_integrity_stale(), "no results yet: nothing out of date");
    poll_until(&mut s.app, "the reports", |a| matches!(integrity(a, "Easy"), RowIntegrity::Report(_)));
    settle(&mut s.app);
    assert!(!s.app.mapset_integrity_stale(), "fresh results");
    set_open_volume(&mut s.app, 30);
    s.app.poll();
    assert!(s.app.mapset_integrity_stale(), "the master changed: the shown results are out of date");
    assert!(matches!(integrity(&s.app, "Easy"), RowIntegrity::Report(_)), "the old report still shows");
    std::thread::sleep(Duration::from_millis(350));
    poll_until(&mut s.app, "the re-check", |a| report(a, "Easy").volume_only == 1);
    assert!(!s.app.mapset_integrity_stale(), "the re-check matches the master again");
}

/// Review: a non-standard difficulty and a file that is not an osu! difficulty are never compared.
#[test]
fn unsupported_and_unreadable_rows_are_not_checked() {
    let mut s = set("integrity-unsupported", &[("Hitsounds", HS), ("Hard", NO_CLAPS)]);
    std::fs::write(s.folder.join("Artist - Song (m) [Taiko].osu"), map("Taiko", HS).replace("Mode:0", "Mode:1")).unwrap();
    std::fs::write(s.folder.join("Artist - Song (m) [Junk].osu"), "not an osu file").unwrap();
    trigger(&mut s.app);
    poll_until(&mut s.app, "the reports", |a| a.mapset_overview().rows.len() == 4 && has_report(a, "Hard") && a.overview_settled());
    let reasons: Vec<RowIntegrity> = s
        .app
        .mapset_overview()
        .rows
        .iter()
        .filter(|r| !matches!(r.status, crate::mapset_overview::RowStatus::Ready))
        .map(|r| s.app.mapset_row_integrity(&r.path))
        .collect();
    assert_eq!(reasons.len(), 2, "{reasons:?}");
    assert!(reasons.iter().all(|r| matches!(r, RowIntegrity::NotChecked(_))), "{reasons:?}");
    let checked = take_checked(&s.app);
    assert!(checked.iter().all(|p| p == &row(&s.app, "Hard").path), "only [Hard] is read for a check: {checked:?}");
}

/// Review: a hidden overview runs no job, so no check; showing it again checks the changed child.
#[test]
fn no_check_runs_while_overview_hidden() {
    let mut s = set("integrity-hidden", &[("Hitsounds", HS), ("Hard", NO_CLAPS), ("Easy", SAME)]);
    poll_until(&mut s.app, "the reports", |a| has_report(a, "Easy"));
    settle(&mut s.app);
    take_checked(&s.app);
    s.app.request_mapset_overview(false, None);
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&s.folder, "Easy", NO_CLAPS);
    s.app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
    set_open_volume(&mut s.app, 30);
    for _ in 0..200 {
        s.app.request_mapset_overview(false, None);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(take_checked(&s.app).is_empty(), "no check while hidden");
    assert!(!s.app.mapset_overview_in_flight());
    s.app.request_mapset_overview(true, None);
    poll_until(&mut s.app, "the re-check", |a| report(a, "Easy").missing == 2);
}

/// Review: `integrity_rev` never repeats for a path after another folder was open, so a cache
/// keyed on `(path, integrity_rev)` (the native marker lists) never shows an old result.
#[test]
fn integrity_rev_never_repeats_after_folder_round_trip() {
    let mut s = set("integrity-rev-round-trip", &[("Hitsounds", HS), ("Hard", NO_CLAPS), ("Easy", SAME)]);
    poll_until(&mut s.app, "the reports", |a| has_report(a, "Hard") && has_report(a, "Easy"));
    settle(&mut s.app);
    let master = row(&s.app, "Hitsounds").path;
    let before = s.app.mapset_row_integrity_rev(&row(&s.app, "Hard").path);
    let other = s.scratch.path("Songs/Other");
    std::fs::create_dir_all(&other).unwrap();
    s.app.request_open(write_diff(&other, "Insane", HS));
    poll_until(&mut s.app, "the other folder", |a| !a.jobs.busy);
    settle(&mut s.app);
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&s.folder, "Hard", SAME);
    s.app.request_open(master);
    poll_until(&mut s.app, "the first folder again", |a| !a.jobs.busy);
    poll_until(&mut s.app, "the new report", |a| has_report(a, "Hard") && report(a, "Hard").is_clean());
    assert!(s.app.mapset_row_integrity_rev(&row(&s.app, "Hard").path) > before, "a new result never reuses an old integrity_rev");
}
