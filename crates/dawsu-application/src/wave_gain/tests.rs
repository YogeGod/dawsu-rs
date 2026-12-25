use super::*;
use dawsu_test_support::Scratch;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn open(app: &mut Application, path: PathBuf) {
    app.request_open(path);
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

#[test]
fn the_vertical_zoom_is_clamped_to_a_quarter_and_eight_times() {
    assert_eq!(clamp(0.01), MIN);
    assert_eq!(clamp(100.0), MAX);
    assert_eq!(clamp(f32::NAN), 1.0);
    assert_eq!(clamp(f32::INFINITY), 1.0);
    assert_eq!(stepped(MAX, 5), MAX, "stepping up stops at 8x");
    assert_eq!(stepped(MIN, -5), MIN, "stepping down stops at 0.25x");
    assert!((stepped(1.0, 4) - 2.0).abs() < 1e-3, "four notches double the height");
    assert_eq!(stepped(stepped(1.0, 3), -3), 1.0, "stepping back lands on 1x");
    let mut app = Application::headless();
    let before = app.editor_view.view_revision;
    app.set_wave_gain(50.0);
    assert_eq!(app.wave_gain(), MAX);
    assert!(app.editor_view.view_revision > before, "a zoom change is a view change");
    app.step_wave_gain(-100);
    assert_eq!(app.wave_gain(), MIN);
    assert_eq!(label(2.0), "2.0x");
    assert_eq!(label(0.5), "0.50x");
}

#[test]
fn the_vertical_zoom_is_saved_per_map_and_comes_back_on_reopen() {
    let fixture = Scratch::new("wave-gain-per-map");
    let a = fixture.path("a.osu");
    let b = fixture.path("b.osu");
    for path in [&a, &b] {
        std::fs::write(path, include_bytes!("../../tests/project-fixture.osu")).unwrap();
    }
    let root = fixture.path("sessions");
    let mut app = Application::headless();
    app.doc_session.project_root = Some(root.clone());
    open(&mut app, a.clone());
    assert_eq!(app.wave_gain(), 1.0, "a new map starts at 1x");
    app.set_wave_gain(0.5);
    app.save_session().unwrap();

    let mut other = Application::headless();
    other.doc_session.project_root = Some(root.clone());
    open(&mut other, b);
    assert_eq!(other.wave_gain(), 1.0, "another map keeps its own zoom");

    let mut reopened = Application::headless();
    reopened.doc_session.project_root = Some(root);
    reopened.set_wave_gain(3.0);
    open(&mut reopened, a);
    assert_eq!(reopened.wave_gain(), 0.5, "the map's saved zoom comes back");
}

#[test]
fn the_default_zoom_is_not_written_and_older_projects_read_as_1x() {
    assert_eq!(saved(1.0), None);
    assert_eq!(saved(2.0), Some(2.0));
    assert_eq!(saved(20.0), Some(MAX));
    let settings: crate::project::SessionSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(settings.wave_gain, None);
}
