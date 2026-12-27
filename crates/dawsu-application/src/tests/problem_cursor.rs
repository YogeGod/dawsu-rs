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
fn f8_steps_forward_and_shift_f8_steps_back_through_the_problems() {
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
}

#[test]
fn shift_f8_first_goes_to_the_last_problem() {
    let scratch = Scratch::new("problem-cursor-back-first");
    let mut app = app_with_problems(&scratch, &[1000.0, 2000.0]);
    f8(&mut app, Mods::SHIFT);
    assert_eq!(app.position_ms(), 2000.0);
}

#[test]
fn f8_with_no_problems_stays_put_and_says_so() {
    let scratch = Scratch::new("problem-cursor-empty");
    let mut app = app_with_problems(&scratch, &[]);
    app.seek(500.0);
    let before = app.view_state_token();
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 500.0);
    assert_eq!(app.status(), "No problems to step through.");
    assert_ne!(app.view_state_token(), before);
}

#[test]
fn the_cursor_starts_over_when_the_problem_set_changes() {
    let scratch = Scratch::new("problem-cursor-reset");
    let mut app = app_with_problems(&scratch, &[1000.0, 2000.0]);
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 1000.0);
    app.set_output_problems_for_test(&[1500.0, 2500.0, 3000.0]);
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 1500.0, "a new problem set starts at its first problem");
}

#[test]
fn a_saved_f8_binding_beats_the_default_next_problem() {
    let scratch = Scratch::new("problem-cursor-override");
    let keys = scratch.path("Play.dawsukeys");
    std::fs::write(&keys, br#"{"version":1,"keys":{"play":["None+F8"]}}"#).unwrap();
    let mut app = app_with_problems(&scratch, &[1000.0, 2000.0]);
    app.seek(300.0);
    app.import_shortcuts(&keys).unwrap();
    let f8_commands: Vec<&str> = app.keymap().commands_for(KeyChord::new(Key::F8, Mods::NONE).combination()).collect();
    assert!(f8_commands.contains(&"play"), "{f8_commands:?}");
    assert!(!f8_commands.contains(&"nextProblem"), "{f8_commands:?}");
    f8(&mut app, Mods::NONE);
    assert!(app.position_ms() < 1000.0, "F8 runs the saved Play binding, not a problem jump");
}

#[test]
fn the_cursor_starts_over_when_the_reason_at_a_time_changes() {
    let scratch = Scratch::new("problem-cursor-reason");
    let mut app = app_with_problems(&scratch, &[1000.0, 2000.0]);
    f8(&mut app, Mods::NONE);
    app.save_export.output_problems[1].message = "Another reason".into();
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 1000.0, "the list is a new one");
}

#[test]
fn a_problem_without_a_time_does_not_move_the_playhead() {
    let scratch = Scratch::new("problem-cursor-untimed");
    let mut app = app_with_problems(&scratch, &[f64::NAN, 2000.0]);
    app.seek(500.0);
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 500.0);
    f8(&mut app, Mods::NONE);
    assert_eq!(app.position_ms(), 2000.0);
}
