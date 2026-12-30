use super::*;

pub(super) struct RowPass<'a> {
    pub picked_rows: &'a [usize],
    pub was_pressing: bool,
    pub header_wheel: Option<(f32, i32)>,
    pub shown_marks: &'a [dawsu_editor::transport::Bookmark],
    pub reduced_motion: bool,
    pub grid_bg: egui::Color32,
}

impl Frame<'_, '_> {
    pub(super) fn paint_rows(
        &mut self,
        ui: &mut egui::Ui,
        view: &mut View,
        painter: &egui::Painter,
        scroll: &Scroll,
        pass: RowPass<'_>,
    ) -> (egui::Painter, egui::layers::ShapeIdx) {
        let app = self.app;
        let lanes_data = self.lanes_data;
        let song = self.song;
        let playhead_ms = self.playhead_ms;
        let keys = &self.keys;
        let response = &self.response;
        let p = &self.palette;
        let actions = &mut self.actions;
        let Layout { rect, header_w, row_h, time_left, main, lanes, width, .. } = self.layout;
        let Scroll { rows_top, first_slot, last_slot, thumb, .. } = *scroll;
        let RowPass { picked_rows, was_pressing, header_wheel, shown_marks, reduced_motion, grid_bg } = pass;
        // Object lines (View › Object lines, and always in Snap mode Objects): a teal line at each hit
        // object, across the lanes, as the Tauri canvas draws them; Keysounds mode has its own in the roll.
        let mut object_xs: Vec<f32> = Vec::new();
        if keys.is_none() && crate::grid::object_lines_on(app) && width > 0.0 {
            let vis_lo_ms = view.ms_of(-0.5);
            let vis_hi_ms = view.ms_of(width + 0.5);
            let times = object_line_times(app, song);
            let lo = times.partition_point(|&t| t < vis_lo_ms);
            let hi = times.partition_point(|&t| t <= vis_hi_ms).max(lo);
            for &time in &times[lo..hi] {
                let x = crate::grid::line_center(time_left + view.x_of(time), painter.pixels_per_point());
                if x >= time_left && x <= main.right() && object_xs.last().is_none_or(|&prev| x - prev >= 4.0) {
                    object_xs.push(x);
                }
            }
        }
        let object_lines = |from: f32, to: f32| {
            let line = crate::grid::object_line_colour(p);
            for &x in &object_xs {
                painter.vline(x, from..=to, Stroke::new(1.0, line));
            }
        };
        // Save problems on this difficulty: subtle 9 px amber column highlight across lanes and red
        // `#e86b72` rings around hits at those times (Tauri `canvas.js`; hidden in Sound-first mode).
        let problem_times: std::collections::HashSet<i64> = if keys.is_none() && !view.sound_first {
            let current = app.document().map(|d| d.path.as_path());
            app.output_problems()
                .iter()
                .filter(|pr| pr.time.is_finite() && current.is_some_and(|path| pr.timeline.as_path() == path))
                .map(|pr| pr.time.round() as i64)
                .collect()
        } else {
            std::collections::HashSet::new()
        };
        if !problem_times.is_empty() {
            let band_fill = egui::Color32::from_rgba_unmultiplied(245, 158, 11, 31);
            let lane_painter = painter.with_clip_rect(lanes);
            let visible_xs =
                problem_times.iter().map(|&t| time_left + view.x_of(t as f64)).filter(|&px| px >= time_left - 8.0 && px <= main.right() + 8.0).collect();
            for (lo, hi) in crate::grid::merged_problem_bands(visible_xs, 4.5) {
                lane_painter.rect_filled(Rect::from_min_max(Pos2::new(lo, lanes.top()), Pos2::new(hi, lanes.bottom())), 0.0, band_fill);
            }
        }
        object_lines(lanes.top(), lanes.bottom());
        crate::bookmark_pins::paint_guides(&painter.with_clip_rect(lanes), lanes, shown_marks, |ms| time_left + view.x_of(ms), p.accent);
        view.header_rects.clear();
        let mut diamond_batch = crate::timeline_paint::DiamondBatch::for_grid(256, painter);
        let mut custom_vol_bars: Vec<(f32, f32, f32, i32)> = Vec::new();
        let mut merge_underlines: Vec<(f32, f32, f32, f32)> = Vec::new();
        let merge_overlay = view.cache.set_merges.as_ref().filter(|(_, on, _)| *on).map(|c| &c.2);
        let hit_lighting = crate::hit_paint::HitLighting { playhead_ms, playing: app.transport_playing(), reduced_motion };
        let mut selection_ink = None;
        // Rows partly scrolled off are drawn, clipped to the lanes (header column included), so they
        // never paint or take clicks over the song row, the ruler or the volume lane.
        let rows_clip = Rect::from_min_max(Pos2::new(rect.left(), lanes.top()), lanes.max);
        let outer_clip = ui.clip_rect();
        ui.set_clip_rect(outer_clip.intersect(rows_clip));
        let rows_painter = painter.with_clip_rect(rows_clip);
        for (i, header_row) in lanes_data.header.iter().enumerate().filter(|_| keys.is_none()) {
            let painter = rows_painter.clone();
            let top = rows_top + i as f32 * row_h;
            if top + row_h <= lanes.top() {
                continue;
            }
            if top >= lanes.bottom() {
                break;
            }
            let mid = top + row_h / 2.0;
            painter.hline(rect.left()..=time_left, top + row_h - 0.5, Stroke::new(1.0, p.grid));
            let lane_index;
            let row = match header_row {
                HeaderRow::Folder { group, count } => {
                    crate::folder_dnd::paint_folder_header(ui, &painter, rect.left(), time_left, top, row_h, lanes_data, group, *count, actions);
                    crate::folder_dnd::paint_folder_timeline_lane(&painter, time_left, main.right(), top, row_h, lanes_data, group);
                    if let Some(colour) = crate::folder_dnd::cycled_folder_color(header_wheel, top, row_h, lanes_data, group) {
                        actions.push(Action::SetFolderColor { group: group.clone(), colour });
                    }
                    continue;
                }
                HeaderRow::Divider => {
                    let at = Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(time_left, top + row_h));
                    crate::lanes::paint_other_lanes(ui, &painter, at, lanes_data.others, actions);
                    continue;
                }
                HeaderRow::Drum { name, index } => {
                    if let Some((row_index, step)) =
                        header_layout::paint_unassigned_drum_header(ui, &painter, rect.left(), time_left, top, row_h, i, name, *index, header_wheel, actions)
                    {
                        actions.push(Action::CycleDrumRowColor { row_index, step });
                    }
                    continue;
                }
                HeaderRow::Lane(index) => {
                    lane_index = *index;
                    &lanes_data.rows[*index]
                }
            };
            // The header in the lane's shades (grey until the mapper picks a colour, ADR 0068), lit when
            // active or holding selected hits, with its colour strip; drawn first, so buttons stay on top.
            let shades = crate::colour::lane_shades(row.colour.as_deref());
            let active_lane = row.members.contains(&app.active_lane());
            let selected_hits = row.selected.iter().any(|&s| s);
            let active = active_lane || selected_hits;
            let header_rect = Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(time_left, top + row_h - 1.0));
            let hovered = ui.input(|i| i.pointer.hover_pos()).is_some_and(|h| header_rect.contains(h));
            view.header_rects.push((lane_index, header_rect));
            // Right-click anywhere on the header, its buttons and name included, opens the lane menu
            // (Tauri `openLaneMenu`); not under a popup or window drawn over it.
            if !was_pressing
                && let Some(at) = ui.input(|i| i.pointer.secondary_clicked().then(|| i.pointer.interact_pos()).flatten())
                && header_rect.contains(at)
                && ui.input(|i| i.pointer.press_origin()).is_none_or(|o| header_rect.contains(o))
                && ui.ctx().layer_id_at(at).is_none_or(|layer| layer == ui.layer_id())
            {
                actions.push(Action::LaneMenu { row: lane_index, at });
            }
            let header_fill = if active && row.colour.is_none() {
                let tint = if active_lane { p.accent } else { *selection_ink.get_or_insert_with(|| p.hit_selection_text(p.selected)) };
                p.panel.lerp_to_gamma(tint, if hovered { 0.23 } else { 0.14 })
            } else {
                crate::colour::colour32(
                    if active {
                        &shades.selected
                    } else if hovered {
                        &shades.hover
                    } else {
                        &shades.header
                    },
                    255,
                )
            };
            painter.rect_filled(header_rect, 0.0, header_fill);
            // A selected lane's header acts on every selected lane (P2-04 S2): colour, M/S and remove.
            let row_picked = row.members.iter().any(|m| picked_rows.contains(m));
            let colour_keys = if row_picked { crate::lane_select::picked_colour_keys(lanes_data, picked_rows) } else { row.own_colour_keys() };
            if row_picked {
                crate::lane_select::paint_selected(&painter, header_rect);
            }
            // Tauri's row start: the folder's grey spine, the lane number on the lane's strip colour, then
            // (a numbered layer aside) the tile with the lane's kind: a target for a skin sound, a file.
            let strip = crate::colour::colour32(&shades.strip, 255);
            if row.group.is_some() {
                painter.rect_filled(
                    Rect::from_min_size(header_rect.min, egui::vec2(4.0, header_rect.height())),
                    0.0,
                    if active_lane { p.accent } else { strip },
                );
            }
            if selected_hits {
                let ink = *selection_ink.get_or_insert_with(|| p.hit_selection_text(p.selected));
                painter.vline(header_rect.right() - 1.5, header_rect.y_range(), Stroke::new(3., ink));
            }
            let number = lanes_data.header[..i].iter().filter(|h| matches!(h, HeaderRow::Lane(_))).count() + 1;
            // Keep track numbers aligned across the compact and wide headers.
            let num = Rect::from_min_size(Pos2::new(rect.left() + 6.0, top), egui::vec2(24.0, header_rect.height()));
            let reveal = hovered || active || row_picked;
            painter.text(num.center(), Align2::CENTER_CENTER, number.to_string(), FontId::monospace(11.), if reveal { p.secondary } else { p.muted });
            let num_resp = ui.interact(num, ui.scope_id().with(("lane-strip", row.scene_row)), Sense::click());
            num_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Track color strip {number} {}", row.name)));
            let num_resp = num_resp.on_hover_text("Alt-click to choose lane color, Ctrl+Alt+wheel to cycle it\nDouble-click to hear the sample");
            if num_resp.double_clicked() {
                actions.push(Action::AuditionLane(row.scene_row));
            }
            if num_resp.clicked() {
                if ui.input(|i| i.modifiers.alt) {
                    actions.push(Action::OpenTrackColor {
                        keys: colour_keys.clone(),
                        label: row.name.clone(),
                        current: row.colour.clone(),
                        at: num.right_bottom(),
                    });
                } else {
                    actions.push(Action::SelectLane {
                        members: row.members.clone(),
                        click: crate::lane_select::click_of(ui),
                        shown: crate::lane_select::shown_rows(lanes_data),
                    });
                }
            }
            // Compact headers give the tile's space to the lane number and M/S.
            if header_w >= 170.0 {
                let tile = crate::lanes::lane_tile_rect(rect.left(), mid, row_h, row.layer);
                let tile_ink = if row.layer { strip.gamma_multiply(0.8) } else { strip };
                crate::lanes::paint_lane_tile(&painter, tile, row.icon, crate::colour::colour32(&shades.tile, 255), tile_ink);
                if let Some(tip) = crate::lanes::lane_tile_tip(row.icon) {
                    ui.interact(tile, ui.scope_id().with(("lane-tile", row.scene_row)), Sense::hover()).on_hover_text(tip);
                }
            }
            // The row across the timeline takes the picked colour at 8 %, 16 % when active (v3),
            // or a softer tint inherited from its coloured sample-set folder when uncoloured.
            if let Some(tint) = crate::folder_dnd::resolved_lane_timeline_tint(lanes_data.grid_colour(lane_index), row.group, lanes_data, active) {
                painter.rect_filled(Rect::from_min_max(Pos2::new(time_left, top), Pos2::new(main.right(), top + row_h)), 0.0, tint);
                object_lines(top, top + row_h);
            }
            if let Some((_, step)) = header_wheel.filter(|(y, _)| (top..top + row_h).contains(y)) {
                actions.push(Action::Colour { keys: colour_keys.clone(), colour: crate::colour::cycle_lane_colour(row.colour.as_deref(), step) });
            }
            // Mute (lit in the accent) and Solo (in the warning yellow), as Tauri's; one layout places
            // them and the header's end (−, +, fold arrow, VST), so nothing covers M or S.
            let row_merges = merge_overlay.and_then(|ov| ov.row_merges(row));
            let merge_layout = header_layout::header_slots_with_merge(rect.left(), time_left, row, row_merges.as_ref().map_or(0, |m| m.times.len()));
            let slots = merge_layout.slots;
            if let (Some(span), Some(merges)) = (merge_layout.merge_badge, row_merges.as_ref()) {
                crate::timeline_merges::paint_header_badge(ui, &painter, span, mid, row, merges, playhead_ms, actions);
            }
            let side = header_layout::mute_solo_side(row_h).min(if header_w < 170.0 { 18.0 } else { 24.0 });
            if header_layout::mute_solo(ui, Pos2::new(slots.mute, mid), side, "M", row.muted, p.accent, &format!("Mute {}", row.name), row.scene_row) {
                actions.push(if row.members.len() == 1 {
                    Action::HeaderMix { row: row.scene_row, mute: true }
                } else {
                    Action::RowMix { keys: row.keys.clone(), mute: true }
                });
            }
            if header_layout::mute_solo(ui, Pos2::new(slots.solo, mid), side, "S", row.solo, p.warning, &format!("Solo {}", row.name), row.scene_row) {
                actions.push(if row.members.len() == 1 {
                    Action::HeaderMix { row: row.scene_row, mute: false }
                } else {
                    Action::RowMix { keys: row.keys.clone(), mute: false }
                });
            }
            let collapsed = match &row.piece {
                Some(_) => row.is_folded_piece(),
                None => row.family.as_ref().is_some_and(|family| !lanes_data.rows.iter().any(|r| r.layer && r.family.as_ref() == Some(family))),
            };
            let end = header_layout::EndControls { row, slots, mid, bulk: row_picked && picked_rows.len() > 1, collapsed, reveal };
            header_layout::paint_end_controls(ui, &painter, app, &end, actions);
            let name_left = slots.name_left;
            let name_rect = Rect::from_min_max(Pos2::new(name_left, top), Pos2::new(slots.name_right, top + row_h));
            let name_resp =
                ui.interact(name_rect, ui.scope_id().with(("lane-name", row.scene_row)), Sense::click()).on_hover_ui(|ui| lanes_data.name_tip(ui, row));
            if name_resp.double_clicked() {
                actions.push(Action::AuditionLane(row.scene_row));
            }
            if name_resp.clicked() {
                if ui.input(|i| i.modifiers.alt) {
                    actions.push(Action::OpenTrackColor {
                        keys: colour_keys.clone(),
                        label: row.name.clone(),
                        current: row.colour.clone(),
                        at: name_rect.left_bottom(),
                    });
                } else {
                    actions.push(Action::SelectLane {
                        members: row.members.clone(),
                        click: crate::lane_select::click_of(ui),
                        shown: crate::lane_select::shown_rows(lanes_data),
                    });
                }
            }
            // The name gives way to the buttons at the header's end (hidden when View › Lane names is off).
            // The sample file name is in the name's tooltip.
            if app.preferences().lane_names {
                let ink = if row.muted {
                    p.muted
                } else if active_lane {
                    p.accent_text_on(header_fill)
                } else {
                    p.text
                };
                header_layout::paint_name(ui, name_rect, &row.name, ink, header_w < 170.);
            }
            crate::hit_paint::paint_row_hits(
                &mut diamond_batch,
                &mut custom_vol_bars,
                &mut merge_underlines,
                row,
                view,
                time_left,
                main.right(),
                mid,
                top,
                row_h,
                &problem_times,
                row_merges.as_ref().map(|m| &m.rounded_times),
                hit_lighting,
            );
        }
        let lanes_painter = painter.with_clip_rect(lanes);
        if keys.is_none() {
            view.motion.drag_source.paint(&mut diamond_batch, view, lanes_data, time_left, rows_top, row_h);
        }
        // Reserve the tint behind the notes until the overview's lane order is available.
        let hover_shape = rows_painter.add(egui::Shape::Noop);
        diamond_batch.finish(&lanes_painter);
        crate::timeline_merges::paint_hit_underlines(&lanes_painter, &merge_underlines);
        let meter_ink = crate::schemes::readable_ink(grid_bg, &[egui::Color32::WHITE, egui::Color32::BLACK]);
        for (x, mid, top, vol) in custom_vol_bars {
            crate::event_color::paint_hit_volume_bar(&lanes_painter, x, mid, top, row_h, vol, meter_ink);
        }

        // 'Show N default lanes' (Tauri `show-default-skin-lanes`) when the map hides some of osu!'s
        // default lanes, then the lane column's last row: Add lane (Tauri `LaneHeaders`' add-lane row).
        let show_top = rows_top + lanes_data.header.len() as f32 * row_h;
        let busy = app.is_busy();
        let row_button = |ui: &mut egui::Ui, top: f32, label: &str, tip: &str| {
            let r = Rect::from_min_size(Pos2::new(rect.left() + 4.0, top + 2.0), egui::vec2(header_w - 8.0, row_h - 4.0));
            let response = ui.interact(r, ui.scope_id().with(("lane-text-row", label)), if busy { Sense::hover() } else { Sense::click() });
            if response.hovered() && !busy {
                ui.painter().rect_filled(r, crate::theme::RADIUS_SMALL, p.hover);
            }
            let ink = if busy { p.disabled } else { p.secondary };
            let compact = r.width() < 162.;
            if !compact && let Some(t) = crate::chrome::icon(ui.ctx(), "Plus") {
                ui.painter().image(
                    t.id(),
                    Rect::from_center_size(Pos2::new(rect.left() + 23.0, r.center().y), egui::vec2(14.0, 14.0)),
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    ink,
                );
            }
            ui.painter().text(
                Pos2::new(rect.left() + if compact { 8. } else { 38.0 }, r.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.0),
                if busy { p.disabled } else { p.text },
            );
            response.on_hover_text(tip).clicked()
        };
        if keys.is_none()
            && lanes_data.hidden_skin > 0
            && !app.default_hitsound_mode()
            && show_top + row_h > lanes.top()
            && show_top < lanes.bottom()
            && row_button(
                ui,
                show_top,
                &header_layout::show_default_lanes_label(lanes_data.hidden_skin),
                "Reveal osu!'s default skin lanes in one undoable step",
            )
        {
            actions.push(Action::ShowDefaultLanes);
        }
        ui.set_clip_rect(outer_clip);
        if let Some((rect, colour)) = thumb {
            painter.rect_filled(rect, crate::theme::RADIUS_SMALL, colour);
        }

        // The hit card: the hit nearest the pointer on its lane, within the diamond's reach (Tauri `hitCardAt`), while
        // nothing is being pressed or dragged.
        let hovered_hit =
            ui.input(|i| i.pointer.hover_pos()).filter(|pos| response.hovered() && !view.pressing && keys.is_none() && lanes.contains(*pos)).and_then(|pos| {
                let index = ((pos.y - rows_top) / row_h).floor() as usize;
                if index < first_slot || index > last_slot {
                    return None;
                }
                let HeaderRow::Lane(lane) = lanes_data.header.get(index)? else { return None };
                let row = &lanes_data.rows[*lane];
                let ms = view.ms_of(pos.x - time_left);
                let reach = crate::timeline_paint::hit_reach_ms(row_h, view.ms_per_px);
                let lo = row.hits_ms.partition_point(|&t| t < ms - reach);
                let hi = row.hits_ms.partition_point(|&t| t <= ms + reach);
                let (hit, time) = (lo..hi).map(|i| (i, &row.hits_ms[i])).min_by(|a, b| (a.1 - ms).abs().total_cmp(&(b.1 - ms).abs()))?;
                let on_object = row.on_object.get(hit).copied().unwrap_or(false);
                let object = crate::hit_card::object_name(*time, on_object, &song.points, &song.combos);
                let at = Pos2::new(time_left + view.x_of(*time), rows_top + index as f32 * row_h + row_h / 2.0);
                let merge_note = merge_overlay.and_then(|ov| ov.note_for_row(row, *time));
                let card = crate::hit_card::Card::for_hit(row, hit, *time, &object, on_object, at, lanes_data.is_rendered(row));
                Some(((row.scene_row, *time), card.with_merge_note(merge_note)))
            });
        let (hit, card) = hovered_hit.unzip();
        crate::hit_card::show(ui.ctx(), &mut view.card, hit, card);
        (rows_painter, hover_shape)
    }
}
