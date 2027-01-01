use crate::Application;

impl Application {
    pub fn has_active_background_jobs(&self) -> bool {
        self.jobs.busy
            || self.jobs.song_loading
            || self.playback.drum_stem_loading
            || self.plugins.drum_vst_loading
            || self.jobs.sweep.is_some()
            || self.save_export.sound_set_check_pending
            || self.save_export.export.has_active_work()
            || self.exports_after_save()
            || self.saves_after_export()
            || self.plugins.stem_separation.is_running()
            || self.jobs.async_jobs.is_active()
            || self.recovery.autosave_job.is_some()
            || self.media_preview_has_active_work()
            || self.playback.song_listen.is_active()
            || self.playback.preview_skin_audio.is_active()
            || self.editor_view.sample_editor.has_active_work()
            || self.doc_session.project_save.is_some()
            || self.project_check_waits()
            || self.to_osu().is_some_and(crate::ToOsu::is_checking)
    }

    pub fn is_busy(&self) -> bool {
        // Sample preset and shared base apply-all jobs write files: closing and editing must wait for them too.
        self.jobs.busy
            || self.jobs.async_jobs.drum_kits.writing()
            || self.jobs.async_jobs.drum_presets.is_active()
            || self.jobs.async_jobs.shared_base_apply_all.is_some()
            || self.save_export.export.cleaning_up()
            || self.editor_view.sample_editor.is_bouncing()
            || self.is_saving_project()
    }
    pub(crate) fn is_mapset_busy(&self) -> bool {
        self.jobs.busy
            || self.jobs.async_jobs.drum_kits.writing()
            || self.jobs.async_jobs.keysounds_bounce.is_some()
            || self.jobs.async_jobs.shared_base_apply_all.is_some()
            || self.save_export.export.cleaning_up()
            || self.exports_after_save()
            || self.saves_after_export()
            || self.is_saving_project()
    }
}
