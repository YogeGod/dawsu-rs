use super::*;

fn write_wav(path: &Path, rate: u32, channels: u16, frames: usize) {
    let samples = vec![0.25f32; frames * usize::from(channels)];
    let bytes = crate::sample_checks::encode_pcm16_wav(&samples, rate, usize::from(channels)).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn path_containment_and_flac_import_gate_enforce_safety() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-safety");
    let lib = scratch.path("lib");
    let outside = scratch.path("outside");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    write_wav(&lib.join("ok.wav"), 44_100, 1, 441);
    write_wav(&outside.join("secret.wav"), 44_100, 1, 441);
    std::fs::write(lib.join("loop.flac"), b"fLaC").unwrap();

    assert!(resolve_media_path(&lib, "ok.wav").is_ok());
    assert!(resolve_media_path(&lib, "loop.flac").is_ok());
    assert!(resolve_media_path(&lib, "../outside/secret.wav").is_err());
    assert!(resolve_media_path(&lib, "").is_err());

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.update_preferences(|p| p.hitsound_library = Some(lib.clone()));
    assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "ok.wav").is_ok());
    // FLAC resolves; the import converts it to WAV (P2-04 S6).
    assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "loop.flac").is_ok());
    assert!(
        resolve_importable_sample(&app, &MediaLocation::Custom { path: outside.clone() }, "secret.wav").is_err(),
        "unconfigured custom folder must be rejected"
    );
}

#[test]
fn probes_and_indexes_real_ogg_vorbis_with_lossy_bit_depth_none() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-ogg");
    let lib = scratch.path("lib");
    let cache_dir = scratch.path("cache");
    std::fs::create_dir_all(&lib).unwrap();
    let stereo: Vec<f32> = (0..(44_100 / 2) * 2).map(|i| (i as f32 * 0.03).sin() * 0.4).collect();
    let ogg_bytes = crate::bounce_plan::encode_vorbis_ogg(&stereo, 44_100).unwrap();
    std::fs::write(lib.join("snare_room.ogg"), ogg_bytes).unwrap();

    let idx = MediaPoolIndex::scan_with_cache(&lib, &cache_dir, 100, None).unwrap();
    let entry = idx.entry("snare_room.ogg").expect("ogg should be indexed");
    assert_eq!(entry.codec, AudioCodec::Ogg);
    assert_eq!(entry.sample_rate, 44_100);
    assert_eq!(entry.channels, 2);
    assert_eq!(entry.bit_depth, None);
    assert!((entry.duration_ms - 500.0).abs() < 40.0, "expected ~500 ms OGG duration, got {}", entry.duration_ms);
}

#[test]
fn installed_sample_packs_auto_default_hitsound_library_and_resolve_audio() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-installed-packs-default");
    let app_dir = scratch.path("app");
    let hitsounds = app_dir.join("Sample Packs").join("Hitsounds");
    let drums = app_dir.join("Sample Packs").join("Drums");
    std::fs::create_dir_all(&hitsounds).unwrap();
    std::fs::create_dir_all(&drums).unwrap();
    write_wav(&hitsounds.join("kick.wav"), 44_100, 1, 441);
    write_wav(&drums.join("snare.wav"), 44_100, 1, 441);

    let discovered = discover_installed_sample_packs_in(std::slice::from_ref(&app_dir));
    assert_eq!(discovered.audio_root, Some(app_dir.join("Sample Packs")));
    assert_eq!(discovered.hitsounds_dir, Some(hitsounds.clone()));
    assert_eq!(discovered.drums_dir, Some(drums.clone()));
    assert_eq!(discovered.drum_maps_dir, None);

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.update_preferences(|p| apply_installed_sample_packs_in(p, std::slice::from_ref(&app_dir)));
    assert_eq!(app.preferences().hitsound_library, Some(app_dir.join("Sample Packs")));
    assert!(app.preferences().custom_media_folders.is_empty());

    assert_eq!(resolve_location_root(&app, &MediaLocation::HitsoundLibrary).unwrap(), app_dir.join("Sample Packs"));
    assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "Hitsounds/kick.wav").is_ok());
    assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "Drums/snare.wav").is_ok());
    assert_eq!(resolve_library_or_custom_location(&app, &app_dir.join("Sample Packs")).unwrap(), MediaLocation::HitsoundLibrary);

    // Re-applying after preferences already point at Sample Packs must not duplicate folders.
    app.update_preferences(|p| apply_installed_sample_packs_in(p, std::slice::from_ref(&app_dir)));
    assert!(app.preferences().custom_media_folders.is_empty());
}

#[test]
fn installed_sample_packs_append_custom_folders_without_overwriting_existing_library() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-installed-packs-existing");
    let app_dir = scratch.path("app");
    let hitsounds = app_dir.join("Sample Packs").join("Hitsounds");
    let drums = app_dir.join("Sample Packs").join("Drums");
    let user_lib = scratch.path("user-lib");
    std::fs::create_dir_all(&hitsounds).unwrap();
    std::fs::create_dir_all(&drums).unwrap();
    std::fs::create_dir_all(&user_lib).unwrap();
    write_wav(&hitsounds.join("clap.wav"), 44_100, 1, 441);
    write_wav(&drums.join("tom.wav"), 44_100, 1, 441);

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.update_preferences(|p| {
        p.hitsound_library = Some(user_lib.clone());
        apply_installed_sample_packs_in(p, std::slice::from_ref(&app_dir));
        apply_installed_sample_packs_in(p, std::slice::from_ref(&app_dir)); // idempotent deduplication
    });

    assert_eq!(app.preferences().hitsound_library, Some(user_lib));
    assert_eq!(app.preferences().custom_media_folders, vec![hitsounds.clone(), drums.clone()]);
    assert!(resolve_importable_sample(&app, &MediaLocation::Custom { path: hitsounds.clone() }, "clap.wav").is_ok());
    assert!(resolve_importable_sample(&app, &MediaLocation::Custom { path: drums.clone() }, "tom.wav").is_ok());
    assert_eq!(resolve_library_or_custom_location(&app, &hitsounds).unwrap(), MediaLocation::Custom { path: hitsounds });
    assert_eq!(resolve_library_or_custom_location(&app, &drums).unwrap(), MediaLocation::Custom { path: drums });
}

#[test]
fn missing_sample_packs_leaves_hitsound_library_none() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-no-packs");
    let app_dir = scratch.path("app");
    std::fs::create_dir_all(&app_dir).unwrap();
    assert_eq!(discover_installed_sample_packs_in(std::slice::from_ref(&app_dir)), InstalledSamplePacks::default());

    // Only Drum Maps (no audio packs) must not set hitsound_library either.
    let maps_dir = app_dir.join("Sample Packs").join("Drum Maps");
    std::fs::create_dir_all(&maps_dir).unwrap();
    std::fs::write(maps_dir.join("kit.dawsudrum"), "{}").unwrap();
    let discovered = discover_installed_sample_packs_in(std::slice::from_ref(&app_dir));
    assert_eq!(discovered.audio_root, None);
    assert_eq!(discovered.drum_maps_dir, Some(maps_dir));

    let mut prefs = crate::Preferences::default();
    apply_installed_sample_packs_in(&mut prefs, std::slice::from_ref(&app_dir));
    assert_eq!(prefs.hitsound_library, None);
    assert!(prefs.custom_media_folders.is_empty());
}

#[test]
fn fallback_search_discovers_hitsounds_and_drums_when_exe_dir_has_no_sample_packs() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-fallback-candidates");
    let exe_dir = scratch.path("test-build-exe");
    let installed_dir = scratch.path("local-programs-dawsu");
    let data_dir = scratch.path("data-root");
    std::fs::create_dir_all(&exe_dir).unwrap();
    let hitsounds = installed_dir.join("Sample Packs").join("Hitsounds");
    let drums = installed_dir.join("Sample Packs").join("Drums");
    let maps_dir = data_dir.join("Sample Packs").join("Drum Maps");
    std::fs::create_dir_all(&hitsounds).unwrap();
    std::fs::create_dir_all(&drums).unwrap();
    std::fs::create_dir_all(&maps_dir).unwrap();
    write_wav(&hitsounds.join("kick.wav"), 44_100, 1, 441);
    write_wav(&drums.join("snare.wav"), 44_100, 1, 441);
    std::fs::write(maps_dir.join("kit.dawsudrum"), "{}").unwrap();

    let candidates = vec![exe_dir, installed_dir.clone(), data_dir];
    let discovered = discover_installed_sample_packs_in(&candidates);
    assert_eq!(discovered.audio_root, Some(installed_dir.join("Sample Packs")));
    assert_eq!(discovered.hitsounds_dir, Some(hitsounds.clone()));
    assert_eq!(discovered.drums_dir, Some(drums.clone()));
    assert_eq!(discovered.drum_maps_dir, Some(maps_dir), "drum maps found in a later candidate must merge cleanly");

    let mut prefs = crate::Preferences::default();
    apply_installed_sample_packs_in(&mut prefs, &candidates);
    assert_eq!(prefs.hitsound_library, Some(installed_dir.join("Sample Packs")));
    assert!(prefs.custom_media_folders.is_empty());

    // Candidate priority helper orders exe_dir -> per-user Programs -> Program Files -> data_root without duplicates.
    let ordered = installed_app_dir_candidates_from(
        Some(PathBuf::from(r"E:\build")),
        Some(PathBuf::from(r"C:\Users\me\AppData\Local")),
        Some(PathBuf::from(r"C:\Program Files")),
        &[PathBuf::from(r"C:\Users\me\AppData\Local\dawsu-rs"), PathBuf::from(r"E:\build")],
    );
    assert_eq!(
        ordered,
        vec![
            PathBuf::from(r"E:\build"),
            PathBuf::from(r"C:\Users\me\AppData\Local").join("Programs").join("dawsu!"),
            PathBuf::from(r"C:\Users\me\AppData\Local").join("Programs").join("dawsu"),
            PathBuf::from(r"C:\Program Files").join("dawsu!"),
            PathBuf::from(r"C:\Program Files").join("dawsu"),
            PathBuf::from(r"C:\Users\me\AppData\Local\dawsu-rs"),
        ]
    );
}

#[test]
fn sample_packs_pointer_file_redirects_discovery_and_ignores_invalid_pointers() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-pointer-redirect");
    let app_dir = scratch.path("app");
    let custom_packs = scratch.path("custom-packs");
    let hitsounds = custom_packs.join("Hitsounds");
    let drums = custom_packs.join("Drums");
    let drum_maps = custom_packs.join("Drum Maps");
    std::fs::create_dir_all(&app_dir).unwrap();
    std::fs::create_dir_all(&hitsounds).unwrap();
    std::fs::create_dir_all(&drums).unwrap();
    std::fs::create_dir_all(&drum_maps).unwrap();
    write_wav(&hitsounds.join("kick.wav"), 44_100, 1, 441);
    write_wav(&drums.join("snare.wav"), 44_100, 1, 441);
    std::fs::write(drum_maps.join("kit.dawsudrum"), "{}").unwrap();

    // Pointer file with UTF-8 BOM and CRLF redirects discovery to the custom folder.
    let pointer = app_dir.join(SAMPLE_PACKS_POINTER_FILE);
    std::fs::write(&pointer, format!("\u{feff}  {}  \r\n", custom_packs.display())).unwrap();

    assert_eq!(sample_packs_dirs_from_app_dirs(std::slice::from_ref(&app_dir)), vec![custom_packs.clone()]);
    let discovered = discover_installed_sample_packs_in(std::slice::from_ref(&app_dir));
    assert_eq!(discovered.audio_root, Some(custom_packs.clone()));
    assert_eq!(discovered.hitsounds_dir, Some(hitsounds));
    assert_eq!(discovered.drums_dir, Some(drums));
    assert_eq!(discovered.drum_maps_dir, Some(drum_maps));

    let mut prefs = crate::Preferences::default();
    apply_installed_sample_packs_in(&mut prefs, std::slice::from_ref(&app_dir));
    assert_eq!(prefs.hitsound_library, Some(custom_packs));
    assert!(prefs.custom_media_folders.is_empty());

    // Relative, missing, and oversized pointer files are ignored cleanly and fall back to <app_dir>/Sample Packs.
    let default_packs = app_dir.join("Sample Packs");
    std::fs::create_dir_all(&default_packs).unwrap();
    for bad in ["relative/packs".to_string(), scratch.path("does-not-exist").display().to_string(), "a".repeat(MAX_SAMPLE_PACKS_POINTER_BYTES + 1)] {
        std::fs::write(&pointer, bad).unwrap();
        assert_eq!(sample_packs_dirs_from_app_dirs(std::slice::from_ref(&app_dir)), vec![default_packs.clone()]);
    }

    // Pointer equal to <app_dir>/Sample Packs is deduplicated.
    std::fs::write(&pointer, format!("{}\r\n", default_packs.display())).unwrap();
    assert_eq!(sample_packs_dirs_from_app_dirs(std::slice::from_ref(&app_dir)), vec![default_packs]);
}
