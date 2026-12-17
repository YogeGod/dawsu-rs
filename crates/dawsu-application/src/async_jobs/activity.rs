use crate::Application;

impl Application {
    pub fn has_active_background_jobs(&self) -> bool {
        self.busy
            || self.song_loading
            || self.drum_stem_loading
            || self.drum_vst_loading
            || self.sweep.is_some()
            || self.sound_set_check_pending
            || self.export.has_active_work()
            || self.stem_separation.is_running()
            || self.async_jobs.is_active()
            || self.autosave_job.is_some()
            || self.media_preview_has_active_work()
            || self.preview_skin_audio.is_active()
            || self.sample_editor.has_active_work()
    }

    pub fn is_busy(&self) -> bool {
        // Sample preset and shared base apply-all jobs write files: closing and editing must wait for them too.
        self.busy
            || self.async_jobs.drum_presets.is_active()
            || self.async_jobs.shared_base_apply_all.is_some()
            || self.export.cleaning_up()
            || self.sample_editor.is_bouncing()
    }
    pub(crate) fn is_mapset_busy(&self) -> bool {
        self.busy || self.async_jobs.keysounds_bounce.is_some() || self.async_jobs.shared_base_apply_all.is_some() || self.export.cleaning_up()
    }
}
