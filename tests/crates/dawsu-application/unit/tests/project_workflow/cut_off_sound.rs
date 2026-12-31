//! A Save that replaces a sound of saved layered hits, changes no difficulty, and is cut off after
//! the sound: the session still has the hits with the old sound, whose only copy lies with the marker.

use super::drum_round_trip::{fixture, voices};
use super::*;
use crate::export::transaction::settle::Clear;
use crate::tests::cut_off::{Stopped, look};

struct Replaced {
    scratch: Scratch,
    data: PathBuf,
    folder: PathBuf,
    map: PathBuf,
    sample: PathBuf,
    old_sound: Vec<u8>,
    new_sound: Vec<u8>,
    /// The hits as saved, with the old sound.
    old_hits: Vec<(i64, String, i32)>,
}

/// The state right after the sound was written. A recovery copy has the work that was being saved.
fn replaced(name: &str) -> Replaced {
    let scratch = Scratch::new(name);
    let data = scratch.path("data");
    let (mut app, map) = fixture(&scratch, "1000,Snare,80", false);
    save_through_summary(&mut app, scratch.path("backups"));
    let old_hits = voices(&app);
    drop(app);
    let mut disk = Application::headless_with_projects(scratch.path("foreign"));
    open(&mut disk, map.clone());
    let decoded = voices(&disk);
    drop(disk);
    let mut app = Application::headless_with_projects(data.clone());
    open(&mut app, map.clone());
    app.doc_session.document.as_mut().unwrap().composer.apply("Native pair", |hits| {
        hits.set_moment_state(dawsu_hitsounding::MomentId(0), 80, decoded.iter().map(|(_, key, v)| (project::lane_identity(key).unwrap(), *v)));
    });
    let slot = decoded.iter().find_map(|(_, key, _)| key.strip_prefix("Standard|").filter(|name| name.contains("hitclap"))).unwrap();
    let sample = scratch.path("map").join(slot);
    let old_sound = std::fs::read(&sample).unwrap();
    wav(&scratch.path("replacement.wav"), 4321);
    let new_sound = std::fs::read(scratch.path("replacement.wav")).unwrap();
    app.doc_session.document.as_mut().unwrap().pending.replace_in_place(slot, &new_sound).unwrap();
    app.autosave_recovery_now();
    app.review_save();
    wait(&mut app);
    let save = app.save_export.pending_save_review.take().unwrap_or_else(|| panic!("{:?}", app.shell.error));
    let folder = scratch.path("map").canonicalize().unwrap();
    let stopped = Stopped::record(&data, &folder, |cancel| {
        assert!(matches!(save.finish(cancel), JobResult::Save { result: Ok(_), .. }));
    });
    drop(app);
    assert_eq!(stopped.changed(), [folder.join(slot)], "no difficulty changes");
    stopped.at_last_question();
    assert_eq!(std::fs::read(&sample).unwrap(), new_sound, "it stopped after the sound");
    Replaced { scratch, data, folder, map, sample, old_sound, new_sound, old_hits }
}

#[test]
fn the_only_copy_of_the_old_sound_is_never_cleared_away() {
    let desk = replaced("cut-off-same-map");
    let name = desk.sample.file_name().unwrap().to_str().unwrap();
    assert_eq!(look(&desk.data, &desk.folder, Clear::Restoring), "nothing", "the same Save can still finish it");
    for clear in [Clear::OnOpen, Clear::SameMap, Clear::Refused, Clear::All] {
        assert_eq!(look(&desk.data, &desk.folder, clear), format!("OnlySounds new [{name:?}] old [] changed []"));
    }
    let locks = desk.data.join("mapset-locks");
    let copies = std::fs::read_dir(locks).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.is_dir());
    let mut kept = copies.flat_map(|dir| std::fs::read_dir(dir).unwrap()).map(|copy| std::fs::read(copy.unwrap().path()).unwrap());
    assert!(kept.any(|bytes| bytes == desk.old_sound));
}

#[test]
fn the_old_sound_comes_back_and_the_map_opens_with_its_layers() {
    let desk = replaced("cut-off-put-back-sound");
    // Save is paused without the old sound, so the map asks as soon as it opens.
    let mut app = Application::headless_with_projects(desk.data.clone());
    open(&mut app, desk.map.clone());
    drop_unsaved(&mut app);
    assert!(app.document().unwrap().project_save_block.is_some());
    assert_eq!(app.cut_off().map(|card| card.kind), Some(crate::CutOffKind::OnlySounds));
    app.put_back_cut_off();
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(std::fs::read(&desk.sample).unwrap(), desk.old_sound);
    assert_eq!(voices(&app), desk.old_hits);
    assert_eq!(app.document().unwrap().project_save_block, None);
    assert!(!app.is_dirty());
}

#[test]
fn a_restored_recovery_copy_can_be_saved_after_the_old_sound_is_back() {
    let desk = replaced("cut-off-recovery-sound");
    let mut app = Application::headless_with_projects(desk.data.clone());
    let offer = app.recovery_offers().unwrap().pop().unwrap();
    app.restore_recovery(&offer.id).unwrap();
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let hits = voices(&app);
    app.look_after_refusal("Interrupted mapset change", Some(desk.folder.clone()));
    wait(&mut app);
    assert!(app.cut_off().is_some());
    app.put_back_cut_off();
    wait(&mut app);
    assert_eq!(std::fs::read(&desk.sample).unwrap(), desk.old_sound);
    assert_eq!(voices(&app), hits, "the restored work stays open");
    save_through_summary(&mut app, desk.scratch.path("backups"));
    assert_eq!(std::fs::read(&desk.sample).unwrap(), desk.new_sound);
}
