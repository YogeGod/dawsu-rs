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
