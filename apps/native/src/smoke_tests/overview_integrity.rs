//! P3-03 S6/S7: Mapset Overview cross-difficulty integrity badges, master picker, and Import Master HS.

use super::*;
use crate::overview_screen::Screen;
use dawsu_application::mapset_overview::integrity::same_path;
use dawsu_application::mapset_overview::{MasterPick, RowIntegrity};

fn settle_overview(harness: &mut Harness<'_, Native>) {
    step_until(harness, Duration::from_secs(10), |n| {
        let ov = n.app.mapset_overview();
        !ov.rows.is_empty()
            && !n.app.mapset_overview_in_flight()
            && ov.rows.iter().all(|r| !matches!(r.integrity, dawsu_application::mapset_overview::RowIntegrity::Pending))
    });
    harness.run_steps(2);
}

fn canonical(path: &std::path::Path) -> PathBuf {
    fs::canonicalize(path).expect("canonical path")
}

fn write_osu(folder: &std::path::Path, version: &str, objects: &str) -> PathBuf {
    let path = folder.join(format!("dawsu! - Integrity (Tests) [{version}].osu"));
    let text = format!(
        "osu file format v14\r\n\r\n[General]\r\nMode:0\r\nSampleSet:Normal\r\n\r\n[Metadata]\r\nTitle:Integrity\r\nArtist:dawsu!\r\nCreator:Tests\r\nVersion:{version}\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[Events]\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n\r\n[HitObjects]\r\n{objects}\r\n"
    );
    fs::write(&path, text).unwrap();
    path
}

fn integrity_mapset(scratch: &Scratch) -> (PathBuf, PathBuf, PathBuf) {
    let set = scratch.path("mapset");
    fs::create_dir_all(&set).unwrap();
    let master = write_osu(&set, "Hitsounds", "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
    let clean = write_osu(&set, "Clean", "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
    let flagged = write_osu(&set, "Flagged", "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
    (canonical(&master), canonical(&clean), canonical(&flagged))
}

#[test]
fn row_badges_and_import_button_show_for_flagged_child() {
    let scratch = Scratch::new("ovs-int-badges");
    let (master, _clean, _flagged) = integrity_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, master);
    settle_overview(&mut harness);
    assert_eq!(harness.state().overview.screen, Screen::Overview);

    // Flagged row gets an Import button; Clean row does not.
    assert!(harness.query_by_label("Import master hitsounds: Flagged").is_some(), "expected Import button on Flagged");
    assert!(harness.query_by_label("Import master hitsounds: Clean").is_none(), "no Import button on Clean");
}

#[test]
fn import_on_child_with_master_open_opens_copy_dialog_with_target_ticked() {
    let scratch = Scratch::new("ovs-int-import-open");
    let (master, _clean, flagged) = integrity_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, master);
    settle_overview(&mut harness);

    harness.get_by_label("Import master hitsounds: Flagged").click();
    harness.run_steps(3);
    assert!(harness.state().copy.open, "Import with master open should open CopyDialog immediately");
    assert_eq!(harness.state().copy.ticked_targets(), vec![flagged], "only the clicked child is ticked");
}

/// The Import dialog must be drawn on the Overview itself, not only held open in state: the
/// whole flow (dialog, review, write) runs from the Overview and ends with a clean row.
#[test]
fn import_on_overview_shows_the_dialog_and_writes_through_the_review() {
    let scratch = Scratch::new("ovs-int-import-visible");
    let (master, _clean, flagged) = integrity_mapset(&scratch);
    let objects_before = fs::read_to_string(&flagged).unwrap().lines().skip_while(|l| *l != "[HitObjects]").skip(1).filter(|l| !l.trim().is_empty()).count();
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, master);
    settle_overview(&mut harness);

    harness.get_by_label("Import master hitsounds: Flagged").click();
    harness.run_steps(3);
    assert_eq!(harness.state().overview.screen, Screen::Overview, "Import stays on the Overview");
    assert!(harness.query_all_by_label("Import master hitsounds").count() >= 1, "the Import dialog's heading renders on the Overview");
    harness.get_by_label("Review output").click();
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.app.output_review().is_some());
    harness.run_steps(2);
    harness.get_by_label("Write files").click();
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.app.output_review().is_none());
    assert!(harness.state().app.error().is_none(), "Import writes with no error: {:?}", harness.state().app.error());
    step_until(&mut harness, Duration::from_secs(10), |n| {
        n.app.mapset_overview().rows.iter().any(|r| same_path(&r.path, &flagged) && matches!(&r.integrity, RowIntegrity::Report(rep) if rep.is_clean()))
    });
    let objects_after = fs::read_to_string(&flagged).unwrap().lines().skip_while(|l| *l != "[HitObjects]").skip(1).filter(|l| !l.trim().is_empty()).count();
    assert_eq!(objects_after, objects_before, "Import never adds or removes hit objects");
}

/// Opening another difficulty under the Import dialog (row double-click or Enter) closes the
/// dialog, so Review output never plans from a source other than the master.
#[test]
fn opening_another_row_under_the_import_dialog_closes_it() {
    let scratch = Scratch::new("ovs-int-import-switch");
    let (master, clean, _flagged) = integrity_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, master);
    settle_overview(&mut harness);

    harness.get_by_label("Import master hitsounds: Flagged").click();
    harness.run_steps(3);
    assert!(harness.state().copy.open);
    harness.state_mut().overview_open(clean.clone(), 500.0);
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.document().is_some_and(|d| same_path(&d.path, &clean)) && !n.app.is_busy());
    harness.run_steps(3);
    assert!(!harness.state().copy.open, "the Import dialog closes when its master is no longer open");
    assert!(harness.query_all_by_label("Import master hitsounds").next().is_none(), "no Import heading is drawn");
}

/// The amber badge opens the findings list; a double-click on a finding of another difficulty
/// opens that difficulty in the editor at the finding's time.
#[test]
fn findings_popup_lists_the_missing_clap_and_double_click_opens_that_time() {
    let scratch = Scratch::new("ovs-int-findings");
    let (master, _clean, flagged) = integrity_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, master);
    settle_overview(&mut harness);

    harness.get_by_label_contains("Integrity Flagged:").click();
    // Past egui's 0.3 s double-click window, so the badge click and the two below are no triple-click.
    harness.run_steps(30);
    assert!(harness.state().overview.integrity.open_findings.as_ref().is_some_and(|p| same_path(p, &flagged)), "the badge opens the list");
    let at = harness.get_by_label_contains("[Missing]").rect().center();
    super::overview_screen::click_at(&mut harness, at, 2);
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.document().is_some_and(|d| same_path(&d.path, &flagged)) && !n.app.is_busy());
    harness.run_steps(3);
    assert_eq!(harness.state().overview.screen, Screen::Editor, "the double-click opens the difficulty in the editor");
    let playhead = harness.state().app.visual_position_ms();
    assert!((playhead - 1000.0).abs() < 1.0, "the playhead sits on the finding at 1000 ms: {playhead}");
}

#[test]
fn master_tag_menu_picks_another_master_and_rechecks() {
    let scratch = Scratch::new("ovs-int-pick");
    let (master, clean, _flagged) = integrity_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, master.clone());
    settle_overview(&mut harness);

    harness.get_by_label(crate::overview_screen::integrity::MASTER_MENU).click();
    harness.run_steps(2);
    harness.get_by_label("Clean").click();
    harness.run_steps(2);
    let picked = harness.state().app.mapset_master().clone();
    assert!(matches!(&picked, MasterPick::User(p) if same_path(p, &clean)), "Clean is the user's master: {picked:?}");
    settle_overview(&mut harness);
    let old = harness.state().app.mapset_overview().rows.iter().find(|r| same_path(&r.path, &master)).map(|r| r.integrity.clone());
    assert!(matches!(old, Some(RowIntegrity::Report(_))), "the old master is now checked against Clean: {old:?}");
}

#[test]
fn no_master_badge_opens_the_picker_and_picking_rechecks() {
    let scratch = Scratch::new("ovs-int-ambiguous");
    let set = scratch.path("mapset");
    fs::create_dir_all(&set).unwrap();
    let objects = "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:";
    write_osu(&set, "Hitsounds", objects);
    let second = canonical(&write_osu(&set, "Hitsounds 2", objects));
    let hard = canonical(&write_osu(&set, "Hard", "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:"));
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hard.clone());
    settle_overview(&mut harness);
    assert!(matches!(harness.state().app.mapset_master(), MasterPick::Ambiguous(_)), "two hitsound difficulties: no master yet");
    assert!(harness.query_by_label(crate::overview_screen::integrity::MASTER_MENU).is_none(), "no Master tag without a master");

    harness.get_by_label("Integrity Hard: Pick a master difficulty to compare").click();
    harness.run_steps(2);
    harness.get_by_label("Hitsounds 2").click();
    harness.run_steps(2);
    let picked = harness.state().app.mapset_master().clone();
    assert!(matches!(&picked, MasterPick::User(p) if same_path(p, &second)), "Hitsounds 2 is the user's master: {picked:?}");
    settle_overview(&mut harness);
    let hard_row = harness.state().app.mapset_overview().rows.iter().find(|r| same_path(&r.path, &hard)).map(|r| r.integrity.clone());
    assert!(matches!(hard_row, Some(RowIntegrity::Report(_))), "Hard is checked against the picked master: {hard_row:?}");
}

#[test]
fn master_tag_menu_imports_into_every_flagged_child() {
    let scratch = Scratch::new("ovs-int-import-all");
    let (master, _clean, flagged) = integrity_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, master);
    settle_overview(&mut harness);

    harness.get_by_label(crate::overview_screen::integrity::MASTER_MENU).click();
    harness.run_steps(2);
    harness.get_by_label("Import into all flagged (1)…").click();
    harness.run_steps(3);
    assert!(harness.state().copy.open, "Import into all flagged opens the Copy review");
    assert_eq!(harness.state().copy.ticked_targets(), vec![flagged], "only the flagged child is ticked, never Clean");
}

#[test]
fn import_from_child_while_child_open_opens_master_first_then_dialog() {
    let scratch = Scratch::new("ovs-int-import-switch");
    let (master, _clean, flagged) = integrity_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, flagged);
    settle_overview(&mut harness);

    harness.get_by_label("Import master hitsounds: Flagged").click();
    step_until(&mut harness, Duration::from_secs(10), |n| n.copy.open);
    assert_eq!(harness.state().app.document().map(|d| d.path.clone()), Some(master));
    assert!(harness.state().overview.integrity.pending_import.is_none());
}

/// The open difficulty has unsaved edits: Import asks to save first. Cancel drops the pending
/// import; Discard opens the master and then the Import dialog.
#[test]
fn import_with_unsaved_open_child_waits_for_the_save_prompt() {
    let scratch = Scratch::new("ovs-int-import-dirty");
    let (master, clean, flagged) = integrity_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, clean);
    settle_overview(&mut harness);
    let lanes = harness.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lanes).any(|row| harness.state_mut().app.toggle_step_hit(row, 1500.0)));
    assert!(harness.state().app.is_dirty());
    settle_overview(&mut harness);

    harness.get_by_label("Import master hitsounds: Flagged").click();
    harness.run_steps(6);
    assert!(harness.state().app.has_pending_open(), "the save prompt asks first");
    assert!(harness.state().overview.integrity.pending_import.is_some(), "the import waits while the prompt shows");
    harness.state_mut().app.clear_pending_open();
    harness.run_steps(6);
    assert!(harness.state().overview.integrity.pending_import.is_none(), "Cancel drops the pending import");
    assert!(!harness.state().copy.open);

    harness.get_by_label("Import master hitsounds: Flagged").click();
    harness.run_steps(6);
    assert!(harness.state().overview.integrity.pending_import.is_some());
    harness.state_mut().app.discard_and_open();
    step_until(&mut harness, Duration::from_secs(10), |n| n.copy.open);
    assert_eq!(harness.state().app.document().map(|d| d.path.clone()), Some(master));
    assert_eq!(harness.state().copy.ticked_targets(), vec![flagged]);
}

#[test]
fn pending_import_cleared_when_overview_hidden() {
    let scratch = Scratch::new("ovs-int-clear-pending");
    let (master, _clean, flagged) = integrity_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, flagged.clone());
    settle_overview(&mut harness);

    harness.state_mut().overview.integrity.pending_import = Some(crate::overview_screen::integrity::PendingImport { master, targets: vec![flagged], idle: 0 });
    harness.state_mut().overview.screen = Screen::Editor;
    harness.run_steps(2);
    assert!(harness.state().overview.integrity.pending_import.is_none());
}
