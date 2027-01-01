//! Save is the one way to keep keysounds: Ctrl+S does it in every view. Only when that cannot work,
//! the File menu offers another file.

use super::*;
use eframe::egui::Key;
use std::path::Path;

fn keysound_files(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).unwrap().flatten().map(|entry| entry.path());
    entries
        .flat_map(|path| if path.is_dir() { keysound_files(&path) } else { vec![path] })
        .filter(|path| path.extension().is_some_and(|e| e == "dawsuks"))
        .collect()
}

fn add_track(harness: &mut Harness<'_, Native>, name: &str) {
    let native = harness.state_mut();
    native.app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": name })).unwrap();
    assert!(native.app.has_dirty_keysounds() && !native.app.has_dirty_beatmap());
    harness.run_steps(2);
}

fn offers_another_file(harness: &mut Harness<'_, Native>) -> bool {
    open_menu(harness, "File");
    let (save, other) = (harness.query_by_label("Save project as…").is_some(), harness.query_by_label("Save keysounds as…").is_some());
    assert!(save && harness.query_by_label("Save keysound project").is_none());
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    other
}

#[test]
fn ctrl_s_saves_keysounds_in_every_view() {
    let scratch = Scratch::new("kittest-keysounds-ctrl-s");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    for view in ["Hitsounds", "Drums", "Keysounds"] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, view).click();
        h.run_steps(5);
        settle_jobs(&mut h, view);
        add_track(&mut h, view);
        h.key_press_modifiers(CTRL, Key::S);
        step_until(&mut h, Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.has_dirty_keysounds());
        let files = keysound_files(&scratch.path(""));
        assert!(files.iter().any(|file| fs::read_to_string(file).unwrap().contains(&format!("\"{view}\""))), "{view}: {files:?}");
    }
}

#[test]
fn keysounds_that_a_save_cannot_keep_can_go_into_another_file() {
    let scratch = Scratch::new("kittest-keysounds-refused");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    add_track(&mut h, "Mine");
    h.key_press_modifiers(CTRL, Key::S);
    step_until(&mut h, Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.has_dirty_keysounds());
    assert!(!offers_another_file(&mut h));

    // Another window saves its own over them.
    let file = keysound_files(&scratch.path("")).remove(0);
    let theirs = fs::read_to_string(&file).unwrap().replace("Mine", "Theirs");
    fs::write(&file, &theirs).unwrap();
    add_track(&mut h, "More");
    h.key_press_modifiers(CTRL, Key::S);
    h.run_steps(3);
    let error = h.state_mut().app.take_error().unwrap();
    assert!(error.contains("File > Save keysounds as…"), "{error}");
    assert!(h.state().app.has_dirty_keysounds());
    assert_eq!(fs::read_to_string(&file).unwrap(), theirs);
    h.run_steps(3);
    assert!(offers_another_file(&mut h));
}
