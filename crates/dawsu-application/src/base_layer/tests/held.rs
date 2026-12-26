//! Changes by hand while another program holds the Shared Base file.

use super::*;
use std::os::windows::fs::OpenOptionsExt;

fn map_file(scratch: &Scratch, version: &str) -> PathBuf {
    scratch.path("mapset").join(format!("Song [{version}].osu"))
}

fn base_file(scratch: &Scratch) -> PathBuf {
    storage_path(&scratch.path("appdata").join("projects"), &map_file(scratch, "Hard")).unwrap()
}

/// Another program can still read the file, but not write or replace it.
fn hold(scratch: &Scratch) -> fs::File {
    fs::OpenOptions::new().read(true).share_mode(1).open(base_file(scratch)).unwrap()
}

/// Hard is open, and its two plain circles have the times of a clap and a finish in the Shared Base.
fn hard_with_a_base(scratch: &Scratch) -> crate::Application {
    fs::create_dir_all(scratch.path("mapset")).unwrap();
    let (insane, hard) = (map_file(scratch, "Insane"), map_file(scratch, "Hard"));
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:", "256,192,2000,1,4,0:0:0:75:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();
    let mut app = app_with_temp_data(scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();
    open_map(&mut app, &hard);
    app
}

fn hard_with_a_held_base(scratch: &Scratch) -> (crate::Application, fs::File) {
    let app = hard_with_a_base(scratch);
    (app, hold(scratch))
}

/// The times on Hard that the file on the disk keeps out of Apply.
fn written_overrides(scratch: &Scratch) -> Vec<i64> {
    let layer = load_base(&base_file(scratch)).unwrap().unwrap();
    layer.overrides_by_diff.get("song [hard].osu").into_iter().flatten().copied().collect()
}

fn whistle() -> SampleIdentity {
    resolve_sample("Skin|normal-hitwhistle").unwrap()
}

fn add_whistle(app: &mut crate::Application, time_ms: f64) {
    app.doc_session.document.as_mut().unwrap().composer.add(time_ms, whistle(), 90, 5.0);
}

fn has_whistle(app: &crate::Application) -> bool {
    app.document().unwrap().composer.hitsounds().moment(MomentId(0)).has_hit(&whistle())
}

#[test]
fn a_change_by_hand_stays_when_the_base_file_was_held_for_a_while() {
    let scratch = Scratch::new("shared-base-held-change");
    let (mut app, holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    assert_eq!(written_overrides(&scratch), [1000], "noted while the file is held");
    drop(holder);
    let result = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert!(has_whistle(&app), "Apply took the whistle back: {result:?}");
    assert_eq!((result.applied_moments, result.skipped_overrides), (1, 1));
}

#[test]
fn a_change_by_hand_stays_when_the_base_file_could_not_even_be_read() {
    let scratch = Scratch::new("shared-base-held-unread");
    let mut app = hard_with_a_base(&scratch);
    let holder = fs::OpenOptions::new().read(true).share_mode(0).open(base_file(&scratch)).unwrap();
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    drop(holder);
    assert_eq!(written_overrides(&scratch), [1000]);
}

#[test]
fn apply_works_while_the_base_file_is_held_and_keeps_the_change_by_hand() {
    let scratch = Scratch::new("shared-base-held-apply");
    let (mut app, holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app, 1000.0);
    let result = app.shared_base_apply_to_current(5.0, false);
    drop(holder);
    let result = result.unwrap();
    assert!(has_whistle(&app), "Apply took the whistle back: {result:?}");
    let finish = resolve_sample("Skin|normal-hitfinish").unwrap();
    assert!(app.document().unwrap().composer.hitsounds().moment(MomentId(1)).has_hit(&finish), "Apply left the finish out: {result:?}");
}

#[test]
fn later_edits_and_undo_neither_wait_for_a_held_base_nor_forget_the_change() {
    let scratch = Scratch::new("shared-base-held-undo");
    let (mut app, holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    let started = Instant::now();
    add_whistle(&mut app, 1500.0);
    app.refresh_recovery_edit();
    app.command("undo");
    assert!(started.elapsed() < Duration::from_millis(1500), "waited for the file again: {:?}", started.elapsed());
    drop(holder);
    let result = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert!(has_whistle(&app), "Apply took the whistle back: {result:?}");
}

#[test]
fn a_change_survives_save_and_another_difficulty_while_the_base_file_is_held() {
    let scratch = Scratch::new("shared-base-held-switch");
    let (mut app, holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    save_map(&mut app);
    open_map(&mut app, &map_file(&scratch, "Insane"));
    open_map(&mut app, &map_file(&scratch, "Hard"));
    drop(holder);
    let result = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert!(has_whistle(&app), "Apply took the saved whistle back: {result:?}");
    assert_eq!(written_overrides(&scratch), [1000]);
}

#[test]
fn no_change_and_no_undo_waits_for_a_held_base() {
    let scratch = Scratch::new("shared-base-held-wait");
    let mut app = hard_with_a_base(&scratch);
    app.shared_base_apply_to_current(5.0, false).unwrap();
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    assert_eq!(written_overrides(&scratch), [1000]);

    let holder = hold(&scratch);
    let started = Instant::now();
    app.command("undo");
    let undo = started.elapsed();
    let started = Instant::now();
    add_whistle(&mut app, 1500.0);
    app.refresh_recovery_edit();
    let change = started.elapsed();
    let limit = Duration::from_millis(500);
    assert!(undo < limit && change < limit, "the window froze: Undo {undo:?}, change {change:?}");

    drop(holder);
    add_whistle(&mut app, 1700.0);
    app.refresh_recovery_edit();
    assert_eq!(written_overrides(&scratch), [1500, 1700], "the undone change must not stay in the file");
}

#[test]
fn hits_of_an_undone_apply_are_no_change_by_hand_while_the_base_file_is_held() {
    let scratch = Scratch::new("shared-base-held-undo-apply");
    let mut app = hard_with_a_base(&scratch);
    app.shared_base_apply_to_current(5.0, false).unwrap();
    let holder = hold(&scratch);
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    app.command("undo");
    app.command("undo");
    drop(holder);
    let result = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert_eq!((result.applied_moments, result.skipped_overrides), (2, 0), "Apply left hits out that nobody changed by hand");
}

#[test]
fn a_change_is_there_after_a_restart_when_the_base_file_was_held_until_then() {
    let scratch = Scratch::new("shared-base-held-restart");
    let (mut app, holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    save_map(&mut app);
    drop(app);

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &map_file(&scratch, "Hard"));
    drop(holder);
    let result = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert!(has_whistle(&app), "Apply took the saved whistle back: {result:?}");
    assert_eq!(written_overrides(&scratch), [1000]);
}

#[test]
fn a_change_by_hand_keeps_what_another_window_wrote_since() {
    let scratch = Scratch::new("shared-base-held-window");
    let (mut app, holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    drop(holder);
    let mut other = app_with_temp_data(&scratch);
    open_map(&mut other, &map_file(&scratch, "Insane"));
    add_whistle(&mut other, 2000.0);
    other.refresh_recovery_edit();

    add_whistle(&mut app, 1500.0);
    app.refresh_recovery_edit();
    let layer = load_base(&base_file(&scratch)).unwrap().unwrap();
    let changed: Vec<(&str, Vec<i64>)> = layer.overrides_by_diff.iter().map(|(name, times)| (name.as_str(), times.iter().copied().collect())).collect();
    assert_eq!(changed, [("song [hard].osu", vec![1000, 1500]), ("song [insane].osu", vec![2000])]);
}

/// Hard has a whistle at 1000 that waits beside the held file, and dawsu! is closed.
fn closed_with_a_waiting_change(scratch: &Scratch) -> PathBuf {
    let (mut app, holder) = hard_with_a_held_base(scratch);
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    save_map(&mut app);
    drop((app, holder));
    std::thread::sleep(Duration::from_millis(30));
    base_file(scratch)
}

#[test]
fn what_an_older_dawsu_saved_meanwhile_counts_and_every_change_by_hand_stays() {
    let scratch = Scratch::new("shared-base-held-older");
    // An older dawsu! does not know that a layer waits, and saves its own.
    let path = closed_with_a_waiting_change(&scratch);
    let mut newer = parse_base(&fs::read(&path).unwrap()).unwrap();
    newer.moments.pop();
    newer.overrides_by_diff.insert("song [hard].osu".into(), [2000].into());
    fs::write(&path, serde_json::to_vec(&newer).unwrap()).unwrap();

    let layer = load_base(&path).unwrap().unwrap();
    assert_eq!(layer.moments, newer.moments, "the older Shared Base came back");
    assert_eq!(written_overrides(&scratch), [1000, 2000]);
    assert!(!folder_entries(path.parent().unwrap()).iter().any(|name| name.ends_with(".waiting")), "nothing waits any more");
}

#[test]
fn a_change_by_hand_stays_when_the_base_file_only_got_a_new_date() {
    let scratch = Scratch::new("shared-base-held-date");
    let path = closed_with_a_waiting_change(&scratch);
    fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(std::time::SystemTime::now()).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &map_file(&scratch, "Hard"));
    let result = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert!(has_whistle(&app), "Apply took the saved whistle back: {result:?}");
}

#[test]
fn a_change_by_hand_stays_when_the_waiting_file_is_held_too() {
    let scratch = Scratch::new("shared-base-held-both");
    let path = closed_with_a_waiting_change(&scratch);
    fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(std::time::SystemTime::now()).unwrap();
    let _holder = fs::OpenOptions::new().read(true).share_mode(1).open(path.with_extension("waiting")).unwrap();
    assert_eq!(written_overrides(&scratch), [1000]);
}

#[test]
fn a_base_that_an_older_dawsu_cleared_does_not_come_back() {
    let scratch = Scratch::new("shared-base-held-cleared");
    let path = closed_with_a_waiting_change(&scratch);
    fs::remove_file(&path).unwrap();
    assert_eq!(load_base(&path).unwrap(), None);
}

#[test]
fn a_newer_base_file_that_cannot_be_read_is_left_alone() {
    let scratch = Scratch::new("shared-base-held-unknown");
    let path = closed_with_a_waiting_change(&scratch);
    fs::write(&path, b"{\"version\":99}").unwrap();
    assert!(load_base(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"{\"version\":99}", "it was replaced");
}

#[test]
fn a_project_gets_the_change_while_the_base_file_is_held() {
    let scratch = Scratch::new("shared-base-held-project");
    let (mut app, _holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    let data = scratch.path("appdata");
    let roots = crate::project_file::DataRoots { data: &data, projects: &data.join("projects"), legacy: None };
    let folder = canonical_mapset_folder(&map_file(&scratch, "Hard")).unwrap();
    let records = crate::project_file::records_of_mapset(&roots, &folder);
    let (_, base) = records.into_iter().find(|(name, _)| *name == "data/base.json").unwrap();
    let layer = parse_base(&base.unwrap().unwrap()).unwrap();
    assert!(layer.overrides_by_diff.contains_key("song [hard].osu"), "the project would get the old Shared Base");
}

#[test]
fn a_change_that_waited_stays_when_the_base_is_switched_and_goes_when_it_is_cleared() {
    let scratch = Scratch::new("shared-base-held-commands");
    let (mut app, holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app, 1000.0);
    app.refresh_recovery_edit();
    drop(holder);
    app.shared_base_set_enabled(false).unwrap();
    app.shared_base_set_enabled(true).unwrap();
    assert_eq!(written_overrides(&scratch), [1000]);

    let holder = hold(&scratch);
    add_whistle(&mut app, 1500.0);
    app.refresh_recovery_edit();
    drop(holder);
    app.shared_base_clear().unwrap();
    assert_eq!(load_base(&base_file(&scratch)).unwrap(), None);
}
