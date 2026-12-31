use super::*;
use crate::save_document;
use crate::tests::{open, standard, wait};
use dawsu_foundation::{Hitsound, SampleSet};
use dawsu_test_support::Scratch;

fn open_map(scratch: &Scratch, timings: &str, objects: &str) -> (Application, std::path::PathBuf) {
    let map = scratch.path("song/test.osu");
    std::fs::create_dir_all(map.parent().unwrap()).unwrap();
    let raw = format!(
        "osu file format v14\r\n[General]\r\nMode:0\r\n[Metadata]\r\nTitle:Line\r\nVersion:Hard\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n[TimingPoints]\r\n{timings}\r\n[HitObjects]\r\n{objects}"
    );
    std::fs::write(&map, raw).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map.clone());
    (app, map)
}

fn save_and_wait(app: &mut Application) {
    app.save();
    wait(app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

#[test]
fn new_volume_points_hold_until_explicitly_toggled() {
    let mut env = VolumeEnvelope::default();
    for (time_ms, volume) in [(0, 80), (1000, 20)] {
        env.upsert(VolumePoint { time_ms, volume, curve: CurveKind::default() });
    }
    assert_eq!(env.at(500.0), 80.0);
    assert_eq!(env.toggle_curve_at(0), Some(CurveKind::Linear));
    assert_eq!(env.at(500.0), 50.0);
    let legacy: VolumePoint = serde_json::from_str(r#"{"timeMs":0,"volume":80}"#).unwrap();
    assert_eq!(legacy.curve, CurveKind::Linear);
}

#[test]
fn derived_steps_keep_changes_beyond_the_old_64_point_limit() {
    use std::fmt::Write;
    let scratch = Scratch::new("volume-line-many-steps");
    let mut timing = String::from("0,500,4,1,0,100,1,0\r\n");
    let mut objects = String::new();
    for i in 1..=80 {
        let time = i * 100;
        let volume = 100 - i;
        writeln!(timing, "{time},-100,4,1,0,{volume},0,0").unwrap();
        writeln!(objects, "256,192,{time},1,0,0:0:0:0:").unwrap();
    }
    let (app, _) = open_map(&scratch, &timing, &objects);
    let env = app.editor_volume_line();
    for i in 1..=80 {
        assert_eq!(env.at(f64::from(i * 100 + 50)), f64::from(100 - i));
    }
}

#[test]
fn derive_volume_line_holds_until_each_volume_change() {
    let scratch = Scratch::new("volume-line-derive");
    let (app, _) = open_map(
        &scratch,
        "0,500,4,1,0,100,1,0\r\n1000,-100,4,1,0,80,0,0\r\n2000,-100,4,1,0,80,0,0\r\n3000,-100,4,1,0,50,0,0\r\n4000,-100,4,1,0,20,0,0\r\n",
        "256,192,1000,1,0,0:0:0:0:\r\n256,192,1500,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n256,192,4000,1,0,0:0:0:0:\r\n",
    );
    let env = app.editor_volume_line();
    assert!((env.at(1000.0) - 80.0).abs() <= 1.0, "{env:?}");
    assert!(env.points.iter().all(|p| p.curve == CurveKind::Step), "{env:?}");
    assert_eq!(env.at(2999.0), 80.0);
    assert_eq!(env.at(3999.0), 50.0);
    assert!((env.at(1500.0) - 80.0).abs() <= 1.0, "{env:?}");
    assert!((env.at(2000.0) - 80.0).abs() <= 1.0, "{env:?}");
    assert!((env.at(3000.0) - 50.0).abs() <= 1.0, "{env:?}");
    assert!((env.at(4000.0) - 20.0).abs() <= 1.0, "{env:?}");
    assert!(env.points.len() <= 4, "plateau should collapse redundant middle points: {env:?}");
}

#[test]
fn apply_editor_volume_line_sets_uniform_volumes_in_one_undo_step_with_zero_wav_mixes() {
    let scratch = Scratch::new("volume-line-apply-undo-save");
    let (mut app, map) =
        open_map(&scratch, "0,500,4,1,1,80,1,0\r\n", "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n");
    // Add default claps and create a per-hit volume split on moment 0 (80 vs 40).
    {
        let doc = app.doc_session.document.as_mut().unwrap();
        let clap = standard(SampleSet::Soft, Hitsound::Clap, 0);
        doc.composer.apply("Add split clap", |hits| {
            hits.add_hit_with_volume(MomentId(0), clap.clone(), 40);
            hits.add_hit_with_volume(MomentId(2), clap, 80);
        });
    }
    assert!(app.document().unwrap().composer.hitsounds().moment(MomentId(0)).has_hit_volume_overrides());

    // Apply a Linear envelope from 40% @ 1000ms to 100% @ 3000ms -> 40%, 70%, 100%, all uniform!
    let env = VolumeEnvelope::new(vec![
        VolumePoint { time_ms: 1000, volume: 40, curve: CurveKind::Linear },
        VolumePoint { time_ms: 3000, volume: 100, curve: CurveKind::Step },
    ]);
    assert!(app.apply_editor_volume_line(env.clone(), "Volume line"));
    assert_eq!(app.editor_volume_line(), env);

    let hits = app.document().unwrap().composer.hitsounds();
    assert!(!hits.moment(MomentId(0)).has_hit_volume_overrides(), "Line mode must unify per-hit volume overrides");
    assert_eq!(hits.moment(MomentId(0)).volume(), 40);
    assert_eq!(hits.moment(MomentId(1)).volume(), 70);
    assert_eq!(hits.moment(MomentId(2)).volume(), 100);

    // Save creates zero WAV files because every moment is uniform native skin hitsounds.
    save_document(app.document().unwrap(), scratch.path("backups")).unwrap();
    let folder_files: Vec<_> =
        std::fs::read_dir(map.parent().unwrap()).unwrap().filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(folder_files, ["test.osu"], "Volume line on default hitsounds must not export WAV mixes: {folder_files:?}");

    // 1-step Undo restores original split moment volumes cleanly.
    app.command("undo");
    let reverted = app.document().unwrap().composer.hitsounds();
    assert!(reverted.moment(MomentId(0)).has_hit_volume_overrides());
    assert_eq!(reverted.moment(MomentId(0)).volume(), 80);
    assert_eq!(reverted.moment(MomentId(0)).hit_volume(&standard(SampleSet::Soft, Hitsound::Clap, 0)), 40);
}

#[test]
fn snap_volume_line_ms_lands_on_unsnapped_object_near_grid_line() {
    let scratch = Scratch::new("volume-line-unsnapped-snap");
    // 120 BPM (500 ms beat -> grid lines at 1000 ms and 2000 ms).
    // Unsnapped slider at 998 ms (2 ms before the 1000 ms grid line), empty beat at 2000 ms.
    let (mut app, _) = open_map(&scratch, "0,500,4,1,0,80,1,0\r\n", "100,100,998,2,0,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n");
    app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
    assert_eq!(app.snap_volume_line_ms(998.2, 0.3, false), 998, "zoomed-in click on unsnapped slider snaps to object");
    assert_eq!(app.snap_volume_line_ms(1001.0, 5.0, false), 998, "zoomed-out click near grid 1000 ms snaps to unsnapped slider at 998 ms");
    assert_eq!(app.snap_volume_line_ms(2002.0, 5.0, false), 2000, "empty grid beat still snaps to beat grid");
    assert_eq!(app.snap_volume_line_ms(1001.4, 5.0, true), 1001, "Ctrl/bypass_snap preserves exact raw ms");
}

#[test]
fn apply_editor_volume_line_updates_unsnapped_slider_head_body_and_writes_green_line_on_object() {
    let scratch = Scratch::new("volume-line-unsnapped-slider-save");
    let (mut app, map) =
        open_map(&scratch, "0,500,4,1,0,80,1,0\r\n", "100,100,998,2,0,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:\r\n256,192,2000.6,1,0,0:0:0:0:\r\n");
    app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
    // Click near measure grid 1000 ms -> snaps to unsnapped slider at 998 ms.
    let snapped = app.snap_volume_line_ms(1000.5, 2.0, false);
    assert_eq!(snapped, 998);
    let env = VolumeEnvelope::new(vec![
        VolumePoint { time_ms: 0, volume: 80, curve: CurveKind::Step },
        VolumePoint { time_ms: snapped, volume: 40, curve: CurveKind::Step },
        VolumePoint { time_ms: 2001, volume: 55, curve: CurveKind::Step },
    ]);
    assert!(app.apply_editor_volume_line(env, "Volume line"));
    let hits = app.document().unwrap().composer.hitsounds();
    let head = hits.moments().iter().find(|m| (m.time().ms() - 998.0).abs() < 0.1).unwrap();
    assert_eq!(head.volume(), 40, "unsnapped slider head must receive volume 40");
    assert_eq!(hits.bodies()[0].volume(), 40, "unsnapped slider body must stay in lockstep at volume 40");
    let frac = hits.moments().iter().find(|m| (m.time().ms() - 2000.6).abs() < 0.2).unwrap();
    assert_eq!(frac.volume(), 55, "fractional-ms object at 2000.6 ms must receive Step point at 2001");

    save_document(app.document().unwrap(), scratch.path("backups")).unwrap();
    let saved = std::fs::read_to_string(&map).unwrap();
    assert!(saved.contains("\r\n998,-100,4,1,0,40,0,0\r\n"), "green line must sit on the unsnapped object at 998, not grid 1000:\n{saved}");
    assert!(!saved.contains("\r\n1000,-100,"), "must not place green line on grid line 1000:\n{saved}");
}

/// Fix round 1 item 1: in Default mode the line sets the skin hits; a kept index-2 hit keeps
/// its own volume, and applying the same line again adds no undo step.
#[test]
fn default_mode_volume_line_keeps_the_kept_hit_volume() {
    let scratch = Scratch::new("volume-line-default-kept");
    let (mut app, _) = open_map(&scratch, "0,500,4,1,1,80,1,0\r\n", "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");
    let kept = standard(SampleSet::Normal, Hitsound::Normal, 2);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.default_hitsound_mode = true;
    composer.apply("fixture", |hits| hits.add_hit_with_volume(MomentId(0), kept.clone(), 30));
    let env = VolumeEnvelope::new(vec![VolumePoint { time_ms: 0, volume: 50, curve: CurveKind::Step }]);
    assert!(app.apply_editor_volume_line(env.clone(), "Volume line"));
    let hits = app.document().unwrap().composer.hitsounds();
    let skin = hits.moment(MomentId(0)).hits().find(|lane| **lane != kept).unwrap().clone();
    let volumes = |app: &Application| {
        let hits = app.document().unwrap().composer.hitsounds();
        (hits.moment(MomentId(0)).hit_volume(&skin), hits.moment(MomentId(0)).hit_volume(&kept), hits.moment(MomentId(1)).volume())
    };
    assert_eq!(volumes(&app), (50, 30, 50), "the skin hits take the line; the kept hit keeps 30");
    let version = app.document().unwrap().composer.history.version();
    assert!(app.apply_editor_volume_line(env, "Volume line"));
    assert_eq!(app.document().unwrap().composer.history.version(), version, "the same line again adds no undo step");
    app.command("undo");
    assert_eq!(volumes(&app), (80, 30, 80));
}

#[test]
fn editor_volume_line_survives_save_without_resurrecting_deleted_nodes() {
    let scratch = Scratch::new("volume-line-save-persistence");
    let (mut app, _) = open_map(
        &scratch,
        "0,500,4,1,0,80,1,0\r\n1000,-100,4,1,0,40,0,0\r\n2000,-100,4,1,0,80,0,0\r\n",
        "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n",
    );
    // Flatten to a single 80% point (deleting the 40% node) and save via the async save pipeline.
    let flattened = VolumeEnvelope::new(vec![VolumePoint { time_ms: 0, volume: 80, curve: CurveKind::Step }]);
    assert!(app.apply_editor_volume_line(flattened.clone(), "Delete volume node"));
    save_and_wait(&mut app);
    assert_eq!(app.editor_volume_line().points, flattened.points, "deleted volume nodes must not reappear after Save");
}

#[test]
fn volume_line_undo_and_redo_restore_exact_points_including_between_hits() {
    let scratch = Scratch::new("volume-line-undo-redo-points");
    let (mut app, _) = open_map(&scratch, "0,500,4,1,0,80,1,0\r\n", "256,192,1000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n");

    let base = app.editor_volume_line();
    assert_eq!(
        base.points,
        vec![VolumePoint { time_ms: 1000, volume: 80, curve: CurveKind::Step }, VolumePoint { time_ms: 3000, volume: 80, curve: CurveKind::Step },]
    );

    // 1. Add a Step point between hits at 2000ms (80% -> doesn't change hit volumes yet).
    let mut with_mid = base.clone();
    with_mid.upsert(VolumePoint { time_ms: 2000, volume: 80, curve: CurveKind::Step });
    assert!(app.apply_editor_volume_line(with_mid.clone(), "Volume line"));
    assert_eq!(app.editor_volume_line().points, with_mid.points);
    assert!(app.document().unwrap().composer.history.can_undo(), "adding a volume point must record an undo step even when hit volumes are unchanged");
    assert!(app.document().unwrap().composer.history.is_dirty(), "adding a volume point between hits must mark the document dirty for Save");

    // 2. Move the 3000ms point down to 40%.
    let mut with_drop = with_mid.clone();
    with_drop.upsert(VolumePoint { time_ms: 3000, volume: 40, curve: CurveKind::Step });
    assert!(app.apply_editor_volume_line(with_drop.clone(), "Volume line"));
    assert_eq!(app.editor_volume_line().points, with_drop.points);
    assert_eq!(app.document().unwrap().composer.hitsounds().moment(MomentId(1)).volume(), 40);

    // Undo step 2 -> exact intermediate envelope (including the 2000ms node) and 80% restored.
    app.command("undo");
    assert_eq!(app.editor_volume_line().points, with_mid.points);
    assert_eq!(app.document().unwrap().composer.hitsounds().moment(MomentId(1)).volume(), 80);

    // Undo step 1 -> back to base envelope (the 2000ms node is removed).
    app.command("undo");
    assert_eq!(app.editor_volume_line().points, base.points);

    // Redo step 1 -> 2000ms node reappears.
    app.command("redo");
    assert_eq!(app.editor_volume_line().points, with_mid.points);

    // Redo step 2 -> 3000ms 40% node and hit volume reappear.
    app.command("redo");
    assert_eq!(app.editor_volume_line().points, with_drop.points);
    assert_eq!(app.document().unwrap().composer.hitsounds().moment(MomentId(1)).volume(), 40);

    // Undo step 2, then make an unrelated per-note edit -> must not resurrect stale drop node.
    app.command("undo");
    app.doc_session.document.as_mut().unwrap().composer.apply("Per-note edit", |hits| {
        hits.set_volume(MomentId(1), 60);
    });
    let derived = app.editor_volume_line();
    assert_eq!(derived.at(3000.0).round() as i32, 60);
    assert!(derived.points.iter().all(|pt| pt.time_ms != 2000), "stale node must not resurface after unrelated edit: {derived:?}");
}

#[test]
fn line_mode_writes_green_lines_and_per_note_writes_per_object_volume_in_osu() {
    let scratch = Scratch::new("volume-line-green-vs-per-note");
    let (mut app, map) =
        open_map(&scratch, "0,500,4,1,0,100,1,0\r\n", "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n");

    // 1. Line mode Step point at 2000ms (40%) -> green line at 2000ms, circles inherit green line.
    let env = VolumeEnvelope::new(vec![
        VolumePoint { time_ms: 0, volume: 100, curve: CurveKind::Step },
        VolumePoint { time_ms: 2000, volume: 40, curve: CurveKind::Step },
    ]);
    assert!(app.apply_editor_volume_line(env, "Volume line"));
    save_and_wait(&mut app);
    let saved = std::fs::read_to_string(&map).unwrap();
    assert!(saved.contains("\r\n2000,-100,4,1,0,40,0,0\r\n"), "Step point must emit a green line:\n{saved}");
    assert!(saved.contains("256,192,2000,1,0,1:0:0:0:") || saved.contains("256,192,2000,1,0,0:0:0:0:"), "circle at 2000ms inherits green line:\n{saved}");
    assert!(saved.contains("256,192,3000,1,0,1:0:0:0:") || saved.contains("256,192,3000,1,0,0:0:0:0:"), "circle at 3000ms inherits green line:\n{saved}");

    // 2. Per-note edit on circle at 3000ms (85%) -> per-object volume in [HitObjects], green line stays 40%.
    app.doc_session.document.as_mut().unwrap().composer.apply("Per-note volume", |hits| {
        hits.set_volume(MomentId(2), 85);
    });
    save_and_wait(&mut app);
    let saved2 = std::fs::read_to_string(&map).unwrap();
    assert!(saved2.contains("\r\n2000,-100,4,1,0,40,0,0\r\n"), "green line stays at 40%:\n{saved2}");
    assert!(
        saved2.contains("256,192,2000,1,0,1:0:0:0:") || saved2.contains("256,192,2000,1,0,0:0:0:0:"),
        "untouched circle still inherits green line:\n{saved2}"
    );
    assert!(saved2.contains("256,192,3000,1,0,1:0:0:85:") || saved2.contains("256,192,3000,1,0,0:0:0:85:"), "per-note edit writes object volume:\n{saved2}");
}
