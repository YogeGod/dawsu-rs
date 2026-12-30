use super::{AudioClip, Filter, Mailbox, State, Status, render};
use dawsu_audio::AudioEngine;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct Job {
    key: (u64, Filter),
    stop: Arc<AtomicBool>,
    handle: JoinHandle<Result<Arc<AudioClip>, String>>,
}
impl Drop for Filters {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.stop.store(true, Ordering::Relaxed);
        }
    }
}

#[derive(Default)]
struct Filters {
    job: Option<Job>,
    ready: Option<((u64, Filter), Arc<AudioClip>)>,
}

impl Filters {
    // At most one extra render in flight. Don't queue whole songs during
    // rapid filter changes, or hold the output worker up during either pass.
    fn update(&mut self, state: &State, was_monitoring: bool) -> Result<Option<Arc<AudioClip>>, String> {
        let key = (state.load_id, state.filter);
        if self.ready.as_ref().is_some_and(|(k, _)| *k != key) {
            self.ready = None;
        }
        if let Some(job) = &self.job {
            if job.key != key {
                job.stop.store(true, Ordering::Relaxed);
            }
            if job.handle.is_finished() {
                let job = self.job.take().unwrap();
                if job.key == key && !job.stop.load(Ordering::Relaxed) {
                    let result = job.handle.join().map_err(|_| "The song filter stopped.")??;
                    self.ready = Some((key, result));
                }
            }
        }
        let Some(clip) = &state.clip else { return Ok(None) };
        if let Some(monitor) = &state.monitor {
            return Ok(Some(monitor.clone()));
        }
        if state.filter == Filter::All {
            return Ok(Some(clip.clone()));
        }
        if let Some((_, song)) = &self.ready {
            return Ok(Some(song.clone()));
        }
        if self.job.is_none() {
            let stop = Arc::new(AtomicBool::new(false));
            let cancel = stop.clone();
            let input = clip.clone();
            let handle = thread::Builder::new()
                .name("timing-filter".into())
                .spawn(move || render::filtered(&input, key.1, &|| cancel.load(Ordering::Relaxed)))
                .map_err(|e| format!("Could not start the song filter. {e}"))?;
            self.job = Some(Job { key, stop, handle });
        }
        // Never keep playing the stem while the original filter renders.
        Ok(was_monitoring.then(|| clip.clone()))
    }
}

#[derive(Default)]
struct Output {
    engine: Option<AudioEngine>,
    applied: State,
    source: Option<render::Song>,
    monitoring: bool,
    filters: Filters,
    fade_done: Option<Arc<AtomicBool>>,
    status: Status,
    audition_id: u64,
}
fn live_source(
    previous: Option<&render::Song>,
    next: &render::Song,
    continuous: bool,
    fade_done: &mut Option<Arc<AtomicBool>>,
) -> Option<Box<dyn dawsu_audio::LiveAudioSource>> {
    if let Some(from) = previous {
        let changed = !Arc::ptr_eq(&from.0, &next.0) || from.1 != next.1;
        if continuous && changed {
            let (fade, done) = render::crossfade(from.clone(), next.clone());
            *fade_done = Some(done);
            return Some(fade);
        }
        if !changed && fade_done.is_none() {
            return None;
        }
    }
    // A completed blend needs only its destination, even on a playing transport.
    *fade_done = None;
    Some(Box::new(next.clone()))
}

impl Output {
    fn fail(&mut self, error: String) {
        self.applied = State::default();
        self.engine = None;
        self.source = None;
        self.monitoring = false;
        self.fade_done = None;
        self.status.playing = false;
        self.status.error = Some(error);
    }
    fn update(&mut self, state: &State, open: impl FnOnce() -> Result<AudioEngine, String>) -> Result<(), String> {
        let new_play = state.play_id != self.status.play_id;
        let seek = state.seek_id != self.status.seek_id;
        if seek {
            self.status.position = state.position;
            self.status.seek_id = state.seek_id;
        }
        if new_play {
            self.status.play_id = state.play_id;
            self.status.playing = state.playing;
            self.status.error = None;
        }
        if let Some(engine) = &self.engine {
            engine.collect_retired();
            if !engine.is_stream_alive() {
                return Err("Audio output disconnected. Check your device and press Play to retry.".into());
            }
        }
        let audition = state.audition.is_some() && self.audition_id != state.audition_id;
        if audition {
            self.status.error = None;
        }
        if self.status.error.is_some() {
            return Ok(());
        }
        let song = self.filters.update(state, self.monitoring && self.applied.load_id == state.load_id)?;
        if self.engine.is_none() {
            if !audition && (!self.status.playing || song.is_none()) {
                return Ok(());
            }
            let engine = open().map_err(|e| format!("Could not open audio output. {e} Press Play to retry."))?;
            engine.keep_pitch(false);
            self.engine = Some(engine);
            // Opening can outlast several UI updates. Re-read the latest
            // request before scheduling any sound on this device.
            return Ok(());
        }
        let engine = self.engine.as_ref().unwrap();
        let old = &self.applied;
        let loaded = state.load_id != old.load_id;
        if loaded || (!self.status.playing && old.playing) {
            engine.play(false);
        }
        if loaded {
            engine.clear_live_source();
            self.source = None;
            self.monitoring = false;
            self.fade_done = None;
        }

        let fading = self.fade_done.as_ref().is_some_and(|done| !done.load(Ordering::Relaxed));
        let continuous = self.status.playing && old.playing && !seek && !loaded;
        // Let a short blend finish before taking the latest request. This
        // also bounds the number of sources if the user toggles rapidly.
        if !(continuous && fading)
            && let Some(clip) = song.or_else(|| self.source.as_ref().map(|s| s.0.clone()))
        {
            let next = render::Song(clip, state.gains.0);
            if let Some(source) = live_source(self.source.as_ref(), &next, continuous, &mut self.fade_done) {
                engine.set_live_source(Some(source));
                self.source = Some(next);
                self.monitoring = state.monitor.is_some();
            }
        }
        if loaded || state.clicks_changed(old) || state.speed != old.speed || state.gains.1 != old.gains.1 {
            let cues = render::schedule(state);
            engine.load_at_speed(None, cues, state.speed);
        }
        if loaded || old.range != state.range {
            engine.cycle(state.range);
        }
        if loaded || seek {
            engine.seek(self.status.position);
        }
        let playing = self.status.playing && self.source.is_some();
        if playing && (loaded || !old.playing) {
            engine.play(true);
        }
        self.applied = state.clone();
        self.applied.playing = playing;
        self.status.position = engine.position_ms().min(state.duration());
        if playing && state.range.is_none() && self.status.position >= state.duration() {
            engine.play(false);
            self.status.playing = false;
            self.applied.playing = false;
        }
        Ok(())
    }
}

pub(super) fn run(mailbox: Arc<Mutex<Mailbox>>) {
    let mut output = Output::default();
    let mut state = State::default();
    loop {
        let request = {
            let mut inbox = mailbox.lock().unwrap();
            if inbox.closed {
                return;
            }
            inbox.request.take()
        };
        if let Some(next) = request {
            state = next;
        }
        let already_open = output.engine.is_some();
        if let Err(e) = output.update(&state, || AudioEngine::open(None)) {
            output.audition_id = state.audition_id;
            output.fail(e);
        } else if already_open
            && output.audition_id != state.audition_id
            && let Some(engine) = &output.engine
        {
            output.audition_id = state.audition_id;
            engine.stop_auditions();
            if let Some(request) = state.audition {
                let (clip, gain) = super::sounds::audition(request);
                // Opening a device, scheduling a song or generating a voice
                // can outlast the request. Never replay a superseded hit.
                let current = {
                    let inbox = mailbox.lock().unwrap();
                    !inbox.closed && inbox.request.as_ref().is_none_or(|next| next.audition_id == state.audition_id)
                };
                if current {
                    engine.audition(clip, gain);
                }
            }
        }
        mailbox.lock().unwrap().status = Status { error: output.status.error.clone(), ..output.status };
        thread::park_timeout(Duration::from_millis(6));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn click_only_fades_the_same_source_once_in_each_direction() {
        let clip = Arc::new(AudioClip { samples: vec![1.; 4800], channels: 1, sample_rate: 48000 });
        let mut previous = render::Song(clip.clone(), 0.75);
        let mut done = None;
        for target in [0., 0.75] {
            let next = render::Song(clip.clone(), target);
            let mut source = live_source(Some(&previous), &next, true, &mut done).unwrap();
            let mut left = [0.; 256];
            let mut right = [0.; 256];
            source.process_timeline_block(&mut left, &mut right, 48000, true, 10., 1.);
            assert_eq!(left, right);
            for (i, sample) in left.iter().enumerate() {
                let t = i.min(240) as f32 / 240.;
                assert!((sample - (previous.1 * (1. - t) + target * t)).abs() < 1e-6);
            }
            assert_eq!(left[240], target);
            assert!(done.as_ref().unwrap().load(Ordering::Relaxed));
            // Retire the blend once. Repeating the transport state must not start another.
            assert!(live_source(Some(&next), &next, true, &mut done).is_some());
            assert!(done.is_none());
            assert!(live_source(Some(&next), &next, true, &mut done).is_none());
            assert!(live_source(Some(&next), &previous, false, &mut done).is_some());
            assert!(done.is_none());
            previous = next;
        }
    }

    #[test]
    fn monitor_bypasses_filter_and_exits_to_mix_while_filter_pending() {
        let clip = |v| Arc::new(AudioClip { samples: vec![v; 4800], channels: 1, sample_rate: 48000 });
        let (mix, stem, bass) = (clip(0.1), clip(0.2), clip(0.3));
        let mut state = State { clip: Some(mix.clone()), monitor: Some(stem.clone()), filter: Filter::Bass, ..State::default() };
        let mut filters = Filters::default();
        assert!(Arc::ptr_eq(&filters.update(&state, false).unwrap().unwrap(), &stem));
        assert!(filters.job.is_none());
        filters.ready = Some(((state.load_id, Filter::Bass), bass.clone()));
        assert!(Arc::ptr_eq(&filters.update(&state, false).unwrap().unwrap(), &stem));
        state.monitor = None;
        assert!(Arc::ptr_eq(&filters.update(&state, false).unwrap().unwrap(), &bass));
        state.filter = Filter::High;
        assert!(Arc::ptr_eq(&filters.update(&state, true).unwrap().unwrap(), &mix));
    }
    #[test]
    fn paused_audition_opens_output_once_and_cancel_prevents_retry() {
        let mut output = Output::default();
        let mut player = super::super::Player::silent();
        player.audition_click(Default::default(), 2);
        let error = output.update(&player.state, || Err("No device".into())).unwrap_err();
        assert!(error.contains("No device"));
        assert!(!output.status.playing);
        output.fail(error);
        player.stop_click_audition();
        output.update(&player.state, || panic!("cancelled audition opened output")).unwrap();
        player.audition_click(Default::default(), 2);
        assert!(output.update(&player.state, || Err("Retry".into())).unwrap_err().contains("Retry"));
    }
    #[test]
    fn failed_open_stops_and_only_retries_on_request() {
        let mut output = Output::default();
        let mut state = State {
            clip: Some(Arc::new(AudioClip { samples: vec![0.; 4800], channels: 1, sample_rate: 48000 })),
            seek_id: 1,
            position: 30.,
            playing: true,
            play_id: 1,
            ..State::default()
        };
        let error = output.update(&state, || Err("No output".into())).unwrap_err();
        output.fail(error);
        assert!(output.status.error.as_ref().unwrap().contains("No output"));
        assert!(!output.status.playing);
        assert_eq!(output.status.position, 30.);
        output.update(&state, || panic!("unrequested retry")).unwrap();
        state.play_id += 1;
        assert!(output.update(&state, || Err("Retry".into())).unwrap_err().contains("Retry"));
    }
}
