use super::*;
use dawsu_editor::tools::ToolTarget;

impl Application {
    /// Snapped displacement of the drum selection in song milliseconds and
    /// visible drum rows. The underlying hits stay unchanged until release.
    pub fn drum_drag_preview(&self) -> Option<(f64, i32)> {
        self.editor_view.drum_row_groups.as_ref()?;
        self.editor_view.tools.move_delta().filter(|&delta| delta != (0., 0))
    }

    pub fn pointer(&mut self, phase: PointerPhase, input: PointerInput) {
        self.pointer_scoped(phase, input, None);
    }

    pub fn pointer_scoped(&mut self, phase: PointerPhase, input: PointerInput, volume_lanes: Option<&[usize]>) {
        self.pointer_in_view(phase, input, volume_lanes, None);
    }

    pub fn pointer_in_view(&mut self, phase: PointerPhase, input: PointerInput, volume_lanes: Option<&[usize]>, visible_rows: Option<&[usize]>) {
        let before = self.editor_view.tools.move_delta();
        self.pointer_input(phase, input, volume_lanes, visible_rows);
        if matches!(phase, PointerPhase::Move)
            && before.is_some()
            && (self.editor_view.drum_row_groups.is_some() || self.editor_view.tools.move_delta() == before)
        {
            return;
        }
        self.refresh_recovery_edit();
        self.bump_view_revision();
    }
    pub(crate) fn pointer_input(&mut self, phase: PointerPhase, input: PointerInput, volume_lanes: Option<&[usize]>, visible_rows: Option<&[usize]>) {
        if self.jobs.busy {
            return;
        }
        let Some(d) = self.doc_session.document.as_mut() else { return };
        if matches!(self.editor_view.controller_stroke, Some(controller::ControllerStroke::Transform(_))) {
            if matches!(phase, PointerPhase::Cancel) {
                self.cancel_controller_stroke();
            }
            return;
        }
        if let Some(stroke) = &mut self.editor_view.controller_stroke {
            match phase {
                PointerPhase::Down => {}
                PointerPhase::Move => stroke.apply(&mut d.composer, input),
                PointerPhase::Up => {
                    stroke.finish(&mut d.composer, input);
                    self.editor_view.controller_stroke = None;
                    self.sync_audio();
                }
                PointerPhase::Cancel => self.cancel_controller_stroke(),
            }
            return;
        }
        if matches!(phase, PointerPhase::Down) {
            if input.surface == PointerSurface::Grid {
                self.editor_view.song_object_selection.clear();
                // A press below the lanes (row -1) starts a box; it picks no lane.
                if let Ok(raw_row) = usize::try_from(input.row) {
                    self.editor_view.active_lane =
                        self.editor_view.drum_row_groups.as_ref().and_then(|g| g.members_for_row(raw_row)).and_then(|m| m.first().copied()).unwrap_or(raw_row);
                }
            } else if !input.mods.shift() && self.editor_view.tools.active() != ToolKind::Ramp {
                if !self.editor_view.tools.is_stroke_open() {
                    let scope = volume_lanes
                        .filter(|rows| !rows.is_empty())
                        .map(|rows| resolve_volume_lanes(&d.composer, rows))
                        .or_else(|| self.editor_view.selection_volume_scope.lane_scope().cloned());
                    let active_slot =
                        d.composer.lanes.get(self.editor_view.active_lane).map(|lane| d.composer.hitsounds().lane_slot(lane).unwrap_or(lane).clone());
                    self.editor_view.controller_stroke = controller::ControllerStroke::start(
                        &mut d.composer,
                        input,
                        self.editor_view.zoom,
                        scope.as_ref(),
                        active_slot.as_ref(),
                        self.editor_view.tools.active(),
                    );
                }
                return;
            }
        }
        if let Some(groups) = self.editor_view.drum_row_groups.as_ref() {
            let mut ctx = crate::drum_editing::DrumGroupContext::new(groups, &d.composer.lanes, visible_rows);
            ctx.defaults = self.editor_view.drum_inputs.as_ref().map(|(_, routes)| routes.defaults.clone());
            let translated = ctx.translate_pointer(input);
            // The grouped target delegates both single clicks and painted steps to Composer.
            // Scope the row grid to this event, leaving the project and other rows alone.
            let spacing = d.composer.spacing;
            if self.editor_view.tools.active() == ToolKind::Draw
                && let Some(lane) = groups.members_for_row(input.row as usize).and_then(|rows| rows.first()).and_then(|&i| d.composer.lanes.get(i))
                && let Some(divisor) = self.editor_view.drum_inputs.as_ref().and_then(|(_, routes)| routes.grids.get(lane))
                && let Ok(grid) = dawsu_editor::tempo::SnapSpacing::fraction(*divisor)
            {
                d.composer.spacing = grid;
            }
            let delta = self.editor_view.tools.move_delta();
            ctx.preview_move = matches!(phase, PointerPhase::Move) && delta.is_some();
            let mut target =
                crate::drum_editing::DrumRowTarget { composer: &mut d.composer, file: &d.file, ctx, move_stroke: &mut self.editor_view.drum_move_stroke };
            match phase {
                PointerPhase::Down => self.editor_view.tools.down(&mut target, translated),
                PointerPhase::Move => self.editor_view.tools.moved(&mut target, translated),
                PointerPhase::Up => {
                    if let Some((ms, rows)) = delta.filter(|&d| d != (0., 0)) {
                        let items = target.selection().items().iter().cloned().collect::<Vec<_>>();
                        target.move_by(&items, ms, rows);
                    }
                    self.editor_view.tools.up(&mut target, translated);
                }
                PointerPhase::Cancel => self.editor_view.tools.cancel(&mut target),
            }
            d.composer.spacing = spacing;
        } else if let Some(rows) = visible_rows {
            let mut target = SamplesRowTarget::new(&mut d.composer, rows);
            let translated = target.translate_pointer(input);
            match phase {
                PointerPhase::Down => self.editor_view.tools.down(&mut target, translated),
                PointerPhase::Move => self.editor_view.tools.moved(&mut target, translated),
                PointerPhase::Up => self.editor_view.tools.up(&mut target, translated),
                PointerPhase::Cancel => self.editor_view.tools.cancel(&mut target),
            }
        } else {
            match phase {
                PointerPhase::Down => self.editor_view.tools.down(&mut d.composer, input),
                PointerPhase::Move => self.editor_view.tools.moved(&mut d.composer, input),
                PointerPhase::Up => self.editor_view.tools.up(&mut d.composer, input),
                PointerPhase::Cancel => self.editor_view.tools.cancel(&mut d.composer),
            }
        }
    }
}
