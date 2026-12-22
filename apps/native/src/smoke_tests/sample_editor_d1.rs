//! Headless `egui_kittest` journey for Sample Editor Phase D1:
//! Inspector `Sample & Routing › Edit sample…` -> keyboard isolation (`Space` / `Ctrl+Z`) ->
//! recipe edit -> `Bounce & Replace lane` -> main timeline `Ctrl+Z` Undo.

use super::*;
use dawsu_application::sample_editor::SampleEditRecipe;

#[test]
fn sample_editor_d1_opens_from_inspector_isolates_keys_bounces_and_undoes() {
    let _g = palette_lock();
    let scratch = Scratch::new("smoke-sample-editor-d1");
    let (map, _) = copy_synthetic_multi_diff(&scratch);
    // Write a real custom normal-hitclap.wav so a playable mapset WAV lane is guaranteed present.
    let wav = dawsu_application::sample_checks::encode_pcm16_wav(&vec![0.4; 4410], 44_100, 1).unwrap();
    fs::write(map.parent().unwrap().join("normal-hitclap.wav"), &wav).unwrap();

    let mut harness = build_harness_with_size(&scratch, egui::vec2(1440.0, 900.0));
    harness.state_mut().app.request_open(map);
    harness.state_mut().start.home = false;
    settle_jobs(&mut harness, "open synthetic map");
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.run_steps(4);

    let playable_row = harness.state().lanes.rows.iter().find(|r| r.can_replace).map(|r| r.scene_row).expect("visible replaceable lane in synthetic map");
    harness.state_mut().app.set_active_lane(playable_row);
    harness.run_steps(3);

    let original_lane = harness.state().app.document().unwrap().composer.lanes[playable_row].clone();

    // 1. Expand `Sample & Routing` in Left Inspector and click `Edit sample…`.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Sample & Routing").click();
    harness.run_steps(2);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Edit sample…").click();
    settle_jobs(&mut harness, "initial sample editor render");
    harness.run_steps(4);

    assert!(harness.state().app.sample_editor_is_open(), "Sample Editor window should open from Inspector");
    assert!(harness.query_by_label("Bounce & Replace lane").is_some(), "Bounce & Replace lane button should render");
    // The editor's own render is not one of the jobs `settle_jobs` waits for.
    for _ in 0..500 {
        if harness.query_by_label("osu! RC: OK").is_some() || harness.query_by_label("Trim & Cleanup").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        harness.run_steps(1);
    }
    assert!(harness.query_by_label("osu! RC: OK").is_some() || harness.query_by_label("Trim & Cleanup").is_some());

    // 2. Keyboard isolation (#308):
    // - Before clicking Play in Sample Editor, Space must still start main beatmap playback.
    harness.state_mut().app.set_simulated_playing_for_tests(Some(false));
    assert!(!harness.state().app.is_playing(), "main beatmap transport starts stopped");
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);
    assert!(harness.state().app.is_playing(), "Space must still play main beatmap before Play is clicked in Sample Editor");
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);
    assert!(!harness.state().app.is_playing());

    // - Clicking Play inside Sample Editor arms Space for Sample Editor (does not start main beatmap playback).
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Play").click();
    harness.run_steps(2);
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);
    assert!(!harness.state().app.is_playing(), "Space after clicking Play in Sample Editor must not toggle main beatmap transport");

    // - Clicking outside Sample Editor disarms it so Space returns to main beatmap playback.
    let outside = egui::pos2(12.0, 12.0);
    harness.input_mut().events.push(egui::Event::PointerMoved(outside));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: outside,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(1);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: outside,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(1);
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);
    assert!(harness.state().app.is_playing(), "clicking outside Sample Editor must return Space to main beatmap playback");
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);
    assert!(!harness.state().app.is_playing());

    // Keep the same editor session through a dock, resize, retarget and detach.
    harness.get_by_label("Dock sample editor").click();
    harness.run_steps(4);
    harness.set_size(egui::vec2(1024., 720.));
    harness.run_steps(3);
    assert!(harness.get_by_label("Float sample editor").rect().top() > 200.);
    let other = scratch.path("other.wav");
    fs::write(&other, wav).unwrap();
    harness.state_mut().app.open_sample_editor_for_file(&other).unwrap();
    settle_jobs(&mut harness, "retarget dock");
    assert!(harness.state().app.sample_editor_snapshot().unwrap().target_label.contains("other"));
    harness.get_by_label("Close sample editor").click();
    harness.run_steps(2);
    assert!(!harness.state().app.sample_editor_is_open());
    harness.set_size(egui::vec2(1440., 900.));
    harness.state_mut().app.open_sample_editor_for_lane(playable_row).unwrap();
    settle_jobs(&mut harness, "reopen dock");
    harness.get_by_label("Float sample editor").click();
    harness.run_steps(3);
    harness.get_by_label("Dock sample editor").click();
    harness.run_steps(3);
    assert_eq!(harness.state().app.sample_editor_target_lane(), Some(&original_lane));

    // Edit recipe and verify Ctrl+Z undoes the recipe inside Sample Editor.
    harness.state_mut().app.sample_editor_set_recipe(SampleEditRecipe { gain_db: 4.0, fade_out_ms: 15.0, ..Default::default() }, true);
    settle_jobs(&mut harness, "recipe edit render");
    harness.run_steps(2);
    assert!((harness.state().app.sample_editor_snapshot().unwrap().recipe.gain_db - 4.0).abs() < 1e-4);

    harness.state_mut().sample_editor_ui.has_focus_or_hover = true;
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    settle_jobs(&mut harness, "recipe undo render");
    harness.run_steps(2);
    assert!(
        harness.state().app.sample_editor_snapshot().unwrap().recipe.gain_db.abs() < 1e-4,
        "Ctrl+Z inside Sample Editor should undo internal sample recipe"
    );

    // 3. Apply a trim/gain edit and click `Bounce & Replace lane`.
    harness.state_mut().app.sample_editor_set_recipe(SampleEditRecipe { gain_db: 3.0, trim_start_ms: 5.0, ..Default::default() }, true);
    settle_jobs(&mut harness, "pre-bounce render");
    harness.run_steps(2);

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Bounce & Replace lane").click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "Bounce & Replace lane failed: {:?}", harness.state().app.error());
    let active_after = harness.state().app.active_lane();
    let replaced_lane = harness.state().app.document().unwrap().composer.lanes[active_after].clone();
    assert_ne!(replaced_lane, original_lane, "Bounce & Replace lane should swap in staged replacement lane");

    // 4. Close Sample Editor via Escape and verify main timeline Ctrl+Z reverts the bounce in one step.
    harness.state_mut().sample_editor_ui.has_focus_or_hover = true;
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().app.sample_editor_is_open(), "Escape should close Sample Editor");

    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run_steps(3);
    let doc = harness.state().app.document().unwrap();
    assert!(doc.composer.lanes.contains(&original_lane), "main timeline Ctrl+Z should restore original lane");
}
