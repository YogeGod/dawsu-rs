use super::*;
use dawsu_application::sample_checks::encode_pcm16_wav;
use dawsu_test_support::Scratch;
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::{Duration, Instant};

type State = (Application, SampleEditorUiState);
const LEADING: &str = "Remove leading silence (-60 dB)";

fn editor_harness(scratch: &Scratch, samples: &[f32]) -> Harness<'static, State> {
    let wav = scratch.path("sample.wav");
    std::fs::write(&wav, encode_pcm16_wav(samples, 44_100, 1).unwrap()).unwrap();
    let mut app = Application::headless();
    app.open_sample_editor_for_file(&wav).unwrap();
    let mut harness =
        Harness::builder().with_size(egui::vec2(1060.0, 760.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().with_accessibility_check(false).build_ui_state(
            |ui, (app, ui_state): &mut State| {
                app.poll();
                show(ui, app, ui_state);
            },
            (app, SampleEditorUiState { tab: SampleEditorTab::FadesTrim, ..Default::default() }),
        );
    settle(&mut harness);
    harness
}

/// Steps frames until the background render is done and two more frames are drawn.
fn settle(harness: &mut Harness<'static, State>) {
    harness.step();
    let deadline = Instant::now() + Duration::from_secs(60);
    while harness.state().0.sample_editor_snapshot().is_none_or(|s| s.rendering || s.metrics.is_none()) {
        harness.step();
        assert!(Instant::now() < deadline, "the sample render did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run_steps(2);
}

fn leading_box(harness: &Harness<'static, State>) -> Option<Toggled> {
    harness.get_by_role_and_label(Role::CheckBox, LEADING).accesskit_node().toggled()
}

fn sine(frames: usize) -> Vec<f32> {
    (0..frames).map(|i| (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 44_100.0).sin() as f32 * 0.4).collect()
}

#[test]
fn toolbar_undo_and_reset_update_the_boxes_in_the_same_frame() {
    let scratch = Scratch::new("native-sample-editor-undo-frame");
    let mut harness = editor_harness(&scratch, &sine(4410));
    assert_eq!(leading_box(&harness), Some(Toggled::False));

    harness.get_by_role_and_label(Role::CheckBox, LEADING).click();
    settle(&mut harness);
    assert_eq!(leading_box(&harness), Some(Toggled::True));

    harness.get_by_role_and_label(Role::Button, "Undo").click();
    harness.step();
    assert_eq!(leading_box(&harness), Some(Toggled::False), "Undo shows the old box value in the same frame");
    harness.step();
    let causes = harness.ctx.repaint_causes();
    let _ = harness.run_ok();
    assert!(causes.iter().any(|c| c.file.contains("sample_editor")), "the Undo frame asks for a repaint of the toolbar: {causes:?}");
    assert!(!harness.get_by_role_and_label(Role::Button, "Redo").accesskit_node().is_disabled(), "Redo is enabled after the repaint");

    harness.get_by_role_and_label(Role::Button, "Redo").click();
    harness.step();
    assert_eq!(leading_box(&harness), Some(Toggled::True), "Redo shows the new box value in the same frame");
    settle(&mut harness);

    harness.get_by_role_and_label(Role::Button, "Reset").click();
    harness.step();
    assert_eq!(leading_box(&harness), Some(Toggled::False), "Reset shows the default box value in the same frame");
}

#[test]
fn nothing_to_trim_shows_for_a_fast_onset_only() {
    let scratch = Scratch::new("native-sample-editor-nothing-to-trim");
    let mut harness = editor_harness(&scratch, &sine(4410));
    assert!(harness.query_by_label(fades_trim::NOTHING_TO_TRIM).is_none(), "the box is off: no message");
    harness.get_by_role_and_label(Role::CheckBox, LEADING).click();
    settle(&mut harness);
    assert!(harness.query_by_label(fades_trim::NOTHING_TO_TRIM).is_some(), "a fast onset trims nothing: the message shows");

    let scratch = Scratch::new("native-sample-editor-trims-silence");
    let mut late = vec![0.0; 2205];
    late.extend(sine(4410));
    let mut harness = editor_harness(&scratch, &late);
    harness.get_by_role_and_label(Role::CheckBox, LEADING).click();
    settle(&mut harness);
    assert!(harness.query_by_label(fades_trim::NOTHING_TO_TRIM).is_none(), "50 ms of silence is trimmed: no message");
}

#[test]
fn ab_switch_shows_only_with_an_edit() {
    let scratch = Scratch::new("native-sample-editor-ab");
    let mut harness = editor_harness(&scratch, &sine(4410));
    let ab = |h: &Harness<'static, State>| h.query_by_label_contains("A/B:").is_some();
    assert!(!ab(&harness), "no edit: no A/B switch");

    harness.get_by_role_and_label(Role::CheckBox, LEADING).click();
    settle(&mut harness);
    assert!(ab(&harness), "an edit shows the A/B switch");
    harness.get_by_label("A/B: Edited").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("A/B: Original").is_some());

    harness.get_by_role_and_label(Role::Button, "Reset").click();
    settle(&mut harness);
    assert!(!ab(&harness), "after Reset: no A/B switch");
    assert!(!harness.state().0.sample_editor_snapshot().unwrap().ab_original, "a hidden switch plays the edited sound");
}
