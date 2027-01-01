//! Headless `egui_kittest` journeys for `File > Export .osz…` and Command Palette `exportOsz`: they open
//! the Export window at its .osz file, which packs the saved map, and offers to save first.

use super::{CTRL, Scratch, build_harness, click_submenu_item, copy_synthetic_multi_diff, open_copied_map, open_submenu, replace_focused_text, step_until};
use crate::export::{places::Place, smoke::ready};
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;
use std::time::Duration;

fn queue_export_target(path: std::path::PathBuf) {
    crate::prompts::EXPORT_OSZ_PICK_FOR_TEST.with(|slot| *slot.borrow_mut() = Some(path));
}

fn take_last_suggested() -> Option<String> {
    crate::prompts::EXPORT_OSZ_LAST_SUGGESTED.with(|slot| slot.borrow_mut().take())
}

#[test]
fn file_menu_export_osz_is_disabled_without_map_and_exports_clean_map() {
    let scratch = Scratch::new("kittest-export-osz-clean");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let out_dir = scratch.path("out");
    fs::create_dir_all(&out_dir).expect("create output dir");
    let target = out_dir.join("clean.osz");

    let mut harness = build_harness(&scratch);
    harness.run_steps(2);

    // Without a map open, File > Export more > Export .osz… must be disabled.
    open_submenu(&mut harness, "File", "Export more");
    let item = harness.get_by_label("Export .osz…");
    assert!(item.accesskit_node().is_disabled(), "Export .osz… must be disabled with no map open");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);

    // Open a mapset: File > Export more > Export .osz… is now enabled and opens the Export window there.
    open_copied_map(&mut harness, source);
    assert!(!harness.state().app.is_dirty());

    open_submenu(&mut harness, "File", "Export more");
    let item = harness.get_by_label("Export .osz…");
    assert!(!item.accesskit_node().is_disabled(), "Export .osz… must be enabled with a map open");
    queue_export_target(target.clone());
    item.click();
    harness.run_steps(2);

    assert!(harness.state().export.open && harness.state().export.place() == Place::Osz);
    ready(&mut harness, "Export .osz…");
    assert!(harness.query_by_label("Save now").is_none(), "a clean map has nothing to save");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Export .osz…").click();
    harness.run_steps(2);
    assert_eq!(take_last_suggested().as_deref(), Some("dawsu! - Journey.osz"));

    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && target.is_file());
    assert_eq!(harness.state().app.error(), None);
    assert!(harness.state().app.status().starts_with("Exported clean.osz ("), "unexpected status: {}", harness.state().app.status());
    let bytes = fs::read(&target).expect("read clean.osz");
    assert!(bytes.starts_with(b"PK\x03\x04"), "exported file must be a ZIP archive");
}

#[test]
fn dirty_map_export_osz_supports_escape_as_is_and_save_now_and_palette() {
    let scratch = Scratch::new("kittest-export-osz-dirty");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let original_osu = fs::read(&source).expect("read original .osu");
    let out_dir = scratch.path("out");
    fs::create_dir_all(&out_dir).expect("create output dir");

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source.clone());
    harness.state_mut().app.set_hs_mode(false);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(1);

    // Make an edit so the document is dirty.
    let lane_count = harness.state().scene.as_ref().expect("scene").lanes.len();
    assert!((0..lane_count).any(|row| harness.state_mut().app.toggle_step_hit(row, 1000.0)), "edit should dirty the map");
    harness.run_steps(2);
    assert!(harness.state().app.is_dirty());

    // 1. File > Export more > Export .osz… opens the window, which says what is unsaved.
    click_submenu_item(&mut harness, "File", "Export more", "Export .osz…");
    harness.run_steps(2);
    assert!(harness.state().export.open);
    assert!(harness.query_by_label("[Hitsounds] has unsaved changes. The .osz gets its last saved version, so save first.").is_some());
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Save now").is_some());
    super::project_file::shoot(&mut harness, "place-osz-unsaved");

    // Escape closes it without saving or exporting.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().export.open);
    assert!(harness.state().app.is_dirty());

    // 2. Invoke via Command Palette (`exportOsz`) and export the map as it is saved.
    harness.key_press_modifiers(CTRL, egui::Key::K);
    harness.run_steps(3);
    assert!(harness.state().palette.is_open());
    replace_focused_text(&mut harness, "export .osz");
    harness.run_steps(2);
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Export .osz…").is_some(), "Command Palette must list Export .osz…");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert!(harness.state().export.open && harness.state().export.place() == Place::Osz);
    ready(&mut harness, "Export .osz…");

    let as_is_target = out_dir.join("as_is.osz");
    queue_export_target(as_is_target.clone());
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Export .osz…").click();
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && as_is_target.is_file());

    assert!(!harness.state().export.open);
    assert_eq!(harness.state().app.error(), None);
    assert!(harness.state().app.is_dirty(), "Export without Save now must leave edits unsaved");
    assert_eq!(fs::read(&source).expect("read .osu"), original_osu, "Export as-is must not overwrite .osu");
    let as_is_bytes = fs::read(&as_is_target).expect("read as_is.osz");
    assert!(as_is_bytes.starts_with(b"PK\x03\x04"));

    // 3. Open the window again and choose Save now -> saves the edits, and the export has them.
    click_submenu_item(&mut harness, "File", "Export more", "Export .osz…");
    harness.run_steps(2);
    assert!(harness.state().export.open);

    let saved_target = out_dir.join("saved.osz");
    queue_export_target(saved_target.clone());
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Save now").click();
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_dirty() && !n.app.is_busy());
    harness.run_steps(3);
    assert!(harness.state().export.open && harness.query_by_label("Save now").is_none());
    ready(&mut harness, "Export .osz…");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Export .osz…").click();
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_dirty() && !n.app.is_busy() && saved_target.is_file());

    assert!(!harness.state().export.open);
    assert_eq!(harness.state().app.error(), None);
    assert!(!harness.state().app.is_dirty(), "Save now must clear dirty state");
    assert_ne!(fs::read(&source).expect("read saved .osu"), original_osu, "Save now must save edits to .osu before exporting");
    let saved_bytes = fs::read(&saved_target).expect("read saved.osz");
    assert!(saved_bytes.starts_with(b"PK\x03\x04"));
    assert_ne!(saved_bytes, as_is_bytes, "The archive must contain the newly saved .osu");
    assert!(harness.state().app.status().starts_with("Exported saved.osz ("), "unexpected status: {}", harness.state().app.status());
}
