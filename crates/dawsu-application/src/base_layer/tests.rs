use super::rules::{
    ObjectTimeIndex, apply_base_rules_for_apply, apply_moment_hits, apply_slider_body_rules, check_rule, find_matching_object_moment, resolve_sample,
};
use super::store::{load_base, save_base};
use super::*;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SliderSound, SongTime, Sound};
use dawsu_hitsounding::MomentId;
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

fn folder_entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
    names.sort();
    names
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

// The Shared Base UI (ui/lib/sharedBase.js, BaseDiffStrip, SharedBaseModal) reads these names.
#[test]
fn shared_base_json_field_names_stay_camel_case_for_the_ui() {
    let status = SharedBaseStatus { base_moment_count: 7, ..SharedBaseStatus::default() };
    let status_json = serde_json::to_value(&status).unwrap();
    assert_eq!(status_json["baseMomentCount"], 7);
    for key in ["enabled", "hasBase", "sourceDifficulty", "currentDiffOverrides", "currentDiffInherited"] {
        assert!(status_json.get(key).is_some(), "status lacks {key}: {status_json}");
    }

    let apply = SharedBaseApplyResult { applied_moments: 3, skipped_overrides: 1, unmatched_base_moments: 2, status: status.clone() };
    let apply_json = serde_json::to_value(&apply).unwrap();
    assert_eq!(apply_json["appliedMoments"], 3);
    assert_eq!(apply_json["skippedOverrides"], 1);
    assert_eq!(apply_json["unmatchedBaseMoments"], 2);
    assert_eq!(apply_json["status"]["baseMomentCount"], 7);

    let apply_all = SharedBaseApplyAllResult {
        updated_diffs: 2,
        skipped_diffs: 1,
        total_applied_moments: 9,
        total_skipped_overrides: 4,
        failed_diffs: vec!["Hard: could not read".into()],
        status,
    };
    let all_json = serde_json::to_value(&apply_all).unwrap();
    assert_eq!(all_json["updatedDiffs"], 2);
    assert_eq!(all_json["skippedDiffs"], 1);
    assert_eq!(all_json["totalAppliedMoments"], 9);
    assert_eq!(all_json["totalSkippedOverrides"], 4);
    assert_eq!(all_json["failedDiffs"][0], "Hard: could not read");
    assert_eq!(all_json["status"]["baseMomentCount"], 7);
}

#[test]
fn shared_base_persists_in_appdata_and_never_touches_mapset_folder() {
    let scratch = Scratch::new("shared-base-persist");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let diff_a = mapset.join("Test [Insane].osu");
    // Circle at 1000ms with whistle (2) and clap (8), circle at 2000ms with finish (4)
    fs::write(&diff_a, sample_osu("Insane", &["256,192,1000,1,10,0:0:0:80:", "256,192,2000,1,4,0:0:0:65:"])).unwrap();
    let before_files = folder_entries(&mapset);

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &diff_a);
    assert!(!app.shared_base_status().enabled);
    assert!(!app.shared_base_status().has_base);

    let status = app.shared_base_capture_current().unwrap();
    assert!(status.enabled);
    assert!(status.has_base);
    assert_eq!(status.source_difficulty.as_deref(), Some("Insane"));
    assert_eq!(status.base_moment_count, 2);

    // Mapset folder must be completely untouched.
    assert_eq!(folder_entries(&mapset), before_files);

    // App-data projects directory must hold the base-<hash>.json file.
    let projects_dir = scratch.path("appdata").join("projects");
    let base_path = storage_path(&projects_dir, &diff_a).unwrap();
    assert!(base_path.exists());
    assert!(base_path.file_name().unwrap().to_string_lossy().starts_with("base-"));

    // Reload in a fresh Application instance pointing at the same appdata.
    let mut reloaded = app_with_temp_data(&scratch);
    open_map(&mut reloaded, &diff_a);
    let reloaded_status = reloaded.shared_base_status();
    assert!(reloaded_status.enabled);
    assert!(reloaded_status.has_base);
    assert_eq!(reloaded_status.base_moment_count, 2);
}

#[test]
fn capture_apply_with_leniency_and_single_undo_step() {
    let scratch = Scratch::new("shared-base-apply-undo");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let insane = mapset.join("Song [Insane].osu");
    let hard = mapset.join("Song [Hard].osu");

    // Insane has hits at 1000ms (whistle+clap @ 80%) and 2000ms (finish @ 60%) and 4000ms (clap @ 70%)
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,10,0:0:0:80:", "256,192,2000,1,4,0:0:0:60:", "256,192,4000,1,8,0:0:0:70:"])).unwrap();
    // Hard has an object at 1003ms (within 5ms leniency), 2000ms (exact), and no object near 4000ms.
    fs::write(&hard, sample_osu("Hard", &["256,192,1003,1,0,0:0:0:100:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    open_map(&mut app, &hard);
    let before_snapshot = snapshot_moments(app.document().unwrap().composer.hitsounds());

    let result = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert_eq!(result.applied_moments, 2);
    assert_eq!(result.skipped_overrides, 0);
    assert_eq!(result.unmatched_base_moments, 1);

    let after_snapshot = snapshot_moments(app.document().unwrap().composer.hitsounds());
    assert_ne!(after_snapshot, before_snapshot);
    let clap = resolve_sample("Skin|normal-hitclap").unwrap();
    let m0 = app.document().unwrap().composer.hitsounds().moments().iter().find(|m| m.time().ms().round() as i64 == 1003).unwrap();
    assert!(m0.has_hit(&clap));
    assert_eq!(m0.hit_volume(&clap), 80);

    // One single Undo step reverts the entire apply cleanly.
    app.command("undo");
    let undone_snapshot = snapshot_moments(app.document().unwrap().composer.hitsounds());
    assert_eq!(undone_snapshot, before_snapshot);
}

#[test]
fn overrides_are_preserved_unless_overwrite_is_true_and_clear_removes_file() {
    let scratch = Scratch::new("shared-base-overrides");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let insane = mapset.join("Song [Insane].osu");
    let hard = mapset.join("Song [Hard].osu");

    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:", "256,192,2000,1,4,0:0:0:75:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    open_map(&mut app, &hard);
    // Simulate a mapper editing the 1000ms moment on Hard while Shared Base is enabled.
    let whistle = resolve_sample("Skin|normal-hitwhistle").unwrap();
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, whistle.clone(), 90, 5.0);
    app.refresh_recovery_edit();

    let status = app.shared_base_status();
    assert_eq!(status.current_diff_overrides, 1);
    assert_eq!(status.current_diff_inherited, 1);

    // Apply with overwrite_overrides = false skips 1000ms and applies 2000ms.
    let res_keep = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert_eq!(res_keep.applied_moments, 1);
    assert_eq!(res_keep.skipped_overrides, 1);
    let m1000 = app.document().unwrap().composer.hitsounds().moments().iter().find(|m| m.time().ms().round() as i64 == 1000).unwrap();
    assert!(m1000.has_hit(&whistle));

    // Apply with overwrite_overrides = true overwrites 1000ms and clears the override.
    let res_overwrite = app.shared_base_apply_to_current(5.0, true).unwrap();
    assert_eq!(res_overwrite.applied_moments, 2);
    assert_eq!(res_overwrite.skipped_overrides, 0);
    assert_eq!(res_overwrite.status.current_diff_overrides, 0);
    let m1000_after = app.document().unwrap().composer.hitsounds().moments().iter().find(|m| m.time().ms().round() as i64 == 1000).unwrap();
    assert!(!m1000_after.has_hit(&whistle));

    // Clear removes the base file and disables Shared Base.
    let projects_dir = scratch.path("appdata").join("projects");
    let base_path = storage_path(&projects_dir, &hard).unwrap();
    assert!(base_path.exists());
    let cleared = app.shared_base_clear().unwrap();
    assert!(!cleared.enabled);
    assert!(!cleared.has_base);
    assert!(!base_path.exists());
}

#[test]
fn apply_base_to_all_diffs_updates_siblings_safely_and_keeps_overrides() {
    let scratch = dawsu_test_support::Scratch::new("base-layer-apply-all");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();

    let insane = mapset.join("Map - Test (Author) [Insane].osu");
    let hard = mapset.join("Map - Test (Author) [Hard].osu");
    let normal = mapset.join("Map - Test (Author) [Normal].osu");

    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:", "256,192,2000,1,4,0:0:0:75:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();
    fs::write(&normal, sample_osu("Normal", &["256,192,1000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    // Mark 1000ms on Hard as a per-diff override so Apply All keeps it untouched.
    let projects_dir = scratch.path("appdata").join("projects");
    let base_path = storage_path(&projects_dir, &insane).unwrap();
    let mut layer = load_base(&base_path).unwrap().unwrap();
    layer.overrides_by_diff.entry("map - test (author) [hard].osu".into()).or_default().insert(1000);
    save_base(&base_path, &layer).unwrap();

    let res = app.shared_base_apply_to_all_diffs(5.0, false).unwrap();
    assert!(res.failed_diffs.is_empty(), "unexpected failures: {:?}", res.failed_diffs);
    assert_eq!(res.updated_diffs, 3);
    assert_eq!(res.total_skipped_overrides, 1);

    let hard_text = fs::read_to_string(&hard).unwrap();
    assert!(hard_text.contains("256,192,1000,1,0,"), "overridden 1000ms on Hard should stay untouched: {hard_text}");
    assert!(hard_text.contains("256,192,2000,1,4,"), "2000ms on Hard should receive finish from Base: {hard_text}");

    let normal_text = fs::read_to_string(&normal).unwrap();
    assert!(normal_text.contains("256,192,1000,1,8,"), "1000ms on Normal should receive clap from Base: {normal_text}");
}

#[test]
fn coverage_summary_respects_fallback_sound() {
    let scratch = dawsu_test_support::Scratch::new("coverage-fallback-sound");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let diff = mapset.join("Map - Test (Author) [Normal].osu");
    fs::write(&diff, sample_osu("Normal", &["256,192,1000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &diff);
    // Remove the default hitnormal so the 1000ms object has 0 explicit hits.
    let doc = app.doc_session.document.as_mut().unwrap();
    let moment_id = MomentId(0);
    let existing: Vec<_> = doc.composer.hitsounds().moment(moment_id).hits().cloned().collect();
    doc.composer.apply("Clear hits", |h| {
        for lane in existing {
            h.remove_hit(moment_id, &lane);
        }
    });

    let without_fallback = doc.coverage_summary();
    assert!(!without_fallback.fallback_active);
    assert_eq!(without_fallback.empty, 1);
    assert_eq!(without_fallback.matched, 0);

    doc.export_choices = Some(crate::ExportChoices {
        fallback_sound: Some(dawsu_hitsounding::copy::FallbackSound { set: SampleSet::Soft, sound: Hitsound::Normal, volume: 60 }),
        ..crate::ExportChoices::default()
    });

    let with_fallback = doc.coverage_summary();
    assert!(with_fallback.fallback_active);
    assert_eq!(with_fallback.empty, 0);
    assert_eq!(with_fallback.fallback_covered, 1);
    assert_eq!(with_fallback.matched, 1);
}

#[test]
fn per_diff_rules_mute_and_replace_lanes_within_time_ranges() {
    let base = vec![
        BaseMoment {
            time_ms: 1000,
            hits: vec![BaseHit { sample: "drum-hitnormal".into(), volume: 90 }, BaseHit { sample: "soft-hitclap".into(), volume: 80 }],
        },
        BaseMoment {
            time_ms: 3000,
            hits: vec![BaseHit { sample: "drum-hitnormal".into(), volume: 90 }, BaseHit { sample: "soft-hitclap".into(), volume: 80 }],
        },
    ];
    let rules = vec![
        BaseRule::MuteLane { lane: "soft-hitclap".into(), range: Some(TimeRangeMs { start_ms: 0, end_ms: 2000 }) },
        BaseRule::ReplaceLane { from: "drum-hitnormal".into(), to: "soft-hitwhistle".into(), range: Some(TimeRangeMs { start_ms: 2500, end_ms: 4000 }) },
        BaseRule::AddHit { lane: "normal-hitfinish".into(), time_ms: 1500, volume: 75 },
    ];
    let out = apply_base_rules(&base, &rules);
    assert_eq!(out.len(), 3);
    assert_eq!(out[0].time_ms, 1000);
    assert_eq!(out[0].hits.len(), 1);
    assert_eq!(out[0].hits[0].sample, "drum-hitnormal");
    assert_eq!(out[1].time_ms, 1500);
    assert_eq!(out[1].hits[0].sample, "normal-hitfinish");
    assert_eq!(out[2].time_ms, 3000);
    assert!(out[2].hits.iter().any(|h| h.sample == "soft-hitwhistle"));
    assert!(out[2].hits.iter().any(|h| h.sample == "soft-hitclap"));
}

#[test]
fn live_diff_projections_and_volume_envelope_and_relink_moved_mapset() {
    let scratch = dawsu_test_support::Scratch::new("shared-base-v2-relink");
    let songs = scratch.path("Songs");
    let old_dir = songs.join("12345 Artist - Title");
    let moved_dir = songs.join("12345 Artist - Title (Moved)");
    fs::create_dir_all(&old_dir).unwrap();
    let hard = old_dir.join("Map [Hard].osu");
    let normal = old_dir.join("Map [Normal].osu");
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,8,0:0:0:100:", "256,192,2000,1,2,0:0:0:100:"])).unwrap();
    fs::write(&normal, sample_osu("Normal", &["256,192,1000,1,0,0:0:0:100:", "256,192,3000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    app.shell.preferences.songs_folder = songs.clone();
    open_map(&mut app, &hard);
    app.shared_base_capture_current().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.async_jobs.shared_base_scan.is_active() {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let tabs = app.shared_base_diff_projections(5.0);
    assert_eq!(tabs.len(), 2);
    let normal_tab = tabs.iter().find(|t| t.version == "Normal").unwrap();
    assert!(!normal_tab.loading);
    assert_eq!(normal_tab.matched, 1);
    assert_eq!(normal_tab.empty, 1);
    assert_eq!(normal_tab.orphaned, 1);

    let saved_env = app
        .shared_base_set_volume_envelope(
            None,
            dawsu_hitsounding::volume_envelope::VolumeEnvelope::new(vec![
                dawsu_hitsounding::volume_envelope::VolumePoint { time_ms: 1000, volume: 100, curve: dawsu_hitsounding::volume_envelope::CurveKind::Linear },
                dawsu_hitsounding::volume_envelope::VolumePoint { time_ms: 2000, volume: 60, curve: dawsu_hitsounding::volume_envelope::CurveKind::Step },
            ]),
        )
        .unwrap();
    assert_eq!(saved_env.points.len(), 2);
    assert_eq!(app.shared_base_volume_envelope(None).points.len(), 2);

    // Simulate moving the mapset folder on disk and relinking automatically via Songs folder.
    fs::rename(&old_dir, &moved_dir).unwrap();
    let relinked = app.relink_moved_mapset(&hard, None).unwrap();
    assert!(relinked.new_path.contains("Moved"));
    assert!(relinked.migrated_base);

    // Verify candidate scoring (folder+file = 5, file = 3, folder = 2, none = None)
    // and `relink_moved_mapset_to_osu_path` choosing exact diff on folder-only match.
    let renamed_dir = songs.join("99999 Renamed - Set");
    fs::create_dir_all(&renamed_dir).unwrap();
    let renamed_diff_a = renamed_dir.join("Alpha [Easy].osu");
    let renamed_diff_b = renamed_dir.join("Map [Hard].osu");
    fs::write(&renamed_diff_a, sample_osu("Easy", &["256,192,1000,1,0,0:0:0:100:"])).unwrap();
    fs::write(&renamed_diff_b, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:"])).unwrap();

    let entries = vec![
        crate::songs_index::SongMapsetEntry {
            set_id: 1,
            artist: "A".into(),
            title: "T".into(),
            creator: "C".into(),
            tags: String::new(),
            folder: "12345 Artist - Title (Moved)".into(),
            diffs: vec![crate::songs_index::SongDiffEntry {
                version: "Normal".into(),
                path: moved_dir.join("Map [Normal].osu").to_string_lossy().into_owned(),
                mode: 0,
                stars: 0.0,
                matched: true,
            }],
            ranked: false,
        },
        crate::songs_index::SongMapsetEntry {
            set_id: 2,
            artist: "A".into(),
            title: "T".into(),
            creator: "C".into(),
            tags: String::new(),
            folder: "99999 Renamed - Set".into(),
            diffs: vec![crate::songs_index::SongDiffEntry {
                version: "Hard".into(),
                path: renamed_diff_b.to_string_lossy().into_owned(),
                mode: 0,
                stars: 0.0,
                matched: true,
            }],
            ranked: false,
        },
    ];
    assert_eq!(crate::songs_index::find_relink_candidate(&entries, &hard), Some(renamed_diff_b.clone()));
    let missing_same_folder_other_diff = moved_dir.join("DifferentName [Insane].osu");
    let folder_only = crate::songs_index::find_relink_candidate(&entries[..1], &missing_same_folder_other_diff);
    assert_eq!(folder_only, Some(moved_dir.join("Map [Normal].osu")));
    let exact = app.relink_moved_mapset_to_osu_path(&missing_same_folder_other_diff, &renamed_diff_b).unwrap();
    assert_eq!(exact.new_path, renamed_diff_b.to_string_lossy());
    assert!(crate::songs_index::find_relink_candidate(&[], &hard).is_none());
}

#[test]
fn apply_base_to_all_diffs_succeeds_with_volume_envelope() {
    let scratch = dawsu_test_support::Scratch::new("shared-base-all-diffs-envelope");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();

    let insane = mapset.join("Map - Test (Author) [Insane].osu");
    let hard = mapset.join("Map - Test (Author) [Hard].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();
    app.shared_base_set_volume_envelope(
        None,
        dawsu_hitsounding::volume_envelope::VolumeEnvelope::new(vec![dawsu_hitsounding::volume_envelope::VolumePoint {
            time_ms: 0,
            volume: 60,
            curve: dawsu_hitsounding::volume_envelope::CurveKind::Step,
        }]),
    )
    .unwrap();

    let res = app.shared_base_apply_to_all_diffs(5.0, false).unwrap();
    assert!(res.failed_diffs.is_empty(), "volume envelope must verify pre-envelope hits and succeed: {:?}", res.failed_diffs);
    let parsed_hard = dawsu_osu_format::OsuFile::read(fs::read(&hard).unwrap()).file;
    assert!(parsed_hard.timing_points().iter().any(|tp| tp.volume() == Some(60)), "expected Hard green/timing point volume scaled to 60%");
}

fn save_map(app: &mut crate::Application) {
    app.save();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!app.save_review_pending(), "unexpected save review during test");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

#[test]
fn apply_base_to_all_keeps_overrides_recorded_by_editing_mixed_case_diff() {
    let scratch = dawsu_test_support::Scratch::new("base-layer-case-overrides");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();

    let insane = mapset.join("Map - Test (Author) [Insane].osu");
    let hard = mapset.join("Map - Test (Author) [Hard].osu");
    let normal = mapset.join("Map - Test (Author) [Normal].osu");

    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:", "256,192,2000,1,4,0:0:0:75:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();
    fs::write(&normal, sample_osu("Normal", &["256,192,1000,1,2,0:0:0:90:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    open_map(&mut app, &hard);
    let whistle = resolve_sample("Skin|normal-hitwhistle").unwrap();
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, whistle, 90, 5.0);
    app.refresh_recovery_edit();
    save_map(&mut app);

    let projects_dir = scratch.path("appdata").join("projects");
    let base_path = storage_path(&projects_dir, &insane).unwrap();
    let raw_layer: SharedBaseLayer = serde_json::from_slice(&fs::read(&base_path).unwrap()).unwrap();
    assert!(
        raw_layer.overrides_by_diff.contains_key("map - test (author) [hard].osu"),
        "overrides must be recorded under lowercase key: {:?}",
        raw_layer.overrides_by_diff
    );

    // Also seed a legacy mixed-case override key on Normal to prove load_base migrates it.
    let mut seeded = raw_layer;
    seeded.overrides_by_diff.entry("Map - Test (Author) [Normal].osu".into()).or_default().insert(1000);
    save_base(&base_path, &seeded).unwrap();

    open_map(&mut app, &insane);
    let res = app.shared_base_apply_to_all_diffs(5.0, false).unwrap();
    assert!(res.failed_diffs.is_empty(), "failures: {:?}", res.failed_diffs);
    assert_eq!(res.total_skipped_overrides, 2);

    let hard_text = fs::read_to_string(&hard).unwrap();
    assert!(hard_text.contains("256,192,1000,1,2,"), "Hard's overridden 1000ms whistle should stay untouched: {hard_text}");
    assert!(hard_text.contains("256,192,2000,1,4,"), "Hard's 2000ms moment should receive finish from Base: {hard_text}");

    let normal_text = fs::read_to_string(&normal).unwrap();
    assert!(normal_text.contains("256,192,1000,1,2,"), "Normal's legacy mixed-case 1000ms override should stay untouched: {normal_text}");
    assert!(normal_text.contains("256,192,2000,1,4,"), "Normal's 2000ms moment should receive finish from Base: {normal_text}");
}

#[test]
fn apply_base_to_current_keeps_closest_match_when_multiple_base_moments_hit_same_object() {
    let scratch = dawsu_test_support::Scratch::new("base-layer-closest-current");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();

    let insane = mapset.join("Map - Test (Author) [Insane].osu");
    let hard = mapset.join("Map - Test (Author) [Hard].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:", "256,192,1004,1,2,0:0:0:70:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    open_map(&mut app, &hard);
    let result = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert_eq!(result.applied_moments, 1);

    let clap = resolve_sample("Skin|normal-hitclap").unwrap();
    let whistle = resolve_sample("Skin|normal-hitwhistle").unwrap();
    let m1000 = app.document().unwrap().composer.hitsounds().moments().iter().find(|m| m.time().ms().round() as i64 == 1000).unwrap();
    assert!(m1000.has_hit(&clap), "exact 1000ms clap should win");
    assert!(!m1000.has_hit(&whistle), "farther 1004ms whistle must not overwrite exact 1000ms match");
}

fn temporaries(dir: &Path) -> Vec<String> {
    folder_entries(dir).into_iter().filter(|n| n.ends_with(".tmp")).collect()
}

#[test]
fn save_base_overwrites_existing_file_and_leaves_no_temporaries() {
    let scratch = Scratch::new("shared-base-overwrite");
    let dir = scratch.path("data");
    let path = dir.join("shared-base.json");
    save_base(&path, &SharedBaseLayer::default()).unwrap();
    let updated = SharedBaseLayer { enabled: true, source_difficulty: Some("Hard".into()), ..Default::default() };
    save_base(&path, &updated).unwrap();
    assert_eq!(load_base(&path).unwrap(), Some(updated));
    assert!(temporaries(&dir).is_empty(), "{:?}", folder_entries(&dir));
}

#[cfg(windows)]
#[test]
fn save_base_waits_out_a_brief_windows_share_lock() {
    use std::os::windows::fs::OpenOptionsExt;
    let scratch = Scratch::new("shared-base-brief-lock");
    let dir = scratch.path("data");
    let path = dir.join("shared-base.json");
    save_base(&path, &SharedBaseLayer::default()).unwrap();
    let holder = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        drop(holder);
    });
    let updated = SharedBaseLayer { enabled: true, ..Default::default() };
    let result = save_base(&path, &updated);
    release.join().unwrap();
    result.unwrap();
    assert_eq!(load_base(&path).unwrap(), Some(updated));
    assert!(temporaries(&dir).is_empty(), "{:?}", folder_entries(&dir));
}

#[cfg(windows)]
#[test]
fn save_base_keeps_live_file_when_windows_share_lock_persists() {
    use std::os::windows::fs::OpenOptionsExt;
    let scratch = Scratch::new("shared-base-held-lock");
    let dir = scratch.path("data");
    let path = dir.join("shared-base.json");
    save_base(&path, &SharedBaseLayer::default()).unwrap();
    let original = fs::read(&path).unwrap();
    let holder = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
    let result = save_base(&path, &SharedBaseLayer { enabled: true, ..Default::default() });
    drop(holder);
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(temporaries(&dir).is_empty(), "{:?}", folder_entries(&dir));
}

#[test]
fn add_rule_refuses_a_rule_the_window_would_refuse() {
    let lane = || "normal-hitclap".to_string();
    for (rule, error) in [
        (BaseRule::AddHit { lane: lane(), time_ms: 0, volume: 0 }, "volume"),
        (BaseRule::AddHit { lane: lane(), time_ms: 0, volume: 101 }, "volume"),
        (BaseRule::RemoveHit { lane: " ".into(), time_ms: 0 }, "lane"),
        (BaseRule::ReplaceLane { from: lane(), to: String::new(), range: None }, "replace"),
        (BaseRule::SliderBody { slider_time_ms: 0, sample_set: "invalid".into(), whistle: true }, "sample set"),
        (BaseRule::SliderBody { slider_time_ms: 0, sample_set: " ".into(), whistle: false }, "sample set"),
    ] {
        let got = crate::Application::headless().shared_base_add_rule(None, rule.clone()).unwrap_err();
        assert!(got.contains(error), "{rule:?}: {got}");
    }
    for rule in [
        BaseRule::AddHit { lane: lane(), time_ms: 0, volume: 5 },
        BaseRule::AddHit { lane: lane(), time_ms: 0, volume: 100 },
        BaseRule::MuteLane { lane: lane(), range: Some(TimeRangeMs { start_ms: 1000, end_ms: 1000 }) },
        BaseRule::MuteLane { lane: lane(), range: Some(TimeRangeMs { start_ms: 2000, end_ms: 1000 }) },
        BaseRule::SliderBody { slider_time_ms: 0, sample_set: "soft".into(), whistle: true },
        BaseRule::SliderBody { slider_time_ms: 0, sample_set: "Drum".into(), whistle: false },
    ] {
        assert_eq!(check_rule(&rule), Ok(()), "{rule:?}");
    }
}

#[test]
fn object_time_index_matches_legacy_linear_search_on_ties_duplicates_and_boundaries() {
    let scratch = Scratch::new("object-time-index-parity");
    let diff = scratch.path("Map [Hard].osu");
    let osu = sample_osu(
        "Hard",
        &[
            "256,192,1000,1,0,0:0:0:100:",
            "256,192,1010,1,0,0:0:0:100:",
            "256,192,1010,1,0,0:0:0:100:",
            "256,192,2000,1,0,0:0:0:100:",
            "256,192,2050,1,0,0:0:0:100:",
        ],
    );
    fs::write(&diff, osu).unwrap();
    let parsed = dawsu_osu_format::OsuFile::read(fs::read(&diff).unwrap()).file;
    let mut hits = match dawsu_hitsounding::decompile(&parsed, &[], &|| false, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(h) => h,
        _ => panic!("decompile failed"),
    };
    // Add a Place::NoObject moment at exact target 1005ms to verify ObjectTimeIndex excludes NoObject.
    hits.add_moment(SongTime::from_ms(1005.0), 80);

    let index = ObjectTimeIndex::from_hitsounds(&hits);
    assert_eq!(index.len(), 5);
    for leniency in [0.0, 5.0, 50.0, -1.0, f64::NAN] {
        for target in [995, 1000, 1005, 1009, 1010, 1015, 2000, 2025, 2050, 2100] {
            let expected = find_matching_object_moment(&hits, target, leniency);
            let actual = index.find_nearest(target, leniency);
            assert_eq!(actual, expected, "mismatch at target={target} leniency={leniency}");
        }
    }
}

#[test]
fn base_layer_cache_avoids_disk_reads_on_getters_and_propagates_save_errors() {
    let scratch = Scratch::new("base-layer-cache-zero-io");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let diff = mapset.join("Map [Hard].osu");
    fs::write(&diff, sample_osu("Hard", &["256,192,1000,1,8,0:0:0:85:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &diff);
    app.shared_base_capture_current().unwrap();
    app.shared_base_add_rule(None, BaseRule::AddHit { lane: "normal-hitclap".into(), time_ms: 2000, volume: 80 }).unwrap();
    app.shared_base_set_volume_envelope(
        None,
        dawsu_hitsounding::volume_envelope::VolumeEnvelope::new(vec![dawsu_hitsounding::volume_envelope::VolumePoint {
            time_ms: 0,
            volume: 75,
            curve: dawsu_hitsounding::volume_envelope::CurveKind::Step,
        }]),
    )
    .unwrap();

    let projects_dir = scratch.path("appdata").join("projects");
    let base_path = storage_path(&projects_dir, &diff).unwrap();
    assert!(app.doc_session.base_layer.cache.base_path.as_ref() == Some(&base_path));
    assert!(app.doc_session.base_layer.cache.layer_revision >= 3);

    // Delete the file on disk: all read getters must continue reading from cached_layer with zero disk I/O.
    fs::remove_file(&base_path).unwrap();
    let status = app.shared_base_status();
    assert!(status.enabled && status.has_base && status.base_moment_count == 1);
    assert_eq!(app.shared_base_rules(None).len(), 1);
    assert_eq!(app.shared_base_volume_envelope(None).points.len(), 1);
    assert_eq!(app.shared_base_diff_projections(5.0).len(), 1);

    // Closing the document invalidates the cache.
    app.close_document();
    assert!(app.doc_session.base_layer.cache.cached_layer.is_none());
    assert!(app.doc_session.base_layer.cache.base_path.is_none());

    // Write mutators propagate save_base errors when the file is locked.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        open_map(&mut app, &diff);
        app.shared_base_capture_current().unwrap();
        let holder = fs::OpenOptions::new().read(true).share_mode(1).open(&base_path).unwrap();
        let err = app.shared_base_set_enabled(false).unwrap_err();
        drop(holder);
        assert!(err.contains("Shared Base"), "unexpected error: {err}");
    }
}

#[test]
fn slider_body_rule_applies_without_moments_clears_whistle_set_and_registers_lanes() {
    let scratch = Scratch::new("slider-body-shared-base-m5");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();

    let defaults_dir = scratch.path("defaults");
    fs::create_dir_all(&defaults_dir).unwrap();
    let header = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
    for (name, amp) in [("soft-sliderslide.wav", 4096i16), ("soft-slidertick.wav", 8192), ("soft-sliderwhistle.wav", 12288)] {
        let mut wave = header.to_vec();
        wave.extend(amp.to_le_bytes());
        fs::write(defaults_dir.join(name), wave).unwrap();
    }

    let slider_line = "100,100,1000,2,0,L|300:100,2,200,0|0|0,1:0|1:0|1:0,3:0:0:0:";
    let insane = mapset.join("Map [Insane].osu");
    let hard = mapset.join("Map [Hard].osu");
    // Insane has a circle at 5000ms (no moment near 1000ms!), so Hard's planned moments is empty.
    fs::write(&insane, sample_osu("Insane", &["256,192,5000,1,8,0:0:0:85:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &[slider_line])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    app.shell.preferences.default_samples = defaults_dir;
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    open_map(&mut app, &hard);
    // Give the slider an explicit Drum whistle_set before applying Soft SliderBody rule.
    app.doc_session.document.as_mut().unwrap().composer.apply("Explicit whistle set", |hits| {
        hits.set_body_whistle_set(0, Some(SampleSet::Drum));
        hits.set_body_whistle(0, false);
    });
    app.shared_base_add_rule(None, BaseRule::SliderBody { slider_time_ms: 1000, sample_set: "soft".into(), whistle: true }).unwrap();

    let token_before = app.view_state_token();
    let res = app.shared_base_apply_to_current(5.0, false).unwrap();
    assert_eq!(res.applied_moments, 0);
    assert_ne!(app.view_state_token(), token_before, "view_revision must bump");

    let doc = app.document().unwrap();
    let hits = doc.composer.hitsounds();
    let body = &hits.bodies()[0];
    assert_eq!(body.set(), Some(SampleSet::Soft));
    assert!(body.whistle());
    assert_eq!(body.whistle_set(), None, "whistle_set must reset to None so whistle inherits slide's sample set");
    assert_eq!(body.whistle_lane(), SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Slider(SliderSound::Whistle), index: CustomIndex::new(0) });
    assert!(doc.composer.lanes.contains(body.slide()));
    assert!(doc.composer.lanes.contains(body.tick()));
    assert!(doc.composer.lanes.contains(&body.whistle_lane()));

    let cues = app.scheduled_sounds(doc);
    assert!(cues.iter().any(|c| c.at_ms == 1000.0 && c.clip.samples == [0.125]), "soft-sliderslide decoded");
    assert!(cues.iter().any(|c| c.at_ms == 1000.0 && c.clip.samples == [0.375]), "soft-sliderwhistle decoded");

    // Undo reverts the SliderBody rule in 1 step.
    app.command("undo");
    let undone_body = &app.document().unwrap().composer.hitsounds().bodies()[0];
    assert_eq!(undone_body.set(), Some(SampleSet::Drum));
    assert!(!undone_body.whistle());

    // Now test Apply All updating sibling Hard when Insane is open.
    app.request_open(insane.clone());
    if app.has_pending_open() {
        app.discard_and_open();
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    app.shared_base_add_rule(Some("map [hard].osu"), BaseRule::SliderBody { slider_time_ms: 1000, sample_set: "soft".into(), whistle: true }).unwrap();
    let all_res = app.shared_base_apply_to_all_diffs(5.0, false).unwrap();
    assert!(all_res.failed_diffs.is_empty(), "failures: {:?}", all_res.failed_diffs);
    assert_eq!(all_res.updated_diffs, 2);
    let parsed_hard = dawsu_osu_format::OsuFile::read(fs::read(&hard).unwrap()).file;
    let hard_decompiled = match dawsu_hitsounding::decompile(&parsed_hard, &[], &|| false, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(h) => h,
        _ => panic!("decompile hard failed"),
    };
    assert_eq!(hard_decompiled.bodies()[0].set(), Some(SampleSet::Soft));
    assert!(hard_decompiled.bodies()[0].whistle());
}

#[test]
fn c1_rule_emptied_gameplay_moment_preserves_hitnormal_and_no_object_clears_cleanly() {
    let scratch = Scratch::new("c1-emptied-moments");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();

    let insane = mapset.join("Map [Insane].osu");
    let hard = mapset.join("Map [Hard].osu");
    let normal = mapset.join("Map [Normal].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,8,0:0:0:85:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();
    // Normal has a custom sample file without a standard hitnormal at 1000ms.
    fs::write(&normal, sample_osu("Normal", &["256,192,1000,1,0,0:0:0:100:custom.wav"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    // Mute both lanes at 1000ms on Hard and Normal so Base's 1000ms moment becomes empty.
    for diff in ["map [hard].osu", "map [normal].osu"] {
        app.shared_base_add_rule(Some(diff), BaseRule::MuteLane { lane: "normal-hitnormal".into(), range: Some(TimeRangeMs { start_ms: 900, end_ms: 1100 }) })
            .unwrap();
        app.shared_base_add_rule(Some(diff), BaseRule::MuteLane { lane: "normal-hitclap".into(), range: Some(TimeRangeMs { start_ms: 900, end_ms: 1100 }) })
            .unwrap();
    }

    // Projection stats count emptied moment as empty, while apply_base_rules_for_apply retains it.
    let base_moments = vec![BaseMoment {
        time_ms: 1000,
        hits: vec![BaseHit { sample: "normal-hitnormal".into(), volume: 85 }, BaseHit { sample: "normal-hitclap".into(), volume: 85 }],
    }];
    let rules = app.shared_base_rules(Some("map [hard].osu"));
    assert!(apply_base_rules(&base_moments, &rules).is_empty());
    assert_eq!(apply_base_rules_for_apply(&base_moments, &rules).len(), 1);

    let all_res = app.shared_base_apply_to_all_diffs(5.0, false).unwrap();
    assert!(all_res.failed_diffs.is_empty(), "compile & verify must pass on rule-emptied gameplay moments: {:?}", all_res.failed_diffs);

    // Discard pending dirty state on Insane so open_map switches directly to Hard and Normal.
    let switch_to = |app: &mut crate::Application, path: &Path| {
        app.request_open(path.to_path_buf());
        if app.has_pending_open() {
            app.discard_and_open();
        }
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    };

    // Hard kept its normal-hitnormal and stripped normal-hitclap.
    switch_to(&mut app, &hard);
    let hard_m1000 = app.document().unwrap().composer.hitsounds().moments().iter().find(|m| m.time().ms().round() as i64 == 1000).unwrap();
    let normal_lane = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) };
    let clap_lane = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
    assert!(hard_m1000.has_hit(&normal_lane), "gameplay object must keep hitnormal");
    assert!(!hard_m1000.has_hit(&clap_lane), "addition must be stripped");

    // Normal had custom.wav and no standard hitnormal -> stripped custom.wav and inserted baseline normal-hitnormal.
    switch_to(&mut app, &normal);
    let norm_m1000 = app.document().unwrap().composer.hitsounds().moments().iter().find(|m| m.time().ms().round() as i64 == 1000).unwrap();
    assert!(norm_m1000.has_hit(&normal_lane), "baseline hitnormal must be inserted when missing");
    assert!(!norm_m1000.has_hit(&SampleIdentity::File("custom.wav".into())), "custom file must be stripped");

    // Place::NoObject clears cleanly even on a non-hs difficulty (gate is !matches!(place, Place::NoObject), not !doc.hs_mode).
    assert!(!app.document().unwrap().hs_mode);
    let parsed_no_obj = dawsu_osu_format::OsuFile::read(sample_osu("S", &["256,192,1000,1,0,0:0:0:100:"]).into_bytes()).file;
    let mut no_obj_hits = match dawsu_hitsounding::decompile(&parsed_no_obj, &[], &|| false, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(h) => h,
        _ => panic!("decompile failed"),
    };
    let no_obj_id = no_obj_hits.add_moment(SongTime::from_ms(3000.0), 80);
    no_obj_hits.add_hit_with_volume(no_obj_id, clap_lane.clone(), 80);
    no_obj_hits.add_hit_with_volume(no_obj_id, normal_lane.clone(), 80);
    apply_moment_hits(&mut no_obj_hits, no_obj_id, &[]);
    assert_eq!(no_obj_hits.moment(no_obj_id).hits().count(), 0, "Place::NoObject must clear all hits cleanly");

    // Also verify apply_slider_body_rules works directly on Hitsounds.
    let parsed_hard = dawsu_osu_format::OsuFile::read(sample_osu("S", &["100,100,1000,2,0,L|300:100,2,200,0|0|0,1:0|1:0|1:0,2:0:0:0:"]).into_bytes()).file;
    let mut slider_hits = match dawsu_hitsounding::decompile(&parsed_hard, &[], &|| false, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(h) => h,
        _ => panic!("decompile slider failed"),
    };
    slider_hits.set_body_whistle_set(0, Some(SampleSet::Drum));
    let touched = apply_slider_body_rules(&mut slider_hits, &[BaseRule::SliderBody { slider_time_ms: 1000, sample_set: "soft".into(), whistle: true }], 5.0);
    assert_eq!(touched, vec![0]);
    assert_eq!(slider_hits.bodies()[0].whistle_set(), None);
}

#[test]
fn c2_spawn_shared_base_apply_all_blocks_concurrent_ops_and_merges_overrides_on_poll() {
    let scratch = Scratch::new("c2-async-apply-all");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let insane = mapset.join("Map [Insane].osu");
    let hard = mapset.join("Map [Hard].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:", "256,192,2000,1,4,0:0:0:75:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:", "256,192,2000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    app.shared_base_capture_current().unwrap();

    let base_path = storage_path(&scratch.path("appdata").join("projects"), &insane).unwrap();
    let mut layer = load_base(&base_path).unwrap().unwrap();
    layer.overrides_by_diff.entry("map [hard].osu".into()).or_default().insert(1000);
    save_base(&base_path, &layer).unwrap();

    app.spawn_shared_base_apply_all(5.0, true).unwrap();
    assert!(app.is_shared_base_applying_all());
    assert!(app.is_busy());
    assert!(app.jobs.async_jobs.has_disk_write_in_flight());

    // Mutators & open/save entry points refuse or no-op while is_busy() is true.
    assert!(app.shared_base_capture_current().is_err());
    assert!(app.shared_base_set_enabled(false).is_err());
    assert!(app.shared_base_add_rule(None, BaseRule::AddHit { lane: "normal-hitclap".into(), time_ms: 500, volume: 80 }).is_err());
    app.request_open(hard.clone());
    assert!(!app.has_pending_open(), "request_open must ignore while is_busy()");

    let deadline = Instant::now() + Duration::from_secs(60);
    while app.is_shared_base_applying_all() {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!app.is_busy());
    let res = app.take_shared_base_apply_all_result().expect("apply-all result").unwrap();
    assert_eq!(res.updated_diffs, 2);
    assert!(res.failed_diffs.is_empty(), "{:?}", res.failed_diffs);

    let hard_text = fs::read_to_string(&hard).unwrap();
    assert!(hard_text.contains("256,192,1000,1,8,"), "Hard 1000ms updated: {hard_text}");
    let merged_layer = load_base(&base_path).unwrap().unwrap();
    assert!(!merged_layer.overrides_by_diff.contains_key("map [hard].osu"), "cleared sibling overrides merged into base file");
}

#[test]
fn c3_m2_sibling_scan_loading_flag_guide_objects_and_osu_watch_cursors() {
    let scratch = Scratch::new("c3-m2-sibling-scan");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let insane = mapset.join("Map [Insane].osu");
    let hard = mapset.join("Map [Hard].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:", "100,100,2000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    // Wait for initial async scan to complete.
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.async_jobs.shared_base_scan.is_active() {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }

    // Loading flag starts true when sibling cache is cleared, and clears after scan completes.
    app.jobs.async_jobs.shared_base_scan.sibling_cache.invalidate_paths(std::slice::from_ref(&hard));
    let loading_tabs = app.shared_base_diff_projections(5.0);
    assert!(loading_tabs.iter().find(|t| t.file == "Map [Hard].osu").unwrap().loading);
    app.request_shared_base_scan(5.0);
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.async_jobs.shared_base_scan.is_active() {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let settled_tabs = app.shared_base_diff_projections(5.0);
    assert!(!settled_tabs.iter().find(|t| t.file == "Map [Hard].osu").unwrap().loading);

    // GuideObjects extracted on background scan match decompile() timestamps 1:1.
    let parsed_hard = dawsu_osu_format::OsuFile::read(fs::read(&hard).unwrap()).file;
    let dawsu_hitsounding::Decompiled::Done(decompiled_hard) = dawsu_hitsounding::decompile(&parsed_hard, &[], &|| false, &mut |_, _| {}) else {
        panic!("decompile hard");
    };
    let expected_times: Vec<f64> =
        decompiled_hard.moments().iter().filter(|m| !matches!(m.place(), dawsu_hitsounding::Place::NoObject)).map(|m| m.time().ms()).collect();
    let cached_entry = app.jobs.async_jobs.shared_base_scan.sibling_cache.get(&hard).unwrap();
    let guide_times: Vec<f64> = cached_entry.guide_objects.iter().map(|g| g.time_ms).collect();
    assert_eq!(guide_times, expected_times);

    // OsuWatch sibling revision advances without starving take_siblings_changed() or SharedBaseScan.
    std::thread::sleep(Duration::from_millis(35));
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:", "256,192,4000,1,0,0:0:0:100:"])).unwrap();
    app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
    let rev_before = app.doc_session.osu_watch.siblings_revision();
    app.poll();
    assert!(app.doc_session.osu_watch.siblings_revision() > rev_before);
    assert!(app.take_siblings_changed());
    app.poll();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.async_jobs.shared_base_scan.is_active() {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let updated_entry = app.jobs.async_jobs.shared_base_scan.sibling_cache.get(&hard).unwrap();
    assert_eq!(updated_entry.index.len(), 2);
}

#[test]
fn shared_base_apply_all_in_flight_blocks_open_save_export_hs_diff_and_volume_write() {
    let scratch = Scratch::new("c2-in-flight-guards");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let insane = mapset.join("Map [Insane].osu");
    let hard = mapset.join("Map [Hard].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:"])).unwrap();
    fs::write(&hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:100:"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    // Make document dirty so request_open would set pending_open if unguarded, and save() would spawn a job.
    let whistle = resolve_sample("Skin|normal-hitwhistle").unwrap();
    app.doc_session.document.as_mut().unwrap().composer.add(1000.0, whistle, 90, 5.0);
    assert!(app.is_dirty());

    let (_tx, rx) = std::sync::mpsc::channel();
    app.jobs.async_jobs.shared_base_apply_all = Some(rx);
    assert!(app.is_busy());
    assert!(app.is_mapset_busy());

    // open.rs guards
    app.request_open(hard.clone());
    assert!(!app.has_pending_open(), "request_open must ignore while shared_base_apply_all is in flight");
    app.request_open_practice_mapset();
    assert!(app.jobs.jobs.is_none());
    app.doc_session.revert_requested = true;
    app.confirm_revert();
    assert!(app.revert_requested(), "confirm_revert must ignore while shared_base_apply_all is in flight");
    app.doc_session.revert_requested = false;
    app.revert_document();
    assert!(!app.revert_requested());
    assert!(app.begin_revert_mapset(&[]).is_err());
    assert!(app.begin_undo_mapset_revert().is_err());
    app.shell.pending_open = Some(hard.clone());
    app.discard_and_open();
    assert!(app.has_pending_open(), "discard_and_open must ignore while shared_base_apply_all is in flight");
    app.shell.pending_open = None;
    app.start_reload_from_disk("reload", true);
    assert!(app.jobs.jobs.is_none());

    // save.rs guards
    app.save();
    assert!(app.jobs.jobs.is_none(), "save must ignore while shared_base_apply_all is in flight");
    app.apply_output();
    assert!(app.jobs.jobs.is_none());

    // export.rs guard
    let export_err = app.run_export(0).unwrap_err();
    assert_eq!(export_err, "Wait for the current job to finish.");

    // hs_diff.rs guard
    let hs_err = app.create_hitsound_diff_from_current().unwrap_err();
    assert!(hs_err.contains("Finish the current operation"), "{hs_err}");

    // mapset_overview/volume_write.rs guard (would otherwise set error "Nothing to write.")
    app.clear_error();
    app.write_volume_curves();
    assert!(app.error().is_none(), "write_volume_curves must return early when is_busy(): {:?}", app.error());
    assert!(app.jobs.jobs.is_none());

    app.jobs.async_jobs.shared_base_apply_all = None;
}

#[test]
fn oversized_sibling_osu_is_skipped_cleanly_without_panic_or_stuck_loading() {
    let scratch = Scratch::new("oversized-sibling-osu");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let insane = mapset.join("Map [Insane].osu");
    let huge = mapset.join("Map [Huge].osu");
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,8,0:0:0:85:"])).unwrap();
    let file = fs::File::create(&huge).unwrap();
    file.set_len(super::scan::MAX_SIBLING_OSU_BYTES + 1).unwrap();
    drop(file);

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &insane);
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.async_jobs.shared_base_scan.is_active() {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }

    let tabs = app.shared_base_diff_projections(5.0);
    let huge_tab = tabs.iter().find(|t| t.file == "Map [Huge].osu").expect("oversized sibling tab present");
    assert!(!huge_tab.loading, "oversized sibling must not stay stuck loading: {huge_tab:?}");
    assert_eq!((huge_tab.matched, huge_tab.empty, huge_tab.orphaned), (0, 0, 0));

    app.shared_base_capture_current().unwrap();
    let res = app.shared_base_apply_to_all_diffs(5.0, false).unwrap();
    assert!(
        res.failed_diffs.iter().any(|msg| msg.contains("Map [Huge].osu") && msg.contains("32 MiB")),
        "expected 32 MiB skip message, got: {:?}",
        res.failed_diffs
    );
}

/// Work on [Hard] and [Normal]: a song offset, a keysound track, and the Shared Base.
fn moved_set(scratch: &dawsu_test_support::Scratch) -> (crate::Application, PathBuf, PathBuf) {
    let songs = scratch.path("Songs");
    let (old, moved) = (songs.join("1 A - T"), songs.join("1 A - T (Moved)"));
    fs::create_dir_all(&old).unwrap();
    let mut app = app_with_temp_data(scratch);
    app.shell.preferences.songs_folder = songs;
    let circles = |step: usize| (0..20).map(|n| format!("{},192,{},1,0,0:0:0:100:", 10 + n * step, 1000 + n * step * 10)).collect::<Vec<_>>();
    for (version, step) in [("Hard", 17), ("Normal", 23), ("Easy", 11)] {
        let circles = circles(step);
        fs::write(old.join(format!("Map [{version}].osu")), sample_osu(version, &circles.iter().map(String::as_str).collect::<Vec<_>>())).unwrap();
    }
    for version in ["Hard", "Normal"] {
        open_map(&mut app, &old.join(format!("Map [{version}].osu")));
        app.set_song_offset(-77.0);
        app.save_session().unwrap();
        app.keysounds_add_track("Lead", None);
        app.keysounds_action(&serde_json::json!({"kind": "save_dawsuks"})).unwrap();
    }
    (app, old, moved)
}

#[test]
fn locate_brings_back_everything() {
    let scratch = dawsu_test_support::Scratch::new("locate-everything");
    let (mut app, old, moved) = moved_set(&scratch);
    fs::rename(&old, &moved).unwrap();
    let relinked = app.relink_moved_mapset(&old.join("Map [Hard].osu"), Some(&moved)).unwrap();
    assert!(relinked.migrated_project);
    let mut got = Vec::new();
    for version in ["Hard", "Normal"] {
        open_map(&mut app, &moved.join(format!("Map [{version}].osu")));
        got.push((version, app.song_offset(), app.keysound.keysounds.document.tracks.len()));
    }
    assert_eq!(got, [("Hard", -77.0, 1), ("Normal", -77.0, 1)]);
    let recent: Vec<String> = app.preferences().recent.iter().map(dawsu_foundation::display_path).collect();
    assert!(recent.len() == 2 && recent.iter().all(|row| row.contains("1 A - T (Moved)")), "{recent:?}");
}

#[test]
fn locate_never_takes_another_difficulty() {
    let scratch = dawsu_test_support::Scratch::new("locate-other");
    let (mut app, old, moved) = moved_set(&scratch);
    fs::create_dir(&moved).unwrap();
    let easy = moved.join("Map [Easy].osu");
    fs::rename(old.join("Map [Easy].osu"), &easy).unwrap();
    fs::remove_dir_all(&old).unwrap();
    let error = app.relink_moved_mapset(&old.join("Map [Hard].osu"), Some(&moved)).unwrap_err();
    assert_eq!(error, "[Hard] is not in that folder under its old name. Open the difficulty you want from the song list.");
    open_map(&mut app, &easy);
    assert!(app.document().is_some() && app.song_offset() != -77.0 && app.keysound.keysounds.document.tracks.is_empty());
}

#[test]
fn the_upload_limit_counts_to_the_last_object_of_every_difficulty() {
    let scratch = Scratch::new("upload-limit-last-object");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();
    let easy = mapset.join("Map [Easy].osu");
    fs::write(&easy, sample_osu("Easy", &["256,192,1000,1,0,0:0:0:0:"])).unwrap();
    // 280 px at 140 px per 500 ms beat: the slider ends 1000 ms after its start.
    fs::write(mapset.join("Map [Hard].osu"), sample_osu("Hard", &["64,192,30000,2,0,L|344:192,1,280"])).unwrap();

    let mut app = app_with_temp_data(&scratch);
    open_map(&mut app, &easy);
    let settle = |app: &mut crate::Application| {
        app.request_shared_base_scan(5.0);
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.async_jobs.shared_base_scan.is_active() {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    settle(&mut app);
    assert_eq!(app.last_object_end_ms().round(), 31_000.0);
    // The list of another mapset does not count.
    let root = app.jobs.async_jobs.shared_base_scan.sibling_cache.mapset_root.replace(scratch.path("other"));
    assert_eq!(app.last_object_end_ms(), 1000.0);
    app.jobs.async_jobs.shared_base_scan.sibling_cache.mapset_root = root;

    // A loose hit counts only in a hitsound difficulty, where Save gives it a circle.
    assert!(app.toggle_step_hit(0, 35_000.0));
    app.set_hs_mode(false);
    assert_eq!(app.last_object_end_ms().round(), 31_000.0);
    app.set_hs_mode(true);
    assert_eq!(app.last_object_end_ms().round(), 35_000.0);

    // A mania difficulty counts too, up to the end of its hold.
    let mania = sample_osu("Mania", &["64,192,40000,128,0,45000:0:0:0:0:"]).replace("Mode: 0", "Mode: 3");
    fs::write(mapset.join("Map [Mania].osu"), mania).unwrap();
    settle(&mut app);
    assert_eq!(app.last_object_end_ms(), 45_000.0);
}
