//! Choosing another difficulty of the open song keeps the passage in view.

use super::*;

const WAIT: Duration = Duration::from_secs(20);
/// The first time in view and the milliseconds per pixel, set on the timeline alone.
const VIEW: (f64, f64) = (28_500.0, 3.0);

fn mapset(scratch: &Scratch) -> PathBuf {
    let folder = scratch.path("mapset");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("audio.wav"), dawsu_test_support::wav16(8_000, 1, &vec![900; 8_000 * 90])).unwrap();
    for version in ["HS", "Takenite", "Aleph-1"] {
        let text = format!(
            "osu file format v14\n\n[General]\nAudioFilename: audio.wav\nMode: 0\n\n[Metadata]\nTitle:Switch\nArtist:Tester\nCreator:Tests\nVersion:{version}\n\n[TimingPoints]\n0,500,4,2,0,70,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"
        );
        fs::write(folder.join(format!("Tester - Switch (Tests) [{version}].osu")), text).unwrap();
    }
    folder.join("Tester - Switch (Tests) [HS].osu")
}

fn at(scratch: &Scratch, ms: f64, start_ms: f64, follow: bool) -> Harness<'static, Native> {
    let map = mapset(scratch);
    let mut harness = build_harness(scratch);
    harness.state_mut().app.update_preferences(|p| p.follow = follow);
    open_copied_map(&mut harness, map);
    settled(&mut harness, "HS");
    let native = harness.state_mut();
    native.app.set_simulated_playing_for_tests(Some(false));
    native.app.seek_timeline(ms);
    (native.view.start_ms, native.view.ms_per_px) = (start_ms, VIEW.1);
    harness.run_steps(2);
    harness
}

fn is_open(native: &Native, version: &str) -> bool {
    native.app.document().is_some_and(|d| crate::strip::label(&d.path) == version)
}

fn settled(harness: &mut Harness<'_, Native>, version: &str) {
    step_until(harness, WAIT, |n| is_open(n, version) && !n.app.is_busy() && !n.app.is_song_loading());
    harness.run_steps(3);
}

/// Clicks the tab of `version`, the topmost text with its name.
fn click_tab(harness: &mut Harness<'_, Native>, version: &str) {
    let texts = harness.output().shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == version => Some(t.visual_bounding_rect().center()),
        _ => None,
    });
    let tab = texts.min_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or_else(|| panic!("no tab {version}"));
    harness.event(egui::Event::PointerMoved(tab));
    for pressed in [true, false] {
        mouse_button(harness, tab, egui::PointerButton::Primary, pressed, egui::Modifiers::NONE);
    }
    harness.step();
}

#[track_caller]
fn stays(harness: &Harness<'_, Native>, ms: f64, start_ms: f64) {
    let native = harness.state();
    let (view, app) = (&native.view, &native.app);
    assert!((app.position_ms() - ms).abs() < 0.01, "the playhead went to {}", app.position_ms());
    assert!((view.start_ms - start_ms).abs() < 0.01 && (view.ms_per_px - VIEW.1).abs() < 1e-6, "the view went to {} at {}", view.start_ms, view.ms_per_px);
    assert!(!app.is_playing());
}

#[test]
fn the_strip_goes_there_and_back_at_the_same_passage_with_follow_on_and_off() {
    for follow in [false, true] {
        let scratch = Scratch::new("switch-strip");
        for (ms, start, other) in [(30_000.0, VIEW.0, "Takenite"), (60_000.0, 58_000.0, "Aleph-1")] {
            let mut harness = at(&scratch, ms, start, follow);
            for version in [other, "HS"] {
                click_tab(&mut harness, version);
                settled(&mut harness, version);
                stays(&harness, ms, start);
            }
        }
    }
}

#[test]
fn the_difficulty_menu_stays_at_the_passage() {
    let scratch = Scratch::new("switch-menu");
    let mut harness = at(&scratch, 30_000.0, VIEW.0, true);
    click_submenu_item(&mut harness, "Map", "Difficulty", "[Takenite]");
    settled(&mut harness, "Takenite");
    stays(&harness, 30_000.0, VIEW.0);
}

#[test]
fn the_difficulty_panel_stays_at_the_passage() {
    let scratch = Scratch::new("switch-panel");
    let mut harness = at(&scratch, 30_000.0, VIEW.0, true);
    harness.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.right_zone_tab = "difficulty".into();
    });
    // Its report comes from a worker and moves the rows down.
    step_until(&mut harness, WAIT, |n| n.inspector.checks.live_rc_report().is_some());
    harness.run_steps(12);
    let zone = harness.state().zones.right_zone.expect("the panel");
    let rows: Vec<_> = harness.query_all_by_label("Takenite").map(|n| (n.rect(), n.accesskit_node().role())).collect();
    let row = harness.query_all_by_label("Takenite").rfind(|n| zone.contains(n.rect().center()));
    row.unwrap_or_else(|| panic!("no row in {zone:?}: {rows:?}")).click();
    harness.run_steps(2);
    assert!(harness.state().app.is_busy() || is_open(harness.state(), "Takenite"), "the click opened nothing: {rows:?} in {zone:?}");
    settled(&mut harness, "Takenite");
    stays(&harness, 30_000.0, VIEW.0);
}

#[test]
fn a_switch_while_the_timeline_follows_the_song_takes_the_view_on_screen() {
    let scratch = Scratch::new("switch-following");
    let mut harness = at(&scratch, 30_000.0, VIEW.0, true);
    harness.state_mut().app.update_preferences(|p| p.return_on_stop = true);
    harness.state_mut().app.set_simulated_playing_for_tests(Some(true));
    harness.state_mut().app.advance_simulated_playback_for_tests(20_000.0);
    harness.run_steps(2);
    let start = harness.state().view.start_ms;
    assert!(start > 40_000.0, "the timeline followed the song to {start}");
    click_tab(&mut harness, "Takenite");
    settled(&mut harness, "Takenite");
    stays(&harness, 50_000.0, start);
}

#[test]
fn a_cancelled_question_and_a_failed_open_leave_the_view_alone() {
    let scratch = Scratch::new("switch-stays");
    let mut harness = at(&scratch, 30_000.0, VIEW.0, true);
    let gone = scratch.path("mapset").join("Tester - Switch (Tests) [Aleph-1].osu");
    fs::remove_file(&gone).unwrap();
    click_tab(&mut harness, "Aleph-1");
    step_until(&mut harness, WAIT, |n| !n.app.is_busy() && n.app.error().is_some());
    assert!(is_open(harness.state(), "HS"));
    stays(&harness, 30_000.0, VIEW.0);
    harness.state_mut().app.clear_error();
    harness.run_steps(2);

    harness.state_mut().app.command("selectAll");
    harness.state_mut().app.selection_volume(55, false);
    assert!(harness.state().app.is_dirty());
    harness.run_steps(2);
    click_tab(&mut harness, "Takenite");
    harness.run_steps(2);
    assert!(harness.state().app.has_pending_open());
    harness.get_by_label("Cancel").click();
    harness.run_steps(3);
    assert!(!harness.state().app.has_pending_open() && is_open(harness.state(), "HS"));
    stays(&harness, 30_000.0, VIEW.0);
}
