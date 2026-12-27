use super::*;
use std::time::Duration;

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

/// The sample browser on a library folder with these samples.
fn browser_on_library(scratch_name: &str, samples: [&str; 3]) -> (dawsu_test_support::Scratch, Application, Browser) {
    let scratch = dawsu_test_support::Scratch::new(scratch_name);
    let lib = scratch.path("library");
    std::fs::create_dir_all(&lib).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    for name in samples {
        std::fs::write(lib.join(name), wav).unwrap();
    }
    let mut app = Application::with_data_root(scratch.path("data"));
    app.update_preferences(|p| p.hitsound_library = Some(lib));
    (scratch, app, Browser { location: MediaLocation::HitsoundLibrary, ..Default::default() })
}

/// One frame of the browser in a 400 x 500 window.
fn draw(ctx: &egui::Context, app: &mut Application, browser: &mut Browser) {
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 500.0));
    let input = egui::RawInput { screen_rect: Some(window), ..Default::default() };
    ctx.run_ui(input, |ui| show(ui, app, None, browser)).textures_delta.clear();
}

#[test]
fn query_cache_reuses_sorted_rows_across_repeated_frames_and_invalidates_on_change() {
    let (_scratch, mut app, mut browser) = browser_on_library("browser-query-cache", ["kick.wav", "snare_tight.wav", "clap.wav"]);
    let ctx = egui::Context::default();
    let mut frame = |browser: &mut Browser| draw(&ctx, &mut app, browser);

    // Wait for initial background scan to land.
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        frame(&mut browser);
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
    frame(&mut browser);
    let rebuilds_after_scan = browser.cache_rebuilds;
    for _ in 0..5 {
        frame(&mut browser);
    }
    assert_eq!(browser.cache_rebuilds, rebuilds_after_scan, "repeated unchanged frames must reuse memoized MediaQueryResult without re-sorting");

    browser.query.search = "*snare*".into();
    frame(&mut browser);
    assert_eq!(browser.cache_rebuilds, rebuilds_after_scan + 1);
    assert_eq!(browser.cached_row_count(), 1);
}

#[test]
fn facets_and_query_run_on_workers_and_the_list_keeps_its_rows_meanwhile() {
    let (_scratch, mut app, mut browser) = browser_on_library("browser-query-workers", ["kick.wav", "snare_tight.wav", "clap.wav"]);
    browser.jobs.no_wait = true;
    let ctx = egui::Context::default();
    let mut frame = |browser: &mut Browser| draw(&ctx, &mut app, browser);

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
    let (scratch, mut app, mut browser) = browser_on_library("browser-smaller-rescan", ["kick.wav", "snare_tight.wav", "zz_clap.wav"]);
    browser.jobs.no_wait = true;
    let ctx = egui::Context::default();
    // Every drawn frame: each shown row points at an entry of the shown source.
    let frame = |app: &mut Application, browser: &mut Browser| {
        draw(&ctx, app, browser);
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
    std::fs::remove_file(scratch.path("library/snare_tight.wav")).unwrap();
    std::fs::remove_file(scratch.path("library/zz_clap.wav")).unwrap();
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

/// Draws until the library's rows and the tags file are in, then leaves the workers unawaited.
fn settle(ctx: &egui::Context, app: &mut Application, browser: &mut Browser, rows: usize) {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while browser.cached_row_count() != rows
        || browser.services.tags.as_ref().is_none_or(|t| t.state() != dawsu_application::sample_tags::TagsState::Ready)
        || browser.jobs.busy()
    {
        draw(ctx, app, browser);
        assert!(std::time::Instant::now() < deadline, "the list never filled");
        std::thread::sleep(Duration::from_millis(5));
    }
    draw(ctx, app, browser);
    browser.jobs.no_wait = true;
}

fn event(app: &mut Application, browser: &mut Browser, ev: TableEvent) {
    let root = dawsu_application::media_pool::resolve_location_root(app, &browser.location).unwrap();
    actions::handle_table_event(app, None, browser, Some(&root), "", ev);
}

#[test]
fn rows_of_the_last_search_do_nothing_until_the_new_ones_are_in() {
    let (scratch, mut app, mut browser) = browser_on_library("browser-stale-rows", ["kick.wav", "snare_tight.wav", "whistle.wav"]);
    let ctx = egui::Context::default();
    settle(&ctx, &mut app, &mut browser, 3);
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    for (search, want) in [("kick", "kick.wav"), ("snare", "snare_tight.wav"), ("whistle", "whistle.wav"), ("kick", "kick.wav")] {
        browser.query.search = search.into();
        let held = browser.selected_keys.clone();
        for ev in [TableEvent::Pick { idx: 0, ctrl: false, shift: false }, TableEvent::MoveFocus(0), TableEvent::Assign(0), TableEvent::DeleteMapset(0)] {
            event(&mut app, &mut browser, ev);
            assert_eq!(browser.selected_keys, held, "{search}: an old row was picked");
        }
        loop {
            draw(&ctx, &mut app, &mut browser);
            event(&mut app, &mut browser, TableEvent::Pick { idx: 0, ctrl: false, shift: false });
            assert!(browser.selected_key.as_deref().is_none_or(|k| k == want), "{search}: picked {:?}", browser.selected_key);
            if browser.selected_key.is_some() {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "the new rows never came");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    // A rescan that began before the search changed brings rows of the old search.
    browser.query.search.clear();
    while browser.cached_row_count() != 3 || browser.jobs.busy() {
        draw(&ctx, &mut app, &mut browser);
        std::thread::sleep(Duration::from_millis(1));
    }
    std::fs::remove_file(scratch.path("library/kick.wav")).unwrap();
    let root = scratch.path("library");
    browser.services.pool.as_ref().unwrap().refresh(root);
    for i in 0.. {
        browser.query.search = if i % 2 == 0 { "snare".into() } else { "whistle".into() };
        draw(&ctx, &mut app, &mut browser);
        event(&mut app, &mut browser, TableEvent::Pick { idx: 0, ctrl: false, shift: false });
        assert!(browser.selected_key.as_ref().is_none_or(|k| k.contains(&browser.query.search)), "{} gave {:?}", browser.query.search, browser.selected_key);
        if browser.source.as_ref().unwrap().entries.as_slice().len() == 2 && i > 20 {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "the rescan never landed");
        std::thread::sleep(Duration::from_millis(1));
    }

    // The library folder changed under the shown rows: the same name there is another file.
    let other = scratch.path("other");
    std::fs::create_dir_all(&other).unwrap();
    while browser.cached_row_count() != 1 || browser.jobs.busy() {
        draw(&ctx, &mut app, &mut browser);
        std::thread::sleep(Duration::from_millis(1));
    }
    browser.selected_key = None;
    browser.selected_keys.clear();
    app.update_preferences(|p| p.hitsound_library = Some(other));
    event(&mut app, &mut browser, TableEvent::Pick { idx: 0, ctrl: false, shift: false });
    assert!(browser.selected_key.is_none(), "a row of the old folder was picked");
}

#[test]
fn explicitly_sorting_by_name_takes_precedence_over_a_search_match() {
    use dawsu_application::media_pool_query::SortColumn;
    let (_scratch, mut app, mut browser) = browser_on_library("browser-sort-order", ["a_kick.wav", "kick.wav", "kick2.wav"]);
    let ctx = egui::Context::default();
    settle(&ctx, &mut app, &mut browser, 3);
    browser.jobs.no_wait = false;
    browser.query.search = "kick".into();
    for (sort, first) in [(false, "kick.wav"), (true, "kick2.wav"), (true, "a_kick.wav")] {
        if sort {
            browser.query.toggle_sort(SortColumn::Name);
        }
        draw(&ctx, &mut app, &mut browser);
        event(&mut app, &mut browser, TableEvent::Pick { idx: 0, ctrl: false, shift: false });
        assert_eq!(browser.selected_key.as_deref(), Some(first));
    }
}

#[test]
fn a_new_search_drops_the_old_pick_and_its_sound_but_keeps_a_multi_selection() {
    let (_scratch, mut app, mut browser) = browser_on_library("browser-new-search", ["kick.wav", "kick_whistle.wav", "snare.wav"]);
    app.update_preferences(|p| p.media_auto_play = true);
    let ctx = egui::Context::default();
    settle(&ctx, &mut app, &mut browser, 3);
    browser.jobs.no_wait = false;
    event(&mut app, &mut browser, TableEvent::Pick { idx: 1, ctrl: false, shift: false });
    assert_eq!(browser.selected_key.as_deref(), Some("kick_whistle.wav"));
    assert!(app.media_preview_snapshot().is_some_and(|s| s.loading || s.playing));

    // The whistle is in the new result too, lower down: Add must not still mean it.
    browser.query.search = "kick".into();
    draw(&ctx, &mut app, &mut browser);
    assert_eq!(browser.cached_row_count(), 2);
    assert_eq!((browser.selected_key.as_deref(), browser.selected_keys.len()), (None, 0), "the pick of the last search is gone");
    assert!(app.media_preview_snapshot().is_none_or(|s| !s.loading && !s.playing), "its sound stops");

    // A redraw, a favorite or a new sort is no new search.
    event(&mut app, &mut browser, TableEvent::Pick { idx: 1, ctrl: false, shift: false });
    browser.query.sort_direction = dawsu_application::media_pool_query::SortDirection::Desc;
    draw(&ctx, &mut app, &mut browser);
    assert_eq!(browser.selected_key.as_deref(), Some("kick_whistle.wav"));

    // Files collected with Ctrl stay, and nothing plays by itself when they show again.
    event(&mut app, &mut browser, TableEvent::Pick { idx: 1, ctrl: true, shift: false });
    assert_eq!(browser.selected_keys.len(), 2);
    browser.query.search = "snare".into();
    draw(&ctx, &mut app, &mut browser);
    assert_eq!((browser.selected_key.as_deref(), browser.visible_picks), (None, 0));
    browser.query.search.clear();
    draw(&ctx, &mut app, &mut browser);
    assert_eq!((browser.selected_keys.len(), browser.visible_picks), (2, 2));
    assert!(app.media_preview_snapshot().is_none_or(|s| !s.playing));
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while app.media_preview_snapshot().is_some_and(|s| s.loading) {
        app.poll();
        assert!(std::time::Instant::now() < deadline);
    }
    assert!(app.media_preview_snapshot().is_none_or(|s| !s.playing), "typing never starts a sound");

    // No match: nothing to add.
    browser.query.search = "no such file".into();
    draw(&ctx, &mut app, &mut browser);
    assert_eq!(browser.cached_row_count(), 0);
    event(&mut app, &mut browser, TableEvent::Pick { idx: 0, ctrl: false, shift: false });
    assert!(browser.selected_key.is_none());
}
