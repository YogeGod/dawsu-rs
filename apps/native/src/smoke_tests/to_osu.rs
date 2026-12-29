//! Export to osu! on screen: how it differs from Export…, what it lists, and the two file windows.

use super::project_file::{WAIT, bookmark, says, shoot, with_project};
use super::{build_harness, click_menu_item, copy_synthetic_multi_diff, open_copied_map, open_menu, step_until};
use crate::Native;
use crate::export::smoke::{ONE, export, ready};
use crate::to_osu::{AGREE, PICK_FOR_TEST, USE_PROJECT};
use dawsu_test_support::Scratch;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;

const EXPORT: &str = "Export to osu!";
/// Its row in the File menu.
const ROW: &str = "Export to osu!…";

/// A 16-bit mono WAV of 200 equal samples.
fn wave(value: i16) -> Vec<u8> {
    dawsu_test_support::wav16(48_000, 1, &[value; 200])
}

fn checked(harness: &mut Harness<'_, Native>) {
    step_until(harness, WAIT, |n| n.app.to_osu().is_some_and(|window| !window.is_checking() && (window.plan().is_some() || window.error().is_some())));
    harness.run_steps(2);
}

/// The map in osu! that the project was made from.
fn osu_folder(harness: &Harness<'_, Native>) -> PathBuf {
    harness.state().app.to_osu().unwrap().folder().unwrap().to_path_buf()
}

#[test]
fn export_in_a_project_lists_every_difficulty_and_writes_them() {
    let scratch = Scratch::new("kittest-to-osu");
    let (mut harness, _) = with_project(&scratch);
    // Later, osu! has another sound of this name.
    std::fs::write(harness.state().app.document().unwrap().path.with_file_name("drum-hitfinish.wav"), wave(100)).unwrap();
    bookmark(&mut harness.state_mut().app);
    click_menu_item(&mut harness, "File", ROW);
    assert!(!harness.state().export.open, "not the window that copies to other difficulties");
    assert!(says(&harness, "unsaved changes"));
    shoot(&mut harness, "to-osu-unsaved");
    harness.state_mut().app.save();
    checked(&mut harness);

    // In osu!, a clap is gone, a circle moved, another one is new, and there is a new difficulty.
    let osu = osu_folder(&harness);
    let map = osu.join("dawsu! - Journey (Tests) [Hitsounds].osu");
    let text = std::fs::read_to_string(&map).unwrap();
    std::fs::write(osu.join("own.osu"), text.replace("Version:Hitsounds", "Version:Insane")).unwrap();
    let theirs = text.replace("256,192,1000,1,8,", "256,192,1000,1,0,").replace("256,192,2500,", "256,192,2700,");
    std::fs::write(&map, format!("{}\n64,64,9000,1,0,0:0:0:0:\n", theirs.trim_end())).unwrap();
    std::fs::write(osu.join("drum-hitfinish.wav"), wave(200)).unwrap();
    harness.state_mut().app.check_to_osu_again();
    checked(&mut harness);
    // The missing clap is a change of the mapper, which stays until the project gets the say.
    assert!(says(&harness, "hitsounds changed in osu!, stays as it is") && says(&harness, "1 hit changed in osu! stays."));
    shoot(&mut harness, "to-osu-newer");
    harness.get_by_role_and_label(Role::Button, USE_PROJECT).click();
    harness.run_steps(2);
    checked(&mut harness);
    assert!(says(&harness, "The hitsounds changed in osu! will be replaced.") && says(&harness, "Keep them"));
    assert!(says(&harness, "gets only the hitsounds") && says(&harness, "1 hit without an object there"));
    assert!(says(&harness, "only in osu!, stays as it is"));
    assert!(says(&harness, "different in osu!") && says(&harness, "drum-hitfinish.wav"));
    assert!(says(&harness, "Insane stays as it is, but these sounds change in it"));
    assert!(!harness.state().app.can_export_to_osu(), "the mapper has to agree first");
    shoot(&mut harness, "to-osu-plan");

    // A difficulty that is off keeps its hitsounds. The list stays while a switch is checked.
    for on in [false, true] {
        harness.get_by_role_and_label(Role::CheckBox, "Include Hitsounds").click();
        for _ in 0..4 {
            harness.run_steps(1);
            assert!(harness.query_by_label("Include Hard").is_some());
        }
        checked(&mut harness);
        assert_eq!(says(&harness, "gets only the hitsounds"), on);
    }

    harness.get_by_role_and_label(Role::CheckBox, AGREE).click();
    harness.run_steps(2);
    checked(&mut harness);
    harness.get_by_role_and_label(Role::Button, EXPORT).click();
    harness.run_steps(2);
    step_until(&mut harness, WAIT, |n| n.app.to_osu().is_some_and(|window| window.done().is_some()));
    checked(&mut harness);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert_eq!(harness.state().app.to_osu().unwrap().plan().unwrap().changed_difficulties(), 0);
    let after = std::fs::read_to_string(&map).unwrap();
    assert!(after.contains("64,64,9000,1,0,") && after.contains("256,192,1000,1,8,") && after.contains("256,192,2700,"), "{after}");
    assert_eq!(std::fs::read(osu.join("drum-hitfinish.wav")).unwrap(), wave(100));
    shoot(&mut harness, "to-osu-done");
    harness.key_press(eframe::egui::Key::Escape);
    harness.run_steps(3);
    assert!(harness.state().app.to_osu().is_none(), "Escape closes it");
}

#[test]
fn a_moved_map_asks_for_its_folder() {
    let scratch = Scratch::new("kittest-to-osu-folder");
    let (mut harness, _) = with_project(&scratch);
    harness.state_mut().app.open_to_osu();
    let osu = osu_folder(&harness);
    harness.state_mut().app.close_to_osu();
    let moved = osu.with_file_name("moved");
    std::fs::rename(&osu, &moved).unwrap();
    harness.state_mut().app.open_to_osu();
    harness.run_steps(3);
    assert!(says(&harness, "does not know where this map is"));
    shoot(&mut harness, "to-osu-folder");
    PICK_FOR_TEST.with(|pick| *pick.borrow_mut() = Some(moved.clone()));
    harness.get_by_role_and_label(Role::Button, "Choose folder…").click();
    harness.run_steps(2);
    checked(&mut harness);
    assert_eq!(osu_folder(&harness), moved.canonicalize().unwrap());
    assert!(harness.state().app.can_export_to_osu());
}

#[test]
fn a_map_becomes_a_project_and_its_export_goes_to_osu() {
    let scratch = Scratch::new("kittest-save-project-as");
    let (_, hard) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard);
    harness.state_mut().open_export();
    harness.run_steps(2);
    assert!(harness.state().export.open && harness.state().app.to_osu().is_none(), "a normal map exports to its other difficulties");
    harness.state_mut().export.open = false;
    harness.run_steps(2);
    open_menu(&mut harness, "File");
    assert!(harness.query_by_label(ROW).is_none(), "only a project has it");
    harness.key_press(eframe::egui::Key::Escape);
    harness.run_steps(2);

    harness.state_mut().pick_and_save_project();
    assert!(!harness.state().app.is_busy(), "the file window was cancelled");
    let target = scratch.path("Mine.dawsuhs");
    PICK_FOR_TEST.with(|pick| *pick.borrow_mut() = Some(target.clone()));
    harness.state_mut().pick_and_save_project();
    step_until(&mut harness, WAIT, |n| n.app.project_file().is_some() && !n.app.is_busy());
    assert!(target.is_file());
    click_menu_item(&mut harness, "File", ROW);
    checked(&mut harness);
    assert!(harness.state().app.can_export_to_osu());
}

/// The files of the map in osu!.
fn in_osu(scratch: &Scratch) -> Vec<(PathBuf, Vec<u8>)> {
    let entries = std::fs::read_dir(scratch.path("mapset")).unwrap().map(|entry| entry.unwrap().path());
    let mut files: Vec<_> = entries.filter(|path| path.is_file()).map(|path| (path.clone(), std::fs::read(path).unwrap())).collect();
    files.sort();
    files
}

#[test]
fn export_in_a_project_copies_to_its_other_difficulties_and_leaves_osu_alone() {
    let scratch = Scratch::new("kittest-export-in-project");
    let (mut harness, _) = with_project(&scratch);
    let hard = harness.state().app.document().unwrap().path.clone();
    let source = hard.with_file_name("dawsu! - Journey (Tests) [Hitsounds].osu");
    open_copied_map(&mut harness, source.clone());
    step_until(&mut harness, WAIT, |n| !n.app.is_busy() && n.app.document().is_some_and(|open| open.path == source));
    harness.run_steps(3);
    let (osu, before) = (in_osu(&scratch), std::fs::read(&hard).unwrap());

    // The button at the top, the command and the menu open the same window.
    let opened = |harness: &mut Harness<'_, Native>, by: &str| {
        harness.run_steps(3);
        assert!(harness.state().export.open && harness.state().app.to_osu().is_none(), "{by}");
        harness.key_press(eframe::egui::Key::Escape);
        harness.run_steps(3);
        assert!(!harness.state().export.open, "{by}");
        step_until(harness, WAIT, |n| !n.app.is_busy());
    };
    harness.get_by_role_and_label(Role::Button, "Export…").click();
    opened(&mut harness, "the button at the top");
    harness.state_mut().app.command("reviewOutput");
    opened(&mut harness, "the command");
    harness.state_mut().app.check_project_now();
    assert!(!harness.state().app.is_dirty(), "looking changes nothing");

    click_menu_item(&mut harness, "File", "Export…");
    ready(&mut harness, ONE);
    assert!(says(&harness, "Writes into the difficulties in Journey.dawsuhs.") && says(&harness, "The map in osu! stays as it is."));
    shoot(&mut harness, "export-in-project");
    export(&mut harness, ONE);
    step_until(&mut harness, WAIT, |n| !n.app.is_busy());
    assert_ne!(std::fs::read(&hard).unwrap(), before, "written inside the project");
    assert!(harness.state().app.is_dirty(), "and not saved yet");
    assert_eq!(in_osu(&scratch), osu);

    click_menu_item(&mut harness, "File", ROW);
    assert!(says(&harness, "unsaved changes") && !harness.state().app.can_export_to_osu());
    harness.state_mut().app.save();
    checked(&mut harness);
    assert!(harness.state().app.can_export_to_osu());
    assert_eq!(in_osu(&scratch), osu, "nothing goes there before the click");
    harness.get_by_role_and_label(Role::Button, EXPORT).click();
    harness.run_steps(2);
    step_until(&mut harness, WAIT, |n| n.app.to_osu().is_some_and(|window| window.done().is_some()));
    assert_ne!(in_osu(&scratch), osu);
}
