use super::*;
use crate::{
    sample_editor::tests::open_test_map,
    tests::{until, wait},
};
use dawsu_foundation::{Hitsound, Sound};
use std::fs;

fn finish(app: &mut Application) -> Result<(), String> {
    let mut result = Ok(());
    until(app, "shorten hit", |app| {
        result = app.poll_hit_tail();
        app.hit_tail().is_none_or(|tail| !tail.loading())
    });
    result
}

fn start(app: &mut Application) -> String {
    let key = app.document().unwrap().composer.hitsounds().moments()[0]
        .hits()
        .find(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. }))
        .unwrap()
        .clone();
    app.select_hit(HitKey { moment: 0, lane: key }, false);
    app.open_hit_tail().unwrap();
    finish(app).unwrap();
    app.hit_tail().unwrap().name().into()
}

#[test]
fn mapper_03_cancel_staged_and_reject_changed_source() {
    let (_scratch, mut app, path) = open_test_map("cut-cancel");
    let name = start(&mut app);
    app.render_hit_tail(true).unwrap();
    until(&mut app, "file staged", |app| app.document().unwrap().pending.checked_claimed_names().unwrap().contains(&name));
    app.cancel_hit_tail();
    until(&mut app, "claim released", |app| !app.document().unwrap().pending.checked_claimed_names().unwrap().contains(&name));
    assert_eq!(app.document().unwrap().composer.history.position(), 0);
    assert_eq!(start(&mut app), name);
    fs::write(path.with_file_name("normal-hitclap.wav"), b"changed").unwrap();
    app.render_hit_tail(true).unwrap();
    assert!(finish(&mut app).is_err());
    assert_eq!(app.document().unwrap().composer.history.position(), 0);
    assert!(app.document().unwrap().pending.get(&name).is_none());
}

#[test]
fn mapper_03_reject_reserved_sibling_and_stale_selection() {
    let (_scratch, mut app, path) = open_test_map("cut-reservation");
    let name = start(&mut app);
    let sibling = path.with_file_name("new.osu");
    fs::write(&sibling, fs::read_to_string(&path).unwrap().replace("0:0:0:0:", &format!("0:0:0:0:{name}"))).unwrap();
    app.render_hit_tail(true).unwrap();
    assert!(finish(&mut app).is_err());
    assert_ne!(start(&mut app), name);
    app.render_hit_tail(true).unwrap();
    app.doc_session.document.as_mut().unwrap().composer.selected.clear();
    assert!(finish(&mut app).is_err());
    assert_eq!(app.document().unwrap().composer.history.position(), 0);
}

#[test]
fn mapper_03_clap_keeps_role_and_undo_after_save() {
    let (scratch, mut app, path) = open_test_map("cut-save");
    let name = start(&mut app);
    let old = app.hit_tail().unwrap().input.key.clone();
    let original = app.lane_clip(&old.lane).unwrap();
    app.render_hit_tail(true).unwrap();
    finish(&mut app).unwrap();
    let new = app.document().unwrap().composer.selection_in_time_order()[0].clone();
    assert_eq!(listen::gain(&old.lane, 72), listen::gain(&new.lane, 72));
    let bytes = app.document().unwrap().pending.get(&name).unwrap().kept_bytes().unwrap();
    let kept = dawsu_audio::decode_bytes(bytes, Some("wav")).unwrap();
    assert_eq!(kept.samples.len(), 2205);
    assert_eq!(kept.samples[..1676], original.samples[..1676]);
    assert_eq!(kept.samples.last(), Some(&0.));
    app.save();
    wait(&mut app);
    assert_eq!(app.error(), None);
    assert!(!app.has_dirty_beatmap());
    let saved = fs::read(path.with_file_name(&name)).ok();
    app.go_to_history(0);
    assert_eq!(app.document().unwrap().composer.selection_in_time_order(), [old]);
    assert_eq!(fs::read(path.with_file_name(&name)).ok(), saved);
    app.go_to_history(1);
    wait(&mut app);
    assert_eq!(app.error(), None);
    assert_eq!(app.document().unwrap().composer.selection_in_time_order(), std::slice::from_ref(&new));
    drop(app);
    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    crate::tests::open(&mut reopened, path);
    until(&mut reopened, "reopened sounds", |app| !app.has_active_background_jobs());
    assert!(reopened.document().unwrap().composer.hitsounds().moments()[0].has_hit(&new.lane));
    assert_eq!(reopened.lane_clip(&new.lane).unwrap().samples, kept.samples);
}
