use super::rules::resolve_sample;
use super::store::{load_base, save_base};
use super::*;
use dawsu_test_support::Scratch;
use std::fs;
use std::time::{Duration, Instant};

fn sample_osu(version: &str, objects: &[&str]) -> String {
    let mut out = format!(
        "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle: Test\nArtist: Artist\nCreator: Mapper\nVersion: {version}\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n"
    );
    for obj in objects {
        out.push_str(obj);
        out.push('\n');
    }
    out
}

fn app_with_temp_data(scratch: &Scratch) -> crate::Application {
    let mut app = crate::Application::headless();
    let data_root = scratch.path("appdata");
    app.doc_session.project_root = Some(data_root.join("projects"));
    app.shell.data_root = data_root;
    app
}

fn open_map(app: &mut crate::Application, path: &Path) {
    app.request_open(path.to_path_buf());
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

#[test]
fn undo_and_redo_after_apply_do_not_poison_overrides() {
    let scratch = Scratch::new("m3-undo-redo-no-poison");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let insane = mapset.join("Map [Insane].osu");
    let hard = mapset.join("Map [Hard].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:", "256,192,2000,1,4,0:0:0:75:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    open_map(&mut app, &hard);
    let apply_res = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert_eq!(apply_res.applied_moments, 2);
    assert_eq!(app.shared_base_status().current_diff_overrides, 0);

    // Undo after Apply must add 0 overrides.
    app.command("undo");
    app.poll();
    assert_eq!(app.shared_base_status().current_diff_overrides, 0, "undo must not poison overrides_by_diff");

    let base_path = storage_path(&scratch.path("appdata").join("projects"), &hard).unwrap();
    let persisted = load_base(&base_path).unwrap().unwrap();
    assert!(!persisted.overrides_by_diff.contains_key("map [hard].osu"), "disk overrides must stay empty: {:?}", persisted.overrides_by_diff);

    // Redo must also add 0 overrides, and re-applying after Undo restores all moments.
    app.command("redo");
    app.poll();
    assert_eq!(app.shared_base_status().current_diff_overrides, 0);

    app.command("undo");
    let reapply = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert_eq!(reapply.applied_moments, 2);
    assert_eq!(reapply.skipped_overrides, 0);
}

#[test]
fn apply_leaves_a_change_by_hand_alone_that_redo_brought_back() {
    for by_history in [false, true] {
        let scratch = Scratch::new("m3-redo-change-by-hand");
        let mapset = scratch.path("mapset");
        fs::create_dir_all(&mapset).unwrap();
        let (insane, hard) = (mapset.join("Map [Insane].osu"), mapset.join("Map [Hard].osu"));
        fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:"])).unwrap();
        fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:"])).unwrap();
        let mut app = app_with_temp_data(&scratch);
        open_map(&mut app, &insane);
        app.shared_base_capture_current().unwrap();
        open_map(&mut app, &hard);
        app.shared_base_apply_to_current(5.0, false).unwrap();

        let whistle = resolve_sample("Skin|normal-hitwhistle").unwrap();
        app.doc_session.document.as_mut().unwrap().composer.add(1000.0, whistle.clone(), 90, 5.0);
        app.refresh_recovery_edit();
        let changed = app.document().unwrap().composer.history.position();
        if by_history {
            app.go_to_history(changed - 1);
            app.go_to_history(changed);
        } else {
            app.command("undo");
            app.command("redo");
        }
        let result = app.shared_base_apply_to_current(5.0, false).unwrap();
        let hits = app.document().unwrap().composer.hitsounds();
        assert!(hits.moments()[0].has_hit(&whistle), "Apply took the whistle back, history jump {by_history}: {result:?}");
    }
}

#[test]
fn redo_of_an_apply_is_no_change_by_hand_whatever_its_distance() {
    redo_a_far_apply(false);
}

#[test]
fn a_jump_forward_over_an_apply_is_no_change_by_hand_whatever_its_distance() {
    redo_a_far_apply(true);
}

fn redo_a_far_apply(by_history: bool) {
    let scratch = Scratch::new("m3-redo-far-apply");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let (insane, hard) = (mapset.join("Map [Insane].osu"), mapset.join("Map [Hard].osu"));
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1020,1,0,0:0:0:100:"])).unwrap();
    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();
    open_map(&mut app, &hard);
    assert_eq!(app.shared_base_apply_to_current(30.0, false).unwrap().applied_moments, 1);
    if by_history {
        let applied = app.document().unwrap().composer.history.position();
        app.go_to_history(applied - 1);
        app.go_to_history(applied);
    } else {
        app.command("undo");
        app.command("redo");
    }
    assert_eq!(app.shared_base_status().current_diff_overrides, 0);
}

#[test]
fn go_to_history_does_not_poison_overrides_and_prunes_restored_matches() {
    let scratch = Scratch::new("m3-go-to-history");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let insane = mapset.join("Map [Insane].osu");
    let hard = mapset.join("Map [Hard].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:", "256,192,2000,1,4,0:0:0:75:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    open_map(&mut app, &hard);
    app.shared_base_apply_to_current(5.0, false).unwrap();
    let post_apply_pos = app.document().unwrap().composer.history.position();

    // Two forward manual edits record 2 overrides.
    let whistle = resolve_sample("Skin|normal-hitwhistle").unwrap();
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, whistle.clone(), 90, 5.0);
    app.refresh_recovery_edit();
    app.doc_session.document.as_mut().unwrap().composer.add(2000.0, whistle, 90, 5.0);
    app.refresh_recovery_edit();
    assert_eq!(app.shared_base_status().current_diff_overrides, 2);

    // Jump back to post_apply_pos -> both overrides now match Base and are pruned.
    app.go_to_history(post_apply_pos);
    assert_eq!(app.shared_base_status().current_diff_overrides, 0);

    // Jump back to initial position (0) -> still 0 overrides added!
    app.go_to_history(0);
    assert_eq!(app.shared_base_status().current_diff_overrides, 0);
}

#[test]
fn forward_edit_back_to_effective_base_and_partial_undo_prune_overrides() {
    let scratch = Scratch::new("m3-forward-edit-prune");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let insane = mapset.join("Map [Insane].osu");
    let hard = mapset.join("Map [Hard].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:", "256,192,2000,1,4,0:0:0:75:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    open_map(&mut app, &hard);
    // Add MuteLane rule for 1000ms clap on Hard -> effective Base at 1000ms is normal-hitnormal @ 85 only.
    app.shared_base_add_rule(None, BaseRule::MuteLane { lane: "normal-hitclap".into(), range: Some(TimeRangeMs { start_ms: 900, end_ms: 1100 }) }).unwrap();
    app.shared_base_apply_to_current(5.0, false).unwrap();

    // Forward edit at 1000ms adds whistle -> records override at 1000.
    let whistle = resolve_sample("Skin|normal-hitwhistle").unwrap();
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, whistle.clone(), 90, 5.0);
    app.refresh_recovery_edit();
    assert_eq!(app.shared_base_status().current_diff_overrides, 1);

    // Manually remove whistle via forward edit -> 1000ms now matches effective Base again -> override removed!
    app.doc_session.document.as_mut().unwrap().composer.apply("Remove whistle", |hits| {
        hits.remove_hit(dawsu_hitsounding::MomentId(0), &whistle);
    });
    app.refresh_recovery_edit();
    assert_eq!(app.shared_base_status().current_diff_overrides, 0, "manual forward edit matching effective Base must prune override");

    // Re-test partial undo: edit 1000ms (keep), then edit 2000ms, then undo 2000ms -> 1000 kept, 2000 pruned.
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, whistle.clone(), 90, 5.0);
    app.refresh_recovery_edit();
    app.doc_session.document.as_mut().unwrap().composer.add(2000.0, whistle, 90, 5.0);
    app.refresh_recovery_edit();
    assert_eq!(app.shared_base_status().current_diff_overrides, 2);

    app.command("undo");
    assert_eq!(app.shared_base_status().current_diff_overrides, 1);
    let base_path = storage_path(&scratch.path("appdata").join("projects"), &hard).unwrap();
    let layer = load_base(&base_path).unwrap().unwrap();
    let overrides = layer.overrides_by_diff.get("map [hard].osu").unwrap();
    assert!(overrides.contains(&1000));
    assert!(!overrides.contains(&2000));
}

#[test]
fn resolve_sample_normalization_and_leniency_prevent_phantom_overrides() {
    let scratch = Scratch::new("m3-normalized-leniency");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let insane = mapset.join("Map [Insane].osu");
    let hard = mapset.join("Map [Hard].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:80:"])).unwrap();
    // Hard object is at 1003ms (within 5ms leniency of Base 1000ms).
    fs::write(&hard, sample_osu("Hard", &["256,192,1003,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    // Rewrite Base with reversed hit order and short lane names ("normal-hitclap", "normal-hitnormal").
    let base_path = storage_path(&scratch.path("appdata").join("projects"), &insane).unwrap();
    let mut layer = load_base(&base_path).unwrap().unwrap();
    layer.moments = vec![BaseMoment {
        time_ms: 1000,
        hits: vec![BaseHit { sample: "normal-hitclap".into(), volume: 80 }, BaseHit { sample: "normal-hitnormal".into(), volume: 80 }],
    }];
    layer.overrides_by_diff.entry("map [hard].osu".into()).or_default().insert(1000);
    save_base(&base_path, &layer).unwrap();

    open_map(&mut app, &hard);
    // Apply with overwrite=true clears 1000, or manually edit 1003ms to match Base's 1000ms hits:
    let clap = resolve_sample("Skin|normal-hitclap").unwrap();
    let normal = resolve_sample("Skin|normal-hitnormal").unwrap();
    app.doc_session.document.as_mut().unwrap().composer.apply("Match Base", |hits| {
        let id = dawsu_hitsounding::MomentId(0);
        hits.set_hit_volume(id, &normal, 80);
        hits.add_hit_with_volume(id, clap, 80);
    });
    app.refresh_recovery_edit();
    assert_eq!(app.shared_base_status().current_diff_overrides, 0, "normalized resolve_sample + ObjectTimeIndex must prune base_ms=1000 override");
}
