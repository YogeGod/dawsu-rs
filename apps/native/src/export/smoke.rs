//! R-UX-EXPORT: the Write to card comes first and names the real hitsound-only folder and the
//! backups folder before Export; a failed Export shows its full error inline above the footer; the dry run says when it
//! could not check.

use crate::smoke_tests::{build_harness, click_menu_item, copy_synthetic_multi_diff, open_copied_map, step_until};
use dawsu_application::ExportWriteMode;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::time::Duration;

fn shown(path: &std::path::Path) -> String {
    crate::prompts::display_path(&path.to_string_lossy())
}

// The first preview changes the layout above the dry-run header. Let it settle before clicking.
pub(super) fn open_export(harness: &mut egui_kittest::Harness<'_, crate::Native>) {
    click_menu_item(harness, "File", "Export…");
    step_until(harness, Duration::from_secs(10), |n| {
        let st = n.app.export_status();
        !st.running && !st.waiting && st.preview.is_some()
    });
    harness.run_steps(3);
}

fn pick_hitsound_only(harness: &mut egui_kittest::Harness<'_, crate::Native>) {
    harness.get_by(|node| node.role() == egui::accesskit::Role::ComboBox && node.value().as_deref() == Some("Into the mapset")).click();
    harness.run_steps(2);
    harness.get_by_label("Hitsound-only folder").click();
    step_until(harness, Duration::from_secs(10), |native| {
        let status = native.app.export_status();
        !status.running && !status.waiting && status.preview.is_some_and(|preview| preview.options.write_mode == ExportWriteMode::HitsoundOnly)
    });
    harness.run_steps(3);
}

#[test]
fn write_to_comes_first_and_names_the_real_folders_before_and_after_export() {
    let scratch = Scratch::new("kittest-export-write-to-paths");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);

    // Before Export, Into the mapset: the backups folder is on the Write to card.
    let backups = shown(&harness.state().app.backups_folder());
    assert!(harness.query_by_label(&format!("Backups: {backups}")).is_some(), "backups path shows before Export");
    // Write to is the first card in the review pane, above the live summary.
    let write_to = harness.get_by_label("Write to").rect().top();
    let included = harness.get_by_label("Included").rect().top();
    assert!(write_to < included, "Write to ({write_to}) comes before the summary ({included})");

    // Hitsound-only: the real default folder, not a description.
    pick_hitsound_only(&mut harness);
    let folder = harness.state().app.data_root().join("exports").join("mapset-hitsound-only");
    assert!(harness.query_by_label(&format!("Folder: {}", shown(&folder))).is_some(), "the real folder shows before Export");

    harness.get_by_label("Export 1 difficulty").click();
    step_until(&mut harness, Duration::from_secs(10), |native| native.app.export_status().written == Some(1));
    harness.run_steps(2);
    assert_eq!(harness.state().app.last_hitsound_only_export(), Some(folder.as_path()), "shown folder is the written one");
    assert!(harness.query_by_label("Exported 1 hitsound-only file.").is_some());
    assert!(harness.query_by_label(&format!("In {}", shown(&folder))).is_some(), "the result names the folder");
}

#[test]
fn a_failed_export_shows_its_full_message_once_with_a_short_footer_line() {
    let scratch = Scratch::new("kittest-export-error-toast");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let output = scratch.path("data/exports/mapset-hitsound-only");
    fs::create_dir_all(&output).unwrap();
    dawsu_foundation::safe_write::write_new(&output.join(target.file_name().unwrap()), b"user file").unwrap();

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    click_menu_item(&mut harness, "File", "Export…");
    pick_hitsound_only(&mut harness);
    harness.get_by_label("Export 1 difficulty").click();
    step_until(&mut harness, Duration::from_secs(10), |native| native.app.export_status().write_error.is_some());
    harness.run_steps(10);

    let full = harness.state().app.export_status().write_error.unwrap().to_string();
    assert_eq!(harness.query_all_by_label(&full).count(), 1, "the full message shows once, wrapped above the footer");
    assert!(harness.query_by_label(super::write_feedback::EXPORT_FAILED).is_some(), "short footer line");
}

/// R-UX-EXPORT review: the no-record response is a normal state.
#[test]
fn a_dry_run_without_a_sample_record_says_nothing_to_check_yet() {
    let scratch = Scratch::new("kittest-export-dry-run-no-record");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    // The copied map already has a ledger handle, so inject the no-record response.
    harness.state_mut().export.dry_run_files = Some(Err(super::write_feedback::DRY_RUN_NO_RECORD.into()));
    harness.get_by_label("Unused files dry-run").scroll_to_me();
    harness.run_steps(2);
    harness.get_by_label("Unused files dry-run").click();
    harness.run_steps(4);
    assert!(harness.query_by_label(super::write_feedback::DRY_RUN_NO_RECORD).is_some(), "says there is nothing to check yet");
}

#[test]
fn a_dry_run_whose_worker_stops_says_it_could_not_check() {
    let scratch = Scratch::new("kittest-export-dry-run-stopped");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    // A dry run whose worker went away without an answer (its sender dropped).
    let (tx, rx) = std::sync::mpsc::channel();
    drop(tx);
    harness.state_mut().export.dry_run_files = None;
    harness.state_mut().export.dry_run = Some(rx);
    harness.get_by_label("Unused files dry-run").scroll_to_me();
    harness.run_steps(2);
    harness.get_by_label("Unused files dry-run").click();
    harness.run_steps(4);
    assert!(harness.state().export.dry_run.is_none(), "the stopped run is cleared");
    assert!(harness.query_by_label("No unused dawsu! sample files found.").is_none());
    assert!(harness.query_by_label(super::write_feedback::DRY_RUN_STOPPED).is_some(), "says it could not check");
}
