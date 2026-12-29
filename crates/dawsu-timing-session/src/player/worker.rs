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
    fn update(&mut self, state: &State) -> Result<Option<Arc<AudioClip>>, String> {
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
        Ok(None)
    }
}

#[derive(Default)]
struct Output {
    engine: Option<AudioEngine>,
    applied: State,
    source: Option<Arc<AudioClip>>,
    filters: Filters,
    status: Status,
}
impl Output {
    fn fail(&mut self, error: String) {
        self.applied = State::default();
        self.engine = None;
        self.source = None;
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
        if self.status.error.is_some() {
            return Ok(());
        }
        let song = self.filters.update(state)?;
        if self.engine.is_none() {
            if !self.status.playing || song.is_none() {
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
        }
        if let Some(clip) = song.or_else(|| self.source.clone())
            && (self.source.as_ref().is_none_or(|s| !Arc::ptr_eq(s, &clip)) || old.gains.0 != state.gains.0)
        {
            engine.set_live_source(Some(Box::new(render::Song(clip.clone(), state.gains.0))));
            self.source = Some(clip);
        }
        if loaded || !Arc::ptr_eq(&state.beats, &old.beats) || state.speed != old.speed || state.gains.1 != old.gains.1 {
            let cues = render::clicks(&state.beats, state.duration(), state.gains.1, [1., 1.]);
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
        if let Err(e) = output.update(&state, || AudioEngine::open(None)) {
            output.fail(e);
        }
        mailbox.lock().unwrap().status = Status { error: output.status.error.clone(), ..output.status };
        thread::park_timeout(Duration::from_millis(6));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
