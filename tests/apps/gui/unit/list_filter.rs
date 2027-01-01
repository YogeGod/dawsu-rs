use super::*;

#[test]
fn typing_in_an_open_list_finds_entries_and_escape_clears_it() {
    let ctx = egui::Context::default();
    let mut query = String::new();
    // One frame with these key presses; true when an Escape is left for the popup.
    let press = |keys: &[egui::Key], query: &mut String| {
        let event = |&key: &egui::Key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let mut esc_left = true;
        ctx.run_ui(egui::RawInput { events: keys.iter().map(event).collect(), ..Default::default() }, |ui| {
            capture_unfocused_keys(ui.ctx(), query);
            esc_left = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
        })
        .textures_delta
        .clear();
        esc_left
    };
    press(&[egui::Key::P, egui::Key::R], &mut query);
    assert_eq!(query, "pr");

    press(&[egui::Key::Backspace], &mut query);
    assert_eq!(query, "p");

    let esc_left = press(&[egui::Key::Escape], &mut query);
    assert_eq!(query, "");
    assert!(!esc_left, "first Escape must clear query without closing popup");

    // What the typed letters find.
    let items = ["Compressor", "FabFilter Pro-Q 3", "Parametric EQ", "Pitch Shifter", "Reverb"];
    assert_eq!(filter_indices(&items, "", |s| (*s).to_string()), vec![0, 1, 2, 3, 4]);
    let p_matches = filter_indices(&items, "p", |s| (*s).to_string());
    let p_labels: Vec<&str> = p_matches.iter().map(|&i| items[i]).collect();
    assert_eq!(p_labels, vec!["Parametric EQ", "Pitch Shifter", "FabFilter Pro-Q 3", "Compressor"]);

    let multi = filter_indices(&items, "fab q", |s| (*s).to_string());
    assert_eq!(multi, vec![1]);
}
