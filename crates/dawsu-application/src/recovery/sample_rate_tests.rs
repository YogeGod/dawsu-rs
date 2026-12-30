use super::{CHOKE_VERSION, VERSION, pending_path, read_copy};
use crate::{
    Application,
    tests::{open_text, wait},
};
use dawsu_test_support::Scratch;
use std::fs;

fn restart(scratch: &Scratch, mut app: Application, version: u32) -> Application {
    app.refresh_recovery_edit();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    drop(app);
    let root = scratch.path("data");
    let path = pending_path(&root, &offer.id).unwrap();
    assert_eq!(read_copy(&path).unwrap().version, version);
    let mut restarted = Application::headless_with_projects(root);
    restarted.restore_recovery(&offer.id).unwrap();
    wait(&mut restarted);
    assert!(restarted.shell.error.is_none(), "{:?}", restarted.shell.error);
    restarted
}

fn check_edit(save_first: bool, original: bool) {
    let scratch = Scratch::new("recover-samples-rate");
    let text = include_str!("../../tests/project-fixture.osu").replace("Mode:0", &format!("Mode:0\nSamplesMatchPlaybackRate: {}", u8::from(original)));
    let (mut app, path) = open_text(&scratch, "map.osu", &text);
    assert_eq!(app.samples_match_playback_rate(), original);
    let saved = if save_first {
        app.set_samples_match_playback_rate(!original);
        app.save();
        wait(&mut app);
        if app.save_review_pending() {
            app.answer_save_review(true);
            wait(&mut app);
        }
        assert!(app.shell.error.is_none() && !app.is_dirty(), "{:?}", app.shell.error);
        assert_ne!(fs::read(&path).unwrap(), text.as_bytes());
        !original
    } else {
        original
    };
    let disk = fs::read(&path).unwrap();
    app.set_samples_match_playback_rate(!saved);
    assert!(app.is_dirty());
    let mut recovered = restart(&scratch, app, CHOKE_VERSION);
    assert!(recovered.is_dirty());
    assert_eq!(recovered.samples_match_playback_rate(), !saved);
    recovered.command("undo");
    assert_eq!(recovered.samples_match_playback_rate(), saved);
    recovered.command("redo");
    assert_eq!(recovered.samples_match_playback_rate(), !saved);
    assert_eq!(fs::read(path).unwrap(), disk);
}

#[test]
fn sample_rate_only_edit_survives_restart() {
    check_edit(false, false);
    check_edit(false, true);
}

#[test]
fn sample_rate_inverse_after_save_survives_restart() {
    check_edit(true, false);
    check_edit(true, true);
}

#[test]
fn sample_rate_legacy_copy_inherits_enabled_difficulty() {
    let scratch = Scratch::new("recover-samples-rate-legacy");
    let text = include_str!("../../tests/project-fixture.osu").replace("Mode:0", "Mode:0\nSamplesMatchPlaybackRate: 1");
    let (mut app, path) = open_text(&scratch, "map.osu", &text);
    app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |hits| hits.set_volume(super::MomentId(0), 40));
    let recovered = restart(&scratch, app, VERSION);
    assert!(recovered.samples_match_playback_rate());
    assert_eq!(fs::read(path).unwrap(), text.as_bytes());
}
