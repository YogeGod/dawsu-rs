use super::*;

pub(super) struct Saved {
    store: Arc<Store>,
    preference: Result<(), String>,
}

impl Session {
    pub fn saving(&self) -> bool {
        self.dirty || self.writing.is_some() || self.export_job.is_some()
    }

    pub fn timing_text(&self) -> Result<String, String> {
        let d = self.song.as_ref().ok_or("Open a song first.")?;
        source::timing_text(&d.sheet.lines, self.shift_ms)
    }

    pub fn export(&mut self, path: PathBuf, artist: String, title: String) {
        self.start_export(path, artist, title, false)
    }

    pub fn save_as_osu(&mut self, path: PathBuf, artist: String, title: String) {
        self.start_export(path, artist, title, true)
    }

    fn start_export(&mut self, path: PathBuf, artist: String, title: String, osu: bool) {
        if self.export_job.is_some() {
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
        let shift = self.shift_ms;
        self.message = if osu { "Saving a new difficulty…" } else { "Exporting a new archive…" }.into();
        self.export_job = Some(Job::start(move |_| {
            if osu {
                crate::map_copy::save_as_osu(&source, &lines, shift, &artist, &title, &path)?;
            } else {
                source::export_new(&source, &lines, shift, &artist, &title, &path)?;
            }
            Ok(path)
        }));
    }

    pub(super) fn start_save(&mut self, force: bool) {
        if !self.dirty || self.writing.is_some() {
            return;
        }
        if !force && self.last_save.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        let (Some(store), Some(d)) = (&self.store, &self.song) else { return };
        let store = store.clone();
        let key = d.source.map_key.clone();
        let entry = Entry { sheet: d.sheet.clone(), baseline: self.baseline.clone(), shift_ms: self.shift_ms };
        let root = self.root.clone();
        let write_shift = self.shift_dirty;
        self.last_save = Some(Instant::now());
        self.dirty = false;
        self.shift_dirty = false;
        self.writing = Some(Job::start(move |_| {
            let shift = entry.shift_ms;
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
                    let message = format!("Saved the draft, but could not remember the shift for new songs. {e}");
                    self.error = Some(message.clone());
                    return Err(message);
                }
            }
            Some(Err(e)) => {
                self.dirty = true;
                self.shift_dirty |= self.preferred == Some(self.shift_ms);
                self.cancel_open();
                let message = format!("Draft not saved. Keep this song open. {e}");
                self.error = Some(message.clone());
                self.message = "Your edits are still here.".into();
                return Err(message);
            }
            None => {}
        }
        Ok(())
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
        let old = self.finish_save(true);
        let saved = if self.dirty {
            self.start_save(true);
            self.finish_save(true)
        } else {
            old
        };
        let exported = self.finish_export(true);
        saved.and(exported)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancel_open();
        if let Some(job) = &self.analyzing {
            job.cancel()
        }
        let _ = self.flush();
    }
}
