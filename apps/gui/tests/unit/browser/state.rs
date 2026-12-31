#[test]
#[ignore = "private drum kit fixture on a disposable copy"]
fn garstka_browser_rows_match_their_actual_samples() {
    use crate::smoke_tests::{build_harness, open_copied_map, palette_lock, settle_jobs};
    use dawsu_foundation::digest::sha256_hex;
    let _guard = palette_lock();
    let seed = PathBuf::from(std::env::var_os("DAWSU_KIT_SEED").unwrap());
    let scratch = dawsu_test_support::Scratch::new("garstka-browser");
    let folder = scratch.path("map");
    std::fs::create_dir_all(&folder).unwrap();
    let mut map = None;
    for entry in std::fs::read_dir(seed.join("map")).unwrap() {
        let entry = entry.unwrap();
        let dst = folder.join(entry.file_name());
        std::fs::copy(entry.path(), &dst).unwrap();
        if dst.to_string_lossy().ends_with("[HS - Matt Garstka].osu") {
            map = Some(dst.canonicalize().unwrap());
        }
    }
    let map = map.unwrap();
    let key = sha256_hex(dawsu_foundation::display_path(&map).to_lowercase().as_bytes());
    let projects = scratch.path("data/projects");
    std::fs::create_dir_all(&projects).unwrap();
    std::fs::copy(seed.join("project.json"), projects.join(format!("{key}.json"))).unwrap();
    std::fs::copy(folder.join("drum-hitnormal2.wav"), folder.join("drum-hitnormal36.wav")).unwrap();
    let mut h = build_harness(&scratch);
    h.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.right_zone_tab = "media".into();
        p.sample_browser_hint_seen = true;
    });
    open_copied_map(&mut h, map);
    settle_jobs(&mut h, "kit");
    let n = h.state_mut();
    let scene = n.scene.as_ref().unwrap();
    assert!(scene.drum_rows.is_some());
    let ctx = eframe::egui::Context::default();
    assert!(n.inspector.mode.is_drums(), "the saved drum project must open in Drums mode");
    let mut browser = std::mem::take(&mut n.browser);
    assert!(browser.editor_mode.is_drums(), "Media must inherit the active drum view");
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        let place = refresh(&ctx, &mut n.app, Some(scene), &mut browser);
        if !place.scanning {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let keys = super::actions::visible_keys(&browser);
    assert_eq!(keys.len(), 28, "{keys:?}");
    let lanes = &browser.source.as_ref().unwrap().lane_rows;
    let names = super::drum_display_names(Some(scene), &browser, lanes);
    let mut audio = std::collections::BTreeSet::new();
    for line in std::fs::read_to_string(seed.join("kit.csv")).unwrap().lines().skip(1) {
        let cols = line.split(',').collect::<Vec<_>>();
        let name = cols[2];
        assert!(keys.iter().any(|k| k == name));
        assert_eq!(names[name], cols[0]);
        let wave = std::fs::read(folder.join(name)).unwrap();
        assert_eq!(sha256_hex(&wave), cols[3]);
        let row = scene.drum_rows.as_ref().unwrap().iter().find(|r| r.row == Some(lanes[name])).unwrap();
        assert_eq!(row.midi_note, Some(cols[1].parse().unwrap()));
        let id = &n.app.document().unwrap().composer.lanes[lanes[name]];
        let clip = n.app.lane_clip(id).unwrap();
        assert_eq!(clip.samples.len() * 2, wave.len() - 44);
        assert!(
            wave[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .zip(clip.samples.iter())
                .all(|(pair, sample)| { (i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768. - sample).abs() < 0.00004 }),
            "{name} must audition the named WAV"
        );
        let pcm: Vec<_> = clip.samples.iter().flat_map(|x| x.to_le_bytes()).collect();
        assert!(clip.samples.iter().any(|s| s.abs() > 0.001) && audio.insert(sha256_hex(&pcm)), "{name}");
    }
    browser.query.search = "Ride Bow".into();
    refresh(&ctx, &mut n.app, Some(scene), &mut browser);
    let list = std::fs::read_to_string(seed.join("kit.csv")).unwrap();
    let expected: Vec<_> = list.lines().skip(1).map(|row| row.split(',').nth(2).unwrap()).collect();
    let ride = list.lines().find(|line| line.starts_with("Ride Bow,")).unwrap().split(',').nth(2).unwrap();
    assert_eq!(super::actions::visible_keys(&browser), [ride]);
    assert_eq!(keys, expected, "kit list must follow the drum map");
    browser.query.search.clear();
    browser.all_mapset_files = true;
    refresh(&ctx, &mut n.app, Some(scene), &mut browser);
    assert!(super::actions::visible_keys(&browser).iter().any(|k| k == "drum-hitnormal36.wav"));
}
