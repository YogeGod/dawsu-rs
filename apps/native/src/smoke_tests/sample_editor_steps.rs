//! One notch of the wheel and one drag are one step in the Sample Editor.

use super::sample_editor_d2_d3::wait_sample_editor_render;
use super::*;
use eframe::egui::accesskit::Role;

/// The Sample Editor open on a short sound, in a window of this height.
fn opened(scratch: &Scratch, height: f32) -> Harness<'static, Native> {
    let (map, _) = copy_synthetic_multi_diff(scratch);
    let wav = scratch.path("sound.wav");
    fs::write(&wav, dawsu_application::sample_checks::encode_pcm16_wav(&vec![0.4; 4410], 44_100, 1).unwrap()).unwrap();
    let mut harness = build_harness_with_size(scratch, egui::vec2(1440.0, height));
    open_copied_map(&mut harness, map);
    harness.state_mut().app.open_sample_editor_for_file(&wav).unwrap();
    wait_sample_editor_render(&mut harness, "the first render");
    harness.run_steps(4);
    harness
}

/// One notch over `pos`, and the frames over which egui spreads it.
fn notch(harness: &mut Harness<'static, Native>, pos: egui::Pos2, lines: f32) {
    wheel(harness, pos, egui::MouseWheelUnit::Line, egui::vec2(0.0, lines), egui::Modifiers::NONE);
    harness.run_steps(10);
}

fn gain_knob(harness: &Harness<'static, Native>) -> egui::Rect {
    harness.get_by_role_and_label(Role::Slider, "Gain").rect()
}

fn gain_db(harness: &Harness<'static, Native>) -> f32 {
    harness.state().app.sample_editor_snapshot().unwrap().recipe.gain_db
}

#[test]
fn one_notch_turns_a_knob_one_step_and_one_undo_takes_it_back() {
    let _g = palette_lock();
    let scratch = Scratch::new("smoke-sample-editor-notch-knob");
    let mut harness = opened(&scratch, 900.0);
    let knob = gain_knob(&harness).center();
    notch(&mut harness, knob, 1.0);
    // 2 % of the way from -24 to +24 dB.
    assert!((gain_db(&harness) - 0.96).abs() < 1e-3, "one notch is one step: {} dB", gain_db(&harness));
    harness.state_mut().app.sample_editor_undo();
    assert_eq!(gain_db(&harness), 0.0, "one Undo takes the notch back");
}

#[test]
fn one_notch_zooms_the_waveform_one_step() {
    let _g = palette_lock();
    let scratch = Scratch::new("smoke-sample-editor-notch-waveform");
    let mut harness = opened(&scratch, 900.0);
    // This low tab leaves the whole waveform in view, right below its header.
    harness.state_mut().sample_editor_ui.tab = crate::sample_editor::SampleEditorTab::FadesTrim;
    harness.run_steps(4);
    let header = harness.get_by_label("Waveform").rect();
    notch(&mut harness, header.left_bottom() + egui::vec2(200.0, 60.0), 1.0);
    let snap = harness.state().app.sample_editor_snapshot().unwrap();
    let span = snap.view_end_frac - snap.view_start_frac;
    assert!((span - 0.8).abs() < 1e-3, "one notch shows 80 % of the sound: {span}");
}

#[test]
fn one_notch_over_an_eq_handle_changes_its_width_one_step() {
    let _g = palette_lock();
    let scratch = Scratch::new("smoke-sample-editor-notch-eq");
    let mut harness = opened(&scratch, 900.0);
    harness.state_mut().sample_editor_ui.tab = crate::sample_editor::SampleEditorTab::Equalizer;
    harness.run_steps(4);
    let band = |h: &Harness<'static, Native>| h.state().app.sample_editor_snapshot().unwrap().recipe.eq_bands[1];
    let before = band(&harness);
    // The curve is 160 px high and spans the five cards below it; a flat band sits on its middle line.
    let card = |name: &str| harness.get_by_role_and_label(Role::CheckBox, name).rect();
    let (first, second) = (card("Use 1 LO"), card("Use 2 LMF"));
    let pitch = second.left() - first.left();
    let left = first.left() - 6.0 - pitch + 28.0;
    let width = 5.0 * pitch - 8.0 - 56.0;
    let along = (before.freq_hz / 20.0).ln() / 1000.0_f32.ln();
    notch(&mut harness, egui::pos2(left + along * width, first.center().y - 18.0 - 12.0 - 80.0), 1.0);
    assert!((band(&harness).q / before.q - 1.12).abs() < 1e-3, "one notch is one step: {} became {}", before.q, band(&harness).q);
    harness.state_mut().app.sample_editor_undo();
    assert_eq!(band(&harness).q, before.q, "one Undo takes the notch back");
}

#[test]
fn a_notch_on_a_knob_does_not_scroll_the_page_after_the_pointer_left_the_knob() {
    let _g = palette_lock();
    let scratch = Scratch::new("smoke-sample-editor-notch-leave");
    let mut harness = opened(&scratch, 560.0);
    let before = gain_knob(&harness);
    let turned = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    };
    harness.input_mut().events.push(egui::Event::PointerMoved(before.center()));
    harness.step();
    harness.input_mut().events.push(turned);
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(before.center_top() - egui::vec2(0.0, 24.0)));
    harness.run_steps(10);
    assert!(gain_db(&harness) < 0.0, "the wheel turned the knob");
    let moved = gain_knob(&harness).top() - before.top();
    assert!(moved.abs() < 1.0, "the knob keeps its place, it moved {moved} px");
}

#[test]
fn the_wheel_sideways_over_a_knob_still_scrolls_the_docked_editor() {
    let _g = palette_lock();
    let scratch = Scratch::new("smoke-sample-editor-sideways");
    let mut harness = opened(&scratch, 900.0);
    harness.set_size(egui::vec2(760.0, 900.0));
    harness.state_mut().sample_editor_ui.docked = true;
    harness.run_steps(6);
    let before = gain_knob(&harness);
    wheel(&mut harness, before.center(), egui::MouseWheelUnit::Line, egui::vec2(-1.0, 0.0), egui::Modifiers::NONE);
    harness.run_steps(10);
    assert_eq!(gain_db(&harness), 0.0);
    let moved = gain_knob(&harness).left() - before.left();
    assert!(moved < -10.0, "the page goes sideways, it moved {moved} px");
}

#[test]
fn the_wheel_over_a_knob_does_not_scroll_the_page() {
    let _g = palette_lock();
    let scratch = Scratch::new("smoke-sample-editor-notch-page");
    let mut harness = opened(&scratch, 560.0);
    let before = gain_knob(&harness);
    notch(&mut harness, before.center(), -1.0);
    assert!(gain_db(&harness) < 0.0, "the wheel turned the knob");
    let moved = gain_knob(&harness).top() - before.top();
    assert!(moved.abs() < 1.0, "the knob keeps its place, it moved {moved} px");
}
