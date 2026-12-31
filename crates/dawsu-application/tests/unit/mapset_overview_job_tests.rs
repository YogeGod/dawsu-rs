use super::*;
use crate::tests::poll_until;
use crate::{OpenSource, Preferences};
use dawsu_test_support::Scratch;
use dawsu_test_support::osu_db::{DbMap, osu_db};
use std::sync::atomic::Ordering::SeqCst;

fn map(version: &str, times: &[u32]) -> String {
    let objects: String = times.iter().map(|t| format!("256,192,{t},1,0,0:0:0:0:\n")).collect();
    format!(
        "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:{version}\nCreator:m\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n{objects}"
    )
}

fn write_diff(folder: &Path, version: &str, times: &[u32]) -> PathBuf {
    let path = folder.join(format!("Artist - Song (m) [{version}].osu"));
    std::fs::write(&path, map(version, times)).unwrap();
    path
}

/// Polls until no job runs and no refresh is pending.
fn settle(app: &mut Application) {
    poll_until(app, "the overview to settle", |a| {
        let st = &a.jobs.async_jobs.mapset_overview;
        st.job.is_none() && !st.rerun_requested && st.seen_open == a.doc_session.document.as_ref().map(|d| d.path.clone())
    });
}

fn open(app: &mut Application, path: &Path) {
    app.open_now(OpenSource::Map(path.to_path_buf()));
    poll_until(app, "the open", |a| !a.jobs.busy);
}

fn row(app: &Application, version: &str) -> DiffSummary {
    app.mapset_overview().rows.iter().find(|r| r.version == version).cloned().unwrap_or_else(|| panic!("no row {version}"))
}

fn order(app: &Application) -> Vec<String> {
    app.mapset_overview().rows.iter().map(|r| r.version.clone()).collect()
}

fn trigger(app: &mut Application) {
    app.jobs.async_jobs.mapset_overview.rerun_requested = true;
}

/// Holds every job after it read its rows; `held` counts the jobs that got there.
fn hold(app: &mut Application) {
    app.jobs.async_jobs.mapset_overview.permits.store(0, SeqCst);
    app.jobs.async_jobs.mapset_overview.held.store(0, SeqCst);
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

/// A mapset in `Songs/Set` with `diffs` (version, hit times); the first one is opened and the
/// panel is visible.
fn set(name: &str, diffs: &[(&str, &[u32])]) -> Set {
    let scratch = Scratch::new(name);
    let folder = scratch.path("Songs/Set");
    std::fs::create_dir_all(&folder).unwrap();
    let paths: Vec<PathBuf> = diffs.iter().map(|(v, t)| write_diff(&folder, v, t)).collect();
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    open(&mut app, &paths[0]);
    app.request_mapset_overview(true, None);
    settle(&mut app);
    Set { scratch, folder, app }
}

/// R-OVX-REGIONS: each hit carries its lane slots, and a row's lane count is the editor's
/// lane count (the scene rows with hits, as the Objects overview strip counts them).
#[test]
fn hits_carry_lane_slots_and_the_lane_count_matches_the_editor() {
    // Normal, whistle, finish, clap: four lanes, each first heard at its own time.
    let objects: String = [(1000, 0), (1500, 2), (2000, 4), (2500, 8), (3000, 2)].iter().map(|(t, h)| format!("256,192,{t},1,{h},0:0:0:0:\n")).collect();
    let text = map("Hard", &[]) + &objects;
    let scratch = Scratch::new("overview-lanes");
    let folder = scratch.path("Songs/Set");
    std::fs::create_dir_all(&folder).unwrap();
    let hard = folder.join("Artist - Song (m) [Hard].osu");
    std::fs::write(&hard, &text).unwrap();
    std::fs::write(folder.join("Artist - Song (m) [Easy].osu"), text.replace("Version:Hard", "Version:Easy")).unwrap();
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    open(&mut app, &hard);
    app.request_mapset_overview(true, None);
    settle(&mut app);
    let scene = crate::view::snapshot_scene(&app, true).unwrap();
    let mut editor_rows: Vec<usize> = Vec::new();
    for (_, _, hits) in scene.moments.hits_by_time() {
        for hit in hits {
            if !editor_rows.contains(&hit.row) {
                editor_rows.push(hit.row);
            }
        }
    }
    assert_eq!(editor_rows.len(), 4, "the fixture has four lanes with hits");
    for version in ["Hard", "Easy"] {
        let row = row(&app, version);
        assert_eq!(lane_count(&row.hits), editor_rows.len(), "{version}: lane count");
        let mut hits = row.hits.clone();
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let masks: Vec<u64> = hits.iter().map(|h| h.2).collect();
        // Slot 0 (hitnormal) on every hit; whistle is slot 1, finish 2, clap 3.
        assert_eq!(masks, vec![0b0001, 0b0011, 0b0101, 0b1001, 0b0011], "{version}: lane slots");
    }
}

/// Each lane's sound names the editor lane its hits are on.
#[test]
fn a_lane_sound_finds_the_editors_lane() {
    let scratch = Scratch::new("overview-lane-sounds");
    let folder = scratch.path("Songs/Set");
    std::fs::create_dir_all(&folder).unwrap();
    let objects = "256,192,1000,1,8,0:0:0:0:\n256,192,2000,1,2,2:3:0:0:\n256,192,3000,1,4,0:0:3:0:\n256,192,4000,1,0,0:0:0:70:kick.wav\n";
    let hard = folder.join("Artist - Song (m) [Hard].osu");
    std::fs::write(&hard, map("Hard", &[]) + objects).unwrap();
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    open(&mut app, &hard);
    app.request_mapset_overview(true, None);
    settle(&mut app);
    let row = row(&app, "Hard");
    let scene = crate::view::snapshot_scene(&app, true).unwrap();
    assert!(row.sounds.lanes.len() >= 7, "{:?}", row.sounds.lanes);
    for (time, _, hits) in scene.moments.hits_by_time() {
        let overview = row.hits.iter().find(|h| h.0 == time).unwrap();
        let mut keys: Vec<String> = overview.lanes().map(|slot| crate::presentation::scene_lane_key(&row.sounds.lanes[slot])).collect();
        let mut editor: Vec<String> = hits.map(|hit| scene.lanes[hit.row].source_key.clone()).collect();
        keys.sort();
        editor.sort();
        assert_eq!(keys, editor, "at {time} ms");
    }
}

#[test]
fn hidden_panel_runs_no_job() {
    let scratch = Scratch::new("overview-hidden");
    let folder = scratch.path("Set");
    std::fs::create_dir_all(&folder).unwrap();
    let hard = write_diff(&folder, "Hard", &[1000]);
    write_diff(&folder, "Easy", &[1000]);
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    open(&mut app, &hard);
    for _ in 0..20 {
        app.request_mapset_overview(false, None);
        app.poll();
        assert!(!app.mapset_overview_in_flight());
    }
    assert!(app.mapset_overview().rows.iter().all(|r| r.source == RowSource::Memory));
    app.request_mapset_overview(true, None);
    settle(&mut app);
    assert_eq!(row(&app, "Easy").source, RowSource::Disk, "showing the panel runs the pending refresh");
}

#[test]
fn job_reuses_unchanged_rows() {
    let mut s = set("overview-reuse", &[("Hard", &[1000]), ("Easy", &[1000]), ("Normal", &[1000, 2000])]);
    let before = (row(&s.app, "Easy"), row(&s.app, "Normal"));
    assert_eq!(before.0.source, RowSource::Disk);
    assert_eq!(row(&s.app, "Hard").source, RowSource::Memory);
    trigger(&mut s.app);
    settle(&mut s.app);
    assert_eq!((row(&s.app, "Easy"), row(&s.app, "Normal")), before);
}

#[test]
fn external_edit_of_sibling_refreshes_only_its_row() {
    let mut s = set("overview-external", &[("Hard", &[1000]), ("Easy", &[1000]), ("Normal", &[1000])]);
    let (easy, normal) = (row(&s.app, "Easy"), row(&s.app, "Normal"));
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&s.folder, "Easy", &[1000, 2000]);
    s.app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
    poll_until(&mut s.app, "the edited sibling", |a| row(a, "Easy").hits.len() == 2);
    settle(&mut s.app);
    assert!(row(&s.app, "Easy").revision > easy.revision);
    assert_eq!(row(&s.app, "Normal"), normal);
}

#[test]
fn unreadable_diff_gives_problem_row() {
    let scratch = Scratch::new("overview-unreadable");
    let folder = scratch.path("Set");
    std::fs::create_dir_all(&folder).unwrap();
    let hard = write_diff(&folder, "Hard", &[1000]);
    std::fs::write(folder.join("Broken.osu"), b"not a map").unwrap();
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    open(&mut app, &hard);
    app.request_mapset_overview(true, None);
    settle(&mut app);
    let broken = row(&app, "Broken");
    assert!(matches!(broken.status, RowStatus::Unreadable { .. }), "{:?}", broken.status);
    assert_eq!(order(&app).last().map(String::as_str), Some("Broken"), "problem rows sort last");
}

#[test]
fn transient_read_failure_keeps_previous_row() {
    let mut s = set("overview-transient", &[("Hard", &[1000]), ("Easy", &[1000])]);
    let good = row(&s.app, "Easy");
    std::thread::sleep(Duration::from_millis(40));
    std::fs::write(s.folder.join("Artist - Song (m) [Easy].osu"), b"half-written garbage").unwrap();
    trigger(&mut s.app);
    settle(&mut s.app);
    let easy = row(&s.app, "Easy");
    assert!(easy.stale);
    assert_eq!((easy.status, easy.hits, easy.stamp), (RowStatus::Ready, good.hits.clone(), good.stamp));
    // The next good read replaces it.
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&s.folder, "Easy", &[1000, 2000]);
    trigger(&mut s.app);
    settle(&mut s.app);
    let easy = row(&s.app, "Easy");
    assert!(!easy.stale);
    assert_eq!(easy.hits.len(), 2);
}

#[test]
fn stale_job_is_dropped_when_another_map_opens() {
    let mut s = set("overview-stale-job", &[("Hard", &[1000]), ("Easy", &[1000])]);
    let other = s.scratch.path("Songs/Other");
    std::fs::create_dir_all(&other).unwrap();
    let insane = write_diff(&other, "Insane", &[1000]);
    write_diff(&other, "Extra", &[1000]);
    hold(&mut s.app);
    trigger(&mut s.app);
    poll_until(&mut s.app, "the held job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 1);
    open(&mut s.app, &insane);
    poll_until(&mut s.app, "the new job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 2);
    assert!(s.app.mapset_overview().folder.ends_with("Other"));
    assert_eq!(order(&s.app), ["Insane"]);
    s.app.jobs.async_jobs.mapset_overview.permits.store(usize::MAX, SeqCst);
    settle(&mut s.app);
    let mut versions = order(&s.app);
    versions.sort();
    assert_eq!(versions, ["Extra", "Insane"]);
    assert!(s.app.mapset_overview().folder.ends_with("Other"));
}

#[test]
fn trigger_during_inflight_job_reruns() {
    let mut s = set("overview-rerun", &[("Hard", &[1000]), ("Easy", &[1000])]);
    hold(&mut s.app);
    trigger(&mut s.app);
    poll_until(&mut s.app, "the held job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 1);
    // The job has read Easy already; this edit lands while it is in flight.
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&s.folder, "Easy", &[1000, 2000]);
    s.app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
    poll_until(&mut s.app, "the sibling trigger", |a| a.jobs.async_jobs.mapset_overview.rerun_requested);
    assert!(s.app.mapset_overview_in_flight());
    s.app.jobs.async_jobs.mapset_overview.permits.store(usize::MAX, SeqCst);
    settle(&mut s.app);
    assert_eq!(row(&s.app, "Easy").hits.len(), 2);
}

#[test]
fn save_does_not_drop_inflight_refresh() {
    let mut s = set("overview-save-inflight", &[("Hard", &[1000]), ("Easy", &[1000])]);
    std::thread::sleep(Duration::from_millis(40));
    write_diff(&s.folder, "Easy", &[1000, 2000]);
    hold(&mut s.app);
    trigger(&mut s.app);
    poll_until(&mut s.app, "the held job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 1);
    set_open_volume(&mut s.app, 40);
    let generation = s.app.doc_session.document_generation;
    s.app.save();
    poll_until(&mut s.app, "the save", |a| !a.jobs.busy);
    assert!(s.app.doc_session.document_generation > generation, "{:?}", s.app.shell.error);
    assert!(s.app.jobs.async_jobs.mapset_overview.rerun_requested);
    // Only the first job may publish; the rerun the save asked for stays held.
    s.app.jobs.async_jobs.mapset_overview.permits.store(1, SeqCst);
    poll_until(&mut s.app, "the rerun", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 2);
    assert_eq!(row(&s.app, "Easy").hits.len(), 2, "the in-flight result was kept");
    s.app.jobs.async_jobs.mapset_overview.permits.store(usize::MAX, SeqCst);
    settle(&mut s.app);
}

#[test]
fn worker_never_overwrites_open_row() {
    let mut s = set("overview-open-row", &[("Hard", &[1000]), ("Easy", &[1000])]);
    s.app.jobs.async_jobs.mapset_overview.debounce = Duration::ZERO;
    set_open_volume(&mut s.app, 30);
    poll_until(&mut s.app, "the open row", |a| row(a, "Hard").hits[0].1 == 30);
    trigger(&mut s.app);
    settle(&mut s.app);
    let hard = row(&s.app, "Hard");
    assert_eq!((hard.source, hard.hits[0].1), (RowSource::Memory, 30));
    assert_eq!(s.app.mapset_overview().rows.iter().filter(|r| r.version == "Hard").count(), 1);
    // A job that read Easy from disk while Hard was open must not replace Easy's open row.
    hold(&mut s.app);
    trigger(&mut s.app);
    poll_until(&mut s.app, "the held job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 1);
    s.app.request_open(s.folder.join("Artist - Song (m) [Easy].osu"));
    s.app.discard_and_open();
    poll_until(&mut s.app, "the switch", |a| !a.jobs.busy && row(a, "Easy").source == RowSource::Memory);
    s.app.jobs.async_jobs.mapset_overview.permits.store(usize::MAX, SeqCst);
    settle(&mut s.app);
    assert_eq!(row(&s.app, "Easy").source, RowSource::Memory);
    assert_eq!(s.app.mapset_overview().rows.iter().filter(|r| r.version == "Easy").count(), 1);
}

#[test]
fn discarded_edits_never_show_in_sibling_row() {
    let mut s = set("overview-discard", &[("Hard", &[1000]), ("Easy", &[1000])]);
    s.app.jobs.async_jobs.mapset_overview.debounce = Duration::ZERO;
    set_open_volume(&mut s.app, 30);
    poll_until(&mut s.app, "the open row", |a| row(a, "Hard").hits[0].1 == 30);
    let easy = s.folder.join("Artist - Song (m) [Easy].osu");
    s.app.request_open(easy);
    s.app.discard_and_open();
    poll_until(&mut s.app, "the open", |a| !a.jobs.busy);
    poll_until(&mut s.app, "the switch", |a| row(a, "Easy").source == RowSource::Memory);
    assert!(s.app.mapset_overview().rows.iter().all(|r| r.version != "Hard" || r.hits[0].1 != 30));
    settle(&mut s.app);
    let hard = row(&s.app, "Hard");
    assert_eq!((hard.source, hard.hits[0].1), (RowSource::Disk, 100));
}

#[test]
fn editing_open_diff_updates_its_row_after_debounce() {
    let mut s = set("overview-debounce", &[("Hard", &[1000]), ("Easy", &[1000])]);
    let before = row(&s.app, "Hard");
    set_open_volume(&mut s.app, 30);
    s.app.poll();
    s.app.poll();
    assert_eq!(row(&s.app, "Hard"), before, "no rebuild inside the debounce");
    std::thread::sleep(OPEN_ROW_DEBOUNCE + Duration::from_millis(50));
    s.app.poll();
    let hard = row(&s.app, "Hard");
    assert_eq!(hard.hits[0].1, 30);
    assert!(hard.revision > before.revision);
}

#[test]
fn refresh_keeps_star_order() {
    let mut s = set("overview-stars", &[("Hard", &[1000]), ("Easy", &[1000, 2000, 3000]), ("Normal", &[1000, 2000])]);
    assert_eq!(order(&s.app), ["Easy", "Normal", "Hard"], "unrated rows go by hit count");
    let stars: HashMap<PathBuf, f64> = [("Hard", 5.0), ("Normal", 3.0), ("Easy", 1.5)].into_iter().map(|(v, sr)| (row(&s.app, v).path, sr)).collect();
    s.app.set_mapset_overview_stars(stars);
    assert_eq!(order(&s.app), ["Hard", "Normal", "Easy"]);
    trigger(&mut s.app);
    settle(&mut s.app);
    assert_eq!(order(&s.app), ["Hard", "Normal", "Easy"]);
    assert_eq!(s.app.mapset_overview().stars.len(), 3);
}

#[test]
fn no_osu_db_skips_index_build() {
    let mut s = set("overview-no-osu-db", &[("Hard", &[1000]), ("Easy", &[1000])]);
    s.app.shell.preferences.songs_folder = s.scratch.path("Songs");
    let cache_root = s.scratch.path("songs-cache");
    s.app.request_mapset_overview(true, Some(SongsIndexCache::new(cache_root.clone())));
    trigger(&mut s.app);
    settle(&mut s.app);
    assert!(!cache_root.exists(), "no osu!.db: the Songs index is never built");
    assert!(s.app.mapset_overview().stars.is_empty());
}

#[test]
fn stars_from_osu_db_arrive_and_only_unseen_paths_are_looked_up() {
    let mut s = set("overview-stars-db", &[("Hard", &[1000]), ("Easy", &[1000, 2000])]);
    let maps = [("Artist - Song (m) [Hard].osu", 5.25), ("Artist - Song (m) [Easy].osu", 2.0)];
    let maps = maps.map(|(file, stars)| DbMap { folder: "Set", file, stars, ..DbMap::default() });
    std::fs::write(s.scratch.path("osu!.db"), osu_db(&maps)).unwrap();
    s.app.shell.preferences.songs_folder = s.scratch.path("Songs");
    let songs = SongsIndexCache::new(s.scratch.path("songs-cache"));
    s.app.request_mapset_overview(true, Some(songs.clone()));
    trigger(&mut s.app);
    poll_until(&mut s.app, "the star ratings", |a| a.mapset_overview().stars.len() == 2);
    settle(&mut s.app);
    let stars_of = |app: &Application, v: &str| app.mapset_overview().stars.get(&row(app, v).path).copied();
    assert_eq!((stars_of(&s.app, "Hard"), stars_of(&s.app, "Easy")), (Some(Some(5.25)), Some(Some(2.0))));
    assert_eq!(order(&s.app), ["Hard", "Easy"], "rated rows sort by star rating");
    // A known path is never looked up again: a rating set meanwhile survives the refresh,
    // and only the new difficulty is looked up (osu!.db does not list it: unrated).
    let hard = row(&s.app, "Hard").path;
    s.app.set_mapset_overview_stars(HashMap::from([(hard.clone(), 1.0)]));
    write_diff(&s.folder, "Normal", &[1000]);
    trigger(&mut s.app);
    poll_until(&mut s.app, "the new difficulty's lookup", |a| {
        a.mapset_overview().rows.iter().any(|r| r.version == "Normal" && a.mapset_overview().stars.contains_key(&r.path))
    });
    settle(&mut s.app);
    let normal = row(&s.app, "Normal").path;
    let ov = s.app.mapset_overview();
    assert_eq!((ov.stars.len(), ov.stars[&hard], ov.stars[&normal]), (3, Some(1.0), None));
}
