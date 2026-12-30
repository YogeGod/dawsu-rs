use super::*;

pub(super) struct Saved {
    store: Arc<Store>,
    preference: Result<(), String>,
}

impl Session {
    pub fn saving(&self) -> bool {
        self.dirty || self.writing.is_some() || self.export_running()
    }

    pub fn export_running(&self) -> bool {
        self.export_job.is_some()
    }

    /// Poll only outstanding writes during close. A failed export cancels
    /// close, while a failed draft needs an explicit decision.
    pub fn poll_close(&mut self) -> Result<bool, String> {
        self.stop_meter_preview();
        self.cancel_drums();
        self.cancel_retime();
        let _ = self.finish_save(false);
        self.start_save(true);
        self.finish_export(false)?;
        Ok(!self.saving())
    }

    pub fn save_error(&self) -> Option<&str> {
        self.save_failure.as_deref()
    }

    fn clear_save_failure(&mut self) {
        if self.error == self.save_failure {
            self.error = None;
        }
        self.save_failure = None;
    }

    pub fn retry_save(&mut self) {
        self.clear_save_failure();
        self.start_save(true);
    }

    /// Called only after confirming close. Never bypass an active writer.
    pub fn discard_failed_draft(&mut self) -> bool {
        if self.save_failure.is_none() || self.writing.is_some() || self.export_running() {
            return false;
        }
        self.clear_save_failure();
        self.dirty = false;
        self.shift_dirty = false;
        true
    }

    pub fn timing_text(&self) -> Result<String, String> {
        let d = self.song.as_ref().ok_or("Open a song first.")?;
        source::timing_text(&d.sheet.lines, self.shift_ms)
    }

    pub fn timing_text_with_meter(&self, mode: MeterExport) -> Result<String, String> {
        if mode == MeterExport::Map {
            return self.timing_text();
        }
        let d = self.song.as_ref().ok_or("Open a song first.")?;
        let lines = export_file_lines(&d.sheet.lines, &d.track, d.duration_ms, mode, self.shift_ms)?;
        source::timing_text(&lines, self.shift_ms)
    }

    pub fn export(&mut self, path: PathBuf, artist: String, title: String) {
        self.export_named(path, artist, title, String::new())
    }

    pub fn export_named(&mut self, path: PathBuf, artist: String, title: String, difficulty: String) {
        self.export_with_meter(path, artist, title, difficulty, MeterExport::Map)
    }

    pub fn export_with_meter(&mut self, path: PathBuf, artist: String, title: String, difficulty: String, mode: MeterExport) {
        self.start_export(path, artist, title, difficulty, false, mode)
    }

    pub fn save_as_osu(&mut self, path: PathBuf, artist: String, title: String) {
        self.save_as_osu_named(path, artist, title, String::new())
    }

    pub fn save_as_osu_named(&mut self, path: PathBuf, artist: String, title: String, difficulty: String) {
        self.save_as_osu_with_meter(path, artist, title, difficulty, MeterExport::Map)
    }

    pub fn save_as_osu_with_meter(&mut self, path: PathBuf, artist: String, title: String, difficulty: String, mode: MeterExport) {
        self.start_export(path, artist, title, difficulty, true, mode)
    }

    /// Blank selects automatic naming. Only the save worker checks local duplicates.
    pub fn validate_difficulty(name: &str) -> Result<(), String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        if trimmed.chars().count() > 96 {
            return Err("Use at most 96 characters for the difficulty name.".into());
        }
        if matches!(trimmed, "." | "..")
            || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
            || name.chars().any(|c| c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        {
            return Err(r#"Choose a difficulty name without line breaks, control characters, direction marks or / \ : < > " | ? *."#.into());
        }
        Ok(())
    }

    fn start_export(&mut self, path: PathBuf, artist: String, title: String, difficulty: String, osu: bool, mode: MeterExport) {
        self.stop_meter_preview();
        if self.retime_progress().is_some() || self.comparison().is_some() {
            self.error = Some("Apply or cancel the timing preview before exporting.".into());
            return;
        }
        if self.export_running() {
            self.error = Some("An export is already running.".into());
            return;
        }
        let Some(d) = &self.song else {
            self.error = Some("Open a song first.".into());
            return;
        };
        if d.is_demo {
            self.error = Some("Open your own song to export timing.".into());
            return;
        }
        let source = d.source.clone();
        let lines = d.sheet.lines.clone();
        let conversion = (mode != MeterExport::Map).then(|| (d.track.clone(), d.duration_ms));
        let shift = self.shift_ms;
        self.message = if osu { "Saving a new difficulty…" } else { "Exporting a new archive…" }.into();
        self.export_job = Some(Job::start(move |_| {
            let lines = if let Some((track, duration)) = conversion { export_file_lines(&lines, &track, duration, mode, shift)? } else { lines };
            if osu {
                crate::map_copy::save_as_osu_named(&source, &lines, shift, &artist, &title, &difficulty, &path)?;
            } else {
                source::export_new_named(&source, &lines, shift, &artist, &title, &difficulty, &path)?;
            }
            Ok(path)
        }));
    }

    pub(super) fn start_save(&mut self, force: bool) {
        if !self.dirty || self.writing.is_some() || self.save_failure.is_some() {
            return;
        }
        if !force && self.last_save.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        let (Some(store), Some(d)) = (&self.store, &self.song) else { return };
        let store = store.clone();
        let key = d.source.map_key.clone();
        let entry = self.snapshot().unwrap();
        let root = self.root.clone();
        let write_shift = self.shift_dirty;
        // An existing legacy placeholder already owns a per-song shift. Keep it current until detection succeeds.
        let preference_only = self.auto_apply && d.sheet.lines.is_empty() && d.track.is_empty() && d.click_setup.is_default() && store.get(&key).is_none();
        self.last_save = Some(Instant::now());
        self.dirty = false;
        self.shift_dirty = false;
        self.writing = Some(Job::start(move |_| {
            let shift = entry.shift_ms;
            if preference_only {
                // A close before detection finishes must not turn a waiting sheet into a draft.
                draft::save_preference(&root, shift)?;
                return Ok(Saved { store, preference: Ok(()) });
            }
            let store = Arc::new(store.save(key, entry)?);
            let preference = if write_shift { draft::save_preference(&root, shift) } else { Ok(()) };
            Ok(Saved { store, preference })
        }));
    }

    fn finish_save(&mut self, wait: bool) -> Result<(), String> {
        match Job::take(&mut self.writing, wait) {
            Some(Ok(saved)) => {
                self.store = Some(saved.store);
                if let Err(e) = saved.preference {
                    self.shift_dirty = true;
                    return self.save_failed(format!("Saved the draft, but could not remember the shift for new songs. {e}"));
                }
            }
            Some(Err(e)) => {
                self.shift_dirty |= self.preferred == Some(self.shift_ms);
                return self.save_failed(format!("Draft not saved. Keep this song open. {e}"));
            }
            None => {}
        }
        Ok(())
    }

    fn save_failed(&mut self, message: String) -> Result<(), String> {
        self.dirty = true;
        self.cancel_open();
        self.save_failure = Some(message.clone());
        self.error = Some(message.clone());
        self.message = "Your edits are still here.".into();
        Err(message)
    }

    fn finish_export(&mut self, wait: bool) -> Result<(), String> {
        match Job::take(&mut self.export_job, wait) {
            Some(Ok(path)) => self.message = format!("Exported {}", path.display()),
            Some(Err(e)) => {
                self.error = Some(e.clone());
                return Err(e);
            }
            None => {}
        }
        Ok(())
    }

    pub(super) fn poll_writes(&mut self) {
        if self.finish_save(false).is_ok() {
            self.start_save(false)
        }
        let _ = self.finish_export(false);
    }

    /// Shutdown only. Drain an older snapshot, then commit any edits made
    /// while that snapshot was being written. Never wait for beat finding.
    pub fn flush(&mut self) -> Result<(), String> {
        self.stop_meter_preview();
        // An explicit flush may retry an earlier failure, never spin on a new one.
        self.clear_save_failure();
        let saved = self.finish_save(true).and_then(|()| {
            self.start_save(true);
            self.finish_save(true)
        });
        let exported = self.finish_export(true);
        saved.and(exported)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop_meter_preview();
        self.cancel_drums();
        self.cancel_open();
        if let Some(job) = &self.analyzing {
            job.cancel()
        }
        let _ = self.flush();
    }
}
