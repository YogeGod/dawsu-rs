//! One sound clock for transport, decoded samples and metronome cues.
use crate::ClickSetup;
use dawsu_audio::AudioClip;
use dawsu_timing::{meter::ClickCue, sheet::Beat};
use std::sync::{Arc, Mutex};
use std::thread;

#[cfg(test)]
mod counted_tests;
mod render;
#[cfg(test)]
mod sound_tests;
mod sounds;
#[cfg(test)]
mod tests;
mod worker;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Bass,
    High,
}

#[derive(Clone)]
struct State {
    clip: Option<Arc<AudioClip>>,
    monitor: Option<Arc<AudioClip>>,
    beats: Arc<[Beat]>,
    clicks: Option<Arc<[ClickCue]>>,
    setup: ClickSetup,
    audition: Option<(ClickSetup, u8)>,
    audition_id: u64,
    range: Option<(f64, f64)>,
    gains: (f32, f32),
    speed: f64,
    filter: Filter,
    position: f64,
    playing: bool,
    seek_id: u64,
    play_id: u64,
    load_id: u64,
}
impl Default for State {
    fn default() -> Self {
        Self {
            clip: None,
            monitor: None,
            beats: Arc::default(),
            clicks: None,
            setup: ClickSetup::default(),
            audition: None,
            audition_id: 0,
            range: None,
            gains: (0.75, 0.65),
            speed: 1.,
            filter: Filter::All,
            position: 0.,
            playing: false,
            seek_id: 0,
            play_id: 0,
            load_id: 0,
        }
    }
}
impl State {
    fn clicks_changed(&self, old: &Self) -> bool {
        if self.setup != old.setup {
            return true;
        }
        match (&self.clicks, &old.clicks) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, None) => !Arc::ptr_eq(&self.beats, &old.beats),
            _ => true,
        }
    }
    fn duration(&self) -> f64 {
        self.clip.as_ref().map_or(0., |c| c.duration_ms())
    }
}

#[derive(Default)]
struct Status {
    position: f64,
    playing: bool,
    error: Option<String>,
    play_id: u64,
    seek_id: u64,
}

// Only exchange snapshots under this lock. Opening, filtering, scheduling,
// engine calls and retirement all happen after releasing it.
#[derive(Default)]
struct Mailbox {
    request: Option<State>,
    status: Status,
    closed: bool,
}

#[derive(Default)]
pub struct Player {
    state: State,
    mailbox: Option<Arc<Mutex<Mailbox>>>,
    error: Option<String>,
}
impl Player {
    pub fn new() -> Self {
        let mut player = Self::silent();
        let mailbox = Arc::new(Mutex::new(Mailbox::default()));
        let inbox = mailbox.clone();
        match thread::Builder::new().name("timing-player".into()).spawn(move || worker::run(inbox)) {
            Ok(_) => player.mailbox = Some(mailbox),
            Err(e) => player.error = Some(format!("Could not start the player. {e}")),
        }
        player
    }
    pub fn silent() -> Self {
        Self::default()
    }
    fn send(&mut self) {
        if let Some(mailbox) = &self.mailbox {
            let previous = mailbox.lock().unwrap().request.replace(self.state.clone());
            drop(previous);
        }
    }
    pub fn poll(&mut self) {
        let Some(mailbox) = &self.mailbox else { return };
        if let Ok(inbox) = mailbox.try_lock() {
            let status = &inbox.status;
            if (self.state.play_id, self.state.seek_id) == (status.play_id, status.seek_id) {
                self.state.position = status.position;
                self.state.playing = status.playing;
                self.error.clone_from(&status.error);
            }
        }
    }
    pub fn load(&mut self, clip: Arc<AudioClip>, beats: &[Beat]) {
        self.state.clip = Some(clip);
        self.state.monitor = None;
        self.state.clicks = None;
        self.state.setup = ClickSetup::default();
        self.state.audition = None;
        self.state.audition_id += 1;
        self.state.beats = beats.into();
        self.state.range = None;
        self.state.position = 0.;
        self.state.playing = false;
        self.state.load_id += 1;
        self.state.seek_id += 1;
        self.state.play_id += 1;
        self.send();
    }
    pub(crate) fn set_monitor(&mut self, clip: Option<Arc<AudioClip>>) {
        self.state.monitor = clip;
        self.send();
    }
    pub fn set_beats(&mut self, beats: &[Beat]) {
        self.set_counted_beats(beats, None);
    }
    pub(crate) fn set_counted_beats(&mut self, beats: &[Beat], clicks: Option<Arc<[ClickCue]>>) {
        self.set_click_track(beats, clicks, ClickSetup::default());
    }
    pub fn audition_click(&mut self, setup: ClickSetup, level: u8) {
        if !(1..=4).contains(&level) || setup.slots[usize::from(level - 1)].volume == 0 || setup.validate().is_err() {
            self.stop_click_audition();
            return;
        }
        self.state.audition = Some((setup, level));
        self.state.audition_id += 1;
        self.send();
    }
    pub fn stop_click_audition(&mut self) {
        if self.state.audition.take().is_some() {
            self.state.audition_id += 1;
            self.send();
        }
    }
    pub(crate) fn set_click_track(&mut self, beats: &[Beat], clicks: Option<Arc<[ClickCue]>>, setup: ClickSetup) {
        self.state.setup = setup;
        self.state.clicks = clicks;
        self.state.beats = beats.into();
        self.send();
    }
    pub fn play(&mut self, on: bool) {
        let duration = self.state.duration();
        self.state.playing = on && duration > 0. && (self.mailbox.is_some() || self.error.is_none());
        if on && self.state.position >= duration {
            self.state.position = self.state.range.map_or(0., |r| r.0);
            self.state.seek_id += 1;
        }
        self.state.play_id += 1;
        self.send();
    }
    pub fn seek(&mut self, ms: f64) {
        if !ms.is_finite() {
            return;
        }
        self.state.position = ms.clamp(0., self.state.duration());
        self.state.seek_id += 1;
        self.send();
    }
    pub fn set_loop(&mut self, range: Option<(f64, f64)>) {
        let duration = self.state.duration();
        self.state.range = range.filter(|&(a, b)| a.is_finite() && b.is_finite() && a >= 0. && a < b && b <= duration);
        self.send();
    }
    pub fn set_speed(&mut self, speed: f64) {
        if speed.is_finite() {
            self.state.speed = speed.clamp(0.25, 1.);
            self.send();
        }
    }
    pub(crate) fn gains(&self) -> (f32, f32) {
        self.state.gains
    }
    #[cfg(test)]
    pub(crate) fn scheduled_beats(&self) -> &[Beat] {
        &self.state.beats
    }
    pub fn set_gains(&mut self, song: f32, click: f32) {
        let gain = |v: f32| if v.is_finite() { v.clamp(0., 1.) } else { 0. };
        self.state.gains = (gain(song), gain(click));
        self.send();
    }
    pub fn set_filter(&mut self, filter: Filter) {
        self.state.filter = filter;
        self.send();
    }
    pub fn position_ms(&self) -> f64 {
        self.state.position
    }
    pub(crate) fn tap_clock(&self) -> (u64, u64, bool, f64) {
        (self.state.play_id, self.state.seek_id, self.state.playing, self.state.speed)
    }
    pub fn is_playing(&self) -> bool {
        self.state.playing
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        if let Some(mailbox) = &self.mailbox {
            mailbox.lock().unwrap().closed = true;
        }
    }
}
