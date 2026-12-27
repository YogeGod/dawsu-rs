//! The Overview's own keys. The editor's keymap never runs here (plan § 8.1 C1).

use super::{Ask, listen, openable, view, volume_lane};
use crate::Native;
use eframe::egui;
use std::path::PathBuf;

impl Native {
    /// The Overview's keys (§ 8.1 C1): Up/Down select, Enter opens, the editor's zoom keys zoom,
    /// and only the Space, Save, Open, Help and Group editing commands of the keymap run. Nothing else reaches the editor's keymap.
    pub(crate) fn overview_keys(&mut self, ctx: &egui::Context) -> Option<Ask> {
        let ov = self.app.mapset_overview();
        // In screen order: the pinned master pick first (P3-03 S6).
        let pick = self.app.mapset_master();
        let pinned = ov.rows.iter().filter(|r| Some(r.path.as_path()) == pick.path());
        let paths: Vec<PathBuf> = pinned.chain(ov.rows.iter().filter(|r| Some(r.path.as_path()) != pick.path())).map(|r| r.path.clone()).collect();
        let step = ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                -1
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                1
            } else {
                0
            }
        });
        if step != 0 && !paths.is_empty() {
            let at = self.overview.selected.as_ref().and_then(|s| paths.iter().position(|p| p == s));
            let next = match at {
                Some(i) => i.saturating_add_signed(step).min(paths.len() - 1),
                None => 0,
            };
            self.overview.selected = Some(paths[next].clone());
            self.overview.reveal = true;
        }
        // Escape closes the differences first, then goes back to the songs. A drag keeps it for itself.
        let busy = self.overview.vol.drag.is_some() || egui::Popup::is_any_open(ctx) || self.copy.import_mode;
        if !busy && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            // The main difficulty has no differences: nothing shows to close.
            let listed = self.overview.selected.as_deref().is_some_and(|s| Some(s) != pick.path());
            if listed && std::mem::take(&mut self.overview.differences.open) {
                return None;
            }
            return Some(Ask::Songs);
        }
        // S, A and L listen and cycle (P3-04 S5); taken before the keymap below sees them.
        let mut ask = listen::keys(ctx, &self.app, self.overview.selected.as_deref(), &mut self.overview.sections);
        // A press that began on another screen, such as the last one of the introduction, opens nothing.
        let held = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, repeat: true, .. })));
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            && !held
            && let Some(row) = self.overview.selected.as_ref().and_then(|s| ov.rows.iter().find(|r| &r.path == s)).filter(|r| openable(r))
        {
            ask = Some(Ask::Open { path: row.path.clone(), ms: self.app.visual_position_ms() });
        }
        let presses: Vec<_> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => crate::input::chord(*key, *modifiers),
                    _ => None,
                })
                .collect()
        });
        for chord in presses {
            // The editor's zoom keys (keymap `zoomIn` / `zoomOut`) zoom the Overview here.
            // Undo and Redo reach only the volume curves here (P3-05 S6), never the document.
            let curve = self.app.keymap().commands_for(chord.combination()).find_map(|id| match id {
                "undo" => Some(volume_lane::Act::Undo),
                "redo" => Some(volume_lane::Act::Redo),
                _ => None,
            });
            if let Some(act) = curve {
                ask = ask.or(Some(Ask::Curve(act)));
                continue;
            }
            let zoom = self.app.keymap().commands_for(chord.combination()).find_map(|id| match id {
                "zoomIn" => Some(view::ZOOM_STEP),
                "zoomOut" => Some(1.0 / view::ZOOM_STEP),
                _ => None,
            });
            if let Some(factor) = zoom {
                self.overview.glide = None;
                let v = &mut self.overview.view;
                v.set_zoom(v.zoom * factor);
                continue;
            }
            let safe = self.app.keymap().commands_for(chord.combination()).any(|id| {
                matches!(id, "play" | "stop" | "save" | "open" | "help" | "importOsz" | "exportOsz" | "toggleGroupEditing" | "jumpToTime" | "copyOsuTimestamp")
            });
            if safe {
                self.app.key(chord);
            }
        }
        ask
    }
}
