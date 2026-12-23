//! The card about a write that was cut off: what it says in each state, its buttons, and that the map
//! can be saved after the answer. No key answers it.

use super::project_file::{WAIT, shoot, with_project};
use super::{build_harness, copy_synthetic_multi_diff, open_copied_map, settle_jobs, step_until};
use crate::Native;
use dawsu_foundation::digest::sha256_hex;
use dawsu_test_support::Scratch;
use eframe::egui::{Key, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;
use std::path::{Path, PathBuf};

const TITLE: &str = "Some files are only half written";
const PUT_BACK: &str = "Put the old files back";
const KEEP: &str = "Keep the files as they are";
const CANCEL: &str = "Cancel";

/// Where dawsu! keeps the marker of a write to `folder`.
fn marker(scratch: &Scratch, folder: &Path) -> PathBuf {
    let key = sha256_hex(folder.canonicalize().unwrap().to_string_lossy().as_bytes());
    scratch.path("data/mapset-locks").join(key).with_extension("journal")
}

/// What a write to these files leaves when it stops: the marker and the older copies. The files that
/// come with `true` are new already.
fn cut_off(scratch: &Scratch, folder: &Path, files: &[(PathBuf, String, bool)]) {
    let folder = folder.canonicalize().unwrap();
    let copies = scratch.path("data/mapset-locks/write-1-1-0");
    fs::create_dir_all(&copies).unwrap();
    let mut entries = Vec::new();
    for (n, (path, text, written)) in files.iter().enumerate() {
        let (path, old) = (folder.join(path), fs::read(folder.join(path)).unwrap());
        let copy = copies.join(format!("prior-{n}"));
        fs::write(&copy, &old).unwrap();
        entries.push(serde_json::json!({ "path": path, "prior": copy, "before": sha256_hex(&old), "planned": sha256_hex(text.as_bytes()) }));
        if *written {
            fs::write(path, text).unwrap();
        }
    }
    fs::write(marker(scratch, &folder), serde_json::to_vec(&entries).unwrap()).unwrap();
}

/// The synthetic map with the names of its two difficulties. It was opened here before.
fn known_map(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let (source, hard) = copy_synthetic_multi_diff(scratch);
    fs::write(source.with_file_name("own.wav"), b"old sound").unwrap();
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, source.clone());
    (source, hard)
}

fn name(path: &Path) -> PathBuf {
    path.file_name().unwrap().into()
}

fn moved(path: &Path) -> String {
    fs::read_to_string(path).unwrap().replace("256,192,1500", "300,192,1500")
}

fn says(harness: &Harness<'_, Native>, text: &str) -> bool {
    harness.query_all_by_label_contains(text).next().is_some()
}

fn has_button(harness: &Harness<'_, Native>, label: &str) -> bool {
    harness.query_by_role_and_label(Role::Button, label).is_some()
}

fn click(harness: &mut Harness<'_, Native>, label: &str) {
    harness.get_by_role_and_label(Role::Button, label).click();
    harness.run_steps(2);
    settle_jobs(harness, label);
}

fn edit_and_save(harness: &mut Harness<'_, Native>) {
    let app = &mut harness.state_mut().app;
    app.command("selectAll");
    app.selection_volume(35, false);
    assert!(app.is_dirty());
    app.save();
    settle_jobs(harness, "save");
    let app = &harness.state().app;
    assert!(app.error().is_none() && !app.is_dirty(), "{:?} {}", app.error(), app.status());
}

#[test]
fn half_written_files_go_back_after_a_click_and_the_map_saves() {
    let scratch = Scratch::new("kittest-cut-off-half");
    let (source, hard) = known_map(&scratch);
    let old = fs::read(&hard).unwrap();
    cut_off(&scratch, source.parent().unwrap(), &[(name(&hard), moved(&hard), true), (name(&source), moved(&source), false)]);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source.clone());
    assert!(says(&harness, TITLE));
    assert!(says(&harness, "Writing to mapset was cut off. New: dawsu! - Journey (Tests) [Hard].osu. Still old: dawsu! - Journey (Tests) [Hitsounds].osu."));
    assert!(has_button(&harness, PUT_BACK) && has_button(&harness, KEEP) && !has_button(&harness, CANCEL));
    shoot(&mut harness, "cut-off-half");
    for key in [Key::Enter, Key::Escape] {
        harness.key_press(key);
        harness.run_steps(3);
        assert!(says(&harness, TITLE), "{key:?} does not answer");
    }
    assert_ne!(fs::read(&hard).unwrap(), old);
    for busy in [true, false] {
        harness.state_mut().app.set_busy_for_test(busy);
        harness.run_steps(2);
        for label in [PUT_BACK, KEEP] {
            assert_eq!(harness.get_by_role_and_label(Role::Button, label).accesskit_node().is_disabled(), busy, "{label}");
        }
    }
    click(&mut harness, PUT_BACK);
    assert!(!says(&harness, TITLE));
    assert_eq!(fs::read(&hard).unwrap(), old);
    edit_and_save(&mut harness);
}

#[test]
fn each_state_has_its_own_words_and_buttons() {
    let scratch = Scratch::new("kittest-cut-off-states");
    let (source, hard) = known_map(&scratch);
    let folder = source.parent().unwrap();
    let (sound, old_hard) = (folder.join("own.wav"), fs::read(&hard).unwrap());

    // Only a sound was replaced: keeping it is not offered.
    cut_off(&scratch, folder, &[("own.wav".into(), "new sound".into(), true), (name(&hard), moved(&hard), false)]);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source.clone());
    assert!(says(&harness, "Writing to mapset was cut off after own.wav. Your saved hits need the old sound."));
    assert!(has_button(&harness, PUT_BACK) && has_button(&harness, CANCEL) && !has_button(&harness, KEEP));
    shoot(&mut harness, "cut-off-sound");
    click(&mut harness, CANCEL);
    assert!(!says(&harness, TITLE) && marker(&scratch, folder).exists());
    assert_eq!(fs::read(&sound).unwrap(), b"new sound");
    drop(harness);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source.clone());
    click(&mut harness, PUT_BACK);
    assert_eq!(fs::read(&sound).unwrap(), b"old sound");
    drop(harness);

    // osu! saved a file after the stop.
    cut_off(&scratch, folder, &[(name(&hard), moved(&hard), true)]);
    fs::write(&hard, [&old_hard[..], b"\n"].concat()).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source.clone());
    assert!(says(&harness, "Writing to mapset was cut off, and dawsu! - Journey (Tests) [Hard].osu changed after that. dawsu! left all files alone."));
    assert!(says(&harness, "The older copies are in") && !says(&harness, r"\\?\"));
    assert!(has_button(&harness, KEEP) && has_button(&harness, CANCEL) && !has_button(&harness, PUT_BACK));
    shoot(&mut harness, "cut-off-changed");
    click(&mut harness, KEEP);
    assert!(!says(&harness, TITLE) && !marker(&scratch, folder).exists());
    assert_eq!(fs::read(&hard).unwrap(), [&old_hard[..], b"\n"].concat());
    drop(harness);

    fs::write(marker(&scratch, folder), b"unfinished").unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source.clone());
    assert!(says(&harness, "Writing to mapset was cut off, and dawsu! cannot read what it was doing."));
    assert!(has_button(&harness, KEEP) && has_button(&harness, CANCEL) && !has_button(&harness, PUT_BACK));
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(!says(&harness, TITLE), "Escape is Cancel");
    assert!(marker(&scratch, folder).exists());
    // The next Save is refused and asks again, without another message before it.
    let app = &mut harness.state_mut().app;
    app.command("selectAll");
    app.selection_volume(35, false);
    app.save();
    settle_jobs(&mut harness, "a refused save");
    assert!(says(&harness, TITLE) && !says(&harness, "Editor message"));
    click(&mut harness, KEEP);
    edit_and_save(&mut harness);
}

#[test]
fn the_card_shows_over_an_open_project() {
    let scratch = Scratch::new("kittest-cut-off-project");
    let (mut harness, _) = with_project(&scratch);
    harness.state_mut().open_export();
    step_until(&mut harness, WAIT, |n| n.app.to_osu().is_some_and(|window| window.plan().is_some()));
    let folder = harness.state().app.to_osu().unwrap().folder().unwrap().to_path_buf();
    let hard = folder.join("dawsu! - Journey (Tests) [Hard].osu");
    let source = folder.join("dawsu! - Journey (Tests) [Hitsounds].osu");
    let old = fs::read(&hard).unwrap();
    cut_off(&scratch, &folder, &[(name(&hard), moved(&hard), true), (name(&source), moved(&source), false)]);
    harness.state_mut().app.check_to_osu_again();
    step_until(&mut harness, WAIT, |n| n.app.cut_off().is_some());
    harness.run_steps(2);
    assert!(says(&harness, TITLE) && harness.state().app.project_file().is_some());
    shoot(&mut harness, "cut-off-project");
    harness.get_by_role_and_label(Role::Button, PUT_BACK).click();
    harness.run_steps(2);
    step_until(&mut harness, WAIT, |n| n.app.can_export_to_osu());
    assert_eq!(fs::read(&hard).unwrap(), old);
    assert!(harness.state().app.to_osu().unwrap().error().is_none());
}
