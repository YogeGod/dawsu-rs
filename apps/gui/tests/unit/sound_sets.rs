use crate::smoke_tests::shared_base_sound_sets::{ONE_MOMENT, click_last, write_skin};
use crate::smoke_tests::{CTRL, build_harness, open_copied_map, replace_focused_text, step_until};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::time::Duration;

/// R-UX-SHAREDBASE-SETS L8: a step that works clears the last error in the placement window,
/// and Reset says what it does.
#[test]
fn kittest_placement_window_clears_an_old_error_when_reset_works() {
    let scratch = Scratch::new("kittest-sound-set-error");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let map = mapset.join("dawsu! - Sets (Tests) [Sets].osu");
    fs::write(&map, ONE_MOMENT).unwrap();
    let (skin, library) = (scratch.path("skin"), scratch.path("library"));
    write_skin(&skin);
    fs::create_dir_all(&library).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(library.clone());
        p.default_samples = skin.clone();
    });

    // Save the selection as a set and place it at 2 s.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    harness.state_mut().sound_sets.open_save();
    harness.run_steps(3);
    harness.query_all_by_role(egui::accesskit::Role::TextInput).last().expect("name field").click();
    harness.run_steps(2);
    replace_focused_text(&mut harness, "Kick and clap");
    click_last(&mut harness, "Save");
    assert!(!harness.state().sound_sets.modal(), "save closes the window (error: {:?})", harness.state().sound_sets.error);
    {
        let native = harness.state_mut();
        native.sound_sets.open_place(&native.app);
    }
    step_until(&mut harness, Duration::from_secs(5), |n| n.app.sound_set_library().is_ok_and(|l| !l.reading && !l.sets.is_empty()));
    harness.run_steps(3);
    click_last(&mut harness, "Refresh");
    harness.state_mut().app.seek(2000.0);
    harness.run_steps(2);
    click_last(&mut harness, "Place");
    step_until(&mut harness, Duration::from_secs(5), |n| !n.app.is_busy() && n.scene.as_ref().is_some_and(|s| s.placement.is_some()));

    // An error from an earlier step goes away once Reset works; Reset is disabled with 0 edits.
    {
        let native = harness.state_mut();
        native.sound_sets.open_placement(&native.app, native.scene.as_ref());
        native.sound_sets.error = Some("An earlier step failed.".into());
    }
    harness.run_steps(3);
    assert!(harness.query_by_label("An earlier step failed.").is_some());
    click_last(&mut harness, "Reset");
    assert!(harness.query_by_label("An earlier step failed.").is_some(), "Reset is disabled when edited == 0");
    harness.state_mut().sound_sets.placement.as_mut().expect("placement view").edited = 1;
    harness.run_steps(3);
    click_last(&mut harness, "Reset");
    assert!(harness.query_by_label("An earlier step failed.").is_none(), "Reset worked, so the old error is gone");
    assert_eq!(super::RESET_TIP, "Put the sounds you edited by hand back as they were placed (Ctrl+Z undoes this)");
}

#[test]
fn place_sound_set_files_handles_empty_and_missing_files() {
    let scratch = dawsu_test_support::Scratch::new("sound-set-multi-files");
    let mut app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
    let map = scratch.path("Missing.osu");
    assert_eq!(super::place_sound_set_files(&mut app, &map, &[]), Ok(0));
    let err = super::place_sound_set_files(&mut app, &map, &[scratch.path("a.dawsuset"), scratch.path("b.dawsuset")]).unwrap_err();
    assert!(!err.is_empty(), "missing map/files must return an error");
}
