use crate::drum_vst;
use crate::waveform::WaveBin;
use crate::{Application, Document, JobResult, OutputBackend, OutputDevice, Preferences, open_preferred_audio, sample_watch, toggle, waveform};
use dawsu_audio::{AudioClip, AudioEngine, AudioTelemetryHandle, ScheduledSound};
use dawsu_foundation::SampleIdentity;
use dawsu_media_pool::wave::WaveLevels;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

pub(crate) mod cue_schedule;

/// The Song row's display data for decoded audio, built in the decode worker: the band bins and
/// the min/max/RMS columns per zoom level.
fn wave_display(audio: &AudioClip) -> (Vec<WaveBin>, Option<Arc<WaveLevels>>) {
    (waveform::analyse(audio), Some(Arc::new(WaveLevels::from_samples(&audio.samples, audio.channels, audio.sample_rate))))
}

impl Application {
    pub fn is_playing(&self) -> bool {
        self.playback.simulated_playing.unwrap_or_else(|| self.playback.audio.as_ref().is_some_and(AudioEngine::is_playing))
    }
    pub fn position_ms(&self) -> f64 {
        self.playback.audio.as_ref().map_or(self.playback.playback_start, AudioEngine::position_ms)
    }
    pub fn visual_position_ms(&self) -> f64 {
        self.sync_preview_ms().unwrap_or_else(|| self.playback.audio.as_ref().map_or(self.playback.playback_start, AudioEngine::visual_position_ms))
    }
    pub fn output_latency_ms(&self) -> f64 {
        self.playback.audio.as_ref().map_or(0.0, AudioEngine::output_latency_ms)
    }
    /// Stationary playback-start anchor used by Return-to-Playback on stop.
    pub fn return_position_ms(&self) -> f64 {
        if self.is_playing() { self.playback.return_position } else { self.position_ms() }
    }
    pub fn duration_ms(&self) -> f64 {
        self.playback.song.as_ref().map(|s| s.duration_ms()).unwrap_or_else(|| self.doc_session.document.as_ref().map(|d| d.duration_ms()).unwrap_or(10000.0))
    }
    pub fn device_name(&self) -> &str {
        self.playback.audio.as_ref().map(|a| a.device_name.as_str()).unwrap_or("Audio unavailable")
    }
    pub fn devices(&self) -> Vec<String> {
        AudioEngine::devices()
    }
    pub fn output_devices(&self, backend: OutputBackend) -> Result<Vec<OutputDevice>, String> {
        if backend == OutputBackend::Asio
            && let Some(audio) = self.playback.audio.as_ref().filter(|audio| audio.backend() == backend)
        {
            // CPAL ASIO enumerates by loading drivers. Keep the live driver intact.
            return Ok(audio.device_id().map(|id| OutputDevice { id: id.to_owned(), name: audio.device_name.clone() }).into_iter().collect());
        }
        AudioEngine::output_devices(backend)
    }

    pub fn active_output_backend(&self) -> Option<OutputBackend> {
        self.playback.audio.as_ref().map(AudioEngine::backend)
    }

    pub fn effective_output_buffer_ms(&self) -> Option<u32> {
        self.playback.audio.as_ref().and_then(AudioEngine::effective_buffer_ms)
    }

    pub fn clock_snapshot(&self) -> Option<dawsu_audio::ClockSnapshot> {
        self.playback.audio.as_ref().and_then(AudioEngine::clock_snapshot)
    }

    pub fn set_output_settings(&mut self, backend: OutputBackend, device_id: Option<String>, buffer_ms: Option<u32>) -> Result<(), String> {
        let mut preferences = self.shell.preferences.clone();
        preferences.audio_backend = backend;
        preferences.audio_device_id = device_id;
        preferences.audio_buffer_ms = buffer_ms;
        if backend == OutputBackend::System {
            preferences.device = None;
        }
        self.configure_audio_output(preferences)
    }

    pub(crate) fn configure_audio_output(&mut self, mut preferences: Preferences) -> Result<(), String> {
        if self.jobs.busy || self.is_playing() {
            return Err("Stop playback and finish the current job before changing audio output.".into());
        }
        if preferences.audio_backend == OutputBackend::Asio && preferences.audio_device_id.as_deref().map(str::trim).is_none_or(str::is_empty) {
            return Err("Choose an ASIO driver first.".into());
        }
        if preferences.audio_backend == OutputBackend::Asio && self.active_output_backend() == Some(OutputBackend::Asio) {
            if preferences.audio_device_id == self.shell.preferences.audio_device_id && preferences.audio_buffer_ms == self.shell.preferences.audio_buffer_ms {
                return Ok(());
            }
            return Err("Select WASAPI before changing the ASIO device or buffer.".into());
        }
        let cursor = self.position_ms();
        let audio = open_preferred_audio(&preferences, preferences.audio_buffer_ms)?;
        if preferences.audio_backend == OutputBackend::System && preferences.audio_device_id.is_some() {
            preferences.device = Some(audio.device_name.clone());
        }
        self.playback.audio = None;
        self.playback.audio = Some(audio);
        if let Some(engine) = &self.playback.audio {
            engine.set_spectrum_tap_enabled(self.playback.spectrum_enabled);
        }
        self.reattach_keysound_vst_rack_for_new_audio();
        self.reattach_drum_vst_for_new_audio();
        self.shell.preferences = preferences;
        self.shell.error = None;
        self.sync_audio();
        self.push_mixer_fx_graph();
        self.set_playback_position(cursor);
        self.cycle_changed();
        self.gains_changed();
        self.save_preferences();
        self.bump_view_revision();
        Ok(())
    }

    pub(crate) fn spawn_song_decode(&mut self, song_path: PathBuf) {
        self.jobs.song_cancel.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.song_cancel = cancel.clone();
        let (send, receive) = mpsc::channel();
        self.jobs.song_job = Some(receive);
        self.jobs.song_loading = true;
        let generation = self.jobs.song_generation;
        #[cfg(test)]
        let hold = self.jobs.song_decode_hold.clone();
        std::thread::spawn(move || {
            #[cfg(test)]
            if let Some(hold) = hold {
                while hold.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            if cancel.load(Ordering::Relaxed) {
                let _ = send.send(JobResult::SongReady { generation, song: None, waveform: Vec::new(), levels: None, warning: None });
                return;
            }
            let (song, (waveform, levels), warning) = match dawsu_audio::decode_with_cancel(&song_path, &|| cancel.load(Ordering::Relaxed)) {
                Ok(audio) => {
                    let wf = if cancel.load(Ordering::Relaxed) { (Vec::new(), None) } else { wave_display(&audio) };
                    (Some(audio), wf, None)
                }
                Err(e) => {
                    if cancel.load(Ordering::Relaxed) {
                        (None, (Vec::new(), None), None)
                    } else {
                        (None, (Vec::new(), None), Some(format!("Song audio unavailable: {e}")))
                    }
                }
            };
            let _ = send.send(JobResult::SongReady { generation, song, waveform, levels, warning });
        });
    }

    pub(crate) fn apply_song_job_result(&mut self, result: JobResult) {
        let JobResult::SongReady { generation, song, waveform, levels, warning } = result else {
            return;
        };
        if generation != self.jobs.song_generation || self.doc_session.document.is_none() {
            return;
        }
        self.playback.song = song;
        self.playback.waveform = waveform;
        self.playback.song_wave_levels = levels;
        self.jobs.song_loading = false;
        self.playback.waveform_revision += 1;
        if let Some(w) = warning {
            self.shell.warnings.push(w);
        }
        if let Some((loaded, (saved_left, saved_right, saved_cycle))) = self.editor_view.pending_locators.take()
            && loaded == (self.editor_view.locator_left, self.editor_view.locator_right)
        {
            let duration = self.duration_ms();
            self.editor_view.locator_left = saved_left.clamp(0.0, duration);
            self.editor_view.locator_right = saved_right.unwrap_or(duration).clamp(0.0, duration);
            // R before L is a skip range, so only equal locators turn the cycle off.
            self.editor_view.cycle = saved_cycle && self.editor_view.locator_left != self.editor_view.locator_right;
            self.cycle_changed();
        }
        self.sync_audio();
        if std::mem::take(&mut self.jobs.pending_play_on_song) {
            let start = self.playback.playback_start;
            self.set_playback_position(start);
            self.playback.return_position = self.playback.playback_start;
            if let Some(sim) = &mut self.playback.simulated_playing {
                *sim = true;
            }
            if let Some(a) = &self.playback.audio {
                a.play(true);
            }
            #[cfg(test)]
            {
                self.playback.started_play_count += 1;
            }
            if self.shell.status == "Loading song…" {
                self.shell.status = "Difficulty loaded".into();
            }
        } else if self.shell.status == "Loading song…" {
            self.shell.status = "Difficulty loaded".into();
        }
        self.bump_view_revision();
    }

    pub fn active_song_clip(&self) -> Option<Arc<AudioClip>> {
        if self.playback.monitor_stem && self.playback.drum_stem.is_some() { self.playback.drum_stem.clone() } else { self.playback.song.clone() }
    }

    /// Shared, read-only analysis input independent of which track is audible.
    /// No stem is returned until both its spectral and fine levels are ready.
    pub fn drum_guide_waveform(&self) -> Option<(Arc<Vec<WaveBin>>, Arc<WaveLevels>)> {
        Some((self.playback.drum_stem_waveform.clone()?, self.playback.drum_stem_wave_levels.clone()?))
    }

    pub fn active_waveform(&self) -> &[WaveBin] {
        if self.playback.monitor_stem
            && let Some(wf) = self.playback.drum_stem_waveform.as_deref()
        {
            return wf;
        }
        &self.playback.waveform
    }

    /// The song's levels, to keep them past this frame.
    pub fn song_wave_levels(&self) -> Option<std::sync::Arc<WaveLevels>> {
        self.playback.song_wave_levels.clone()
    }

    /// The min/max/RMS columns of `active_waveform` (the song, or the drum stem while it plays),
    /// or none while they are not built.
    pub fn active_wave_levels(&self) -> Option<&WaveLevels> {
        if self.playback.monitor_stem && self.playback.drum_stem_waveform.is_some() {
            return self.playback.drum_stem_wave_levels.as_deref();
        }
        self.playback.song_wave_levels.as_deref().filter(|_| !self.playback.waveform.is_empty())
    }

    pub fn has_drum_stem(&self) -> bool {
        self.playback.drum_stem.is_some()
    }

    pub fn is_monitoring_stem(&self) -> bool {
        self.playback.monitor_stem && self.playback.drum_stem.is_some()
    }

    pub fn drum_stem_path(&self) -> Option<&Path> {
        self.playback.drum_stem_path.as_deref()
    }

    pub fn drum_stem_name(&self) -> Option<String> {
        if self.playback.drum_stem.is_none() && !self.playback.drum_stem_loading {
            return None;
        }
        self.playback.drum_stem_path.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned())
    }

    pub fn load_drum_stem(&mut self, path: PathBuf) {
        if self.doc_session.document.is_none() {
            return;
        }
        let was_monitoring = self.playback.monitor_stem;
        self.playback.drum_stem_path = Some(path.clone());
        self.playback.drum_stem = None;
        self.playback.drum_stem_waveform = None;
        self.playback.drum_stem_wave_levels = None;
        self.playback.monitor_stem = false;
        if was_monitoring {
            self.playback.waveform_revision += 1;
            self.sync_audio();
        }
        self.shell.status = "Loading drum stem…".into();
        self.spawn_drum_stem_decode(path, true);
        let _ = self.save_session();
        self.bump_view_revision();
    }

    pub fn clear_drum_stem(&mut self) {
        self.playback.drum_stem_cancel.store(true, Ordering::Relaxed);
        self.playback.drum_stem_job = None;
        self.playback.drum_stem_loading = false;
        self.playback.drum_stem_auto_monitor = false;
        self.playback.drum_stem_generation += 1;
        let had_stem = self.playback.drum_stem_path.is_some() || self.playback.drum_stem.is_some();
        let was_monitoring = self.playback.monitor_stem;
        self.playback.drum_stem_path = None;
        self.playback.drum_stem = None;
        self.playback.drum_stem_waveform = None;
        self.playback.drum_stem_wave_levels = None;
        self.playback.monitor_stem = false;
        if was_monitoring {
            self.playback.waveform_revision += 1;
            self.sync_audio();
        }
        if had_stem {
            self.shell.status = "Drum stem cleared".into();
            let _ = self.save_session();
        }
        self.bump_view_revision();
    }

    pub fn toggle_monitor_stem(&mut self) -> bool {
        if self.doc_session.document.is_none() {
            return false;
        }
        if self.playback.drum_stem.is_none() {
            self.shell.status =
                if self.playback.drum_stem_loading { "Loading drum stem…".into() } else { "No drum stem attached — click + Stem to load one".into() };
            self.bump_view_revision();
            return false;
        }
        self.playback.monitor_stem = !self.playback.monitor_stem;
        self.playback.waveform_revision += 1;
        self.sync_audio();
        self.shell.status = if self.playback.monitor_stem {
            let name = self.drum_stem_name().unwrap_or_else(|| "stem".into());
            format!("Monitoring drum stem ({name})")
        } else {
            "Monitoring song".into()
        };
        self.bump_view_revision();
        self.playback.monitor_stem
    }

    pub(crate) fn spawn_drum_stem_decode(&mut self, path: PathBuf, auto_monitor: bool) {
        self.playback.drum_stem_cancel.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.playback.drum_stem_cancel = cancel.clone();
        let (send, receive) = mpsc::channel();
        self.playback.drum_stem_job = Some(receive);
        self.playback.drum_stem_loading = true;
        self.playback.drum_stem_auto_monitor = auto_monitor;
        self.playback.drum_stem_generation += 1;
        let generation = self.playback.drum_stem_generation;
        std::thread::spawn(move || {
            if cancel.load(Ordering::Relaxed) {
                let _ = send.send(JobResult::DrumStemReady { generation, path, clip: None, waveform: Vec::new(), levels: None, warning: None });
                return;
            }
            let (clip, (waveform, levels), warning) = match dawsu_audio::decode_with_cancel(&path, &|| cancel.load(Ordering::Relaxed)) {
                Ok(audio) => {
                    let wf = if cancel.load(Ordering::Relaxed) { (Vec::new(), None) } else { wave_display(&audio) };
                    (Some(audio), wf, None)
                }
                Err(e) => {
                    if cancel.load(Ordering::Relaxed) {
                        (None, (Vec::new(), None), None)
                    } else {
                        (None, (Vec::new(), None), Some(format!("Drum stem unavailable: {e}")))
                    }
                }
            };
            let _ = send.send(JobResult::DrumStemReady { generation, path, clip, waveform, levels, warning });
        });
    }

    pub(crate) fn apply_drum_stem_job_result(&mut self, result: JobResult) {
        let JobResult::DrumStemReady { generation, path, clip, waveform, levels, warning } = result else { return };
        if generation != self.playback.drum_stem_generation || self.doc_session.document.is_none() {
            return;
        }
        self.playback.drum_stem_loading = false;
        let auto_monitor = std::mem::take(&mut self.playback.drum_stem_auto_monitor);
        if let Some(clip) = clip {
            self.playback.drum_stem_path = Some(path);
            self.playback.drum_stem = Some(clip);
            self.playback.drum_stem_waveform = Some(Arc::new(waveform));
            self.playback.drum_stem_wave_levels = levels;
            if auto_monitor {
                self.playback.monitor_stem = true;
                self.playback.waveform_revision += 1;
                self.sync_audio();
                // Set once the WAV has decoded, so nothing reports "ready" before it is.
                self.shell.status = "Drum stem ready. Press T to flip between Song and Drums.".into();
            } else if self.shell.status == "Loading drum stem…" {
                self.shell.status = "Drum stem ready (press T to toggle)".into();
            }
        } else {
            self.playback.drum_stem_path = None;
            self.playback.drum_stem = None;
            self.playback.drum_stem_waveform = None;
            self.playback.drum_stem_wave_levels = None;
            self.playback.monitor_stem = false;
            if let Some(w) = warning {
                self.shell.warnings.push(w);
            }
            if self.shell.status == "Loading drum stem…" {
                self.shell.status = "Drum stem unavailable".into();
            }
        }
        self.bump_view_revision();
    }

    pub fn play_pause(&mut self) {
        self.play_pause_from(None);
    }
    pub fn play_pause_from(&mut self, start: Option<f64>) {
        if self.doc_session.document.is_none() {
            return;
        }
        if self.transport_playing() {
            self.stop_transport();
            return;
        }
        if self.plugins.live_sync.is_transport_synced(&self.shell.preferences)
            && (self.shell.preferences.live_sync_audio_routing == dawsu_live_sync::SyncAudioRouting::VisualOnly
                || self.controls_leader_playback() && (start.is_some() || self.waiting_for_leader_position()))
        {
            if let Some(ms) = start {
                self.seek(ms);
            }
            self.notify_outbound_play_toggle(true);
            return;
        }
        self.start_local_playback(start);
        self.notify_outbound_play_toggle(self.is_playing());
    }

    fn start_local_playback(&mut self, start: Option<f64>) {
        if self.jobs.song_loading && self.jobs.pending_play_on_song && start.is_none() {
            self.jobs.pending_play_on_song = false;
            self.shell.status = "Loading song…".into();
            self.bump_view_revision();
            return;
        }
        if let Some(start) = start {
            self.seek(start);
        } else {
            self.playback.playback_start = self.position_ms();
        }
        self.playback.return_position = self.playback.playback_start;
        if self.jobs.song_loading {
            self.jobs.pending_play_on_song = true;
            self.shell.status = "Loading song…".into();
            self.bump_view_revision();
            return;
        }
        self.sync_edited_schedule();
        if let Some(sim) = &mut self.playback.simulated_playing {
            *sim = true;
        }
        if let Some(a) = &self.playback.audio {
            a.play(true);
        }
        #[cfg(test)]
        {
            self.playback.started_play_count += 1;
        }
    }
    /// Plays from `start` whether or not it is already playing (play_pause_from toggles).
    pub fn play_from(&mut self, start: f64) {
        if self.doc_session.document.is_some() {
            self.start_local_playback(Some(start));
        }
    }

    pub fn stop(&mut self) {
        self.jobs.pending_play_on_song = false;
        let mut returned = false;
        if let Some(sim) = &mut self.playback.simulated_playing {
            *sim = false;
            if self.shell.preferences.return_on_stop {
                self.playback.playback_start = self.playback.return_position;
                returned = true;
            }
        }
        if let Some(a) = &self.playback.audio {
            a.play(false);
            if self.shell.preferences.return_on_stop {
                self.playback.playback_start = self.playback.return_position;
                a.seek(self.playback.return_position);
                returned = true;
            }
        }
        if returned {
            self.playback.playhead_seek_revision = self.playback.playhead_seek_revision.wrapping_add(1);
        }
    }
    pub fn seek(&mut self, ms: f64) {
        self.set_playback_position(ms);
        self.playback.playhead_seek_revision = self.playback.playhead_seek_revision.wrapping_add(1);
        if self.plugins.live_sync.is_transport_synced(&self.shell.preferences) {
            self.capture_pending_user_seek(dawsu_audio::monotonic_now_ns());
        }
    }
    pub(crate) fn playback_song_gain(&self) -> f32 {
        if crate::keysound_ops::song_muted_by_solo(self) || self.live_sync_mutes_song() { 0.0 } else { self.shell.preferences.effective_song_gain() }
    }

    pub fn playback_hitsound_gain(&self) -> f32 {
        let muted = crate::keysound_ops::hitsound_bus_muted_by_solo(self) || self.live_sync_mutes_hitsounds();
        if muted { 0.0 } else { self.shell.preferences.effective_hitsound_gain() }
    }

    /// Moves the Song, Hitsounds or Master fader. No lane or hit shows these gains, so the scene stays.
    pub fn set_bus_gain(&mut self, change: impl FnOnce(&mut Preferences)) {
        change(&mut self.shell.preferences);
        self.apply_bus_gains();
        self.playback.bus_gain_revision = self.playback.bus_gain_revision.wrapping_add(1);
    }

    pub fn gains_changed(&mut self) {
        self.apply_bus_gains();
        self.bump_view_revision();
    }

    fn apply_bus_gains(&mut self) {
        self.shell.preferences.master_gain = self.shell.preferences.master_gain.clamp(0.0, 1.0);
        self.shell.preferences.hitsound_gain = self.shell.preferences.hitsound_gain.clamp(0.0, 2.0);
        if let Some(a) = &self.playback.audio {
            a.gains(self.playback_song_gain(), self.shell.preferences.master_gain);
            a.hitsound_gain(self.playback_hitsound_gain());
        }
    }
    pub fn cycle_changed(&mut self) {
        self.sync_live_sync_audio_cycle();
        if let Some(a) = &self.playback.audio {
            a.offset(self.editor_view.song_offset);
        }
        self.bump_view_revision();
    }
    pub fn lane_clip(&self, lane: &SampleIdentity) -> Option<Arc<AudioClip>> {
        self.clip_for_lane(lane).cloned()
    }
    pub(crate) fn clip_for_lane(&self, lane: &SampleIdentity) -> Option<&Arc<AudioClip>> {
        let model = self.document()?.composer.hitsounds().lane(lane)?;
        self.playback.samples.get(&model.plays_as())
    }
    pub fn audition(&self, lane: &SampleIdentity) {
        self.audition_lane(lane, 1.0);
    }
    /// How a drum hit on `lane` without a velocity of its own is played, when the lane is one part
    /// of a note's velocities; `None` leaves it to the hit's volume.
    pub(crate) fn part_strike(&self, lane: &SampleIdentity) -> Option<&dawsu_hitsounding::model::DrumStrike> {
        let (generation, parts) = &self.editor_view.drum_parts;
        (*generation == self.document_generation()).then(|| parts.get(lane)).flatten()
    }
    pub(crate) fn audition_lane(&self, lane: &SampleIdentity, gain: f32) {
        if let Some(vst) = &self.plugins.drum_vst
            && let Some(note) = vst.routed_note_for(lane)
        {
            let audible = !self.playback.muted.contains(lane) && (self.playback.solo.is_empty() || self.playback.solo.contains(lane));
            if audible {
                let velocity = self
                    .editor_view
                    .drum_inputs
                    .as_ref()
                    .filter(|(generation, _)| *generation == self.document_generation() && self.editor_view.drum_row_groups.is_some())
                    .and_then(|(_, routes)| routes.defaults.get(lane))
                    .map_or_else(|| drum_vst::gain_to_midi_velocity(gain), |strike| strike.velocity);
                vst.preview(note, velocity);
            }
            return;
        }
        if let (Some(a), Some(clip)) = (&self.playback.audio, self.listen_clip_for_lane(lane)) {
            let gain = dawsu_hitsounding::listen::gain(lane, (gain * 100.0).round() as i32) as f32;
            a.audition(clip.clone(), gain * self.lane_gain(lane));
        }
    }
    pub fn audition_sample_file(&mut self, source: &Path) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before previewing a sample.".into());
        }
        let clip = self.sample_file_clip(source)?;
        if let Some(audio) = &self.playback.audio {
            audio.audition(clip, 1.0);
        }
        Ok(())
    }
    /// The length in ms and the outline (`AudioClip::peaks`) of a sample file on disk.
    pub fn sample_file_outline(&mut self, source: &Path, bars: usize) -> Result<(f64, Vec<f32>), String> {
        let clip = self.sample_file_clip(source)?;
        Ok((clip.duration_ms(), clip.peaks(bars)))
    }
    /// A sample file's audio, decoded again only when the file changed on disk since the last call.
    pub(crate) fn sample_file_clip(&mut self, source: &Path) -> Result<Arc<AudioClip>, String> {
        let stamp = sample_watch::file_stamp(source).ok_or_else(|| format!("Reading {}", source.display()))?;
        if let Some((path, kept, clip)) = &self.playback.sample_file
            && path == source
            && *kept == stamp
        {
            return Ok(clip.clone());
        }
        let clip = dawsu_audio::decode(source)?;
        self.playback.sample_file = Some((source.to_path_buf(), stamp, clip.clone()));
        Ok(clip)
    }
    pub fn is_muted(&self, lane: &SampleIdentity) -> bool {
        self.playback.muted.contains(lane)
    }
    pub fn is_solo(&self, lane: &SampleIdentity) -> bool {
        self.playback.solo.contains(lane)
    }
    pub fn mute(&mut self, lane: SampleIdentity) {
        toggle(&mut self.playback.muted, lane);
        self.sync_audio();
        self.bump_view_revision();
    }
    pub fn set_lane_muted(&mut self, lane: &SampleIdentity, muted: bool) {
        match (muted, self.playback.muted.iter().position(|id| id == lane)) {
            (true, None) => self.playback.muted.push(lane.clone()),
            (false, Some(pos)) => {
                self.playback.muted.remove(pos);
            }
            _ => return,
        }
        self.sync_audio();
        self.bump_view_revision();
    }
    pub fn solo(&mut self, lane: SampleIdentity) {
        toggle(&mut self.playback.solo, lane);
        self.sync_audio();
        self.bump_view_revision();
    }
    pub fn song_solo(&self) -> bool {
        self.playback.song_solo
    }

    pub fn set_song_solo(&mut self, on: bool) {
        if self.doc_session.document.is_some() && self.playback.song_solo != on {
            self.playback.song_solo = on;
            self.sync_audio();
            self.bump_view_revision();
        }
    }

    pub fn hitsounds_solo(&self) -> bool {
        self.playback.hitsounds_solo
    }

    pub fn audio_peaks(&self) -> (f32, f32, f32) {
        self.playback.audio.as_ref().map_or((0.0, 0.0, 0.0), |a| a.peaks())
    }

    pub fn audio_telemetry(&self) -> Option<AudioTelemetryHandle> {
        self.playback.audio.as_ref().map(AudioEngine::telemetry_handle)
    }

    pub fn spectrum_tap(&self) -> Option<Arc<dawsu_audio::SpectrumTap>> {
        self.playback.audio.as_ref().map(AudioEngine::spectrum_tap)
    }

    pub fn spectrum_enabled(&self) -> bool {
        self.playback.spectrum_enabled
    }

    pub fn set_spectrum_tap_enabled(&mut self, enabled: bool) {
        self.playback.spectrum_enabled = enabled;
        if let Some(engine) = &self.playback.audio {
            engine.set_spectrum_tap_enabled(enabled);
        }
        self.bump_view_revision();
    }

    pub fn set_hitsounds_solo(&mut self, on: bool) {
        if self.doc_session.document.is_some() && self.playback.hitsounds_solo != on {
            self.playback.hitsounds_solo = on;
            self.sync_audio();
            self.bump_view_revision();
        }
    }

    pub fn lane_gain(&self, lane: &SampleIdentity) -> f32 {
        self.playback.lane_gains.get(lane).copied().unwrap_or(1.0)
    }

    pub fn set_lane_gain(&mut self, lane: SampleIdentity, gain: f32) {
        self.set_lane_gains([(lane, gain)]);
    }

    /// Sets the gains of lanes that move together, and builds the sounds to play again only once.
    pub(crate) fn set_lane_gains(&mut self, gains: impl IntoIterator<Item = (SampleIdentity, f32)>) {
        let mut changed = false;
        for (lane, gain) in gains.into_iter().filter(|(_, gain)| gain.is_finite()) {
            let clamped = gain.clamp(0.0, 2.0);
            if (clamped - 1.0).abs() < 1e-4 {
                self.playback.lane_gains.remove(&lane);
            } else {
                self.playback.lane_gains.insert(lane, clamped);
            }
            changed = true;
        }
        if changed {
            self.sync_audio();
            self.bump_view_revision();
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        if self.jobs.busy || self.doc_session.document.is_none() {
            return;
        }
        if !speed.is_finite() || !(0.25..=1.5).contains(&speed) {
            self.shell.error = Some("Playback speed must be between 25% and 150%".into());
            self.bump_view_revision();
            return;
        }
        let speed = if (speed - 1.0).abs() < 0.001 { 1.0 } else { speed };
        self.playback.playback_speed = speed;
        self.sync_audio();
        self.shell.status = format!("Playback speed: {:.0}%", speed * 100.0);
        self.bump_view_revision();
    }

    pub fn set_keep_pitch(&mut self, enabled: bool) {
        if self.shell.preferences.keep_pitch == enabled {
            return;
        }
        self.shell.preferences.keep_pitch = enabled;
        if let Some(a) = &self.playback.audio {
            a.keep_pitch(enabled);
        }
        self.save_preferences();
        self.shell.status = if enabled { "Keep pitch during speed changes: On".into() } else { "Keep pitch during speed changes: Off".into() };
        self.bump_view_revision();
    }

    #[cfg(test)]
    pub(crate) fn scheduled_sounds(&self, d: &Document) -> Vec<ScheduledSound> {
        self.scheduled_audio_and_midi(d).0
    }
    pub(crate) fn scheduled_audio_and_midi(&self, d: &Document) -> (Vec<ScheduledSound>, Vec<drum_vst::DrumMidiCue>) {
        let composer = &d.composer;
        cue_schedule::build_cues(self, composer.hitsounds(), &composer.listen_muted, |id| self.playback_clip(composer.hitsounds(), id))
    }
    pub(crate) fn sync_edited_schedule(&mut self) {
        if !self.is_stroke_open()
            && self.doc_session.document.as_ref().is_some_and(|d| {
                d.composer.history.version() != self.playback.cached_version || d.composer.listen_version != self.playback.cached_listen_version
            })
        {
            self.sync_audio();
        }
    }

    pub(crate) fn sync_audio(&mut self) {
        if let Some(d) = &self.doc_session.document {
            self.playback.cached_version = d.composer.history.version();
            self.playback.cached_listen_version = d.composer.listen_version;
            let (cues, midi_cues) = self.playback_cues(d);
            if let Some(vst) = &self.plugins.drum_vst {
                vst.set_schedule(midi_cues);
            }
            self.sync_keysound_vst_schedules();
            if let Some(a) = &self.playback.audio {
                a.keep_pitch(self.shell.preferences.keep_pitch);
                a.load_at_speed(self.active_song_clip(), cues, self.playback.playback_speed);
                a.gains(self.playback_song_gain(), self.shell.preferences.master_gain);
                a.hitsound_gain(self.playback_hitsound_gain());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::mapset_overview::PlaybackTarget;
    use crate::*;
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    struct SilentDrumProcessor;
    impl drum_vst::DrumBlockProcessor for SilentDrumProcessor {
        fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_audio_instruments::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
            left.fill(0.0);
            right.fill(0.0);
            true
        }
    }

    fn lane(sound: Hitsound) -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(0) }
    }

    fn diff(version: &str, objects: &str) -> String {
        format!(
            "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:{version}\nCreator:m\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n{objects}"
        )
    }

    fn poll_until(app: &mut Application, what: &str, mut done: impl FnMut(&Application) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(app) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            app.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn sorted(mut cues: Vec<drum_vst::DrumMidiCue>) -> Vec<drum_vst::DrumMidiCue> {
        cues.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
        cues
    }

    /// Clears the live schedule, runs `sync_audio` and reads back what it scheduled.
    fn resync_and_read_back(app: &mut Application) -> Vec<drum_vst::DrumMidiCue> {
        let vst = app.plugins.drum_vst.as_ref().unwrap();
        vst.set_schedule(Vec::new());
        assert!(vst.scheduled_cues().is_empty());
        app.sync_audio();
        app.plugins.drum_vst.as_ref().unwrap().scheduled_cues()
    }

    #[test]
    fn sync_audio_sends_the_playback_cues_to_the_drum_vst_schedule() {
        let scratch = Scratch::new("sync-audio-drum-vst-schedule");
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let open = folder.join("Song (m) [Open].osu");
        let hard = folder.join("Song (m) [Hard].osu");
        std::fs::write(&open, diff("Open", "256,192,2000,1,0,0:0:0:0:\n256,192,1000,1,8,0:0:0:0:\n")).unwrap();
        std::fs::write(&hard, diff("Hard", "256,192,500,1,0,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:\n")).unwrap();

        let mut app = Application::headless();
        app.request_open(open.clone());
        poll_until(&mut app, "the open job", |a| !a.jobs.busy);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        let (mut handle, _source) =
            drum_vst::DrumVstLiveHandle::new("vst-test".into(), "Test Drum Kit".into(), "test-kit.vst3".into(), None, true, Box::new(SilentDrumProcessor));
        handle.set_routed_notes(HashMap::from([(lane(Hitsound::Normal), 36), (lane(Hitsound::Clap), 38)]));
        app.plugins.drum_vst = Some(handle);
        let at = |cues: &[drum_vst::DrumMidiCue]| cues.iter().map(|c| (c.at_ms, c.note)).collect::<Vec<_>>();

        // The open difficulty is the playback target.
        let scheduled = resync_and_read_back(&mut app);
        assert_eq!(scheduled, sorted(app.playback_cues(app.document().unwrap()).1));
        assert_eq!(at(&scheduled), [(1000.0, 36), (1000.0, 38), (2000.0, 36)], "sorted by time");

        // A soloed closed difficulty is the playback target: its cues reach the schedule.
        app.request_mapset_overview(true, None);
        poll_until(&mut app, "the overview rows", |a| !a.mapset_overview_in_flight() && a.mapset_overview().rows.len() == 2);
        let hard_row = app.mapset_overview().rows.iter().find(|r| r.version == "Hard").unwrap().path.clone();
        app.set_overview_solo(Some(hard_row.clone())).unwrap();
        poll_until(&mut app, "the listen job", |a| !a.jobs.async_jobs.mapset_overview.playback.job_running());
        assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard_row));
        let scheduled = resync_and_read_back(&mut app);
        assert_eq!(scheduled, sorted(app.playback_cues(app.document().unwrap()).1));
        assert_eq!(at(&scheduled), [(500.0, 36), (1500.0, 36), (1500.0, 38)], "the soloed difficulty only");
    }
}
