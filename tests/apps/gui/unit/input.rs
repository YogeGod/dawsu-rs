use super::*;

/// Tauri's tap-record test: the home row only while armed, no modifiers.
#[test]
fn the_home_row_taps_lanes_only_while_armed() {
    assert_eq!(tap_slot(egui::Key::A, egui::Modifiers::NONE, true), Some(0));
    assert_eq!(tap_slot(egui::Key::L, egui::Modifiers::NONE, true), Some(8));
    assert_eq!(tap_slot(egui::Key::A, egui::Modifiers::NONE, false), None);
    assert_eq!(tap_slot(egui::Key::A, egui::Modifiers::SHIFT, true), None);
    assert_eq!(tap_slot(egui::Key::Q, egui::Modifiers::NONE, true), None);
}

#[test]
fn keys_and_modifiers_map_to_the_editors() {
    assert_eq!(chord(egui::Key::Num3, egui::Modifiers::NONE), Some(KeyChord::new(Key::D3, Mods::NONE)));
    assert_eq!(chord(egui::Key::Z, egui::Modifiers::CTRL), Some(KeyChord::new(Key::Z, Mods::CTRL)));
    assert_eq!(chord(egui::Key::Delete, egui::Modifiers::SHIFT), Some(KeyChord::new(Key::Delete, Mods::SHIFT)));
    assert_eq!(mods(egui::Modifiers { alt: true, ctrl: true, ..Default::default() }), Mods::CTRL.union(Mods::ALT));
    assert_eq!(chord(egui::Key::Copy, egui::Modifiers::NONE), None);
}

#[test]
fn a_digit_of_the_number_pad_is_a_key_of_its_own() {
    let with_down = |down: &[i32]| number_pad_chord(egui::Key::Num1, egui::Modifiers::NONE, |code| down.contains(&code)).unwrap().key;
    assert_eq!(with_down(&[0x61]), Key::NumPad1);
    assert_eq!(with_down(&[0x31]), Key::D1);
    assert_eq!(with_down(&[0x31, 0x61]), Key::D1, "both down");
}

#[test]
fn copy_or_cut_needs_the_event_or_plain_ctrl_c_or_x() {
    let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    assert!(copy_or_cut_pressed(&[egui::Event::Copy]));
    assert!(copy_or_cut_pressed(&[egui::Event::Cut]));
    assert!(copy_or_cut_pressed(&[key(egui::Key::X, egui::Modifiers::CTRL)]));
    assert!(!copy_or_cut_pressed(&[key(egui::Key::C, egui::Modifiers::NONE)]));
    assert!(!copy_or_cut_pressed(&[key(egui::Key::C, egui::Modifiers::CTRL | egui::Modifiers::SHIFT)]));
    assert!(!copy_or_cut_pressed(&[egui::Event::Paste("x".into())]));
}

/// R-DRUMS-COPY-PASTE: with only a picture on the system clipboard (a screenshot), a real
/// window turns Ctrl+V into `PasteImage`, never `Paste` or a key press: it still pastes the hits.
#[test]
fn ctrl_v_with_a_picture_on_the_clipboard_still_pastes_hits() {
    let image = egui::Event::PasteImage(std::sync::Arc::new(egui::ColorImage::filled([1, 1], egui::Color32::BLACK)));
    let paste = KeyChord::new(Key::V, Mods::CTRL);
    assert_eq!(clipboard_chord(&image), Some(paste));
    assert_eq!(collect_editor_chords(std::slice::from_ref(&image), false, false, false, false, &[]), vec![paste]);
    assert_eq!(collect_editor_chords(&[image.clone(), egui::Event::Paste("x".into())], false, false, false, false, &[]), vec![paste], "one paste");
    assert!(collect_editor_chords(&[image], true, false, false, false, &[]).is_empty(), "a window over the lanes keeps it");
}
