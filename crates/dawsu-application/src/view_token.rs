use crate::Application;

/// O(1) snapshot token of UI-visible state observed by the desktop view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewStateToken {
    view_revision: u64,
    /// The Song, Hitsounds and Master faders.
    bus_gain_revision: u64,
    beatmap_save_revision: u64,
    document_generation: u64,
    history_version: u64,
    listen_version: u64,
    waveform_revision: u64,
    waveform_len: usize,
    duration_bits: u64,
    playing: bool,
    busy: bool,
    song_loading: bool,
    drum_stem_loading: bool,
    has_drum_stem: bool,
    monitoring_stem: bool,
    drum_vst_loading: bool,
    drum_vst_state: Option<(bool, usize, usize)>,
    external_osu_changed: bool,
    asks_about_cut_off: bool,
    has_original_snapshot: bool,
    can_undo_revert: bool,
    tap_recording_armed: bool,
    tap_recorded_count: usize,
    output_problems_len: usize,
    output_problem_revision: Option<(u64, bool)>,
    save_problem_review: bool,
    save_review_pending: bool,
    has_output_review: bool,
    sound_set_prompts_len: usize,
    sound_set_prompt_open: u64,
    has_document: bool,
    hs_mode: bool,
    dirty: bool,
    mixer_fx_revision: u64,
    keysound_history_revision: u64,
    live_sync_revision: u64,
}

impl ViewStateToken {
    /// Strips what only the transport and the mixer show (`playing` and the Song, Hitsounds and
    /// Master faders), so play/pause and a fader drag never force full scene snapshot rebuilds or
    /// static timeline cache invalidation.
    pub const fn without_transport(mut self) -> Self {
        self.playing = false;
        self.bus_gain_revision = 0;
        self
    }
}

impl Application {
    pub fn view_state_token(&self) -> ViewStateToken {
        let doc = self.doc_session.document.as_ref();
        ViewStateToken {
            view_revision: self.editor_view.view_revision,
            bus_gain_revision: self.playback.bus_gain_revision,
            beatmap_save_revision: self.beatmap_save_revision(),
            document_generation: self.doc_session.document_generation,
            history_version: doc.map_or(0, |d| d.composer.history.version()),
            listen_version: doc.map_or(0, |d| d.composer.listen_version),
            waveform_revision: self.playback.waveform_revision,
            waveform_len: self.active_waveform().len(),
            duration_bits: self.duration_ms().to_bits(),
            playing: self.is_playing(),
            busy: self.jobs.busy,
            song_loading: self.jobs.song_loading,
            drum_stem_loading: self.playback.drum_stem_loading,
            has_drum_stem: self.has_drum_stem(),
            monitoring_stem: self.is_monitoring_stem(),
            drum_vst_loading: self.plugins.drum_vst_loading,
            drum_vst_state: self.plugins.drum_vst.as_ref().map(|v| (v.is_enabled(), v.routed_notes().len(), v.muted_vst_lanes().len())),
            external_osu_changed: self.doc_session.external_osu_changed,
            asks_about_cut_off: self.cut_off().is_some(),
            has_original_snapshot: self.has_original_snapshot(),
            can_undo_revert: self.can_undo_revert(),
            tap_recording_armed: self.tap_recording_armed(),
            tap_recorded_count: self.keysound.tap_recorded_hits.len(),
            output_problems_len: self.save_export.output_problems.len(),
            output_problem_revision: self.save_export.output_problem_revision,
            save_problem_review: self.save_export.save_problem_review,
            save_review_pending: self.save_review_pending(),
            has_output_review: self.save_export.output_review.is_some(),
            sound_set_prompts_len: self.save_export.sound_set_prompts.len(),
            sound_set_prompt_open: self.sound_set_prompt_open(),
            has_document: doc.is_some(),
            hs_mode: doc.is_some_and(|d| d.hs_mode),
            dirty: self.is_dirty(),
            mixer_fx_revision: self.mixer_fx_revision(),
            keysound_history_revision: self.keysound.keysound_history.revision,
            live_sync_revision: self.plugins.live_sync.coarse_revision(),
        }
    }
}
