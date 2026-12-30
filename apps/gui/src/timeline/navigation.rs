use super::*;

use dawsu_application::wheel::{WheelAction, WheelKeys};

/// How much of the view one wheel notch pans (FIX-05: 15-20%).
const PAN_PER_NOTCH: f32 = 0.175;

/// The px one step of the wheel scrolls, and the px it pans a `width` px wide timeline.
pub(crate) fn wheel_px(unit: egui::MouseWheelUnit, width: f32) -> (f32, f32) {
    match unit {
        egui::MouseWheelUnit::Point => (1.0, 1.0),
        egui::MouseWheelUnit::Line => (40.0, width * PAN_PER_NOTCH),
        egui::MouseWheelUnit::Page => (width, width),
    }
}

impl Frame<'_, '_> {
    pub(super) fn navigate(&mut self, ui: &mut egui::Ui, view: &mut View) -> Navigation {
        let app = self.app;
        let song = self.song;
        let playhead_ms = self.playhead_ms;
        let keys = &self.keys;
        let response = &self.response;
        let actions = &mut self.actions;
        let Layout {
            rect,
            time_left,
            slider_drawer_h,
            overview_grip,
            song_splitter_active,
            overview,
            volume_lane,
            lower_grip,
            main,
            song_row,
            slider_drawer_rect,
            lanes,
            max_scroll,
            width,
            zoom_cap,
            ..
        } = self.layout;
        if let Some(g) = crate::timeline_paint::take_wave_gain_wheel(ui, song_row, app.wave_gain()) {
            actions.push(Action::WaveGain(g));
        }

        // Ctrl+Alt+wheel over the lane headers cycles that lane's colour (down: the next swatch);
        // Ctrl+wheel zooms.
        let mut header_wheel = None;
        // The timeline takes the wheel anywhere over its rect, also over its own child widgets (the
        // lane scroll bar, volume handles) that would otherwise un-hover `response` (FIX-05).
        let over_timeline = ui.rect_contains_pointer(rect);
        if over_timeline {
            let hover = ui.input(|i| i.pointer.hover_pos());
            let on_mixer = view.mixer && hover.is_some_and(|p| volume_lane.contains(p));
            // One wheel notch is one step: read the raw wheel events, not the (possibly smoothed) zoom.
            let notch = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::MouseWheel { delta, modifiers, .. } if (modifiers.ctrl || modifiers.command) && delta.y != 0.0 => Some(delta.y),
                    _ => None,
                })
            });
            if on_mixer {
                // The docked Mixer owns wheel gestures over its canvas (horizontal scroll, fader fine step).
            } else if hover.is_some_and(|p| p.x < time_left) {
                let alt_step = ui.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::MouseWheel { delta, modifiers, .. } => header_layout::header_wheel_step(*modifiers, delta.y),
                        _ => None,
                    })
                });
                header_wheel = hover.filter(|p| p.y >= lanes.top() && p.y < lanes.bottom()).zip(alt_step).map(|(p, step)| (p.y, step));
                // A plain wheel over the lane names scrolls the rows, as over the lanes (Tauri's column scrolls).
                if notch.is_none() && keys.is_none() {
                    let dy: f32 = ui.input(|i| {
                        i.events
                            .iter()
                            .filter_map(|e| match e {
                                egui::Event::MouseWheel { unit, delta, modifiers, .. } if !(modifiers.ctrl || modifiers.command) => {
                                    Some(delta.y * if matches!(unit, egui::MouseWheelUnit::Line) { 40.0 } else { 1.0 })
                                }
                                _ => None,
                            })
                            .sum()
                    });
                    view.row_scroll -= dy;
                }
            } else if keys.as_ref().is_some_and(|k| k.roll.wants_wheel()) || view.vol_handles.is_active() || view.volume_line.is_dragging() {
                // A velocity ramp or volume smart-handle drag is active: leave the wheel alone (M5).
            } else {
                // The preset's wheel gestures, or the user's own (`status::wheel_action`): DAW zooms
                // with Ctrl, steps the snap with Alt and pans with Shift; osu! seeks with the plain
                // wheel, zooms with Alt and steps the snap with Ctrl.
                // Panning takes its own step: a wheel notch (a line) pans 17.5% of the view, as DAWs page
                // by a share of the view; trackpad points pan 1:1.
                let wheel = ui.input(|i| {
                    i.events.iter().fold((0.0f32, 0.0f32, egui::Vec2::ZERO, egui::Modifiers::NONE), |(dx, dy, pan_px, m), e| match e {
                        egui::Event::MouseWheel { unit, delta, modifiers, .. } => {
                            let (per, pan_per) = wheel_px(*unit, width);
                            (dx + delta.x * per, dy + delta.y * per, pan_px + *delta * pan_per, *modifiers)
                        }
                        _ => (dx, dy, pan_px, m),
                    })
                });
                let (dx, dy, pan_px, mods) = wheel;
                let ctrl = mods.ctrl || mods.command;
                // Over the keysound roll the plain wheel and Ctrl+Shift+wheel are the roll's.
                let roll_owns = keys.is_some() && ((!ctrl && !mods.shift && !mods.alt) || (ctrl && mods.shift));
                if (dx != 0.0 || dy != 0.0) && !roll_owns {
                    let osu = app.preferences().key_preset == "osu!" || app.live_sync_osu_scroll_active();
                    // A trackpad swipe is never purely horizontal: its dominant axis decides.
                    let horizontal = dx.abs() > dy.abs();
                    let held = WheelKeys::held(ctrl, mods.shift, mods.alt);
                    let action = match crate::status::wheel_action(app, osu, held) {
                        _ if horizontal && held != WheelKeys::CtrlShift => WheelAction::Pan,
                        // Lanes that all fit have nothing to scroll.
                        WheelAction::ScrollLanes if keys.is_none() && max_scroll == 0.0 => WheelAction::Pan,
                        action => action,
                    };
                    // egui's wheel is positive turning up, the browser's deltaY negative.
                    let up = dy > 0.0;
                    if action == WheelAction::LaneHeight {
                        // Lane height, a step of 1.15 per notch (Tauri `flushWheel` rows).
                        actions.push(Action::RowHeight(crate::popovers::step_lane_height(app.row_height(), if up { 1.15 } else { 1.0 / 1.15 })));
                    } else if action == WheelAction::Snap {
                        // Like osu!lazer: step through the snap's group, up finer, stopping at either end.
                        // Snap mode Objects has no divisor to step: the wheel leaves it as it is.
                        if let Some(document) = app.document().filter(|d| !crate::grid::objects_mode(d)) {
                            let (beats, divisor) = (document.composer.spacing.beats(), document.composer.spacing.divisions());
                            let group = crate::snap::next_group(view.snap_group, beats, divisor);
                            view.snap_group = Some(group);
                            if let Some((b, d)) = crate::snap::step_spacing(Some(group), beats, divisor, up) {
                                actions.push(Action::Snap(b, d));
                            }
                        }
                    } else if action == WheelAction::Zoom {
                        let x = ui.input(|i| i.pointer.hover_pos()).map_or(0.0, |p| p.x - time_left);
                        crate::follow_ui::zoom_timeline(view, x, width, playhead_ms, (-f64::from(dy) * 0.0075).exp(), zoom_cap);
                    } else if action == WheelAction::Pan {
                        view.start_ms -= f64::from(if horizontal { pan_px.x } else { pan_px.y }) * view.ms_per_px;
                        actions.push(Action::TimelineInteract);
                    } else if matches!(action, WheelAction::Seek | WheelAction::SeekFar) {
                        actions.push(Action::Command(match (up, action == WheelAction::SeekFar) {
                            (true, false) => "seekBack",
                            (true, true) => "seekBackFar",
                            (false, false) => "seekForward",
                            (false, true) => "seekForwardFar",
                        }));
                    } else if action == WheelAction::ScrollLanes && keys.is_none() {
                        view.row_scroll -= dy;
                    }
                }
            }
        }
        // A middle-button drag that starts over the time area pans the view (time and lanes).
        let (middle_pressed, middle_down, press_at, delta) =
            ui.input(|i| (i.pointer.button_pressed(egui::PointerButton::Middle), i.pointer.middle_down(), i.pointer.press_origin(), i.pointer.delta()));
        if middle_pressed && over_timeline && press_at.is_some_and(|p| p.x >= time_left && main.contains(p)) {
            view.middle_panning = true;
        }
        if !middle_down {
            view.middle_panning = false;
        } else if view.middle_panning && delta != egui::Vec2::ZERO {
            view.start_ms -= f64::from(delta.x) * view.ms_per_px;
            view.row_scroll -= delta.y;
            if delta.x != 0.0 {
                actions.push(Action::TimelineInteract);
            }
        }
        crate::follow_ui::detect_timeline_canvas_press(ui, response.hovered(), rect, time_left, actions);
        let roll_dragging = keys.as_ref().is_some_and(|k| k.roll.has_active_stroke());
        let over_slider_drawer = !view.ruler_scrubbing
            && slider_drawer_h > 0.5
            && ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos())).is_some_and(|p| slider_drawer_rect.contains(p));
        let wave_controls = view.show_waveform && !app.active_waveform().is_empty();
        let over_wave_control = !view.ruler_scrubbing && wave_controls && crate::timeline_paint::over_wave_gain_control(ui, song_row);
        let allow_song_click = !song_splitter_active && !view.ruler_scrubbing && !view.pressing && !app.is_busy() && !over_wave_control;
        crate::song_objects_ui::sync_selected_song_points(view, app);
        let song_obj_clicked = keys.is_none()
            && crate::song_objects_ui::hit_test_song_object_click(ui, app, song_row, time_left, main.right(), view, song, allow_song_click, actions);
        let ruler_blocked = song_splitter_active
            || over_slider_drawer
            || over_wave_control
            || song_obj_clicked
            || view.pressing
            || view.vol_handles.is_active()
            || view.volume_line.is_dragging()
            || roll_dragging;
        let ruler_band = Rect::from_min_max(Pos2::new(time_left, main.top()), Pos2::new(main.right(), main.top() + RULER_H));
        crate::cycle_ruler::update_cycle_band(ui, app, view, response.hovered(), ruler_blocked, ruler_band, &song.kiai, actions);
        crate::follow_ui::update_ruler_scrub(ui, app, view, response.hovered(), ruler_blocked, time_left, main.right(), main.top(), song_row.bottom(), actions);
        // A middle-drag pan that crosses the overview keeps panning rather than re-centring the view.
        if !song_splitter_active
            && !overview_grip
            && !lower_grip
            && !view.ruler_scrubbing
            && !view.pressing
            && !view.vol_handles.is_active()
            && !roll_dragging
            && !view.middle_panning
            && let Some(pos) = response.interact_pointer_pos().filter(|_| response.clicked() || response.dragged())
            && overview.contains(pos)
            && let Some(at) = overview_time(pos.x, time_left, overview.right() - 8.0 - time_left, song.duration_ms)
        {
            view.start_ms = at - f64::from(width) * view.ms_per_px / 2.0;
        }
        Navigation { header_wheel, wave_controls, ruler_blocked, ruler_band }
    }

    pub(super) fn scroll(&self, ui: &mut egui::Ui, view: &mut View) -> Scroll {
        let keys = &self.keys;
        let p = &self.palette;
        let Layout { row_h, main, lanes, max_scroll, .. } = self.layout;
        // The lanes scroll when they are taller than their space; rows are laid out from `rows_top`.
        view.row_scroll = view.row_scroll.clamp(0.0, max_scroll);
        let rows_top = lanes.top() - view.row_scroll;
        // The rows in view: the first and last slot. A row partly scrolled off is drawn, clipped to the
        // lanes, and takes clicks and hover on its visible part (lanes scroll pixel by pixel, as in a DAW).
        let first_slot = (view.row_scroll / row_h).floor().max(0.0) as usize;
        let last_slot = (((lanes.bottom() - rows_top) / row_h).ceil() as usize).saturating_sub(1);
        // The scroll bar at the lanes' right edge (drag its thumb).
        // It shrinks to leave the scroll bar 28 px on short lanes, and hides below 32 px.
        let slider_h = crate::zoom_sliders::LANE_SLIDER.y.min(lanes.height() - 28.0);
        let lane_slider = (keys.is_none() && slider_h >= 32.0)
            .then(|| Rect::from_min_max(Pos2::new(main.right() - crate::zoom_sliders::LANE_SLIDER.x, lanes.bottom() - slider_h), lanes.right_bottom()));
        let bar_bottom = lane_slider.map_or(lanes.bottom(), |r| (r.top() - 2.0).max(lanes.top()));
        let scrollbar = Rect::from_min_max(Pos2::new(main.right() - 8.0, lanes.top()), Pos2::new(main.right(), bar_bottom));
        let mut thumb = None;
        if max_scroll > 0.0 && keys.is_none() {
            let thumb_h = (scrollbar.height() * lanes.height() / (lanes.height() + max_scroll)).max(24.0).min(scrollbar.height());
            let travel = (scrollbar.height() - thumb_h).max(1.0);
            let bar = ui.interact(scrollbar, ui.scope_id().with("lane-scroll"), Sense::drag());
            if bar.dragged() {
                view.row_scroll = (view.row_scroll + bar.drag_delta().y * max_scroll / travel).clamp(0.0, max_scroll);
            }
            let thumb_top = lanes.top() + view.row_scroll / max_scroll * travel;
            // Painted after the rows, which would cover it.
            thumb = Some((
                Rect::from_min_max(Pos2::new(scrollbar.left() + 2.0, thumb_top), Pos2::new(scrollbar.right() - 1.0, thumb_top + thumb_h)),
                if bar.hovered() || bar.dragged() { p.text } else { p.muted },
            ));
        }
        Scroll { rows_top, first_slot, last_slot, lane_slider, scrollbar, thumb }
    }

    pub(super) fn lane_drops(&mut self, ui: &mut egui::Ui, view: &mut View, scroll: &Scroll) -> Vec<usize> {
        let app = self.app;
        let lanes_data = self.lanes_data;
        let song = self.song;
        let keys = &self.keys;
        let actions = &mut self.actions;
        let Layout { rect, row_h, time_left, song_splitter_active, main, lanes, width, .. } = self.layout;
        let Scroll { rows_top, first_slot, last_slot, .. } = *scroll;
        // Record lane drop geometry and handle Browser SampleDrag, OS audio hover, and lane drag-reorder.
        view.drop_geom = crate::timeline_dnd::LaneDropGeometry {
            timeline: rect,
            outer: Rect::from_min_max(Pos2::new(rect.left(), lanes.top()), main.max),
            time_left,
            rows_top,
            row_h,
            first_slot,
            last_slot,
        };
        let picked_rows = crate::lane_select::selected_rows(app);
        if keys.is_none() {
            let merge_overlay = view.cache.set_merges.as_ref().filter(|(_, on, _)| *on).map(|c| &c.2);
            crate::timeline_dnd::handle_browser_sample_drop(ui, &view.drop_geom, lanes_data, actions);
            crate::timeline_dnd::paint_os_audio_hover(ui, &view.drop_geom, lanes_data, app.drum_row_groups().is_some());
            crate::timeline_dnd::handle_lane_reorder(
                ui,
                &view.drop_geom,
                lanes_data,
                &mut view.lane_reorder,
                !song_splitter_active && !app.is_busy() && !view.pressing,
                app.drum_row_groups().is_some(),
                &picked_rows,
                merge_overlay,
                actions,
            );
            let folders_on = !song_splitter_active && !app.is_busy() && app.drum_row_groups().is_none() && !view.pressing && view.lane_reorder.is_none();
            crate::folder_dnd::handle_folder_reorder(ui, &view.drop_geom, lanes_data, &mut view.folder_drag, folders_on, actions);
        } else {
            view.lane_reorder = None;
            view.folder_drag = None;
        }
        // An empty HS difficulty has no useful end until the song is decoded.
        // Preserve its saved viewport, then clamp to the actual song length.
        if app.is_song_loading() {
            view.start_ms = view.start_ms.clamp(MIN_START_MS, song.duration_ms.max(600_000.) * 10.);
        } else {
            view.clamp_start(song.duration_ms, width);
        }
        picked_rows
    }
}
