//! Real-time multi-track VST3 instrument playback and instant SPSC live audition for Keysounds.
//!
//! Mirrors `drum_vst.rs` patterns (lock-free audio thread, latency-compensated MIDI lookahead,
//! off-thread slot retirement, and `MidiStateTracker` channel flushes on mute/pause/seek/cycle)
//! while supporting arbitrary polyphonic chords and per-track MIDI channels/durations.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use dawsu_audio::{LiveAudioSource, SpscConsumer, SpscProducer, spsc_ring};
use dawsu_audio_instruments::{MAX_EVENTS, MidiStateTracker, ShmEvent};

use crate::Application;
use crate::drum_vst::DrumBlockProcessor;

const PREVIEW_RING_CAPACITY: usize = 256;
const RACK_CMD_CAPACITY: usize = 64;
const MAX_RACK_SLOTS: usize = 32;
const MAX_ACTIVE_RELEASES: usize = 128;
const SCRATCH_FRAMES: usize = 512;

/// One scheduled polyphonic MIDI note cue on the timeline (duration already includes sustain pedal).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeysoundMidiCue {
    pub start_ms: f64,
    pub end_ms: f64,
    pub pitch: u8,
    pub velocity: u8,
}

/// Live SPSC preview command sent from the UI/MIDI thread to one VST3 slot on the audio thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LivePreviewCmd {
    NoteOn { pitch: u8, velocity: u8 },
    NoteOff { pitch: u8 },
    Timed { pitch: u8, velocity: u8, dur_ms: u32 },
    AllNotesOff,
}

#[derive(Debug)]
struct KeysoundTrackControl {
    audible: Arc<AtomicBool>,
    channel: Arc<AtomicU8>,
    schedule: Arc<RwLock<Vec<KeysoundMidiCue>>>,
    preview_tx: Mutex<SpscProducer<LivePreviewCmd, PREVIEW_RING_CAPACITY>>,
}

struct SlotPlaybackState {
    events: Vec<ShmEvent>,
    /// `(midi_pitch, frames_remaining_until_note_off)` — polyphonic, up to 128 pitches.
    active_releases: Vec<(u8, usize)>,
    /// Pitches currently held via live `NoteOn` (waiting for explicit `NoteOff`).
    held_notes: [bool; 128],
    midi_state: MidiStateTracker,
    was_audible: bool,
    was_playback_active: bool,
    needs_reset: bool,
    last_block_end_ms: Option<f64>,
    fired_until: Option<(f64, f64)>,
}

/// Length of a timed live note, 20 ms at least.
fn timed_frames(dur_ms: u32, rate: f64) -> usize {
    ((f64::from(dur_ms.clamp(20, 4000)) * rate / 1000.0).round() as usize).max(1)
}

impl SlotPlaybackState {
    fn new(audible: bool) -> Self {
        Self {
            events: Vec::with_capacity(MAX_EVENTS),
            active_releases: Vec::with_capacity(MAX_ACTIVE_RELEASES),
            held_notes: [false; 128],
            midi_state: MidiStateTracker::new(),
            was_audible: audible,
            was_playback_active: false,
            needs_reset: false,
            last_block_end_ms: None,
            fired_until: None,
        }
    }

    fn push_event(&mut self, offset: usize, status: u8, data1: u8, data2: u8) {
        let d1 = data1 & 0x7F;
        let d2 = data2 & 0x7F;
        self.midi_state.track_event(status, d1, d2);
        if self.events.len() < MAX_EVENTS {
            self.events.push(ShmEvent { offset: offset as i32, status, data1: d1, data2: d2, pad: 0 });
        }
    }

    fn trigger_note(&mut self, offset: usize, ch: u8, pitch: u8, velocity: u8, release_frames: usize) {
        let pitch = pitch & 0x7F;
        let velocity = velocity.clamp(1, 127);
        let note_off = 0x80 | ch;
        let note_on = 0x90 | ch;
        self.held_notes[usize::from(pitch)] = false;
        if let Some(existing) = self.active_releases.iter_mut().find(|(p, _)| *p == pitch) {
            let deadline = existing.1;
            existing.1 = offset + release_frames;
            self.push_event(offset.min(deadline), note_off, pitch, 0);
        } else {
            if self.midi_state.is_note_active(ch, pitch) {
                self.push_event(offset, note_off, pitch, 0);
            }
            if self.active_releases.len() < self.active_releases.capacity() {
                self.active_releases.push((pitch, offset + release_frames));
            }
        }
        self.push_event(offset, note_on, pitch, velocity);
    }

    /// The note-on of `pitch` that is already in this block.
    fn note_on_in_block(&mut self, ch: u8, pitch: u8) -> Option<&mut ShmEvent> {
        self.events.iter_mut().find(|e| e.status == 0x90 | ch && e.data1 == pitch)
    }

    fn handle_live_cmd(&mut self, ch: u8, cmd: LivePreviewCmd, rate: f64) {
        match cmd {
            LivePreviewCmd::NoteOn { pitch, velocity } => {
                let p = pitch & 0x7F;
                let vel = velocity.clamp(1, 127);
                self.active_releases.retain(|(rp, _)| *rp != p);
                let was_held = std::mem::replace(&mut self.held_notes[usize::from(p)], true);
                // Pressed again in the same block: one note, held until the last release.
                if let Some(note_on) = self.note_on_in_block(ch, p) {
                    note_on.data2 = vel;
                    return;
                }
                if was_held || self.midi_state.is_note_active(ch, p) {
                    self.push_event(0, 0x80 | ch, p, 0);
                }
                self.push_event(0, 0x90 | ch, p, vel);
            }
            LivePreviewCmd::NoteOff { pitch } => {
                let p = pitch & 0x7F;
                let active = self.held_notes[usize::from(p)] || self.active_releases.iter().any(|(rp, _)| *rp == p) || self.midi_state.is_note_active(ch, p);
                self.held_notes[usize::from(p)] = false;
                self.active_releases.retain(|(rp, _)| *rp != p);
                if self.note_on_in_block(ch, p).is_some() {
                    // Note-offs sort first in a block, so one at frame 0 would come before its note-on.
                    self.active_releases.push((p, timed_frames(20, rate)));
                } else if active {
                    self.push_event(0, 0x80 | ch, p, 0);
                }
            }
            LivePreviewCmd::Timed { pitch, velocity, dur_ms } => {
                self.trigger_note(0, ch, pitch, velocity, timed_frames(dur_ms, rate));
            }
            LivePreviewCmd::AllNotesOff => {
                self.held_notes.fill(false);
                self.active_releases.clear();
                // The note-offs of the flush sort before a note-on of this block, so that note never starts.
                self.events.retain(|e| e.status != 0x90 | ch);
                self.midi_state.flush_channel(ch, 0, &mut self.events, MAX_EVENTS);
            }
        }
    }
}

/// Audio-thread slot driving one live VST3 instrument assigned to a Keysounds track.
pub struct KeysoundVstTrackSlot {
    track_id: u64,
    processor: Box<dyn DrumBlockProcessor>,
    audible: Arc<AtomicBool>,
    channel: Arc<AtomicU8>,
    schedule: Arc<RwLock<Vec<KeysoundMidiCue>>>,
    preview_rx: SpscConsumer<LivePreviewCmd, PREVIEW_RING_CAPACITY>,
    state: SlotPlaybackState,
}

impl KeysoundVstTrackSlot {
    fn new(
        track_id: u64,
        processor: Box<dyn DrumBlockProcessor>,
        audible: Arc<AtomicBool>,
        channel: Arc<AtomicU8>,
        schedule: Arc<RwLock<Vec<KeysoundMidiCue>>>,
        preview_rx: SpscConsumer<LivePreviewCmd, PREVIEW_RING_CAPACITY>,
    ) -> Self {
        let initially_audible = audible.load(Ordering::Relaxed);
        Self { track_id, processor, audible, channel, schedule, preview_rx, state: SlotPlaybackState::new(initially_audible) }
    }

    #[expect(clippy::too_many_arguments, reason = "audio-thread timeline block parameters")]
    fn process_timeline_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        sample_rate: u32,
        is_playing: bool,
        playback_active: bool,
        position_ms: f64,
        speed: f64,
    ) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        let rate = sample_rate.max(1) as f64;
        let ch = self.channel.load(Ordering::Relaxed) & 0x0F;

        if !self.audible.load(Ordering::Relaxed) {
            while self.preview_rx.try_pop().is_some() {}
            if self.state.was_audible {
                self.state.was_audible = false;
                self.state.events.clear();
                self.state.midi_state.flush_channel(ch, 0, &mut self.state.events, MAX_EVENTS);
                if !self.state.events.is_empty() {
                    let _ = self.processor.process_block(rate, &self.state.events, &mut left[..frames], &mut right[..frames]);
                }
            }
            self.state.active_releases.clear();
            self.state.held_notes.fill(false);
            self.state.needs_reset = false;
            self.state.was_playback_active = false;
            self.state.last_block_end_ms = None;
            self.state.fired_until = None;
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            return;
        }
        self.state.was_audible = true;
        self.state.events.clear();

        let playback_stopped = (!is_playing && self.state.last_block_end_ms.is_some()) || (self.state.was_playback_active && !playback_active);
        if self.state.needs_reset || playback_stopped {
            if !is_playing || !playback_active {
                self.state.fired_until = None;
            }
            self.state.needs_reset = false;
            self.state.active_releases.clear();
            self.state.held_notes.fill(false);
            self.state.last_block_end_ms = None;
            self.state.midi_state.flush_channel(ch, 0, &mut self.state.events, MAX_EVENTS);
        }
        self.state.was_playback_active = is_playing && playback_active;

        // Live preview / sustained audition notes (work both while playing and while stopped).
        while let Some(cmd) = self.preview_rx.try_pop() {
            self.state.handle_live_cmd(ch, cmd, rate);
        }

        // Timeline playback cues inside `[window_start, window_end)`, shifted early by plug-in latency.
        if is_playing && playback_active {
            let eff_speed = if speed.is_finite() && speed > 0.0 { speed } else { 1.0 };
            let block_ms = frames as f64 * eff_speed * 1000.0 / rate;
            let latency_ms = f64::from(self.processor.latency_samples()) * eff_speed * 1000.0 / rate;
            let lookahead_pos = position_ms + latency_ms;
            let (window_start, offset_origin) = match self.state.last_block_end_ms {
                Some(prev) if (lookahead_pos - prev).abs() <= block_ms => (prev, prev),
                Some(_) => (lookahead_pos, lookahead_pos),
                None => {
                    let reach_back = position_ms.min(lookahead_pos);
                    match self.state.fired_until {
                        Some((prev_pos, fired)) if position_ms >= prev_pos - 1e-6 => (reach_back.max(fired), lookahead_pos),
                        _ => (reach_back, lookahead_pos),
                    }
                }
            };
            let window_end = offset_origin + block_ms;
            self.state.last_block_end_ms = Some(window_end);
            self.state.fired_until = Some((position_ms + block_ms, window_end));

            if let Ok(guard) = self.schedule.try_read() {
                let start_idx = guard.partition_point(|c| c.start_ms < window_start);
                for cue in &guard[start_idx..] {
                    if cue.start_ms >= window_end {
                        break;
                    }
                    let rel_ms = (cue.start_ms - offset_origin).max(0.0);
                    let offset = ((rel_ms * rate / (eff_speed * 1000.0)).round() as usize).min(frames.saturating_sub(1));
                    let dur_ms = (cue.end_ms - cue.start_ms).clamp(20.0, 10_000.0);
                    let release_frames = ((dur_ms / eff_speed) * rate / 1000.0).round().max(1.0) as usize;
                    self.state.trigger_note(offset, ch, cue.pitch, cue.velocity, release_frames);
                }
            }
        } else {
            self.state.last_block_end_ms = None;
            self.state.fired_until = None;
        }

        // Deadlines are relative to this block's start, including new triggers.
        let note_off = 0x80 | ch;
        let mut i = 0;
        while i < self.state.active_releases.len() {
            let (pitch, rem) = self.state.active_releases[i];
            if rem < frames {
                self.state.push_event(rem, note_off, pitch, 0);
                self.state.active_releases.swap_remove(i);
            } else {
                self.state.active_releases[i].1 = rem - frames;
                i += 1;
            }
        }

        dawsu_audio_instruments::enforce_same_pitch_note_off_gap(&mut self.state.events, sample_rate, frames);
        let _ = self.processor.process_block(rate, &self.state.events, &mut left[..frames], &mut right[..frames]);
    }
}

enum KeysoundRackCmd {
    UpsertTrack(Box<KeysoundVstTrackSlot>),
    RemoveTrack(u64),
    ClearAll,
}

/// Audio-thread `LiveAudioSource` mixing all active Keysounds VST3 tracks without heap allocation.
pub struct KeysoundVstRackSource {
    slots: Vec<Box<KeysoundVstTrackSlot>>,
    playback_active: Arc<AtomicBool>,
    cmd_rx: SpscConsumer<KeysoundRackCmd, RACK_CMD_CAPACITY>,
    retire_tx: SpscProducer<Box<KeysoundVstTrackSlot>, RACK_CMD_CAPACITY>,
    reclaim: Arc<Mutex<Vec<Box<KeysoundVstTrackSlot>>>>,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
}

impl KeysoundVstRackSource {
    fn drain_commands(&mut self) {
        while let Some(cmd) = self.cmd_rx.try_pop() {
            match cmd {
                KeysoundRackCmd::UpsertTrack(slot) => {
                    if let Some(pos) = self.slots.iter().position(|s| s.track_id == slot.track_id) {
                        let old = std::mem::replace(&mut self.slots[pos], slot);
                        let _ = self.retire_tx.try_push(old);
                    } else if self.slots.len() < self.slots.capacity() {
                        self.slots.push(slot);
                    } else {
                        let _ = self.retire_tx.try_push(slot);
                    }
                }
                KeysoundRackCmd::RemoveTrack(track_id) => {
                    if let Some(pos) = self.slots.iter().position(|s| s.track_id == track_id) {
                        let old = self.slots.swap_remove(pos);
                        let _ = self.retire_tx.try_push(old);
                    }
                }
                KeysoundRackCmd::ClearAll => {
                    while let Some(old) = self.slots.pop() {
                        let _ = self.retire_tx.try_push(old);
                    }
                }
            }
        }
    }
    pub(crate) fn mix_into_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool, position_ms: f64, speed: f64) {
        self.drain_commands();
        let total = left.len().min(right.len());
        if total == 0 || self.slots.is_empty() {
            return;
        }
        let playback_active = self.playback_active.load(Ordering::Relaxed);
        let eff_speed = if speed.is_finite() && speed > 0.0 { speed } else { 1.0 };
        let ms_per_frame = eff_speed * 1000.0 / f64::from(sample_rate.max(1));

        let mut offset = 0usize;
        while offset < total {
            let chunk = (total - offset).min(self.scratch_l.len());
            let chunk_pos = position_ms + offset as f64 * ms_per_frame;
            for slot in &mut self.slots {
                let sl = &mut self.scratch_l[..chunk];
                let sr = &mut self.scratch_r[..chunk];
                sl.fill(0.0);
                sr.fill(0.0);
                slot.process_timeline_block(sl, sr, sample_rate, is_playing, playback_active, chunk_pos, speed);
                for i in 0..chunk {
                    let l = sl[i];
                    let r = sr[i];
                    left[offset + i] += if l.is_finite() { l } else { 0.0 };
                    right[offset + i] += if r.is_finite() { r } else { 0.0 };
                }
            }
            offset += chunk;
        }
    }
}

impl Drop for KeysoundVstRackSource {
    fn drop(&mut self) {
        // Off-thread drop (e.g. audio output device switch): hand remaining live slots back so
        // they can be re-attached to the new `AudioEngine` without restarting VST3 sidecars.
        self.drain_commands();
        if !self.slots.is_empty()
            && let Ok(mut bin) = self.reclaim.lock()
        {
            bin.extend(self.slots.drain(..));
        }
    }
}

impl LiveAudioSource for KeysoundVstRackSource {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool) {
        self.process_timeline_block(left, right, sample_rate, is_playing, 0.0, 1.0);
    }

    fn process_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool, position_ms: f64, speed: f64) {
        let total = left.len().min(right.len());
        if total == 0 {
            self.drain_commands();
            return;
        }
        left[..total].fill(0.0);
        right[..total].fill(0.0);
        self.mix_into_timeline_block(left, right, sample_rate, is_playing, position_ms, speed);
    }

    fn reset(&mut self) {
        for slot in &mut self.slots {
            slot.state.needs_reset = true;
            slot.state.last_block_end_ms = None;
        }
    }
}

/// Application-side handle coordinating the multi-track Keysounds VST3 live rack.
pub(crate) struct KeysoundVstRackHandle {
    tracks: BTreeMap<u64, KeysoundTrackControl>,
    playback_active: Arc<AtomicBool>,
    pub(crate) attached: bool,
    cmd_tx: Option<Mutex<SpscProducer<KeysoundRackCmd, RACK_CMD_CAPACITY>>>,
    retire_rx: Option<Mutex<SpscConsumer<Box<KeysoundVstTrackSlot>, RACK_CMD_CAPACITY>>>,
    reclaim: Arc<Mutex<Vec<Box<KeysoundVstTrackSlot>>>>,
    /// Slots held locally while `Application::audio` is `None` (headless mode / tests).
    headless_slots: BTreeMap<u64, Box<KeysoundVstTrackSlot>>,
}

impl Default for KeysoundVstRackHandle {
    fn default() -> Self {
        Self {
            tracks: BTreeMap::new(),
            playback_active: Arc::new(AtomicBool::new(false)),
            attached: false,
            cmd_tx: None,
            retire_rx: None,
            reclaim: Arc::new(Mutex::new(Vec::new())),
            headless_slots: BTreeMap::new(),
        }
    }
}

impl KeysoundVstRackHandle {
    pub(crate) fn has_live_track(&self, track_id: u64) -> bool {
        self.tracks.contains_key(&track_id)
    }

    pub(crate) fn drain_retired(&self) -> usize {
        let Some(rx_lock) = &self.retire_rx else {
            return 0;
        };
        let mut rx = rx_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut count = 0;
        while rx.try_pop().is_some() {
            count += 1;
        }
        count
    }

    pub(crate) fn take_headless_slots(&mut self) -> Vec<Box<KeysoundVstTrackSlot>> {
        if self.headless_slots.is_empty() { Vec::new() } else { std::mem::take(&mut self.headless_slots).into_values().collect() }
    }

    pub(crate) fn build_rack_source(&mut self, initial_slots: Vec<Box<KeysoundVstTrackSlot>>) -> KeysoundVstRackSource {
        let (cmd_tx, cmd_rx) = spsc_ring::<KeysoundRackCmd, RACK_CMD_CAPACITY>();
        let (retire_tx, retire_rx) = spsc_ring::<Box<KeysoundVstTrackSlot>, RACK_CMD_CAPACITY>();
        self.cmd_tx = Some(Mutex::new(cmd_tx));
        self.retire_rx = Some(Mutex::new(retire_rx));
        self.attached = true;
        let mut slots = Vec::with_capacity(MAX_RACK_SLOTS);
        for slot in initial_slots.into_iter().take(MAX_RACK_SLOTS) {
            slots.push(slot);
        }
        KeysoundVstRackSource {
            slots,
            playback_active: Arc::clone(&self.playback_active),
            cmd_rx,
            retire_tx,
            reclaim: Arc::clone(&self.reclaim),
            scratch_l: vec![0.0; SCRATCH_FRAMES],
            scratch_r: vec![0.0; SCRATCH_FRAMES],
        }
    }

    fn attach_track_processor(&mut self, track_id: u64, channel: u8, audible: bool, processor: Box<dyn DrumBlockProcessor>) {
        let audible_flag = Arc::new(AtomicBool::new(audible));
        let channel_flag = Arc::new(AtomicU8::new(channel & 0x0F));
        let schedule = Arc::new(RwLock::new(Vec::new()));
        let (preview_tx, preview_rx) = spsc_ring::<LivePreviewCmd, PREVIEW_RING_CAPACITY>();
        let slot =
            Box::new(KeysoundVstTrackSlot::new(track_id, processor, Arc::clone(&audible_flag), Arc::clone(&channel_flag), Arc::clone(&schedule), preview_rx));
        self.tracks.insert(track_id, KeysoundTrackControl { audible: audible_flag, channel: channel_flag, schedule, preview_tx: Mutex::new(preview_tx) });
        if self.attached
            && let Some(tx_lock) = &self.cmd_tx
        {
            let mut tx = tx_lock.lock().unwrap_or_else(|e| e.into_inner());
            let _ = tx.try_push(KeysoundRackCmd::UpsertTrack(slot));
        } else {
            self.headless_slots.insert(track_id, slot);
        }
    }

    #[cfg(test)]
    pub(crate) fn scheduled_cues_for(&self, track_id: u64) -> Vec<KeysoundMidiCue> {
        self.tracks.get(&track_id).and_then(|c| c.schedule.read().ok()).map(|g| g.clone()).unwrap_or_default()
    }
}

impl Application {
    /// Attaches a loaded Keysounds VST3 instance's shared-memory audio channel to the live rack.
    pub(crate) fn attach_keysound_vst3_slot(&mut self, track_id: u64, instance_id: &str) {
        let Ok(Some(shm)) = self.plugins.vst3.take_shm(instance_id) else {
            return;
        };
        self.attach_keysound_vst_processor(track_id, Box::new(shm));
    }

    /// Attaches an arbitrary `DrumBlockProcessor` (real `ShmChannel` or mock in tests) for `track_id`.
    pub(crate) fn attach_keysound_vst_processor(&mut self, track_id: u64, processor: Box<dyn DrumBlockProcessor>) {
        self.ensure_keysounds_live_source_attached();
        let channel = self.keysound.keysounds.document.tracks.iter().find(|t| t.id == track_id).map_or(0, |t| t.channel);
        let audible = crate::keysound_ops::is_track_audible(&self.keysound.keysounds.document, track_id);
        self.keysound.keysound_vst.attach_track_processor(track_id, channel, audible, processor);
        self.sync_keysound_vst_schedules();
        if self.keysound.keysounds_playback {
            self.sync_audio();
        }
    }

    /// Detaches one track's live VST3 slot and waits briefly for off-thread retirement before the
    /// caller unloads its sidecar process.
    pub(crate) fn detach_keysound_vst_track(&mut self, track_id: u64) {
        let existed = self.keysound.keysound_vst.tracks.remove(&track_id).is_some();
        self.keysound.keysound_vst.headless_slots.remove(&track_id);
        if !existed {
            return;
        }
        self.keysound.keysound_vst.drain_retired();
        if self.keysound.keysound_vst.attached
            && let Some(tx_lock) = &self.keysound.keysound_vst.cmd_tx
        {
            let pushed = {
                let mut tx = tx_lock.lock().unwrap_or_else(|e| e.into_inner());
                tx.try_push(KeysoundRackCmd::RemoveTrack(track_id)).is_ok()
            };
            if pushed && self.playback.audio.is_some() {
                let deadline = Instant::now() + Duration::from_millis(40);
                while self.keysound.keysound_vst.drain_retired() == 0 && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        }
        self.keysound.keysound_vst.drain_retired();
    }

    /// Detaches all live Keysounds VST3 tracks before unloading sidecars on map/project reset.
    pub(crate) fn detach_all_keysound_vst_tracks(&mut self) {
        let count = self.keysound.keysound_vst.tracks.len();
        self.keysound.keysound_vst.tracks.clear();
        self.keysound.keysound_vst.headless_slots.clear();
        if count == 0 {
            return;
        }
        self.keysound.keysound_vst.drain_retired();
        if self.keysound.keysound_vst.attached
            && let Some(tx_lock) = &self.keysound.keysound_vst.cmd_tx
        {
            let pushed = {
                let mut tx = tx_lock.lock().unwrap_or_else(|e| e.into_inner());
                tx.try_push(KeysoundRackCmd::ClearAll).is_ok()
            };
            if pushed && self.playback.audio.is_some() {
                let deadline = Instant::now() + Duration::from_millis(40);
                let mut retired = 0;
                while retired < count && Instant::now() < deadline {
                    retired += self.keysound.keysound_vst.drain_retired();
                    if retired < count {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            }
        }
        self.keysound.keysound_vst.drain_retired();
    }

    /// Re-attaches any reclaimed live Keysounds VST3 slots after `configure_audio_output` opens
    /// a fresh `AudioEngine` (preserving live SHM channels without restarting sidecars).
    pub(crate) fn reattach_keysound_vst_rack_for_new_audio(&mut self) {
        self.keysound.keysound_vst.attached = false;
        self.keysound.keysound_vst.cmd_tx = None;
        self.keysound.keysound_vst.retire_rx = None;
        self.keysound.keysound_live.attached = false;
        let mut slots: Vec<Box<KeysoundVstTrackSlot>> = Vec::new();
        if let Ok(mut bin) = self.keysound.keysound_vst.reclaim.lock() {
            slots.extend(bin.drain(..));
        }
        slots.extend(std::mem::take(&mut self.keysound.keysound_vst.headless_slots).into_values());
        // Keep only slots whose tracks are still registered.
        for slot in slots.into_iter().filter(|s| self.keysound.keysound_vst.tracks.contains_key(&s.track_id)) {
            self.keysound.keysound_vst.headless_slots.insert(slot.track_id, slot);
        }
        if self.playback.audio.is_some() && (!self.keysound.keysound_vst.headless_slots.is_empty() || !self.keysound.keysound_vst.tracks.is_empty()) {
            self.ensure_keysounds_live_source_attached();
            self.sync_keysound_vst_schedules();
        }
    }

    /// Updates playback visibility, per-track audibility/channel, and sorted MIDI cue schedules
    /// for all live Keysounds VST3 tracks.
    pub(crate) fn sync_keysound_vst_schedules(&self) {
        let (_, include_keysounds) = crate::keysound_ops::transport_cue_visibility(self);
        self.keysound.keysound_vst.playback_active.store(include_keysounds, Ordering::Relaxed);
        for (&track_id, ctrl) in &self.keysound.keysound_vst.tracks {
            let Some(track) = self.keysound.keysounds.document.tracks.iter().find(|t| t.id == track_id) else {
                ctrl.audible.store(false, Ordering::Relaxed);
                continue;
            };
            let audible = crate::keysound_ops::is_track_audible(&self.keysound.keysounds.document, track_id);
            ctrl.audible.store(audible, Ordering::Relaxed);
            ctrl.channel.store(track.channel & 0x0F, Ordering::Relaxed);
            let sounding_ends = track.sounding_ends_ms();
            let mut cues: Vec<KeysoundMidiCue> = track
                .notes
                .iter()
                .enumerate()
                .filter(|(_, n)| !n.muted && n.start_ms.is_finite() && n.end_ms.is_finite())
                .map(|(idx, n)| {
                    let start_ms = n.start_ms.max(0.0);
                    let end_ms = sounding_ends.get(idx).copied().unwrap_or(n.end_ms).max(start_ms + 20.0);
                    KeysoundMidiCue { start_ms, end_ms, pitch: n.pitch.min(127), velocity: n.velocity.clamp(1, 127) }
                })
                .collect();
            cues.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms).then_with(|| a.pitch.cmp(&b.pitch)));
            if let Ok(mut guard) = ctrl.schedule.write() {
                *guard = cues;
            }
        }
    }

    /// Sends an instant lock-free live preview note to a track's attached VST3 instrument.
    /// Returns `true` when handled by a live slot (caller should skip standalone sidecar spawn).
    pub(crate) fn preview_keysound_vst_note(&self, track_id: u64, pitch: u8, velocity: u8, duration_ms: f64) -> bool {
        let Some(ctrl) = self.keysound.keysound_vst.tracks.get(&track_id) else {
            return false;
        };
        if !ctrl.audible.load(Ordering::Relaxed) {
            return true;
        }
        let dur_ms = duration_ms.clamp(20.0, 4000.0).round() as u32;
        let mut tx = ctrl.preview_tx.lock().unwrap_or_else(|e| e.into_inner());
        let _ = tx.try_push(LivePreviewCmd::Timed { pitch: pitch & 0x7F, velocity: velocity.clamp(1, 127), dur_ms });
        true
    }

    /// Sends an indefinite sustained `NoteOn` to a track's live VST3 slot until `live_keysound_vst_note_off`.
    pub(crate) fn live_keysound_vst_note_on(&self, track_id: u64, pitch: u8, velocity: u8) -> bool {
        let Some(ctrl) = self.keysound.keysound_vst.tracks.get(&track_id) else {
            return false;
        };
        if !ctrl.audible.load(Ordering::Relaxed) {
            return true;
        }
        let mut tx = ctrl.preview_tx.lock().unwrap_or_else(|e| e.into_inner());
        let _ = tx.try_push(LivePreviewCmd::NoteOn { pitch: pitch & 0x7F, velocity: velocity.clamp(1, 127) });
        true
    }

    pub(crate) fn live_keysound_vst_note_off(&self, track_id: u64, pitch: u8) -> bool {
        let Some(ctrl) = self.keysound.keysound_vst.tracks.get(&track_id) else {
            return false;
        };
        let mut tx = ctrl.preview_tx.lock().unwrap_or_else(|e| e.into_inner());
        let _ = tx.try_push(LivePreviewCmd::NoteOff { pitch: pitch & 0x7F });
        true
    }

    pub(crate) fn live_keysound_vst_all_notes_off(&self) {
        for ctrl in self.keysound.keysound_vst.tracks.values() {
            let mut tx = ctrl.preview_tx.lock().unwrap_or_else(|e| e.into_inner());
            let _ = tx.try_push(LivePreviewCmd::AllNotesOff);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use serde_json::json;

    type RecordedEventBlocks = Arc<Mutex<Vec<(u64, Vec<ShmEvent>)>>>;

    #[derive(Clone, Default)]
    struct RecordingProcessor {
        events: RecordedEventBlocks,
        latency: u32,
        block_index: u64,
        out_gain: f32,
    }

    impl DrumBlockProcessor for RecordingProcessor {
        fn process_block(&mut self, _sample_rate: f64, events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
            if !events.is_empty() {
                self.events.lock().unwrap().push((self.block_index, events.to_vec()));
            }
            self.block_index += 1;
            left.fill(self.out_gain);
            right.fill(self.out_gain);
            true
        }

        fn latency_samples(&self) -> u32 {
            self.latency
        }
    }

    #[test]
    fn rack_plays_polyphonic_chord_releases_at_duration_and_flushes_on_seek_and_mute() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let proc = RecordingProcessor { events: events.clone(), latency: 0, block_index: 0, out_gain: 0.25 };

        let mut handle = KeysoundVstRackHandle::default();
        let mut source = handle.build_rack_source(Vec::new());
        handle.playback_active.store(true, Ordering::Relaxed);
        handle.attach_track_processor(1, 0, true, Box::new(proc));

        // C4 + E4 + G4 chord at 0 ms, lasting 20 ms (960 frames at 48 kHz -> Note Offs in block 2).
        let cues = vec![
            KeysoundMidiCue { start_ms: 0.0, end_ms: 20.0, pitch: 60, velocity: 100 },
            KeysoundMidiCue { start_ms: 0.0, end_ms: 20.0, pitch: 64, velocity: 100 },
            KeysoundMidiCue { start_ms: 0.0, end_ms: 20.0, pitch: 67, velocity: 100 },
        ];
        *handle.tracks.get(&1).unwrap().schedule.write().unwrap() = cues;

        let sr = 48_000u32;
        let mut left = vec![0.0_f32; 512];
        let mut right = vec![0.0_f32; 512];
        let block_ms = 512.0 * 1000.0 / 48_000.0;
        source.process_timeline_block(&mut left, &mut right, sr, true, 0.0, 1.0);
        assert!((left[0] - 0.25).abs() < 1e-6);

        // Advance two more blocks (~21.33 ms total): all 3 Note Offs fire at 960 frames (20 ms).
        source.process_timeline_block(&mut left, &mut right, sr, true, block_ms, 1.0);
        source.process_timeline_block(&mut left, &mut right, sr, true, block_ms * 2.0, 1.0);

        let recorded = events.lock().unwrap().clone();
        let note_ons: Vec<u8> = recorded.iter().flat_map(|(_, evs)| evs).filter(|e| e.status == 0x90).map(|e| e.data1).collect();
        let note_offs: Vec<u8> = recorded.iter().flat_map(|(_, evs)| evs).filter(|e| e.status == 0x80).map(|e| e.data1).collect();
        assert_eq!(note_ons, vec![60, 64, 67]);
        assert_eq!(note_offs.len(), 3);
        for p in [60, 64, 67] {
            assert!(note_offs.contains(&p), "missing Note Off for pitch {p}");
        }

        // Stopped live preview fires immediately via SPSC without timeline playback.
        events.lock().unwrap().clear();
        {
            let mut tx = handle.tracks.get(&1).unwrap().preview_tx.lock().unwrap();
            tx.try_push(LivePreviewCmd::Timed { pitch: 72, velocity: 110, dur_ms: 50 }).unwrap();
        }
        source.process_timeline_block(&mut left, &mut right, sr, false, 0.0, 1.0);
        let preview_evs = events.lock().unwrap().clone();
        assert!(preview_evs.iter().flat_map(|(_, e)| e).any(|e| e.status == 0x90 && e.data1 == 72 && e.data2 == 110));

        // Muting track flushes active channel notes cleanly and outputs silence.
        events.lock().unwrap().clear();
        handle.tracks.get(&1).unwrap().audible.store(false, Ordering::Relaxed);
        source.process_timeline_block(&mut left, &mut right, sr, false, 0.0, 1.0);
        assert!(left.iter().all(|&s| s == 0.0));
        let flush_evs = events.lock().unwrap().clone();
        assert!(flush_evs.iter().flat_map(|(_, e)| e).any(|e| e.status == 0x80 && e.data1 == 72));
    }

    #[test]
    fn live_vst3_held_note_sustains_beyond_four_seconds_and_releases_on_note_off() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let proc = RecordingProcessor { events: events.clone(), latency: 0, block_index: 0, out_gain: 0.25 };

        let mut handle = KeysoundVstRackHandle::default();
        let mut source = handle.build_rack_source(Vec::new());
        handle.attach_track_processor(1, 0, true, Box::new(proc));

        {
            let mut tx = handle.tracks.get(&1).unwrap().preview_tx.lock().unwrap();
            tx.try_push(LivePreviewCmd::NoteOn { pitch: 64, velocity: 105 }).unwrap();
        }
        let mut left = vec![0.0_f32; 512];
        let mut right = vec![0.0_f32; 512];
        for _ in 0..470 {
            source.process_timeline_block(&mut left, &mut right, 48_000, false, 0.0, 1.0);
        }
        {
            let evs = events.lock().unwrap();
            assert!(evs.iter().flat_map(|(_, e)| e).any(|e| e.status == 0x90 && e.data1 == 64 && e.data2 == 105));
            assert!(!evs.iter().flat_map(|(_, e)| e).any(|e| e.status == 0x80 && e.data1 == 64), "held note must not auto-release");
        }

        // Retrigger sends NoteOff then NoteOn, then explicit NoteOff releases cleanly.
        events.lock().unwrap().clear();
        {
            let mut tx = handle.tracks.get(&1).unwrap().preview_tx.lock().unwrap();
            tx.try_push(LivePreviewCmd::NoteOn { pitch: 64, velocity: 115 }).unwrap();
        }
        source.process_timeline_block(&mut left, &mut right, 48_000, false, 0.0, 1.0);
        {
            let evs: Vec<_> = events.lock().unwrap().iter().flat_map(|(_, e)| e.clone()).collect();
            assert_eq!(evs.len(), 2);
            assert_eq!((evs[0].status, evs[0].data1), (0x80, 64));
            assert_eq!((evs[1].status, evs[1].data1, evs[1].data2), (0x90, 64, 115));
        }

        events.lock().unwrap().clear();
        {
            let mut tx = handle.tracks.get(&1).unwrap().preview_tx.lock().unwrap();
            tx.try_push(LivePreviewCmd::NoteOff { pitch: 64 }).unwrap();
        }
        source.process_timeline_block(&mut left, &mut right, 48_000, false, 0.0, 1.0);
        assert!(events.lock().unwrap().iter().flat_map(|(_, e)| e).any(|e| e.status == 0x80 && e.data1 == 64));
    }

    #[test]
    fn live_vst3_track_is_skipped_by_synth_cue_scheduler_and_receives_sustain_cues() {
        let scratch = Scratch::new("keysound-vst-skip-synth");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.set_keysounds_playback(true);

        let r1 = app.keysounds_action(&json!({ "kind": "add_track", "name": "VST Piano" })).unwrap();
        let t1 = r1["activeTrackId"].as_u64().unwrap();
        let r2 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Built-in Synth" })).unwrap();
        let t2 = r2["activeTrackId"].as_u64().unwrap();

        app.keysounds_action(&json!({ "kind": "add_note", "trackId": t1, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 })).unwrap();
        app.keysounds_action(&json!({ "kind": "add_note", "trackId": t2, "startMs": 1500.0, "endMs": 1700.0, "pitch": 64, "velocity": 100 })).unwrap();
        app.keysound.keysounds.document.tracks[0].sustain_spans.push(dawsu_keysounding::model::SustainSpan { start_ms: 900.0, end_ms: 1800.0 });

        let proc = RecordingProcessor::default();
        app.attach_keysound_vst_processor(t1, Box::new(proc));

        // Live VST3 track receives sustain-extended MIDI cue.
        let scheduled = app.keysound.keysound_vst.scheduled_cues_for(t1);
        assert_eq!(scheduled.len(), 1);
        assert_eq!(scheduled[0].start_ms, 1000.0);
        assert_eq!(scheduled[0].end_ms, 1800.0);

        // Built-in synth cue scheduler skips the live VST3 track and only schedules Track 2.
        crate::keysound_ops::settle_cue_clips(&app);
        let cues = crate::keysound_ops::scheduled_keysound_cues(&app);
        assert_eq!(cues.len(), 1);
        assert!((cues[0].at_ms - 1500.0).abs() < 1e-6);

        // Instant preview returns true for the live VST3 track.
        assert!(app.preview_keysound_vst_note(t1, 60, 100, 140.0));
        assert!(!app.preview_keysound_vst_note(t2, 64, 100, 140.0));

        // Detach removes live track so synth scheduler picks it up again.
        app.detach_keysound_vst_track(t1);
        assert!(!app.keysound.keysound_vst.has_live_track(t1));
    }

    type BlockOffsets = Vec<(u64, i32)>;

    /// The block and offset of each note-on and note-off when `cues` play from the start, 512 frames at 48 kHz per block.
    fn played(cues: Vec<KeysoundMidiCue>, blocks: usize) -> (BlockOffsets, BlockOffsets) {
        let events = RecordedEventBlocks::default();
        let mut handle = KeysoundVstRackHandle::default();
        let mut source = handle.build_rack_source(Vec::new());
        handle.playback_active.store(true, Ordering::Relaxed);
        handle.attach_track_processor(1, 0, true, Box::new(RecordingProcessor { events: events.clone(), ..Default::default() }));
        *handle.tracks.get(&1).unwrap().schedule.write().unwrap() = cues;
        for block in 0..blocks {
            source.process_timeline_block(&mut [0.0; 512], &mut [0.0; 512], 48_000, true, block as f64 * 512.0 / 48.0, 1.0);
        }
        let recorded = events.lock().unwrap();
        let of = |status: u8| -> BlockOffsets {
            recorded.iter().flat_map(|(block, evs)| evs.iter().filter(move |e| e.status == status).map(move |e| (*block, e.offset))).collect()
        };
        (of(0x90), of(0x80))
    }

    #[test]
    fn a_plug_in_note_ends_after_its_own_length() {
        let (ons, offs) = played(vec![KeysoundMidiCue { start_ms: 0.0, end_ms: 20.0, pitch: 60, velocity: 100 }], 4);
        assert_eq!(ons, [(0, 0)]);
        assert_eq!(offs, [(1, 448)], "20 ms are 960 frames");
    }

    #[test]
    fn a_plug_in_note_ends_before_the_same_pitch_starts_again_in_the_block() {
        let cues = vec![
            KeysoundMidiCue { start_ms: 0.0, end_ms: 22.0, pitch: 60, velocity: 100 },
            KeysoundMidiCue { start_ms: 28.0, end_ms: 60.0, pitch: 60, velocity: 100 },
        ];
        let (ons, offs) = played(cues, 3);
        assert_eq!(ons, [(0, 0), (2, 320)]);
        assert_eq!(offs, [(2, 32)], "22 ms are 1056 frames");
    }

    /// The block and offset of each note-on and note-off when each block starts with these live commands.
    fn played_live(blocks: &[&[LivePreviewCmd]]) -> (BlockOffsets, BlockOffsets) {
        let events = RecordedEventBlocks::default();
        let mut handle = KeysoundVstRackHandle::default();
        let mut source = handle.build_rack_source(Vec::new());
        handle.attach_track_processor(1, 0, true, Box::new(RecordingProcessor { events: events.clone(), ..Default::default() }));
        for cmds in blocks {
            for cmd in *cmds {
                handle.tracks.get(&1).unwrap().preview_tx.lock().unwrap().try_push(*cmd).unwrap();
            }
            source.process_timeline_block(&mut [0.0; 512], &mut [0.0; 512], 48_000, false, 0.0, 1.0);
        }
        let recorded = events.lock().unwrap();
        let of = |status: u8| -> BlockOffsets {
            recorded.iter().flat_map(|(block, evs)| evs.iter().filter(move |e| e.status == status).map(move |e| (*block, e.offset))).collect()
        };
        (of(0x90), of(0x80))
    }

    #[test]
    fn a_key_tapped_within_one_block_ends_after_it_starts() {
        let tap = [LivePreviewCmd::NoteOn { pitch: 60, velocity: 100 }, LivePreviewCmd::NoteOff { pitch: 60 }];
        assert_eq!(played_live(&[&tap, &[], &[], &[]]), (vec![(0, 0)], vec![(1, 448)]), "20 ms are 960 frames");
    }

    #[test]
    fn a_key_pressed_again_within_one_block_is_held_until_its_own_release() {
        let press = LivePreviewCmd::NoteOn { pitch: 60, velocity: 100 };
        let release = LivePreviewCmd::NoteOff { pitch: 60 };
        assert_eq!(played_live(&[&[press, release, press], &[], &[release], &[]]), (vec![(0, 0)], vec![(2, 0)]));
    }

    #[test]
    fn a_key_pressed_just_before_all_notes_off_does_not_sound_on() {
        let (ons, _) = played_live(&[&[LivePreviewCmd::NoteOn { pitch: 60, velocity: 100 }, LivePreviewCmd::AllNotesOff], &[]]);
        assert!(ons.is_empty(), "{ons:?}");
    }
}
