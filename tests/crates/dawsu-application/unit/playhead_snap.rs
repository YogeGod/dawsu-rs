use crate::Application;
use dawsu_editor::tempo::SnapMode;
use dawsu_test_support::Scratch;
use std::fs;
use std::time::Duration;

fn open_tempo_change_map(scratch: &Scratch) -> (Application, std::path::PathBuf) {
    let map = scratch.path("Artist - TempoShift (Mapper) [Insane].osu");
    let osu = "\
osu file format v14

[General]
AudioFilename: audio.mp3
Mode: 0

[Metadata]
Title:TempoShift
Artist:Artist
Creator:Mapper
Version:Insane

[Editor]
Bookmarks: 500, 3200

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:8
ApproachRate:9

[TimingPoints]
0,500,4,2,0,70,1,0
2000,300,4,2,0,80,1,0

[HitObjects]
256,192,1000,1,8,2:2:0:70:
256,192,1500,1,2,2:2:0:75:
256,192,2600,1,4,2:2:0:80:
256,192,4400,1,8,2:2:0:85:
";
    fs::write(&map, osu).expect("write test .osu");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map.clone());
    // Poll until loaded or the deadline passes; under load 1 s was too tight.
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        app.poll();
        if (app.document().is_some() && !app.is_busy()) || std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.document().is_some(), "map must finish loading");
    (app, map)
}

#[test]
fn snap_playhead_ms_handles_divisors_mid_map_tempo_change_ctrl_bypass_and_modes() {
    let scratch = Scratch::new("fix04-app-snap");
    let (mut app, _) = open_tempo_change_map(&scratch);

    // 1/4 snap: 125 ms grid in 0..2000 ms (120 BPM), 75 ms grid from 2000 ms onward (200 BPM).
    app.set_snap_options(true, 1, 4, SnapMode::Grid);
    assert_eq!(app.snap_playhead_ms(1148.0, false), 1125.0);
    assert_eq!(app.snap_playhead_ms(1148.0, true), 1148.0, "Ctrl/Cmd bypasses snap");
    assert_eq!(app.snap_playhead_ms(2162.0, false), 2150.0);
    assert_eq!(app.snap_playhead_ms(2162.0, true), 2162.0);
    // Near the 2000 ms red line from the earlier section, lazer snap picks the red line at 2000 ms.
    assert_eq!(app.snap_playhead_ms(1960.0, false), 2000.0);

    // 1/3 snap in the 200 BPM section (100 ms steps): 2241 ms -> 2200 ms.
    app.set_snap_options(true, 1, 3, SnapMode::Grid);
    assert!((app.snap_playhead_ms(2241.0, false) - 2200.0).abs() < 1e-6);

    // Objects mode snaps to nearest gameplay object unless Ctrl/Cmd is held.
    app.set_snap_options(true, 1, 4, SnapMode::Objects);
    assert_eq!(app.snap_playhead_ms(2420.0, false), 2600.0);
    assert_eq!(app.snap_playhead_ms(2420.0, true), 2420.0);

    // Snap disabled returns exact unsnapped position.
    app.set_snap_options(false, 1, 4, SnapMode::Grid);
    assert_eq!(app.snap_playhead_ms(2162.0, false), 2162.0);
}

#[test]
fn internal_open_reload_and_timeline_scrub_do_not_bump_explicit_seek_revision() {
    let scratch = Scratch::new("fix04-seek-revision");
    let (mut app, map) = open_tempo_change_map(&scratch);

    // Initial map open must leave explicit seek revision at 0.
    assert_eq!(app.playhead_seek_revision(), 0);

    // Timeline ruler click/scrub updates cursor without bumping explicit jump revision.
    app.seek_timeline(1250.0);
    assert_eq!(app.position_ms(), 1250.0);
    assert_eq!(app.playhead_seek_revision(), 0);

    // Reloading the same map while stopped restores cursor internally without bumping revision.
    app.request_open(map);
    for _ in 0..200 {
        app.poll();
        if !app.is_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.playhead_seek_revision(), 0);

    // Deliberate navigation commands bump playhead_seek_revision.
    app.jump_to_bookmark(3200.0);
    assert_eq!(app.position_ms(), 3200.0);
    let rev_after_bookmark = app.playhead_seek_revision();
    assert_eq!(rev_after_bookmark, 1);

    app.command("start");
    assert_eq!(app.position_ms(), 0.0);
    assert_eq!(app.playhead_seek_revision(), rev_after_bookmark + 1);
}

#[test]
fn grid_seek_steps_snaps_to_objects_when_objects_mode_selected() {
    let scratch = Scratch::new("fix04-objects-scroll-snap");
    let (mut app, _) = open_tempo_change_map(&scratch);
    // Objects in open_tempo_change_map are at 1000, 1500, 2600, 4400 ms.
    app.set_snap_options(true, 1, 4, SnapMode::Objects);
    app.seek(0.0);

    // Single-step forward walks strictly from object to object.
    app.command("seekForward");
    assert_eq!(app.position_ms(), 1000.0);
    app.command("seekForward");
    assert_eq!(app.position_ms(), 1500.0);
    app.command("seekForward");
    assert_eq!(app.position_ms(), 2600.0);
    app.command("seekForward");
    assert_eq!(app.position_ms(), 4400.0);
    // Past the last object: stays at the last object rather than jumping backward or off-object.
    app.command("seekForward");
    assert_eq!(app.position_ms(), 4400.0);

    // Single-step backward walks strictly backward through objects, including from sub-sample drift.
    app.seek(2600.02);
    app.command("seekBack");
    assert_eq!(app.position_ms(), 1500.0);
    app.command("seekBack");
    assert_eq!(app.position_ms(), 1000.0);
    // At first object: stays on first object rather than moving forward.
    app.command("seekBack");
    assert_eq!(app.position_ms(), 1000.0);

    // Far seek (Shift+Wheel / Shift+Arrow) jumps up to 4 objects and clamps at ends.
    app.seek(0.0);
    app.command("seekForwardFar");
    assert_eq!(app.position_ms(), 4400.0);
    app.command("seekBackFar");
    assert_eq!(app.position_ms(), 1000.0);

    // Switching back to Grid mode restores beat-grid stepping (125 ms at 120 BPM, 1/4 snap).
    app.set_snap_options(true, 1, 4, SnapMode::Grid);
    app.seek(1000.0);
    app.command("seekForward");
    assert_eq!(app.position_ms(), 1125.0);
}
