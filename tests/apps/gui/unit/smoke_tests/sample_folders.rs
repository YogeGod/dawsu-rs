//! Headless journeys for New folder in the sample browser, docked and in its own window: folders
//! without samples show, a new one is made where the mapper is and shows at once, and nothing is
//! made in a view that is no folder.

use super::*;
use crate::browser::{Browser, show, window};
use dawsu_application::media_pool::MediaLocation;
use eframe::egui::accesskit::Role;
use std::path::Path;

type State = (Application, Browser);

fn harness(app: Application, location: MediaLocation, wide: bool) -> Harness<'static, State> {
    let size = if wide { egui::Vec2::from(window::WINDOW_SIZE) } else { egui::vec2(300., 640.) };
    let browser = Browser { location, window_open: wide, ..Default::default() };
    Harness::builder().with_size(size).with_step_dt(1.0 / 60.0).allow_missing_glyphs().with_accessibility_check(false).build_ui_state(
        move |ui, (app, browser): &mut State| {
            theme::apply(ui.ctx());
            app.poll();
            if wide { window::show_wide(ui, app, None, browser) } else { show(ui, app, None, browser) }
        },
        (app, browser),
    )
}

fn library(scratch: &Scratch, lib: &Path, wide: bool) -> Harness<'static, State> {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.update_preferences(|p| {
        p.hitsound_library = Some(lib.to_path_buf());
        p.sample_browser_hint_seen = true;
    });
    let mut h = harness(app, MediaLocation::HitsoundLibrary, wide);
    settle(&mut h);
    h
}

fn until(h: &mut Harness<'static, State>, what: &str, mut ready: impl FnMut(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !ready(h.state()) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        h.run_steps(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    h.run_steps(2);
}

/// The place is read and shown.
fn settle(h: &mut Harness<'static, State>) {
    until(h, "the scan", |(app, b)| {
        let Ok(root) = dawsu_application::media_pool::resolve_location_root(app, &b.location) else { return false };
        let read = b.services.pool.as_ref().is_some_and(|pool| {
            let snap = pool.snapshot(&root);
            snap.index.is_some() && !snap.scanning
        });
        read && !b.jobs.busy() && b.source.is_some()
    });
}

fn has_folder(h: &Harness<'static, State>, path: &str) -> bool {
    h.state().1.source.as_ref().is_some_and(|s| s.tree.find(path).is_some())
}

/// The form for the name is open.
fn naming(h: &Harness<'static, State>) -> bool {
    h.query_by_role_and_label(Role::TextInput, "Folder name").is_some()
}

fn open_form(h: &mut Harness<'static, State>) {
    h.get_by_role_and_label(Role::Button, "New folder").click();
    h.run_steps(3);
}

fn type_name(h: &mut Harness<'static, State>, name: &str) {
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(1);
    h.input_mut().events.push(egui::Event::Text(name.into()));
    h.run_steps(2);
}

fn make(h: &mut Harness<'static, State>, name: &str) {
    open_form(h);
    type_name(h, name);
    h.get_by_label("Create folder").click();
    h.run_steps(1);
}

#[test]
fn an_empty_library_gets_a_folder_and_one_inside_it_and_both_stay_after_a_restart() {
    for wide in [false, true] {
        let scratch = Scratch::new("smoke-new-folder-empty");
        let lib = scratch.path("library");
        fs::create_dir_all(&lib).unwrap();
        let mut h = library(&scratch, &lib, wide);

        make(&mut h, "Kicks");
        until(&mut h, "the new folder to open", |(_, b)| b.query.folder.as_deref() == Some("Kicks"));
        assert!(lib.join("Kicks").is_dir());
        assert!(!naming(&h), "the form closes");
        assert!(h.query_by_label_contains("No samples in this folder yet").is_some(), "wide={wide}");

        // The next one goes inside the folder that is open, and its parents open in the tree.
        make(&mut h, "Deep");
        until(&mut h, "the nested folder", |(_, b)| b.query.folder.as_deref() == Some("Kicks/Deep"));
        assert!(lib.join("Kicks/Deep").is_dir());
        assert!(h.state().1.tree_expanded.contains("Kicks"));
        if wide {
            assert!(h.query_by_label("Folder Deep").is_some());
        }
        assert_eq!(fs::read_dir(lib.join("Kicks/Deep")).unwrap().count(), 0, "no helper file inside");

        // Refresh reads everything again and keeps the open folder.
        h.get_by_label("Refresh media folder").click();
        h.run_steps(3);
        settle(&mut h);
        assert_eq!(h.state().1.query.folder.as_deref(), Some("Kicks/Deep"), "Refresh keeps the folder");
        assert!(has_folder(&h, "Kicks/Deep"));

        drop(h);
        let mut h = library(&scratch, &lib, true);
        assert!(has_folder(&h, "Kicks/Deep"), "still there after a restart");
        h.get_by_label("Folder Kicks").click();
        h.run_steps(3);
        assert_eq!(h.state().1.query.folder.as_deref(), Some("Kicks"), "and it can be picked");
    }
}

#[test]
fn a_bad_name_or_one_that_exists_says_why_and_cancel_makes_nothing() {
    let scratch = Scratch::new("smoke-new-folder-names");
    let lib = scratch.path("library");
    fs::create_dir_all(lib.join("Snares")).unwrap();
    let mut h = library(&scratch, &lib, false);

    open_form(&mut h);
    assert!(h.get_by_label("Create folder").accesskit_node().is_disabled(), "no name yet");
    for bad in ["../out", "a/b", "CON", "nul.txt", "what?", "end."] {
        type_name(&mut h, bad);
        assert!(h.get_by_label("Create folder").accesskit_node().is_disabled(), "{bad}");
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert!(naming(&h), "{bad}: Enter does not make it");
    }

    // The name is taken, whatever its capitals: the form stays with the reason.
    type_name(&mut h, "snares");
    h.key_press(egui::Key::Enter);
    until(&mut h, "the reason", |(_, b)| b.new_folder.error().is_some());
    assert!(h.query_by_label_contains("already").is_some());
    assert!(naming(&h));

    type_name(&mut h, "Hats");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(!naming(&h));
    open_form(&mut h);
    type_name(&mut h, "Hats");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!naming(&h), "Escape cancels too");
    assert_eq!(fs::read_dir(&lib).unwrap().count(), 1, "only Snares");
    assert_eq!(fs::read_dir(scratch.path("")).unwrap().filter(|e| e.as_ref().unwrap().file_name() == "out").count(), 0);
}

#[test]
fn a_place_that_changed_while_the_name_was_typed_gets_no_folder() {
    let scratch = Scratch::new("smoke-new-folder-stale");
    let (lib, other) = (scratch.path("library"), scratch.path("other"));
    fs::create_dir_all(&lib).unwrap();
    fs::create_dir_all(&other).unwrap();
    let mut h = library(&scratch, &lib, false);
    open_form(&mut h);
    type_name(&mut h, "Kicks");
    h.state_mut().0.update_preferences(|p| p.hitsound_library = Some(other.clone()));
    h.run_steps(2);
    assert!(!naming(&h), "the form was for the other library");
    assert!(h.state().0.error().is_some(), "and says so");
    settle(&mut h);
    assert_eq!(fs::read_dir(&lib).unwrap().count() + fs::read_dir(&other).unwrap().count(), 0);

    // Another place picked by the mapper closes it without a word.
    h.state_mut().0.set_error(None);
    open_form(&mut h);
    h.state_mut().1.switch_location(MediaLocation::Mapset);
    h.run_steps(2);
    assert!(!naming(&h));
    assert!(h.state().0.error().is_none());
    assert!(h.query_by_role_and_label(Role::Button, "New folder").is_none(), "no map is open: no folder to put it in");
}

#[test]
fn the_mapset_shows_its_folders_and_a_filtered_view_offers_no_new_one() {
    let scratch = Scratch::new("smoke-new-folder-mapset");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let folder = source.parent().unwrap().to_path_buf();
    fs::create_dir_all(folder.join("spare")).unwrap();
    let before = fs::read(&source).unwrap();
    let mut n = build_harness(&scratch);
    open_copied_map(&mut n, source.clone());
    n.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.right_zone_tab = "media".into();
        p.sample_browser_hint_seen = true;
    });
    let found = |n: &Native, path: &str| n.browser.source.as_ref().is_some_and(|s| s.tree.find(path).is_some());
    step_until(&mut n, Duration::from_secs(5), |n| found(n, "spare"));
    n.run_steps(3);
    let dirty = n.state().app.is_dirty();

    n.get_by_role_and_label(Role::Button, "New folder").click();
    n.run_steps(3);
    n.input_mut().events.push(egui::Event::Text("takes".into()));
    n.run_steps(2);
    n.key_press(egui::Key::Enter);
    step_until(&mut n, Duration::from_secs(5), |n| n.browser.query.folder.as_deref() == Some("takes"));
    assert!(folder.join("takes").is_dir());
    assert_eq!(fs::read(&source).unwrap(), before, "the map is not touched");
    assert_eq!(n.state().app.is_dirty(), dirty);

    // Unused is a list of files, not a folder.
    n.state_mut().browser.unused_only = true;
    n.state_mut().browser.switch_location(MediaLocation::Mapset);
    n.run_steps(3);
    assert!(n.query_by_role_and_label(Role::Button, "New folder").is_none());
    assert!(!found(n.state(), "spare"));
}

#[test]
fn a_project_takes_a_new_folder_as_unsaved_work() {
    let scratch = Scratch::new("smoke-new-folder-project");
    let (mut n, _) = super::project_file::with_project(&scratch);
    // Saving as a project opened a different folder. Leave Overview for the editor and its Media panel.
    n.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    n.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.right_zone_tab = "media".into();
        p.sample_browser_hint_seen = true;
    });
    step_until(&mut n, Duration::from_secs(60), |n| n.browser.source.is_some() && !n.app.is_busy());
    n.run_steps(3);
    n.get_by_role_and_label(Role::Button, "New folder").click();
    n.run_steps(3);
    n.input_mut().events.push(egui::Event::Text("takes".into()));
    n.run_steps(2);
    n.key_press(egui::Key::Enter);
    step_until(&mut n, Duration::from_secs(60), |n| n.browser.query.folder.as_deref() == Some("takes"));
    let made = n.state().app.document().unwrap().path.with_file_name("takes");
    assert!(made.is_dir() && n.state().app.is_dirty(), "the project file does not have it yet");
    n.state_mut().app.save();
    step_until(&mut n, Duration::from_secs(60), |n| !n.app.is_busy() && !n.app.is_dirty());
    assert!(made.is_dir() && n.state().app.error().is_none());
}

#[test]
fn a_new_folder_keeps_the_picked_samples() {
    let scratch = Scratch::new("smoke-new-folder-selection");
    let lib = super::sample_browser::pack_library(&scratch);
    let mut h = library(&scratch, &lib, true);
    h.get_by_label("Folder Lasse").click();
    h.run_steps(3);
    h.get_by_label("hat_closed.wav").click();
    h.run_steps(3);
    let picked = h.state().1.selected_keys.clone();
    assert_eq!(picked, ["Lasse/hat_closed.wav"]);
    make(&mut h, "Mine");
    until(&mut h, "the new folder", |(_, b)| b.query.folder.as_deref() == Some("Lasse/Mine"));
    assert_eq!(h.state().1.selected_keys, picked);
    h.get_by_label("Folder Lasse").click();
    h.run_steps(3);
    assert_eq!(h.state().1.selected_key.as_deref(), Some("Lasse/hat_closed.wav"), "back in the folder the sample is still picked");
}
