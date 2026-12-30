use super::{Application, Document, SampleIdentity};

impl Document {
    /// Restore the pending render, reporting whether Redo should follow the shortened hit.
    pub(super) fn prepare_lane_redo(&mut self, position: usize, key: u64) -> Result<bool, String> {
        match self.composer.history.steps().get(position).copied() {
            Some("Render VST3 drums") if self.composer.history.can_redo() => self.restore_render(key)?,
            // Both are already validated on the worker.
            Some(dawsu_editor_composer::Composer::TAIL_STEP) => return Ok(true),
            Some(crate::drum_view::LOAD_KIT) => {}
            _ => {
                self.drum_history.remove(&key);
            }
        }
        Ok(false)
    }
}

impl Application {
    pub(super) fn restore_history_focus(&mut self, slot: Option<SampleIdentity>, is_tail: bool) {
        if is_tail && let Some(key) = self.document().and_then(|doc| doc.composer.selected.items().iter().next()) {
            self.focus_shortened_hit(key.lane.clone());
        } else {
            self.restore_active_lane(slot);
        }
    }
}
