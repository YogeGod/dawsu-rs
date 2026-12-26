//! Real-time polyphonic sustained audio source for Keysounds SoundFont/SFZ samplers and built-in
//! synth live preview (`Alt+K` Musical Typing, piano roll keys, and live MIDI monitoring).
//!
//! Zero heap allocations or deallocations execute on the real-time audio thread: decoded
//! [`SamplerClip`] buffers travel via bounded SPSC rings and return on `retire_tx` for off-thread drop.

use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};

use dawsu_audio::{LiveAudioSource, SpscConsumer, SpscProducer, spsc_ring};
use dawsu_audio_instruments::sfz::next_sample_frame;
use dawsu_audio_instruments::{SampleInstrument, SamplerClip};
use serde_json::Value;

use crate::Application;
use crate::keysound_vst::KeysoundVstRackSource;

const LIVE_CMD_CAPACITY: usize = 256;
const LIVE_RETIRE_CAPACITY: usize = 256;
const MAX_LIVE_VOICES: usize = 32;
const SYNTH_ATTACK_SECS: f32 = 0.004;
const SYNTH_RELEASE_SECS: f32 = 0.090;
const FAST_RELEASE_SECS: f32 = 0.015;

pub(crate) enum LiveNoteCmd {
    SynthNoteOn {
        track_id: u64,
        pitch: u8,
        velocity: u8,
        clear_prior: bool,
    },
    SamplerNoteOn {
        track_id: u64,
        pitch: u8,
        clip: Arc<SamplerClip>,
        pitch_ratio: f64,
        gain: f32,
        pan: f32,
        attack_sec: f32,
        release_sec: f32,
        loop_range: Option<(usize, usize)>,
        clear_prior: bool,
    },
    NoteOff {
        track_id: u64,
        pitch: u8,
    },
    AllNotesOff,
}

enum VoiceKind {
    Synth { freq: f64, phase: f64, gain: f32 },
    Sampler { clip: Option<Arc<SamplerClip>>, pos: f64, step: f64, gain_l: f32, gain_r: f32, loop_bounds: Option<(f64, f64)> },
}

struct LiveVoice {
    track_id: u64,
    pitch: u8,
    held: bool,
    kind: VoiceKind,
    elapsed_frames: usize,
    attack_frames: usize,
    release_frames: usize,
    releasing: bool,
    release_pos: usize,
}

impl LiveVoice {
    fn sample_pair(&mut self) -> Option<(f32, f32)> {
        let attack =
            if self.attack_frames > 0 && self.elapsed_frames < self.attack_frames { self.elapsed_frames as f32 / self.attack_frames as f32 } else { 1.0 };
        let release = if self.releasing {
            if self.release_pos >= self.release_frames {
                return None;
            }
            let r = 1.0 - self.release_pos as f32 / self.release_frames.max(1) as f32;
            self.release_pos += 1;
            r.max(0.0)
        } else {
            1.0
        };
        self.elapsed_frames = self.elapsed_frames.saturating_add(1);
        let env = attack * release;

        match &mut self.kind {
            VoiceKind::Synth { freq, phase, gain } => {
                // Sample-rate normalized delta is encoded in `*freq` as radians/sample (`omega`).
                let s = (phase.sin() * 0.75 + (*phase * 2.0).sin() * 0.25) as f32 * *gain * env;
                *phase = (*phase + *freq).rem_euclid(TAU);
                let out = if s.is_finite() { s } else { 0.0 };
                Some((out, out))
            }
            VoiceKind::Sampler { clip, pos, step, gain_l, gain_r, loop_bounds } => {
                let c = clip.as_ref()?;
                let src_channels = usize::from(c.channels.max(1));
                let src_frames = c.samples.len() / src_channels;
                if src_frames == 0 {
                    return None;
                }
                if let Some((ls, le)) = *loop_bounds {
                    if *pos >= le {
                        let len = (le - ls).max(1.0);
                        *pos = ls + (*pos - ls) % len;
                    }
                } else if *pos >= src_frames as f64 {
                    return None;
                }

                let i0 = (pos.floor() as usize).min(src_frames - 1);
                let i1 = next_sample_frame(i0, src_frames, *loop_bounds);
                let frac = (*pos - i0 as f64) as f32;
                let (l, r) = if src_channels == 1 {
                    let s0 = c.samples[i0];
                    let s1 = c.samples[i1];
                    let s = s0 + (s1 - s0) * frac;
                    (s, s)
                } else {
                    let l0 = c.samples[i0 * src_channels];
                    let r0 = c.samples[i0 * src_channels + 1];
                    let l1 = c.samples[i1 * src_channels];
                    let r1 = c.samples[i1 * src_channels + 1];
                    (l0 + (l1 - l0) * frac, r0 + (r1 - r0) * frac)
                };
                *pos += *step;
                let out_l = l * *gain_l * env;
                let out_r = r * *gain_r * env;
                Some((if out_l.is_finite() { out_l } else { 0.0 }, if out_r.is_finite() { out_r } else { 0.0 }))
            }
        }
    }
}

/// Real-time `LiveAudioSource` for held/released SoundFont, SFZ, and Built-in Synth live preview notes.
pub(crate) struct SamplerSynthLiveSource {
    cmd_rx: SpscConsumer<LiveNoteCmd, LIVE_CMD_CAPACITY>,
    retire_tx: SpscProducer<Arc<SamplerClip>, LIVE_RETIRE_CAPACITY>,
    voices: Vec<Option<LiveVoice>>,
}

impl SamplerSynthLiveSource {
    fn retire_slot(slot: &mut Option<LiveVoice>, retire_tx: &mut SpscProducer<Arc<SamplerClip>, LIVE_RETIRE_CAPACITY>) {
        if let Some(mut v) = slot.take()
            && let VoiceKind::Sampler { clip, .. } = &mut v.kind
            && let Some(c) = clip.take()
        {
            let _ = retire_tx.try_push(c);
        }
    }

    fn release_matching(&mut self, track_id: Option<u64>, pitch: Option<u8>, fast_frames: usize) {
        for slot in &mut self.voices {
            let Some(v) = slot.as_mut() else { continue };
            let match_track = track_id.is_none_or(|id| v.track_id == id);
            let match_pitch = pitch.is_none_or(|p| v.pitch == p);
            if match_track && match_pitch && v.held {
                v.held = false;
                if !v.releasing {
                    v.releasing = true;
                    v.release_pos = 0;
                    if fast_frames > 0 {
                        v.release_frames = v.release_frames.min(fast_frames);
                    }
                }
            }
        }
    }

    fn alloc_voice_slot(&mut self) -> usize {
        if let Some(i) = self.voices.iter().position(Option::is_none) {
            return i;
        }
        // Prefer stealing a voice that is already releasing, oldest elapsed first.
        if let Some((i, _)) = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, s)| s.as_ref().is_some_and(|v| v.releasing))
            .max_by_key(|(_, s)| s.as_ref().map_or(0, |v| v.elapsed_frames))
        {
            Self::retire_slot(&mut self.voices[i], &mut self.retire_tx);
            return i;
        }
        let oldest = self.voices.iter().enumerate().max_by_key(|(_, s)| s.as_ref().map_or(0, |v| v.elapsed_frames)).map_or(0, |(i, _)| i);
        Self::retire_slot(&mut self.voices[oldest], &mut self.retire_tx);
        oldest
    }

    fn drain_commands(&mut self, sample_rate: u32) {
        let rate = f64::from(sample_rate.max(8_000));
        let fast_frames = (FAST_RELEASE_SECS * rate as f32).round().max(16.0) as usize;
        while let Some(cmd) = self.cmd_rx.try_pop() {
            match cmd {
                LiveNoteCmd::SynthNoteOn { track_id, pitch, velocity, clear_prior } => {
                    let pitch = pitch & 0x7F;
                    if clear_prior {
                        self.release_matching(Some(track_id), Some(pitch), fast_frames);
                    }
                    let slot = self.alloc_voice_slot();
                    let hz = 440.0 * 2.0_f64.powf((f64::from(pitch) - 69.0) / 12.0);
                    let omega = TAU * hz / rate;
                    let gain = (f32::from(velocity.clamp(1, 127)) / 127.0) * 0.28;
                    let attack_frames = (SYNTH_ATTACK_SECS * rate as f32).round().max(1.0) as usize;
                    let release_frames = (SYNTH_RELEASE_SECS * rate as f32).round().max(32.0) as usize;
                    self.voices[slot] = Some(LiveVoice {
                        track_id,
                        pitch,
                        held: true,
                        kind: VoiceKind::Synth { freq: omega, phase: 0.0, gain },
                        elapsed_frames: 0,
                        attack_frames,
                        release_frames,
                        releasing: false,
                        release_pos: 0,
                    });
                }
                LiveNoteCmd::SamplerNoteOn { track_id, pitch, clip, pitch_ratio, gain, pan, attack_sec, release_sec, loop_range, clear_prior } => {
                    let pitch = pitch & 0x7F;
                    if clear_prior {
                        self.release_matching(Some(track_id), Some(pitch), fast_frames);
                    }
                    let src_channels = usize::from(clip.channels.max(1));
                    let src_frames = clip.samples.len() / src_channels;
                    if src_frames == 0 || clip.sample_rate == 0 {
                        let _ = self.retire_tx.try_push(clip);
                        continue;
                    }
                    let step = pitch_ratio * (f64::from(clip.sample_rate) / rate);
                    let pan_norm = (pan.clamp(-1.0, 1.0) + 1.0) * 0.5;
                    let angle = pan_norm * std::f32::consts::FRAC_PI_2;
                    let gain_l = gain * angle.cos() * std::f32::consts::SQRT_2;
                    let gain_r = gain * angle.sin() * std::f32::consts::SQRT_2;
                    let loop_bounds = loop_range.and_then(|(s, e)| {
                        let e = e.min(src_frames);
                        (s < e).then_some((s as f64, e as f64))
                    });
                    let attack_frames = (attack_sec.max(0.0) * rate as f32).round() as usize;
                    let release_frames = (release_sec.max(0.005) * rate as f32).round().max(32.0) as usize;
                    let slot = self.alloc_voice_slot();
                    self.voices[slot] = Some(LiveVoice {
                        track_id,
                        pitch,
                        held: true,
                        kind: VoiceKind::Sampler { clip: Some(clip), pos: 0.0, step, gain_l, gain_r, loop_bounds },
                        elapsed_frames: 0,
                        attack_frames,
                        release_frames,
                        releasing: false,
                        release_pos: 0,
                    });
                }
                LiveNoteCmd::NoteOff { track_id, pitch } => {
                    self.release_matching(Some(track_id), Some(pitch & 0x7F), 0);
                }
                LiveNoteCmd::AllNotesOff => {
                    self.release_matching(None, None, fast_frames);
                }
            }
        }
    }

    #[cfg(test)]
    fn active_held_count(&self) -> usize {
        self.voices.iter().filter(|s| s.as_ref().is_some_and(|v| v.held)).count()
    }
}

impl Drop for SamplerSynthLiveSource {
    fn drop(&mut self) {
        // Only runs off the audio thread (e.g., `AudioEngine` shutdown / device change).
        while let Some(cmd) = self.cmd_rx.try_pop() {
            drop(cmd);
        }
        for slot in &mut self.voices {
            *slot = None;
        }
    }
}

impl LiveAudioSource for SamplerSynthLiveSource {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool) {
        self.process_timeline_block(left, right, sample_rate, is_playing, 0.0, 1.0);
    }

    fn process_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, _is_playing: bool, _position_ms: f64, _speed: f64) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        left[..frames].fill(0.0);
        right[..frames].fill(0.0);
        self.drain_commands(sample_rate);

        for slot in &mut self.voices {
            let Some(v) = slot.as_mut() else {
                continue;
            };
            let mut finished = false;
            for f in 0..frames {
                if let Some((l, r)) = v.sample_pair() {
                    left[f] += l;
                    right[f] += r;
                } else {
                    finished = true;
                    break;
                }
            }
            if finished {
                Self::retire_slot(slot, &mut self.retire_tx);
            }
        }
    }

    fn reset(&mut self) {
        let fast = 640usize;
        self.release_matching(None, None, fast);
    }
}

/// Composite Keysounds live audio source combining built-in synth / SFZ / SF2 live sustained notes
/// and live multi-track VST3 racks into the single `Mixer::keysound_live_source` slot.
pub(crate) struct CompositeKeysoundLiveSource {
    pub(crate) sampler_synth: SamplerSynthLiveSource,
    pub(crate) vst_rack: KeysoundVstRackSource,
}

impl LiveAudioSource for CompositeKeysoundLiveSource {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool) {
        self.process_timeline_block(left, right, sample_rate, is_playing, 0.0, 1.0);
    }

    fn process_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool, position_ms: f64, speed: f64) {
        self.sampler_synth.process_timeline_block(left, right, sample_rate, is_playing, position_ms, speed);
        self.vst_rack.mix_into_timeline_block(left, right, sample_rate, is_playing, position_ms, speed);
    }

    fn reset(&mut self) {
        self.sampler_synth.reset();
        self.vst_rack.reset();
    }
}

enum LoadedLiveAsset {
    Instrument {
        path: PathBuf,
        inst: Option<Arc<SampleInstrument>>,
        sf2_clips: Option<Vec<Option<Arc<SamplerClip>>>>,
        sfz_clips: Vec<(PathBuf, Option<Arc<SamplerClip>>)>,
    },
    Sf2Clips {
        path: PathBuf,
        clips: Vec<Option<Arc<SamplerClip>>>,
    },
    SfzClip {
        path: PathBuf,
        clip: Option<Arc<SamplerClip>>,
    },
}

fn decode_sfz_sample(path: &Path) -> Option<Arc<SamplerClip>> {
    let clip = dawsu_audio::decode(path).ok()?;
    Some(Arc::new(SamplerClip { samples: clip.samples.clone(), channels: clip.channels as u16, sample_rate: clip.sample_rate }))
}

/// Application-side coordinator for held/released non-VST3 live Keysounds previews.
#[derive(Default)]
pub(crate) struct KeysoundLiveHandle {
    pub(crate) attached: bool,
    cmd_tx: Option<Mutex<SpscProducer<LiveNoteCmd, LIVE_CMD_CAPACITY>>>,
    retire_rx: Option<Mutex<SpscConsumer<Arc<SamplerClip>, LIVE_RETIRE_CAPACITY>>>,
    sfz_clip_cache: Mutex<HashMap<PathBuf, Option<Arc<SamplerClip>>>>,
    sf2_clips_cache: Mutex<HashMap<PathBuf, Vec<Option<Arc<SamplerClip>>>>>,
    loading_instruments: Mutex<HashSet<PathBuf>>,
    failed_instruments: Mutex<HashSet<PathBuf>>,
    loading_sf2_clips: Mutex<HashSet<PathBuf>>,
    loading_sfz_clips: Mutex<HashSet<PathBuf>>,
    asset_tx: Option<mpsc::Sender<LoadedLiveAsset>>,
    asset_rx: Option<mpsc::Receiver<LoadedLiveAsset>>,
    /// The track each held key of a MIDI keyboard started on.
    key_tracks: HashMap<u8, u64>,
    #[cfg(test)]
    headless_source: Option<Mutex<SamplerSynthLiveSource>>,
}

impl KeysoundLiveHandle {
    pub(crate) fn build_source(&mut self) -> SamplerSynthLiveSource {
        let (cmd_tx, cmd_rx) = spsc_ring::<LiveNoteCmd, LIVE_CMD_CAPACITY>();
        let (retire_tx, retire_rx) = spsc_ring::<Arc<SamplerClip>, LIVE_RETIRE_CAPACITY>();
        self.cmd_tx = Some(Mutex::new(cmd_tx));
        self.retire_rx = Some(Mutex::new(retire_rx));
        self.attached = true;
        let mut voices = Vec::with_capacity(MAX_LIVE_VOICES);
        for _ in 0..MAX_LIVE_VOICES {
            voices.push(None);
        }
        SamplerSynthLiveSource { cmd_rx, retire_tx, voices }
    }

    /// Lets go of the decoded samples of the difficulty that closes. What a worker still loads for it
    /// goes nowhere: its channel is gone. A note that still sounds keeps its own sample.
    pub(crate) fn forget_samples(&mut self) {
        (self.asset_tx, self.asset_rx) = (None, None);
        self.sfz_clip_cache = Mutex::default();
        self.sf2_clips_cache = Mutex::default();
        self.loading_instruments = Mutex::default();
        self.failed_instruments = Mutex::default();
        self.loading_sf2_clips = Mutex::default();
        self.loading_sfz_clips = Mutex::default();
    }

    /// The next key looks again for the SFZ samples that were not there.
    pub(crate) fn forget_missing_samples(&mut self) {
        self.sfz_clip_cache.get_mut().unwrap_or_else(|e| e.into_inner()).retain(|_, clip| clip.is_some());
    }

    pub(crate) fn drain_retired(&self) {
        let Some(rx_lock) = &self.retire_rx else { return };
        let mut rx = rx_lock.lock().unwrap_or_else(|e| e.into_inner());
        while rx.try_pop().is_some() {}
    }

    fn push_cmd(&mut self, cmd: LiveNoteCmd) {
        self.drain_retired();
        if let Some(tx_lock) = &self.cmd_tx {
            let mut tx = tx_lock.lock().unwrap_or_else(|e| e.into_inner());
            let _ = tx.try_push(cmd);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_loading(&self) -> bool {
        [&self.loading_instruments, &self.loading_sf2_clips, &self.loading_sfz_clips].iter().any(|loading| !loading.lock().unwrap().is_empty())
    }

    #[cfg(test)]
    pub(crate) fn ensure_headless_source(&mut self) {
        if self.cmd_tx.is_none() {
            let source = self.build_source();
            self.headless_source = Some(Mutex::new(source));
        }
    }

    #[cfg(test)]
    pub(crate) fn render_headless_block(&self, frames: usize) -> (Vec<f32>, Vec<f32>, usize) {
        let mut l = vec![0.0_f32; frames];
        let mut r = vec![0.0_f32; frames];
        let held = if let Some(lock) = &self.headless_source {
            let mut src = lock.lock().unwrap();
            src.process_block(&mut l, &mut r, 48_000, false);
            src.active_held_count()
        } else {
            0
        };
        (l, r, held)
    }
}

impl Application {
    fn live_asset_sender(&mut self) -> mpsc::Sender<LoadedLiveAsset> {
        if let Some(tx) = &self.keysound.keysound_live.asset_tx {
            return tx.clone();
        }
        let (tx, rx) = mpsc::channel();
        self.keysound.keysound_live.asset_tx = Some(tx.clone());
        self.keysound.keysound_live.asset_rx = Some(rx);
        tx
    }

    /// Drains completed off-thread SoundFont/SFZ live-preview decodes into caches on `Application::poll`.
    pub(crate) fn poll_keysound_live_assets(&mut self) {
        let mut drained = Vec::new();
        if let Some(rx) = &self.keysound.keysound_live.asset_rx {
            while let Ok(item) = rx.try_recv() {
                drained.push(item);
            }
        }
        for item in drained {
            match item {
                LoadedLiveAsset::Instrument { path, inst, sf2_clips, sfz_clips } => {
                    self.keysound.keysound_live.loading_instruments.lock().unwrap_or_else(|e| e.into_inner()).remove(&path);
                    if let Some(loaded) = inst {
                        self.keysound.keysound_history.soundfont_cache.insert(path.clone(), loaded);
                        self.keysound.keysound_live.failed_instruments.lock().unwrap_or_else(|e| e.into_inner()).remove(&path);
                    } else {
                        self.keysound.keysound_live.failed_instruments.lock().unwrap_or_else(|e| e.into_inner()).insert(path.clone());
                    }
                    if let Some(clips) = sf2_clips {
                        self.keysound.keysound_live.loading_sf2_clips.lock().unwrap_or_else(|e| e.into_inner()).remove(&path);
                        self.keysound.keysound_live.sf2_clips_cache.lock().unwrap_or_else(|e| e.into_inner()).insert(path, clips);
                    }
                    if !sfz_clips.is_empty() {
                        let mut loading = self.keysound.keysound_live.loading_sfz_clips.lock().unwrap_or_else(|e| e.into_inner());
                        let mut cache = self.keysound.keysound_live.sfz_clip_cache.lock().unwrap_or_else(|e| e.into_inner());
                        for (sample_path, clip) in sfz_clips {
                            loading.remove(&sample_path);
                            cache.insert(sample_path, clip);
                        }
                    }
                }
                LoadedLiveAsset::Sf2Clips { path, clips } => {
                    self.keysound.keysound_live.loading_sf2_clips.lock().unwrap_or_else(|e| e.into_inner()).remove(&path);
                    self.keysound.keysound_live.sf2_clips_cache.lock().unwrap_or_else(|e| e.into_inner()).insert(path, clips);
                }
                LoadedLiveAsset::SfzClip { path, clip } => {
                    self.keysound.keysound_live.loading_sfz_clips.lock().unwrap_or_else(|e| e.into_inner()).remove(&path);
                    self.keysound.keysound_live.sfz_clip_cache.lock().unwrap_or_else(|e| e.into_inner()).insert(path, clip);
                }
            }
        }
    }

    /// Pre-warms sampler clips for an already-parsed SoundFont/SFZ on a background worker thread.
    pub(crate) fn warm_keysound_live_clips(&mut self, path: &Path, inst: &Arc<SampleInstrument>) {
        match inst.as_ref() {
            SampleInstrument::Sf2(_) => {
                let already = self.keysound.keysound_live.sf2_clips_cache.lock().unwrap_or_else(|e| e.into_inner()).contains_key(path);
                if already {
                    return;
                }
                let mut loading = self.keysound.keysound_live.loading_sf2_clips.lock().unwrap_or_else(|e| e.into_inner());
                if !loading.insert(path.to_path_buf()) {
                    return;
                }
                drop(loading);
                let tx = self.live_asset_sender();
                let owned_path = path.to_path_buf();
                let cloned = Arc::clone(inst);
                std::thread::spawn(move || {
                    if let SampleInstrument::Sf2(sf2) = cloned.as_ref() {
                        let clips = sf2.sample_clips().into_iter().map(|opt| opt.map(Arc::new)).collect();
                        let _ = tx.send(LoadedLiveAsset::Sf2Clips { path: owned_path, clips });
                    }
                });
            }
            SampleInstrument::Sfz(sfz) => {
                let unique_paths: Vec<PathBuf> = {
                    let cache = self.keysound.keysound_live.sfz_clip_cache.lock().unwrap_or_else(|e| e.into_inner());
                    let mut loading = self.keysound.keysound_live.loading_sfz_clips.lock().unwrap_or_else(|e| e.into_inner());
                    let mut out = Vec::new();
                    for region in &sfz.regions {
                        if !cache.contains_key(&region.sample_path) && loading.insert(region.sample_path.clone()) {
                            out.push(region.sample_path.clone());
                        }
                    }
                    out
                };
                if unique_paths.is_empty() {
                    return;
                }
                let tx = self.live_asset_sender();
                std::thread::spawn(move || {
                    for sample_path in unique_paths {
                        let clip = decode_sfz_sample(&sample_path);
                        let _ = tx.send(LoadedLiveAsset::SfzClip { path: sample_path, clip });
                    }
                });
            }
        }
    }

    fn request_warmup_instrument(&mut self, path: &Path) {
        if self.keysound.keysound_history.soundfont_cache.contains_key(path)
            || self.keysound.keysound_live.failed_instruments.lock().unwrap_or_else(|e| e.into_inner()).contains(path)
        {
            return;
        }
        let mut loading = self.keysound.keysound_live.loading_instruments.lock().unwrap_or_else(|e| e.into_inner());
        if !loading.insert(path.to_path_buf()) {
            return;
        }
        drop(loading);
        let tx = self.live_asset_sender();
        let owned_path = path.to_path_buf();
        std::thread::spawn(move || {
            let loaded = if owned_path.is_file() { SampleInstrument::load(&owned_path).ok().map(Arc::new) } else { None };
            let (sf2_clips, sfz_clips) = match loaded.as_deref() {
                Some(SampleInstrument::Sf2(sf2)) => {
                    let clips = sf2.sample_clips().into_iter().map(|opt| opt.map(Arc::new)).collect();
                    (Some(clips), Vec::new())
                }
                Some(SampleInstrument::Sfz(sfz)) => {
                    let mut seen = HashSet::new();
                    let mut out = Vec::new();
                    for region in &sfz.regions {
                        if seen.insert(region.sample_path.clone()) {
                            out.push((region.sample_path.clone(), decode_sfz_sample(&region.sample_path)));
                        }
                    }
                    (None, out)
                }
                None => (None, Vec::new()),
            };
            let _ = tx.send(LoadedLiveAsset::Instrument { path: owned_path, inst: loaded, sf2_clips, sfz_clips });
        });
    }

    fn request_warmup_sfz_clip(&mut self, path: &Path) {
        if self.keysound.keysound_live.sfz_clip_cache.lock().unwrap_or_else(|e| e.into_inner()).contains_key(path) {
            return;
        }
        let mut loading = self.keysound.keysound_live.loading_sfz_clips.lock().unwrap_or_else(|e| e.into_inner());
        if !loading.insert(path.to_path_buf()) {
            return;
        }
        drop(loading);
        let tx = self.live_asset_sender();
        let owned_path = path.to_path_buf();
        std::thread::spawn(move || {
            let clip = decode_sfz_sample(&owned_path);
            let _ = tx.send(LoadedLiveAsset::SfzClip { path: owned_path, clip });
        });
    }

    /// Installs the combined Sampler/Synth + VST3 Keysounds live audio source onto `self.audio`.
    pub(crate) fn ensure_keysounds_live_source_attached(&mut self) {
        let Some(audio) = &self.playback.audio else {
            #[cfg(test)]
            self.keysound.keysound_live.ensure_headless_source();
            return;
        };
        if self.keysound.keysound_vst.attached && self.keysound.keysound_live.attached {
            return;
        }
        let pending = self.keysound.keysound_vst.take_headless_slots();
        let vst_rack = self.keysound.keysound_vst.build_rack_source(pending);
        let sampler_synth = self.keysound.keysound_live.build_source();
        audio.set_keysounds_live_source(Some(Box::new(CompositeKeysoundLiveSource { sampler_synth, vst_rack })));
    }

    fn cached_sfz_clip(&mut self, path: &Path) -> Option<Arc<SamplerClip>> {
        if let Some(entry) = self.keysound.keysound_live.sfz_clip_cache.lock().unwrap_or_else(|e| e.into_inner()).get(path) {
            return entry.as_ref().map(Arc::clone);
        }
        self.request_warmup_sfz_clip(path);
        None
    }

    fn cached_sf2_clips(&mut self, path: &Path, inst: &Arc<SampleInstrument>) -> Option<Vec<Option<Arc<SamplerClip>>>> {
        if let Some(hit) = self.keysound.keysound_live.sf2_clips_cache.lock().unwrap_or_else(|e| e.into_inner()).get(path) {
            return Some(hit.clone());
        }
        self.warm_keysound_live_clips(path, inst);
        None
    }

    /// Starts sustaining `pitch` on the target Keysounds track until `live_keysound_note_off`.
    /// Never performs synchronous file I/O or audio decoding on the 60 Hz UI thread: uncached
    /// SoundFont/SFZ assets warm in a background worker while falling back to the built-in synth.
    pub(crate) fn live_keysound_note_on(&mut self, track_id: Option<u64>, pitch: u8, velocity: u8) {
        let Some(tid) = track_id.or(self.keysound.keysound_history.active_track_id) else { return };
        let pitch = pitch.min(127);
        if track_id.is_none()
            && let Some(old) = self.keysound.keysound_live.key_tracks.insert(pitch, tid)
            && old != tid
        {
            self.live_keysound_note_off(Some(old), pitch);
        }
        if !crate::keysound_ops::is_track_audible(&self.keysound.keysounds.document, tid) {
            return;
        }
        let velocity = velocity.clamp(1, 127);
        self.ensure_keysounds_live_source_attached();

        // Live VST3 track takes priority when an instance is attached in `keysound_vst`.
        if self.live_keysound_vst_note_on(tid, pitch, velocity) {
            return;
        }

        let sf_meta = self.keysound.keysounds.document.tracks.iter().find(|t| t.id == tid).and_then(|t| {
            let p = t.instrument.soundfont_path.as_deref()?;
            let path = PathBuf::from(p);
            SampleInstrument::is_soundfont_path(&path).then_some((path, t.instrument.program.unwrap_or(0) as usize))
        });

        if let Some((sf_path, preset_index)) = sf_meta {
            let Some(inst) = self.keysound.keysound_history.soundfont_cache.get(&sf_path).cloned() else {
                self.request_warmup_instrument(&sf_path);
                self.keysound.keysound_live.push_cmd(LiveNoteCmd::SynthNoteOn { track_id: tid, pitch, velocity, clear_prior: true });
                return;
            };
            match inst.as_ref() {
                SampleInstrument::Sf2(sf2) => {
                    let zones = sf2.live_zones(preset_index, pitch, velocity);
                    if !zones.is_empty()
                        && let Some(clips) = self.cached_sf2_clips(&sf_path, &inst)
                    {
                        let mut pushed = false;
                        for z in zones {
                            if let Some(Some(clip)) = clips.get(z.sample_index) {
                                self.keysound.keysound_live.push_cmd(LiveNoteCmd::SamplerNoteOn {
                                    track_id: tid,
                                    pitch,
                                    clip: Arc::clone(clip),
                                    pitch_ratio: z.pitch_ratio,
                                    gain: z.gain,
                                    pan: z.pan,
                                    attack_sec: z.attack_sec,
                                    release_sec: z.release_sec,
                                    loop_range: z.loop_range,
                                    clear_prior: !pushed,
                                });
                                pushed = true;
                            }
                        }
                        if pushed {
                            return;
                        }
                    }
                }
                SampleInstrument::Sfz(sfz) => {
                    let regions: Vec<_> = sfz.regions.iter().filter(|r| r.matches(pitch, velocity)).cloned().collect();
                    if !regions.is_empty() {
                        let mut pushed = false;
                        for r in regions {
                            if let Some(clip) = self.cached_sfz_clip(&r.sample_path) {
                                let semitones = f64::from(pitch) - f64::from(r.pitch_keycenter) + f64::from(r.transpose) + f64::from(r.tune_cents) / 100.0;
                                let pitch_ratio = 2.0_f64.powf(semitones / 12.0);
                                let vel_gain = (f32::from(velocity) / 127.0).powf(1.5);
                                let db_gain = 10.0_f32.powf(r.volume_db / 20.0);
                                let gain = (vel_gain * db_gain).clamp(0.0, 4.0);
                                let loop_range = r.loop_continuous.then(|| r.loop_start.zip(r.loop_end)).flatten().filter(|(s, e)| e > s);
                                self.keysound.keysound_live.push_cmd(LiveNoteCmd::SamplerNoteOn {
                                    track_id: tid,
                                    pitch,
                                    clip,
                                    pitch_ratio,
                                    gain,
                                    pan: (r.pan / 100.0).clamp(-1.0, 1.0),
                                    attack_sec: r.ampeg_attack,
                                    release_sec: r.ampeg_release,
                                    loop_range,
                                    clear_prior: !pushed,
                                });
                                pushed = true;
                            }
                        }
                        if pushed {
                            return;
                        }
                    }
                }
            }
        }

        // Built-in sustained polyphonic synth fallback (cross-platform, zero VST3/SFZ needed).
        self.keysound.keysound_live.push_cmd(LiveNoteCmd::SynthNoteOn { track_id: tid, pitch, velocity, clear_prior: true });
    }

    pub(crate) fn live_keysound_note_off(&mut self, track_id: Option<u64>, pitch: u8) {
        let pitch = pitch.min(127);
        let started_on = if track_id.is_none() { self.keysound.keysound_live.key_tracks.remove(&pitch) } else { None };
        let Some(tid) = track_id.or(started_on).or(self.keysound.keysound_history.active_track_id) else { return };
        self.live_keysound_vst_note_off(tid, pitch);
        self.keysound.keysound_live.push_cmd(LiveNoteCmd::NoteOff { track_id: tid, pitch });
    }

    pub(crate) fn live_keysound_all_notes_off(&mut self) {
        self.keysound.keysound_live.key_tracks.clear();
        self.live_keysound_vst_all_notes_off();
        self.keysound.keysound_live.push_cmd(LiveNoteCmd::AllNotesOff);
    }

    pub(crate) fn handle_live_action(&mut self, kind: &str, payload: &Value) -> Result<(), String> {
        let track_id = payload.get("trackId").and_then(|v| v.as_u64());
        match kind {
            "live_note_on" => {
                let pitch = payload.get("pitch").and_then(|v| v.as_u64()).unwrap_or(60).min(127) as u8;
                let velocity = payload.get("velocity").and_then(|v| v.as_u64()).unwrap_or(100).clamp(1, 127) as u8;
                self.live_keysound_note_on(track_id, pitch, velocity);
            }
            "live_note_off" => {
                let pitch = payload.get("pitch").and_then(|v| v.as_u64()).unwrap_or(60).min(127) as u8;
                self.live_keysound_note_off(track_id, pitch);
            }
            "live_all_notes_off" => {
                self.live_keysound_all_notes_off();
            }
            _ => return Err(format!("Unknown live action: {kind}")),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_audio_instruments::{MidiInputEvent, TimestampedMidiEvent};
    use dawsu_test_support::Scratch;
    use serde_json::json;

    #[test]
    fn synth_live_note_sustains_beyond_four_seconds_and_releases_cleanly_on_note_off() {
        let scratch = Scratch::new("keysound-live-synth-sustain");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let res = app.keysounds_action(&json!({ "kind": "add_track", "name": "Synth" })).unwrap();
        let tid = res["activeTrackId"].as_u64().unwrap();

        app.live_keysound_note_on(Some(tid), 60, 100);
        // Render 240,000 frames = 5.0 seconds at 48 kHz: held voice must remain non-silent and active!
        let mut total_blocks = 0;
        let mut held_after_5s = 0;
        let mut tail_peak = 0.0_f32;
        while total_blocks < 470 {
            let (l, _r, held) = app.keysound.keysound_live.render_headless_block(512);
            if total_blocks == 469 {
                tail_peak = l.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
                held_after_5s = held;
            }
            total_blocks += 1;
        }
        assert_eq!(held_after_5s, 1, "held note must still sustain past 5 seconds");
        assert!(tail_peak > 0.05, "sustained tone must stay audible past 5s, got {tail_peak}");

        // Release note and render ~150 ms -> voice ramps to complete silence with zero hanging hold.
        app.live_keysound_note_off(Some(tid), 60);
        let mut end_peak = 0.0_f32;
        let mut held_after_off = 99;
        for b in 0..20 {
            let (l, _r, held) = app.keysound.keysound_live.render_headless_block(512);
            if b == 19 {
                end_peak = l.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
                held_after_off = held;
            }
        }
        assert_eq!(held_after_off, 0);
        assert!(end_peak < 1e-4, "released note must decay to silence, got {end_peak}");
    }

    #[test]
    fn live_note_on_with_uncached_sfz_never_blocks_ui_and_warms_async() {
        let scratch = Scratch::new("keysound-live-async-sfz");
        let wav_path = scratch.path("tone.wav");
        let pcm: Vec<i16> = (0..4800).map(|i| if (i / 16) % 2 == 0 { 12_000 } else { -12_000 }).collect();
        let data_bytes = (pcm.len() * 2) as u32;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + data_bytes).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data");
        wav.extend(data_bytes.to_le_bytes());
        wav.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
        std::fs::write(&wav_path, wav).unwrap();

        let sfz_path = scratch.path("test.sfz");
        std::fs::write(&sfz_path, "<region> key=60 sample=tone.wav\n").unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        let res = app.keysounds_action(&json!({ "kind": "add_track", "name": "SFZ" })).unwrap();
        let tid = res["activeTrackId"].as_u64().unwrap();
        app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap().instrument.soundfont_path =
            Some(sfz_path.to_string_lossy().into_owned());

        // First note-on must NOT parse or decode synchronously on UI thread; falls back to synth immediately.
        app.live_keysound_note_on(Some(tid), 60, 100);
        assert!(!app.keysound.keysound_history.soundfont_cache.contains_key(&sfz_path), "UI thread must never sync-load uncached SoundFont/SFZ");
        let (_l, _r, held) = app.keysound.keysound_live.render_headless_block(256);
        assert_eq!(held, 1, "synth fallback must hold immediately while SFZ warms off-thread");
        app.live_keysound_note_off(Some(tid), 60);

        // Background worker populates both soundfont_cache and sfz_clip_cache during poll().
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !app.keysound.keysound_history.soundfont_cache.contains_key(&sfz_path)
            || !app.keysound.keysound_live.sfz_clip_cache.lock().unwrap().contains_key(&wav_path)
        {
            app.poll_keysound_live_assets();
            assert!(std::time::Instant::now() < deadline, "async warmup did not populate SFZ caches");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        // Subsequent note-on triggers the cached SFZ sample voice cleanly.
        app.live_keysound_note_on(Some(tid), 60, 100);
        let (l, _r, held2) = app.keysound.keysound_live.render_headless_block(512);
        assert_eq!(held2, 1);
        assert!(l.iter().fold(0.0_f32, |m, &s| m.max(s.abs())) > 0.01);

        // Closing the difficulty frees the samples, also one that a worker still loads.
        let late = app.live_asset_sender();
        crate::keysound_session::reset_for_map(&mut app, None);
        assert!(late.send(LoadedLiveAsset::SfzClip { path: wav_path, clip: None }).is_err());
        app.poll_keysound_live_assets();
        assert!(app.keysound.keysound_live.sfz_clip_cache.lock().unwrap().is_empty());
        assert!(app.keysound.keysound_live.sf2_clips_cache.lock().unwrap().is_empty());
    }

    #[test]
    fn a_held_midi_key_ends_on_its_own_track_after_a_click_on_another() {
        let scratch = Scratch::new("keysound-live-key-other-track");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let first = app.keysounds_action(&json!({ "kind": "add_track", "name": "First" })).unwrap()["activeTrackId"].as_u64().unwrap();
        let second = app.keysounds_action(&json!({ "kind": "add_track", "name": "Second" })).unwrap()["activeTrackId"].as_u64().unwrap();
        app.keysounds_action(&json!({ "kind": "select_track", "trackId": first })).unwrap();

        // A MIDI keyboard names no track.
        app.live_keysound_note_on(None, 60, 100);
        assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 1);
        app.keysounds_action(&json!({ "kind": "select_track", "trackId": second })).unwrap();
        app.live_keysound_note_off(None, 60);
        assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 0, "the note on the first track ends when the key comes up");
    }

    #[test]
    fn a_held_midi_key_ends_when_the_hitsounds_tab_opens() {
        let scratch = Scratch::new("keysound-live-key-other-tab");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.keysounds_action(&json!({ "kind": "add_track", "name": "Synth" })).unwrap();
        app.set_keysounds_playback(true);

        app.live_keysound_note_on(None, 60, 100);
        assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 1);
        app.set_keysounds_playback(false);
        assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 0, "no note sounds on in the Hitsounds tab");
    }

    #[test]
    fn after_all_notes_off_a_late_key_up_goes_to_the_active_track() {
        let scratch = Scratch::new("keysound-live-key-forgotten");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let first = app.keysounds_action(&json!({ "kind": "add_track", "name": "First" })).unwrap()["activeTrackId"].as_u64().unwrap();
        app.live_keysound_note_on(None, 60, 100);
        app.live_keysound_all_notes_off();

        let second = app.keysounds_action(&json!({ "kind": "add_track", "name": "Second" })).unwrap()["activeTrackId"].as_u64().unwrap();
        app.live_keysound_note_on(Some(first), 60, 100);
        app.live_keysound_note_on(Some(second), 60, 100);
        app.live_keysound_note_off(None, 60);
        assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 1);
        app.live_keysound_note_off(Some(first), 60);
        assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 0, "the late key up ended the note on the active track");
    }

    #[test]
    fn a_held_loop_leads_from_its_last_frame_into_its_first() {
        let mut live = KeysoundLiveHandle::default();
        live.ensure_headless_source();
        live.push_cmd(LiveNoteCmd::SamplerNoteOn {
            track_id: 1,
            pitch: 60,
            clip: Arc::new(SamplerClip { samples: vec![0.0, 0.0, 0.2, 0.0, 0.0, 0.6, -1.0, -1.0], channels: 1, sample_rate: 48_000 }),
            pitch_ratio: 0.5,
            gain: 1.0,
            pan: 0.0,
            attack_sec: 0.0,
            release_sec: 0.1,
            loop_range: Some((2, 6)),
            clear_prior: true,
        });
        // Half a sample per frame: frame 11 is at 5.5, between 0.6 and 0.2.
        let (left, _, _) = live.render_headless_block(16);
        assert!((left[11] - 0.4).abs() < 1e-4, "{}", left[11]);
    }

    /// Keysounds with the built-in synth on one track, and the cable of a MIDI keyboard.
    fn midi_keyboard(name: &str) -> (Scratch, Application, mpsc::Sender<TimestampedMidiEvent>) {
        let scratch = Scratch::new(name);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.keysounds_action(&json!({ "kind": "add_track", "name": "Synth" })).unwrap();
        app.set_keysounds_playback(true);
        let (cable, rx) = mpsc::channel();
        app.keysound.midi_recorder.listener.attach_test_receiver(rx);
        (scratch, app, cable)
    }

    fn send(cable: &mpsc::Sender<TimestampedMidiEvent>, event: MidiInputEvent) {
        cable.send(TimestampedMidiEvent { received_at: std::time::Instant::now(), event }).unwrap();
    }

    #[test]
    fn a_midi_key_let_go_during_a_save_ends_its_note() {
        let (_scratch, mut app, cable) = midi_keyboard("keysound-live-key-up-in-save");
        send(&cable, MidiInputEvent::NoteOn { channel: 0, pitch: 60, velocity: 100 });
        app.poll();
        assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 1);
        app.jobs.busy = true;
        send(&cable, MidiInputEvent::NoteOff { channel: 0, pitch: 60 });
        app.poll();
        assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 0, "the note sounds on after the key came up");
    }

    #[test]
    fn a_midi_key_let_go_as_recording_stops_ends_its_note() {
        let (_scratch, mut app, cable) = midi_keyboard("keysound-live-key-up-at-record-stop");
        app.toggle_midi_recording(None, None, None).unwrap();
        send(&cable, MidiInputEvent::NoteOn { channel: 0, pitch: 60, velocity: 100 });
        app.poll();
        assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 1);
        send(&cable, MidiInputEvent::NoteOff { channel: 0, pitch: 60 });
        app.toggle_midi_recording(None, None, None).unwrap();
        app.poll();
        assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 0, "the note sounds on after the key came up");
    }
}
