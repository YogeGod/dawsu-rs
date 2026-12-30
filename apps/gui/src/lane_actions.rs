//! What the lane menu and the lane buttons do to a lane, moved out of `lib.rs` unchanged.

use crate::*;

impl Native {
    /// Saves a change to the lane layout (names, order) with the session, as the folder fold does.
    pub(crate) fn edit_layout(&mut self, change: impl FnOnce(&mut dawsu_application::LaneLayout)) {
        let mut layout = self.app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
        change(&mut layout);
        if let Err(error) = self.app.set_lane_layout(layout).and_then(|()| self.app.save_session()) {
            self.app.set_error(Some(error));
        }
    }

    /// Deletes the lane with this scene source key, in one undo step (the − button, Delete lane…).
    pub(crate) fn remove_lane(&mut self, key: &str) {
        let found = self.app.document().and_then(|d| {
            let lane = d.composer.hitsounds().lanes().iter().find(|l| dawsu_application::presentation::scene_lane_key(&l.identity) == key)?.identity.clone();
            Some((d.path.clone(), lane, d.composer.history.version()))
        });
        let result = found
            .ok_or_else(|| "A chosen lane no longer exists. Pick the lanes again.".to_string())
            .and_then(|(map, lane, revision)| self.app.delete_lane(&map, &lane, revision));
        if let Err(error) = result {
            self.app.set_error(Some(error));
        }
    }

    /// Tauri `deleteActiveLane`: a lane without hits goes at once, else after a question.
    pub(crate) fn ask_delete(&mut self, source_key: String, name: String, hits: usize) {
        if hits == 0 {
            self.remove_lane(&source_key);
        } else if !self.app.is_busy()
            && !self.app.is_stroke_open()
            && let Some(map) = self.app.document().map(|d| d.path.clone())
        {
            self.lane_menu.delete = Some((lane_menu::Target { map, source_key }, name, hits));
        }
    }

    pub(crate) fn timeline_width(&self) -> f32 {
        (self.view.drop_geom.timeline.right() - self.view.drop_geom.time_left).max(200.0)
    }

    /// What the keys and commands for the lane above or below need: the open map, its lanes on the
    /// screen from top to bottom and the time span on the screen in ms.
    pub(crate) fn lane_view(&self) -> Option<(PathBuf, Vec<usize>, f64)> {
        let map = self.app.document()?.path.clone();
        Some((map, self.lanes.shown(), f64::from(self.timeline_width()) * self.view.ms_per_px))
    }

    /// Several browser samples dropped on a lane or on the empty timeline. The first one goes to the
    /// lane; the others become new lanes.
    pub(crate) fn drop_samples(&mut self, replace_row: Option<usize>, drags: &[browser::SampleDrag]) {
        let Some(map) = self.app.document().map(|d| d.path.clone()) else { return };
        let mut replace = replace_row.and_then(|row| {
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
        for drag in drags {
            match browser::drag_source(&self.app, drag) {
                Ok(source) => sources.push(source),
                Err(err) => {
                    // The lane keeps its sound when the sample meant for it is refused.
                    if sources.is_empty() {
                        replace = None;
                    }
                    first_err.get_or_insert(err);
                }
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

    /// A browser sample dropped on a drum row becomes a new lane, and the row plays it.
    pub(crate) fn drop_on_drum_row(&mut self, row_index: usize, drag: &browser::SampleDrag) {
        let Some(map) = self.app.document().map(|d| d.path.clone()) else { return };
        // "Start at hit" cuts on a worker, and the rows can change places meanwhile: the id stays.
        let row_id = self.drums.active_map(&self.app).and_then(|kit| kit.rows.get(row_index)).map(|row| row.id.clone());
        let row_id = row_id.ok_or_else(|| "That drum row does not exist.".to_string());
        match row_id.and_then(|row_id| Ok((row_id, browser::drag_source(&self.app, drag)?))) {
            Ok((row_id, source)) => {
                let then = browser::imports::ImportThen::DrumRow { row_id };
                browser::imports::queue(&mut self.app, &mut self.browser, map, vec![source], then);
            }
            Err(error) => self.app.set_error(Some(error)),
        }
    }

    /// Gives the drum rows the lanes that `drop_on_drum_row` made for them.
    pub(crate) fn assign_dropped_drum_lanes(&mut self) {
        use dawsu_application::drum_view::DrumMapAction;
        for (map, row_id, key) in std::mem::take(&mut self.browser.new_drum_lanes) {
            let row_index = self.drums.active_map(&self.app).and_then(|kit| kit.rows.iter().position(|row| row.id == row_id));
            let result = row_index.ok_or_else(|| "That drum row does not exist.".to_string()).and_then(|row_index| {
                let action = DrumMapAction::AssignRow { row_index, lane_key: Some(key) };
                self.drums.apply_action_and_sync(&mut self.app, &map, action)
            });
            if let Err(error) = result {
                self.app.set_error(Some(error));
            }
        }
    }

    /// Runs a lane menu item on `self.lanes.rows[row]` (Tauri `runMenuEntry`'s lane and onLane rows).
    pub(crate) fn lane_item(&mut self, item: lane_menu::Item, row: usize) {
        use lane_menu::Item;
        let (Some(lane), Some(map)) = (self.lanes.rows.get(row).cloned(), self.app.document().map(|d| d.path.clone())) else { return };
        let target = lane_menu::Target { map: map.clone(), source_key: lane.source_key.clone() };
        let result = match item {
            Item::Rename => {
                let alias = self.app.document().and_then(|d| d.lane_layout()).and_then(|l| l.lane_names.get(&lane.colour_key).cloned()).unwrap_or_default();
                self.lane_menu.rename = Some((target, lane.colour_key.clone(), lane.default_name.clone(), alias));
                Ok(())
            }
            Item::MoveUp | Item::MoveDown => {
                let dir = if item == Item::MoveUp { -1 } else { 1 };
                if let Some(adjacent) =
                    lane_menu::adjacent_for_move(&self.lanes, row, dir, self.inspector.mode.is_drums()).map(|a| self.lanes.rows[a].colour_key.clone())
                {
                    timeline_dnd::commit_lane_reorder(&mut self.app, self.scene.as_ref(), &lane.colour_key, &adjacent, dir > 0);
                }
                Ok(())
            }
            Item::EditSample => self.app.open_sample_editor_for_lane(lane.scene_row),
            Item::ReplaceSample => {
                // `replace_lane_sample` works on the active lane.
                self.app.set_active_lane(lane.scene_row);
                let identity = self.app.document().and_then(|d| d.composer.lanes.get(lane.scene_row).cloned());
                if let Some(identity) = identity {
                    let files = crate::inspector_track_header::pick_sample_files();
                    if !files.is_empty() {
                        crate::inspector_track_header::apply_picked_sample_files(&mut self.app, &map, Some(&identity), &files);
                    }
                }
                Ok(())
            }
            Item::Colour => {
                self.lane_menu.colour_instrument = self.drums.instrument_color_of_colour_keys(&self.app, self.scene.as_ref(), &lane.own_colour_keys());
                self.lane_menu.colour = Some((map, lane.own_colour_keys(), lane.name.clone()));
                Ok(())
            }
            Item::AddLayer => {
                if !self.app.is_busy() {
                    self.app.set_active_lane(lane.scene_row);
                    self.app.command("addNumberedLayer");
                }
                Ok(())
            }
            Item::Clone => self.app.clone_sample_variant(lane.scene_row).map(|_| ()),
            Item::Alternate => match self.lanes.below(row) {
                Some(below) => self.app.alternate_variants(lane.scene_row, below).map(|(_, stayed)| {
                    // The mouse hints cover the status line while the pointer is over the window.
                    if stayed > 0 {
                        crate::toasts::show(crate::toasts::Input {
                            title: "Some hits stayed".into(),
                            body: self.app.status().to_owned(),
                            ..Default::default()
                        });
                    }
                }),
                None => Ok(()),
            },
            Item::AddLane => {
                self.add_lane.open(&mut self.app);
                Ok(())
            }
            Item::Delete => {
                self.ask_delete(target.source_key, lane.name.clone(), lane.hit_count);
                Ok(())
            }
            Item::OneLane | Item::MainSound | Item::TakeOut => {
                use dawsu_application::drum_view::DrumMapAction;
                let picked = if item == Item::OneLane { lane_select::selected_rows(&self.app) } else { vec![lane.scene_row] };
                let rows = lane_select::drum_rows_of(self.scene.as_ref(), &picked);
                let action = match (item, rows.first()) {
                    (Item::MainSound, Some(&row_index)) => DrumMapAction::MakeMainRow { row_index },
                    (Item::TakeOut, Some(&row_index)) => DrumMapAction::UngroupRow { row_index },
                    _ => DrumMapAction::GroupRows { rows },
                };
                self.drums.apply_action_and_sync(&mut self.app, &map, action)
            }
        };
        if let Err(error) = result {
            self.app.set_error(Some(error));
        }
    }
}
