use super::*;
use crate::smoke_tests::{build_harness, click_menu_item, copy_synthetic_multi_diff, open_copied_map, step_until};
use dawsu_test_support::Scratch;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::time::Duration;

fn sample_osu(version: &str, objects: &[&str]) -> String {
    let mut out = format!(
        "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle: Guide Test\nArtist: dawsu!\nCreator: Tests\nVersion: {version}\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n"
    );
    for obj in objects {
        out.push_str(obj);
        out.push('\n');
    }
    out
}

#[test]
fn visible_range_culls_with_partition_point_and_formats_tooltip() {
    let objects = vec![
        GuideObject { time_ms: 500.0, kind: GuideObjectKind::Circle },
        GuideObject { time_ms: 1000.0, kind: GuideObjectKind::SliderHead },
        GuideObject { time_ms: 1500.0, kind: GuideObjectKind::SliderRepeat },
        GuideObject { time_ms: 2000.0, kind: GuideObjectKind::SliderTail },
        GuideObject { time_ms: 65_123.0, kind: GuideObjectKind::SpinnerEnd },
    ];
    let range = visible_range(&objects, 1000.0, 2000.0);
    assert_eq!(range, 1..4);
    assert_eq!(format_tooltip("Insane", objects[0]), "Insane · Circle at 00:00.500");
    assert_eq!(format_tooltip("Insane", objects[4]), "Insane · Spinner end at 01:05.123");
}

#[test]
fn kittest_reference_guide_renders_switches_diffs_seeks_and_suppresses_in_keysounds() {
    let scratch = Scratch::new("kittest-reference-guide");
    let (hs, hard) = copy_synthetic_multi_diff(&scratch);
    let insane = hs.parent().unwrap().join("dawsu! - Journey (Tests) [Insane].osu");
    fs::write(
        &insane,
        sample_osu(
            "Insane",
            &["256,192,1200,1,0,0:0:0:0:", "256,192,1600,1,0,0:0:0:0:", "256,192,2000,1,0,0:0:0:0:", "256,192,2400,1,0,0:0:0:0:", "256,192,2800,1,0,0:0:0:0:"],
        ),
    )
    .unwrap();

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hs.clone());
    step_until(&mut harness, Duration::from_secs(5), |n| n.app.guide_objects().is_some());
    harness.run_steps(2);

    // Auto picks Insane (5 objects > Hard's 4 objects).
    assert_eq!(harness.state().app.guide_objects().map(|(l, _)| l), Some("Insane"));
    assert!(!harness.state().app.is_dirty());

    // Dropdown renders as "Guide: Insane"; switch to Hard (4).
    let guide_combo = harness.get_by_value("Guide: Insane");
    guide_combo.click();
    harness.run_steps(2);
    harness.get_by_label("Hard (4)").click();
    harness.run_steps(3);
    assert!(
        matches!(
            harness.state().app.guide_choice(),
            GuideChoice::File(p)
                if fs::canonicalize(p).ok().zip(fs::canonicalize(&hard).ok()).is_some_and(|(a, b)| a == b)
                    || dawsu_foundation::display_path(p).eq_ignore_ascii_case(&dawsu_foundation::display_path(&hard))
        ),
        "expected File({hard:?}), got {:?}",
        harness.state().app.guide_choice()
    );
    assert_eq!(harness.state().app.guide_objects().map(|(l, _)| l), Some("Hard"));

    // Click on a Guide tick in the track (Hard has a circle at 2500 ms).
    let track_node = harness.get_by_label("Reference guide: Hard");
    let track_rect = track_node.rect();
    let time_left = harness.state().view.drop_geom.time_left;
    let tick_x = time_left + harness.state().view.x_of(2500.0);
    let click_pos = Pos2::new(tick_x, track_rect.center().y);
    assert!(track_rect.contains(click_pos), "tick_x {tick_x} should lie inside {track_rect:?}");
    harness.input_mut().events.push(egui::Event::PointerMoved(click_pos));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: click_pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: click_pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(3);
    assert!((harness.state().app.position_ms() - 2500.0).abs() < 1e-3, "clicking guide tick seeks playhead to 2500 ms");
    assert!(!harness.state().app.is_dirty(), "clicking guide track must never dirty document");
    assert!(!harness.state().view.ruler_scrubbing, "guide track click must not start ruler scrub");

    // Keysounds mode suppresses the Guide row completely.
    harness.state_mut().open_keysounds_mode();
    harness.run_steps(3);
    assert!(harness.query_by_label("Reference guide: Hard").is_none());
    assert!(harness.query_by_value("Guide: Hard").is_none());
    harness.state_mut().keys_mode = false;
    harness.run_steps(3);
    assert!(harness.query_by_label("Reference guide: Hard").is_some());

    // View > Reference guide toggles Off and back to Auto.
    click_menu_item(&mut harness, "View", "Reference guide");
    assert_eq!(harness.state().app.guide_choice(), &GuideChoice::Off);
    assert!(harness.query_by_label("Reference guide: Hard").is_none());
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    click_menu_item(&mut harness, "View", "Reference guide");
    assert_eq!(harness.state().app.guide_choice(), &GuideChoice::Auto);
    assert_eq!(harness.state().app.guide_objects().map(|(l, _)| l), Some("Insane"));
    assert!(harness.query_by_label("Reference guide: Insane").is_some());
}
