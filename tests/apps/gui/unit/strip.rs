#[test]
fn loading_diffs_omitted_from_matched_map_do_not_show_zero_badge() {
    use dawsu_application::{Application, DiffProjectionTab, view::snapshot_scene};
    use dawsu_test_support::Scratch;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    let scratch = Scratch::new("strip-loading-badges");
    let dir = scratch.path("mapset");
    std::fs::create_dir_all(&dir).unwrap();
    let minimal = "osu file format v14\n\n[General]\nMode: 0\nSampleSet: Normal\n\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:V\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    let insane = dir.join("Song [Insane].osu");
    let hard = dir.join("Song [Hard].osu");
    let easy = dir.join("Song [Easy].osu");
    for p in [&insane, &hard, &easy] {
        std::fs::write(p, minimal).unwrap();
    }

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(insane.clone());
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.is_busy() {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let scene = snapshot_scene(&app, true).expect("scene snapshot");
    let find_diff =
        |ver: &str| scene.difficulties.iter().find(|p| super::label(p) == ver).cloned().unwrap_or_else(|| panic!("missing {ver} in {:?}", scene.difficulties));
    let insane = find_diff("Insane");
    let hard = find_diff("Hard");
    let easy = find_diff("Easy");

    let tab = |path: &PathBuf, version: &str, matched: usize, loading: bool| DiffProjectionTab {
        file: path.file_name().unwrap().to_string_lossy().into_owned(),
        path: path.to_string_lossy().into_owned(),
        version: version.into(),
        matched,
        empty: 0,
        orphaned: 0,
        rule_count: 0,
        is_active: version == "Insane",
        has_volume_envelope: false,
        loading,
    };
    let tabs = vec![tab(&insane, "Insane", 4, false), tab(&hard, "Hard", 0, true), tab(&easy, "Easy", 0, false)];
    let matched = super::matched_counts(&tabs);
    assert_eq!(matched.get(&insane), Some(&4));
    assert_eq!(matched.get(&hard), None, "loading diff must be omitted from matched map");
    assert_eq!(matched.get(&easy), Some(&0), "settled diff with 0 matches stays in matched map");

    let ctx = super::egui::Context::default();
    crate::theme::apply(&ctx);
    let raw = super::egui::RawInput {
        screen_rect: Some(super::egui::Rect::from_min_size(super::egui::Pos2::ZERO, super::egui::vec2(1200.0, 64.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        super::show(ui, &scene, false, true, &matched);
    });
    out.textures_delta.clear();

    fn collect_texts(shape: &super::egui::Shape, out: &mut Vec<String>) {
        match shape {
            super::egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            super::egui::Shape::Vec(list) => {
                for s in list {
                    collect_texts(s, out);
                }
            }
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_texts(&clipped.shape, &mut texts);
    }
    assert!(texts.iter().any(|t| t == "Insane (4)"), "expected 'Insane (4)' in {texts:?}");
    assert!(texts.iter().any(|t| t == "Hard"), "expected 'Hard' without count in {texts:?}");
    assert!(!texts.iter().any(|t| t == "Hard (0)"), "loading diff must not show '(0)' in {texts:?}");
    assert!(texts.iter().any(|t| t == "Easy (0)"), "settled zero-match diff shows '(0)' in {texts:?}");
    // A tab is named by the difficulty, or by the file without one.
    assert_eq!(super::label(std::path::Path::new("E:/S/Plini - Pan (Stravez0r) [Dignity].osu")), "Dignity");
    assert_eq!(super::label(std::path::Path::new("E:/S/odd.osu")), "odd");
}
