//! Extracted command-catalogue bindings so `commands.rs` stays well below the 800 non-test LOC cap.
//!
//! Holds the tool-mode bindings, mouse help tables, and navigation/timestamp commands
//! (`jumpToTime` = `Ctrl+G`, `copyOsuTimestamp` = `Ctrl+Shift+C`).

use crate::Application;
use dawsu_editor::commands::{CommandDefinition, CommandRegistry, MouseAction, areas};
use dawsu_editor::keys::{Key, KeyCombination as K, Mods};
use dawsu_editor::tools::ToolKind;

pub(crate) fn bind_navigation_and_tools(registry: &mut CommandRegistry<Application>) {
    registry.bind(
        &CommandDefinition::new("jumpToTime", "Jump to time").keys(&[K::new(Key::G, Mods::CTRL)]),
        areas::HS_TIMELINE,
        |app| {
            app.editor_view.edit_dialog = Some("jumpToTime");
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some()),
    );
    registry.bind(
        &CommandDefinition::new("copyOsuTimestamp", "Copy osu! timestamp").keys(&[K::new(Key::C, Mods::CTRL.union(Mods::SHIFT))]),
        areas::HS_HIT_EDITING,
        |app| {
            app.editor_view.edit_dialog = Some("copyOsuTimestamp");
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some()),
    );
    registry.bind(
        &CommandDefinition::new("makeHitsoundPack", "Make hitsound pack from kit…"),
        areas::HS_LANES,
        |app| {
            app.editor_view.edit_dialog = Some("makeHitsoundPack");
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some()),
    );
    registry.bind(
        &CommandDefinition::new("removeUnusedSounds", "Remove unused sounds…"),
        areas::HS_LANES,
        |app| {
            app.editor_view.edit_dialog = Some("removeUnusedSounds");
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some()),
    );
    registry.bind(
        &CommandDefinition::new("rebuildFromInstrument", "Rebuild drum map from instrument…"),
        areas::HS_LANES,
        |app| {
            app.editor_view.edit_dialog = Some("rebuildFromInstrument");
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some()),
    );

    for tool in ToolKind::ALL {
        let handler: dawsu_editor::commands::RunFn<Application> = match tool {
            ToolKind::Select => |a| {
                a.set_tool(ToolKind::Select);
                Ok(())
            },
            ToolKind::Grab => |a| {
                a.set_tool(ToolKind::Grab);
                Ok(())
            },
            ToolKind::Range => |a| {
                a.set_tool(ToolKind::Range);
                Ok(())
            },
            ToolKind::Draw => |a| {
                a.set_tool(ToolKind::Draw);
                Ok(())
            },
            ToolKind::Erase => |a| {
                a.set_tool(ToolKind::Erase);
                Ok(())
            },
            ToolKind::Mute => |a| {
                a.set_tool(ToolKind::Mute);
                Ok(())
            },
            ToolKind::Ramp => |a| {
                a.set_tool(ToolKind::Ramp);
                Ok(())
            },
        };
        registry.bind(&tool.command(), areas::HS_HIT_EDITING, handler, None);
        registry.mouse(areas::HS_HIT_EDITING, tool.mouse_actions());
    }

    registry.mouse(
        areas::HS_TIMELINE,
        &[
            MouseAction { gesture: "Click or drag the overview", description: "Center the timeline on that part of the song." },
            MouseAction {
                gesture: "Wheel without modifiers",
                description: "Scroll lanes in DAW-like, or seek one grid line over the timeline in osu!. The lane header area scrolls lanes in either preset.",
            },
            MouseAction { gesture: "Sideways wheel or trackpad swipe", description: "Scroll horizontally through the timeline." },
            MouseAction { gesture: "Click the ruler or waveform", description: "Move the playhead. Click near a bookmark flag to land exactly on it." },
            MouseAction { gesture: "Ctrl+click / Alt+click the ruler", description: "Place the left / right locator at a snapped time." },
            MouseAction {
                gesture: "Drag the upper ruler",
                description: "Draw a cycle range outside the band. Drag within it to move it or drag an end to resize.",
            },
            MouseAction { gesture: "Click inside the cycle band", description: "Toggle cycling." },
            MouseAction { gesture: "Drag / double-click under the waveform", description: "Resize the waveform or reset its height." },
            MouseAction {
                gesture: "Click / double-click a gameplay object on the waveform",
                description: "Select the object's hits and move the playhead. Double-click also auditions those hits.",
            },
            MouseAction { gesture: "Ctrl+wheel (DAW-like) / Alt+wheel (osu!)", description: "Zoom time around the pointer." },
            MouseAction { gesture: "Alt+wheel (DAW-like) / Ctrl+wheel (osu!)", description: "Change snap spacing." },
            MouseAction { gesture: "Shift+wheel", description: "Scroll in time in DAW-like, or seek four grid lines in osu!." },
        ],
    );
    registry.mouse(
        areas::HS_LANES,
        &[
            MouseAction { gesture: "Drag a sample-set folder header", description: "Reorder the Normal, Soft and Drum folders." },
            MouseAction { gesture: "Click a collapsed hit preview", description: "Expand the folder or numbered sample family and reveal that hit's lane." },
            MouseAction { gesture: "Ctrl+Shift+wheel", description: "Change lane height around the pointer." },
            MouseAction { gesture: "Right-click a lane name", description: "Rename, move, replace, color or delete a lane." },
            MouseAction {
                gesture: "Click / Ctrl+click / Shift+click a lane name",
                description: "Select and audition a lane, toggle it in the lane selection, or select a range of lanes. Mute and Solo apply to the selected lanes when you click one of them.",
            },
        ],
    );
    registry.mouse(
        areas::HS_VOLUME,
        &[
            MouseAction { gesture: "Drag a bar", description: "Change its volume. Selected bars move together, keeping their differences." },
            MouseAction {
                gesture: "Ctrl+drag a selected bar",
                description: "Drag up to spread the selected gains or down to bring them toward their average.",
            },
            MouseAction { gesture: "Alt+drag in the volume lane", description: "Paint volumes." },
            MouseAction { gesture: "Shift+drag in the volume lane", description: "Draw a volume ramp." },
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Preferences;

    #[test]
    fn jump_and_copy_timestamp_chords_resolve_cleanly_in_both_presets() {
        let catalogue = crate::commands::catalogue();
        for preset in ["DAW", "osu!"] {
            let prefs = Preferences { key_preset: preset.into(), ..Preferences::default() };
            let keymap = crate::shortcuts::keymap(catalogue.definitions(), &prefs);
            assert_eq!(keymap.command_for(K::new(Key::G, Mods::CTRL)), Some("jumpToTime"), "Ctrl+G in {preset} preset");
            assert_eq!(keymap.command_for(K::new(Key::C, Mods::CTRL.union(Mods::SHIFT))), Some("copyOsuTimestamp"), "Ctrl+Shift+C in {preset} preset");
            // Ctrl+C must stay mapped to Copy.
            assert_eq!(keymap.command_for(K::new(Key::C, Mods::CTRL)), Some("copy"), "Ctrl+C intact in {preset} preset");
        }
    }
}
