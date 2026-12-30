//! Route keyboard input before any panels consume events.

use super::*;

impl Native {
    pub(super) fn frame_shortcuts(
        &mut self,
        ctx: &egui::Context,
        path: &Option<PathBuf>,
        editor: bool,
        other_modal: bool,
        widget_escape: bool,
    ) -> Option<overview_screen::Ask> {
        let mut overview_ask = None;
        perf_probe::probe!(shortcuts = "shortcuts");
        if !other_modal && !self.palette.is_open() && !transport::typing(&self.transport) && !list_filter::is_active(ctx) && !ctx.text_edit_focused() {
            input::name_number_pad(ctx, &self.app, self.keys_mode);
        }
        let sample_editor_keys = !other_modal && !self.palette.is_open() && sample_editor::handle_keyboard(ctx, &mut self.app, &mut self.sample_editor_ui);
        let keys_open = self.app.document().is_some()
            && !widget_escape
            && !sample_editor_keys
            && !transport::typing(&self.transport)
            && !self.palette.is_open()
            && !other_modal
            && !self.start.home
            && editor
            && self.lane_menu.open.is_none()
            && self.tool_picker.is_none()
            && !self.color_popover.is_open()
            && !self.slider_popover.is_open()
            && !self.folder_menu.is_open()
            && !list_filter::is_active(ctx);
        // Space plays unless a text field has the keyboard (build 3 finding 9). With a button focused,
        // the Space press is taken out before the widgets run, so egui does not turn it into a second
        // click; the button keeps its focus, so the Tab order stays where the user left it.
        // While a stroke is open the press is still taken, but nothing runs (as the keymap path).
        if keys_open && !self.browser.row_focused && !ctx.text_edit_focused() && ctx.memory(|m| m.focused().is_some()) {
            let stroke_open = self.app.is_stroke_open() || self.view.vol_handles.is_active() || (self.keys_mode && self.roll.has_active_stroke());
            let spaces: Vec<egui::Modifiers> = ctx.input_mut(|i| {
                let mut spaces = Vec::new();
                i.events.retain(|e| match e {
                    egui::Event::Key { key: egui::Key::Space, pressed: true, repeat, modifiers, .. } => {
                        if !*repeat {
                            spaces.push(*modifiers);
                        }
                        false
                    }
                    _ => true,
                });
                spaces
            });
            for modifiers in spaces.into_iter().filter(|_| !stroke_open) {
                if self.keys_mode {
                    // Keysounds mode plays on plain Space only (keysound_keys::handle).
                    if !(modifiers.shift || modifiers.ctrl || modifiers.command || modifiers.alt) {
                        self.app.command("play");
                    }
                } else if let Some(chord) = input::chord(egui::Key::Space, modifiers) {
                    self.app.key(chord);
                }
            }
        }
        let keys_free = keys_open && !ctx.egui_wants_keyboard_input();
        // Arrow and page keys over the Mixer step its faders; the timeline does not get them.
        // Keys over a floating window (Export, a menu) belong to it,
        // not the timeline behind it; Space still plays.
        let over_graph = ctx.input(|i| i.pointer.hover_pos()).and_then(|p| ctx.layer_id_at(p)).is_some_and(|layer| {
            layer.order != egui::Order::Background
                && layer.id != toasts::area_id()
                && !(self.keys_mode && layer.id == roll::piano_window_id())
                && !(self.musical_typing && !self.keys_mode && layer.id == drum_typing_window::window_id())
        });
        let over_mixer = self.mixer.open && ctx.input(|i| i.pointer.hover_pos()).zip(self.mixer_rect).is_some_and(|(p, r)| r.contains(p));
        // Keep held Keysounds live voices and Tap Recording bars bounded to active Keysounds focus.
        let window_focused = ctx.input(|i| i.focused);
        self.roll.sync_live_taps_guard(&mut self.app, self.keys_mode && !other_modal && !self.start.home && editor, window_focused);
        // A menu, window or the loss of focus ends a held tool key (Tauri `quasimode.cancel`).
        if self.quasimode.is_active() && (!keys_free || !window_focused) {
            self.quasimode.cancel(&mut quasimode::AppHost { app: &mut self.app, dragging: self.stroke }, true);
        }
        if self.keys_quasimode.is_active() && (!keys_free || !self.keys_mode || !window_focused) {
            let roll_dragging = self.roll.has_active_stroke();
            self.keys_quasimode.cancel(&mut quasimode::KeysoundHost { busy: self.app.is_busy(), tool: &mut self.roll.tool, dragging: roll_dragging }, true);
        }
        // Set again by Browser table this frame when a sample row still holds keyboard focus.
        let browser_keys = std::mem::take(&mut self.browser.row_focused);
        // Save also works while a menu, the Sample Editor or a Media row has the mouse or the keys.
        // Text fields, dialogs and open strokes keep it; with the keys free the normal path below saves.
        let stroke_open = self.app.is_stroke_open() || self.view.vol_handles.is_active() || self.roll.has_active_stroke();
        let save_free = editor && !self.start.home && !other_modal && !self.palette.is_open() && !transport::typing(&self.transport) && !stroke_open;
        if (!keys_free || over_graph) && save_free && !ctx.text_edit_focused() && !list_filter::is_active(ctx) && keysound_keys::save_pressed(ctx, &self.app) {
            self.app.command("save");
        }
        if self.keys_mode && (!keys_free || over_graph) {
            // Key-ups always end held typing notes and active tool quasimodes, even when hovering a tooltip/menu or modal opens.
            let now = ctx.input(|i| i.time) * 1000.0;
            let dragging = self.stroke || self.roll.has_active_stroke();
            let mut host = quasimode::KeysoundHost { busy: self.app.is_busy(), tool: &mut self.roll.tool, dragging };
            let digit_ups: Vec<egui::Key> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key: key @ (egui::Key::Num1 | egui::Key::Num2 | egui::Key::Num3 | egui::Key::Num4), pressed: false, .. } => {
                            Some(*key)
                        }
                        _ => None,
                    })
                    .collect()
            });
            for key in digit_ups {
                if let Some(c) = quasimode::key_char(key) {
                    self.keys_quasimode.key_up(&mut host, c, now);
                }
            }
            self.keys_quasimode.tick(&mut host, now);
            keysound_keys::release_key_ups(ctx, &mut self.app, &mut self.roll);
        } else if keys_free && self.keys_mode && !over_graph {
            self.keysound_shortcuts(ctx, browser_keys);
        } else if keys_free {
            self.editor_shortcuts(ctx, path, over_graph, browser_keys, over_mixer);
        } else if self.app.document().is_some()
            && !self.start.home
            && !editor
            && !transport::typing(&self.transport)
            && !self.palette.is_open()
            && !other_modal
            && !list_filter::is_active(ctx)
            && !ctx.egui_wants_keyboard_input()
        {
            // The Overview's own keys (plan § 8.1 C1): rows, open, play, Save, Open, Help.
            overview_ask = self.overview_keys(ctx);
        } else if (self.app.document().is_none() || self.start.home) && !self.palette.is_open() && !other_modal && !ctx.egui_wants_keyboard_input() {
            // Only global Start-screen shortcuts run here so pressing Delete/Ctrl+Z/Space on Start
            // never mutates or plays a hidden open beatmap (`start.home == true`).
            let presses: Vec<_> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key, pressed: true, modifiers, .. } => input::chord(*key, *modifiers),
                        _ => None,
                    })
                    .collect()
            });
            for chord in presses {
                let start_safe =
                    self.app.keymap().commands_for(chord.combination()).any(|id| matches!(id, "open" | "help" | "importOsz" | "openHitsoundFolder"));
                if start_safe {
                    self.app.key(chord);
                }
            }
        }
        perf_probe::probe_end!(shortcuts);
        overview_ask
    }

    fn keysound_shortcuts(&mut self, ctx: &egui::Context, browser_keys: bool) {
        // Plain 1-4 in Keysounds map to Cubase Key Editor tools: 1 Select, 2 Scissor, 3 Draw (Pencil), 4 Erase.
        let now = ctx.input(|i| i.time) * 1000.0;
        let tool_keys =
            [('1', tools::KeysoundTool::Select), ('2', tools::KeysoundTool::Split), ('3', tools::KeysoundTool::Draw), ('4', tools::KeysoundTool::Erase)];
        let digits: Vec<(egui::Key, bool, bool, egui::Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key: key @ (egui::Key::Num1 | egui::Key::Num2 | egui::Key::Num3 | egui::Key::Num4), pressed, repeat, modifiers, ..
                    } if !*pressed || !(modifiers.ctrl || modifiers.command || modifiers.shift || modifiers.alt) => Some((*key, *pressed, *repeat, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        let dragging = self.stroke || self.roll.has_active_stroke();
        let mut host = quasimode::KeysoundHost { busy: self.app.is_busy(), tool: &mut self.roll.tool, dragging };
        if dragging {
            self.keys_quasimode.stroke_start(&mut host);
        } else {
            self.keys_quasimode.stroke_end(&mut host);
        }
        for (key, pressed, repeat, m) in digits {
            let Some(c) = quasimode::key_char(key) else { continue };
            if pressed {
                self.keys_quasimode.key_down_with_dual(&mut host, &tool_keys, None, c, m.ctrl || m.command, m.shift, m.alt, repeat, now);
            } else {
                self.keys_quasimode.key_up(&mut host, c, now);
            }
        }
        self.keys_quasimode.tick(&mut host, now);
        if self.keys_quasimode.is_active() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        // Copy/Cut of picked notes also puts a short text line on the system clipboard, so the next
        // Ctrl+V in a real window comes back as `Paste` whatever was on the clipboard before.
        let copies = ctx.input(|i| input::copy_or_cut_pressed(&i.events)) && !self.roll.has_active_stroke() && !self.roll.selected_indices().is_empty();
        // Ctrl+V with only a picture on the system clipboard comes as `PasteImage`: it pastes
        // the notes from dawsu!'s own clipboard all the same (no text field has the keyboard here).
        ctx.input_mut(|i| {
            for e in &mut i.events {
                if matches!(e, egui::Event::PasteImage(_)) {
                    *e = egui::Event::Paste(String::new());
                }
            }
        });
        if !browser_keys
            && !self.app.is_busy()
            && !self.roll.has_active_stroke()
            && !self.roll.chords_open
            && self.app.tap_recording_armed()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            && let Err(error) = status::disarm_recording(&mut self.app)
        {
            self.app.set_error(Some(error));
        }
        let snap = self.scene.as_ref().map(keysounds::SnapScene::of).unwrap_or_default();
        keysound_keys::handle(ctx, &mut self.app, &mut self.roll, &snap, self.scene.as_ref(), browser_keys);
        // `handle` runs Copy/Cut under the same guard (no open stroke), so notes were picked and copied.
        if copies && !self.roll.clipboard.is_empty() {
            ctx.copy_text(input::CLIPBOARD_TEXT.to_owned());
        }
    }

    fn editor_shortcuts(&mut self, ctx: &egui::Context, path: &Option<PathBuf>, over_graph: bool, browser_keys: bool, over_mixer: bool) {
        // Escape cancels active handle/marquee/tool strokes before reaching `app.key` (C2);
        // mutating shortcuts are suppressed while any stroke is open, while quasimode key-ups
        // still finalize cleanly.
        let stroke_active = self.view.vol_handles.is_active() || self.app.is_stroke_open();
        let taken = self.handle_tool_keys(ctx, stroke_active, over_graph);
        if stroke_active {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.view.vol_handles.cancel();
                self.app.cancel_active_stroke();
                self.view.pressing = false;
                self.view.volume_stroke = false;
                self.stroke = false;
            }
        } else {
            // The Menu key or Shift+F10 opens the active lane's menu at its header (Tauri `openLaneMenu`).
            if !over_graph
                && !self.app.is_busy()
                && !self.app.is_stroke_open()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Menu) || i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10))
            {
                let active = self.app.active_lane();
                let at = self.view.header_rects.iter().find(|(row, _)| self.lanes.rows.get(*row).is_some_and(|r| r.members.contains(&active)));
                if let (Some(&(row, rect)), Some(map)) = (at, path.clone()) {
                    self.lane_menu.open = Some((lane_menu::Target { map, source_key: self.lanes.rows[row].source_key.clone() }, rect.left_bottom()));
                }
            }
            // Escape disarms & commits tap/MIDI recording before falling through to deselect.
            if !over_graph
                && !browser_keys
                && !self.app.is_busy()
                && !self.app.is_stroke_open()
                && self.app.tap_recording_armed()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                && let Err(error) = status::disarm_recording(&mut self.app)
            {
                self.app.set_error(Some(error));
            }
            // When editing inside Slider sounds, Ctrl+A selects only slider sounds (not hitsounds).
            if !over_graph
                && !browser_keys
                && !self.app.is_stroke_open()
                && self.view.slider_lanes.is_editing_sliders(&self.app, ctx)
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A))
            {
                self.view.slider_lanes.select_all(&self.app);
            }
            // Set again by their parts this frame when they still have the keyboard.
            let mark_keys = problems::take_mark_focused();
            let presses = ctx.input(|i| input::collect_editor_chords(&i.events, over_graph, browser_keys, mark_keys, over_mixer, &taken));
            // While armed, A to L and Semicolon tap the visible lanes instead of running their commands.
            if !over_graph && ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::K)) {
                self.musical_typing = !self.musical_typing;
            }
            let armed = self.app.tap_recording_armed() || self.musical_typing;
            let taps: Vec<usize> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } if !over_graph => input::tap_slot(*key, *modifiers, armed),
                        _ => None,
                    })
                    .collect()
            });
            let visible = self.lanes.shown();
            for slot in taps {
                if let Some(&row) = visible.get(slot) {
                    self.app.tap_lane(row);
                }
            }
            let presses: Vec<_> = presses.into_iter().filter(|chord| !(armed && input::tap_slot_chord(chord))).collect();
            // N and Shift+N step through the Coverage review's issues (Tauri handles them before the keymap).
            let coverage_step = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key: egui::Key::N, pressed: true, modifiers, .. }
                        if !over_graph && !(modifiers.ctrl || modifiers.alt || modifiers.command) =>
                    {
                        Some(!modifiers.shift)
                    }
                    _ => None,
                })
            });
            if let (Some(forward), Some(scene)) = (coverage_step, self.scene.as_ref()) {
                if !self.app.preferences().show_set_merges && self.inspector.coverage_filter == coverage::Filter::SetsMerged {
                    self.inspector.coverage_filter = coverage::Filter::All;
                }
                coverage::step_playhead(&mut self.app, scene, self.inspector.coverage_filter, forward);
            }
            // Copy/Cut of picked hits also puts a short text line on the system clipboard (see Keysounds above).
            let copies = !self.app.is_busy()
                && self.scene.as_ref().and_then(|s| s.selection.as_ref()).is_some_and(|s| s.count > 0)
                && presses.iter().any(|chord| self.app.keymap().commands_for(chord.combination()).any(|id| matches!(id, "copy" | "cut")));
            let timeline_w = self.timeline_width();
            let presses = song_objects_ui::handle_song_object_keys(&mut self.app, &mut self.view, timeline_w, presses);
            for chord in presses.into_iter().filter(|chord| coverage_step.is_none() || chord.key != dawsu_editor::keys::Key::N) {
                match self.lane_view() {
                    Some((map, rows, span)) => self.app.key_with_lane_view(chord, map, rows, span),
                    None => self.app.key(chord),
                }
            }
            if copies {
                ctx.copy_text(input::CLIPBOARD_TEXT.to_owned());
            }
        }
    }
}
