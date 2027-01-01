//! Where to, on top of the Export window: what each place writes, and that a look changes nothing.

use super::project_file::shoot;
use super::{
    CRAMPED_SIZE, Scratch, assert_label_in_viewport, build_harness, build_harness_with_size, click_menu_item, click_submenu_item, copy_synthetic_multi_diff,
    open_copied_map, settle_jobs, step_until,
};
use crate::Native;
use crate::export::places::Place;
use crate::export::smoke::{ONE, export, ready};
use crate::prompts::EXPORT_OSZ_PICK_FOR_TEST;
use dawsu_application::ExportWriteMode;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const TABS: [&str; 4] = ["My difficulties", ".osz file", "Hitsound-only folder", "MIDI file"];

fn pick(path: &Path) {
    EXPORT_OSZ_PICK_FOR_TEST.with(|slot| *slot.borrow_mut() = Some(path.to_owned()));
}

fn files(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let paths = fs::read_dir(folder).unwrap().flatten().map(|entry| entry.path()).filter(|path| path.is_file());
    paths.map(|path| (path.clone(), fs::read(path).unwrap())).collect()
}

fn is_on(h: &Harness<'_, Native>, name: &str) -> bool {
    h.get_by_label(&format!("Include {name}")).accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
}

/// Opens the window at My difficulties, goes to each place and closes it there.
fn look_at_each(h: &mut Harness<'_, Native>) {
    for tab in TABS {
        settle_jobs(h, "the job before");
        h.get_by_role_and_label(Role::Button, "Export…").click();
        h.run_steps(3);
        assert!(h.state().export.open && h.state().export.place() == Place::Difficulties);
        h.get_by_label(tab).click();
        // Longer than a check waits for the next change.
        h.run_steps(5);
        std::thread::sleep(Duration::from_millis(350));
        step_until(h, Duration::from_secs(10), |n| !n.app.export_status().running && !n.app.export_status().waiting);
        h.run_steps(5);
        h.key_press(eframe::egui::Key::Escape);
        h.run_steps(3);
        assert!(!h.state().export.open);
    }
}

#[test]
fn a_look_at_each_place_changes_no_file_and_not_what_save_exports() {
    for (looks, chosen) in [(true, false), (true, true), (false, true)] {
        let scratch = Scratch::new("export-places-look");
        let (source, hard) = copy_synthetic_multi_diff(&scratch);
        let easy = hard.with_file_name("dawsu! - Journey (Tests) [Easy].osu");
        fs::write(&easy, fs::read_to_string(&hard).unwrap().replace("Version:Hard", "Version:Easy")).unwrap();
        let mut h = build_harness(&scratch);
        open_copied_map(&mut h, source.clone());
        settle_jobs(&mut h, "the open");
        if chosen {
            // Only [Hard] is on, and Ctrl+S exports too.
            let target = h.state().app.export_targets().into_iter().filter(|path| path.file_name() == hard.file_name()).collect();
            let mut options = h.state().app.document().unwrap().export_choices().cloned().unwrap_or_default().options(target);
            options.slider_audio = true;
            h.state_mut().app.request_export_preview(options).unwrap();
            h.state_mut().app.cancel_export_preview();
            h.state_mut().app.set_export_on_save(true);
        }
        h.state_mut().app.save_session().unwrap();
        let (sessions, mapset) = (files(&scratch.path("data").join("projects")), files(source.parent().unwrap()));
        if looks {
            look_at_each(&mut h);
            h.state_mut().app.save_session().unwrap();
            assert_eq!(files(&scratch.path("data").join("projects")), sessions, "the map's own file, with choices: {chosen}");
            assert_eq!(files(source.parent().unwrap()), mapset);
        }
        if chosen {
            let before = [fs::read(&easy).unwrap(), fs::read(&hard).unwrap()];
            h.state_mut().app.command("selectAll");
            h.state_mut().app.selection_volume(40, false);
            h.state_mut().app.save();
            step_until(&mut h, Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.exports_after_save());
            assert!(h.state().app.status().contains("exported to 1 difficulty"), "{}", h.state().app.status());
            assert_eq!(fs::read(&easy).unwrap(), before[0], "it stays switched off");
            assert_ne!(fs::read(&hard).unwrap(), before[1]);
        }
    }
}

/// [Hard] is no [Hitsounds], so an .osz and a folder have its sounds only where it was exported to.
#[test]
fn an_osz_has_the_saved_map_until_this_difficulty_was_exported_to_another() {
    let scratch = Scratch::new("export-places-osz");
    let (source, hard) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, hard.clone());
    settle_jobs(&mut h, "the open");
    let (direct, window) = (scratch.path("direct.osz"), scratch.path("window.osz"));
    h.state_mut().app.request_export_osz(direct.clone());
    settle_jobs(&mut h, "the .osz without the window");
    click_submenu_item(&mut h, "File", "Export more", "Export .osz…");
    ready(&mut h, "Export .osz…");
    assert!(!is_on(&h, "Hitsounds"));
    shoot(&mut h, "place-osz-saved-map");
    pick(&window);
    export(&mut h, "Export .osz…");
    settle_jobs(&mut h, "the .osz");
    assert_eq!(fs::read(&window).unwrap(), fs::read(&direct).unwrap(), "byte for byte");

    let before = fs::read(&source).unwrap();
    h.state_mut().app.command("selectAll");
    h.state_mut().app.selection_volume(40, false);
    h.get_by_role_and_label(Role::Button, "Export…").click();
    ready(&mut h, ONE);
    assert!(h.query_by_label("Writes Hitsounds, then saves [Hard]. Changed files are backed up first.").is_some());
    export(&mut h, ONE);
    step_until(&mut h, Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.saves_after_export());
    settle_jobs(&mut h, "the export and the Save");
    assert_ne!(fs::read(&source).unwrap(), before);
    for (tab, on) in [(".osz file", true), ("Hitsound-only folder", true), ("My difficulties", true)] {
        click_menu_item(&mut h, "File", "Export…");
        h.get_by_label(tab).click();
        h.run_steps(3);
        step_until(&mut h, Duration::from_secs(10), |n| n.app.has_export_records());
        h.run_steps(3);
        assert_eq!(is_on(&h, "Hitsounds"), on, "{tab}");
        h.key_press(eframe::egui::Key::Escape);
        h.run_steps(3);
    }

    // The next time File > Export… opens at the folder, because an Export went there.
    let kept = |h: &Harness<'_, Native>| h.state().app.document().unwrap().export_choices().unwrap().write_mode;
    assert_eq!(kept(&h), ExportWriteMode::Direct, "a look does not count");
    click_menu_item(&mut h, "File", "Export…");
    h.get_by_label("Hitsound-only folder").click();
    ready(&mut h, ONE);
    export(&mut h, ONE);
    settle_jobs(&mut h, "the folder");
    assert_eq!(kept(&h), ExportWriteMode::HitsoundOnly);

    // The other way round nothing was exported.
    open_copied_map(&mut h, source);
    h.state_mut().app.set_hs_mode(false);
    settle_jobs(&mut h, "the other difficulty");
    click_submenu_item(&mut h, "File", "Export more", "Export .osz…");
    ready(&mut h, "Export .osz…");
    assert!(!is_on(&h, "Hard"));
}

#[test]
fn the_midi_place_writes_the_file_of_before_and_everything_fits_a_small_window() {
    let scratch = Scratch::new("export-places-midi");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut h, source);
    settle_jobs(&mut h, "the open");
    h.get_by_role_and_label(Role::Button, "Export…").click();
    ready(&mut h, ONE);
    h.get_by_label("Settings").click();
    h.run_steps(5);
    for (tab, button, says) in [
        (TABS[0], ONE, "Writes Hard. Changed files are backed up first."),
        (TABS[1], "Export .osz…", "Puts the whole mapset into one .osz file, with these hits in Hard. Your mapset stays as it is."),
        (TABS[2], ONE, "Writes Hard with the song and the sounds into a folder of its own. Your mapset stays as it is."),
        (TABS[3], "Export MIDI…", "All hits of [Hitsounds] go as notes into one MIDI file, also the ones that are not saved yet. Your mapset stays as it is."),
    ] {
        h.get_by_label(tab).click();
        ready(&mut h, button);
        for label in TABS.into_iter().chain([button, says]) {
            assert_label_in_viewport(&h, label, tab);
        }
        shoot(&mut h, &format!("place-{}", tab.replace(['.', ' '], "")));
    }
    assert!(h.query_by_label("Include Hard").is_none() && h.query_by_label("Settings").is_none(), "MIDI has no list and no settings");

    let (direct, window) = (scratch.path("direct.mid"), scratch.path("window.mid"));
    h.state().app.export_midi(&direct).unwrap();
    pick(&window);
    export(&mut h, "Export MIDI…");
    assert_eq!(fs::read(&window).unwrap(), fs::read(&direct).unwrap());
    assert!(h.query_by_label_contains("notes written to window.mid.").is_some());

    // File > Export… goes back to the last place, and the button at the top to the difficulties.
    click_menu_item(&mut h, "File", "Export…");
    assert_eq!(h.state().export.place(), Place::Midi);
    h.key_press(eframe::egui::Key::Escape);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Export…").click();
    ready(&mut h, ONE);
    assert!(h.query_by_label("Settings").is_some());

    // Opened at the MIDI file, the other places are checked too.
    h.get_by_label(TABS[3]).click();
    h.run_steps(3);
    h.key_press(eframe::egui::Key::Escape);
    h.run_steps(3);
    click_menu_item(&mut h, "File", "Export…");
    assert_eq!(h.state().export.place(), Place::Midi);
    std::thread::sleep(Duration::from_millis(350));
    h.run_steps(5);
    h.get_by_label(TABS[0]).click();
    ready(&mut h, ONE);
}
