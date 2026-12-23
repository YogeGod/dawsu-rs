//! The Preferences Shortcuts tab: the keyboard preset, what the wheel does over the timeline, the
//! search by name or by key, and every command with its keys. A key that another command has moves
//! only after a question. The reset of everything lives in the Preferences footer, behind a confirm.

use super::{Prefs, pick_preset, toast};
use dawsu_application::Application;
use dawsu_application::wheel::{WheelAction, WheelKeys};
use dawsu_editor::keys::KeyCombination;
use eframe::egui::{self, RichText};

/// `Prefs::capturing` while the next key press is what the user searches for.
const FIND: &str = "find by key";

#[derive(Default)]
pub struct ShortcutEdit {
    /// The key whose commands are listed.
    found: Option<KeyCombination>,
    /// A key pressed for a command that another command has: the question is open.
    taken: Option<(String, KeyCombination)>,
}

/// Escape answers an open question with no, before it can close Preferences.
pub(super) fn cancel_question(ctx: &egui::Context, state: &mut Prefs) {
    if state.shortcut_edit.taken.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        state.shortcut_edit.taken = None;
    }
}

struct Command {
    id: String,
    label: String,
    keys: Vec<KeyCombination>,
}

pub(super) fn shortcuts(ui: &mut egui::Ui, app: &mut Application, state: &mut Prefs) {
    use crate::controls::{Choice, Pick, toggle};
    let osu = app.preferences().key_preset == "osu!";
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let presets = [Choice::new("osu!", "osu!", osu), Choice::new("DAW", "DAW-like", !osu)];
        if let Some(preset) = Pick::ROW.show(ui, &presets) {
            state.shortcut_edit.taken = None;
            pick_preset(app, preset);
        }
        crate::list_filter::field(ui, None, &mut state.query, "Search commands or keys", 240.0);
        let finding = state.capturing.as_deref() == Some(FIND);
        let label = match state.shortcut_edit.found {
            _ if finding => "Press a key… · Esc cancels".to_owned(),
            Some(key) => format!("{key} ×"),
            None => "Find by key".to_owned(),
        };
        let find = ui.add(toggle(finding || state.shortcut_edit.found.is_some(), label));
        if find.on_hover_text("Press a key to see what it does").clicked() {
            let listed = state.shortcut_edit.found.take().is_some();
            state.capturing = (!finding && !listed).then(|| FIND.into());
        }
    });
    let query = state.query.trim().to_lowercase();
    let found = state.shortcut_edit.found;
    let commands: Vec<Command> = app
        .shortcuts()
        .into_iter()
        .map(|(id, label, _)| Command {
            id: id.to_owned(),
            label: if label.is_empty() { id.to_owned() } else { label.to_owned() },
            keys: app.keymap().keys_of(id).to_vec(),
        })
        .collect();
    let listed = |command: &&Command| {
        let named = |key: &KeyCombination| key.to_string().to_lowercase().contains(&query);
        found.is_none_or(|key| command.keys.contains(&key))
            && (query.is_empty() || command.label.to_lowercase().contains(&query) || command.keys.iter().any(named))
    };
    if found.is_none() && (query.is_empty() || "mouse wheel".contains(&query)) {
        wheel(ui, app, osu);
    }
    let listed: Vec<&Command> = commands.iter().filter(listed).collect();
    if listed.is_empty() {
        let text = found.map_or("No matching commands".to_owned(), |key| format!("No command has {key}"));
        ui.label(RichText::new(text).color(crate::theme::palette().secondary));
        return;
    }
    // Three columns inside the page, so the window keeps its size. More keys go to a next line.
    let gap = ui.spacing().item_spacing.x;
    let name_w = (ui.available_width() * 0.36).floor();
    let keys_w = ui.available_width() - name_w - RESET_W - 2.0 * gap;
    let column = |ui: &mut egui::Ui, width: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.horizontal_wrapped(add);
        });
    };
    egui::Grid::new("pref-shortcuts").num_columns(3).striped(true).show(ui, |ui| {
        for command in listed {
            column(ui, name_w, &mut |ui| {
                ui.label(&command.label);
            });
            column(ui, keys_w, &mut |ui| keys(ui, app, state, command, &commands));
            ui.horizontal(|ui| {
                let clear = crate::controls::add_enabled(ui, !command.keys.is_empty(), egui::Button::new("Clear").small());
                if clear.on_hover_text("Remove every key of this command").on_disabled_hover_text("No keys").clicked() {
                    assign(app, &command.id, None);
                }
                let reset = crate::controls::add_enabled(ui, app.shortcut_is_changed(&command.id), egui::Button::new("Reset").small());
                if reset.on_hover_text("Back to the preset's keys").on_disabled_hover_text("These are the preset's keys").clicked() {
                    app.reset_shortcut(&command.id);
                }
            });
            ui.end_row();
        }
    });
}

/// What each wheel gesture does over the timeline.
fn wheel(ui: &mut egui::Ui, app: &mut Application, osu: bool) {
    ui.label(RichText::new("Mouse wheel over the timeline").strong());
    egui::Grid::new("pref-wheel").num_columns(2).show(ui, |ui| {
        for keys in WheelKeys::ALL {
            ui.label(keys.name());
            let now = crate::status::wheel_action(app, osu, keys);
            let own = crate::status::preset_wheel(osu, keys);
            let mut next = now;
            let choices = crate::controls::combo(("pref-wheel", keys.name())).width(220.0).selected_text(now.name()).show_ui(ui, |ui| {
                for action in WheelAction::ALL {
                    let name = if action == own { format!("{} (preset)", action.name()) } else { action.name().to_owned() };
                    ui.selectable_value(&mut next, action, name);
                }
            });
            choices.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, keys.name()));
            if next != now {
                app.choose_wheel(keys, (next != own).then_some(next));
            }
            ui.end_row();
        }
    });
    ui.add_space(8.0);
    ui.label(RichText::new("Commands").strong());
}

/// The width of Clear and Reset behind a command.
const RESET_W: f32 = 96.0;

/// A command's keys, each with a click to remove it, then the button that adds one.
fn keys(ui: &mut egui::Ui, app: &mut Application, state: &mut Prefs, command: &Command, commands: &[Command]) {
    for key in &command.keys {
        if ui.add(egui::Button::new(format!("{key} ×")).small()).on_hover_text(format!("Remove {key}")).clicked() {
            app.remove_shortcut(&command.id, *key);
        }
    }
    let mut asked = state.shortcut_edit.taken.as_ref().filter(|(id, _)| *id == command.id).map(|(_, key)| *key);
    let has = |other: &&Command, key: &KeyCombination| other.id != command.id && other.keys.contains(key);
    if asked.is_some_and(|key| !commands.iter().any(|other| has(&other, &key))) {
        // The other command lost the key in the meantime: nothing is left to ask.
        state.shortcut_edit.taken = None;
        asked = None;
    }
    if let Some(key) = asked {
        let others: Vec<&str> = commands.iter().filter(|other| has(other, &key)).map(|other| other.label.as_str()).collect();
        ui.label(RichText::new(format!("{key} belongs to {}.", others.join(" and "))).color(crate::theme::palette().secondary));
        if ui.button("Use it here").clicked() {
            state.shortcut_edit.taken = None;
            assign(app, &command.id, Some(key));
        }
        if ui.button("Cancel").clicked() {
            state.shortcut_edit.taken = None;
        }
        return;
    }
    let capturing = state.capturing.as_deref() == Some(command.id.as_str());
    let label = if capturing { "Press keys… · Esc cancels" } else { "+ Add key" };
    if ui.add(crate::controls::toggle(capturing, label).small()).clicked() {
        state.shortcut_edit.taken = None;
        state.capturing = (!capturing).then(|| command.id.clone());
    }
}

fn assign(app: &mut Application, id: &str, key: Option<KeyCombination>) {
    if let Err(error) = app.change_shortcut(id, key) {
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

/// The next key press goes to the command `id`, or to the search; Escape alone cancels.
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
    let Some(key) = crate::input::chord(key, modifiers).map(|chord| chord.combination()) else {
        toast("error", "Shortcut", "This key is unavailable for shortcuts.".into());
        return;
    };
    if id == FIND {
        state.query.clear();
        state.shortcut_edit.found = Some(key);
    } else if app.keymap().commands_for(key).any(|other| other != id) {
        state.shortcut_edit.taken = Some((id.to_owned(), key));
    } else {
        assign(app, id, Some(key));
    }
}
