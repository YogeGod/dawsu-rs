//! Delete difficulty…: from a tab of the difficulty strip, and from the switcher of a narrow window.

use super::project_file::{WAIT, says, shoot};
use super::{build_harness, build_harness_with_size, copy_synthetic_multi_diff, open_copied_map, settle_jobs, step_until};
use crate::Native;
use crate::strip::delete::TITLE;
use crate::tour_targets::TourTarget;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, PointerButton, accesskit::Role::Button};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;
use std::path::PathBuf;

/// Makes a hitsound difficulty, which opens.
fn make(harness: &mut Harness<'_, Native>, reference: PathBuf) -> PathBuf {
    let before = harness.state().app.document().unwrap().path.clone();
    harness.state_mut().app.begin_create_hitsound_diff(reference, dawsu_application::HsStarterMode::Default12).unwrap();
    step_until(harness, WAIT, |n| !n.app.is_busy() && n.app.document().is_some_and(|d| d.path != before));
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    settle_jobs(harness, "the new difficulty");
    assert_eq!(harness.state().app.error(), None);
    harness.state().app.document().unwrap().path.clone()
}

/// The middle of a tab, by the text in it.
fn tab(harness: &Harness<'_, Native>, name: &str) -> egui::Pos2 {
    let strip = crate::tour_targets::get(&harness.ctx, TourTarget::BaseDiffStrip).expect("the strip");
    let texts = harness.output().shapes.iter().filter_map(|clipped| if let egui::Shape::Text(text) = &clipped.shape { Some(text) } else { None });
    let mut found = texts.filter(|text| text.galley.text() == name).map(|text| text.visual_bounding_rect().center());
    found.find(|at| strip.contains(*at)).unwrap_or_else(|| panic!("no tab {name}"))
}

fn right_click(harness: &mut Harness<'_, Native>, pos: egui::Pos2) {
    harness.input_mut().events.push(Event::PointerMoved(pos));
    harness.run_steps(1);
    for pressed in [true, false] {
        harness.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
    }
    harness.run_steps(3);
}

fn ask_from_tab(harness: &mut Harness<'_, Native>, name: &str) {
    let at = tab(harness, name);
    let target = harness.get_by_role_and_label(egui::accesskit::Role::Tab, name).rect();
    assert!(target.contains(at), "the accessible tab should match the visible difficulty");
    right_click(harness, at);
    harness.get_by_label("Delete difficulty…").click();
    harness.run_steps(2);
    settle_jobs(harness, "the question");
}

fn press(harness: &mut Harness<'_, Native>, label: &str) {
    harness.get_by_role_and_label(Button, label).click();
    harness.run_steps(2);
    settle_jobs(harness, label);
}

#[test]
fn reusing_a_deleted_name_does_not_restore_the_deleted_drum_map() {
    use dawsu_application::drum_view::DrumMapAction;

    let scratch = Scratch::new("kittest-delete-reuse-kit");
    let (_, hard) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, hard.clone());
    let made = make(&mut h, hard.clone());
    let n = h.state_mut();
    n.drums.apply_action_and_sync(&mut n.app, &made, DrumMapAction::NewMap).unwrap();
    n.drums.apply_action_and_sync(&mut n.app, &made, DrumMapAction::RenameRow { row_index: 0, name: "Old kit".into() }).unwrap();
    assert_eq!(n.drums.active_map(&n.app).unwrap().rows[0].name, "Old kit");
    h.run_steps(3);
    ask_from_tab(&mut h, &crate::strip::label(&made));
    press(&mut h, TITLE);
    assert!(!made.exists());
    h.state_mut().app.begin_create_hitsound_diff(hard, dawsu_application::HsStarterMode::CustomOnly).unwrap();
    step_until(&mut h, WAIT, |n| !n.app.is_busy() && n.app.document().is_some_and(|d| d.path == made));
    settle_jobs(&mut h, "the fresh difficulty");
    let n = h.state();
    assert_eq!(n.app.error(), None);
    assert!(n.drums.active_map(&n.app).is_none_or(|kit| kit.rows.iter().all(|r| r.name != "Old kit")));
}

#[test]
fn a_tab_deletes_a_difficulty_that_dawsu_made_after_the_question() {
    let scratch = Scratch::new("kittest-delete-difficulty");
    let (source, hard) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard.clone());
    let made = make(&mut harness, hard.clone());
    let name = crate::strip::label(&made);
    let (bytes, others) = (fs::read(&made).unwrap(), [&source, &hard].map(|path| fs::read(path).unwrap()));

    ask_from_tab(&mut harness, &name);
    assert!(says(&harness, &format!("Delete [{name}]?")), "{:?}", harness.state().app.error());
    assert!(says(&harness, made.file_name().unwrap().to_str().unwrap()) && says(&harness, "Hard, Hitsounds"));
    assert!(says(&harness, "will open [") && says(&harness, "deleted-difficulties") && !says(&harness, r"\\?\"));
    shoot(&mut harness, "delete-difficulty");
    // Enter does not answer yes.
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert_eq!(fs::read(&made).unwrap(), bytes);
    if harness.state().app.difficulty_to_delete().is_some() {
        press(&mut harness, "Cancel");
    }
    assert!(harness.state().app.difficulty_to_delete().is_none());
    assert_eq!(fs::read(&made).unwrap(), bytes);
    assert!(!scratch.path("data/backups/deleted-difficulties").exists());

    ask_from_tab(&mut harness, &name);
    press(&mut harness, TITLE);
    assert!(!made.exists());
    let app = &harness.state().app;
    assert_eq!(app.error(), None);
    assert!(app.difficulty_to_delete().is_none());
    assert_ne!(app.document().unwrap().path, made);
    let scene = harness.state().scene.as_ref().unwrap();
    assert!(!scene.difficulties.contains(&made), "its tab is gone");
    assert_eq!([&source, &hard].map(|path| fs::read(path).unwrap()), others);
    let backup = fs::read_dir(scratch.path("data/backups/deleted-difficulties")).unwrap().next().unwrap().unwrap().path();
    assert_eq!(fs::read(backup.join(made.file_name().unwrap())).unwrap(), bytes);
}

#[test]
fn a_difficulty_that_is_not_dawsus_only_gets_the_reason() {
    let scratch = Scratch::new("kittest-delete-difficulty-refused");
    let (source, hard) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard);
    ask_from_tab(&mut harness, "Hitsounds");
    let app = &harness.state().app;
    assert!(app.difficulty_to_delete().is_none());
    assert!(app.error().unwrap().contains("can't prove that it made"), "{:?}", app.error());
    assert!(source.exists());
}

#[test]
fn the_switcher_of_a_narrow_window_deletes_too() {
    let scratch = Scratch::new("kittest-delete-difficulty-narrow");
    let (_, hard) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, egui::vec2(976., 948.));
    open_copied_map(&mut harness, hard.clone());
    let made = make(&mut harness, hard.clone());
    let name = crate::strip::label(&made);
    // Another difficulty than the open one.
    harness.state_mut().app.request_open(hard.clone());
    step_until(&mut harness, WAIT, |n| !n.app.is_busy() && n.app.document().is_some_and(|d| d.path.file_name() == hard.file_name()));
    settle_jobs(&mut harness, "Hard");

    harness.get_by_role_and_label(Button, "Switch difficulty").click();
    harness.run_steps(3);
    let menu = harness.query_all_by_label_contains(TITLE).find(|n| n.accesskit_node().label().is_some_and(|label| label.starts_with(TITLE)));
    menu.expect("the submenu").click();
    harness.run_steps(3);
    harness.get_by_label(&format!("Delete {name}…")).click();
    harness.run_steps(2);
    settle_jobs(&mut harness, "the question");
    assert!(says(&harness, &format!("Delete [{name}]?")) && !says(&harness, "It is open now."), "{:?}", harness.state().app.error());
    super::assert_label_in_viewport(&harness, "Cancel", "narrow window");
    shoot(&mut harness, "delete-difficulty-narrow");
    press(&mut harness, TITLE);
    assert!(!made.exists() && hard.exists());
    let app = &harness.state().app;
    assert_eq!(app.error(), None);
    assert!(app.document().unwrap().path.ends_with(hard.file_name().unwrap()));
    assert!(!harness.state().scene.as_ref().unwrap().difficulties.iter().any(|path| path.ends_with(made.file_name().unwrap())));
}
