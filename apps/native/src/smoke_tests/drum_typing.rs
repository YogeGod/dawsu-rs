use super::{build_harness, copy_fixture_map, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::Queryable;

#[test]
fn remapped_four_and_musical_typing_respect_the_active_binding() {
    use dawsu_editor::{
        keys::{Key, KeyCombination, Mods},
        tools::ToolKind,
    };
    let scratch = Scratch::new("typing-tool-conflict");
    let path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "Typing [Test].osu");
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, path);
    h.state_mut().app.set_tool(ToolKind::Select);
    h.state_mut().app.change_shortcut("toolDraw", Some(KeyCombination::new(Key::D4, Mods::NONE))).unwrap();
    h.key_press(egui::Key::Num4);
    h.run_steps(3);
    assert_eq!(h.state().app.tool(), ToolKind::Draw);
    h.state_mut().app.change_shortcut("toolErase", Some(KeyCombination::new(Key::D, Mods::NONE))).unwrap();
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::K);
    h.run_steps(2);
    h.key_press(egui::Key::D);
    h.run_steps(2);
    assert_eq!(h.state().app.tool(), ToolKind::Draw, "a musical tap must not switch tools");
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::K);
    h.run_steps(2);
    h.key_press(egui::Key::D);
    h.run_steps(2);
    assert_eq!(h.state().app.tool(), ToolKind::Erase);
}

#[test]
fn musical_typing_pad_responds_once_to_fast_clicks_and_on_press_when_held() {
    let scratch = Scratch::new("fast-pad");
    let path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "Pads [Test].osu");
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, path);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::K);
    h.run_steps(4);
    h.state_mut().app.toggle_tap_recording().unwrap();
    let pos = h.get_by_label_contains("Key D:").rect().center();
    let event = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    h.event(egui::Event::PointerMoved(pos));
    h.event(event(true));
    h.event(event(false));
    h.step();
    assert_eq!(h.state().app.tap_recorded_count(), 1, "a short click entirely within one frame");
    h.event(event(true));
    h.step();
    assert_eq!(h.state().app.tap_recorded_count(), 2, "trigger on press");
    h.run_steps(3);
    h.event(event(false));
    h.step();
    assert_eq!(h.state().app.tap_recorded_count(), 2, "no repeated or release trigger");
}
