use super::filters::{active_songs_filters, skipped_keywords_note, songs_count_label, stars_range_label};
use super::setup::{Setup, setup_checklist};
use super::*;
use egui_kittest::kittest::Queryable;
use serde_json::Value;

#[test]
fn creation_waits_for_capture_without_blocking_start_frames() {
    use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, step_until};
    use dawsu_application::HsStarterMode;
    use dawsu_test_support::Scratch;
    for mode in [HsStarterMode::CustomOnly, HsStarterMode::Default12] {
        let scratch = Scratch::new("start-lock");
        let (_, reference) = copy_synthetic_multi_diff(&scratch);
        let folder = reference.parent().unwrap().canonicalize().unwrap();
        let count = || std::fs::read_dir(&folder).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|ext| ext == "osu")).count();
        let before = count();
        let mut harness = build_harness_with_size(&scratch, egui::vec2(1280., 900.));
        let locks = scratch.path("data").join("mapset-locks");
        std::fs::create_dir_all(&locks).unwrap();
        let file = std::fs::File::create(locks.join(dawsu_foundation::digest::sha256_hex(folder.to_string_lossy().as_bytes()))).unwrap();
        file.lock().unwrap();
        let native = harness.state_mut();
        native.start.home = true;
        open_pick(&mut native.app, &mut native.start, Pick::Create(reference, mode));
        harness.run_steps(4);
        assert!(harness.state().start.home && harness.state().app.is_busy());
        assert_eq!(count(), before);
        drop(file);
        step_until(&mut harness, std::time::Duration::from_secs(30), |n| !n.app.is_busy() && n.app.document().is_some());
        assert_eq!(count(), before + 1);
        assert!(!harness.state().start.home);
    }
}

#[test]
fn the_start_screen_helpers_equal_the_recorded_js() {
    let c: Value = serde_json::from_str(include_str!("../../../src/cases/start.json")).unwrap();
    for x in c["recent"].as_array().unwrap() {
        let (name, diff) = recent_map_name(x[0].as_str().unwrap());
        assert_eq!((name.as_str(), diff.as_str()), (x[1][0].as_str().unwrap(), x[1][1].as_str().unwrap()), "{x}");
    }
    for x in c["hs"].as_array().unwrap() {
        assert_eq!(is_hitsound_version(x[0].as_str().unwrap_or("")), x[1].as_bool().unwrap(), "{x}");
    }
    for x in c["checklist"].as_array().unwrap() {
        let setup = Setup {
            output_device: x[0].as_str().unwrap(),
            songs_folder: x[1].as_str().unwrap(),
            key_preset: x[2].as_str().unwrap(),
            first_launch: x[3].as_bool().unwrap(),
            recent: x[4].as_u64().unwrap() as usize,
            has_document: x[5].as_bool().unwrap(),
            practice_tried: x[6].as_bool().unwrap(),
        };
        let (visible, done, steps) = setup_checklist(&setup, x[7].as_bool().unwrap());
        let want = &x[8];
        assert_eq!((visible, done as u64), (want["visible"].as_bool().unwrap(), want["completedCount"].as_u64().unwrap()), "{x}");
        for (step, w) in steps.iter().zip(want["steps"].as_array().unwrap()) {
            assert_eq!(
                (step.id, step.label, step.done, step.state.as_str(), step.detail.as_str(), step.action),
                (
                    w["id"].as_str().unwrap(),
                    w["label"].as_str().unwrap(),
                    w["done"].as_bool().unwrap(),
                    w["stateLabel"].as_str().unwrap(),
                    w["detail"].as_str().unwrap(),
                    w["action"].as_str().unwrap()
                ),
                "{x}"
            );
        }
    }
    for x in c["counts"].as_array().unwrap() {
        assert_eq!(songs_count_label(x[0].as_u64().unwrap() as usize, x[1].as_u64().unwrap() as usize, x[2].as_bool().unwrap()), x[3].as_str().unwrap(), "{x}");
    }
    assert_eq!(created_text(1_764_460_800_000), "2025-11-30 00:00 UTC");
    assert_eq!(mapset_heading(" A ", "T", "f"), "A - T");
    assert_eq!(mapset_heading("", " ", "123 folder"), "123 folder");
    assert_eq!(mapset_heading("A", "", "f"), "A");
}

#[test]
fn one_mapset_is_counted_in_the_singular() {
    assert_eq!(songs_count_label(1, 1, false), "1 mapset");
    assert_eq!(songs_count_label(1, 0, true), "0 online of 1 mapset");
}

#[test]
fn the_songs_filter_helpers_equal_the_recorded_js() {
    let c: Value = serde_json::from_str(include_str!("../../../src/cases/start-filters.json")).unwrap();
    for x in c["filters"].as_array().unwrap() {
        let f = &x[0];
        let (min, max) = (f["starsMin"].as_f64().unwrap(), f["starsMax"].as_f64().unwrap());
        assert_eq!(stars_range_label(min, max), x[1].as_str().unwrap(), "{x}");
        let mode = f["mode"].as_str().unwrap().parse::<u8>().ok();
        let names = active_songs_filters(mode, min, max, f["collection"].as_str().unwrap(), f["group"] == "myMaps");
        let want: Vec<&str> = x[2].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect();
        assert_eq!(names, want, "{x}");
    }
    for x in c["skipped"].as_array().unwrap() {
        let keys: Vec<String> = x[0].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect();
        assert_eq!(skipped_keywords_note(&keys), x[1].as_str().unwrap(), "{x}");
    }
}

/// R-UX-UITHREAD-2 (M2): the start screen never reads a recent .osu on the UI thread. The
/// frame that asks for the check shows each row as checking (not clickable, no Locate…,
/// even for a deleted map); a worker fills them in later.
#[test]
fn recent_maps_are_read_on_a_worker_not_in_the_frame() {
    let scratch = dawsu_test_support::Scratch::new("native-start-recent-worker");
    let map = scratch.path("Artist - Title (Me) [Hitsounds].osu");
    let gone = scratch.path("Artist - Title (Me) [Gone].osu");
    std::fs::write(&map, "osu file format v14\n\n[Metadata]\nVersion:Hitsounds\n\n[HitObjects]\n").unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.update_preferences(|p| p.recent = vec![map.clone(), gone.clone()]);
    let row = |path: &PathBuf, missing, checking| recent::Row { path: path.clone(), missing, checking };
    let mut start = Start::default();
    let ctx = egui::Context::default();
    let frame = |start: &mut Start, app: &mut Application| {
        ctx.run_ui(egui::RawInput::default(), |ui| {
            show(ui, app, start);
        })
        .textures_delta
        .clear();
    };
    frame(&mut start, &mut app);
    assert_eq!(start.recent.rows, vec![row(&map, false, true), row(&gone, false, true)], "the first frame must not ask the disk itself");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while start.recent.rows.iter().any(|r| r.checking) {
        assert!(std::time::Instant::now() < deadline, "the worker never answered");
        std::thread::sleep(std::time::Duration::from_millis(10));
        frame(&mut start, &mut app);
    }
    assert_eq!(start.recent.rows, vec![row(&map, false, false), row(&gone, true, false)]);
}

/// R-UX-START M5: a Songs folder that is gone shows why, with a button to choose another,
/// not "No mapsets found".
#[test]
fn a_missing_songs_folder_shows_the_error_and_a_choose_button() {
    let scratch = dawsu_test_support::Scratch::new("native-start-songs-missing");
    let mut harness = crate::smoke_tests::build_harness(&scratch);
    harness.state_mut().app.update_preferences(|p| p.songs_folder = scratch.path("No Such Songs"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    // The welcome text, before the folder is set, has the same button.
    while harness.query_by_label_contains("Can't read the Songs folder").is_none() {
        assert!(std::time::Instant::now() < deadline, "the list never showed the error");
        harness.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(harness.query_by_label("Choose Songs folder…").is_some());
    assert!(harness.query_by_label_contains("No mapsets found").is_none());
    // Another folder: the old error goes with the new search, not when it answers.
    let real = scratch.path("Real Songs");
    std::fs::create_dir_all(&real).unwrap();
    harness.state_mut().app.update_preferences(|p| p.songs_folder = real);
    harness.step();
    harness.step();
    assert!(harness.query_by_label_contains("Can't read the Songs folder").is_none(), "no stale error for the new folder");
}

/// R-UX-START L3: Dismiss in the setup steps is kept in the data folder, so a new start
/// screen (the next launch) stays without it.
#[test]
fn the_ready_checklist_dismiss_is_kept() {
    let scratch = dawsu_test_support::Scratch::new("native-start-dismiss-kept");
    let mut harness = crate::smoke_tests::build_harness(&scratch);
    harness.run_steps(2);
    harness.get_by_label_contains("Setup ").click();
    harness.run_steps(2);
    for step in ["Audio: ", "Songs folder: ", "Shortcuts: ", "First map: "] {
        assert!(harness.query_by_label_contains(step).is_some(), "{step}");
    }
    harness.get_by_label("Dismiss").click();
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("Setup ").is_none());
    harness.state_mut().start = Start::default();
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("Setup ").is_none(), "a new start screen keeps it dismissed");
}

/// R-UX-START L2: Try practice mapset refused (unsaved changes) keeps the start screen and
/// does not count as tried.
#[test]
fn a_refused_practice_open_keeps_the_start_screen() {
    let scratch = dawsu_test_support::Scratch::new("native-start-practice-refused");
    let mut harness = crate::smoke_tests::build_harness(&scratch);
    let map = crate::smoke_tests::copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Practice (Tests) [Test].osu");
    crate::smoke_tests::open_copied_map(&mut harness, map);
    harness.state_mut().app.command("selectAll");
    harness.state_mut().app.command("delete");
    assert!(harness.state().app.is_dirty());
    harness.state_mut().start.home = true;
    harness.run_steps(2);
    harness.get_by_label(top_actions::PRACTICE).click();
    harness.run_steps(2);
    assert!(harness.state().start.home, "the start screen stays");
    assert!(!harness.state().start.practice_tried);
    assert!(harness.query_by_label_contains("Save or discard").is_some(), "the refusal shows");
}

/// R-UX-START L2: an accepted practice open still closes the start screen and counts as tried.
#[test]
fn an_accepted_practice_open_leaves_the_start_screen() {
    let scratch = dawsu_test_support::Scratch::new("native-start-practice-accepted");
    let mut harness = crate::smoke_tests::build_harness(&scratch);
    harness.run_steps(2);
    harness.get_by_label(top_actions::PRACTICE).click();
    harness.step();
    assert!(harness.state().start.practice_tried);
    assert!(!harness.state().start.home);
    assert!(harness.state().app.is_busy() || harness.state().app.document().is_some(), "the open started");
}

/// R-UX-START L7: the button has the Map menu's name.
#[test]
fn the_hitsound_difficulty_button_uses_the_menu_name() {
    assert_eq!(open_song::CREATE, "New hitsound difficulty…");
    let scratch = dawsu_test_support::Scratch::new("native-start-hs-diff-card");
    let mut harness = crate::smoke_tests::build_harness(&scratch);
    harness.run_steps(2);
    harness.get_by_label("More ways to start").click();
    harness.run_steps(2);
    assert!(harness.query_by_label(open_song::CREATE).is_some());
}
