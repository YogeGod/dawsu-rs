use super::*;

#[cfg(test)]
mod tests;

impl Document {
    pub(super) fn sync_clicks(&self, player: &mut Player) {
        player.set_click_track(&self.beats, (!self.count.bars.is_empty()).then(|| self.count.clicks.clone()), self.click_setup);
    }

    fn preview_range(&self, track: &MeterTrack, at: f64) -> Result<((f64, f64), MeterPlan), String> {
        if !(0.0..=self.duration_ms).contains(&at) {
            return Err("Choose a position within the song.".into());
        }
        let at = at.min((self.duration_ms - 0.001).max(0.));
        let plan = MeterPlan::project(track, &self.sheet.lines, &self.beats, self.duration_ms);
        let range = if track.is_empty() { self.map_bar_range(at) } else { plan.bar_at(at).map(|b| (b.start_ms, b.end_ms)) };
        let (start, end) = range.ok_or("Set a beat before previewing the click.")?;
        let range = (start.max(0.), end.min(self.duration_ms));
        if range.0 >= range.1 {
            return Err("Choose a bar within the song.".into());
        }
        Ok((range, plan))
    }
}

impl Session {
    pub fn set_meter_track(&mut self, track: MeterTrack) -> Result<(), String> {
        let setup = self.song.as_ref().ok_or("Open a song first.")?.click_setup;
        self.set_meter_and_sound(track, setup)
    }

    pub fn set_meter_and_sound(&mut self, track: MeterTrack, setup: ClickSetup) -> Result<(), String> {
        self.stop_meter_preview();
        track.validate()?;
        setup.validate()?;
        if self.opening() {
            return Err("Wait for the song to open.".into());
        }
        let old = self.snapshot().ok_or("Open a song first.")?;
        if old.track != track || old.click_setup != setup {
            let doc = self.song.as_mut().unwrap();
            doc.track = track;
            doc.click_setup = setup;
            self.changed(old, "Updated the local meter and click.".into());
        }
        Ok(())
    }

    pub fn preview_meter(&mut self, track: &MeterTrack, at_ms: f64) -> Result<(), String> {
        let setup = self.song.as_ref().ok_or("Open a song first.")?.click_setup;
        self.preview_meter_with_sound(track, setup, at_ms)
    }

    pub fn preview_meter_with_sound(&mut self, track: &MeterTrack, setup: ClickSetup, at_ms: f64) -> Result<(), String> {
        self.preview_meter_mix(track, setup, at_ms, false)
    }

    pub fn preview_meter_mix(&mut self, track: &MeterTrack, setup: ClickSetup, at_ms: f64, click_only: bool) -> Result<(), String> {
        let result = self.start_meter_preview(track, setup, at_ms, click_only);
        if result.is_err() {
            self.stop_meter_preview();
        }
        result
    }

    pub fn set_preview_click_only(&mut self, click_only: bool) {
        if let Some(old) = &self.meter_preview
            && self.player.is_playing()
        {
            self.player.set_gains(old.preview_song_gain(click_only), self.player.gains().1);
        }
    }

    fn start_meter_preview(&mut self, track: &MeterTrack, setup: ClickSetup, at_ms: f64, click_only: bool) -> Result<(), String> {
        setup.validate()?;
        if self.opening() || self.export_running() || self.retime_progress().is_some() || self.comparison().is_some() {
            return Err("Finish opening, exporting or re-timing before previewing the click.".into());
        }
        track.validate()?;
        let doc = self.song.as_ref().ok_or("Open a song first.")?;
        let (range, plan) = doc.preview_range(track, at_ms)?;
        if self.meter_preview.is_none() {
            self.meter_preview = Some(self.transport());
        }
        let song = self.meter_preview.as_ref().unwrap().preview_song_gain(click_only);
        self.player.set_gains(song, self.player.gains().1.max(0.65));
        self.player.set_click_track(&doc.beats, (!track.is_empty()).then_some(plan.clicks), setup);
        self.range = Some(range);
        self.player.set_loop(self.range);
        self.player.seek(range.0);
        self.player.play(true);
        if !self.player.is_playing() {
            return Err("Could not start click playback.".into());
        }
        Ok(())
    }

    pub fn stop_meter_preview(&mut self) {
        if let Some(old) = self.meter_preview.take() {
            self.restore_transport(old, true);
        }
    }

    pub fn previewing_meter(&self) -> bool {
        self.meter_preview.is_some()
    }
}
