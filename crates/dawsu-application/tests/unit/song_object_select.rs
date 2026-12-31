use super::*;
use dawsu_test_support::Scratch;
use std::fs;

fn open_three_object_map(scratch: &Scratch) -> Application {
    open_three_object_map_with_index(scratch, 0)
}

/// The map's one timing point plays custom sample index `index`.
fn open_three_object_map_with_index(scratch: &Scratch, index: u32) -> Application {
    let path = scratch.path("WerTest.osu");
    let raw = format!(
        concat!(
            "osu file format v14\r\n",
            "[General]\r\nMode:0\r\n",
            "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
            "[TimingPoints]\r\n0,500,4,2,{},80,1,0\r\n",
            "[HitObjects]\r\n",
            "100,100,1000,1,0,0:0:0:0:\r\n",
            "200,100,1500,2,0,L|360:100,1,140,0|0,0:0|0:0,0:0:0:0:\r\n",
            "300,100,2500,1,0,0:0:0:0:\r\n",
        ),
        index
    );
    fs::write(&path, raw).unwrap();
    let mut app = Application::headless_persistent(scratch.path("data"));
    crate::tests::open(&mut app, path);
    app
}

fn has_addition_at_time(app: &Application, time_ms: f64, addition: Hitsound) -> bool {
    let hits = app.document().unwrap().composer.hitsounds();
    let target = Sound::Hit(addition);
    hits.moments()
        .iter()
        .filter(|m| (m.time().ms() - time_ms).abs() < 1.0)
        .any(|m| m.hits().any(|l| matches!(l, SampleIdentity::Standard { sound, .. } if *sound == target)))
}

#[test]
fn single_select_shift_multiselect_and_arrow_stepping() {
    let scratch = Scratch::new("song-obj-select-step");
    let mut app = open_three_object_map(&scratch);
    assert!(!app.has_song_object_selection());

    // Single select object 0
    assert_eq!(app.select_song_object(0, false), Some(1000.0));
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([0]));

    // Step right -> object 1
    assert_eq!(app.step_song_object_selection(1, false), Some(1500.0));
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([1]));

    // Shift+Right -> extends to {1, 2}
    assert_eq!(app.step_song_object_selection(1, true), Some(2500.0));
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([1, 2]));

    // Shift+Right at end clamps cleanly to 2
    assert_eq!(app.step_song_object_selection(1, true), Some(2500.0));
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([1, 2]));

    // Shift+Click object 0 adds it, Shift+Click again removes it
    assert_eq!(app.select_song_object(0, true), Some(1000.0));
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([0, 1, 2]));
    assert_eq!(app.select_song_object(0, true), Some(1000.0));
    assert_eq!(app.selected_song_objects(), &BTreeSet::from([1, 2]));

    // Clear
    app.clear_song_object_selection();
    assert!(!app.has_song_object_selection());
}

#[test]
fn wer_toggles_whistle_finish_clap_on_selected_objects_in_one_undo_step() {
    let scratch = Scratch::new("song-obj-wer-undo");
    let mut app = open_three_object_map(&scratch);

    // Select circle 0 (1000 ms) + circle 2 (2500 ms)
    app.select_song_object(0, false);
    app.select_song_object(2, true);

    // W -> Whistle on both
    assert!(app.toggle_song_objects_addition(Hitsound::Whistle));
    assert!(has_addition_at_time(&app, 1000.0, Hitsound::Whistle));
    assert!(has_addition_at_time(&app, 2500.0, Hitsound::Whistle));
    assert!(!has_addition_at_time(&app, 1500.0, Hitsound::Whistle));

    // E -> Finish on both; R -> Clap on both
    assert!(app.toggle_song_objects_addition(Hitsound::Finish));
    assert!(app.toggle_song_objects_addition(Hitsound::Clap));
    assert!(has_addition_at_time(&app, 1000.0, Hitsound::Finish));
    assert!(has_addition_at_time(&app, 2500.0, Hitsound::Clap));

    // Single Undo removes Clap from BOTH objects at once
    app.command("undo");
    assert!(!has_addition_at_time(&app, 1000.0, Hitsound::Clap));
    assert!(!has_addition_at_time(&app, 2500.0, Hitsound::Clap));
    assert!(has_addition_at_time(&app, 1000.0, Hitsound::Finish));

    // W again removes Whistle from both because all selected already have it
    assert!(app.toggle_song_objects_addition(Hitsound::Whistle));
    assert!(!has_addition_at_time(&app, 1000.0, Hitsound::Whistle));
    assert!(!has_addition_at_time(&app, 2500.0, Hitsound::Whistle));
}

#[test]
fn undoing_a_wer_toggle_removes_the_lane_it_added_and_redo_shows_it_again() {
    let scratch = Scratch::new("song-obj-wer-undo-lane");
    // Custom index 1: the whistle lane W places is not in the lane list yet.
    let mut app = open_three_object_map_with_index(&scratch, 1);
    let lanes_start = app.document().unwrap().composer.lanes.clone();
    app.select_song_object(0, false);

    assert!(app.toggle_song_objects_addition(Hitsound::Whistle));
    let lanes_after = app.document().unwrap().composer.lanes.clone();
    assert!(lanes_after.len() > lanes_start.len(), "W adds the whistle lane: {lanes_after:?}");

    app.command("undo");
    assert!(!has_addition_at_time(&app, 1000.0, Hitsound::Whistle));
    assert_eq!(app.document().unwrap().composer.lanes, lanes_start, "Undo removes the lane W added");

    app.command("redo");
    assert!(has_addition_at_time(&app, 1000.0, Hitsound::Whistle));
    assert_eq!(app.document().unwrap().composer.lanes, lanes_after, "Redo shows the lane again");
}

#[test]
fn wer_respects_default_hitsound_mode() {
    let scratch = Scratch::new("song-obj-wer-default");
    let mut app = open_three_object_map(&scratch);
    app.set_default_hitsound_mode(true);
    app.select_song_object(0, false);

    assert!(app.toggle_song_objects_addition(Hitsound::Whistle));
    let hits = app.document().unwrap().composer.hitsounds();
    let m = hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
    assert!(
        m.hits().any(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Whistle), index, .. } if index.get() == 0)),
        "Default mode must place canonical index-0 skin whistle"
    );
}
