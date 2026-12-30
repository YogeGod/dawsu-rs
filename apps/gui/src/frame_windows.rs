//! Floating windows and overlays above the active screen.

use super::*;

impl Native {
    pub(super) fn frame_modals(&self, ctx: &egui::Context, closing: bool) -> (bool, bool) {
        let blocking_dialog = self.drum_ui.modal()
            || stems::modal(&self.stem_window)
            || bounce::modal(&self.kit_bounce, &self.key_bounce)
            || self.prefs.open
            || revert::modal(&self.app, &self.revert)
            || self.midi_import.is_open()
            || menus::free_plugins::is_open(ctx)
            || self.add_lane.open
            || self.bulk_delete.is_some()
            || self.lane_menu.modal()
            || self.mixer.modal()
            || self.inspector.modal()
            || self.copy.open
            || self.generate.open
            || self.export_osz.open
            || self.time_sig.open
            || self.edit_dialog.is_open()
            || self.sound_sets.modal()
            || self.export.open
            || self.app.to_osu().is_some()
            || self.drum_vst.open
            || self.shared_base.modal()
            || !self.app.sound_set_prompts().is_empty()
            || self.quick.is_open()
            || self.start.copies.open
            || closing;
        let other_modal = blocking_dialog
            || self.prompt_open
            || self.inspector.selection.performance.open()
            || self.app.hit_tail().is_some()
            || self.app.cutoff_draft().is_some();
        (blocking_dialog, other_modal)
    }

    pub(super) fn frame_windows(&mut self, ctx: &egui::Context, text_focus: egui::Id, path: &Option<PathBuf>, other_modal: bool, blocking_dialog: bool) {
        perf_probe::probe!(windows = "windows");
        let editing_text = ctx.text_edit_focused();
        ctx.data_mut(|d| d.insert_temp(text_focus, editing_text));

        if self.keys_mode || other_modal || self.palette.is_open() || !self.overview.is_editor() {
            self.lane_menu.open = None;
        }
        let rules = lane_menu::Ctx {
            busy: self.app.is_busy() || self.app.is_stroke_open(),
            drum_view: self.inspector.mode.is_drums(),
            selection: self.scene.as_ref().and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count),
            lane_count: self.scene.as_ref().map_or(0, |s| s.lanes.len()),
            picked_drums: lane_select::drum_rows_of(self.scene.as_ref(), &lane_select::selected_rows(&self.app)).len(),
        };
        if self.bulk_delete.as_ref().is_some_and(|d| d.show(ctx, &mut self.app)) {
            self.bulk_delete = None;
        }
        if let Some((item, row)) = self.lane_menu.show(ctx, &self.lanes, &rules, path.as_deref()) {
            self.lane_item(item, row);
        }
        let (renamed, deleted) = self.lane_menu.dialogs(ctx, &mut self.app);
        self.lane_menu.apply_colour(&mut self.app, &mut self.drums, self.scene.as_ref());
        if let Some((_, colour_key, name)) = renamed.filter(|(t, ..)| path.as_ref() == Some(&t.map)) {
            self.edit_layout(|layout| match name {
                Some(name) => _ = layout.lane_names.insert(colour_key, name),
                None => _ = layout.lane_names.remove(&colour_key),
            });
        }
        if let Some(target) = deleted.filter(|t| path.as_ref() == Some(&t.map)) {
            self.remove_lane(&target.source_key);
        }
        perf_probe::probe_end!(windows);
        perf_probe::probe!(drum_windows = "drum_windows");
        self.inspector.selection.performance.show(ctx, &mut self.app, &self.drums, blocking_dialog || self.prompt_open || self.palette.is_open());
        drums::windows(ctx, &mut self.app, &mut self.drums, self.drum_view.as_ref(), self.scene.as_ref(), &mut self.drum_ui);
        export::window(ctx, &mut self.app, &mut self.export, &self.lanes);
        stems::window(ctx, &mut self.app, &mut self.stem_window);
        if std::mem::take(&mut self.drum_ui.bounce) {
            self.kit_bounce.show();
        }
        if std::mem::take(&mut self.drum_ui.advanced) {
            self.drum_vst.show();
        }
        drum_vst::window(ctx, &mut self.app, &mut self.drums, &mut self.drum_vst);
        if std::mem::take(&mut self.roll.bounce) {
            self.key_bounce.show();
        }
        bounce::kit_window(ctx, &mut self.app, &mut self.drums, &mut self.kit_bounce);
        prefs::window(ctx, &mut self.app, &mut self.prefs, &self.update_state);
        // Dialogs that change the map stay closed on the Overview (§ 8.1 C1); they come back in the editor.
        let editing = self.overview.is_editor();
        if editing {
            self.add_lane.show(ctx, &mut self.app, &mut self.browser);
            self.time_sig.show(ctx, &mut self.app);
        }
        if self.app.take_shortcut_open_request() {
            self.pick_and_open_map();
        }
        if self.app.take_shortcut_help() {
            self.prefs.show_tab("shortcuts");
        }
        self.run_requested_command(ctx, editing);
        if editing {
            self.inspector.dialogs(ctx, &mut self.app);
            self.edit_dialog.show(ctx, &mut self.app, self.scene.as_ref());
            self.copy.show(ctx, &mut self.app);
            self.generate.show(ctx, &mut self.app);
            sound_sets::show(ctx, &mut self.app, &mut self.sound_sets);
        }
        // The map preview in its own OS window; closing it brings the preview back to the Inspector.
        if self.preview_window && self.map_preview {
            let mut builder = egui::ViewportBuilder::default().with_title("Map preview").with_inner_size([560.0, 440.0]);
            if let Some(icon) = chrome::window_icon() {
                builder = builder.with_icon(icon);
            }
            let (app, state) = (&self.app, &mut self.preview);
            let mut picked_skin = None;
            let closed = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("map-preview"), builder, |ui, _| {
                egui::Frame::new().fill(theme::palette().panel).inner_margin(8).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // As wide as the window lets the playfield be while the skin row still fits under it.
                    let fit = ((ui.available_height() - 80.0) / 0.75).max(120.0);
                    picked_skin = preview::show(ui, app, state, fit);
                });
                ui.ctx().input(|i| i.viewport().close_requested())
            });
            if let Some(next_skin) = picked_skin {
                self.app.set_preview_skin_audio(next_skin);
            }
            if closed {
                self.preview_window = false;
            }
        }
        browser::window::show_viewport(ctx, &mut self.app, self.scene.as_ref(), &mut self.browser);
        if self.start.copies.show(ctx, &mut self.app, self.browser.find_uses.take()) {
            self.start.home = false;
            self.overview.screen = overview_screen::Screen::Editor;
        }
        self.assign_dropped_drum_lanes();
        if !self.shared_base.modal()
            && let Some(result) = self.app.take_shared_base_apply_all_result()
        {
            toasts::show(shared_base::apply_all_toast(result));
        }
        self.feedback_frame(ctx, other_modal);
        self.toasts.ui(ctx);
        strip::delete::window(ctx, &mut self.app, &mut self.drums);
        revert::window(ctx, &mut self.app, &mut self.revert);
        self.midi_import.show(ctx, &mut self.app, &self.drums);
        menus::free_plugins::show(ctx, &mut self.app);
        let lane_names = shared_base::unique_lane_names(self.scene.iter().flat_map(|s| s.lanes.iter().map(|l| l.name.clone())));
        self.shared_base.show(ctx, &mut self.app, &lane_names);
        let draw = dawsu_editor::tools::ToolKind::Draw.command().id;
        let draw_key = self.app.keymap().keys_of(&draw).first().map(ToString::to_string);
        if let Some(transition) = quick_start::show(ctx, &self.app, self.start.home, draw_key.as_deref(), &mut self.quick) {
            self.apply_tour_transition(ctx, transition);
        }
        perf_probe::probe_end!(drum_windows);
    }

    pub(super) fn frame_overlays(&mut self, ctx: &egui::Context, showing_start: bool, other_modal: bool, blocking_dialog: bool, picker_opened_by_editor: bool) {
        perf_probe::probe!(overlays = "overlays");
        bounce::keys_window(ctx, &mut self.app, &mut self.roll, &mut self.key_bounce);
        let app_requested_picker = self.app.take_tool_picker_request();
        if app_requested_picker {
            self.tool_picker = ctx.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos())).or_else(|| Some(ctx.content_rect().center()));
        }
        let just_opened_picker = app_requested_picker || picker_opened_by_editor;
        if let Some(at) = self.tool_picker {
            let mut close = other_modal || showing_start || !self.overview.is_editor() || ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let keys_mode = self.keys_mode;
            let resp = egui::Area::new(egui::Id::unique("tool-picker")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
                theme::popover().show(ui, |ui| {
                    theme::menu(ui);
                    ui.set_min_width(120.0);
                    if keys_mode {
                        for tool in tools::KeysoundTool::ALL {
                            if ui.selectable_label(self.roll.tool == tool, tool.label()).clicked() {
                                self.roll.tool = tool;
                                close = true;
                            }
                        }
                    } else {
                        let current = self.app.tool();
                        for (tool, label) in tools::pills() {
                            if ui.selectable_label(current == tool, label).clicked() {
                                self.app.set_tool(tool);
                                close = true;
                            }
                        }
                    }
                });
            });
            if !close
                && !just_opened_picker
                && ctx.input(|i| i.pointer.any_pressed())
                && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pos| !resp.response.rect.contains(pos))
            {
                close = true;
            }
            if close {
                self.tool_picker = None;
            }
        }
        self.show_to_osu(ctx);
        self.export_osz.show(ctx, &mut self.app);
        self.prompt_open = prompts::show(ctx, &mut self.app, &mut self.prompt_cache)
            || (!blocking_dialog && !showing_start && !self.palette.is_open() && self.show_project_offer(ctx));
        if self.keys_mode {
            roll::chord_window(ctx, &mut self.app, &mut self.roll);
            roll::piano_window(ctx, &mut self.app, &mut self.roll);
        } else if self.musical_typing && !showing_start && self.app.document().is_some() {
            let drums_mode = self.drum_view.as_ref().is_some_and(|v| v.enabled);
            drum_typing_window::show(ctx, &mut self.app, &self.lanes, drums_mode, &mut self.musical_typing);
        }
        color_popover::show_popover(
            ctx,
            &mut self.color_popover,
            &mut self.app,
            (&mut self.drums, self.scene.as_ref()),
            &mut self.roll,
            showing_start || other_modal || self.palette.is_open(),
            self.keys_mode,
        );
        slider_popover::show_popover(ctx, &mut self.app, &mut self.slider_popover, showing_start || other_modal || self.palette.is_open());
        slider_lanes::show_tick_popover(ctx, &mut self.app, &mut self.view.slider_lanes, showing_start || other_modal || self.palette.is_open());
        folder_dnd::show_folder_menu(
            ctx,
            &mut self.app,
            &self.lanes,
            &mut self.folder_menu,
            &mut self.color_popover,
            showing_start || other_modal || self.palette.is_open() || self.keys_mode,
        );
        if self.palette.is_open() {
            let lane_view = self.lane_view();
            self.app.set_lane_view(lane_view);
            palette::show(ctx, &mut self.app, &mut self.palette);
            self.app.set_lane_view(None);
        }
        self.debug_drawer.show(ctx);
        perf_probe::probe_end!(overlays);
    }
}
