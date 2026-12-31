use super::*;

/// Tauri's preview-skin test: one saved pick, Argon when nothing is saved.
#[test]
fn the_pick_is_argon_unless_one_is_kept() {
    assert_eq!(pick_of(None), "argon");
    assert_eq!(pick_of(Some("  ".into())), "argon");
    assert_eq!(pick_of(Some("classic\n".into())), "classic");
    assert_eq!(pick_of(Some("dir:C:/Skins/Mine".into())), "dir:C:/Skins/Mine");
}

/// A scratch osu! skin folder: a red combo colour and a 2x2 hit circle.
fn scratch_skin(scratch: &dawsu_test_support::Scratch) -> String {
    let dir = scratch.path("skin");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("skin.ini"), "[General]\nName: Test\n\n[Colours]\nCombo1: 255,0,0\n").unwrap();
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 255, 255, 255])).save(dir.join("hitcircle.png")).unwrap();
    format!("dir:{}", dir.display())
}

fn texts(output: &egui::FullOutput) -> Vec<String> {
    output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect()
}

/// While the skin folders are still being listed, a built-in pick is not shown as
/// "Custom skin", and Argon (nothing to read) shows no loading line.
#[test]
fn the_skin_row_waits_for_the_list_without_calling_argon_custom() {
    let scratch = dawsu_test_support::Scratch::new("native-skin-listing");
    let app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
    let ctx = egui::Context::default();
    let mut skin = Skin { id: Some("argon".into()), ..Skin::default() };
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let _ = skin.picker(ui, &app);
    });
    output.textures_delta.clear();
    let shown = texts(&output);
    assert!(shown.iter().any(|t| t == "Finding skins…"), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "Custom skin" || t == "Loading skin…"), "{shown:?}");
}

/// R-UX-UITHREAD-2 (M4): choosing a skin never reads or decodes it in the frame. The frame
/// shows 'Loading skin…'; a worker loads it and a later frame uses its sprites.
#[test]
fn a_picked_skin_loads_on_a_worker_and_says_loading() {
    let scratch = dawsu_test_support::Scratch::new("native-skin-worker");
    let id = scratch_skin(&scratch);
    let app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
    let ctx = egui::Context::default();
    let mut skin = Skin { id: Some(id), ..Skin::default() };
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let _ = skin.picker(ui, &app);
    });
    output.textures_delta.clear();
    assert!(texts(&output).iter().any(|t| t == "Loading skin…"), "no loading line: {:?}", texts(&output));
    assert!(skin.textures.is_none(), "the skin must not load in the frame that picked it");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while skin.ready(&ctx).is_none() {
        assert!(std::time::Instant::now() < deadline, "the worker never delivered the skin (error: {:?})", skin.error);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let textures = skin.ready(&ctx).unwrap();
    assert_eq!(textures.hitcircle.as_ref().map(|s| s.size), Some(egui::vec2(2.0, 2.0)));
    assert_eq!(skin.combo_colour(&ctx, 0).as_deref(), Some("#ff0000"));
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let _ = skin.picker(ui, &app);
    });
    output.textures_delta.clear();
    assert!(!texts(&output).iter().any(|t| t == "Loading skin…"));
}
