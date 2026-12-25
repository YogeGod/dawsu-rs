use super::*;
use std::time::Duration;

#[test]
fn the_preview_helpers_equal_the_recorded_js() {
    let c: serde_json::Value = serde_json::from_str(include_str!("../cases/browser.json")).unwrap();
    for x in c["lengths"].as_array().unwrap() {
        assert_eq!(preview_length(x[0].as_f64().unwrap()), x[1].as_str().unwrap(), "{x}");
    }
    for x in c["bars"].as_array().unwrap() {
        let peaks: Vec<f64> = x[0].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let want: Vec<(f64, f64, f64, f64)> = x[1]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| (b["x"].as_f64().unwrap(), b["y"].as_f64().unwrap(), b["width"].as_f64().unwrap(), b["height"].as_f64().unwrap()))
            .collect();
        assert_eq!(outline_bars(&peaks), want, "{x}");
    }
}

/// Tauri's browser test: a sample dropped on a lane row replaces that lane's sample.
#[test]
fn a_dropped_sample_replaces_the_lane_s_sample() {
    let lane = Some(("file:kick.wav", true));
    let mapset = SampleDrag { path: "drums/snare.wav".into(), library: false, root: None };
    assert_eq!(drop_action(&mapset, lane), Some(SampleDrop::Mapset { lane: "file:kick.wav".into(), path: "drums/snare.wav".into() }));
    let library = SampleDrag { path: "kits/clap.wav".into(), library: true, root: Some("E:/lib".into()) };
    assert_eq!(drop_action(&library, lane), Some(SampleDrop::Library { lane: "file:kick.wav".into(), root: "E:/lib".into(), path: "kits/clap.wav".into() }));
    let a = SampleDrag { path: "a.wav".into(), library: false, root: None };
    assert_eq!(drop_action(&a, Some(("file:kick.wav", false))), None, "a slider-body lane keeps its sample");
    assert_eq!(drop_action(&a, None), None, "no lane under the drop");
    assert_eq!(drop_action(&SampleDrag { library: true, ..a }, lane), None);
}

/// Recorded from the original: `byFolderThenName` in ui/src/editor/helpers.js sorting these
/// entries with Node (2026-11-30). Folders are the names without an extension here.
#[test]
fn entries_sort_as_the_js_does() {
    let want = [
        "Drums",
        "hats",
        "sfx",
        "(old) clap.wav",
        "808 kick.wav",
        "a.wav",
        "B.wav",
        "drum-hitnormal10.wav",
        "drum-hitnormal2.wav",
        "kick 2.wav",
        "kick.wav",
        "Kick.wav",
        "normal-hitwhistle.wav",
        "Normal-hitwhistle.wav",
        "sfx/boom.wav",
        "Snare.ogg",
        "snare.wav",
        "soft-hitclap.wav",
        "soft-hitclap2.wav",
        "zz.mp3",
    ];
    let folder = |n: &str| ["Drums", "hats", "sfx"].contains(&n);
    let mut got: Vec<&str> = want.to_vec();
    got.reverse();
    got.sort_by(|a, b| compare_entries((a, folder(a)), (b, folder(b))));
    assert_eq!(got, want);
}

#[test]
fn query_cache_reuses_sorted_rows_across_repeated_frames_and_invalidates_on_change() {
    let scratch = dawsu_test_support::Scratch::new("browser-query-cache");
    let lib = scratch.path("library");
    std::fs::create_dir_all(&lib).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    for name in ["kick.wav", "snare_tight.wav", "clap.wav"] {
        std::fs::write(lib.join(name), wav).unwrap();
    }

    let mut app = Application::with_data_root(scratch.path("data"));
    app.update_preferences(|p| p.hitsound_library = Some(lib.clone()));
    let mut browser = Browser { location: MediaLocation::HitsoundLibrary, ..Default::default() };
    let ctx = egui::Context::default();
    let input = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 500.0))), ..Default::default() };

    // Wait for initial background scan to land.
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        ctx.run_ui(input(), |ui| {
            show(ui, &mut app, None, &mut browser);
        })
        .textures_delta
        .clear();
        if browser.cached_row_count() == 3 {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "media scan did not populate 3 rows");
        std::thread::sleep(Duration::from_millis(10));
    }

    // The favorites file loads in the background too; its arrival is one more (legitimate) rebuild.
    while browser.services.tags.as_ref().is_none_or(|t| t.state() != dawsu_application::sample_tags::TagsState::Ready) {
        assert!(std::time::Instant::now() < deadline, "tags store did not load");
        std::thread::sleep(Duration::from_millis(5));
    }
    ctx.run_ui(input(), |ui| {
        show(ui, &mut app, None, &mut browser);
    })
    .textures_delta
    .clear();
    let rebuilds_after_scan = browser.cache_rebuilds();
    for _ in 0..5 {
        ctx.run_ui(input(), |ui| {
            show(ui, &mut app, None, &mut browser);
        })
        .textures_delta
        .clear();
    }
    assert_eq!(browser.cache_rebuilds(), rebuilds_after_scan, "repeated unchanged frames must reuse memoized MediaQueryResult without re-sorting");

    browser.query.search = "*snare*".into();
    ctx.run_ui(input(), |ui| {
        show(ui, &mut app, None, &mut browser);
    })
    .textures_delta
    .clear();
    assert_eq!(browser.cache_rebuilds(), rebuilds_after_scan + 1);
    assert_eq!(browser.cached_row_count(), 1);
}

#[test]
fn facets_and_query_run_on_workers_and_the_list_keeps_its_rows_meanwhile() {
    let scratch = dawsu_test_support::Scratch::new("browser-query-workers");
    let lib = scratch.path("library");
    std::fs::create_dir_all(&lib).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    for name in ["kick.wav", "snare_tight.wav", "clap.wav"] {
        std::fs::write(lib.join(name), wav).unwrap();
    }
    let mut app = Application::with_data_root(scratch.path("data"));
    app.update_preferences(|p| p.hitsound_library = Some(lib.clone()));
    let mut browser = Browser { location: MediaLocation::HitsoundLibrary, ..Default::default() };
    browser.jobs.no_wait = true;
    let ctx = egui::Context::default();
    let input = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 500.0))), ..Default::default() };
    let mut frame = |browser: &mut Browser| {
        ctx.run_ui(input(), |ui| show(ui, &mut app, None, browser)).textures_delta.clear();
    };

    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while browser.cached_row_count() != 3 {
        frame(&mut browser);
        assert!(std::time::Instant::now() < deadline, "the scan and the worker jobs never filled the list");
        std::thread::sleep(Duration::from_millis(5));
    }

    browser.query.search = "*snare*".into();
    while browser.cached_row_count() != 1 {
        frame(&mut browser);
        assert_eq!(browser.cached_row_count() % 2, 1, "while the worker runs the list keeps its last rows (3), then shows the new ones (1)");
        assert!(std::time::Instant::now() < deadline, "the query worker never answered");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!browser.jobs.busy());
}

#[test]
fn a_smaller_rescan_lands_with_its_own_rows_and_never_shows_stale_ones() {
    let scratch = dawsu_test_support::Scratch::new("browser-smaller-rescan");
    let lib = scratch.path("library");
    std::fs::create_dir_all(&lib).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    for name in ["kick.wav", "snare_tight.wav", "zz_clap.wav"] {
        std::fs::write(lib.join(name), wav).unwrap();
    }
    let mut app = Application::with_data_root(scratch.path("data"));
    app.update_preferences(|p| p.hitsound_library = Some(lib.clone()));
    let mut browser = Browser { location: MediaLocation::HitsoundLibrary, ..Default::default() };
    browser.jobs.no_wait = true;
    let ctx = egui::Context::default();
    let input = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 500.0))), ..Default::default() };
    // Every drawn frame: each shown row points at an entry of the shown source.
    let frame = |app: &mut Application, browser: &mut Browser| {
        ctx.run_ui(input(), |ui| show(ui, app, None, browser)).textures_delta.clear();
        if let (Some(source), Some(cache)) = (browser.source.as_ref(), browser.query_cache.as_ref()) {
            let n = source.entries.as_slice().len();
            assert!(cache.result.rows.iter().all(|r| r.entry_index < n), "a row points past the {n} shown entries");
        }
    };

    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while browser.cached_row_count() != 3 {
        frame(&mut app, &mut browser);
        assert!(std::time::Instant::now() < deadline, "the list never filled");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Sort so the last row is the last entry: the stale-row bug would point past the new end.
    std::fs::remove_file(lib.join("snare_tight.wav")).unwrap();
    std::fs::remove_file(lib.join("zz_clap.wav")).unwrap();
    let root = dawsu_application::media_pool::resolve_location_root(&app, &browser.location).unwrap();
    browser.services.pool.as_ref().unwrap().refresh(root);
    while browser.cached_row_count() != 1 {
        frame(&mut app, &mut browser);
        assert!(std::time::Instant::now() < deadline, "the rescan never landed");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_closed_hint_stays_closed_after_a_restart() {
    let scratch = dawsu_test_support::Scratch::new("browser-hint-seen");
    let data = scratch.path("data");
    let mut app = Application::headless_persistent(data.clone());
    assert!(!app.preferences().sample_browser_hint_seen, "a first start shows the hint");
    super::entry_ui::close_hint(&mut app);
    let again = Application::headless_persistent(data);
    assert!(again.preferences().sample_browser_hint_seen, "the closed hint is saved");
}
