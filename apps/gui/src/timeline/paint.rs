use super::*;

impl Frame<'_, '_> {
    pub(super) fn paint(&mut self, ui: &mut egui::Ui, view: &mut View, skin: &mut crate::skin::Skin, nav: &Navigation, scroll: &Scroll, input: LaneInput) {
        let app = self.app;
        let lanes_data = self.lanes_data;
        let song = self.song;
        let playhead_ms = self.playhead_ms;
        let keys = &mut self.keys;
        let response = &self.response;
        let p = &self.palette;
        let actions = &mut self.actions;
        let Layout { rect, row_h, time_left, song_splitter_active, volume_lane, main, song_row, slider_drawer_rect, lanes, width, .. } = self.layout;
        let Scroll { rows_top, .. } = *scroll;
        let Navigation { wave_controls, ruler_blocked, ruler_band, .. } = *nav;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, p.canvas);
        painter.rect_filled(Rect::from_min_max(main.min, Pos2::new(time_left, main.bottom())), 0.0, p.panel);
        painter.rect_filled(ruler_band, 0.0, p.ruler);
        painter.rect_filled(song_row, 0.0, crate::timeline_ux::blend(p.canvas, p.teal, 0.08));
        let pre_drawer_actions = actions.len();
        crate::slider_lanes::show(ui, &painter, app, view, slider_drawer_rect, time_left, actions);
        if song_splitter_active {
            actions.truncate(pre_drawer_actions);
        }
        let editor = crate::grid::editor_palette(p);
        if keys.is_none() {
            let rows_painter = painter.with_clip_rect(lanes);
            rows_painter.rect_filled(lanes, 0.0, editor.grid_bg);
            let active = app.active_lane();
            for (i, header_row) in lanes_data.header.iter().enumerate() {
                let top = rows_top + i as f32 * row_h;
                if top + row_h < lanes.top() || top > lanes.bottom() {
                    continue;
                }
                let fill = match header_row {
                    HeaderRow::Folder { .. } => p.group,
                    HeaderRow::Lane(lane) if lanes_data.grid_colour(*lane).is_none() => editor.grid_bg,
                    HeaderRow::Lane(lane) if lanes_data.rows[*lane].members.contains(&active) => editor.active_row,
                    HeaderRow::Lane(lane) if lanes_data.rows[*lane].selected.iter().any(|&s| s) => editor.alternate_row,
                    _ => editor.grid_bg,
                };
                rows_painter.rect_filled(Rect::from_min_max(Pos2::new(time_left, top), Pos2::new(main.right(), top + row_h)), 0.0, fill);
                rows_painter.hline(time_left..=main.right(), top + row_h - 0.5, Stroke::new(1.0, editor.grid));
            }
        }
        // The timing grid over the lanes and ruler, driven by the active colour scheme's grid tokens.
        let grid_marks = if let Some(spec) = app.document().map(crate::grid::Spec::of) {
            let (start, end, zoom) = (view.start_ms, view.ms_of(width), 1.0 / view.ms_per_px);
            let marks = crate::grid::lane_marks(&spec, start, end, zoom);
            let stable = keys.is_none() && spec.snap_grid && app.preferences().stable_snap_colors;
            if keys.is_none() {
                crate::grid::paint_editor_lines(&painter, lanes, &marks, time_left, &editor, stable);
            }
            crate::cycle_ruler::paint_ruler(&painter, ruler_band, &spec, view, &song.kiai, p, stable);
            marks
        } else {
            Vec::new()
        };
        crate::cycle_ruler::paint_cycle_band(ui, &painter, ruler_band, lanes, app, view, time_left, p);
        painter.hline(time_left..=main.right(), main.top() + RULER_H - 0.5, Stroke::new(1.0, p.border));
        let shown_marks =
            app.document().map_or(&[][..], |d| crate::bookmark_pins::visible(d.bookmarks(), view.ms_of(-8.0), view.ms_of(main.right() - time_left + 8.0)));
        crate::bookmark_pins::paint_pins(&painter.with_clip_rect(ruler_band), ruler_band, shown_marks, |ms| time_left + view.x_of(ms), p.accent);
        let on_pin = crate::bookmark_pins::hover_pin(ui, ruler_band, shown_marks, |ms| time_left + view.x_of(ms));
        if !on_pin && !ruler_blocked && response.hovered() && !view.ruler_scrubbing {
            crate::cycle_ruler::kiai::hover(ui, ruler_band, view, &song.kiai);
        }

        // The ruler's corner in the lane column: the column's name and the lane buttons.
        let tools = Rect::from_min_max(Pos2::new(rect.left(), main.top()), Pos2::new(time_left, main.top() + RULER_H));
        corner::show(ui, &painter, tools, keys.is_none(), actions);
        // The song row's header (Tauri `.song-row`), adapting cleanly from 44..=220 px.
        let song_head = Rect::from_min_max(Pos2::new(rect.left(), song_row.top()), Pos2::new(time_left, song_row.bottom() - 1.0));
        crate::timeline_ux::paint_song_header(ui, &painter, app, view, song_head, actions);
        crate::timeline_guide::show(
            ui,
            &painter,
            app,
            view,
            Rect::from_min_max(Pos2::new(rect.left(), slider_drawer_rect.bottom()), Pos2::new(main.right(), lanes.top())),
            time_left,
            song_splitter_active,
            actions,
        );
        // The waveform: Cubase-style min/max/RMS in drum colors, shifted by the audio offset.
        let (x_span, show) = ((time_left, width), view.show_waveform);
        let view_span = (view.start_ms, view.ms_per_px, song.duration_ms);
        // Reserve the tick strip even on hover so the waveform does not move.
        let mut wave_band = song_row;
        wave_band.min.y += 12_f32.min(song_row.height() * 0.3);
        crate::timeline_paint::paint_song_row_wave(&painter, wave_band, x_span, view_span, show, app, &mut view.cache.wave_mipmap, p.error);
        // While the song decodes the row has no waveform yet: it says so (UX review M4).
        if app.is_song_loading() {
            let at = Rect::from_center_size(Pos2::new((time_left + song_row.right()) / 2.0, song_row.center().y), egui::vec2(200.0, 20.0));
            ui.put(at, egui::Label::new(egui::RichText::new("Loading song…").color(p.muted)).selectable(false));
        }
        // The grid over the song row, on the waveform and under the objects (Tauri's order).
        if let Some(spec) = app.document().map(crate::grid::Spec::of) {
            let row_painter = painter.with_clip_rect(song_row);
            for mark in crate::grid::lane_marks(&spec, view.start_ms, view.ms_of(width), 1.0 / view.ms_per_px) {
                let grid_col = match mark.kind {
                    crate::grid::Kind::Sub(_) => p.song_grid_sub,
                    crate::grid::Kind::Beat => p.song_grid_beat,
                    _ => p.song_grid_bar,
                };
                row_painter.vline(time_left + mark.x, song_row.y_range(), Stroke::new(1.0, grid_col));
            }
        }
        song_row::paint(ui, &painter, app, song, view, skin, song_row, lanes, time_left, wave_controls, song_splitter_active, actions);
        crate::cycle_ruler::paint_song_locators(ui, &painter, song_row, app, view, time_left, p);

        let reduced_motion = app.preferences().reduced_motion || ui.style().animation_time == 0.0;
        if let Some(keys) = keys.as_mut() {
            // Keysounds mode: the track list and keys, the roll and the velocity lane.
            let objects = object_line_times(app, song);
            let roll_hovered = !view.ruler_scrubbing
                && !song_splitter_active
                && !egui::Popup::is_any_open(ui.ctx())
                && ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos())).is_some_and(|pos| {
                    let in_roll = lanes.contains(pos)
                        || volume_lane.contains(pos)
                        || (pos.x >= rect.left() && pos.x < time_left && pos.y >= lanes.top() && pos.y <= lanes.bottom());
                    in_roll && ui.ctx().layer_id_at(pos).is_none_or(|l| l.order == egui::Order::Background)
                });
            let frame = crate::roll::Frame {
                side: Rect::from_min_max(Pos2::new(rect.left(), lanes.top()), Pos2::new(time_left, lanes.bottom())),
                area: lanes,
                lower: if view.mixer { Rect::NOTHING } else { volume_lane },
                start_ms: view.start_ms,
                ms_per_px: view.ms_per_px,
                marks: &grid_marks,
                objects: &objects,
                snap: keys.snap,
                playhead_ms,
                playing: app.transport_playing(),
                reduced_motion,
                draw_key: keys.draw_key,
                roll_tool: keys.roll.tool,
                audition: app.preferences().audition,
            };
            actions.extend(crate::roll::show(ui, keys.roll, &frame, roll_hovered).into_iter().map(Action::Keys));
        }

        let pass = paint_rows::RowPass {
            picked_rows: &input.picked_rows,
            was_pressing: input.was_pressing,
            header_wheel: nav.header_wheel,
            shown_marks,
            reduced_motion,
            grid_bg: editor.grid_bg,
        };
        let (rows_painter, hover_shape) = self.paint_rows(ui, view, &painter, scroll, pass);
        self.volume_panel(ui, view, &painter, &input.volume);
        let response = &self.response;
        let p = &self.palette;
        let keys = &self.keys;
        let actions = &mut self.actions;
        let Scroll { thumb, lane_slider, scrollbar, .. } = *scroll;
        let Layout { overview, overview_grip, lower_grip, zoom_cap, .. } = self.layout;
        // Overview: sounding lanes in first-hit order and the clamped part in view.
        overview::paint(&painter, overview, view, app, song, lanes_data, playhead_ms);
        if keys.is_none()
            && !song_splitter_active
            && !lower_grip
            && !overview_grip
            && let Some(pos) = ui.input(|i| i.pointer.hover_pos())
            && !lane_slider.is_some_and(|r| r.contains(pos))
            && !(thumb.is_some() && scrollbar.contains(pos))
            && ui.ctx().layer_id_at(pos).is_none_or(|layer| layer == ui.layer_id())
            && let Some(tint) = overview::highlight(&painter, pos, view, lanes_data, overview, p.accent)
        {
            rows_painter.set(hover_shape, tint);
        }
        // The Cubase-style corner sliders (P2-02 S3): time zoom beside the overview, lane height on the
        // lanes' right edge. The time zoom keeps the playhead where it is when it is on screen.
        let strip = Rect::from_min_max(Pos2::new(overview.right(), overview.top()), rect.max);
        let steps = std::mem::take(&mut view.zoom_steps);
        let asked = crate::zoom_sliders::time_strip(ui, strip, view.ms_per_px, zoom_cap)
            .or_else(|| (steps != 0).then(|| crate::zoom_sliders::TimeAsk::Factor(crate::zoom_sliders::STEP_IN.powi(steps))));
        match asked {
            Some(crate::zoom_sliders::TimeAsk::Factor(factor)) => {
                let at = view.x_of(playhead_ms);
                crate::follow_ui::zoom_timeline(view, if (0.0..=width).contains(&at) { at } else { width / 2.0 }, width, playhead_ms, factor, zoom_cap);
            }
            Some(crate::zoom_sliders::TimeAsk::Fit) => actions.push(Action::Fit),
            None => {}
        }
        overview::paint_grip(&painter, rect, overview.top(), overview_grip, p);
        if let Some(height) = lane_slider.and_then(|r| crate::zoom_sliders::lane_slider(ui, r, row_h)) {
            actions.push(Action::RowHeight(height));
        }

        // The box-select (and Range) rectangle while the editor's tool draws one, from the press to the
        // pointer.
        let marquee = keys.is_none()
            && matches!(
                app.document().map(|d| d.composer.preview),
                Some(dawsu_editor::tools::ToolPreview::Marquee { .. } | dawsu_editor::tools::ToolPreview::RangeBand { .. })
            );
        if let (true, Some((ms, y)), Some(to)) = (marquee && view.pressing, view.press_at, view.last_pointer) {
            let from = Pos2::new(time_left + view.x_of(ms), rows_top + y);
            if from.distance(to) > 3.0 {
                let boxed = Rect::from_two_pos(from, to).intersect(lanes);
                painter.rect_filled(boxed, 0.0, p.accent.gamma_multiply(0.08));
                painter.rect_stroke(boxed, 0.0, Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
            }
        }

        // Active tool cursor icon and floating cursor tool indicator over the lanes (honoring live Alt).
        if keys.is_none()
            && !song_splitter_active
            && view.lane_reorder.is_none()
            && !egui::DragAndDrop::has_any_payload(ui.ctx())
            && response.hovered()
            && let Some(hover) = ui.input(|i| i.pointer.hover_pos())
            && lanes.contains(hover)
            && ui.ctx().layer_id_at(hover).is_none_or(|l| l.order == egui::Order::Background)
        {
            let alt = ui.input(|i| i.modifiers.alt);
            let eff = crate::timeline_ux::effective_tool(app.tool(), alt);
            if eff == dawsu_editor::tools::ToolKind::Draw {
                let snapped_ms = app.snap_playhead_ms(view.ms_of(hover.x - time_left), false);
                crate::timeline_ux::paint_draw_snap_guide(&painter, main, time_left, time_left + view.x_of(snapped_ms), p);
            }
            ui.ctx().set_cursor_icon(crate::timeline_ux::tool_cursor_icon(eff));
            crate::timeline_ux::paint_tool_cursor_badge(ui.ctx(), hover, eff, alt && app.tool() != dawsu_editor::tools::ToolKind::Draw, p);
        }

        if wave_controls {
            let audio_ms = app.active_wave_levels().map_or(song.duration_ms, |levels| levels.duration_ms);
            crate::timeline_paint::drum_guides::overlay(ui, app, view, &view.cache.wave_mipmap, song_row, lanes, audio_ms);
            if crate::timeline_paint::drum_guides::Guides::read(ui.ctx()) != Default::default()
                || ui.input(|i| i.pointer.hover_pos().is_some_and(|p| song_row.contains(p)))
            {
                crate::timeline_paint::paint_drum_legend(&painter, song_row);
            }
            if let Some(g) = crate::timeline_paint::wave_gain_control(ui, song_row, app.wave_gain()) {
                actions.push(Action::WaveGain(g));
            }
        }
        crate::timeline_ux::paint_song_bar_splitter(&painter, song_row.bottom(), rect.left(), rect.right(), song_splitter_active, p);
        crate::timeline_ux::paint_playheads(
            &painter,
            main,
            time_left,
            view,
            playhead_ms,
            app.return_position_ms(),
            app.preferences().return_on_stop,
            app.transport_playing(),
            reduced_motion,
            ui.input(|i| i.time),
            p,
        );
        if keys.is_none() {
            crate::song_objects_ui::parts::show(ui, app, song_row, view, song, actions);
        }
    }
}
