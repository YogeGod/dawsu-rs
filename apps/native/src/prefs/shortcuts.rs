//! The Preferences Shortcuts tab: the keyboard preset, the command search, and key capture.
//! Its one reset lives in the Preferences footer, behind a confirm.

use super::{Prefs, pick_preset, toast};
use dawsu_application::Application;
use eframe::egui;

pub(super) fn shortcuts(ui: &mut egui::Ui, app: &mut Application, state: &mut Prefs) {
    let osu = app.preferences().key_preset == "osu!";
    ui.horizontal(|ui| {
        if ui.add(egui::Button::selectable(osu, "osu!")).clicked() {
            pick_preset(app, "osu!");
        }
        if ui.add(egui::Button::selectable(!osu, "DAW-like")).clicked() {
            pick_preset(app, "DAW");
        }
        let search = ui.add(egui::TextEdit::singleline(&mut state.query).hint_text("Search commands or keys").desired_width(220.0));
        ui.ctx().accesskit_node_builder(search.id, |b| b.set_label("Search commands or keys"));
        if !state.query.is_empty() && ui.small_button("×").on_hover_text("Clear search").clicked() {
            state.query.clear();
        }
    });
    let query = state.query.trim().to_lowercase();
    let entries: Vec<(String, String, String, bool)> = app
        .shortcuts()
        .into_iter()
        .map(|(id, label, keys)| {
            let bound = !keys.is_empty();
            (
                id.to_string(),
                if label.is_empty() { id.to_string() } else { label.to_string() },
                if bound { keys.join(", ") } else { "Unbound".to_string() },
                bound,
            )
        })
        .filter(|(_, label, keys, _)| query.is_empty() || label.to_lowercase().contains(&query) || keys.to_lowercase().contains(&query))
        .collect();
    if entries.is_empty() && !query.is_empty() {
        ui.label(egui::RichText::new("No matching commands").color(crate::theme::palette().secondary));
        return;
    }
    let mut clear = None;
    egui::Grid::new("pref-shortcuts").num_columns(3).striped(true).show(ui, |ui| {
        for (id, label, keys, bound) in &entries {
            ui.label(label);
            let capturing = state.capturing.as_deref() == Some(id.as_str());
            if ui.add(egui::Button::selectable(capturing, if capturing { "Press keys… · Esc cancels".to_string() } else { keys.clone() })).clicked() {
                state.capturing = if capturing { None } else { Some(id.clone()) };
            }
            if ui.add_enabled(*bound, egui::Button::new("Clear").small()).on_hover_text("Clear shortcut").on_disabled_hover_text("Already unbound").clicked() {
                clear = Some(id.clone());
            }
            ui.end_row();
        }
    });
    if let Some(id) = clear
        && let Err(error) = app.change_shortcut(&id, None)
    {
        toast("error", "Shortcut", error);
    }
}

const MODIFIER_KEYS: [egui::Key; 8] = [
    egui::Key::ShiftLeft,
    egui::Key::ShiftRight,
    egui::Key::ControlLeft,
    egui::Key::ControlRight,
    egui::Key::AltLeft,
    egui::Key::AltRight,
    egui::Key::SuperLeft,
    egui::Key::SuperRight,
];

/// The next key press becomes the shortcut's keys; Escape alone cancels.
pub(super) fn capture(ctx: &egui::Context, app: &mut Application, state: &mut Prefs, id: &str) {
    let pressed = ctx.input_mut(|i| {
        let found = i.events.iter().find_map(|e| match e {
            // A modifier alone waits for the key it modifies, as the Tauri capture does.
            egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } if !MODIFIER_KEYS.contains(key) => Some((*key, *modifiers)),
            _ => None,
        });
        if found.is_some() {
            i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
        }
        found
    });
    let Some((key, modifiers)) = pressed else { return };
    state.capturing = None;
    if key == egui::Key::Escape && !modifiers.ctrl && !modifiers.shift && !modifiers.alt {
        return;
    }
    let result = crate::input::chord(key, modifiers)
        .ok_or_else(|| "This key is unavailable for shortcuts.".to_string())
        .and_then(|chord| app.change_shortcut(id, Some(chord.combination())));
    if let Err(error) = result {
        toast("error", "Shortcut", error);
    }
}
