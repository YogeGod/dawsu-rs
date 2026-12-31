//! A `.dawsuhs` project on screen: its name in the title, the questions about unsaved work, and a
//! close that waits until the file is written.

use super::{build_harness, copy_synthetic_multi_diff, open_copied_map, settle_jobs, step_until, warp_snapshot_guard};
use crate::Native;
use crate::project_title::title;
use dawsu_application::Application;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::PathBuf;
use std::time::Duration;

pub(super) const WAIT: Duration = Duration::from_secs(60);

/// A window with the synthetic map saved as Journey.dawsuhs.
pub(super) fn with_project(scratch: &Scratch) -> (Harness<'static, Native>, PathBuf) {
    let (_, hard) = copy_synthetic_multi_diff(scratch);
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, hard);
    let target = scratch.path("Journey.dawsuhs");
    harness.state_mut().app.save_project_as(target.clone());
    step_until(&mut harness, WAIT, |n| n.app.project_file().is_some() && !n.app.is_busy());
    let app = &harness.state().app;
    assert!(app.error().is_none() && !app.is_dirty(), "{:?} {}", app.error(), app.status());
    (harness, target)
}

pub(super) fn bookmark(app: &mut Application) {
    app.add_bookmark_at(1000.0, Some("Kiai".into())).unwrap();
}

fn marks(harness: &Harness<'_, Native>) -> usize {
    harness.state().app.document().unwrap().bookmarks().len()
}

fn close_window(harness: &mut Harness<'_, Native>) {
    harness.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    harness.run_steps(2);
}

/// A picture for the screen check: only with `DAWSU_SHOTS=1` and `DAWSU_SHOTS_DIR`, the folder.
pub(super) fn shoot(harness: &mut Harness<'_, Native>, name: &str) {
    if std::env::var("DAWSU_SHOTS").ok().as_deref() == Some("1") {
        let dir = PathBuf::from(std::env::var("DAWSU_SHOTS_DIR").expect("DAWSU_SHOTS_DIR"));
        let _guard = warp_snapshot_guard();
        harness.render().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    }
}

pub(super) fn says(harness: &Harness<'_, Native>, text: &str) -> bool {
    harness.query_all_by_label_contains(text).next().is_some()
}

/// Clicks the button and waits for the job it starts.
pub(super) fn click(harness: &mut Harness<'_, Native>, label: &str) {
    harness.get_by_role_and_label(egui::accesskit::Role::Button, label).click();
    harness.run_steps(2);
    settle_jobs(harness, label);
}

/// Another window that opens the file. True when it asks about unsaved work.
fn reopen(scratch: &Scratch, target: PathBuf) -> (Harness<'static, Native>, bool) {
    let mut harness = build_harness(scratch);
    harness.state_mut().app.request_open(target);
    step_until(&mut harness, WAIT, |n| !n.app.is_busy() && (n.app.document().is_some() || n.app.project_question().is_some()));
    harness.run_steps(2);
    let asks = harness.state().app.project_question().is_some();
    (harness, asks)
}

#[test]
fn the_title_names_the_project_and_marks_unsaved_work() {
    let scratch = Scratch::new("kittest-project-title");
    let (_, hard) = copy_synthetic_multi_diff(&scratch);
    let mut plain = build_harness(&scratch);
    open_copied_map(&mut plain, hard);
    assert_eq!(title(&plain.state().app), "dawsu!");
    drop(plain);

    let (mut harness, _) = with_project(&scratch);
    assert_eq!(title(&harness.state().app), "Journey.dawsuhs - dawsu!");
    bookmark(&mut harness.state_mut().app);
    step_until(&mut harness, WAIT, |n| n.app.project_unsaved());
    assert_eq!(title(&harness.state().app), "Journey.dawsuhs • - dawsu!");
}

#[test]
fn recent_lists_the_project_and_one_click_opens_it() {
    let scratch = Scratch::new("kittest-project-recent");
    let (mut harness, target) = with_project(&scratch);
    // A worker looks whether the file is there; until then the row takes no click.
    let listed = |n: &Harness<'_, Native>| n.query_by_label("Project: Journey").is_some_and(|row| !row.accesskit_node().is_disabled());
    let click = |harness: &mut Harness<'_, Native>| {
        let end = std::time::Instant::now() + WAIT;
        while !listed(harness) && std::time::Instant::now() < end {
            harness.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        harness.get_by_label("Project: Journey").click();
        harness.run_steps(2);
    };
    // The open one: back to it, without reading it again.
    harness.state_mut().start.home = true;
    click(&mut harness);
    assert!(!harness.state().start.home && !harness.state().app.is_busy());
    assert_eq!(harness.state().app.project_file(), Some(target.as_path()));
    drop(harness);

    let mut later = build_harness(&scratch);
    later.state_mut().app.update_preferences(|p| p.recent = vec![target.clone()]);
    click(&mut later);
    step_until(&mut later, WAIT, |n| !n.app.is_busy() && n.app.project_file().is_some());
    assert_eq!(later.state().app.project_file(), Some(target.as_path()));
}

/// The question about unsaved work can stand for long: the project still takes the list's place.
#[test]
fn a_project_with_unsaved_work_opens_from_the_list_after_the_question() {
    let scratch = Scratch::new("kittest-project-list-question");
    let (mut harness, target) = with_project(&scratch);
    bookmark(&mut harness.state_mut().app);
    step_until(&mut harness, WAIT, |n| n.app.project_unsaved());
    harness.state_mut().app.save_session().unwrap();
    drop(harness);

    let mut later = build_harness(&scratch);
    let map = scratch.path("mapset").join("dawsu! - Journey (Tests) [Hitsounds].osu");
    open_copied_map(&mut later, map);
    later.state_mut().start.home = true;
    let ctx = later.ctx.clone();
    later.state_mut().open_from_list(&ctx, target.clone());
    step_until(&mut later, WAIT, |n| n.app.project_question().is_some());
    later.run_steps(20);
    assert!(later.state().start.home, "the list stays while it asks");
    later.state_mut().app.answer_project_question(Some(true));
    step_until(&mut later, WAIT, |n| !n.app.is_busy() && n.app.project_file().is_some());
    later.run_steps(3);
    assert!(!later.state().start.home, "the project shows, not the list");
    assert_eq!(marks(&later), 1);
}

#[test]
fn a_close_during_a_project_save_waits_until_the_file_is_written() {
    let scratch = Scratch::new("kittest-project-close-waits");
    let (mut harness, target) = with_project(&scratch);
    let before = std::fs::read(&target).unwrap();
    bookmark(&mut harness.state_mut().app);
    harness.state_mut().app.save();
    assert!(harness.state().app.is_saving_project());
    close_window(&mut harness);
    assert!(!harness.state().closing.asking && harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    step_until(&mut harness, WAIT, |n| n.closing.allowed);
    assert_ne!(std::fs::read(&target).unwrap(), before);
    drop(harness);
    let (harness, asks) = reopen(&scratch, target);
    assert!(!asks, "everything is in the file");
    assert_eq!(marks(&harness), 1);
}

#[test]
fn a_change_during_the_save_gets_the_question_at_a_close() {
    let scratch = Scratch::new("kittest-project-close-late-change");
    let (mut harness, _) = with_project(&scratch);
    let app = &mut harness.state_mut().app;
    bookmark(app);
    app.save();
    // Until the project is written, from a session that was read before.
    while app.is_busy() && !app.status().starts_with("Saving the project") {
        app.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
    let clap = Sound::Hit(Hitsound::Clap);
    app.set_lane_gain(SampleIdentity::Standard { set: SampleSet::Soft, sound: clap, index: CustomIndex::new(2) }, 0.5);
    close_window(&mut harness);
    step_until(&mut harness, WAIT, |n| n.closing.asking || n.closing.allowed);
    assert!(harness.state().closing.asking, "the fader is not in the file");
}

#[test]
fn a_close_with_unsaved_project_work_asks_and_quitting_drops_it() {
    let scratch = Scratch::new("kittest-project-close-asks");
    let (mut harness, target) = with_project(&scratch);
    // Right after the change, before the check on the worker has seen it.
    bookmark(&mut harness.state_mut().app);
    close_window(&mut harness);
    assert!(harness.state().closing.asking && !harness.state().closing.allowed);
    assert!(harness.query_by_label_contains("Save or discard your changes to Journey.dawsuhs").is_some());
    shoot(&mut harness, "project-close-question");
    harness.get_by_label("Quit without saving").click();
    step_until(&mut harness, WAIT, |n| n.closing.allowed);
    drop(harness);
    let (harness, asks) = reopen(&scratch, target);
    assert!(!asks, "dropped work is not offered");
    assert_eq!(marks(&harness), 0);
}

#[test]
fn a_close_that_saves_writes_the_project_first() {
    let scratch = Scratch::new("kittest-project-close-saves");
    let (mut harness, target) = with_project(&scratch);
    bookmark(&mut harness.state_mut().app);
    close_window(&mut harness);
    harness.get_by_label("Save").click();
    step_until(&mut harness, WAIT, |n| n.closing.allowed);
    drop(harness);
    let (harness, asks) = reopen(&scratch, target);
    assert!(!asks);
    assert_eq!(marks(&harness), 1);
}

#[test]
fn work_that_was_never_saved_is_offered_with_a_question() {
    let scratch = Scratch::new("kittest-project-question");
    let (mut harness, target) = with_project(&scratch);
    bookmark(&mut harness.state_mut().app);
    step_until(&mut harness, WAIT, |n| n.app.project_unsaved());
    harness.state_mut().app.save_session().unwrap();
    // The window is gone without a close.
    drop(harness);

    let (mut harness, asks) = reopen(&scratch, target.clone());
    assert!(asks);
    assert!(harness.query_by_label_contains("Journey.dawsuhs has work from").is_some());
    shoot(&mut harness, "project-unsaved-question");
    harness.get_by_label("Cancel").click();
    harness.run_steps(3);
    assert!(harness.state().app.project_question().is_none() && harness.state().app.document().is_none());

    for (answer, bookmarks) in [("Continue", 1), ("Drop it", 0)] {
        harness.state_mut().app.request_open(target.clone());
        step_until(&mut harness, WAIT, |n| n.app.project_question().is_some());
        harness.run_steps(2);
        harness.get_by_label(answer).click();
        step_until(&mut harness, WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
        assert_eq!(marks(&harness), bookmarks, "{answer}");
        assert_eq!(harness.state().app.is_dirty(), bookmarks == 1, "{answer}");
        // The next round starts from a new window that finds the same work.
        drop(harness);
        harness = build_harness(&scratch);
    }
}

/// A map without a project asks in the same box, with the name of the difficulty.
#[test]
fn a_map_with_unsaved_work_asks_before_it_opens() {
    let scratch = Scratch::new("kittest-map-question");
    let (_, hard) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard.clone());
    let app = &mut harness.state_mut().app;
    app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    app.autosave_recovery_now();
    let version = app.document().unwrap().version().to_owned();
    drop(harness);

    let (mut harness, asks) = reopen(&scratch, hard);
    assert!(asks);
    assert!(says(&harness, "Continue your unsaved work?"));
    assert!(says(&harness, &format!("[{version}] has work from just now that was never saved.")));
    assert!(says(&harness, "Continue with it, or drop it and open the map as it was last saved."));
    shoot(&mut harness, "map-unsaved-question");
    harness.get_by_label("Continue").click();
    step_until(&mut harness, WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
    assert!(harness.state().app.has_dirty_keysounds());
}

#[test]
fn opening_a_difficulty_from_overview_waits_for_the_unsaved_work_question() {
    let scratch = Scratch::new("kittest-overview-map-question");
    let (hitsounds, hard) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard.clone());
    let app = &mut harness.state_mut().app;
    app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    app.autosave_recovery_now();
    drop(harness);

    let mut harness = build_harness(&scratch);
    super::open_copied_map_to_overview(&mut harness, hitsounds);
    assert_eq!(harness.state().overview.screen, crate::overview_screen::Screen::Overview);
    harness.state_mut().overview_open(hard, 1000.0);
    step_until(&mut harness, WAIT, |n| n.app.project_question().is_some());
    // Waiting past IDLE_FRAMES while the modal is open must not drop the pending overview transition.
    harness.run_steps(10);
    harness.get_by_label("Continue").click();
    step_until(&mut harness, WAIT, |n| n.app.has_dirty_keysounds() && !n.app.is_busy());
    harness.run_steps(3);
    assert_eq!(harness.state().overview.screen, crate::overview_screen::Screen::Editor);
}

#[test]
fn a_dropped_project_file_opens() {
    let scratch = Scratch::new("kittest-project-drop");
    let project = scratch.path("Thrash.DAWSUHS");
    assert_eq!(crate::resolve_dropped_path(&[scratch.path("notes.txt"), project.clone()]), Some(project));
}
