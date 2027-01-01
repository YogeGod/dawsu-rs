//! The Export window in the real app, from opening it to the message after it closes.

use crate::Native;
use crate::smoke_tests::{
    CRAMPED_SIZE, assert_label_in_viewport, build_harness, build_harness_with_size, click_menu_item, copy_synthetic_multi_diff, open_copied_map, step_until,
};
use dawsu_application::ExportWriteMode;
use dawsu_foundation::safe_write::write_new;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_test_support::{Scratch, wav16};
use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Export's button for a map with one other difficulty.
pub(crate) const ONE: &str = "Export to 1 difficulty";

/// Waits for the job after an open or a write. "Export…" in the menu is grey until then.
fn settle(harness: &mut Harness<'_, Native>) {
    step_until(harness, Duration::from_secs(10), |native| !native.app.is_busy());
    harness.run_steps(3);
}

/// The message over the editor. The status bar has key hints again once nothing runs.
fn announces(harness: &mut Harness<'_, Native>, text: &str) {
    assert_eq!((harness.state().app.error(), harness.state().app.status()), (None, text));
    settle(harness);
    assert_eq!(harness.query_all_by_label(text).count(), 1, "the message over the editor says {text:?}");
}

/// Opens the window and waits for its check.
pub(crate) fn open_export(harness: &mut Harness<'_, Native>) {
    settle(harness);
    click_menu_item(harness, "File", "Export…");
    ready(harness, ONE);
}

/// A mapset open in the window with a default soft clap drawn on the hit of a custom hitnormal: osu!
/// needs a sample mix there. Also its folder and its other difficulty.
pub(crate) fn map_with_a_default_copy(scratch: &Scratch) -> (Harness<'static, Native>, PathBuf, PathBuf) {
    const HEAD: &str = "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Journey\nArtist:dawsu!\nCreator:Tests\nVersion:DIFF\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let source = mapset.join("dawsu! - Journey (Tests) [Hitsounds].osu");
    let target = mapset.join("dawsu! - Journey (Tests) [Hard].osu");
    // 1000 ms: the mapset's own hitnormal at index 3; 2000 ms: a default soft clap (index 1).
    let hits = "256,192,1000,1,0,1:0:3:100:\n256,192,2000,1,8,2:2:1:100:\n";
    write_new(&source, format!("{}{hits}", HEAD.replace("DIFF", "Hitsounds")).as_bytes()).unwrap();
    let circles = "128,192,1000,1,0,0:0:0:0:\n384,192,2000,1,0,0:0:0:0:\n";
    write_new(&target, format!("{}{circles}", HEAD.replace("DIFF", "Hard")).as_bytes()).unwrap();
    write_new(&mapset.join("normal-hitnormal3.wav"), &wav16(48_000, 1, &[0x2000; 2])).unwrap();

    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, source);
    let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
    let row = harness.state().app.document().unwrap().composer.lanes.iter().position(|lane| *lane == clap).expect("soft clap lane");
    harness.state_mut().app.set_insert_volume(100);
    assert_eq!(harness.state_mut().app.paint_hits_on_lane(row, 1000.0, 1000.0), 1);
    (harness, mapset, target)
}

/// Opens the first difficulty's row, for a picture.
pub(crate) fn open_first_row(harness: &mut Harness<'_, Native>) {
    let native = harness.state_mut();
    native.export.open_row = native.app.export_targets().first().cloned();
    harness.run_steps(5);
}

/// Steps until the button `label` can be clicked.
pub(crate) fn ready(harness: &mut Harness<'_, Native>, label: &str) {
    // A change just made is seen first, or the button is still the one from before it.
    harness.run_steps(3);
    let deadline = Instant::now() + Duration::from_secs(60);
    while harness.query_by_role_and_label(Role::Button, label).is_none_or(|button| button.accesskit_node().is_disabled()) {
        let status = harness.state().app.export_status();
        assert!(Instant::now() < deadline, "{label:?} never got ready: {:?} {:?}", status.error, status.write_error);
        harness.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    harness.run_steps(3);
}

/// Clicks Export and waits until the window has closed after a good write.
pub(crate) fn export(harness: &mut Harness<'_, Native>, label: &str) {
    harness.get_by_role_and_label(Role::Button, label).click();
    harness.run_steps(3);
    step_until(harness, Duration::from_secs(10), |native| !native.export.open || native.export.error.is_some());
    harness.run_steps(3);
    assert!(!harness.state().export.open, "{:?}", harness.state().export.error);
}

fn shows(harness: &Harness<'_, Native>, texts: &[&str]) {
    for text in texts {
        assert!(harness.query_all_by_label(text).next().is_some(), "the window shows {text:?}");
    }
}

#[test]
fn from_opening_the_window_to_the_message_after_it() {
    let scratch = Scratch::new("kittest-export-journey");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let before = fs::read(&target).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);

    open_export(&mut harness);
    shows(&harness, &["Export hitsounds", "from [Hitsounds] · 4 hits", "Hard", "✓ all 4 hits", "New hitsound difficulty", "off"]);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().export.open, "Escape closes the window");
    assert_eq!(fs::read(&target).unwrap(), before, "and writes nothing");

    open_export(&mut harness);
    harness.get_by_label("Include Hard").click();
    harness.run_steps(3);
    shows(&harness, &["off, keeps its own hitsounds", "Switch on a difficulty first"]);
    assert!(harness.get_by_role_and_label(Role::Button, "Export").accesskit_node().is_disabled());
    harness.get_by_label("Include Hard").click();
    ready(&mut harness, ONE);
    export(&mut harness, ONE);

    announces(&mut harness, "Exported to 1 difficulty.");
    let written = fs::read_to_string(&target).unwrap();
    assert_ne!(written.as_bytes(), before);
    assert!(written.contains("Version:Hard") && written.contains("[HitObjects]"));

    // Once more: there is nothing to write, and a message says that too.
    open_export(&mut harness);
    export(&mut harness, ONE);
    announces(&mut harness, "Nothing new to export. 1 difficulty already up to date.");
}

/// Makes the next check fail, until the file is gone.
fn break_the_check(scratch: &Scratch, target: &Path) -> std::path::PathBuf {
    let record = dawsu_application::export_manifest::manifest_path(&scratch.path("data"), target.parent().unwrap());
    fs::create_dir_all(record.parent().unwrap()).unwrap();
    fs::write(&record, b"{ not json").unwrap();
    record
}

/// A failed check shows no old result, and Try again only checks: the mapper has not seen what
/// Export would do yet.
#[test]
fn try_again_after_a_failed_check_writes_nothing() {
    let scratch = Scratch::new("kittest-export-check-failed");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let before = fs::read(&target).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    open_first_row(&mut harness);

    let record = break_the_check(&scratch, &target);
    harness.state_mut().export.choices.copy_volumes ^= true;
    harness.run_steps(3);
    assert!(harness.get_by_label("▶ Listen").accesskit_node().is_disabled(), "there is nothing to hear before the check is done");
    ready(&mut harness, "Try again");
    assert!(harness.query_by_label("✓ all 4 hits").is_none() && harness.query_by_label("Hits in Hard").is_none(), "no result of the check before it");
    assert!(harness.query_by_label("Checking…").is_none(), "and nothing says that it still runs");

    fs::remove_file(record).unwrap();
    harness.get_by_role_and_label(Role::Button, "Try again").click();
    ready(&mut harness, ONE);
    harness.run_steps(20);
    assert!(harness.state().export.open && harness.state().app.export_status().write_id.is_none());
    shows(&harness, &["✓ all 4 hits"]);
    assert_eq!(fs::read(&target).unwrap(), before);
}

/// Clicks `label` and stops in the frame that starts the write.
fn start_writing(harness: &mut Harness<'_, Native>, label: &str) {
    harness.get_by_role_and_label(Role::Button, label).click();
    step_until(harness, Duration::from_secs(10), |native| native.export.writing.is_some());
}

/// Waits for the write to fail. It mostly ends before the next frame, the one that sees a change
/// made just now.
fn fails_to_write(harness: &mut Harness<'_, Native>) {
    std::thread::sleep(Duration::from_millis(500));
    step_until(harness, Duration::from_secs(10), |native| native.export.writing.is_none());
    let error = harness.state().export.error.clone();
    assert!(error.as_deref().is_some_and(|error| error.contains("export conflicts")), "{error:?}");
}

/// The window ready to write into the hitsound-only folder, where a file of the user is in the way.
/// Also the other difficulty and that file.
fn ready_with_a_conflict(scratch: &Scratch) -> (Harness<'static, Native>, PathBuf, PathBuf) {
    let (source, target) = copy_synthetic_multi_diff(scratch);
    let conflict = scratch.path("data").join("exports").join("mapset-hitsound-only").join(target.file_name().unwrap());
    fs::create_dir_all(conflict.parent().unwrap()).unwrap();
    fs::write(&conflict, b"user file").unwrap();
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    harness.get_by_label("Hitsound-only folder").click();
    ready(&mut harness, ONE);
    (harness, target, conflict)
}

/// The check after a change made while Export writes fails too: its reason is the newer one, and
/// Try again only checks.
#[test]
fn a_failed_check_after_a_failed_write_tells_its_own_reason() {
    let scratch = Scratch::new("kittest-export-both-failed");
    let (mut harness, target, conflict) = ready_with_a_conflict(&scratch);

    start_writing(&mut harness, ONE);
    let record = break_the_check(&scratch, &target);
    harness.state_mut().export.choices.copy_volumes ^= true;
    fails_to_write(&mut harness);
    step_until(&mut harness, Duration::from_secs(10), |native| native.app.export_status().error.is_some());
    harness.run_steps(3);
    assert_eq!(harness.state().export.error, None);
    assert!(harness.query_by_label_contains("Invalid Direct ownership record").is_some() && harness.query_by_label("✓ all 4 hits").is_none());

    fs::remove_file(record).unwrap();
    fs::remove_file(&conflict).unwrap();
    harness.get_by_role_and_label(Role::Button, "Try again").click();
    ready(&mut harness, ONE);
    harness.run_steps(20);
    assert!(harness.state().export.open && !conflict.exists());
}

/// Volume curves of a newer dawsu! are not used. The window and the message after it say so.
#[test]
fn volume_curves_that_are_not_used_are_named() {
    let scratch = Scratch::new("kittest-export-volume-curves");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    // Both files have the same code for the mapset in their names.
    let record = dawsu_application::export_manifest::manifest_path(&scratch.path("data"), target.parent().unwrap());
    let curves = scratch.path("data").join("projects").join(record.file_name().unwrap().to_string_lossy().replace("manifest-", "volume-curves-"));
    fs::create_dir_all(curves.parent().unwrap()).unwrap();
    fs::write(&curves, br#"{"version":2,"curves":{}}"#).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    harness.state_mut().export.choices.apply_volume_envelope = true;
    ready(&mut harness, ONE);
    assert!(curves.is_file());
    assert!(harness.query_by_label_contains("this Export writes no Level curves").is_some());
    export(&mut harness, ONE);
    let status = harness.state().app.status().to_owned();
    assert!(status.contains("this Export writes no Level curves"), "{status}");
    assert_eq!(crate::announce::toast_tone("Exported", &status), "warning");
}

/// A setting changed while Export writes does not hide why the write failed, and is kept with the map.
#[test]
fn a_change_during_the_write_loses_nothing() {
    let scratch = Scratch::new("kittest-export-change-while-writing");
    let (mut harness, _, conflict) = ready_with_a_conflict(&scratch);

    start_writing(&mut harness, ONE);
    harness.state_mut().export.choices.copy_volumes ^= true;
    fails_to_write(&mut harness);

    // The mapper has not seen what the changed setting does, so Try again only checks.
    fs::remove_file(&conflict).unwrap();
    ready(&mut harness, "Try again");
    harness.get_by_role_and_label(Role::Button, "Try again").click();
    ready(&mut harness, ONE);
    assert!(harness.state().export.open && !conflict.exists());
    start_writing(&mut harness, ONE);
    harness.state_mut().export.choices.copy_volumes ^= true;
    let chosen = harness.state().export.choices.clone();
    step_until(&mut harness, Duration::from_secs(10), |native| !native.export.open);
    harness.run_steps(3);
    let kept = harness.state().app.document().unwrap().export_choices().cloned().map(super::Choices::from);
    assert!(kept == Some(chosen), "{kept:?}");
}

/// The folder the window names is the one it writes. A write that fails keeps the window open with
/// the reason, and Try again checks and writes once more.
#[test]
fn a_failed_export_says_why_and_can_be_tried_again() {
    let scratch = Scratch::new("kittest-export-try-again");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let before = fs::read(&target).unwrap();
    let folder = scratch.path("data").join("exports").join("mapset-hitsound-only");
    let conflict = folder.join(target.file_name().unwrap());
    fs::create_dir_all(&folder).unwrap();
    fs::write(&conflict, b"user file").unwrap();

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    harness.get_by_label("Hitsound-only folder").click();
    ready(&mut harness, ONE);
    shows(&harness, &[&crate::prompts::display_path(&folder.to_string_lossy())]);
    harness.get_by_role_and_label(Role::Button, ONE).click();
    step_until(&mut harness, Duration::from_secs(10), |native| native.export.error.is_some());
    harness.run_steps(10);
    let error = harness.state().export.error.clone().unwrap();
    assert!(error.contains("Hitsound-only export conflicts"), "{error}");
    assert_eq!(harness.query_all_by_label(&error).count(), 1, "the reason shows once, in full");
    assert!(harness.state().export.open && harness.query_by_label(ONE).is_none());
    assert_eq!(fs::read(&conflict).unwrap(), b"user file");

    fs::remove_file(&conflict).unwrap();
    export(&mut harness, "Try again");
    assert_eq!(harness.state().app.last_hitsound_only_export(), Some(folder.as_path()));
    assert!(conflict.is_file());
    assert_eq!(fs::read(&target).unwrap(), before, "the mapset stays as it is");
}

/// [Hard] with a green line at 1505 ms, where the skin sounds at 1500 need one of their own.
pub(crate) fn crowd(target: &Path) {
    let text = fs::read_to_string(target).unwrap();
    let crowded = text.replace("0,500,4,1,0,100,1,0\n", "0,500,4,1,2,100,1,0\n1505,-100,4,1,2,100,0,0\n");
    assert_ne!(crowded, text);
    fs::write(target, crowded).unwrap();
}

/// ".osz file" asks where to put it, packs the new hitsounds, and leaves the mapset alone. With every
/// difficulty off it packs the mapset as it is saved.
#[test]
fn the_window_exports_an_osz() {
    let pick = |path: Option<std::path::PathBuf>| crate::prompts::EXPORT_OSZ_PICK_FOR_TEST.with(|slot| *slot.borrow_mut() = path);
    let scratch = Scratch::new("kittest-export-window-osz");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    crowd(&target);
    let before = fs::read(&target).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    harness.get_by_label(".osz file").click();
    ready(&mut harness, "Export .osz…");

    pick(None);
    harness.get_by_role_and_label(Role::Button, "Export .osz…").click();
    harness.run_steps(3);
    assert!(harness.state().export.open && !harness.state().app.is_busy(), "cancelling the Save dialog does nothing");

    // A place inside the mapset is refused, and Try again asks for another one.
    pick(Some(target.with_file_name("inside.osz")));
    harness.get_by_role_and_label(Role::Button, "Export .osz…").click();
    step_until(&mut harness, Duration::from_secs(10), |native| native.export.error.is_some());
    ready(&mut harness, "Try again");
    let archive = scratch.path("window.osz");
    pick(Some(archive.clone()));
    export(&mut harness, "Try again");
    let status = harness.state().app.status().to_owned();
    assert!(status.starts_with("Exported window.osz (") && status.ends_with("3 of 4 hits. 1 keeps the sound the map had."), "{status}");
    assert_eq!(crate::announce::toast_tone("Exported .osz", &status), "warning");
    assert!(archive.is_file());
    assert_eq!(fs::read(&target).unwrap(), before);

    settle(&mut harness);
    click_menu_item(&mut harness, "File", "Export…");
    harness.run_steps(3);
    harness.get_by_label("Include Hard").click();
    ready(&mut harness, "Export .osz…");
    let saved = scratch.path("saved.osz");
    pick(Some(saved.clone()));
    export(&mut harness, "Export .osz…");
    settle(&mut harness);
    assert!(saved.is_file() && harness.state().app.status().starts_with("Exported saved.osz ("));
}

#[test]
fn an_export_that_left_a_hit_out_says_so() {
    let scratch = Scratch::new("kittest-export-left-out");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    crowd(&target);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    shows(&harness, &["3 of 4 hits"]);
    harness.get_by_label("Hitsound-only folder").click();
    ready(&mut harness, ONE);
    export(&mut harness, ONE);
    let status = harness.state().app.status().to_owned();
    assert!(status.starts_with("Exported ") && status.ends_with("(mapset untouched). 3 of 4 hits. 1 keeps the sound the map had."), "{status}");
    assert_eq!(crate::announce::toast_tone("Hitsound-only export written", &status), "warning");

    open_export(&mut harness);
    harness.get_by_label("My difficulties").click();
    ready(&mut harness, ONE);
    export(&mut harness, ONE);
    let text = "Exported to 1 difficulty. 3 of 4 hits. 1 keeps the sound the map had.";
    assert_eq!(harness.state().app.status(), text);
    assert_eq!(crate::announce::toast_tone("Exported", text), "warning");
    drop(harness);

    // No object of the other difficulty is near a hit.
    let scratch = Scratch::new("kittest-export-nothing-near");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let mut later = fs::read_to_string(&target).unwrap();
    for time in [2500, 2000, 1500, 1000] {
        later = later.replace(&format!(",{time},1,0,"), &format!(",{},1,0,", time + 250));
    }
    fs::write(&target, later).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    // It holds nothing back: `open_export` waits for the button.
    open_export(&mut harness);
    shows(&harness, &["no hits land here, the nearest object is 250 ms away"]);
}

/// A [Hitsounds] that has to stay says so in the row, and the others are exported.
#[test]
fn the_new_hitsound_difficulty_stays_off_with_its_reason_when_one_exists() {
    let scratch = Scratch::new("kittest-export-hitsounds-stays");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let (own, before) = (fs::read(&source).unwrap(), fs::read(&target).unwrap());
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source.clone());
    open_export(&mut harness);
    harness.get_by_label("Include New hitsound difficulty").click();
    harness.run_steps(3);
    ready(&mut harness, ONE);
    shows(&harness, &["✓ all 4 hits", "[Hitsounds] was not made from this difficulty, so it stays"]);
    shows(&harness, &["Writes Hard. Changed files are backed up first."]);
    assert!(harness.get_by_label("Include New hitsound difficulty").accesskit_node().is_disabled());
    export(&mut harness, ONE);
    settle(&mut harness);
    assert_ne!(fs::read(&target).unwrap(), before);
    assert_eq!(fs::read(&source).unwrap(), own);
}

/// The new hitsound difficulty is no file yet. It can be heard, and its row has its slider option.
#[test]
fn the_new_hitsound_difficulty_is_a_row_like_the_others() {
    let scratch = Scratch::new("kittest-export-new-difficulty");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    // [Hitsounds] is the name of the new one.
    let own = source.with_file_name("dawsu! - Journey (Tests) [HS].osu");
    fs::write(&own, fs::read_to_string(&source).unwrap().replace("Version:Hitsounds", "Version:HS")).unwrap();
    fs::remove_file(&source).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, own);
    open_export(&mut harness);
    harness.get_by_label("Include Hard").click();
    harness.get_by_label("Include New hitsound difficulty").click();
    ready(&mut harness, ONE);
    harness.get_by_label("Details of New hitsound difficulty").click();
    harness.run_steps(3);
    shows(&harness, &["Hits in New hitsound difficulty", crate::hs_labels::EXPORT_SLIDER_AUDIO]);

    const NEW: &str = "dawsu! - Journey (Tests) [Hitsounds].osu";
    let new = target.with_file_name(NEW);
    assert!(!new.exists());
    harness.get_by_label("▶ Listen").click();
    harness.run_steps(2);
    assert_eq!(harness.state().export.listen_error, None);
    assert!(harness.state().export.listening.as_ref().is_some_and(|(path, _)| path.ends_with(NEW)));
    assert!(harness.query_by_label_contains("replaces the one made earlier").is_none());
    export(&mut harness, ONE);
    assert!(new.is_file());

    open_export(&mut harness);
    assert!(harness.query_by_label_contains("replaces the one made earlier").is_some());
}

/// The settings open beside the list. On a small screen the buttons and both halves stay in view.
#[test]
fn the_settings_open_on_the_side_and_fit_a_small_screen() {
    let scratch = Scratch::new("kittest-export-settings");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    assert!(harness.query_by_label(crate::hs_labels::MATCH_WITHIN).is_none());
    harness.get_by_label("Settings").click();
    harness.run_steps(4);
    for label in [ONE, "Close", "Settings", "Include Hard", "▶ Listen", "Details of Hard", crate::hs_labels::MATCH_WITHIN, crate::hs_labels::COPY_VOLUMES] {
        for node in harness.query_all_by_label(label).collect::<Vec<_>>() {
            crate::smoke_tests::assert_rect_in_viewport(node.rect(), harness.ctx.content_rect(), label);
        }
        assert!(harness.query_all_by_label(label).count() > 0, "{label}");
    }
    let list = harness.get_by_label("Details of Hard").rect();
    let panel = harness.get_by_label(crate::hs_labels::MATCH_WITHIN).rect();
    assert!(list.right() <= panel.left(), "beside the list: {list:?} {panel:?}");

    // A change starts the check again and is kept with the map.
    harness.get_by_role_and_label(Role::CheckBox, crate::hs_labels::COPY_VOLUMES).click();
    harness.run_steps(3);
    assert!(harness.get_by_role_and_label(Role::Button, ONE).accesskit_node().is_disabled());
    ready(&mut harness, ONE);
    assert!(!harness.state().app.export_status().preview.unwrap().options.copy.copy_volumes);
    assert_label_in_viewport(&harness, ONE, "after the check");
    harness.get_by_label("Settings").click();
    harness.run_steps(3);
    assert!(harness.query_by_label(crate::hs_labels::MATCH_WITHIN).is_none());

    harness.state_mut().app.set_locators(1500.0, 2500.0, false);
    harness.run_steps(3);
    harness.get_by_role_and_label(Role::Button, "Cycle range only").click();
    harness.run_steps(3);
    ready(&mut harness, ONE);
    for label in ["Whole song", "Cycle range only", "00:01.500 to 00:02.500", super::section::NOTE, "Include Hard", ONE] {
        assert_label_in_viewport(&harness, label, "with a cycle range");
    }
}

/// Takes the hitsounds of the object at `ms` away, as a mapper does in osu!.
fn silence(target: &Path, ms: u32) {
    let text = fs::read_to_string(target).unwrap();
    let hit = text.lines().find(|line| line.split(',').nth(2) == Some(&ms.to_string())).unwrap();
    let mut fields: Vec<&str> = hit.split(',').collect();
    assert_ne!(fields[4], "0", "{hit}");
    fields[4] = "0";
    fs::write(target, text.replace(hit, &fields.join(","))).unwrap();
}

/// A sound taken away in the other difficulty stays away, and the open row can give it back.
#[test]
fn a_change_of_the_mapper_stays_until_the_export_may_have_it() {
    let scratch = Scratch::new("kittest-export-own-change");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    export(&mut harness, ONE);
    // Its clean-up reads the difficulty again, and stops with a message when it changed meanwhile.
    step_until(&mut harness, Duration::from_secs(10), |native| !native.app.is_busy() && !native.app.export_status().cleaning_up);
    let exported = fs::read_to_string(&target).unwrap();
    silence(&target, 1000);
    silence(&target, 2500);
    let changed = fs::read_to_string(&target).unwrap();

    open_export(&mut harness);
    open_first_row(&mut harness);
    shows(&harness, &["✓ 2 hits · 2 changes of yours kept", "2 changes of yours stay.", "yours, stays"]);
    export(&mut harness, ONE);
    assert_eq!(harness.state().app.status(), "Nothing new to export. 1 difficulty already up to date. 2 changes of yours kept.");
    assert_eq!(fs::read_to_string(&target).unwrap(), changed);

    open_export(&mut harness);
    open_first_row(&mut harness);
    harness.get_by_role_and_label(Role::Button, "Use the export at 00:01.000").click();
    ready(&mut harness, ONE);
    shows(&harness, &["1 change of yours stays.", "1 change of yours gives way to the export."]);
    harness.get_by_role_and_label(Role::Button, "Use the export instead").click();
    ready(&mut harness, ONE);
    shows(&harness, &["✓ all 4 hits · your changes give way", "The export replaces your changes here."]);
    // The choice is for what is on screen: the window asks again the next time.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().export.open);
    open_export(&mut harness);
    open_first_row(&mut harness);
    shows(&harness, &["✓ 2 hits · 2 changes of yours kept"]);
    harness.get_by_role_and_label(Role::Button, "Use the export at 00:01.000").click();
    ready(&mut harness, ONE);
    harness.get_by_role_and_label(Role::Button, "Use the export instead").click();
    ready(&mut harness, ONE);
    harness.get_by_role_and_label(Role::Button, "Keep mine").click();
    ready(&mut harness, ONE);
    shows(&harness, &["1 change of yours stays.", "✓ 3 hits · 1 change of yours kept"]);
    harness.get_by_role_and_label(Role::Button, "Use the export instead").click();
    ready(&mut harness, ONE);
    export(&mut harness, ONE);
    assert_eq!(fs::read_to_string(&target).unwrap(), exported);
    assert!(harness.state().export.choices.own == Default::default(), "the choice was for that Export");
}

#[test]
fn the_first_export_to_a_difficulty_with_hitsounds_asks_whose_stay() {
    let scratch = Scratch::new("kittest-export-first");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let text = fs::read_to_string(&target).unwrap();
    fs::write(&target, text.replacen(",1000,1,0,", ",1000,1,4,", 1)).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    open_first_row(&mut harness);
    shows(&harness, &["✓ all 4 hits · replaces the hitsounds it has", "1 object here has its own sound or volume. This first Export replaces it."]);
    let top = |label: &str| harness.get_by_label(label).rect().top();
    assert!(top("Keep mine") < top("Hits in Hard"), "what the yellow words are about comes first");
    // The folder gets a copy, and the mapset keeps its file.
    harness.state_mut().export.choices.write_mode = ExportWriteMode::HitsoundOnly;
    ready(&mut harness, ONE);
    shows(&harness, &["1 object here has its own sound or volume. The copy in the folder does not get it.", "Keep mine"]);
    harness.state_mut().export.choices.write_mode = ExportWriteMode::Direct;
    ready(&mut harness, ONE);
    harness.get_by_role_and_label(Role::Button, "Keep mine").click();
    ready(&mut harness, ONE);
    shows(&harness, &["✓ 3 hits · 1 change of yours kept"]);
    export(&mut harness, ONE);
    let written = fs::read_to_string(&target).unwrap();
    assert!(written.contains(",1000,1,4,"), "{written}");
}

#[test]
fn try_again_at_another_place_writes_nothing_before_it_was_seen() {
    let scratch = Scratch::new("kittest-export-try-again-elsewhere");
    let (mut harness, target, _) = ready_with_a_conflict(&scratch);
    let before = fs::read(&target).unwrap();
    start_writing(&mut harness, ONE);
    harness.state_mut().export.choices.write_mode = ExportWriteMode::Direct;
    fails_to_write(&mut harness);
    let kept = harness.state().app.document().unwrap().export_choices().unwrap().write_mode;
    assert_eq!(kept, ExportWriteMode::Direct, "the map keeps no place where nothing was written");
    ready(&mut harness, "Try again");
    harness.get_by_role_and_label(Role::Button, "Try again").click();
    ready(&mut harness, ONE);
    assert!(harness.state().export.open);
    assert_eq!(fs::read(&target).unwrap(), before);
}

/// A guest's difficulty gets no hitsounds in the file that is uploaded when it gets none here.
#[test]
fn a_difficulty_that_is_off_or_new_starts_switched_off_in_an_osz_and_a_folder() {
    let scratch = Scratch::new("kittest-export-off-everywhere");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let guest = target.with_file_name("dawsu! - Journey (Tests) [Guest].osu");
    fs::write(&guest, fs::read_to_string(&target).unwrap().replace("Version:Hard", "Version:Guest")).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    settle(&mut harness);
    click_menu_item(&mut harness, "File", "Export…");
    harness.run_steps(3);
    harness.get_by_label("Include Guest").click();
    ready(&mut harness, ONE);
    let on = |harness: &Harness<'_, Native>, name: &str| {
        harness.get_by_label(&format!("Include {name}")).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    for place in [".osz file", "Hitsound-only folder"] {
        harness.get_by_label(place).click();
        harness.run_steps(3);
        assert_eq!(["Hard", "Guest"].map(|name| on(&harness, name)), [true, false], "{place}");
    }

    // Another one appears in the folder while the window is open.
    let new = target.with_file_name("dawsu! - Journey (Tests) [New].osu");
    fs::write(&new, fs::read_to_string(&target).unwrap().replace("Version:Hard", "Version:New")).unwrap();
    harness.state_mut().export.cache.targets.push(new);
    harness.run_steps(3);
    assert!(!on(&harness, "New"));
    harness.get_by_label(".osz file").click();
    harness.run_steps(3);
    assert_eq!(["Hard", "Guest", "New"].map(|name| on(&harness, name)), [true, false, false]);
    harness.get_by_label("My difficulties").click();
    harness.run_steps(3);
    assert!(on(&harness, "New"), "the map's own list does not change by itself");
}

/// osu! saves the other difficulty between the check and the click.
#[test]
fn try_again_shows_a_difficulty_that_changed_meanwhile_before_it_writes() {
    for (place, button) in [("My difficulties", ONE), (".osz file", "Export .osz…"), ("Hitsound-only folder", ONE)] {
        let scratch = Scratch::new("kittest-export-changed-meanwhile");
        let (mut harness, target, conflict) = ready_with_a_conflict(&scratch);
        harness.get_by_label(place).click();
        ready(&mut harness, button);
        let archive = scratch.path("map.osz");
        let pick = || crate::prompts::EXPORT_OSZ_PICK_FOR_TEST.with(|slot| *slot.borrow_mut() = Some(archive.clone()));
        let finish = fs::read_to_string(&target).unwrap().replacen(",1000,1,0,", ",1000,1,4,", 1);
        fs::write(&target, &finish).unwrap();
        pick();
        harness.get_by_role_and_label(Role::Button, button).click();
        step_until(&mut harness, Duration::from_secs(10), |native| native.export.error.is_some());
        fs::remove_file(&conflict).unwrap();
        ready(&mut harness, "Try again");
        pick();
        harness.get_by_role_and_label(Role::Button, "Try again").click();
        ready(&mut harness, button);
        harness.run_steps(20);
        assert!(harness.state().export.open && harness.state().export.writing.is_none(), "{place}");
        let replaces = place != "Hitsound-only folder";
        shows(&harness, &[if replaces { "✓ all 4 hits · replaces the hitsounds it has" } else { "✓ all 4 hits" }]);
        assert_eq!(fs::read_to_string(&target).unwrap(), finish);
        assert!(!archive.exists() && !conflict.exists());
        pick();
        export(&mut harness, button);
    }
}
