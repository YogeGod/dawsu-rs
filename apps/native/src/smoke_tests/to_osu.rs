//! Export to osu! on screen: which window Export… opens, what it lists, and the two file windows.

use super::project_file::{WAIT, bookmark, shoot, with_project};
use super::{build_harness, copy_synthetic_multi_diff, open_copied_map, step_until};
use crate::Native;
use crate::to_osu::{AGREE, PICK_FOR_TEST, USE_PROJECT};
use dawsu_test_support::Scratch;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;

const EXPORT: &str = "Export to osu!";

/// A 16-bit mono WAV of 200 equal samples.
fn wave(value: i16) -> Vec<u8> {
    let mut wav = b"RIFF\xb4\x01\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x90\x01\0\0".to_vec();
    wav.extend((0..200).flat_map(|_| value.to_le_bytes()));
    wav
}

fn checked(harness: &mut Harness<'_, Native>) {
    step_until(harness, WAIT, |n| n.app.to_osu().is_some_and(|window| !window.is_checking() && (window.plan().is_some() || window.error().is_some())));
    harness.run_steps(2);
}

fn says(harness: &Harness<'_, Native>, text: &str) -> bool {
    harness.query_all_by_label_contains(text).next().is_some()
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
    harness.state_mut().open_export();
    harness.run_steps(3);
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
    harness.state_mut().open_export();
    let osu = osu_folder(&harness);
    harness.state_mut().app.close_to_osu();
    let moved = osu.with_file_name("moved");
    std::fs::rename(&osu, &moved).unwrap();
    harness.state_mut().open_export();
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

    harness.state_mut().pick_and_save_project();
    assert!(!harness.state().app.is_busy(), "the file window was cancelled");
    let target = scratch.path("Mine.dawsuhs");
    PICK_FOR_TEST.with(|pick| *pick.borrow_mut() = Some(target.clone()));
    harness.state_mut().pick_and_save_project();
    step_until(&mut harness, WAIT, |n| n.app.project_file().is_some() && !n.app.is_busy());
    assert!(target.is_file());
    harness.state_mut().open_export();
    checked(&mut harness);
    assert!(harness.state().app.can_export_to_osu());
}
