//! Frozen, pre-insert comparisons and the live master pass. Neither edits the session.
use super::{Application, Arc, AtomicBool, AudioClip, Ordering, cue_schedule, mpsc};
use crate::ViewStateToken;
use dawsu_audio::{LimiterPass, Passage};
use dawsu_editor_composer::HitKey;
use dawsu_sample_analysis::spectrum::{SPECTRUM_BINS, passage_spectrum};

#[derive(Clone)]
pub struct MixHit {
    pub name: String,
    pub ms: f64,
    generation: u64,
    version: u64,
    key: HitKey,
}
pub struct Comparison {
    pub hit: MixHit,
    pub has_song: bool,
    pub bands: [[f32; SPECTRUM_BINS]; 3],
    clips: [Arc<AudioClip>; 3],
}
pub struct ComparisonJob {
    token: (ViewStateToken, u64),
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Comparison>,
    result: Option<Comparison>,
}
impl Drop for ComparisonJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
impl ComparisonJob {
    pub fn poll(&mut self, app: &Application) -> Result<Option<&Comparison>, &'static str> {
        if self.token != (app.view_state_token().without_transport(), app.playback.bus_gain_revision) {
            self.cancel.store(true, Ordering::Relaxed);
            return Err("Inputs changed. Freeze again.");
        }
        if self.result.is_none() {
            match self.rx.try_recv() {
                Ok(result) => self.result = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => return Err("Could not compare these sounds."),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        Ok(self.result.as_ref())
    }
}
impl Comparison {
    pub fn audition(&self, app: &Application, index: usize) -> Result<(), &'static str> {
        let engine = app.playback.audio.as_ref().ok_or("Audio output unavailable.")?;
        if !engine.is_stream_alive() || engine.is_listening() {
            return Err("Stop Listen and check the audio output.");
        }
        if app.is_playing() {
            return Err("Pause playback to hear one source.");
        }
        if app.playback_hitsound_gain() == 0. {
            return Err("The Hitsounds bus is muted.");
        }
        let clip = self.clips.get(index).ok_or("Unknown source.")?;
        engine.audition(clip.clone(), 1. / app.playback_hitsound_gain());
        Ok(())
    }
}

impl Application {
    fn mix_hit(&self, key: HitKey) -> Option<MixHit> {
        let c = &self.document()?.composer;
        let m = c.hitsounds().moments().get(key.moment)?;
        m.has_hit(&key.lane).then(|| MixHit {
            name: crate::lane_name(&key.lane),
            ms: m.time().ms(),
            key,
            generation: self.document_generation(),
            version: c.history.version(),
        })
    }

    pub fn selected_mix_hit(&self) -> Option<MixHit> {
        let keys = self.document()?.composer.selected.items();
        if keys.len() != 1 {
            return None;
        }
        self.mix_hit(keys.iter().next()?.clone())
    }

    pub fn nearby_mix_hits(&self, ms: f64) -> Vec<MixHit> {
        let Some(doc) = self.document() else { return vec![] };
        let moments = doc.composer.hitsounds().moments();
        let mut order = self.editor_view.moment_order.lock().unwrap();
        order
            .window(doc, self.document_generation(), ms - 80., ms + 40.)
            .iter()
            .flat_map(|&moment| moments[moment].hits().map(move |lane| HitKey { moment, lane: lane.clone() }))
            .filter_map(|k| self.mix_hit(k))
            .take(12)
            .collect()
    }

    pub fn compare_mix_hit(&self, hit: MixHit) -> Result<ComparisonJob, &'static str> {
        if self.overview_solo().is_some() {
            return Err("Return to the open difficulty first.");
        }
        if self.document_generation() != hit.generation || self.document().is_none_or(|d| d.composer.history.version() != hit.version) {
            return Err("Hit changed. Select it again.");
        }
        let (sounds, selected) = cue_schedule::comparison(self, &hit.key).ok_or("Hit unavailable. Check mutes, live instruments and missing samples.")?;
        let input = Passage {
            song: self.active_song_clip(),
            offset_ms: self.song_offset(),
            song_gain: self.playback_song_gain(),
            hits_gain: self.playback_hitsound_gain(),
            sounds,
            selected,
        };
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::Builder::new()
            .name("mix-comparison".into())
            .spawn(move || {
                let Some(clips) = input.render(&stop) else { return };
                let clips = clips.map(Arc::new);
                let mut bands = [[0.; SPECTRUM_BINS]; 3];
                for (i, c) in clips.iter().enumerate() {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    bands[i] = passage_spectrum(&c.samples, c.sample_rate);
                }
                let _ = tx.send(Comparison { hit, has_song: input.song.is_some(), bands, clips });
            })
            .map_err(|_| "Could not start comparison.")?;
        Ok(ComparisonJob { token: (self.view_state_token().without_transport(), self.playback.bus_gain_revision), cancel, rx, result: None })
    }

    pub fn measure_limiter_loop(&mut self) -> Result<LimiterPass, &'static str> {
        if self.live_sync_osu_scroll_active() {
            return Err("Turn off transport sync to measure a local loop.");
        }
        if !self.cycle_enabled() || self.locator_left() < 0. || self.locator_left() >= self.locator_right() {
            return Err("Set L before R and turn on Cycle.");
        }
        if self.jobs.song_loading || self.overview_solo().is_some() {
            return Err("Wait for the open difficulty to finish loading and clear any difficulty solo.");
        }
        let engine = self.playback.audio.as_ref().ok_or("Audio output unavailable.")?;
        if !engine.is_stream_alive() || engine.is_listening() {
            return Err("Stop Listen and check the audio output.");
        }
        self.play_from(self.locator_left());
        self.playback.audio.as_ref().and_then(|a| a.measure_loop()).ok_or("Could not start capture. Try again.")
    }
}

/// Exercise the real render path without a hardware device in headless UI tests.
#[doc(hidden)]
pub fn measure_test_loop(samples: Vec<f32>, rate: u32, left: f64, right: f64) -> LimiterPass {
    let mut h = dawsu_audio::RtBenchHarness::new(rate, 2);
    let load = h.prepare_load(Some(Arc::new(AudioClip { samples, channels: 1, sample_rate: rate })), vec![], 1.);
    h.push_prepared_load(load);
    h.seek(left);
    h.cycle(Some((left, right)));
    h.play(true);
    let pass = h.measure_loop();
    let mut out = [0.; 1024];
    for _ in 0..=((right - left) * rate as f64 / 512000.) as usize {
        h.fill(&mut out);
    }
    pass
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/app_playback/overlap/tests.rs"]
mod tests;
