//! Headless `egui_kittest` journey for Sample Editor Phases D2 & D3:
//! Tabs (`Pitch & Tone`, `Dynamics`, `Layer B`) -> pitch/EQ/compressor + live GR ->
//! Layer B WAV load + offset -> `Bounce & Replace lane` -> main timeline `Ctrl+Z` Undo.

use super::*;
use dawsu_application::sample_editor::{LayerBRecipe, SampleEditRecipe};

fn wait_sample_editor_render(harness: &mut Harness<'_, Native>, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut idle = 0u32;
    loop {
        harness.step();
        let ready = !harness.state().app.has_active_background_jobs()
            && harness.state().app.sample_editor_snapshot().is_some_and(|s| !s.rendering && s.metrics.is_some());
        if ready {
            idle += 1;
            if idle >= 2 {
                return;
            }
        } else {
            idle = 0;
        }
        assert!(Instant::now() < deadline, "{what}: timed out waiting for Sample Editor render");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn sample_editor_d2_d3_tabs_dynamics_layer_b_bounce_and_undo() {
    let _g = palette_lock();
    let scratch = Scratch::new("smoke-sample-editor-d2-d3");
    let (map, _) = copy_synthetic_multi_diff(&scratch);
    let sine = |freq: f32, sr: u32, frames: usize, amp: f32| -> Vec<f32> {
        (0..frames).map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / sr as f32).sin() * amp).collect()
    };
    let wav_a = dawsu_application::sample_checks::encode_pcm16_wav(&sine(440.0, 44_100, 4410, 0.45), 44_100, 1).unwrap();
    fs::write(map.parent().unwrap().join("normal-hitclap.wav"), wav_a).unwrap();
    let layer_b_path = scratch.path("layer_b_accent.wav");
    let wav_b = dawsu_application::sample_checks::encode_pcm16_wav(&sine(880.0, 48_000, 4800, 0.35), 48_000, 1).unwrap();
    fs::write(&layer_b_path, wav_b).unwrap();

    let mut harness = build_harness_with_size(&scratch, egui::vec2(1440.0, 900.0));
    harness.state_mut().app.request_open(map);
    harness.state_mut().start.home = false;
    settle_jobs(&mut harness, "open synthetic map");
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.run_steps(4);

    let playable_row = harness.state().lanes.rows.iter().find(|r| r.can_replace).map(|r| r.scene_row).expect("visible replaceable lane");
    harness.state_mut().app.set_active_lane(playable_row);
    harness.run_steps(3);
    let original_lane = harness.state().app.document().unwrap().composer.lanes[playable_row].clone();

    // Open Sample Editor from Inspector.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Sample & Routing").click();
    harness.run_steps(2);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Edit sample…").click();
    wait_sample_editor_render(&mut harness, "initial sample editor render");
    harness.run_steps(2);

    // 1. Switch to Pitch & Tone tab and verify controls render.
    harness.get_by_label("Pitch & Tone").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Pitch & Stretch").is_some(), "Pitch & Stretch group should render");
    assert!(harness.query_by_label("Filters & 3-Band EQ").is_some(), "Filters & 3-Band EQ group should render");

    // 2. Switch to Dynamics tab and verify Transient Punch + Compressor controls render.
    harness.get_by_label("Dynamics").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Transient Punch").is_some(), "Transient Punch group should render");
    assert!(harness.query_by_label("Compressor").is_some(), "Compressor group should render");

    // 3. Switch to Layer B tab, load Layer B WAV, apply D2 + D3 recipe, verify GR + waveform + bounce.
    harness.get_by_label("Layer B").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Layer B Source").is_some(), "Layer B Source group should render");

    harness.state_mut().app.sample_editor_load_layer_b_file(&layer_b_path).unwrap();
    wait_sample_editor_render(&mut harness, "Layer B load render");
    harness.state_mut().app.sample_editor_set_recipe(
        SampleEditRecipe {
            pitch_semitones: 3.0,
            eq_mid_db: 3.0,
            comp_enabled: true,
            comp_threshold_db: -24.0,
            comp_ratio: 6.0,
            comp_attack_ms: 1.0,
            layer_b: LayerBRecipe { offset_ms: 20.0, ..Default::default() },
            ..Default::default()
        },
        true,
    );
    wait_sample_editor_render(&mut harness, "D2+D3 render");
    harness.run_steps(2);

    let snap = harness.state().app.sample_editor_snapshot().unwrap();
    assert!(snap.metrics.unwrap().comp_peak_gr_db > 1.0, "expected positive GR meter reading");
    assert!(!snap.layer_b_waveform.columns.is_empty(), "expected Layer B waveform overlay");
    assert!(harness.query_by_label("Layer B ●").is_some(), "Layer B tab should show active indicator");

    // 4. Bounce & Replace lane, close with Escape, and verify 1-step Undo restores original lane.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Bounce & Replace lane").click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "Bounce failed: {:?}", harness.state().app.error());
    let active_after = harness.state().app.active_lane();
    assert_ne!(harness.state().app.document().unwrap().composer.lanes[active_after], original_lane);

    harness.state_mut().sample_editor_ui.has_focus_or_hover = true;
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run_steps(3);
    assert!(harness.state().app.document().unwrap().composer.lanes.contains(&original_lane));
}
