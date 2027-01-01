//! P3-01 S5: F8 / Shift+F8 step through the output problems the status bar lists.

use super::*;
use dawsu_editor::keys::{Key, Mods};

fn app_with_problems(scratch: &Scratch, times: &[f64]) -> Application {
    let map = scratch.path("a.osu");
    std::fs::write(&map, SLIDER_MAP).unwrap();
    let mut app = Application::headless();
    open(&mut app, map);
    app.set_output_problems_for_test(times);
    app
}

fn f8(app: &mut Application, mods: Mods) {
    app.key(KeyChord::new(Key::F8, mods));
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

#[test]
fn f8_and_shift_f8_step_through_the_problems_and_start_over_when_the_list_changes() {
    let scratch = Scratch::new("problem-cursor-steps");
    let mut app = app_with_problems(&scratch, &[1000.0, 2000.0]);
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 1000.0);
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 2000.0);
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 1000.0, "F8 wraps to the first problem");
    f8(&mut app, Mods::SHIFT);
    assert_eq!(app.position_ms(), 2000.0, "Shift+F8 wraps back to the last problem");
    f8(&mut app, Mods::SHIFT);
    assert_eq!(app.position_ms(), 1000.0);
    app.set_output_problems_for_test(&[1500.0, 2500.0, 3000.0]);
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 1500.0, "a new problem set starts at its first problem");

    let mut app = app_with_problems(&scratch, &[1000.0, 2000.0]);
    f8(&mut app, Mods::SHIFT);
    assert_eq!(app.position_ms(), 2000.0, "Shift+F8 first goes to the last problem");

    let mut app = app_with_problems(&scratch, &[1000.0, 2000.0]);
    f8(&mut app, Mods::NONE);
    app.save_export.output_problems[1].message = "Another reason".into();
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 1000.0, "another reason makes the list a new one");
}

#[test]
fn f8_without_a_place_to_go_leaves_the_playhead_alone() {
    let scratch = Scratch::new("problem-cursor-empty");
    let mut app = app_with_problems(&scratch, &[]);
    app.seek(500.0);
    let before = app.view_state_token();
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 500.0);
    assert_eq!(app.status(), "No problems to step through.");
    assert_ne!(app.view_state_token(), before);

    let mut app = app_with_problems(&scratch, &[f64::NAN, 2000.0]);
    app.seek(500.0);
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 500.0, "a problem without a time");
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 2000.0);
}
