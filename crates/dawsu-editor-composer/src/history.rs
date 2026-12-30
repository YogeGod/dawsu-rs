use super::Composer;

impl Composer {
    pub fn undo(&mut self) {
        self.move_stroke = None;
        let changed = self.history.undo();
        if changed {
            self.move_selection.follow(&self.history, &mut self.selected, false);
        }
        self.sync_edit_lanes();
        if !changed || !self.follow_replaced_step(false) {
            self.prune_selection();
        }
    }
    pub fn redo(&mut self) {
        self.move_stroke = None;
        let changed = self.history.redo();
        if changed {
            self.move_selection.follow(&self.history, &mut self.selected, true);
        }
        self.sync_edit_lanes();
        if !changed || !self.follow_replaced_step(true) {
            self.prune_selection();
        }
    }
}
