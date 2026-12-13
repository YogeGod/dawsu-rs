//! The editor screen body (P3-02b SCR-1a step 0): ribbon, status bar, workspace zones and the
//! editor central panel with its timeline asks, moved out of `lib.rs` unchanged.

use crate::*;

impl Native {
    /// Draws the editor body under the top bar and runs its asks.
    pub(crate) fn show_editor(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, path: &Option<PathBuf>, other_modal: bool) {
        // Edge-pinned compact/full workspace ribbon (Wave 2 W2-Q4).
        let mixer_active = self.mixer.open && self.app.preferences().show_controller;
        crate::perf_probe::probe!(ribbon_probe = "editor.ribbon");
        let ribbon_ask = crate::ribbon::show(
            ui,
            crate::ribbon::RibbonCtx {
                app: &mut self.app,
                scene: self.scene.as_ref(),
                drums: &mut self.drums,
                drum_view: self.drum_view.as_ref(),
                drum_ui: &mut self.drum_ui,
                keys_mode: &mut self.keys_mode,
                snap_group: self.view.snap_group,
                lanes: &self.lanes,
                lane_options: &mut self.lane_options,
                follow: &mut self.follow,
                roll: &mut self.roll,
                color_popover: &mut self.color_popover,
                mixer_active,
            },
        );
        crate::perf_probe::probe_end!(ribbon_probe);
        crate::perf_probe::probe!(status_probe = "editor.status");
        if ribbon_ask.entered_keysounds {
            self.roll_for = None;
        }
        if ribbon_ask.lanes_changed {
            self.token = None;
        }
        if ribbon_ask.toggle_mixer {
            if mixer_active {
                self.mixer.open = false;
            } else {
                if !self.app.preferences().show_controller {
                    self.app.update_preferences(|pr| pr.show_controller = true);
                    self.app.save_preferences();
                }
                self.mixer.open();
            }
        }
        // The status bar, with the hover hints for where the pointer is (Tauri `hintZoneFromTarget`).
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let right_tab = workspace_zones::RightZoneTab::from_pref(&self.app.preferences().right_zone_tab);
        let zone = workspace_zones::hover_zone(pointer, self.mixer_rect, self.zones, right_tab);
        // Match the top bar.
        let asked = egui::Panel::bottom("status")
            .exact_size(32.0)
            .frame(egui::Frame::new().fill(theme::palette().chrome).inner_margin(egui::Margin::symmetric(12, 0)))
            .show(ui, |ui| status::show(ui, &mut self.app, self.scene.as_ref(), zone, &mut self.musical_typing))
            .inner;
        if let Some(status::Ask::Audio) = asked {
            self.prefs.show_tab("audio");
        }
        crate::perf_probe::probe_end!(status_probe);
        crate::perf_probe::probe!(zones_probe = "editor.zones");
        // Cubase 3-Zone side panels: Left Inspector + tabbed Right Zone (Media | History | Bookmarks | Difficulty).
        let zone_outcome = workspace_zones::show(
            ui,
            workspace_zones::ZoneContext {
                app: &mut self.app,
                scene: self.scene.as_ref(),
                lanes: &self.lanes,
                inspector: &mut self.inspector,
                browser: &mut self.browser,
                roll: &mut self.roll,
                preview: &mut self.preview,
                map_preview: self.map_preview,
                preview_window: &mut self.preview_window,
                mode: inspector::InspectorMode::from_flags(self.keys_mode, self.drum_view.as_ref().is_some_and(|v| v.enabled)),
                sizes: &mut self.view.sizes,
            },
        );
        if self.zones.right_zone.is_some() && zone_outcome.rects.right_zone.is_none() {
            self.app.cancel_media_preview();
            self.browser.row_focused = false;
        }
        self.zones = zone_outcome.rects;
        crate::perf_probe::probe_end!(zones_probe);
        match zone_outcome.inspector_ask {
            Some(inspector::Ask::Generate) => self.generate.open(&self.app),
            Some(inspector::Ask::NewDifficulty) => self.app.command("newDiff"),
            Some(inspector::Ask::Copy) => {
                if !self.app.is_busy()
                    && let Some(scene) = self.scene.as_ref()
                {
                    self.copy = copy_dialog::CopyDialog::start(scene);
                }
            }
            Some(inspector::Ask::MergeSettings) => self.inspector.open_merge_settings(&self.app),
            Some(inspector::Ask::TrackColor { keys, label, current, at }) => {
                self.color_popover.open_at(ctx, at, color_popover::ColorTarget::HitsoundTracks { keys, label, current })
            }
            None => {}
        }
        match zone_outcome.track_ask {
            Some(inspector_track_header::TrackHeaderAsk::PlaceSoundSet) => self.sound_sets.open_place(&self.app),
            Some(inspector_track_header::TrackHeaderAsk::SaveSoundSet) => self.sound_sets.open_save(),
            Some(inspector_track_header::TrackHeaderAsk::OpenDrumMap) => self.drum_ui.setup = true,
            Some(inspector_track_header::TrackHeaderAsk::ResetLaneColor(keys)) => {
                color_popover::set_lanes_color(&mut self.app, &mut self.drums, self.scene.as_ref(), &keys, None)
            }
            None => {}
        }
        self.view.mixer = self.mixer.open && self.app.preferences().show_controller;
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // The Base and difficulty strip above the timeline (Tauri `BaseDiffStrip`), visible across Hitsounds, Drums, and Keysounds.
            crate::perf_probe::probe!(strip_probe = "editor.strip");
            if let Some(scene) = self.scene.as_ref() {
                match strip::show(ui, scene, self.app.is_busy(), self.app.shared_base_enabled(), &self.strip_matched) {
                    Some(strip::Ask::Open(path)) => self.app.request_open(path),
                    Some(strip::Ask::Studio) => self.shared_base.show_window(),
                    // Tauri `captureBase`: ask first when a Base is already there, else capture and say how many moments.
                    Some(strip::Ask::Capture) if self.app.shared_base_status().has_base => self.shared_base.confirm(shared_base::Ask::Capture),
                    Some(strip::Ask::Capture) => toasts::show(match self.app.shared_base_capture_current() {
                        Ok(status) => toasts::Input {
                            tone: "success",
                            title: "Shared Base captured".into(),
                            body: format!("{} moments saved to Base.", status.base_moment_count),
                            ..Default::default()
                        },
                        Err(error) => toasts::Input { tone: "error", title: "Shared Base".into(), body: error, ..Default::default() },
                    }),
                    // Tauri `applyBase(false)`: 5 ms leniency, the difficulty's overrides kept.
                    Some(strip::Ask::Apply) => toasts::show(match self.app.shared_base_apply_to_current(5.0, false) {
                        Ok(r) => toasts::Input {
                            tone: "success",
                            title: "Applied Base to this difficulty".into(),
                            body: shared_base::apply_summary(r.applied_moments, r.skipped_overrides, r.unmatched_base_moments),
                            ..Default::default()
                        },
                        Err(error) => toasts::Input { tone: "error", title: "Apply Base".into(), body: error, ..Default::default() },
                    }),
                    Some(strip::Ask::ApplyAll) => self.shared_base.confirm(shared_base::Ask::ApplyAll),
                    None => {}
                }
            }
            crate::perf_probe::probe_end!(strip_probe);
            let playhead = self.app.visual_position_ms();
            let prev_follow = self.follow.mode;
            let width_px = ui.available_width() - timeline::header_width(ctx.content_rect().width());
            if let Some(scroll) = self.follow.sync_and_scroll(
                self.app.preferences().follow,
                self.app.is_playing(),
                self.app.playhead_seek_revision(),
                self.view.start_ms,
                f64::from(width_px) * self.view.ms_per_px,
                playhead,
            ) {
                // Clamp as `timeline::show` does, so its clamp never reads as a user pan that suspends Follow.
                self.view.start_ms = scroll;
                self.view.clamp_start(self.song.duration_ms, width_px);
            }
            // A row opened from the Overview, or a `Ctrl+G` jump from the transport clock: centre the playhead.
            let jumped_ms = self.transport.take_jumped_ms();
            if let Some(ms) = self.overview.centre.take().or(jumped_ms) {
                self.app.seek(ms);
                self.view.start_ms = ms - f64::from(width_px) * self.view.ms_per_px / 2.0;
                self.view.clamp_start(self.song.duration_ms, width_px);
            }
            let prev_start_ms = self.view.start_ms;
            let snap = self.scene.as_ref().map(keysounds::SnapScene::of).unwrap_or_default();
            let draw_key = self.keys_mode.then(|| "3".to_string());
            self.app.set_keysounds_playback(self.keys_mode);
            self.roll.object_lines = self.app.preferences().object_lines;
            let keys = self.keys_mode.then_some(timeline::Keys { roll: &mut self.roll, snap: &snap, draw_key: draw_key.as_deref() });
            let area = ui.available_rect_before_wrap();
            self.view.zoom_steps += self.app.take_zoom_steps();
            crate::perf_probe::probe!(timeline_probe = "editor.timeline");
            let actions = timeline::show(ui, &self.app, &self.lanes, &self.song, &mut self.view, playhead, keys, &mut self.preview.skin);
            crate::perf_probe::probe_end!(timeline_probe);
            if (self.view.start_ms - prev_start_ms).abs() > 1e-6 {
                self.follow.suspend_if_playing(self.app.is_playing());
            }
            self.mixer_rect = self.view.mixer_rect;
            crate::perf_probe::probe!(diag_probe = "editor.mixer+diagnostics");
            if let Some(mr) = self.mixer_rect {
                ui.scope_builder(egui::UiBuilder::new().max_rect(mr), |ui| {
                    ui.set_clip_rect(mr);
                    mixer::show(ui, &mut self.app, self.scene.as_ref(), &self.lanes, &mut self.mixer);
                });
            }
            // The overview row's header cell (timeline.rs: the header's width, the bottom 45 px).
            let cell = egui::Rect::from_min_max(
                egui::pos2(area.left(), area.bottom() - 45.0),
                egui::pos2(area.left() + timeline::header_width(ctx.content_rect().width()), area.bottom()),
            );
            diagnostics::show(ui, &mut self.app, self.scene.as_ref(), &mut self.ribbon, cell, self.view.sound_first);
            // The problem strip's object ticks and view frame.
            self.inspector.view = (self.view.start_ms, f64::from(area.width() - timeline::header_width(ctx.content_rect().width())) * self.view.ms_per_px);

            crate::perf_probe::probe_end!(diag_probe);
            crate::perf_probe::probe!("editor.actions");
            for action in actions {
                match action {
                    timeline::Action::Keys(roll::Ask::TrackColor { track_id, label, current, at }) => {
                        self.color_popover.open_at(ctx, at, color_popover::ColorTarget::KeysoundTrack { track_id, label, current })
                    }
                    timeline::Action::Keys(roll::Ask::ToolPicker(at)) => {
                        self.tool_picker = Some(at);
                    }
                    timeline::Action::Keys(ask) => self.roll.run(&mut self.app, ask),
                    timeline::Action::OpenMixer => {
                        if !self.app.preferences().show_controller {
                            self.app.update_preferences(|pr| pr.show_controller = true);
                            self.app.save_preferences();
                        }
                        self.mixer.open();
                    }
                    timeline::Action::CloseMixer => self.mixer.open = false,
                    timeline::Action::RampShape(shape) => self.app.set_ramp_shape(shape),
                    timeline::Action::SetVolumeLaneLineMode(on) => self.app.set_volume_lane_line_mode(on),
                    timeline::Action::ApplyVolumeLine(env) => {
                        self.app.apply_editor_volume_line(env, "Volume line");
                    }
                    timeline::Action::TimelineInteract => self.follow.suspend_if_playing(self.app.is_playing()),
                    timeline::Action::Seek(ms) => self.app.seek_timeline(ms),
                    timeline::Action::Ruler { gesture, from, to, bypass } => gesture.apply(&mut self.app, from, to, bypass),
                    timeline::Action::Snap(divisor) => {
                        // The wheel keeps snap on or off and its mode, as the Tauri `stepWheelSnap` does.
                        if let Some((on, mode)) = self.app.document().map(|d| (d.composer.snap_enabled, d.composer.snap_mode)) {
                            self.app.set_snap_options(on, 1, divisor, mode);
                        }
                    }
                    timeline::Action::Command(id) => self.app.command(id),
                    timeline::Action::RowHeight(height) => self.app.set_row_height(height),
                    timeline::Action::WaveGain(gain) => self.app.set_wave_gain(gain),
                    timeline::Action::SongHeight(height) => {
                        let clamped = timeline_ux::clamp_song_height(height);
                        self.view.song_height = clamped;
                        self.app.update_preferences(|pr| pr.song_bar_height = clamped);
                        self.app.save_preferences();
                    }
                    timeline::Action::SetGuideDifficulty(choice) => self.app.set_guide_choice(choice),
                    timeline::Action::AddLayer(row) => {
                        // As Tauri's lane `add_layer`: the lane becomes active, then Add numbered layer runs.
                        if !self.app.is_busy() {
                            self.app.set_active_lane(row);
                            self.app.command("addNumberedLayer");
                        }
                    }
                    timeline::Action::RemoveLane(key) => self.remove_lane(&key),
                    timeline::Action::ReorderFolders(order) => {
                        if let Err(error) = self.app.reorder_folders(order) {
                            self.app.set_error(Some(error))
                        }
                    }
                    timeline::Action::Refused(why) => self.app.set_status(why),
                    timeline::Action::AuditionLane(row) => {
                        if let Some(lane) = self.app.document().and_then(|d| d.composer.lanes.get(row).cloned()) {
                            self.app.audition(&lane)
                        }
                    }
                    timeline::Action::RemoveSelectedLanes => self.bulk_delete = lane_select::BulkDelete::for_selection(&self.app),
                    timeline::Action::HeaderMix { row, mute } => {
                        if let Some(lane) = self.app.document().and_then(|d| d.composer.lanes.get(row).cloned()) {
                            self.app.mix_from_header(lane, if mute { "mute" } else { "solo" })
                        }
                    }
                    timeline::Action::LaneMenu { row, at } => {
                        if let (Some(lane), Some(map)) = (self.lanes.rows.get(row), path.clone())
                            && !other_modal
                            && !self.app.is_busy()
                            && !self.app.is_stroke_open()
                        {
                            self.lane_menu.open = Some((lane_menu::Target { map, source_key: lane.source_key.clone() }, at));
                        }
                    }
                    timeline::Action::ToggleFolder(group) => {
                        let mut layout = self.app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
                        if !layout.collapsed_folders.remove(&group) {
                            layout.collapsed_folders.insert(group);
                        }
                        let saved = self.app.set_lane_layout(layout).and_then(|()| self.app.save_session());
                        if let Err(error) = saved {
                            self.app.set_error(Some(error));
                        }
                    }
                    timeline::Action::FolderColor { group, at } => {
                        if !other_modal && !self.app.is_busy() && !self.app.is_stroke_open() {
                            self.color_popover.open_at(
                                ctx,
                                at,
                                color_popover::ColorTarget::SampleFolder {
                                    label: lanes::folder_name(&group).to_owned(),
                                    current: self.lanes.folder_colours.get(&group).cloned(),
                                    group,
                                },
                            );
                        }
                    }
                    timeline::Action::FolderMenu { group, at } => {
                        if !other_modal && !self.app.is_busy() && !self.app.is_stroke_open() {
                            self.folder_menu.open_at(ctx, group, at);
                        }
                    }
                    timeline::Action::OpenSliderBodyPopover { object, at } => {
                        if !other_modal
                            && !self.app.is_busy()
                            && !self.app.is_stroke_open()
                            && let Some(body_index) = self.app.slider_body_for_object(object)
                        {
                            self.slider_popover.open_at(ctx, body_index, at, self.app.document_generation());
                        }
                    }
                    timeline::Action::SelectSongObject { object, shift } => {
                        self.app.select_song_object(object, shift);
                    }
                    timeline::Action::ToggleSliderSamplesDrawer => {
                        let next = !self.app.preferences().slider_samples_drawer_open;
                        self.app.set_slider_samples_drawer_open(next);
                    }
                    timeline::Action::ToggleSliderSlideLane { body_index, set } => {
                        if let Err(error) = self.app.toggle_slider_slide_lane(body_index, set) {
                            self.app.set_error(Some(error));
                        }
                    }
                    timeline::Action::ToggleSliderWhistleLane { body_index, set } => {
                        if let Err(error) = self.app.toggle_slider_whistle_lane(body_index, set) {
                            self.app.set_error(Some(error));
                        }
                    }
                    timeline::Action::ToggleFamily(family) => {
                        // The fold is kept with the lane layout, as Tauri's `saveLaneLayout` keeps it.
                        let mut layout = self.app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
                        if !layout.collapsed_families.remove(&family) {
                            layout.collapsed_families.insert(family);
                        }
                        let saved = self.app.set_lane_layout(layout).and_then(|()| self.app.save_session());
                        if let Err(error) = saved {
                            self.app.set_error(Some(error));
                        }
                    }
                    timeline::Action::ToggleVst(row) => {
                        // As Tauri's `toggle_lane`: the drum map goes to the app first.
                        self.drums.sync_app(&mut self.app);
                        if let Err(error) = self.app.toggle_drum_vst_lane(row) {
                            self.app.set_error(Some(error));
                        }
                    }
                    timeline::Action::Pointer { phase, ms, row, x, y, right, clicks, visible_rows, value, volume_lanes } => {
                        // A held tool key takes its tool before the stroke starts, and gives it back once
                        // the stroke ends (Tauri `notifyStrokeStart`, `notifyStrokeEnd`).
                        if phase == dawsu_application::PointerPhase::Down {
                            self.stroke = true;
                            self.quasimode.stroke_start(&mut quasimode::AppHost { app: &mut self.app, dragging: true });
                            self.app.set_viewport(self.view.start_ms, 1.0 / self.view.ms_per_px, self.app.row_height());
                        }
                        tools::pointer(&mut self.app, phase, ms, row, (x, y), right, clicks, ctx.input(|i| i.modifiers), (&visible_rows, &volume_lanes), value);
                        if matches!(phase, dawsu_application::PointerPhase::Up | dawsu_application::PointerPhase::Cancel) {
                            self.stroke = false;
                            self.quasimode.stroke_end(&mut quasimode::AppHost { app: &mut self.app, dragging: false });
                        }
                    }
                    timeline::Action::MomentVolume { ms, value, lanes } => {
                        self.app.set_moment_volume_at_scoped(ms, value, Some(&lanes));
                    }
                    timeline::Action::VolumeTransform(act) => match act {
                        volume_handles::TransformAction::Begin { mode, lanes } => {
                            self.app.begin_volume_transform(mode, Some(&lanes));
                        }
                        volume_handles::TransformAction::Update { mode, delta_v } => {
                            self.app.update_volume_transform(mode, delta_v);
                        }
                        volume_handles::TransformAction::Finish => self.app.finish_volume_transform(),
                        volume_handles::TransformAction::Cancel => self.app.cancel_volume_transform(),
                    },
                    timeline::Action::VolumeMarquee { from_ms, to_ms, rows, additive } => {
                        self.app.select_box(from_ms, to_ms, &rows, additive, None);
                    }
                    timeline::Action::SelectLane { members, click, shown } => lane_select::apply(&mut self.app, &members, click, &shown),
                    timeline::Action::Colour { keys, colour } => {
                        color_popover::set_lanes_color(&mut self.app, &mut self.drums, self.scene.as_ref(), &keys, colour.as_deref())
                    }
                    timeline::Action::OpenTrackColor { keys, label, current, at } => {
                        self.color_popover.open_at(ctx, at, color_popover::ColorTarget::HitsoundTracks { keys, label, current })
                    }
                    // Mute and solo toggle the lane as the Tauri lane headers do, then the rows show it.
                    // Mute and solo the row's lanes together, as the Tauri lane headers do (`mix_lanes`).
                    timeline::Action::RowMix { keys, mute } => {
                        let lanes = keys.iter().filter_map(|k| dawsu_application::presentation::lane_by_key(&self.app, k).ok()).collect();
                        self.app.mix_row_from_header(lanes, if mute { "mute" } else { "solo" });
                    }
                    timeline::Action::Mute(keys) => mix(&mut self.app, &keys, "mute"),
                    timeline::Action::Solo(keys) => mix(&mut self.app, &keys, "solo"),
                    timeline::Action::DrumSetup(_) => self.drum_ui.setup = true,
                    timeline::Action::AddLane => self.add_lane.open(&mut self.app),
                    timeline::Action::ShowDefaultLanes => {
                        let shown = self
                            .app
                            .document()
                            .map(|d| d.path.clone())
                            .ok_or_else(|| "Open a difficulty first.".to_string())
                            .and_then(|map| self.app.show_default_skin_lanes(&map));
                        if let Err(error) = shown {
                            self.app.set_error(Some(error));
                        }
                    }
                    timeline::Action::Fit => {
                        self.follow.suspend_if_playing(self.app.is_playing());
                        self.fit_timeline(ctx);
                    }
                    timeline::Action::Toggle(id) => {
                        let on = menus::toggle(&self.app, id).unwrap_or(false);
                        menus::set_toggle(&mut self.app, id, !on);
                    }
                    timeline::Action::SongSolo(on) => self.app.set_song_solo(on),
                    timeline::Action::Stem(action) => match action {
                        timeline_ux::StemAction::Toggle => {
                            if self.app.has_drum_stem() {
                                self.app.toggle_monitor_stem();
                            } else {
                                self.stem_window.show();
                            }
                        }
                        timeline_ux::StemAction::Monitor(on) => {
                            if self.app.has_drum_stem() && self.app.is_monitoring_stem() != on {
                                self.app.toggle_monitor_stem();
                            }
                        }
                        timeline_ux::StemAction::OpenSeparateWindow => self.stem_window.show(),
                        timeline_ux::StemAction::AttachFile => self.pick_and_attach_drum_stem(),
                    },
                    timeline::Action::DropSample { row, drag } => {
                        let lane = self.scene.as_ref().and_then(|s| s.lanes.get(row)).map(|l| (l.source_key.clone(), l.can_replace));
                        let map = self.app.document().map(|d| d.path.clone());
                        // The backend replaces the active lane's sample, so the lane under the drop is made active
                        // first, as Tauri's drop does.
                        if lane.as_ref().is_some_and(|(_, can_replace)| *can_replace) {
                            self.app.set_active_lane(row);
                        }
                        let set = match (map, browser::drop_action(&drag, lane.as_ref().map(|(k, c)| (k.as_str(), *c)))) {
                            (Some(map), Some(drop)) => browser::apply_drop(&mut self.app, &mut self.browser, &map, drop),
                            _ => Ok(()),
                        };
                        if let Err(error) = set {
                            self.app.set_error(Some(error));
                        }
                    }
                    timeline::Action::DropNewLaneSample { drag } => {
                        // Same checks and "Start at hit" cut as a drop on a lane.
                        if let Some(map) = self.app.document().map(|d| d.path.clone())
                            && drag.library
                        {
                            match browser::drag_source(&self.app, &drag) {
                                Ok(source) => {
                                    browser::imports::queue(&mut self.app, &mut self.browser, map, vec![source], browser::imports::ImportThen::AddLane)
                                }
                                Err(error) => self.app.set_error(Some(error)),
                            }
                        }
                    }
                    timeline::Action::DropSamples { replace_row, drags } => {
                        if let Some(map) = self.app.document().map(|d| d.path.clone()) {
                            let replace = replace_row.and_then(|row| {
                                let can_replace = self.scene.as_ref().and_then(|s| s.lanes.get(row)).is_some_and(|l| l.can_replace);
                                if can_replace {
                                    self.app.set_active_lane(row);
                                    self.app.document().and_then(|d| d.composer.lanes.get(row).cloned())
                                } else {
                                    None
                                }
                            });
                            let mut sources = Vec::new();
                            let mut first_err: Option<String> = None;
                            for drag in &drags {
                                match browser::drag_source(&self.app, drag) {
                                    Ok(source) => sources.push(source),
                                    Err(err) if first_err.is_none() => first_err = Some(err),
                                    Err(_) => {}
                                }
                            }
                            if sources.is_empty() {
                                if let Some(err) = first_err {
                                    self.app.set_error(Some(err));
                                }
                            } else {
                                // "Start at hit" cuts on a worker; the lanes change when it is done.
                                let then = browser::imports::ImportThen::AddLanes { replace };
                                browser::imports::queue(&mut self.app, &mut self.browser, map, sources, then);
                            }
                        }
                    }
                    timeline::Action::ReorderLanes { moving_keys, target_key, after } => {
                        let drum_rows = self.scene.as_ref().and_then(|s| s.drum_rows.as_deref()).filter(|_| self.drum_view.as_ref().is_some_and(|v| v.enabled));
                        if let Some(rows) = drum_rows {
                            let moves =
                                self.scene.as_ref().map(|s| timeline_dnd::drum_rows_moves(rows, s, &moving_keys, &target_key, after)).unwrap_or_default();
                            for (from_index, to_index) in moves {
                                drums::act(&mut self.app, &mut self.drums, dawsu_application::drum_view::DrumMapAction::MoveRow { from_index, to_index });
                            }
                        } else {
                            timeline_dnd::commit_lanes_reorder(&mut self.app, self.scene.as_ref(), &moving_keys, &target_key, after);
                        }
                    }
                }
            }
            if self.follow.mode != prev_follow {
                ctx.request_repaint();
            }
        });
    }

    /// Dispatches `Ctrl+K` VST3 kit modals (`makeHitsoundPack` / `rebuildFromInstrument`) with
    /// Editor-mode and loaded-VST3 guards.
    pub(crate) fn open_vst3_kit_modal(&mut self, editing: bool, pack: bool) {
        if !editing || self.keys_mode || self.start.home {
            let what = if pack { "making a hitsound pack" } else { "rebuilding the drum map" };
            self.app.set_status(format!("Switch to the hitsound editor before {what}."));
            toasts::show(toasts::Input {
                tone: "warning",
                title: "Switch to the editor first".into(),
                body: format!("Leave Start, Overview, or Keysounds mode before {what}."),
                ..Default::default()
            });
            return;
        }
        if pack {
            self.drum_ui.open_pack_dialog(&mut self.app, &mut self.drums);
        } else {
            self.drum_ui.open_rebuild_dialog(&mut self.app, &mut self.drums);
        }
    }

    /// Handles a Quick Start "Show me" click: leaves Overview/Keysounds, opens the target panel or
    /// tool, and pans/seeks cleanly to a real object or problem.
    pub(crate) fn apply_quick_start_ask(&mut self, ctx: &egui::Context, ask: quick_start::QuickStartAsk) {
        if self.app.document().is_none() {
            return;
        }
        self.start.home = false;
        self.overview.screen = overview_screen::Screen::Editor;
        self.keys_mode = false;
        let seek_and_center = |this: &mut Self, ms: f64| {
            this.app.seek(ms);
            this.overview.centre = Some(ms);
            let total = ctx.content_rect().width();
            let prefs = this.app.preferences();
            let width_px = (total
                - timeline::header_width(total)
                - if prefs.show_inspector { this.view.sizes.side_widths(total).0 } else { 0.0 }
                - if prefs.show_browser { this.view.sizes.side_widths(total).1 } else { 0.0 })
            .max(200.0);
            this.view.start_ms = ms - f64::from(width_px) * this.view.ms_per_px / 2.0;
            this.view.clamp_start(this.song.duration_ms, width_px);
            ctx.request_repaint();
        };
        match ask {
            quick_start::QuickStartAsk::OpenMediaPanel => {
                self.app.update_preferences(|p| {
                    p.show_browser = true;
                    p.right_zone_tab = "media".into();
                });
                self.app.save_preferences();
            }
            quick_start::QuickStartAsk::SelectDrawTool => {
                self.app.set_tool(dawsu_editor::tools::ToolKind::Draw);
                if let Some(ms) = quick_start::first_object_target_ms(&self.song) {
                    seek_and_center(self, ms);
                }
            }
            quick_start::QuickStartAsk::OpenMixer => {
                self.app.update_preferences(|p| p.show_controller = true);
                self.app.save_preferences();
                self.mixer.open();
            }
            quick_start::QuickStartAsk::OpenDifficultyTab => {
                self.app.update_preferences(|p| {
                    p.show_browser = true;
                    p.right_zone_tab = "difficulty".into();
                });
                self.app.save_preferences();
                if let Some(ms) = quick_start::difficulty_target_ms(&self.app, self.scene.as_ref(), &self.song) {
                    seek_and_center(self, ms);
                }
            }
            quick_start::QuickStartAsk::OpenExport => {
                self.export.open = true;
            }
        }
    }
}
