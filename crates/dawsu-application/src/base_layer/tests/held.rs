//! Changes by hand while another program holds the Shared Base file.

use super::*;
use std::os::windows::fs::OpenOptionsExt;

/// Hard is open, and its circle has the time of a clap in the Shared Base. Also the held file.
fn hard_with_a_held_base(scratch: &Scratch) -> (crate::Application, fs::File) {
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let (insane, hard) = (mapset.join("Song [Insane].osu"), mapset.join("Song [Hard].osu"));
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:"])).unwrap();
    let mut app = app_with_temp_data(scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();
    open_map(&mut app, &hard);
    let path = storage_path(&scratch.path("appdata").join("projects"), &hard).unwrap();
    let holder = fs::OpenOptions::new().read(true).share_mode(1).open(path).unwrap();
    (app, holder)
}

fn whistle() -> SampleIdentity {
    resolve_sample("Skin|normal-hitwhistle").unwrap()
}

fn add_whistle(app: &mut crate::Application) {
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, whistle(), 90, 5.0);
}

#[test]
fn a_change_by_hand_stays_when_the_base_file_was_held_for_a_while() {
    let scratch = Scratch::new("shared-base-held-change");
    let (mut app, holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app);
    app.refresh_recovery_edit();
    assert_eq!(app.shared_base_status().current_diff_overrides, 0, "the file could not be written");
    drop(holder);
    let result = app.shared_base_apply_to_current(5.0, false).unwrap();
    let hits = app.document().unwrap().composer.hitsounds();
    assert!(hits.moment(MomentId(0)).has_hit(&whistle()), "Apply took the whistle back: {result:?}");
    assert_eq!((result.applied_moments, result.skipped_overrides), (0, 1));
}

#[test]
fn apply_changes_no_hit_while_the_base_file_is_held() {
    let scratch = Scratch::new("shared-base-held-apply");
    let (mut app, holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app);
    let before = snapshot_moments(app.document().unwrap().composer.hitsounds());
    let result = app.shared_base_apply_to_current(5.0, false);
    drop(holder);
    assert_eq!(snapshot_moments(app.document().unwrap().composer.hitsounds()), before, "Apply changed hits: {result:?}");
    let error = result.unwrap_err();
    assert!(error.contains("Could not save Shared Base file"), "{error}");
}

#[test]
fn later_edits_and_undo_neither_wait_for_a_held_base_nor_forget_the_change() {
    let scratch = Scratch::new("shared-base-held-undo");
    let (mut app, holder) = hard_with_a_held_base(&scratch);
    add_whistle(&mut app);
    app.refresh_recovery_edit();
    let started = Instant::now();
    app.doc_session.document.as_mut().unwrap().composer.add(1500.0, whistle(), 90, 5.0);
    app.refresh_recovery_edit();
    app.command("undo");
    assert!(started.elapsed() < Duration::from_millis(1500), "waited for the file again: {:?}", started.elapsed());
    drop(holder);
    let result = app.shared_base_apply_to_current(5.0, false).unwrap();
    let hits = app.document().unwrap().composer.hitsounds();
    assert!(hits.moment(MomentId(0)).has_hit(&whistle()), "Apply took the whistle back: {result:?}");
}
