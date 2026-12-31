//! Real-time Drum VST3 playback on MIDI channel 10, live audition and lane-to-MIDI routing.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock, Weak};

use dawsu_audio::{LiveAudioSource, SpscConsumer, SpscProducer, spsc_ring};
pub use dawsu_audio_instruments::ShmEvent;
use dawsu_audio_instruments::{MAX_EVENTS, MidiStateTracker, ShmChannel};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};

/// Fixed MIDI Channel 10 (0-indexed 9) status bytes.
pub const NOTE_OFF_CH10: u8 = 0x89;
pub const NOTE_ON_CH10: u8 = 0x99;
pub const CC_CH10: u8 = 0xB9;
pub const CC_ALL_SOUND_OFF: u8 = 120;
pub const CC_ALL_NOTES_OFF: u8 = 123;

/// One scheduled drum MIDI trigger on the timeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrumMidiCue {
    pub at_ms: f64,
    pub note: u8,
    pub velocity: u8,
}

/// Trait over the stereo audio/MIDI block processor so `DrumVstLiveSource` can be tested
/// without spawning a real VST3 sidecar binary.
pub trait DrumBlockProcessor: Send {
    fn process_block(&mut self, sample_rate: f64, events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool;

    /// Plug-in processing latency in samples (for MIDI lookahead delay compensation).
    fn latency_samples(&self) -> u32 {
        0
    }
}

impl DrumBlockProcessor for ShmChannel {
    fn process_block(&mut self, sample_rate: f64, events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
        ShmChannel::process_block(self, sample_rate, events, left, right)
    }

    fn latency_samples(&self) -> u32 {
        ShmChannel::latency_samples(self)
    }
}

const PREVIEW_RING_CAPACITY: usize = 256;
const MAX_ACTIVE_RELEASES: usize = 128;

/// UI/Application-side handle for controlling a live VST3 drum instrument without locking
/// the audio thread.
#[derive(Debug)]
pub struct DrumVstLiveHandle {
    pub instance_id: String,
    pub plugin_name: String,
    pub plugin_path: String,
    pub plugin_uid: Option<String>,
    enabled: Arc<AtomicBool>,
    schedule: Arc<RwLock<Vec<DrumMidiCue>>>,
    /// Lock-free 128-note choke group table (`0` = no choke group, `1..=255` = choke group ID).
    choke_groups: Arc<[AtomicU8; 128]>,
    preview_tx: Mutex<SpscProducer<(u8, u8), PREVIEW_RING_CAPACITY>>,
    routed_notes: HashMap<SampleIdentity, u8>,
    muted_vst_lanes: HashSet<SampleIdentity>,
    cached_note_names: Vec<(u8, String)>,
    /// Holds the source from the end of one audio output to the start of the next.
    returned: Arc<Mutex<Option<DrumVstLiveSource>>>,
}

impl DrumVstLiveHandle {
    pub fn new(
        instance_id: String,
        plugin_name: String,
        plugin_path: String,
        plugin_uid: Option<String>,
        enabled: bool,
        processor: Box<dyn DrumBlockProcessor>,
    ) -> (Self, DrumVstLiveSource) {
        let enabled_flag = Arc::new(AtomicBool::new(enabled));
        let schedule = Arc::new(RwLock::new(Vec::new()));
        let choke_groups: Arc<[AtomicU8; 128]> = Arc::new(std::array::from_fn(|_| AtomicU8::new(0)));
        let (preview_tx, preview_rx) = spsc_ring::<(u8, u8), PREVIEW_RING_CAPACITY>();
        let returned = Arc::new(Mutex::new(None));
        let source_returns_to = Arc::downgrade(&returned);
        let handle = Self {
            instance_id,
            plugin_name,
            plugin_path,
            plugin_uid,
            enabled: enabled_flag.clone(),
            schedule: schedule.clone(),
            choke_groups: choke_groups.clone(),
            preview_tx: Mutex::new(preview_tx),
            routed_notes: HashMap::new(),
            muted_vst_lanes: HashSet::new(),
            cached_note_names: Vec::new(),
            returned,
        };
        let source = DrumVstLiveSource {
            processor,
            enabled: enabled_flag,
            schedule,
            choke_groups,
            preview_rx,
            events: Vec::with_capacity(MAX_EVENTS),
            active_releases: Vec::with_capacity(MAX_ACTIVE_RELEASES),
            midi_state: MidiStateTracker::new(),
            was_enabled: enabled,
            needs_reset: false,
            last_block_end_ms: None,
            fired_until: None,
            returns_to: source_returns_to,
        };
        (handle, source)
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    pub fn set_schedule(&self, mut cues: Vec<DrumMidiCue>) {
        cues.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
        if let Ok(mut guard) = self.schedule.write() {
            *guard = cues;
        }
    }

    /// The cues the audio thread reads now, in schedule order (test read-back of `set_schedule`).
    #[cfg(test)]
    pub(crate) fn scheduled_cues(&self) -> Vec<DrumMidiCue> {
        self.schedule.read().map(|guard| guard.clone()).unwrap_or_default()
    }

    /// Maps MIDI note numbers (`0..=127`) to a choke group ID (`1..=255`, `0` clears).
    pub fn set_choke_groups(&self, groups: HashMap<u8, u8>) {
        for note in 0..128u8 {
            let gid = groups.get(&note).copied().unwrap_or(0);
            self.choke_groups[note as usize].store(gid, Ordering::Relaxed);
        }
    }

    pub(crate) fn choke_snapshot(&self) -> [u8; 128] {
        std::array::from_fn(|i| self.choke_groups[i].load(Ordering::Relaxed))
    }

    pub fn set_routed_notes(&mut self, notes: HashMap<SampleIdentity, u8>) {
        self.routed_notes = notes;
    }

    pub fn routed_notes(&self) -> &HashMap<SampleIdentity, u8> {
        &self.routed_notes
    }

    pub fn cached_note_names(&self) -> &[(u8, String)] {
        &self.cached_note_names
    }

    pub fn set_cached_note_names(&mut self, names: Vec<(u8, String)>) {
        self.cached_note_names = names;
    }

    pub fn muted_vst_lanes(&self) -> &HashSet<SampleIdentity> {
        &self.muted_vst_lanes
    }

    pub fn is_lane_vst_muted(&self, lane: &SampleIdentity) -> bool {
        self.muted_vst_lanes.contains(lane)
    }

    pub fn set_lane_vst_muted(&mut self, lane: &SampleIdentity, muted: bool) {
        if muted {
            self.muted_vst_lanes.insert(lane.clone());
        } else {
            self.muted_vst_lanes.remove(lane);
        }
    }

    /// Toggles VST3 routing off/on for one lane. Returns `true` when routed to VST3,
    /// `false` when bypassed back to sample playback.
    pub fn toggle_lane_vst(&mut self, lane: &SampleIdentity) -> bool {
        if self.muted_vst_lanes.remove(lane) {
            true
        } else {
            self.muted_vst_lanes.insert(lane.clone());
            false
        }
    }

    pub fn routed_note_for(&self, lane: &SampleIdentity) -> Option<u8> {
        if !self.is_enabled() || self.muted_vst_lanes.contains(lane) {
            return None;
        }
        self.routed_notes.get(lane).copied()
    }

    /// The source of an audio output that ended, for the next output. Hits that were auditioned
    /// without an output are not played later.
    pub fn reclaim_source(&self) -> Option<DrumVstLiveSource> {
        let mut source = self.returned.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        while source.preview_rx.try_pop().is_some() {}
        Some(source)
    }

    pub fn preview(&self, note: u8, velocity: u8) {
        if self.is_enabled() {
            let mut tx = self.preview_tx.lock().unwrap_or_else(|e| e.into_inner());
            let _ = tx.try_push((note & 0x7F, velocity.clamp(1, 127)));
        }
    }
}

/// Audio-thread `LiveAudioSource` driving a live VST3 drum instrument in 512-frame blocks.
pub struct DrumVstLiveSource {
    processor: Box<dyn DrumBlockProcessor>,
    enabled: Arc<AtomicBool>,
    schedule: Arc<RwLock<Vec<DrumMidiCue>>>,
    choke_groups: Arc<[AtomicU8; 128]>,
    preview_rx: SpscConsumer<(u8, u8), PREVIEW_RING_CAPACITY>,
    events: Vec<ShmEvent>,
    /// `(midi_note, frames_remaining_until_note_off)` — 100 ms release window.
    active_releases: Vec<(u8, usize)>,
    midi_state: MidiStateTracker,
    was_enabled: bool,
    needs_reset: bool,
    last_block_end_ms: Option<f64>,
    /// `(play position at the end of the last block, timeline ms fired up to)`. Kept across
    /// `reset()` so a forward jump shorter than the plug-in latency does not fire cues twice.
    fired_until: Option<(f64, f64)>,
    /// Where the source goes when its audio output ends. Gone when the kit was unloaded.
    returns_to: Weak<Mutex<Option<DrumVstLiveSource>>>,
}

impl std::fmt::Debug for DrumVstLiveSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DrumVstLiveSource").finish_non_exhaustive()
    }
}

/// Stands in for the instrument in a source that was handed back.
struct NoInstrument;

impl DrumBlockProcessor for NoInstrument {
    fn process_block(&mut self, _sample_rate: f64, _events: &[ShmEvent], _left: &mut [f32], _right: &mut [f32]) -> bool {
        false
    }
}

impl Drop for DrumVstLiveSource {
    /// Hands the source back while the kit is loaded. No source is dropped while an output plays.
    fn drop(&mut self) {
        let Some(returned) = self.returns_to.upgrade() else {
            return;
        };
        self.reset();
        let emptied = Self {
            processor: Box::new(NoInstrument),
            enabled: Arc::clone(&self.enabled),
            schedule: Arc::clone(&self.schedule),
            choke_groups: Arc::clone(&self.choke_groups),
            preview_rx: spsc_ring().1,
            events: Vec::new(),
            active_releases: Vec::new(),
            midi_state: MidiStateTracker::new(),
            was_enabled: false,
            needs_reset: false,
            last_block_end_ms: None,
            fired_until: None,
            returns_to: Weak::new(),
        };
        let source = std::mem::replace(self, emptied);
        *returned.lock().unwrap_or_else(|e| e.into_inner()) = Some(source);
    }
}

impl DrumVstLiveSource {
    fn push_event(&mut self, offset: usize, status: u8, data1: u8, data2: u8) {
        let d1 = data1 & 0x7F;
        let d2 = data2 & 0x7F;
        self.midi_state.track_event(status, d1, d2);
        if self.events.len() < MAX_EVENTS {
            self.events.push(ShmEvent { offset: offset as i32, status, data1: d1, data2: d2, pad: 0 });
        }
    }

    fn trigger_note(&mut self, offset: usize, note: u8, velocity: u8, release_frames: usize, sample_rate: u32) {
        let note = note & 0x7F;
        let velocity = velocity.clamp(1, 127);
        // Lock-free choke group lookup on the real-time audio thread: notes in a choke group hold
        // open for 4 s so a later peer trigger (e.g. closed hat after open hat) cuts it cleanly.
        let gid = self.choke_groups[note as usize].load(Ordering::Relaxed);
        let effective_release = if gid != 0 {
            let mut i = 0;
            while i < self.active_releases.len() {
                let (active_note, deadline) = self.active_releases[i];
                if active_note != note && self.choke_groups[(active_note & 0x7F) as usize].load(Ordering::Relaxed) == gid {
                    self.push_event(offset.min(deadline), NOTE_OFF_CH10, active_note, 0);
                    self.active_releases.swap_remove(i);
                } else {
                    i += 1;
                }
            }
            (sample_rate.max(1) as usize).saturating_mul(4).max(release_frames)
        } else {
            release_frames
        };
        // Retrigger on an active note: emit Note Off right before Note On at the same offset.
        if let Some(existing) = self.active_releases.iter_mut().find(|(n, _)| *n == note) {
            let deadline = existing.1;
            existing.1 = offset + effective_release;
            self.push_event(offset.min(deadline), NOTE_OFF_CH10, note, 0);
        } else if self.active_releases.len() < self.active_releases.capacity() {
            self.active_releases.push((note, offset + effective_release));
        }
        self.push_event(offset, NOTE_ON_CH10, note, velocity);
    }
}

impl LiveAudioSource for DrumVstLiveSource {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool) {
        self.process_timeline_block(left, right, sample_rate, is_playing, 0.0, 1.0);
    }

    fn process_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool, position_ms: f64, speed: f64) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        let rate = sample_rate.max(1) as f64;
        if !self.enabled.load(Ordering::Relaxed) {
            // Drain any stale preview events while disabled and flush active notes cleanly once.
            while self.preview_rx.try_pop().is_some() {}
            if self.was_enabled {
                self.was_enabled = false;
                self.events.clear();
                self.midi_state.flush_channel(9, 0, &mut self.events, MAX_EVENTS);
                if !self.events.is_empty() {
                    let _ = self.processor.process_block(rate, &self.events, &mut left[..frames], &mut right[..frames]);
                }
            }
            if !self.active_releases.is_empty() || self.needs_reset {
                self.active_releases.clear();
                self.needs_reset = false;
            }
            self.last_block_end_ms = None;
            self.fired_until = None;
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            return;
        }
        self.was_enabled = true;

        self.events.clear();
        let release_frames = ((sample_rate / 10) as usize).max(1); // 100 ms

        if self.needs_reset || (!is_playing && self.last_block_end_ms.is_some()) {
            if !is_playing {
                self.fired_until = None;
            }
            self.needs_reset = false;
            self.active_releases.clear();
            self.last_block_end_ms = None;
            self.midi_state.flush_channel(9, 0, &mut self.events, MAX_EVENTS);
        }

        // Live preview / audition hits (work both while playing and while stopped).
        while let Some((note, velocity)) = self.preview_rx.try_pop() {
            self.trigger_note(0, note, velocity, release_frames, sample_rate);
        }

        // Timeline playback triggers inside `[window_start, window_end)`, shifted early by the
        // plug-in's reported latency (`IAudioProcessor::getLatencySamples`) so rendered VST3 hits
        // align sample-accurately with song and sample-lane playback.
        if is_playing {
            let eff_speed = if speed.is_finite() && speed > 0.0 { speed } else { 1.0 };
            let block_ms = frames as f64 * eff_speed * 1000.0 / rate;
            let latency_ms = f64::from(self.processor.latency_samples()) * eff_speed * 1000.0 / rate;
            let lookahead_pos = position_ms + latency_ms;
            // A fresh window (play start, seek, cycle wrap or skip) reaches back to the play
            // position, so hits in `[position, position + latency)` fire at offset 0 instead of
            // never. A forward jump starts after what the last lookahead already fired,
            // so no cue fires twice. Offsets stay relative to the lookahead position.
            let (window_start, offset_origin) = match self.last_block_end_ms {
                Some(prev) if (lookahead_pos - prev).abs() <= block_ms => (prev, prev),
                Some(_) => (lookahead_pos, lookahead_pos),
                None => {
                    let reach_back = position_ms.min(lookahead_pos);
                    match self.fired_until {
                        Some((prev_pos, fired)) if position_ms >= prev_pos - 1e-6 => (reach_back.max(fired), lookahead_pos),
                        _ => (reach_back, lookahead_pos),
                    }
                }
            };
            let window_end = offset_origin + block_ms;
            self.last_block_end_ms = Some(window_end);
            self.fired_until = Some((position_ms + block_ms, window_end));

            let schedule = self.schedule.clone();
            if let Ok(guard) = schedule.try_read() {
                let start_idx = guard.partition_point(|c| c.at_ms < window_start);
                for cue in &guard[start_idx..] {
                    if cue.at_ms >= window_end {
                        break;
                    }
                    let rel_ms = (cue.at_ms - offset_origin).max(0.0);
                    let offset = ((rel_ms * rate / (eff_speed * 1000.0)).round() as usize).min(frames.saturating_sub(1));
                    self.trigger_note(offset, cue.note, cue.velocity, release_frames, sample_rate);
                }
            }
        } else {
            self.last_block_end_ms = None;
            self.fired_until = None;
        }

        // Deadlines are relative to this block's start, including new triggers.
        // Resolve retriggers and chokes before emitting any remaining releases.
        let mut i = 0;
        while i < self.active_releases.len() {
            let (note, rem) = self.active_releases[i];
            if rem < frames {
                self.push_event(rem, NOTE_OFF_CH10, note, 0);
                self.active_releases.swap_remove(i);
            } else {
                self.active_releases[i].1 = rem - frames;
                i += 1;
            }
        }

        // Enforce 1.5 ms same-pitch Note-Off before Note-On gap and stable offset ordering
        // without allocating on the audio thread.
        dawsu_audio_instruments::enforce_same_pitch_note_off_gap(&mut self.events, sample_rate, frames);
        let _ = self.processor.process_block(rate, &self.events, &mut left[..frames], &mut right[..frames]);
    }

    fn reset(&mut self) {
        self.needs_reset = true;
        self.last_block_end_ms = None;
    }
}

/// Default GM drum MIDI note for skin lanes.
pub fn default_skin_midi_note(lane: &SampleIdentity) -> Option<u8> {
    match lane {
        SampleIdentity::Standard { sound, index, .. } if index.get() == 0 => match sound {
            Sound::Hit(Hitsound::Normal) => Some(36),
            Sound::Hit(Hitsound::Clap) => Some(38),
            Sound::Hit(Hitsound::Whistle) => Some(42),
            Sound::Hit(Hitsound::Finish) => Some(49),
            _ => None,
        },
        _ => None,
    }
}

/// Converts a normalized hit gain (`0.0..=1.0+`) into MIDI velocity (`1..=127`).
pub fn gain_to_midi_velocity(gain: f32) -> u8 {
    ((gain.clamp(0.0, 1.0) * 127.0).round() as i32).clamp(1, 127) as u8
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/drum_vst.rs"]
mod tests;
