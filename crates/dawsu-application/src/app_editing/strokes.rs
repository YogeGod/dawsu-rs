use super::target::resolve_volume_lanes;
use crate::drum_editing::PaintRow;
use crate::{Application, refusals};
use dawsu_editor::tempo::SnapSpacing;
use dawsu_editor::tools::ToolKind;
use dawsu_editor::volume_ramp::RampShape;
use dawsu_editor_composer::HitKey;
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};

impl Application {
    pub fn set_tool(&mut self, tool: ToolKind) {
        self.editor_view.drum_move_stroke = None;
        self.cancel_controller_stroke();
        if let Some(d) = self.doc_session.document.as_mut() {
            self.editor_view.tools.select_tool(tool, &mut d.composer);
        }
        self.refresh_recovery_edit();
        self.bump_view_revision();
    }
    pub fn tool(&self) -> ToolKind {
        self.editor_view.tools.active()
    }
    pub fn ramp_shape(&self) -> RampShape {
        self.editor_view.tools.ramp_shape
    }
    pub fn set_ramp_shape(&mut self, shape: RampShape) {
        if self.doc_session.document.is_some() && !self.jobs.busy && !self.is_stroke_open() {
            self.editor_view.tools.ramp_shape = shape;
            self.bump_view_revision();
        }
    }
    pub fn is_stroke_open(&self) -> bool {
        self.editor_view.controller_stroke.is_some() || self.editor_view.tools.is_stroke_open()
    }
    pub(crate) fn cancel_controller_stroke(&mut self) {
        if self.editor_view.controller_stroke.take().is_some()
            && let Some(d) = self.doc_session.document.as_mut()
        {
            d.composer.history.cancel();
        }
    }
    /// Replaces or extends selection with every hit in `from_ms..=to_ms` on the explicit
    /// visible data-lane indices in `rows`, so visual folder/custom lane ordering matches
    /// the on-screen marquee box.
    pub fn select_box(&mut self, from_ms: f64, to_ms: f64, rows: &[usize], additive: bool, active_lane: Option<usize>) {
        if self.jobs.busy {
            return;
        }
        self.cancel_controller_stroke();
        let Some(d) = self.doc_session.document.as_mut() else {
            return;
        };
        if self.editor_view.tools.is_stroke_open() {
            self.editor_view.drum_move_stroke = None;
            self.editor_view.tools.cancel(&mut d.composer);
        }
        if let Some(lane) = active_lane.filter(|&row| row < d.composer.lanes.len()) {
            self.editor_view.active_lane = lane;
        }
        let (lo, hi) = if to_ms < from_ms { (to_ms, from_ms) } else { (from_ms, to_ms) };
        let lane_set: std::collections::HashSet<&SampleIdentity> = rows.iter().filter_map(|&row| d.composer.lanes.get(row)).collect();
        let mut inside = Vec::new();
        if !lane_set.is_empty() && lo.is_finite() && hi.is_finite() {
            for (i, moment) in d.composer.hitsounds().moments().iter().enumerate() {
                let t = moment.time().ms();
                if t < lo || t > hi {
                    continue;
                }
                for lane in moment.hits() {
                    if lane_set.contains(lane) {
                        inside.push(HitKey { moment: i, lane: lane.clone() });
                    }
                }
            }
        }
        if additive {
            for item in inside {
                d.composer.selected.add(item);
            }
        } else {
            d.composer.selected.replace(inside);
        }
        self.editor_view.song_object_selection.clear();
        self.bump_view_revision();
    }
    pub fn go_to_history(&mut self, position: usize) {
        if self.jobs.busy || self.is_stroke_open() {
            return;
        }
        let slot = self.active_lane_slot();
        let colors_before = self.snapshot_colors_for_history();
        // The composer's bulk jump cannot restore staged files or instrument layouts.
        if let Some(doc) = self.document() {
            let history = &doc.composer.history;
            let from = history.position();
            let to = position.min(history.steps().len());
            let start = history.evicted().saturating_add(from.min(to) as u64);
            let end = history.evicted().saturating_add(from.max(to) as u64);
            let crosses = |key: &u64| *key > start && *key <= end;
            // Nor does it tell what Apply did from what was changed by hand.
            let redoes_apply = history.steps()[from.min(to)..to].contains(&crate::base_layer::APPLY_STEP);
            let restores_slots = !doc.restored_slots.is_empty() && history.steps()[from.min(to)..from.max(to)].contains(&crate::drum_view::RESTORED);
            if redoes_apply
                || restores_slots
                || doc.drum_history.keys().any(crosses)
                || doc.kit_steps.keys().any(crosses)
                || doc.slot_overwrite_history.keys().any(crosses)
            {
                for _ in 0..from.abs_diff(to) {
                    let result = if from > to { self.undo_with_layout() } else { self.redo_towards(Some(to)) };
                    if self.jobs.async_jobs.kit_redo.is_some() {
                        break;
                    }
                    if let Err(err) = result {
                        self.set_error(Some(err));
                        break;
                    }
                }
                self.sync_document_volume_line();
                self.resync_shared_base_track_snapshot();
                self.refresh_recovery_edit();
                self.sync_audio();
                self.bump_view_revision();
                return;
            }
        }
        let mut jump = None;
        if let Some(document) = self.doc_session.document.as_mut() {
            let from = document.composer.history.position();
            if let Err(err) = document.restore_deleted_samples_before_undo(position) {
                self.set_error(Some(err));
                return;
            }
            document.composer.history.go_to(position);
            let to = document.composer.history.position();
            document.composer.follow_fills_after_jump(from, to);
            jump = Some((from, to));
        }
        if let Some((from, to)) = jump {
            self.apply_lane_order_for_history_jump(from, to);
            self.apply_tick_overrides_for_history_jump(from, to);
        }
        self.sync_colors_after_history_step(colors_before);
        self.restore_active_lane(slot);
        self.sync_document_volume_line();
        if jump.is_some_and(|(from, to)| to > from) {
            self.record_shared_base_overrides_if_needed();
        } else {
            self.resync_shared_base_track_snapshot();
        }
        self.refresh_recovery_edit();
        self.bump_view_revision();
    }

    pub(crate) fn active_lane_slot(&self) -> Option<SampleIdentity> {
        let composer = &self.document()?.composer;
        let lane = composer.lanes.get(self.editor_view.active_lane)?;
        Some(composer.hitsounds().lane_slot(lane).unwrap_or(lane).clone())
    }

    pub(crate) fn restore_active_lane(&mut self, slot: Option<SampleIdentity>) {
        let Some(document) = &self.doc_session.document else { return };
        let composer = &document.composer;
        let hits = composer.hitsounds();
        let visible = |lane: &SampleIdentity| {
            !hits.is_lane_hidden(lane) && !hits.lane_slots().any(|(_, logical)| logical == lane) && !crate::sound_groups::is_slider_identity(lane)
        };
        let wanted = slot.as_ref().map(|slot| hits.lane_slots().find_map(|(source, logical)| (logical == slot).then_some(source)).unwrap_or(slot));
        self.editor_view.active_lane = wanted
            .and_then(|wanted| composer.lanes.iter().position(|lane| lane == wanted && visible(lane)))
            .or_else(|| {
                composer
                    .lanes
                    .iter()
                    .enumerate()
                    .filter(|(_, lane)| visible(lane))
                    .min_by_key(|(row, _)| row.abs_diff(self.editor_view.active_lane))
                    .map(|(row, _)| row)
            })
            .unwrap_or(composer.lanes.len());
        self.bump_view_revision();
    }

    pub fn set_view_start(&mut self, ms: f64) {
        if let Some(d) = self.doc_session.document.as_mut()
            && ms.is_finite()
        {
            d.composer.view_start = ms;
            self.bump_view_revision();
        }
    }
    pub fn set_snap(&mut self, enabled: bool, division: u32) {
        if let Some(d) = self.doc_session.document.as_mut() {
            let prev = d.composer.spacing;
            let next = SnapSpacing::fraction(division.max(1)).unwrap();
            let mode = d.composer.snap_mode;
            d.composer.snap_enabled = enabled;
            d.composer.spacing = next;
            if enabled && next != prev && mode != dawsu_editor::tempo::SnapMode::Objects {
                self.on_live_sync_snap_changed(1, division.max(1));
            }
            self.bump_view_revision();
        }
    }
    pub fn set_normal_protection(&mut self, on: bool) {
        self.shell.preferences.protect_hitnormals = on;
        if let Some(d) = self.doc_session.document.as_mut() {
            d.composer.protect_normals = on;
        }
        self.save_preferences();
    }
    pub fn set_snap_options(&mut self, enabled: bool, beats: u32, divisions: u32, mode: dawsu_editor::tempo::SnapMode) {
        if let Some(d) = self.doc_session.document.as_mut() {
            let prev = d.composer.spacing;
            let mut spacing_changed = false;
            match SnapSpacing::new(beats, divisions) {
                Ok(spacing) => {
                    d.composer.snap_enabled = enabled;
                    d.composer.spacing = spacing;
                    d.composer.snap_mode = mode;
                    spacing_changed = spacing != prev;
                }
                Err(error) => self.shell.error = Some(refusals::snap(beats, divisions, error)),
            }
            if enabled && spacing_changed && mode != dawsu_editor::tempo::SnapMode::Objects {
                self.on_live_sync_snap_changed(beats, divisions);
            }
            self.bump_view_revision();
        }
    }
    pub fn set_insert_volume(&mut self, v: i32) {
        if let Some(d) = self.doc_session.document.as_mut() {
            // New hits are never drawn under 5% (see `Composer::volume_for_lanes`).
            d.composer.insert_volume = v.clamp(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR, 100);
            d.composer.inherit_moment_volume = false;
            self.bump_view_revision();
        }
    }
    pub fn set_insert_volume_match(&mut self, match_hit: bool) {
        if let Some(d) = self.doc_session.document.as_mut() {
            d.composer.inherit_moment_volume = match_hit;
            self.bump_view_revision();
        }
    }
    /// Paints hits onto `row` at every snapped step between `start_ms` and `end_ms`
    /// that does not already have a hit on that lane, respecting `insert_volume`,
    /// snap mode, and beat divisor, recorded as a single Undo step.
    pub fn paint_hits_on_lane(&mut self, row: usize, start_ms: f64, end_ms: f64) -> usize {
        if self.jobs.busy || self.is_stroke_open() {
            return 0;
        }
        let Some(d) = self.doc_session.document.as_mut() else {
            return 0;
        };
        let strike = |row: usize| self.editor_view.drum_inputs.as_ref()?.1.defaults.get(d.composer.lanes.get(row)?).cloned();
        let (target_row, placed) = if let Some(group) = self.editor_view.drum_row_groups.as_ref().and_then(|g| PaintRow::of(g, row, strike)) {
            (group.members[0], crate::drum_editing::paint_hits_on_group(&mut d.composer, &d.file, &group, start_ms, end_ms))
        } else {
            (row, d.composer.paint_hits_on_lane(row, start_ms, end_ms))
        };
        if placed > 0 {
            self.editor_view.active_lane = target_row;
            self.refresh_recovery_edit();
            self.bump_view_revision();
        }
        placed
    }

    /// Toggles a hit on `row` at `ms` regardless of active tool.
    pub fn toggle_step_hit(&mut self, row: usize, ms: f64) -> bool {
        if self.jobs.busy || self.is_stroke_open() {
            return false;
        }
        let Some(d) = self.doc_session.document.as_mut() else {
            return false;
        };
        let strike = |row: usize| self.editor_view.drum_inputs.as_ref()?.1.defaults.get(d.composer.lanes.get(row)?).cloned();
        let (target_row, changed) = if let Some(group) = self.editor_view.drum_row_groups.as_ref().and_then(|g| PaintRow::of(g, row, strike)) {
            (group.members[0], crate::drum_editing::toggle_step_hit_group(&mut d.composer, &d.file, &group, ms))
        } else {
            (row, d.composer.toggle_step_hit(row, ms))
        };
        if !changed {
            return false;
        }
        self.editor_view.active_lane = target_row;
        self.record_shared_base_overrides_if_needed();
        self.sync_audio();
        self.refresh_recovery_edit();
        self.bump_view_revision();
        true
    }
    pub fn selection_volume_scope_str(&self) -> &'static str {
        self.editor_view.selection_volume_scope.as_str()
    }

    pub fn set_selection_volume_scope(&mut self, scope: crate::SelectionVolumeScope) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing volume scope".into());
        }
        self.doc_session.document.as_ref().ok_or("Open a difficulty first")?;
        self.editor_view.selection_volume_scope = scope;
        self.bump_view_revision();
        Ok(())
    }

    pub fn selection_volume(&mut self, v: i32, relative: bool) {
        if self.jobs.busy || self.is_stroke_open() {
            return;
        }
        let scope = self.editor_view.selection_volume_scope.clone();
        let changed = self.doc_session.document.as_mut().is_some_and(|d| match &scope {
            crate::SelectionVolumeScope::SelectedHits => d.composer.volume_for_selected_hits(v, relative),
            crate::SelectionVolumeScope::AllLanes => d.composer.volume_for_lanes(v, relative, None),
            crate::SelectionVolumeScope::SelectedLanes(lanes) => d.composer.volume_for_lanes(v, relative, Some(lanes)),
        });
        if changed {
            self.sync_audio();
            self.bump_view_revision();
            self.refresh_recovery_edit();
        }
    }

    /// Gives the selected hits `volume`, whatever lanes the Inspector's volume controls work on.
    pub fn set_selected_hits_volume(&mut self, volume: i32) {
        if self.jobs.busy || self.is_stroke_open() {
            return;
        }
        if self.doc_session.document.as_mut().is_some_and(|d| d.composer.volume_for_selected_hits(volume, false)) {
            self.sync_audio();
            self.bump_view_revision();
            self.refresh_recovery_edit();
        }
    }

    pub fn set_moment_volume_at_scoped(&mut self, ms: f64, value: i32, volume_lanes: Option<&[usize]>) -> bool {
        if self.jobs.busy || self.is_stroke_open() {
            return false;
        }
        let explicit_scope = self.editor_view.selection_volume_scope.lane_scope().cloned();
        let changed = self.doc_session.document.as_mut().is_some_and(|d| {
            let scope = volume_lanes.filter(|rows| !rows.is_empty()).map(|rows| resolve_volume_lanes(&d.composer, rows)).or(explicit_scope);
            d.composer.set_moment_volume_at(ms, value, scope.as_ref())
        });
        if changed {
            self.sync_audio();
            self.bump_view_revision();
            self.refresh_recovery_edit();
        }
        changed
    }

    pub fn set_moment_volume_at(&mut self, ms: f64, value: i32) -> bool {
        self.set_moment_volume_at_scoped(ms, value, None)
    }

    pub fn set_selection_sample_set(&mut self, set: SampleSet) -> bool {
        if self.jobs.busy || self.is_stroke_open() {
            return false;
        }
        let changed = self.doc_session.document.as_mut().is_some_and(|d| d.composer.set_selection_sample_set(set));
        if changed {
            self.refresh_recovery_edit();
        }
        changed
    }

    pub fn toggle_selection_addition(&mut self, addition: Hitsound) -> bool {
        if self.jobs.busy || self.is_stroke_open() {
            return false;
        }
        let changed = self.doc_session.document.as_mut().is_some_and(|d| d.composer.toggle_selection_addition(addition));
        if changed {
            self.refresh_recovery_edit();
        }
        changed
    }

    pub fn audition_selection(&mut self) {
        let hits: Vec<(SampleIdentity, f32)> = {
            let Some(d) = self.doc_session.document.as_ref() else {
                return;
            };
            let model = d.composer.hitsounds();
            let Some(first_moment) =
                d.composer.selected.items().iter().filter_map(|key| model.moments().get(key.moment)?.has_hit(&key.lane).then_some(key.moment)).min()
            else {
                return;
            };
            let moment = &model.moments()[first_moment];
            moment.hits().map(|lane| (lane.clone(), moment.hit_volume(lane) as f32 / 100.0)).collect()
        };
        for (lane, gain) in hits {
            self.audition_lane(&lane, gain);
        }
    }
}
