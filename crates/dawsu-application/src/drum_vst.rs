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
mod tests {
    use super::*;
    use dawsu_foundation::{CustomIndex, SampleSet};
    use std::sync::Mutex;

    struct RecordingProcessor {
        calls: Arc<Mutex<Vec<Vec<ShmEvent>>>>,
        fill_value: f32,
    }

    impl RecordingProcessor {
        fn new(fill_value: f32) -> (Self, Arc<Mutex<Vec<Vec<ShmEvent>>>>) {
            let calls = Arc::new(Mutex::new(Vec::new()));
            (Self { calls: calls.clone(), fill_value }, calls)
        }
    }

    impl DrumBlockProcessor for RecordingProcessor {
        fn process_block(&mut self, _sample_rate: f64, events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
            self.calls.lock().unwrap().push(events.to_vec());
            left.fill(self.fill_value);
            right.fill(self.fill_value);
            true
        }
    }

    #[test]
    fn preview_release_counts_the_trigger_block_and_retrigger_supersedes_it() {
        for (frames, retrigger) in [(512, false), (128, false), (512, true)] {
            let (proc, calls) = RecordingProcessor::new(0.0);
            let (handle, mut source) = DrumVstLiveHandle::new("mock".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
            handle.preview(36, 69);
            let mut l = vec![0.; frames];
            let mut r = vec![0.; frames];
            for block in 0..(11000 / frames) {
                if retrigger && block == 9 {
                    handle.preview(36, 68);
                }
                source.process_block(&mut l, &mut r, 48000, false);
            }
            let mut offs = Vec::new();
            for (i, events) in calls.lock().unwrap().iter().enumerate() {
                for e in events.iter().filter(|e| e.status == NOTE_OFF_CH10 && e.data1 == 36) {
                    offs.push(i * frames + e.offset as usize);
                }
            }
            assert_eq!(offs, if retrigger { vec![4608, 9408] } else { vec![4800] });
        }
    }

    #[test]
    fn closed_hat_cuts_the_preview_at_the_scheduled_frame() {
        let (proc, calls) = RecordingProcessor::new(0.0);
        let (handle, mut source) = DrumVstLiveHandle::new("mock".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
        handle.set_choke_groups(HashMap::from([(46, 1), (42, 1)]));
        handle.set_schedule(vec![DrumMidiCue { at_ms: 125., note: 42, velocity: 100 }]);
        handle.preview(46, 69);
        for i in 0..15 {
            source.process_timeline_block(&mut [0.; 480], &mut [0.; 480], 48000, true, i as f64 * 10., 1.);
        }
        let calls = calls.lock().unwrap();
        assert!(calls[..12].iter().flatten().all(|e| e.status != NOTE_OFF_CH10 || e.data1 != 46));
        assert!(calls[12].iter().any(|e| e.offset == 240 && e.status == NOTE_OFF_CH10 && e.data1 == 46));
        assert!(calls[12].iter().any(|e| e.offset == 240 && e.status == NOTE_ON_CH10 && e.data1 == 42));
    }

    #[test]
    fn schedules_timeline_cues_previews_retriggers_and_resets_cc120_123() {
        let (proc, _calls) = RecordingProcessor::new(0.25);
        let (handle, mut source) = DrumVstLiveHandle::new("vst3-1".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
        handle.set_schedule(vec![DrumMidiCue { at_ms: 0.0, note: 36, velocity: 100 }, DrumMidiCue { at_ms: 5.0, note: 36, velocity: 120 }]);
        let mut l = [0.0f32; 512];
        let mut r = [0.0f32; 512];
        // Block 1: playing at 0 ms (44100 Hz -> 512 frames ~= 11.61 ms), fires both kicks with retrigger Note Off.
        source.process_timeline_block(&mut l, &mut r, 44_100, true, 0.0, 1.0);
        assert_eq!(l[0], 0.25);

        // Preview while stopped still renders audio and emits Note On at offset 0.
        handle.preview(38, 95);
        source.process_timeline_block(&mut l, &mut r, 44_100, false, 0.0, 1.0);
        assert_eq!(l[0], 0.25);

        // Reset emits CC 120 + CC 123.
        source.reset();
        source.process_timeline_block(&mut l, &mut r, 44_100, false, 0.0, 1.0);

        // Toggling OFF returns silence immediately.
        handle.set_enabled(false);
        source.process_timeline_block(&mut l, &mut r, 44_100, true, 0.0, 1.0);
        assert_eq!(l[0], 0.0);
        assert_eq!(r[0], 0.0);
    }

    #[test]
    fn cycle_wrap_flushes_sustain_and_all_notes_off() {
        let (proc, calls) = RecordingProcessor::new(0.25);
        let (handle, mut source) = DrumVstLiveHandle::new("vst3-cycle".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
        // A kick at 10 ms rings for 100 ms, so it is still held when the 0..50 ms loop wraps.
        handle.set_schedule(vec![DrumMidiCue { at_ms: 10.0, note: 36, velocity: 110 }]);
        source.midi_state.track_event(CC_CH10, 64, 127);
        let mut mixer = dawsu_audio::Mixer::new(48_000);
        mixer.limiter_enabled = false;
        mixer.cycle = Some((0.0, 50.0));
        mixer.playing = true;
        mixer.set_live_source(Some(Box::new(source)));
        let mut out = vec![0.0f32; 128 * 2];
        for _ in 0..24 {
            mixer.render(&mut out, 2); // 24 × 128 frames = 64 ms: one wrap at 50 ms.
        }

        let recorded = calls.lock().unwrap();
        let wrap_block = recorded
            .iter()
            .find(|blk| blk.iter().any(|e| e.status == CC_CH10 && e.data1 == CC_ALL_NOTES_OFF))
            .expect("a block after the wrap must flush with CC 123");
        let kinds: Vec<(u8, u8)> = wrap_block.iter().map(|e| (e.status, e.data1)).collect();
        let at = |k: (u8, u8)| kinds.iter().position(|x| *x == k).unwrap_or_else(|| panic!("missing {k:?} in {kinds:?}"));
        let (pedal, off, notes_off, sound_off) = (at((CC_CH10, 64)), at((NOTE_OFF_CH10, 36)), at((CC_CH10, CC_ALL_NOTES_OFF)), at((CC_CH10, CC_ALL_SOUND_OFF)));
        assert!(wrap_block[pedal].data2 == 0, "sustain must be released: {kinds:?}");
        // `enforce_same_pitch_note_off_gap` puts Note Offs first at a shared offset, so only the
        // pedal and the note need to come before the CC 123 / CC 120 safety resets.
        assert!(pedal < notes_off && off < notes_off && notes_off < sound_off, "flush order: {kinds:?}");
    }

    /// Records every block's events and reports a fixed plug-in latency.
    struct LatentRecorder {
        latency: u32,
        calls: Arc<Mutex<Vec<Vec<ShmEvent>>>>,
    }

    impl DrumBlockProcessor for LatentRecorder {
        fn process_block(&mut self, _rate: f64, events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
            self.calls.lock().unwrap().push(events.to_vec());
            left.fill(0.0);
            right.fill(0.0);
            true
        }
        fn latency_samples(&self) -> u32 {
            self.latency
        }
    }

    /// Plays `cues` through a `Mixer` with `cycle` from `start_ms` for `blocks` × 128 frames at
    /// 48 kHz, with a 480-sample (10 ms) plug-in latency, and counts Note Ons per note. Also checks
    /// that the block with the last Note On for note 36 flushes (CC 123, CC 120) before it, at offset 0.
    fn note_ons_through_cycle(cycle: (f64, f64), start_ms: f64, blocks: usize, cues: Vec<DrumMidiCue>) -> HashMap<u8, usize> {
        let (counts, recorded) = record_through_cycle(cycle, start_ms, blocks, cues);
        let catch_up =
            recorded.iter().rev().find(|blk| blk.iter().any(|e| e.status == NOTE_ON_CH10 && e.data1 == 36)).expect("note 36 must fire after the jump");
        let pos = |status: u8, data1: u8| catch_up.iter().position(|e| e.status == status && e.data1 == data1);
        let on = pos(NOTE_ON_CH10, 36).unwrap();
        assert_eq!(catch_up[on].offset, 0, "catch-up hit lands at offset 0: {catch_up:?}");
        let notes_off = pos(CC_CH10, CC_ALL_NOTES_OFF).expect("jump block flushes CC 123");
        let sound_off = pos(CC_CH10, CC_ALL_SOUND_OFF).expect("jump block flushes CC 120");
        assert!(notes_off < on && sound_off < on, "flush before catch-up Note On: {catch_up:?}");
        counts
    }

    fn record_through_cycle(cycle: (f64, f64), start_ms: f64, blocks: usize, cues: Vec<DrumMidiCue>) -> (HashMap<u8, usize>, Vec<Vec<ShmEvent>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let proc = LatentRecorder { latency: 480, calls: calls.clone() };
        let (handle, source) = DrumVstLiveHandle::new("vst3-wrap-lat".into(), "Latent Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
        handle.set_schedule(cues);
        let mut mixer = dawsu_audio::Mixer::new(48_000);
        mixer.limiter_enabled = false;
        mixer.cycle = Some(cycle);
        mixer.set_live_source(Some(Box::new(source)));
        mixer.seek(start_ms);
        mixer.playing = true;
        let mut out = vec![0.0f32; 128 * 2];
        for _ in 0..blocks {
            mixer.render(&mut out, 2);
        }
        let recorded = calls.lock().unwrap().clone();
        let mut counts = HashMap::new();
        for ev in recorded.iter().flatten() {
            if ev.status == NOTE_ON_CH10 {
                *counts.entry(ev.data1).or_insert(0) += 1;
            }
        }
        (counts, recorded)
    }

    #[test]
    fn forward_skip_shorter_than_latency_fires_each_cue_once() {
        // Skip 200..205 with 10 ms latency: the lookahead before the jump already fired the cue at
        // 207 (and 203 inside the span); the jump to 205 must not send 207 again. 212 is a control.
        let cues = vec![DrumMidiCue { at_ms: 207.0, note: 36, velocity: 100 }, DrumMidiCue { at_ms: 212.0, note: 40, velocity: 100 }];
        // 150..200, then 205..232: 29 × 128 frames = 77.3 ms.
        let (counts, _) = record_through_cycle((205.0, 200.0), 150.0, 29, cues);
        for note in [36, 40] {
            assert_eq!(counts.get(&note), Some(&1), "note {note} must fire exactly once: {counts:?}");
        }
    }

    /// IDEA-11 probe cues: hits at L and L + latency/2 used to stay silent after the jump to L,
    /// because the first window after `reset()` started at L + latency. L + 15 ms is a control.
    fn cues_after_loop_start(l: f64) -> Vec<DrumMidiCue> {
        vec![
            DrumMidiCue { at_ms: l, note: 36, velocity: 100 },
            DrumMidiCue { at_ms: l + 5.0, note: 38, velocity: 100 },
            DrumMidiCue { at_ms: l + 15.0, note: 40, velocity: 100 },
        ]
    }

    #[test]
    fn hits_just_after_loop_start_trigger_after_a_wrap_with_plugin_latency() {
        // Wrap: loop 100..200 from 50 ms, 72 × 128 frames = 192 ms: one full pass, then 100..142.
        let wrap = note_ons_through_cycle((100.0, 200.0), 50.0, 72, cues_after_loop_start(100.0));
        for note in [36, 38, 40] {
            assert_eq!(wrap.get(&note), Some(&2), "wrap: note {note} must fire once per pass: {wrap:?}");
        }
    }

    #[test]
    fn hits_just_after_skip_target_trigger_with_plugin_latency() {
        // Skip: 200..300 skipped from 150 ms, 34 × 128 frames = 90.7 ms: 150..200, then 300..340.
        let skip = note_ons_through_cycle((300.0, 200.0), 150.0, 34, cues_after_loop_start(300.0));
        for note in [36, 38, 40] {
            assert_eq!(skip.get(&note), Some(&1), "skip: note {note} must fire once: {skip:?}");
        }
    }

    #[test]
    fn jitter_at_fractional_speeds_fires_each_cue_exactly_once() {
        const SAMPLE_RATE: u32 = 44_100;
        const FRAMES: usize = 512;
        let jitter_pattern = [0.0, -3.0, 3.0, -2.5, 2.8, -1.9, 2.9];

        for speed in [0.75_f64, 1.5_f64] {
            let (proc, calls) = RecordingProcessor::new(0.0);
            let (handle, mut source) = DrumVstLiveHandle::new("vst3-jitter".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));

            let block_ms = FRAMES as f64 * speed * 1000.0 / SAMPLE_RATE as f64;
            // Place cues near block boundaries (including inside the +-3 ms jitter band) and mid-block.
            let mut cues = Vec::new();
            let mut note_on_counts: HashMap<(u8, u8), usize> = HashMap::new();
            for i in 0..24 {
                let at_ms = match i % 3 {
                    0 => (i as f64 / 3.0 + 1.0) * block_ms - 0.4,
                    1 => (i as f64 / 3.0 + 1.0) * block_ms + 0.4,
                    _ => (i as f64 / 3.0 + 0.5) * block_ms,
                };
                let note = 36 + (i as u8 % 16);
                let velocity = 60 + i as u8;
                cues.push(DrumMidiCue { at_ms, note, velocity });
                note_on_counts.insert((note, velocity), 0);
            }
            let max_at_ms = cues.iter().map(|c| c.at_ms).fold(0.0_f64, f64::max);
            handle.set_schedule(cues);

            let mut l = [0.0f32; FRAMES];
            let mut r = [0.0f32; FRAMES];
            let total_blocks = (max_at_ms / block_ms).ceil() as usize + 2;
            for block_idx in 0..total_blocks {
                let nominal = block_idx as f64 * block_ms;
                let jitter = if block_idx == 0 { 0.0 } else { jitter_pattern[block_idx % jitter_pattern.len()] };
                let pos = (nominal + jitter).max(0.0);
                source.process_timeline_block(&mut l, &mut r, SAMPLE_RATE, true, pos, speed);
            }

            let recorded = calls.lock().unwrap();
            for block_events in recorded.iter() {
                for ev in block_events {
                    if ev.status == NOTE_ON_CH10 {
                        *note_on_counts.entry((ev.data1, ev.data2)).or_insert(0) += 1;
                    }
                }
            }

            for ((note, velocity), count) in &note_on_counts {
                assert_eq!(*count, 1, "speed={speed}: expected cue (note={note}, vel={velocity}) to fire once, got {count}");
            }
        }
    }

    #[test]
    fn insertion_sort_preserves_note_off_before_note_on_with_many_events() {
        const SAMPLE_RATE: u32 = 44_100;
        const FRAMES: usize = 512;
        let (proc, calls) = RecordingProcessor::new(0.0);
        let (handle, mut source) = DrumVstLiveHandle::new("vst3-sort".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));

        let block_ms = FRAMES as f64 * 1000.0 / SAMPLE_RATE as f64;
        // Block 0: trigger 12 notes so `active_releases` holds pending Note Offs expiring in block 8.
        // In block 8 (at 8 * block_ms), those Note Offs fire at various offsets while previews (offset 0)
        // and retriggered timeline cues (at offsets before, equal to, and after those Note Offs)
        // produce > 30 unsorted events with shared offsets.
        let mut cues = Vec::new();
        for i in 0..12u8 {
            let note = 36 + i;
            let initial_ms = (i as f64) * 0.5;
            cues.push(DrumMidiCue { at_ms: initial_ms, note, velocity: 90 });

            // Re-trigger the same note twice at identical timestamps inside block 8.
            let block8_ms = 8.0 * block_ms + (11 - i) as f64 * 0.6;
            cues.push(DrumMidiCue { at_ms: block8_ms, note, velocity: 100 });
            cues.push(DrumMidiCue { at_ms: block8_ms, note, velocity: 110 });
        }
        handle.set_schedule(cues);

        let mut l = [0.0f32; FRAMES];
        let mut r = [0.0f32; FRAMES];
        for block_idx in 0..8 {
            source.process_timeline_block(&mut l, &mut r, SAMPLE_RATE, true, block_idx as f64 * block_ms, 1.0);
        }

        // Queue previews at offset 0 on already-active notes so Note Off + Note On appear at offset 0 too.
        handle.preview(36, 95);
        handle.preview(37, 96);
        source.process_timeline_block(&mut l, &mut r, SAMPLE_RATE, true, 8.0 * block_ms, 1.0);

        let recorded = calls.lock().unwrap();
        let block8_events = &recorded[8];
        assert!(block8_events.len() > 30, "expected > 30 events in block 8, got {}", block8_events.len());
        assert!(block8_events.windows(2).all(|w| w[0].offset <= w[1].offset), "events must be sorted by non-decreasing offset: {block8_events:?}");

        // Verify that for every retriggered note at the same offset, Note Off precedes Note On.
        for note in 36..48u8 {
            let mut offsets_seen: HashMap<i32, Vec<u8>> = HashMap::new();
            for ev in block8_events.iter().filter(|e| e.data1 == note) {
                offsets_seen.entry(ev.offset).or_default().push(ev.status);
            }
            for (offset, statuses) in offsets_seen {
                if statuses.contains(&NOTE_OFF_CH10) && statuses.contains(&NOTE_ON_CH10) {
                    let first_off = statuses.iter().position(|&s| s == NOTE_OFF_CH10).unwrap();
                    let first_on = statuses.iter().position(|&s| s == NOTE_ON_CH10).unwrap();
                    assert!(first_off < first_on, "note {note} at offset {offset}: Note Off must precede Note On, got {statuses:?}");
                }
            }
        }
    }

    #[test]
    fn skin_defaults_match_v3_1_4() {
        let mk = |sound| SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(sound), index: CustomIndex::new(0) };
        assert_eq!(default_skin_midi_note(&mk(Hitsound::Normal)), Some(36));
        assert_eq!(default_skin_midi_note(&mk(Hitsound::Clap)), Some(38));
        assert_eq!(default_skin_midi_note(&mk(Hitsound::Whistle)), Some(42));
        assert_eq!(default_skin_midi_note(&mk(Hitsound::Finish)), Some(49));
        let custom = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) };
        assert_eq!(default_skin_midi_note(&custom), None);
    }

    #[test]
    fn bypass_and_cycle_reset_flush_active_notes_before_next_trigger() {
        let (proc, calls) = RecordingProcessor::new(0.25);
        let (handle, mut source) = DrumVstLiveHandle::new("vst3-flush".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
        handle.set_schedule(vec![DrumMidiCue { at_ms: 100.0, note: 36, velocity: 110 }]);
        let mut l = [0.0f32; 512];
        let mut r = [0.0f32; 512];

        // Trigger note 36 at 100 ms (cycle.left), then reset right before wrapping back to 100 ms.
        source.process_timeline_block(&mut l, &mut r, 48_000, true, 100.0, 1.0);
        source.reset();
        source.process_timeline_block(&mut l, &mut r, 48_000, true, 100.0, 1.0);

        // Now mute live VST while note 36 is active -> emits explicit Note Off + CC 123/120 once, then goes idle.
        handle.set_enabled(false);
        source.process_timeline_block(&mut l, &mut r, 48_000, true, 110.0, 1.0);
        assert_eq!(l[0], 0.0);
        source.process_timeline_block(&mut l, &mut r, 48_000, true, 120.0, 1.0);

        let recorded = calls.lock().unwrap();
        assert_eq!(recorded.len(), 3, "second muted block must not call processor");
        // Block 1 (after reset + retrigger at 100 ms): NoteOff(36), CC 123, CC 120, then NoteOn(36).
        let wrap_block = &recorded[1];
        assert_eq!(wrap_block[0].status, NOTE_OFF_CH10);
        assert_eq!(wrap_block[0].data1, 36);
        assert!(wrap_block.iter().any(|e| e.status == CC_CH10 && e.data1 == CC_ALL_NOTES_OFF));
        assert!(wrap_block.iter().any(|e| e.status == CC_CH10 && e.data1 == CC_ALL_SOUND_OFF));
        assert_eq!(wrap_block.last().unwrap().status, NOTE_ON_CH10);
        assert_eq!(wrap_block.last().unwrap().data1, 36);

        // Block 2 (mute flush): NoteOff(36) before CC 123 / CC 120.
        let mute_block = &recorded[2];
        assert_eq!(mute_block[0].status, NOTE_OFF_CH10);
        assert_eq!(mute_block[0].data1, 36);
    }

    #[test]
    fn timeline_playback_compensates_plugin_latency_samples_via_midi_lookahead() {
        struct LatentProcessor {
            latency: u32,
            events: Arc<Mutex<Vec<Vec<ShmEvent>>>>,
        }
        impl DrumBlockProcessor for LatentProcessor {
            fn process_block(&mut self, _sample_rate: f64, events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
                self.events.lock().unwrap().push(events.to_vec());
                left.fill(0.0);
                right.fill(0.0);
                true
            }
            fn latency_samples(&self) -> u32 {
                self.latency
            }
        }
        let events = Arc::new(Mutex::new(Vec::new()));
        let proc = LatentProcessor {
            latency: 480, // 10.0 ms at 48 kHz
            events: events.clone(),
        };
        let (handle, mut source) = DrumVstLiveHandle::new("vst3-pdc".into(), "Latent Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
        handle.set_schedule(vec![DrumMidiCue { at_ms: 100.0, note: 24, velocity: 110 }]);
        let mut l = [0.0f32; 480];
        let mut r = [0.0f32; 480];

        // At position 90.0 ms with 10.0 ms latency, lookahead window is [100.0, 110.0) -> fires at offset 0.
        source.process_timeline_block(&mut l, &mut r, 48_000, true, 90.0, 1.0);
        let recorded = events.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].len(), 1);
        assert_eq!(recorded[0][0].status, NOTE_ON_CH10);
        assert_eq!(recorded[0][0].data1, 24);
        assert_eq!(recorded[0][0].offset, 0);
    }

    #[test]
    fn stop_transition_flushes_timeline_and_preserves_live_preview_note_and_release() {
        let (proc, calls) = RecordingProcessor::new(0.25);
        let (handle, mut source) = DrumVstLiveHandle::new("vst3-stop-preview".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
        handle.set_schedule(vec![DrumMidiCue { at_ms: 0.0, note: 36, velocity: 110 }]);
        let mut l = [0.0f32; 512];
        let mut r = [0.0f32; 512];

        // Block 0: playing triggers timeline kick 36.
        source.process_timeline_block(&mut l, &mut r, 48_000, true, 0.0, 1.0);

        // Block 1: stop playback while simultaneously previewing snare 38.
        handle.preview(38, 105);
        source.process_timeline_block(&mut l, &mut r, 48_000, false, 0.0, 1.0);

        // Advance > 100 ms (4800 frames = 10 blocks of 512 frames) while stopped so preview 38 releases.
        for _ in 0..10 {
            source.process_timeline_block(&mut l, &mut r, 48_000, false, 0.0, 1.0);
        }

        let recorded = calls.lock().unwrap();
        let stop_block = &recorded[1];
        assert!(stop_block.iter().any(|e| e.status == NOTE_OFF_CH10 && e.data1 == 36), "stop block must flush active timeline note 36: {stop_block:?}");
        assert!(stop_block.iter().any(|e| e.status == CC_CH10 && e.data1 == 64 && e.data2 == 0), "stop block must emit CC 64 = 0: {stop_block:?}");
        assert!(stop_block.iter().any(|e| e.status == CC_CH10 && e.data1 == CC_ALL_NOTES_OFF), "stop block must emit CC 123 = 0: {stop_block:?}");
        assert_eq!(
            stop_block.last().map(|e| (e.status, e.data1)),
            Some((NOTE_ON_CH10, 38)),
            "preview NoteOn(38) must arrive after stop-flush CCs: {stop_block:?}"
        );
        assert!(
            !stop_block.iter().any(|e| e.status == NOTE_OFF_CH10 && e.data1 == 38),
            "stop flush must not emit NoteOff for the new preview note 38: {stop_block:?}"
        );
        assert!(
            recorded[2..].iter().any(|blk| blk.iter().any(|e| e.status == NOTE_OFF_CH10 && e.data1 == 38)),
            "preview note 38 must retain its active_releases entry and release after ~100 ms"
        );
    }

    #[test]
    fn the_drum_instrument_plays_on_after_another_audio_output_was_picked() {
        let (proc, calls) = RecordingProcessor::new(0.25);
        let (handle, source) = DrumVstLiveHandle::new("mock".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
        handle.set_schedule(vec![DrumMidiCue { at_ms: 1.0, note: 42, velocity: 100 }]);
        // Plays one block on an output of its own, which ends with its source.
        let play = |source: DrumVstLiveSource| {
            let mut mixer = dawsu_audio::Mixer::new(48_000);
            mixer.playing = true;
            mixer.set_live_source(Some(Box::new(source)));
            let mut out = [0.0f32; 128 * 2];
            mixer.render(&mut out, 2);
            out[0]
        };
        handle.preview(38, 90);
        assert_eq!(play(source), 0.25);

        let source = handle.reclaim_source().expect("the old output hands the drum instrument back");
        assert!(handle.reclaim_source().is_none(), "there is only one to take");
        handle.preview(36, 90);
        assert_eq!(play(source), 0.25);
        let calls = calls.lock().unwrap();
        let notes: Vec<u8> = calls[1].iter().filter(|e| e.status == NOTE_ON_CH10).map(|e| e.data1).collect();
        assert_eq!(notes, [36, 42], "the preview hit and the hit of the map");
        let first_note = calls[1].iter().position(|e| e.status == NOTE_ON_CH10);
        let flush = calls[1].iter().position(|e| e.status == CC_CH10 && e.data1 == CC_ALL_NOTES_OFF);
        assert!(flush.is_some() && flush < first_note, "no note of the old output rings on: {:?}", calls[1]);
    }

    #[test]
    fn an_unloaded_drum_instrument_ends_for_good() {
        struct Ending(Arc<AtomicBool>);
        impl DrumBlockProcessor for Ending {
            fn process_block(&mut self, _rate: f64, _events: &[ShmEvent], _left: &mut [f32], _right: &mut [f32]) -> bool {
                true
            }
        }
        impl Drop for Ending {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        for unloaded_first in [true, false] {
            let ended = Arc::new(AtomicBool::new(false));
            let (handle, source) = DrumVstLiveHandle::new("mock".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(Ending(Arc::clone(&ended))));
            if unloaded_first {
                drop(handle);
                assert!(!ended.load(Ordering::Relaxed), "the output still has the source");
                drop(source);
            } else {
                drop(source);
                drop(handle);
            }
            assert!(ended.load(Ordering::Relaxed), "unloaded before the output ended: {unloaded_first}");
        }
    }
}
