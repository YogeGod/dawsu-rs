//! One selected one-shot. The worker owns each claim until the history edit succeeds.
pub(crate) mod files;
mod rules;
use crate::{Application, mixer_fx::lane_strip, pending::Pending};
use dawsu_audio::AudioClip;
use dawsu_editor_composer::HitKey;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{listen, rules::read_sample_file_name};
use dawsu_sample_editor::{WaveformSummary, build_waveform_summary, hit_tail::cut};
pub use rules::{CutoffDraft, Example};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
};

#[derive(Clone)]
struct Input {
    generation: u64,
    path: PathBuf,
    version: u64,
    pending: u64,
    key: HitKey,
    source: String,
    original: Arc<AudioClip>,
    volume: i32,
    fader: f32,
}

pub struct HitTail {
    input: Input,
    at_ms: f64,
    next: Option<(f64, i32)>,
    rx: Option<mpsc::Receiver<Result<Done, String>>>,
    wave: WaveformSummary,
    name: String,
    digest: String,
    end: usize,
}

enum Done {
    Ready(WaveformSummary, String, String),
    Play(Arc<AudioClip>),
    Apply(Arc<AudioClip>, Pending, mpsc::Sender<()>),
}

impl HitTail {
    pub fn occurrence(&self) -> (f64, i32) {
        (self.at_ms, self.input.volume)
    }
    pub fn next_occurrence(&self) -> Option<(f64, i32)> {
        self.next
    }
    pub fn loading(&self) -> bool {
        self.rx.is_some()
    }
    pub fn source(&self) -> &str {
        &self.input.source
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn end(&self) -> usize {
        self.end
    }
    pub fn waveform(&self) -> &WaveformSummary {
        &self.wave
    }
    pub fn min_end(&self) -> usize {
        (self.input.original.sample_rate as usize * 12 + 500) / 1000
    }
    pub fn ms(&self, frames: usize) -> f64 {
        frames as f64 * 1000. / self.input.original.sample_rate as f64
    }
    fn start(&mut self, work: impl FnOnce(mpsc::Sender<Result<Done, String>>) -> Result<(), String> + Send + 'static) -> Result<(), String> {
        if self.loading() {
            return Err("Wait for the preview.".into());
        }
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("hit-tail".into())
            .spawn(move || {
                if let Err(e) = work(tx.clone()) {
                    let _ = tx.send(Err(e));
                }
            })
            .map_err(|e| e.to_string())?;
        self.rx = Some(rx);
        Ok(())
    }
}

impl Application {
    pub(crate) fn focus_shortened_hit(&mut self, lane: SampleIdentity) {
        self.restore_active_lane(Some(lane));
        self.editor_view.tail_focus = Some((self.document_generation(), self.active_lane()));
    }

    pub fn take_tail_focus(&mut self) -> Option<usize> {
        let (generation, row) = self.editor_view.tail_focus.take()?;
        (generation == self.document_generation() && self.active_lane() == row).then_some(row)
    }

    fn tail_input(&self) -> Result<Input, String> {
        let doc = self.document().ok_or("Open a map first.")?;
        let composer = &doc.composer;
        if self.is_playing() || self.tap_recording_armed() || self.midi_recorder_armed() {
            return Err("Stop playback and recording first.".into());
        }
        if self.is_busy() || self.save_review_pending() || self.is_stroke_open() || composer.history.is_transaction_open() {
            return Err("Finish the current edit first.".into());
        }
        let selected = composer.selected.items();
        let key = selected.iter().next().filter(|_| selected.len() == 1).ok_or("Select one hit.")?.clone();
        let hits = composer.hitsounds();
        let moment = hits.moments().get(key.moment).filter(|m| m.has_hit(&key.lane)).ok_or("This hit changed.")?;
        let played = hits.lane(&key.lane).ok_or("This lane changed.")?.plays_as();
        self.check_tail_route(&key.lane, &played)?;
        let SampleIdentity::File(source) = &played else { return Err("Choose a hit with an available mapset sample.".into()) };
        let original = self.lane_clip(&key.lane).ok_or("The original sample is unavailable.")?;
        if self.listen_clip_for_lane(&key.lane).is_none_or(|clip| !Arc::ptr_eq(clip, &original)) {
            return Err("Turn off the sound preview before shortening a hit.".into());
        }
        let rate = original.sample_rate as usize;
        if !(8000..=48000).contains(&rate)
            || !(1..=2).contains(&original.channels)
            || !(1 + (rate * 12 + 500) / 1000..=rate * 30).contains(&(original.samples.len() / original.channels))
        {
            return Err("Choose a mono or stereo sample longer than 12 ms, up to 30 seconds at 8\u{2013}48 kHz.".into());
        }
        Ok(Input {
            generation: self.document_generation(),
            path: doc.path.clone(),
            version: composer.history.version(),
            pending: doc.pending.revision(),
            volume: moment.hit_volume(&key.lane),
            key,
            source: source.clone(),
            original,
            fader: self.lane_gain(&played),
        })
    }

    fn check_tail_route(&self, lane: &SampleIdentity, played: &SampleIdentity) -> Result<(), String> {
        if self.drum_vst().is_some_and(|v| v.routed_note_for(lane).is_some() || v.routed_note_for(played).is_some()) {
            return Err("Render the instrument to a sample before shortening a hit.".into());
        }
        if crate::sound_groups::is_slider_identity(lane) || self.part_strike(lane).is_some() {
            return Err("Choose a one-shot without a velocity route.".into());
        }
        if self.is_muted(lane) || self.is_muted(played) || self.is_solo(lane) || self.is_solo(played) {
            return Err("Clear this lane\u{2019}s mute or solo first.".into());
        }
        if self.plugins.mixer_fx.session().strips.contains_key(&lane_strip(played)) {
            return Err("Bounce the lane effects first to keep their sound.".into());
        }
        Ok(())
    }

    pub fn open_hit_tail(&mut self) -> Result<(), String> {
        let input = self.tail_input()?;
        let doc = self.document().unwrap();
        let pending = doc.pending.clone();
        let lanes = doc.composer.lanes.clone();
        // Snapshot once when opening. The comparison never scans the map during painting.
        let moments = doc.composer.hitsounds().moments();
        let at_ms = moments[input.key.moment].time().ms();
        let next = moments[input.key.moment + 1..].iter().find(|m| m.has_hit(&input.key.lane)).map(|m| (m.time().ms(), m.hit_volume(&input.key.lane)));
        let mut tail = HitTail { at_ms, next, input: input.clone(), rx: None, wave: Default::default(), name: String::new(), digest: String::new(), end: 0 };
        tail.start(move |tx| {
            let root = input.path.parent().ok_or("Missing mapset folder.")?;
            let digest = files::source(root, &pending, &input.source, &input.original, &input.key.lane)?;
            let name = files::allocate(root, &pending, &lanes, &input.key.lane)?;
            let wave = build_waveform_summary(&input.original, 0., 1., 560);
            let _ = tx.send(Ok(Done::Ready(wave, name, digest)));
            Ok(())
        })?;
        self.editor_view.hit_tail = Some(tail);
        self.bump_view_revision();
        Ok(())
    }
    pub fn hit_tail(&self) -> Option<&HitTail> {
        self.editor_view.hit_tail.as_ref()
    }
    pub fn cancel_hit_tail(&mut self) {
        self.editor_view.hit_tail = None;
        self.bump_view_revision();
    }
    pub fn set_hit_tail_end(&mut self, end: usize) {
        if let Some(tail) = self.editor_view.hit_tail.as_mut()
            && !tail.loading()
        {
            tail.end = end.clamp(tail.min_end(), tail.wave.frames - 1);
            self.bump_view_revision();
        }
    }

    fn validate_tail(&self, tail: &HitTail) -> Result<(), String> {
        let now = self.tail_input()?;
        let old = &tail.input;
        if old.generation != now.generation
            || old.path != now.path
            || old.version != now.version
            || old.pending != now.pending
            || old.key != now.key
            || old.source != now.source
            || !Arc::ptr_eq(&old.original, &now.original)
            || old.fader != now.fader
            || old.volume != now.volume
        {
            return Err("The map, sound or selection changed. Reopen Shorten hit.".into());
        }
        if !tail.name.is_empty() {
            let file = SampleIdentity::File(tail.name.clone());
            let lane = read_sample_file_name(&tail.name).unwrap_or_else(|| file.clone());
            self.check_tail_route(&lane, &file)?;
            if self.lane_gain(&file) != 1.0 {
                return Err("This name already has a Mixer setting.".into());
            }
        }
        Ok(())
    }

    pub fn render_hit_tail(&mut self, apply: bool) -> Result<(), String> {
        self.validate_tail(self.hit_tail().ok_or("Choose a hit first.")?)?;
        let mut pending = self.document().unwrap().pending.clone();
        let tail = self.editor_view.hit_tail.as_mut().unwrap();
        let input = tail.input.clone();
        let name = tail.name.clone();
        let digest = tail.digest.clone();
        let end = tail.end;
        tail.start(move |tx| {
            let clip = Arc::new(cut(&input.original, end)?);
            if !apply {
                let _ = tx.send(Ok(Done::Play(clip)));
                return Ok(());
            }
            let bytes = crate::choke_bake::encode_cut(&clip.samples, clip.sample_rate, clip.channels)?;
            let root = input.path.parent().ok_or("Missing mapset folder.")?;
            let before = pending.clone();
            let file = pending.add(&name, &bytes)?;
            // Hashing and keeping a file can take time. Read the original and the siblings
            // again *after* staging, with the listing from before our own claim.
            let checked = files::source(root, &before, &input.source, &input.original, &input.key.lane).and_then(|current| {
                if current != digest {
                    return Err("The original sample changed.".into());
                }
                files::check_slot(root, &before, &name, None)
            });
            if let Err(error) = checked {
                pending.release_matching(&name, &file.sha256);
                return Err(error);
            }
            let (accept, reply) = mpsc::channel();
            if tx.send(Ok(Done::Apply(clip, pending.clone(), accept))).is_err() || reply.recv().is_err() {
                pending.release_matching(&name, &file.sha256);
            }
            Ok(())
        })?;
        self.bump_view_revision();
        Ok(())
    }

    pub fn poll_hit_tail(&mut self) -> Result<(), String> {
        let Some(mut tail) = self.editor_view.hit_tail.take() else { return Ok(()) };
        let Some(rx) = tail.rx.take() else {
            self.editor_view.hit_tail = Some(tail);
            return Ok(());
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                tail.rx = Some(rx);
                self.editor_view.hit_tail = Some(tail);
                return Ok(());
            }
            Err(_) => return Err("Shorten hit stopped.".into()),
        };
        self.bump_view_revision();
        self.validate_tail(&tail)?;
        let input = &tail.input;
        match result? {
            Done::Ready(wave, name, digest) => {
                tail.end = (wave.frames / 2).max(tail.min_end());
                tail.wave = wave;
                tail.name = name;
                tail.digest = digest;
            }
            Done::Play(clip) => {
                if let Some(audio) = &self.playback.audio {
                    audio.audition(clip, listen::gain(&input.key.lane, input.volume) as f32 * input.fader);
                }
            }
            Done::Apply(clip, pending, accept) => {
                let doc = self.doc_session.document.as_mut().unwrap();
                let lane = doc.composer.shorten_hit(&input.key, &tail.name)?;
                doc.pending = pending;
                let tracked = doc.track_render(&[(tail.name.clone(), clip.clone())]);
                tracked.reused.insert(input.source.clone(), tail.digest);
                if matches!(input.key.lane, SampleIdentity::Standard { .. }) {
                    tracked.standard.insert(input.key.lane.clone(), Some(input.source.clone()));
                    tracked.standard.insert(lane.clone(), Some(tail.name.clone()));
                }
                let _ = accept.send(());
                let file = SampleIdentity::File(tail.name.clone());
                self.playback.samples.insert(file.clone(), clip);
                self.remember_versions([], file.clone());
                if input.fader != 1.0 {
                    self.playback.lane_gains.insert(file, input.fader);
                }
                self.focus_shortened_hit(lane);
                self.shell.status = format!("Shortened one hit \u{b7} {}", tail.name);
                self.record_shared_base_overrides_if_needed();
                self.sync_audio();
                self.refresh_recovery_edit();
                return Ok(());
            }
        }
        self.editor_view.hit_tail = Some(tail);
        Ok(())
    }
}
#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/hit_tail/tests.rs"]
mod tests;
