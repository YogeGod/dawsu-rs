//! The first map a mapper opens: the short introduction that comes by itself, and what the
//! Overview says when it is over. The introduction is never opened by hand here.

use super::overview_screen::row_rect;
use super::*;
use crate::overview_screen::{Screen, row};
use crate::quick_start::QuickStart;
use dawsu_application::WorkspacePreset;
use std::path::Path;

const LOW: egui::Vec2 = egui::vec2(1280.0, 720.0);
const WAIT: Duration = Duration::from_secs(20);

/// One difficulty with a circle each half second, the first `whistles` of them whistles.
fn difficulty(scratch: &Scratch, version: &str, hits: usize, whistles: usize) -> PathBuf {
    let folder = scratch.path("mapset");
    fs::create_dir_all(&folder).unwrap();
    let objects: String = (1..=hits).map(|i| format!("256,192,{},1,{},0:0:0:0:\n", i * 500, if i <= whistles { 2 } else { 0 })).collect();
    let osu = format!(
        "osu file format v14\n\n[General]\nAudioFilename: audio.wav\nMode: 0\n\n[Metadata]\nTitle:First\nArtist:Tester\nCreator:Kettlefish\nVersion:{version}\nBeatmapID:0\nBeatmapSetID:-1\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,2,0,70,1,0\n\n[HitObjects]\n{objects}"
    );
    let path = folder.join(format!("Tester - First (Kettlefish) [{version}].osu"));
    fs::write(&path, osu).unwrap();
    path
}

/// A silent song.
fn song(scratch: &Scratch, seconds: u32) {
    let (rate, bytes) = (8000u32, 8000 * 2 * seconds);
    let mut wav = Vec::new();
    for part in [&b"RIFF"[..], &(36 + bytes).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes()] {
        wav.extend_from_slice(part);
    }
    for part in [&rate.to_le_bytes()[..], &(rate * 2).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &bytes.to_le_bytes()] {
        wav.extend_from_slice(part);
    }
    wav.resize(wav.len() + bytes as usize, 0);
    fs::write(scratch.path("mapset").join("audio.wav"), wav).unwrap();
}

/// The app as it starts outside the tests: the first map brings the introduction.
fn fresh(scratch: &Scratch, size: egui::Vec2) -> Harness<'static, Native> {
    let mut harness = build_harness_with_size(scratch, size);
    harness.state_mut().quick = QuickStart::default();
    harness
}

/// Opens `map` and waits until its mapset is read.
fn open(harness: &mut Harness<'_, Native>, map: &Path) {
    let count = fs::read_dir(map.parent().unwrap()).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "osu")).count();
    harness.state_mut().app.request_open(map.to_path_buf());
    step_until(harness, WAIT, |n| {
        n.app.document().is_some() && !n.app.is_busy() && n.app.mapset_overview().rows.len() == count && !n.app.mapset_overview_in_flight()
    });
    harness.run_steps(4);
}

fn is_at(harness: &Harness<'_, Native>, step: usize) -> bool {
    harness.query_by_label_contains(&format!("{step} OF 3")).is_some()
}

fn button<'a>(harness: &'a Harness<'_, Native>, label: &'a str) -> egui_kittest::Node<'a> {
    harness.get_by_role_and_label(egui::accesskit::Role::Button, label)
}

fn has_text(harness: &Harness<'_, Native>, wanted: &str) -> bool {
    harness.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == wanted))
}

fn hold(harness: &mut Harness<'_, Native>, key: egui::Key, pressed: bool) {
    harness.event(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
    harness.step();
}

fn done(scratch: &Scratch) -> PathBuf {
    scratch.path("data").join("quick-start-done")
}

fn open_difficulty(harness: &Harness<'_, Native>) -> String {
    harness.state().app.document().unwrap().file.value("Metadata", "Version").unwrap()
}

#[test]
fn the_first_spotlight_names_the_difficulty_without_lighting_up_a_blocked_button() {
    for size in [LOW, DEFAULT_SIZE] {
        let scratch = Scratch::new("first-use-spotlight");
        let (_, hard) = overview_screen::four_diff_mapset(&scratch);
        let mut harness = fresh(&scratch, size);
        open(&mut harness, &hard);
        assert!(is_at(&harness, 1));
        let spot = crate::tour_targets::get(&harness.ctx, crate::tour_targets::TourTarget::OverviewSelected).unwrap();
        let open = button(&harness, row::OPEN).rect();
        assert!(spot.height() > 15.0 && !spot.expand(5.0).intersects(open), "{spot:?} vs {open:?}");
    }
}

#[test]
fn the_first_map_brings_three_steps_and_ends_at_the_picked_difficulty() {
    for size in [LOW, DEFAULT_SIZE] {
        let scratch = Scratch::new("first-use-intro");
        let (_, hard) = overview_screen::four_diff_mapset(&scratch);
        let normal = hard.with_file_name("dawsu! - Journey (Tests) [Normal].osu");
        let mut harness = fresh(&scratch, size);
        harness.state_mut().app.update_preferences(|p| (p.show_browser, p.show_inspector) = (true, false));
        harness.state_mut().app.set_workspace_preset(WorkspacePreset::Focus);
        let layout = |n: &Native| {
            let p = n.app.preferences();
            (p.workspace_preset, p.show_browser, p.show_inspector, p.show_controller, p.right_zone_tab.clone(), p.slider_samples_drawer_open, n.mixer.open)
        };
        let before = layout(harness.state());
        open(&mut harness, &normal);
        assert!(harness.state().quick.is_open() && harness.state().quick.mandatory, "{size:?}: it opens by itself");
        assert!(is_at(&harness, 1), "{size:?}: three short steps");
        assert_eq!(harness.state().overview.screen, Screen::Overview);
        for way_out in ["Skip tour", "Close tour", "Extended tour"] {
            assert!(harness.query_by_label(way_out).is_none(), "{way_out}");
        }
        // Escape, a click beside the card and the keys of the screen under it do nothing.
        for key in [egui::Key::Escape, egui::Key::ArrowDown, egui::Key::F2, egui::Key::Tab] {
            harness.key_press(key);
            harness.run_steps(3);
        }
        let below = button(&harness, row::OPEN).rect().center();
        for at in [below, egui::pos2(size.x - 30.0, size.y - 60.0)] {
            click_at(&mut harness, at, 1);
            harness.run_steps(3);
        }
        assert!(is_at(&harness, 1), "{size:?}: nothing skips it");
        // Mouse, then keys, both ways.
        for (label, step) in [("Next", 2), ("Back", 1)] {
            button(&harness, label).click();
            harness.run_steps(4);
            assert!(is_at(&harness, step), "{label}");
        }
        for (key, step) in [(egui::Key::Enter, 2), (egui::Key::ArrowLeft, 1), (egui::Key::Enter, 2), (egui::Key::Enter, 3)] {
            harness.key_press(key);
            harness.run_steps(4);
            assert!(is_at(&harness, step), "{key:?} goes to {step}");
        }
        assert!(harness.query_by_label("Finish").is_some());
        assert!(!done(&scratch).exists(), "not finished yet");
        // Enter stays down: the introduction ends and the difficulty does not open.
        for _ in 0..20 {
            hold(&mut harness, egui::Key::Enter, true);
        }
        assert!(!harness.state().quick.is_open());
        assert_eq!(harness.state().overview.screen, Screen::Overview, "{size:?}: the last Enter goes no further");
        assert_eq!(harness.state().overview.pending, None);
        hold(&mut harness, egui::Key::Enter, false);
        assert!(done(&scratch).is_file());
        assert_eq!(layout(harness.state()), before, "the panels are as they were");
        // The picked difficulty, with its button right under its name.
        assert_eq!(open_difficulty(&harness), "Normal");
        assert_eq!(harness.state().overview.selected, harness.state().app.document().map(|d| d.path.clone()));
        let (name, action) = (row_rect(&harness, "Normal"), button(&harness, row::OPEN).rect());
        assert_rect_in_viewport(action, harness.ctx.content_rect(), "Open in editor");
        assert!(action.top() - name.top() < 60.0, "{action:?} in {name:?}");
        harness.key_press(egui::Key::Enter);
        step_until(&mut harness, WAIT, |n| n.overview.is_editor() && !n.app.is_busy());
        assert_eq!(open_difficulty(&harness), "Normal");
        // The next map does not bring it again.
        harness.state_mut().app.request_open(hard);
        step_until(&mut harness, WAIT, |n| !n.app.is_busy() && n.app.document().is_some_and(|d| d.path.to_string_lossy().contains("[Hard]")));
        harness.run_steps(4);
        assert!(!harness.state().quick.is_open());
    }
}

/// Holding a key goes one step, not through all of them.
#[test]
fn a_held_key_goes_one_step() {
    let scratch = Scratch::new("first-use-held");
    let mut harness = fresh(&scratch, LOW);
    open(&mut harness, &difficulty(&scratch, "Hard", 10, 0));
    for _ in 0..10 {
        hold(&mut harness, egui::Key::Enter, true);
    }
    assert!(is_at(&harness, 2));
}

#[test]
fn a_profile_that_finished_the_old_tour_is_left_alone() {
    let scratch = Scratch::new("first-use-done");
    fs::create_dir_all(scratch.path("data")).unwrap();
    fs::write(done(&scratch), b"1").unwrap();
    let mut harness = fresh(&scratch, LOW);
    open(&mut harness, &difficulty(&scratch, "Hard", 10, 0));
    assert!(!harness.state().quick.is_open());
}

/// The mark that it is done can't be written: it says so and gets out of the way.
#[test]
fn a_mark_that_cannot_be_written_is_said_and_does_not_trap_the_mapper() {
    let scratch = Scratch::new("first-use-no-mark");
    fs::create_dir_all(done(&scratch)).unwrap();
    let mut harness = fresh(&scratch, LOW);
    let (hard, easy) = (difficulty(&scratch, "Hard", 10, 0), difficulty(&scratch, "Easy", 5, 0));
    open(&mut harness, &hard);
    for _ in 0..3 {
        harness.key_press(egui::Key::Enter);
        harness.run_steps(4);
    }
    assert!(!harness.state().quick.is_open());
    assert!(harness.query_by_label_contains("introduction will show again").is_some());
    open(&mut harness, &easy);
    assert!(!harness.state().quick.is_open(), "not twice in one session");
}

/// A mapper who opens maps straight in the editor sees the Overview only for the introduction.
#[test]
fn the_introduction_goes_back_to_the_editor_when_maps_open_there() {
    let scratch = Scratch::new("first-use-editor");
    let mut harness = fresh(&scratch, LOW);
    harness.state_mut().app.update_preferences(|p| p.open_mapset_in_overview = false);
    open(&mut harness, &difficulty(&scratch, "Hard", 10, 0));
    assert!(is_at(&harness, 1) && !harness.state().overview.is_editor());
    assert!(harness.query_by_label(row::OPEN).is_some(), "the open difficulty is the selected one");
    for _ in 0..3 {
        harness.key_press(egui::Key::Enter);
        harness.run_steps(4);
    }
    assert!(harness.state().overview.is_editor() && !harness.state().quick.is_open());
}

/// Help has the long tour. Closing it early does not count as having seen the introduction.
#[test]
fn the_tour_in_help_can_be_closed_and_does_not_replace_the_introduction() {
    let scratch = Scratch::new("first-use-help");
    let mut harness = fresh(&scratch, DEFAULT_SIZE);
    harness.run_steps(3);
    click_menu_item(&mut harness, "Help", "Quick start tour");
    assert!(harness.query_by_label_contains("1 OF 24").is_some());
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().quick.is_open() && !done(&scratch).exists());
    open(&mut harness, &difficulty(&scratch, "Hard", 10, 0));
    assert!(is_at(&harness, 1));
}

/// The opened difficulty is far down a long list: its name and button are on screen at once.
#[test]
fn the_picked_difficulty_of_a_big_mapset_is_in_sight() {
    let scratch = Scratch::new("first-use-reveal");
    difficulty(&scratch, "Hitsounds", 40, 12);
    for i in 0..14 {
        difficulty(&scratch, &format!("Extra {i:02}"), 60 - i, 0);
    }
    let last = difficulty(&scratch, "Zzz", 2, 0);
    let mut harness = build_harness_with_size(&scratch, LOW);
    open(&mut harness, &last);
    harness.run_steps(20);
    let action = button(&harness, row::OPEN).rect();
    let list = egui::Rect::from_min_max(egui::pos2(0.0, row_rect(&harness, "Hitsounds").bottom()), egui::pos2(LOW.x, LOW.y - crate::map_scene::layout::INFO_H));
    assert!(list.contains_rect(action), "{action:?} outside {list:?}");
}

/// "Open in editor" is for the selected difficulty, "Continue" names the one it goes to.
#[test]
fn continue_names_another_difficulty_and_open_never_goes_there() {
    let scratch = Scratch::new("first-use-continue");
    difficulty(&scratch, "Hitsounds", 40, 12);
    let hard = difficulty(&scratch, "Hard", 40, 0);
    let mut harness = build_harness_with_size(&scratch, LOW);
    open(&mut harness, &hard);
    let elsewhere = "Continue [Hitsounds] from 0:06";
    assert!(harness.query_by_label(elsewhere).is_some());
    harness.get_by_label(row::OPEN).click();
    step_until(&mut harness, WAIT, |n| n.overview.is_editor() && !n.app.is_busy());
    assert_eq!(open_difficulty(&harness), "Hard");
    harness.key_press(overview_shortcut());
    harness.run_steps(3);
    harness.get_by_label(elsewhere).click();
    harness.run_steps(2);
    assert_eq!(harness.state().overview.pending.as_ref().map(|p| p.ms), Some(6000.0), "at the last hitsound");
    step_until(&mut harness, WAIT, |n| n.overview.is_editor() && !n.app.is_busy());
    assert_eq!(open_difficulty(&harness), "Hitsounds");
    harness.key_press(overview_shortcut());
    harness.run_steps(3);
    harness.state_mut().overview.selected = harness.state().app.document().map(|d| d.path.clone());
    harness.run_steps(3);
    assert!(harness.query_by_label("Continue from 0:06").is_some(), "the selected one needs no name");
}

fn overview_shortcut() -> egui::Key {
    crate::overview_screen::SHORTCUT
}

#[test]
fn a_length_is_a_guess_until_the_song_is_read() {
    let scratch = Scratch::new("first-use-length");
    // The last object at 5 s: the guess is 7 s.
    let hard = difficulty(&scratch, "Hard", 10, 0);
    let mut harness = build_harness_with_size(&scratch, LOW);
    open(&mut harness, &hard);
    step_until(&mut harness, WAIT, |n| !n.app.is_song_loading());
    harness.run_steps(3);
    assert!(has_text(&harness, "~0:07"), "a song that can't be read");

    song(&scratch, 9);
    let mut harness = build_harness_with_size(&scratch, LOW);
    open(&mut harness, &hard);
    step_until(&mut harness, WAIT, |n| !n.app.is_song_loading() && !n.app.active_waveform().is_empty());
    harness.run_steps(3);
    assert!(has_text(&harness, "0:09") && !has_text(&harness, "~0:07"), "the song itself");
}

#[test]
fn a_missing_star_rating_says_why() {
    let scratch = Scratch::new("first-use-stars");
    difficulty(&scratch, "Hitsounds", 40, 12);
    let hard = difficulty(&scratch, "Hard", 40, 0);
    let mut harness = build_harness_with_size(&scratch, LOW);
    open(&mut harness, &hard);
    let badge = |h: &Harness<'_, Native>| row_rect(h, "Hard").left_top() + egui::vec2(crate::map_scene::paint::INSET + 22.0, 27.0);
    let at = badge(&harness);
    assert!(has_text(&harness, "–"), "no made-up rating");
    harness.event(egui::Event::PointerMoved(at));
    harness.run_steps(60);
    assert!(harness.query_by_label_contains("No star rating").is_some());
    overview_screen::set_stars(&mut harness, &[("Hard", 4.5)]);
    harness.run_steps(60);
    assert!(has_text(&harness, "4.50★"));
    assert!(harness.query_by_label_contains("No star rating").is_none());
}
