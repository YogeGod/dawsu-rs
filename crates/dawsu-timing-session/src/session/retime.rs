use super::*;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Preview {
    revision: u64,
    selected: bool,
    job: Option<Job<Comparison>>,
    pending: Option<Request>,
    comparison: Option<Comparison>,
    error: Option<String>,
    transport: Option<Transport>,
}

struct Request {
    range: Option<(f64, f64)>,
    focus: Focus,
}

pub(super) struct Transport {
    position: f64,
    playing: bool,
    range: Option<(f64, f64)>,
    gains: (f32, f32),
}

impl Transport {
    pub(super) fn preview_song_gain(&self, click_only: bool) -> f32 {
        if click_only { 0. } else { self.gains.0 }
    }
}

impl Session {
    pub fn start_retime(&mut self, range: Option<(f64, f64)>, focus: Focus) -> Result<(), String> {
        self.stop_meter_preview();
        self.cancel_retime();
        if self.opening() {
            return Err("Wait for the song to open.".into());
        }
        if self.needs_analysis || self.analyzing.is_some() {
            return Err("Wait for beat finding to finish or stop before re-timing.".into());
        }
        if self.export_running() {
            return Err("Wait for the export to finish.".into());
        }
        let doc = self.song.as_ref().ok_or("Open a song first.")?;
        self.retime.revision = doc.revision;
        self.retime.selected = range.is_some();
        self.retime.pending = Some(Request { range, focus });
        self.poll_retime();
        Ok(())
    }

    pub(super) fn poll_retime(&mut self) {
        if (self.retime_progress().is_some() || self.retime.comparison.is_some()) && self.song.as_ref().is_none_or(|d| d.revision != self.retime.revision) {
            self.cancel_retime();
        }
        if self.retime.transport.is_some() && !self.player.is_playing() {
            self.stop_retime_audio();
        }
        // A cancelled job keeps its slot until the worker releases its PCM.
        // Job::take suppresses even a result sent just before cancellation.
        match Job::take(&mut self.retime.job, false) {
            Some(Ok(comparison)) => self.retime.comparison = Some(comparison),
            Some(Err(e)) => self.retime.error = Some(e),
            None => {}
        }
        if self.retime.job.is_some() {
            return;
        }
        let Some(Request { range, focus }) = self.retime.pending.take() else { return };
        let Some(doc) = &self.song else { return };
        let clip = doc.source.clip.clone();
        let sheet = doc.sheet.clone();
        self.retime.job = Some(Job::start(move |signal| {
            dawsu_timing::retime::compare(&sheet, &clip.samples, clip.channels, clip.sample_rate, range, focus, &|| signal.cancelled(), &|p| signal.progress(p))
        }));
    }

    pub fn retime_progress(&self) -> Option<f32> {
        if self.retime.pending.is_some() {
            return Some(0.);
        }
        self.retime.job.as_ref().filter(|j| !j.cancelled()).map(Job::fraction)
    }

    pub fn comparison(&self) -> Option<&Comparison> {
        self.retime.comparison.as_ref().filter(|_| self.song.as_ref().is_some_and(|d| d.revision == self.retime.revision))
    }

    pub fn retime_error(&self) -> Option<&str> {
        self.retime.error.as_deref()
    }

    fn proposal(&self, method: Method) -> Result<&Sheet, String> {
        let fit = self.comparison().and_then(|c| c.choices.iter().find(|f| f.method == method)).ok_or("Preview the current timing first.")?;
        fit.sheet.as_ref().ok_or_else(|| fit.note.clone())
    }

    pub fn audition_retime(&mut self, method: Option<Method>) -> Result<(), String> {
        let range = self.comparison().ok_or("Preview the current timing first.")?.range;
        let doc = self.song.as_ref().ok_or("Open a song first.")?;
        // A/B switches replace only the click schedule, keeping the song clock running.
        if let Some(method) = method {
            let sheet = self.proposal(method)?;
            let beats = sheet.beats(doc.duration_ms);
            let clicks = (!doc.track.is_empty()).then(|| MeterPlan::project(&doc.track, &sheet.lines, &beats, doc.duration_ms).clicks);
            self.player.set_click_track(&beats, clicks, doc.click_setup);
        } else {
            doc.sync_clicks(&mut self.player);
        }
        if self.retime.transport.is_none() {
            let gains = self.player.gains();
            self.retime.transport = Some(self.transport());
            self.range = Some(range);
            self.player.set_loop(self.range);
            if self.retime.selected {
                self.player.seek(range.0);
            }
            if gains.1 == 0. {
                self.player.set_gains(gains.0, 0.65);
            }
            if !self.player.is_playing() {
                self.player.play(true);
            }
        }
        Ok(())
    }

    pub fn retime_playing(&self) -> bool {
        self.retime.transport.is_some() && self.player.is_playing()
    }

    pub fn stop_retime_audio(&mut self) {
        let Some(old) = self.retime.transport.take() else { return };
        self.restore_transport(old, false);
    }

    pub(super) fn transport(&self) -> Transport {
        Transport { position: self.player.position_ms(), playing: self.player.is_playing(), range: self.range, gains: self.player.gains() }
    }

    pub(super) fn restore_transport(&mut self, old: Transport, resume: bool) {
        if !old.playing && self.player.is_playing() {
            self.player.play(false);
        }
        if let Some(doc) = &self.song {
            doc.sync_clicks(&mut self.player);
        }
        self.player.set_gains(old.gains.0, old.gains.1);
        self.range = old.range;
        self.player.set_loop(old.range);
        self.player.seek(old.position);
        if resume && old.playing && !self.player.is_playing() {
            self.player.play(true);
        }
    }

    pub fn apply_retime(&mut self, method: Method) -> Result<(), String> {
        if self.export_running() || self.opening() {
            return Err("Wait for opening or exporting to finish.".into());
        }
        let sheet = self.proposal(method)?;
        sheet.validate()?;
        let sheet = sheet.clone();
        let old = self.snapshot().ok_or("Open a song first.")?;
        if sheet == old.sheet {
            return Err("This timing already matches the current grid.".into());
        }
        self.song.as_mut().unwrap().sheet = sheet;
        self.changed(old, "Applied the timing preview.".into());
        Ok(())
    }

    pub fn cancel_retime(&mut self) {
        self.stop_retime_audio();
        if let Some(job) = &self.retime.job {
            job.cancel();
        }
        self.retime = Preview { job: self.retime.job.take(), ..Default::default() };
    }
}
