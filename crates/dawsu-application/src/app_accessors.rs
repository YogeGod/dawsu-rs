//! Simple getters, setters, and view-revision mutators on [`Application`].

use crate::{
    Application, ColorSchemePreference, Document, KeyMap, MIN_ZOOM, PlatformRequest, Preferences, drum_view, drum_vst, normalize_autosave_interval_secs,
    output, vst3,
};

impl Application {
    pub fn document(&self) -> Option<&Document> {
        self.doc_session.document.as_ref()
    }
    pub fn has_dirty_beatmap(&self) -> bool {
        self.has_unsaved_edits() || self.silent_switch_unsaved()
    }
    /// Edits that only this session has. A flipped Silent hitnormals switch is not one: the
    /// preferences keep it, so no recovery copy is needed and a reload loses nothing.
    pub(crate) fn has_unsaved_edits(&self) -> bool {
        self.doc_session.document.as_ref().is_some_and(|d| d.composer.dirty() || d.pending.has_overwrite())
    }
    /// Work that a crash would lose, so that a recovery copy has to hold it.
    pub(crate) fn needs_recovery_copy(&self) -> bool {
        self.has_unsaved_edits() || self.has_dirty_keysounds()
    }
    pub fn has_dirty_keysounds(&self) -> bool {
        self.keysound.keysound_history.dirty
    }
    pub(crate) fn outgoing_edits(&self) -> Option<crate::app_state::OutgoingEdits> {
        let hits = self.doc_session.document.as_ref()?.composer.history.version();
        Some(crate::app_state::OutgoingEdits { hits, keysounds: self.keysound.keysound_history.edits })
    }
    /// Goes up with every change of the keysounds, also one the piano roll did not ask for.
    pub fn keysounds_revision(&self) -> u64 {
        self.keysound.keysound_history.revision
    }
    /// Unsaved hits or keysounds of the open difficulty.
    pub(crate) fn has_unsaved_map(&self) -> bool {
        self.has_dirty_beatmap() || self.has_dirty_keysounds()
    }
    /// Anything a Save would keep. In a project file that is also the work that a normal map keeps
    /// without a Save, such as lane names.
    pub fn is_dirty(&self) -> bool {
        self.has_unsaved_map() || self.project_unsaved()
    }
    pub fn live_sample_rate(&self) -> u32 {
        self.playback.audio.as_ref().map_or(44_100, |a| a.sample_rate())
    }

    /// Counts loads, Saves and reverts of the open difficulty: with the history version it
    /// tells whether anything read from the document is still current.
    pub fn document_generation(&self) -> u64 {
        self.doc_session.document_generation
    }

    /// Counts background song/waveform completions for the open difficulty.
    pub fn waveform_revision(&self) -> u64 {
        self.playback.waveform_revision
    }

    pub(crate) fn bump_view_revision(&mut self) {
        self.cancel_stale_keysound_write();
        self.editor_view.view_revision = self.editor_view.view_revision.wrapping_add(1);
    }

    pub fn keymap(&self) -> &KeyMap {
        &self.shell.keymap
    }

    pub fn keymap_mut(&mut self) -> &mut KeyMap {
        self.bump_view_revision();
        &mut self.shell.keymap
    }

    pub fn external_osu_changed(&self) -> bool {
        self.doc_session.external_osu_changed
    }
    pub fn playback_speed(&self) -> f64 {
        self.playback.playback_speed
    }
    pub fn preferences(&self) -> &Preferences {
        &self.shell.preferences
    }
    pub fn status(&self) -> &str {
        &self.shell.status
    }
    pub fn error(&self) -> Option<&str> {
        self.shell.error.as_deref()
    }
    pub fn warnings(&self) -> &[String] {
        &self.shell.warnings
    }
    pub fn requests(&self) -> &[PlatformRequest] {
        &self.shell.requests
    }
    pub fn has_pending_open(&self) -> bool {
        self.shell.pending_open.is_some()
    }
    pub fn revert_requested(&self) -> bool {
        self.doc_session.revert_requested
    }
    pub fn is_song_loading(&self) -> bool {
        self.jobs.song_loading
    }
    pub fn is_drum_stem_loading(&self) -> bool {
        self.playback.drum_stem_loading
    }
    pub fn output_review(&self) -> Option<&output::WritePlan> {
        self.save_export.output_review.as_ref()
    }
    pub fn zoom(&self) -> f64 {
        self.editor_view.zoom
    }
    /// Takes the Zoom in/out steps asked since the last call (+1 per zoom in, -1 per zoom out).
    pub fn take_zoom_steps(&mut self) -> i32 {
        std::mem::take(&mut self.editor_view.zoom_steps)
    }
    pub fn row_height(&self) -> f32 {
        self.editor_view.row_height
    }
    pub fn locator_left(&self) -> f64 {
        self.editor_view.locator_left
    }
    pub fn locator_right(&self) -> f64 {
        self.editor_view.locator_right
    }
    pub fn cycle_enabled(&self) -> bool {
        self.editor_view.cycle
    }
    pub fn song_offset(&self) -> f64 {
        self.editor_view.song_offset
    }
    pub fn active_lane(&self) -> usize {
        self.editor_view.active_lane
    }
    pub fn first_launch(&self) -> bool {
        self.shell.first_launch
    }
    pub fn help_requested(&self) -> bool {
        self.shell.help_requested
    }
    pub fn bookmark_step(&self) -> Option<f64> {
        self.editor_view.bookmark_step
    }
    pub fn drum_vst(&self) -> Option<&drum_vst::DrumVstLiveHandle> {
        self.plugins.drum_vst.as_ref()
    }
    pub fn drum_row_groups(&self) -> Option<&drum_view::DrumRowGroups> {
        self.editor_view.drum_row_groups.as_ref()
    }
    pub(crate) fn cancel_open_tool_stroke(&mut self) {
        self.editor_view.drum_move_stroke = None;
        self.cancel_controller_stroke();
        if let Some(d) = self.doc_session.document.as_mut()
            && self.editor_view.tools.is_stroke_open()
        {
            self.editor_view.tools.cancel(&mut d.composer);
        }
    }
    pub fn set_drum_row_groups(&mut self, groups: Option<drum_view::DrumRowGroups>) {
        if self.editor_view.drum_row_groups != groups {
            if self.editor_view.drum_row_groups.is_some() != groups.is_some() {
                self.cancel_open_tool_stroke();
            }
            self.editor_view.drum_row_groups = groups;
            self.bump_view_revision();
        }
    }
    /// The folded layers as lane rows, each with the row of the lane that shows its hits.
    pub fn set_folded_lanes(&mut self, folded: &[(usize, usize)]) {
        let Some(document) = self.doc_session.document.as_mut() else { return };
        let composer = &mut document.composer;
        let lane = |row: usize| composer.lanes.get(row).cloned();
        composer.folded = folded.iter().filter_map(|&(layer, shown)| Some((lane(layer)?, lane(shown)?))).collect();
    }
    pub fn is_drum_vst_loading(&self) -> bool {
        self.plugins.drum_vst_loading
    }

    pub fn set_status(&mut self, status: impl Into<String>) {
        self.shell.status = status.into();
        self.bump_view_revision();
    }
    pub fn set_error(&mut self, error: Option<String>) {
        self.shell.error = error;
        self.bump_view_revision();
    }
    pub fn take_error(&mut self) -> Option<String> {
        let err = self.shell.error.take();
        if err.is_some() {
            self.bump_view_revision();
        }
        err
    }
    pub fn clear_error(&mut self) {
        if self.shell.error.is_some() {
            self.shell.error = None;
            self.bump_view_revision();
        }
    }
    pub fn push_warning(&mut self, warning: impl Into<String>) {
        self.shell.warnings.push(warning.into());
        self.bump_view_revision();
    }
    pub fn update_preferences(&mut self, f: impl FnOnce(&mut Preferences)) {
        f(&mut self.shell.preferences);
        self.bump_view_revision();
    }
    pub fn set_ui_scale_pct(&mut self, pct: u16) {
        let clamped = pct.clamp(90, 200);
        if self.shell.preferences.ui_scale_pct == clamped {
            return;
        }
        self.shell.preferences.ui_scale_pct = clamped;
        self.save_preferences();
    }
    /// Sets how often a dirty difficulty gets a timed recovery copy, snapped to an offered
    /// choice. The next poll uses it; Off also removes this session's timed copy.
    pub fn set_autosave_interval_secs(&mut self, secs: u32) {
        let secs = normalize_autosave_interval_secs(secs);
        if self.shell.preferences.autosave_interval_secs == secs {
            return;
        }
        self.shell.preferences.autosave_interval_secs = secs;
        self.save_preferences();
        if secs == 0 {
            self.drop_autosave();
        }
    }
    pub fn set_color_scheme(&mut self, scheme: Option<ColorSchemePreference>) {
        if self.shell.preferences.color_scheme == scheme {
            return;
        }
        self.shell.preferences.color_scheme = scheme;
        self.save_preferences();
    }
    pub fn set_midi_input_port(&mut self, port: Option<String>) {
        if self.shell.preferences.midi_input_port == port {
            return;
        }
        self.shell.preferences.midi_input_port = port;
        self.save_preferences();
    }
    pub fn set_setup_checklist_dismissed(&mut self, dismissed: bool) {
        if self.shell.preferences.setup_checklist_dismissed == dismissed {
            return;
        }
        self.shell.preferences.setup_checklist_dismissed = dismissed;
        self.save_preferences();
    }
    pub fn set_practice_tried(&mut self, tried: bool) {
        if self.shell.preferences.practice_tried == tried {
            return;
        }
        self.shell.preferences.practice_tried = tried;
        self.save_preferences();
    }
    pub fn set_preview_skin(&mut self, skin: Option<String>) {
        if self.shell.preferences.preview_skin == skin {
            return;
        }
        self.shell.preferences.preview_skin = skin;
        self.save_preferences();
    }
    pub fn set_active_lane(&mut self, lane: usize) {
        if self.editor_view.active_lane != lane {
            self.editor_view.active_lane = lane;
            self.bump_view_revision();
        }
    }
    /// The lanes' height alone (20 to 65 px), as the lane options and the lane zoom set it.
    pub fn set_row_height(&mut self, row_height: f32) {
        self.editor_view.row_height = row_height.clamp(20.0, 65.0);
        self.bump_view_revision();
    }
    pub fn set_viewport(&mut self, start_ms: f64, zoom: f64, row_height: f32) {
        let bound = self.duration_ms().max(600_000.0) * 10.0;
        self.set_view_start(start_ms.clamp(-bound, bound));
        self.editor_view.zoom = zoom.clamp(MIN_ZOOM, 20.0);
        self.editor_view.row_height = row_height.clamp(20.0, 65.0);
        self.bump_view_revision();
    }
    pub fn set_locators(&mut self, left: f64, right: f64, cycle: bool) {
        self.editor_view.locator_left = left;
        self.editor_view.locator_right = right;
        self.editor_view.cycle = cycle;
        self.cycle_changed();
    }
    pub fn set_cycle(&mut self, enabled: bool) {
        self.editor_view.cycle = enabled;
        self.cycle_changed();
    }
    pub fn set_song_offset(&mut self, offset_ms: f64) {
        self.editor_view.song_offset = offset_ms.clamp(-60_000.0, 60_000.0);
        self.cycle_changed();
    }
    pub fn cancel_revert(&mut self) {
        if self.doc_session.revert_requested {
            self.doc_session.revert_requested = false;
            self.bump_view_revision();
        }
    }
    pub fn clear_output_review(&mut self) {
        if self.save_export.output_review.is_some() {
            self.save_export.output_review = None;
            self.bump_view_revision();
        }
    }
    pub fn clear_pending_open(&mut self) {
        if self.shell.pending_open.is_some() {
            self.shell.pending_open = None;
            self.bump_view_revision();
        }
    }
    pub fn take_shortcut_help(&mut self) -> bool {
        let taken = std::mem::take(&mut self.shell.help_requested);
        if taken {
            self.bump_view_revision();
        }
        taken
    }
    /// Once for each map that opens, also when the same one is read again: what to tell the mapper
    /// about it, if anything.
    pub fn take_opened(&mut self) -> Option<Option<crate::OpenNote>> {
        self.shell.opened.take()
    }
    pub fn take_tool_picker_request(&mut self) -> bool {
        let taken = self.doc_session.document.as_mut().is_some_and(|d| std::mem::take(&mut d.composer.picker_requested));
        if taken {
            self.bump_view_revision();
        }
        taken
    }
    pub fn take_bookmark_step(&mut self) -> Option<f64> {
        let taken = self.editor_view.bookmark_step.take();
        if taken.is_some() {
            self.bump_view_revision();
        }
        taken
    }
    pub fn take_shortcut_open_request(&mut self) -> bool {
        let had = !self.shell.requests.is_empty();
        let taken = std::mem::take(&mut self.shell.requests).iter().any(|request| matches!(request, PlatformRequest::OpenMap));
        if had {
            self.bump_view_revision();
        }
        taken
    }
    pub fn cancel_bounce(&self) {
        self.keysound.bounce_cancel.cancel();
    }
    pub fn is_bounce_cancelled(&self) -> bool {
        self.keysound.bounce_cancel.is_cancelled()
    }
    pub fn midi_recorder_armed(&self) -> bool {
        self.keysound.midi_recorder.armed
    }
    pub fn midi_input_connected(&self) -> bool {
        self.keysound.midi_recorder.listener.is_connected()
    }
    pub fn scanned_vst3_plugins(&self) -> &[vst3::Vst3PluginInfo] {
        self.plugins.vst3.scanned_plugins()
    }
    #[doc(hidden)]
    pub fn install_drum_vst_for_test(&mut self, handle: drum_vst::DrumVstLiveHandle) {
        self.plugins.drum_vst = Some(handle);
        self.bump_view_revision();
    }
}
