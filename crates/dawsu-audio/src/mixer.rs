//! Real-time song, hitsound cue, audition, Listen, live source, and master limiter mixer.

use crate::AudioClip;
use crate::fx_graph::MixerFxGraph;
use crate::stretcher::{SongStretcher, clamp_speed, clamp_sync_rate_ratio};
use std::sync::Arc;

#[derive(Clone)]
pub struct ScheduledSound {
    pub at_ms: f64,
    pub end_ms: Option<f64>,
    pub clip: Arc<AudioClip>,
    pub gain: f32,
    pub strip_id: u32,
    pub shape: Shape,
}

/// What a game does to a sound on top of its gain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// The gain of the left and the right side.
    pub sides: [f32; 2],
    /// When a later start of the same file stops this one. A sound with an end of its own ignores it.
    pub cut_ms: Option<f64>,
}

impl Default for Shape {
    fn default() -> Self {
        Self { sides: [1.0, 1.0], cut_ms: None }
    }
}

#[derive(Clone, Copy)]
struct ActiveCue {
    index: usize,
    source_frame: f64,
}

fn active_cue_at(cues: &[ScheduledSound], index: usize, position_ms: f64, nominal_speed: f64) -> ActiveCue {
    let cue = &cues[index];
    let elapsed = (position_ms - cue.at_ms).max(0.0);
    let mut source_frame = (elapsed / nominal_speed) * cue.clip.sample_rate as f64 / 1000.0;
    if cue.end_ms.is_some() {
        let len = cue.clip.samples.len() / cue.clip.channels.max(1);
        if len > 0 {
            source_frame %= len as f64;
        }
    }
    ActiveCue { index, source_frame }
}

pub(crate) struct Voice {
    pub(crate) clip: Arc<AudioClip>,
    pub(crate) frame: f64,
    gain: f32,
    looping: bool,
}

// The maximum end time in each subtree lets a seek skip whole blocks of
// expired cues, including gaps underneath a long-running loop.
#[derive(Default)]
struct CueIndex {
    max_end: Vec<f64>,
    leaves: usize,
}

impl CueIndex {
    const BLOCK: usize = 32;

    fn build(cues: &[ScheduledSound], speed: f64) -> Self {
        let leaves = cues.len().div_ceil(Self::BLOCK).next_power_of_two();
        let mut max_end = vec![f64::NEG_INFINITY; 2 * leaves];
        for (i, block) in cues.chunks(Self::BLOCK).enumerate() {
            max_end[leaves + i] = block.iter().map(|c| cue_end(c, speed)).fold(f64::NEG_INFINITY, f64::max);
        }
        for i in (1..leaves).rev() {
            max_end[i] = max_end[i * 2].max(max_end[i * 2 + 1]);
        }
        Self { max_end, leaves }
    }

    fn overlaps(&self, cues: &[ScheduledSound], limit: usize, time: f64, speed: f64, out: &mut Vec<ActiveCue>) {
        if self.leaves == 0 {
            return;
        }
        let mut node = 1;
        // Walk left-to-right without recursion or callback allocations.
        loop {
            if self.max_end[node] > time {
                if node < self.leaves {
                    node *= 2;
                    continue;
                }
                let first = (node - self.leaves) * Self::BLOCK;
                if first >= limit {
                    break;
                }
                out.extend((first..limit.min(first + Self::BLOCK)).filter(|&i| time < cue_end(&cues[i], speed)).map(|i| active_cue_at(cues, i, time, speed)));
            }
            while node > 1 && node % 2 == 1 {
                node /= 2;
            }
            if node == 1 {
                break;
            }
            node += 1;
        }
    }
}

/// Zero-latency, stereo-linked peak limiter for the master bus.
/// Transparent (unity gain) whenever the frame peak stays at or below `CEILING`,
/// with instant attack on overloads and a 50 ms exponential release back to 1.0.
struct MasterLimiter {
    gain: f32,
    release_coeff: f32,
}

/// Peak ceiling for the master bus limiter (`~ -1.01 dBFS`), keeping default song + hitsounds
/// mixes safely below the `-0.18 dBFS` (`0.98`) mixer red-clip indicator while remaining
/// transparent for normal unity signals.
pub const MASTER_LIMITER_CEILING: f32 = 0.89;

impl MasterLimiter {
    const CEILING: f32 = MASTER_LIMITER_CEILING;
    const RELEASE_SECS: f64 = 0.05;

    fn new(sample_rate: u32) -> Self {
        let rate = f64::from(sample_rate.max(1));
        let release_coeff = (1.0 - (-1.0 / (Self::RELEASE_SECS * rate)).exp()) as f32;
        Self { gain: 1.0, release_coeff }
    }

    fn reset(&mut self) {
        self.gain = 1.0;
    }

    fn process_frame(&mut self, frame: &mut [f32]) {
        let mut peak = 0.0_f32;
        for sample in frame.iter_mut() {
            if !sample.is_finite() {
                *sample = 0.0;
                continue;
            }
            let mag = sample.abs();
            if mag > peak {
                peak = mag;
            }
        }
        let target = if peak > Self::CEILING { Self::CEILING / peak } else { 1.0 };
        if target < self.gain {
            self.gain = target;
        } else if self.gain < 1.0 {
            self.gain += (target - self.gain) * self.release_coeff;
            if (1.0 - self.gain) < 1e-5 && target == 1.0 {
                self.gain = 1.0;
            }
        }
        if self.gain < 1.0 {
            for sample in frame.iter_mut() {
                let scaled = *sample * self.gain;
                *sample = if scaled.is_finite() { scaled.clamp(-Self::CEILING, Self::CEILING) } else { 0.0 };
            }
        }
    }
}

/// Real-time stereo audio source mixed into playback ahead of the master limiter.
///
/// Implementations run on the audio output thread and must not block, lock, or allocate.
pub trait LiveAudioSource: Send {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool);

    /// Timeline-aware stereo block processing; defaults to `process_block`.
    fn process_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool, _position_ms: f64, _speed: f64) {
        self.process_block(left, right, sample_rate, is_playing);
    }

    /// Called on pause, seek, or cycle wrap so live instruments cut ringing tails cleanly.
    fn reset(&mut self) {}
}

#[inline]
pub(crate) fn sanitize_live_sample(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}

pub struct Mixer {
    pub song: Option<Arc<AudioClip>>,
    pub cues: Vec<ScheduledSound>,
    pub playing: bool,
    pub position_ms: f64,
    pub song_gain: f32,
    pub hitsound_gain: f32,
    pub master_gain: f32,
    pub song_peak: f32,
    pub hitsound_peak: f32,
    pub song_offset: f64,
    pub cycle: Option<(f64, f64)>,
    pub speed: f64,
    /// Live Sync micro-rate trim multiplier (`0.98..=1.02`, default `1.0`), kept separate from
    /// nominal `speed` so `CueIndex` and ringing hitsound voices never jump on PLL updates.
    pub sync_rate_ratio: f64,
    /// When true (default), slowed or sped-up song playback keeps its original pitch via the
    /// real-time stretcher. When false, the song reads directly at `speed` (classic pitch shift).
    pub keep_pitch: bool,
    pub limiter_enabled: bool,
    pub(crate) sample_rate: u32,
    voices: Vec<Voice>,
    /// The one Listen clip (Media Preview): a new one replaces it.
    pub(crate) listen: Option<Voice>,
    active_cues: Vec<ActiveCue>,
    cue_index: CueIndex,
    next_cue: usize,
    indexed: bool,
    limiter: MasterLimiter,
    pub(crate) stretcher: SongStretcher,
    pub(crate) live_source: Option<Box<dyn LiveAudioSource>>,
    live_left: Vec<f32>,
    live_right: Vec<f32>,
    pub(crate) keysound_live_source: Option<Box<dyn LiveAudioSource>>,
    keysound_live_left: Vec<f32>,
    keysound_live_right: Vec<f32>,
    pub(crate) fx_graph: Option<Box<MixerFxGraph>>,
    pub(crate) seek_fade_pos: usize,
    seek_fade_frames: usize,
    pub(crate) seek_fade_active: bool,
    pub(crate) cycle_wraps: u64,
}

impl Mixer {
    pub(crate) const LIVE_BLOCK_FRAMES: usize = 512;

    pub fn new(sample_rate: u32) -> Self {
        Self {
            song: None,
            cues: Vec::new(),
            playing: false,
            position_ms: 0.0,
            song_gain: 1.0,
            hitsound_gain: 1.0,
            master_gain: 1.0,
            song_peak: 0.0,
            hitsound_peak: 0.0,
            song_offset: 0.0,
            cycle: None,
            speed: 1.0,
            sync_rate_ratio: 1.0,
            keep_pitch: true,
            limiter_enabled: true,
            sample_rate,
            voices: Vec::with_capacity(32),
            listen: None,
            active_cues: Vec::with_capacity(256),
            cue_index: CueIndex::default(),
            next_cue: 0,
            indexed: false,
            limiter: MasterLimiter::new(sample_rate),
            stretcher: SongStretcher::new(sample_rate),
            live_source: None,
            live_left: vec![0.0; Self::LIVE_BLOCK_FRAMES],
            live_right: vec![0.0; Self::LIVE_BLOCK_FRAMES],
            keysound_live_source: None,
            keysound_live_left: vec![0.0; Self::LIVE_BLOCK_FRAMES],
            keysound_live_right: vec![0.0; Self::LIVE_BLOCK_FRAMES],
            fx_graph: None,
            seek_fade_pos: 0,
            seek_fade_frames: (sample_rate as usize / 200).max(1),
            seek_fade_active: false,
            cycle_wraps: 0,
        }
    }

    /// Replaces the live audio source, returning the previous source so callers
    /// can drop it off the audio thread.
    pub fn set_live_source(&mut self, source: Option<Box<dyn LiveAudioSource>>) -> Option<Box<dyn LiveAudioSource>> {
        std::mem::replace(&mut self.live_source, source)
    }

    /// Replaces the dedicated Keysounds live audio source, returning the previous source for
    /// off-thread drop.
    pub fn set_keysounds_live_source(&mut self, source: Option<Box<dyn LiveAudioSource>>) -> Option<Box<dyn LiveAudioSource>> {
        std::mem::replace(&mut self.keysound_live_source, source)
    }

    /// Replaces the active multi-strip FX graph, returning the previous graph for off-thread drop.
    pub fn set_fx_graph(&mut self, graph: Option<Box<MixerFxGraph>>) -> Option<Box<MixerFxGraph>> {
        std::mem::replace(&mut self.fx_graph, graph)
    }

    pub fn pdc_latency_samples(&self) -> u32 {
        self.fx_graph.as_ref().map_or(0, |graph| graph.total_latency_samples())
    }

    /// Sets the Live Sync micro-rate trim ratio, sanitizing non-finite values to `1.0` and
    /// clamping to [`crate::SYNC_RATE_MIN`]..=[`crate::SYNC_RATE_MAX`].
    pub fn set_sync_rate_ratio(&mut self, ratio: f64) {
        self.sync_rate_ratio = clamp_sync_rate_ratio(ratio);
    }

    /// Effective timeline playback speed combining clamped nominal `speed` and `sync_rate_ratio`.
    #[inline]
    pub fn effective_speed(&self) -> f64 {
        clamp_speed(self.speed) * clamp_sync_rate_ratio(self.sync_rate_ratio)
    }

    pub fn seek(&mut self, ms: f64) {
        self.seek_internal(ms, true);
    }

    pub(crate) fn seek_internal(&mut self, ms: f64, declick_song: bool) {
        self.position_ms = if ms.is_finite() { ms.max(0.0) } else { 0.0 };
        self.indexed = false;
        self.limiter.reset();
        self.stretcher.reset();
        if let Some(source) = self.live_source.as_mut() {
            source.reset();
        }
        if let Some(source) = self.keysound_live_source.as_mut() {
            source.reset();
        }
        if let Some(graph) = self.fx_graph.as_mut() {
            graph.reset();
        }
        if declick_song && self.playing {
            self.seek_fade_pos = 0;
            self.seek_fade_active = true;
        } else {
            self.seek_fade_active = false;
        }
    }

    pub fn audition(&mut self, clip: Arc<AudioClip>, gain: f32) {
        if self.voices.len() < 32 {
            self.voices.push(Voice { clip, frame: 0.0, gain, looping: false });
        }
    }

    /// Immediately silences all ringing one-shot audition voices (e.g. on track mute/solo).
    pub fn stop_auditions(&mut self) {
        self.voices.clear();
    }

    /// Plays `clip` in place of the current Listen clip, or stops Listen with `None`. Lane
    /// auditions keep playing either way.
    pub fn listen(&mut self, clip: Option<Arc<AudioClip>>) {
        self.listen_from(clip, 0.0, false);
    }

    /// Plays `clip` starting at `start_frame` with optional looping, or stops Listen with `None`.
    pub fn listen_from(&mut self, clip: Option<Arc<AudioClip>>, start_frame: f64, looping: bool) {
        self.listen = clip.and_then(|clip| {
            let len = clip.samples.len() / clip.channels.max(1);
            if len == 0 {
                return None;
            }
            let frame = if start_frame.is_finite() { start_frame.clamp(0.0, (len.saturating_sub(1)) as f64) } else { 0.0 };
            Some(Voice { clip, frame, gain: 1.0, looping })
        });
    }

    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        let out_channels = channels.max(1);
        let total_frames = out.len() / out_channels;
        let mut offset_frames = 0usize;
        while offset_frames < total_frames {
            let nominal_speed = clamp_speed(self.speed);
            let effective_speed = self.effective_speed();
            let ms_per_frame = effective_speed * 1000.0 / self.sample_rate.max(1) as f64;
            let sub_frames = self.apply_cycle((total_frames - offset_frames).min(Self::LIVE_BLOCK_FRAMES), ms_per_frame);
            let block = &mut out[offset_frames * out_channels..(offset_frames + sub_frames) * out_channels];
            let block_frames = sub_frames;
            let has_drum_live = if block_frames > 0 {
                if let Some(source) = self.live_source.as_mut() {
                    let left = &mut self.live_left[..block_frames];
                    let right = &mut self.live_right[..block_frames];
                    left.fill(0.0);
                    right.fill(0.0);
                    source.process_timeline_block(left, right, self.sample_rate, self.playing, self.position_ms, effective_speed);
                    true
                } else {
                    false
                }
            } else {
                false
            };
            let has_ks_live = if block_frames > 0 {
                if let Some(source) = self.keysound_live_source.as_mut() {
                    let ks_left = &mut self.keysound_live_left[..block_frames];
                    let ks_right = &mut self.keysound_live_right[..block_frames];
                    ks_left.fill(0.0);
                    ks_right.fill(0.0);
                    source.process_timeline_block(ks_left, ks_right, self.sample_rate, self.playing, self.position_ms, effective_speed);
                    if !has_drum_live {
                        self.live_left[..block_frames].fill(0.0);
                        self.live_right[..block_frames].fill(0.0);
                    }
                    for i in 0..block_frames {
                        self.live_left[i] = sanitize_live_sample(self.live_left[i]) + sanitize_live_sample(ks_left[i]);
                        self.live_right[i] = sanitize_live_sample(self.live_right[i]) + sanitize_live_sample(ks_right[i]);
                    }
                    true
                } else {
                    false
                }
            } else {
                false
            };
            let has_live = has_drum_live || has_ks_live;

            if self.fx_graph.is_some() && block_frames > 0 {
                let block_pos_ms = self.position_ms;
                if let Some(graph) = self.fx_graph.as_mut() {
                    graph.clear_buffers(block_frames);
                }
                for frame_idx in 0..block_frames {
                    if self.playing {
                        if !self.indexed {
                            self.active_cues.clear();
                            self.next_cue = self.cues.partition_point(|cue| cue.at_ms <= self.position_ms);
                            if self.cue_index.leaves == 0 {
                                // Direct mixer users may supply their own cue vector.
                                self.active_cues.extend(
                                    (0..self.next_cue)
                                        .filter(|&i| self.position_ms < cue_end(&self.cues[i], nominal_speed))
                                        .map(|i| active_cue_at(&self.cues, i, self.position_ms, nominal_speed)),
                                );
                            } else {
                                self.cue_index.overlaps(&self.cues, self.next_cue, self.position_ms, nominal_speed, &mut self.active_cues);
                            }
                            self.indexed = true;
                        }
                        while self.next_cue < self.cues.len() && self.cues[self.next_cue].at_ms <= self.position_ms {
                            self.active_cues.push(active_cue_at(&self.cues, self.next_cue, self.position_ms, nominal_speed));
                            self.next_cue += 1;
                        }
                        let position = self.position_ms;
                        let cues = &self.cues;
                        self.active_cues.retain(|active| {
                            let cue = &cues[active.index];
                            still_plays(cue, active, position)
                        });
                    }
                    let render_song = self.playing && self.song_gain > 0.0;
                    let stretched_song_frame = if render_song && self.keep_pitch && ((effective_speed - 1.0).abs() >= 1e-6 || self.stretcher.is_primed()) {
                        self.song.as_ref().map(|song| self.stretcher.next_frame(song, self.position_ms - self.song_offset, effective_speed))
                    } else {
                        None
                    };
                    let song_fade = if self.seek_fade_active {
                        self.seek_fade_pos += 1;
                        let factor = (self.seek_fade_pos as f32 / self.seek_fade_frames as f32).min(1.0);
                        if self.seek_fade_pos >= self.seek_fade_frames {
                            self.seek_fade_active = false;
                        }
                        factor
                    } else {
                        1.0
                    };

                    if let Some(graph) = self.fx_graph.as_mut() {
                        if self.playing {
                            if render_song {
                                if let Some([sl, sr]) = stretched_song_frame {
                                    let g = self.song_gain * song_fade;
                                    graph.add_song_frame(frame_idx, sl * g, sr * g);
                                } else if let Some(song) = &self.song {
                                    let src = (self.position_ms - self.song_offset) * song.sample_rate as f64 / 1000.0;
                                    let g = self.song_gain * song_fade;
                                    graph.add_song_frame(frame_idx, song.sample(src, 0) * g, song.sample(src, 1) * g);
                                }
                            }
                            for active in &self.active_cues {
                                let cue = &self.cues[active.index];
                                if cue.end_ms.is_some_and(|end| self.position_ms >= end) {
                                    continue;
                                }
                                let source = active.source_frame;
                                let [left, right] = cue.shape.sides.map(|side| cue.gain * side);
                                graph.add_strip_frame(cue.strip_id, frame_idx, cue.clip.sample(source, 0) * left, cue.clip.sample(source, 1) * right);
                            }
                        }
                        for voice in self.voices.iter().chain(&self.listen) {
                            graph.add_dry_frame(frame_idx, voice.clip.sample(voice.frame, 0) * voice.gain, voice.clip.sample(voice.frame, 1) * voice.gain);
                        }
                        if has_live {
                            graph.add_dry_frame(frame_idx, sanitize_live_sample(self.live_left[frame_idx]), sanitize_live_sample(self.live_right[frame_idx]));
                        }
                    }

                    let out_rate = self.sample_rate.max(1) as f64;
                    if self.playing {
                        for active in &mut self.active_cues {
                            let cue = &self.cues[active.index];
                            active.source_frame += cue.clip.sample_rate as f64 / out_rate;
                            if cue.end_ms.is_some() {
                                let len = cue.clip.samples.len() / cue.clip.channels.max(1);
                                if len > 0 && active.source_frame >= len as f64 {
                                    active.source_frame %= len as f64;
                                }
                            }
                        }
                    }
                    for voice in self.voices.iter_mut().chain(&mut self.listen) {
                        voice.frame += voice.clip.sample_rate as f64 / out_rate;
                    }
                    self.voices.retain(|v| v.frame < (v.clip.samples.len() / v.clip.channels.max(1)) as f64);
                    if let Some(v) = self.listen.as_mut() {
                        let len = v.clip.samples.len() / v.clip.channels.max(1);
                        if len == 0 {
                            self.listen = None;
                        } else if v.frame >= len as f64 {
                            if v.looping {
                                v.frame %= len as f64;
                            } else {
                                self.listen = None;
                            }
                        }
                    }
                    if self.playing {
                        self.position_ms += ms_per_frame;
                    }
                }

                if let Some(graph) = self.fx_graph.as_mut() {
                    graph.process_block(
                        block_frames,
                        self.playing,
                        block_pos_ms,
                        effective_speed,
                        self.hitsound_gain,
                        &mut self.song_peak,
                        &mut self.hitsound_peak,
                    );
                    let (master_l, master_r) = graph.master_channels();
                    for (frame_idx, frame) in block.chunks_mut(out_channels).enumerate() {
                        let l = master_l[frame_idx] * self.master_gain;
                        let r = master_r[frame_idx] * self.master_gain;
                        for (channel, value) in frame.iter_mut().enumerate() {
                            if out_channels == 1 {
                                *value = 0.5 * (l + r);
                            } else if channel == 0 {
                                *value = l;
                            } else if channel == 1 {
                                *value = r;
                            } else {
                                *value = 0.0;
                            }
                        }
                        if self.limiter_enabled {
                            self.limiter.process_frame(frame);
                        } else {
                            for value in frame.iter_mut() {
                                *value = if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 };
                            }
                        }
                    }
                }
                offset_frames += sub_frames;
                continue;
            }
            for (frame_idx, frame) in block.chunks_mut(out_channels).enumerate() {
                if self.playing {
                    if !self.indexed {
                        self.active_cues.clear();
                        self.next_cue = self.cues.partition_point(|cue| cue.at_ms <= self.position_ms);
                        if self.cue_index.leaves == 0 {
                            // Direct mixer users may supply their own cue vector.
                            self.active_cues.extend(
                                (0..self.next_cue)
                                    .filter(|&i| self.position_ms < cue_end(&self.cues[i], nominal_speed))
                                    .map(|i| active_cue_at(&self.cues, i, self.position_ms, nominal_speed)),
                            );
                        } else {
                            self.cue_index.overlaps(&self.cues, self.next_cue, self.position_ms, nominal_speed, &mut self.active_cues);
                        }
                        self.indexed = true;
                    }
                    while self.next_cue < self.cues.len() && self.cues[self.next_cue].at_ms <= self.position_ms {
                        self.active_cues.push(active_cue_at(&self.cues, self.next_cue, self.position_ms, nominal_speed));
                        self.next_cue += 1;
                    }
                    let position = self.position_ms;
                    let cues = &self.cues;
                    self.active_cues.retain(|active| {
                        let cue = &cues[active.index];
                        still_plays(cue, active, position)
                    });
                }
                let render_song = self.playing && self.song_gain > 0.0;
                let stretched_song_frame = if render_song && self.keep_pitch && ((effective_speed - 1.0).abs() >= 1e-6 || self.stretcher.is_primed()) {
                    self.song.as_ref().map(|song| self.stretcher.next_frame(song, self.position_ms - self.song_offset, effective_speed))
                } else {
                    None
                };
                let song_fade = if self.seek_fade_active {
                    self.seek_fade_pos += 1;
                    let factor = (self.seek_fade_pos as f32 / self.seek_fade_frames as f32).min(1.0);
                    if self.seek_fade_pos >= self.seek_fade_frames {
                        self.seek_fade_active = false;
                    }
                    factor
                } else {
                    1.0
                };
                for (channel, value) in frame.iter_mut().enumerate() {
                    if out_channels > 2 && channel >= 2 {
                        *value = 0.0;
                        continue;
                    }
                    let mut song_mix = 0.0;
                    let mut hs_mix = 0.0;
                    if self.playing {
                        if render_song {
                            if let Some([l, r]) = stretched_song_frame {
                                let sample = if out_channels == 1 {
                                    (l + r) * 0.5
                                } else if channel == 0 {
                                    l
                                } else {
                                    r
                                };
                                song_mix += sample * self.song_gain * song_fade;
                            } else if let Some(song) = &self.song {
                                song_mix +=
                                    song.sample((self.position_ms - self.song_offset) * song.sample_rate as f64 / 1000.0, channel) * self.song_gain * song_fade;
                            }
                        }
                        // Triggered cues advance at exact 1.0x native sample rate (never bent by Live Sync rate trim).
                        for active in &self.active_cues {
                            let cue = &self.cues[active.index];
                            if cue.end_ms.is_some_and(|end| self.position_ms >= end) {
                                continue;
                            }
                            let [left, right] = cue.shape.sides;
                            let side = if out_channels == 1 { (left + right) * 0.5 } else { cue.shape.sides[channel] };
                            hs_mix += cue.clip.sample(active.source_frame, channel) * cue.gain * side * self.hitsound_gain;
                        }
                    }
                    for voice in self.voices.iter().chain(&self.listen) {
                        hs_mix += voice.clip.sample(voice.frame, channel) * voice.gain * self.hitsound_gain;
                    }
                    if has_live && frame_idx < block_frames {
                        let live_l = sanitize_live_sample(self.live_left[frame_idx]);
                        let live_r = sanitize_live_sample(self.live_right[frame_idx]);
                        let live_sample = if out_channels == 1 {
                            (live_l + live_r) * 0.5
                        } else if channel == 0 {
                            live_l
                        } else {
                            live_r
                        };
                        hs_mix += live_sample * self.hitsound_gain;
                    }
                    self.song_peak = self.song_peak.max(song_mix.abs());
                    self.hitsound_peak = self.hitsound_peak.max(hs_mix.abs());
                    let mix = song_mix + hs_mix;
                    *value = mix * self.master_gain;
                }
                if self.limiter_enabled {
                    self.limiter.process_frame(frame);
                } else {
                    for value in frame.iter_mut() {
                        *value = if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 };
                    }
                }
                let out_rate = self.sample_rate.max(1) as f64;
                if self.playing {
                    for active in &mut self.active_cues {
                        let cue = &self.cues[active.index];
                        active.source_frame += cue.clip.sample_rate as f64 / out_rate;
                        if cue.end_ms.is_some() {
                            let len = cue.clip.samples.len() / cue.clip.channels.max(1);
                            if len > 0 && active.source_frame >= len as f64 {
                                active.source_frame %= len as f64;
                            }
                        }
                    }
                }
                for voice in self.voices.iter_mut().chain(&mut self.listen) {
                    voice.frame += voice.clip.sample_rate as f64 / out_rate;
                }
                self.voices.retain(|v| v.frame < (v.clip.samples.len() / v.clip.channels.max(1)) as f64);
                if let Some(v) = self.listen.as_mut() {
                    let len = v.clip.samples.len() / v.clip.channels.max(1);
                    if len == 0 {
                        self.listen = None;
                    } else if v.frame >= len as f64 {
                        if v.looping {
                            v.frame %= len as f64;
                        } else {
                            self.listen = None;
                        }
                    }
                }
                if self.playing {
                    self.position_ms += ms_per_frame;
                }
            }
            offset_frames += sub_frames;
        }
    }
}

pub(crate) struct Schedule {
    song: Option<Arc<AudioClip>>,
    cues: Vec<ScheduledSound>,
    active: Vec<ActiveCue>,
    index: CueIndex,
    speed: f64,
}

impl Schedule {
    pub(crate) fn prepare(song: Option<Arc<AudioClip>>, mut cues: Vec<ScheduledSound>, speed: f64) -> Self {
        let speed = clamp_speed(speed);
        cues.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
        let active = Vec::with_capacity(cues.len());
        let index = CueIndex::build(&cues, speed);
        Self { song, cues, active, index, speed }
    }

    pub(crate) fn swap_into(mut self, mixer: &mut Mixer) -> Self {
        let song_changed = match (&self.song, &mixer.song) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, None) => false,
            _ => true,
        };
        let speed_changed = (self.speed - mixer.speed).abs() > 1e-6;
        std::mem::swap(&mut self.song, &mut mixer.song);
        std::mem::swap(&mut self.cues, &mut mixer.cues);
        std::mem::swap(&mut self.active, &mut mixer.active_cues);
        std::mem::swap(&mut self.index, &mut mixer.cue_index);
        std::mem::swap(&mut self.speed, &mut mixer.speed);
        mixer.indexed = false;
        if song_changed || speed_changed {
            mixer.stretcher.reset();
        }
        self
    }
}

fn cue_end(cue: &ScheduledSound, speed: f64) -> f64 {
    let whole = cue.at_ms + cue.clip.duration_ms() * speed;
    cue.end_ms.unwrap_or(cue.shape.cut_ms.map_or(whole, |cut| cut.min(whole)))
}

fn still_plays(cue: &ScheduledSound, active: &ActiveCue, position: f64) -> bool {
    match cue.end_ms {
        Some(end) => position < end,
        None => active.source_frame < (cue.clip.samples.len() / cue.clip.channels.max(1)) as f64 && cue.shape.cut_ms.is_none_or(|cut| position < cut),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx_graph::{AudioEffectProcessor, FxInsertSpec, FxStripSpec, STRIP_DRY, STRIP_HITSOUNDS, STRIP_MASTER, STRIP_SONG};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    fn clip(value: f32, frames: usize) -> Arc<AudioClip> {
        Arc::new(AudioClip { samples: vec![value; frames * 2], channels: 2, sample_rate: 1000 })
    }

    fn render(mixer: &mut Mixer, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        mixer.render(&mut out, 2);
        out
    }

    #[test]
    fn prepared_overlap_index_matches_scan_across_blocks_and_long_tails() {
        let clip = Arc::new(AudioClip { samples: vec![0.1; 4], channels: 1, sample_rate: 1000 });
        let cues: Vec<_> = (0..500)
            .map(|i| ScheduledSound {
                at_ms: i as f64,
                end_ms: (i % 69 == 0).then_some(i as f64 + 92.0),
                clip: clip.clone(),
                gain: 1.0,
                strip_id: 0,
                shape: Default::default(),
            })
            .collect();
        let index = CueIndex::build(&cues, 0.75);
        for time in (0..550).map(|i| i as f64 + 0.5) {
            let limit = cues.partition_point(|cue| cue.at_ms <= time);
            let expected: Vec<_> = (0..limit).filter(|&i| cue_end(&cues[i], 0.75) > time).collect();
            let mut found = Vec::new();
            index.overlaps(&cues, limit, time, 0.75, &mut found);
            let found_indices: Vec<usize> = found.iter().map(|c| c.index).collect();
            assert_eq!(found_indices, expected, "seek to {time}");
        }
    }

    #[test]
    #[ignore = "explicit offline callback timing measurement"]
    fn dense_late_loop() {
        let clip = Arc::new(AudioClip { samples: vec![0.1; 48], channels: 1, sample_rate: 48_000 });
        let mut mixer = Mixer::new(48_000);
        mixer.cues = (0..100_000)
            .map(|i| ScheduledSound { at_ms: i as f64, end_ms: None, clip: clip.clone(), gain: 1.0, strip_id: 0, shape: Default::default() })
            .collect();
        let cues = std::mem::take(&mut mixer.cues);
        let mut replacement = Schedule::prepare(None, cues.clone(), 1.0);
        Schedule::prepare(None, cues, 1.0).swap_into(&mut mixer);
        mixer.cycle = Some((99_990.0, 99_991.0));
        mixer.playing = true;
        let mut buffer = [0.0; 128];
        let mut times = Vec::new();
        for _ in 0..200 {
            mixer.seek(99_990.0);
            let start = std::time::Instant::now();
            mixer.render(&mut buffer, 2);
            times.push(start.elapsed());
            assert!(buffer[0] > 0.0);
        }
        times.sort();
        eprintln!("100k cues, 64 frames at 48 kHz, 200 callbacks: median {:?}, max {:?}", times[100], times[199]);
        times.clear();
        for _ in 0..200 {
            let slot = OnceLock::new();
            mixer.seek(99_990.0);
            let start = std::time::Instant::now();
            let _ = slot.set(replacement.swap_into(&mut mixer));
            mixer.render(&mut buffer, 2);
            times.push(start.elapsed());
            replacement = slot.into_inner().unwrap();
        }
        times.sort();
        eprintln!("Same callback with a prepared schedule replacement: median {:?}, max {:?}", times[100], times[199]);
    }

    #[test]
    fn listen_replaces_and_stops_its_one_clip_and_leaves_auditions_alone() {
        let mut mixer = Mixer::new(1000);
        mixer.listen(Some(clip(0.25, 10)));
        assert_eq!(render(&mut mixer, 2), [0.25; 4]);
        // A second Listen replaces the first instead of mixing with it.
        mixer.listen(Some(clip(0.5, 10)));
        assert_eq!(render(&mut mixer, 1), [0.5; 2]);
        mixer.audition(clip(0.125, 10), 1.0);
        assert_eq!(render(&mut mixer, 1), [0.625; 2]);
        mixer.listen(None);
        assert_eq!(render(&mut mixer, 1), [0.125; 2]);
        // A clip that runs out ends on its own.
        mixer.listen(Some(clip(0.25, 2)));
        render(&mut mixer, 3);
        assert!(mixer.listen.is_none());
    }

    #[test]
    fn master_limiter_is_transparent_below_ceiling_and_prevents_overload_clipping() {
        let mut mixer = Mixer::new(1000);
        mixer.playing = true;
        // Below ceiling (0.5): output is bit-exact.
        mixer.song = Some(Arc::new(AudioClip { samples: vec![0.5; 20], channels: 2, sample_rate: 1000 }));
        let mut quiet = vec![0.0; 8];
        mixer.render(&mut quiet, 2);
        assert_eq!(quiet, vec![0.5; 8]);

        // Overload: stereo song (L=0.86, R=0.43) + click (L=0.50, R=0.25) -> L=1.36, R=0.68.
        let mut mixer = Mixer::new(1000);
        mixer.playing = true;
        mixer.song = Some(Arc::new(AudioClip { samples: [0.86_f32, 0.43].repeat(300), channels: 2, sample_rate: 1000 }));
        mixer.cues = vec![ScheduledSound {
            at_ms: 0.0,
            end_ms: None,
            clip: Arc::new(AudioClip { samples: [0.50_f32, 0.25].repeat(2), channels: 2, sample_rate: 1000 }),
            gain: 1.0,
            strip_id: 0,
            shape: Default::default(),
        }];
        let mut out = vec![0.0; 600];
        mixer.render(&mut out, 2);
        // Peak frame is limited to the 0.98 ceiling and keeps the exact 2:1 stereo ratio.
        assert!((out[0] - MasterLimiter::CEILING).abs() < 1e-5, "got {}", out[0]);
        assert!((out[1] - MasterLimiter::CEILING * 0.5).abs() < 1e-5, "got {}", out[1]);
        assert!(out.iter().all(|s| s.abs() <= MasterLimiter::CEILING + 1e-5));
        // After the 2 ms click ends and ~250 ms of release passes, gain returns to unity (0.86).
        let tail_l = out[out.len() - 2];
        assert!((tail_l - 0.86).abs() < 0.01, "expected release back to 0.86, got {tail_l}");

        // Seek resets gain reduction immediately.
        let mut seek_mixer = Mixer::new(1000);
        seek_mixer.playing = true;
        seek_mixer.song = Some(Arc::new(AudioClip { samples: vec![1.5; 40], channels: 2, sample_rate: 1000 }));
        let mut hot = vec![0.0; 4];
        seek_mixer.render(&mut hot, 2);
        assert!(seek_mixer.limiter.gain < 0.7);
        seek_mixer.seek(0.0);
        assert_eq!(seek_mixer.limiter.gain, 1.0);
    }

    #[test]
    fn default_song_and_hitsounds_never_clip_red_through_master_limiter() {
        const MIXER_RED_CLIP_THRESHOLD: f32 = 0.98;
        let mut mixer = Mixer::new(48_000);
        mixer.playing = true;
        mixer.song_gain = 0.7;
        mixer.hitsound_gain = 1.0;
        mixer.master_gain = 1.0;
        mixer.song = Some(Arc::new(AudioClip { samples: [0.98_f32, -0.98].repeat(128), channels: 2, sample_rate: 48_000 }));
        mixer.cues = vec![ScheduledSound {
            at_ms: 0.0,
            end_ms: None,
            clip: Arc::new(AudioClip { samples: [0.95_f32, -0.95].repeat(64), channels: 2, sample_rate: 48_000 }),
            gain: 1.0,
            strip_id: 0,
            shape: Default::default(),
        }];
        let mut out = vec![0.0_f32; 256];
        mixer.render(&mut out, 2);
        let peak = out.iter().fold(0.0_f32, |acc, &s| acc.max(s.abs()));
        assert!(peak.is_finite() && peak > 0.5, "expected audible output, got {peak}");
        assert!(peak <= MASTER_LIMITER_CEILING + 1e-6, "peak {peak} exceeded MASTER_LIMITER_CEILING ({MASTER_LIMITER_CEILING})");
        assert!(peak < MIXER_RED_CLIP_THRESHOLD, "default song + hitsounds must stay below red-clip threshold {MIXER_RED_CLIP_THRESHOLD}, got {peak}");
    }

    #[test]
    fn master_limiter_sanitizes_inf_and_nan_without_nan_output() {
        let mut limiter = MasterLimiter::new(48_000);
        let mut frame = [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 0.5];
        limiter.process_frame(&mut frame);
        assert!(frame.iter().all(|s| s.is_finite()), "limiter output must stay finite: {frame:?}");
        assert_eq!(frame[0], 0.0);
        assert_eq!(frame[1], 0.0);
        assert_eq!(frame[2], 0.0);
        assert!((frame[3] - 0.5).abs() < 1e-6);
    }

    struct ConstantLiveSource {
        left_value: f32,
        right_value: f32,
        last_sample_rate: Arc<AtomicU32>,
        last_playing: Arc<AtomicBool>,
    }

    impl LiveAudioSource for ConstantLiveSource {
        fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool) {
            self.last_sample_rate.store(sample_rate, Ordering::Relaxed);
            self.last_playing.store(is_playing, Ordering::Relaxed);
            left.fill(self.left_value);
            right.fill(self.right_value);
        }
    }

    #[test]
    fn mock_live_source_mixes_cleanly_through_master_limiter() {
        let rate_seen = Arc::new(AtomicU32::new(0));
        let playing_seen = Arc::new(AtomicBool::new(false));

        // 1. Quiet live source passes through transparently when below ceiling.
        let mut mixer = Mixer::new(48_000);
        mixer.playing = false;
        mixer.set_live_source(Some(Box::new(ConstantLiveSource {
            left_value: 0.25,
            right_value: -0.125,
            last_sample_rate: rate_seen.clone(),
            last_playing: playing_seen.clone(),
        })));
        let mut quiet = vec![0.0_f32; 8];
        mixer.render(&mut quiet, 2);
        assert_eq!(rate_seen.load(Ordering::Relaxed), 48_000);
        assert!(!playing_seen.load(Ordering::Relaxed));
        for &frame in quiet.as_chunks::<2>().0 {
            assert_eq!(frame, [0.25, -0.125]);
        }

        // 2. Live source + song overload is caught by MasterLimiter, preserving 2:1 stereo ratio.
        let mut mixer = Mixer::new(1000);
        mixer.playing = true;
        mixer.song = Some(Arc::new(AudioClip { samples: [0.60_f32, 0.30].repeat(64), channels: 2, sample_rate: 1000 }));
        mixer.set_live_source(Some(Box::new(ConstantLiveSource {
            left_value: 0.90,
            right_value: 0.45,
            last_sample_rate: rate_seen.clone(),
            last_playing: playing_seen.clone(),
        })));
        let mut out = vec![0.0_f32; 64];
        mixer.render(&mut out, 2);
        assert!(playing_seen.load(Ordering::Relaxed));
        assert!((out[0] - MasterLimiter::CEILING).abs() < 1e-5, "expected left limited to ceiling, got {}", out[0]);
        assert!((out[1] - MasterLimiter::CEILING * 0.5).abs() < 1e-5, "expected right to preserve 2:1 ratio, got {}", out[1]);
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= MasterLimiter::CEILING + 1e-5));

        // 3. Non-finite samples from a live source are sanitized and do not poison output.
        let mut mixer = Mixer::new(48_000);
        mixer.set_live_source(Some(Box::new(ConstantLiveSource {
            left_value: f32::NAN,
            right_value: f32::INFINITY,
            last_sample_rate: rate_seen,
            last_playing: playing_seen,
        })));
        let mut sanitized = vec![0.0_f32; 8];
        mixer.render(&mut sanitized, 2);
        assert_eq!(sanitized, vec![0.0_f32; 8]);
    }

    #[test]
    fn drum_and_keysounds_live_sources_sum_sanitize_and_reset_together() {
        let rate_a = Arc::new(AtomicU32::new(0));
        let play_a = Arc::new(AtomicBool::new(false));
        let rate_b = Arc::new(AtomicU32::new(0));
        let play_b = Arc::new(AtomicBool::new(false));
        let resets_a = Arc::new(AtomicU32::new(0));
        let resets_b = Arc::new(AtomicU32::new(0));

        struct ResetCountSource {
            l: f32,
            r: f32,
            resets: Arc<AtomicU32>,
        }
        impl LiveAudioSource for ResetCountSource {
            fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _sample_rate: u32, _is_playing: bool) {
                left.fill(self.l);
                right.fill(self.r);
            }
            fn reset(&mut self) {
                self.resets.fetch_add(1, Ordering::Relaxed);
            }
        }

        let mut mixer = Mixer::new(48_000);
        mixer.limiter_enabled = false;
        mixer.set_live_source(Some(Box::new(ResetCountSource { l: 0.2, r: -0.1, resets: resets_a.clone() })));
        mixer.set_keysounds_live_source(Some(Box::new(ResetCountSource { l: 0.3, r: 0.25, resets: resets_b.clone() })));

        let mut out = vec![0.0_f32; 8];
        mixer.render(&mut out, 2);
        for &frame in out.as_chunks::<2>().0 {
            assert!((frame[0] - 0.5).abs() < 1e-6);
            assert!((frame[1] - 0.15).abs() < 1e-6);
        }

        mixer.seek(500.0);
        assert_eq!(resets_a.load(Ordering::Relaxed), 1);
        assert_eq!(resets_b.load(Ordering::Relaxed), 1);

        // Non-finite samples in keysound source sanitize to 0.0 without poisoning drum source.
        mixer.set_live_source(Some(Box::new(ConstantLiveSource { left_value: 0.25, right_value: 0.125, last_sample_rate: rate_a, last_playing: play_a })));
        mixer.set_keysounds_live_source(Some(Box::new(ConstantLiveSource {
            left_value: f32::NAN,
            right_value: f32::NEG_INFINITY,
            last_sample_rate: rate_b,
            last_playing: play_b,
        })));
        mixer.render(&mut out, 2);
        for &frame in out.as_chunks::<2>().0 {
            assert!((frame[0] - 0.25).abs() < 1e-6);
            assert!((frame[1] - 0.125).abs() < 1e-6);
        }
    }

    #[test]
    fn mixer_cycle_wrap_splits_live_block_and_resets_once() {
        struct WrapRecorder {
            resets: usize,
            was_reset: bool,
            calls: Vec<(usize, f64, bool)>,
        }
        impl LiveAudioSource for WrapRecorder {
            fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _sample_rate: u32, _is_playing: bool) {
                left.fill(0.0);
                right.fill(0.0);
            }
            fn process_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], _sample_rate: u32, _is_playing: bool, position_ms: f64, _speed: f64) {
                let post_reset = self.was_reset;
                self.was_reset = false;
                self.calls.push((left.len(), position_ms, post_reset));
                if post_reset {
                    // Simulate re-trigger at cycle.left sounding immediately in sub-block 2.
                    left.fill(0.5);
                    right.fill(0.5);
                } else {
                    left.fill(0.1);
                    right.fill(0.1);
                }
            }
            fn reset(&mut self) {
                self.resets += 1;
                self.was_reset = true;
            }
        }

        let rate = 48_000u32;
        let ms_per_frame = 1000.0 / f64::from(rate);
        let cycle_left = 100.0;
        let cycle_right = 500.0;
        let mut mixer = Mixer::new(rate);
        mixer.playing = true;
        mixer.limiter_enabled = false;
        mixer.cycle = Some((cycle_left, cycle_right));
        mixer.seek(cycle_right - 64.0 * ms_per_frame);
        let calls_box = Box::new(WrapRecorder { resets: 0, was_reset: false, calls: Vec::new() });
        mixer.set_live_source(Some(calls_box));

        let mut out = vec![0.0_f32; 256 * 2];
        mixer.render(&mut out, 2);

        // Pre-wrap (frames 0..64) has 0.1; post-wrap (frames 64..256) has re-triggered 0.5 at cycle.left.
        assert!((out[0] - 0.1).abs() < 1e-6);
        assert!((out[63 * 2] - 0.1).abs() < 1e-6);
        assert!((out[64 * 2] - 0.5).abs() < 1e-6);
        assert!((out[255 * 2] - 0.5).abs() < 1e-6);
        assert_eq!(mixer.cycle_wraps, 1);

        // Retrieve source via set_live_source(None)? Box<dyn LiveAudioSource> can't downcast directly,
        // so also inspect cycle_wraps == 1 and position_ms == cycle_left + 192 * ms_per_frame.
        let expected_pos = cycle_left + 192.0 * ms_per_frame;
        assert!((mixer.position_ms - expected_pos).abs() < 1e-6, "expected {}, got {}", expected_pos, mixer.position_ms);
    }

    #[test]
    fn mixer_render_clamps_out_of_range_and_nan_speed() {
        struct UnityFx;
        impl AudioEffectProcessor for UnityFx {
            fn process_block(
                &mut self,
                _left: &mut [f32],
                _right: &mut [f32],
                _sample_rate: u32,
                _is_playing: bool,
                _position_ms: f64,
                _speed: f64,
                _bypassed: bool,
            ) {
            }
        }

        let sr = 48_000u32;
        let frames = 480usize; // 10.0 ms at 48 kHz
        let mut out = vec![0.0_f32; frames * 2];

        // Direct path: out-of-range high speed clamps to 2.0x; NaN falls back to 1.0x.
        let mut direct = Mixer::new(sr);
        direct.playing = true;
        direct.speed = 4.0;
        direct.render(&mut out, 2);
        assert!((direct.position_ms - 20.0).abs() < 1e-6, "expected clamped 2.0x advance (20.0 ms), got {}", direct.position_ms);

        direct.seek(0.0);
        direct.speed = f64::NAN;
        out.fill(0.0);
        direct.render(&mut out, 2);
        assert!((direct.position_ms - 10.0).abs() < 1e-6, "expected NaN fallback 1.0x advance (10.0 ms), got {}", direct.position_ms);
        assert!(out.iter().all(|s| s.is_finite()));

        // MixerFxGraph path: identical clamped position advance and finite output.
        let graph = MixerFxGraph::new(
            sr,
            vec![
                FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
                FxStripSpec { id: STRIP_SONG, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_MASTER, inserts: vec![FxInsertSpec::new(Box::new(UnityFx))], outputs: vec![] },
            ],
        )
        .unwrap();
        let mut fx_mixer = Mixer::new(sr);
        fx_mixer.set_fx_graph(Some(Box::new(graph)));
        fx_mixer.playing = true;
        fx_mixer.speed = 4.0;
        out.fill(0.0);
        fx_mixer.render(&mut out, 2);
        assert!((fx_mixer.position_ms - 20.0).abs() < 1e-6, "expected FX clamped 2.0x advance (20.0 ms), got {}", fx_mixer.position_ms);

        fx_mixer.seek(0.0);
        fx_mixer.speed = f64::NAN;
        out.fill(0.0);
        fx_mixer.render(&mut out, 2);
        assert!((fx_mixer.position_ms - 10.0).abs() < 1e-6, "expected FX NaN fallback 1.0x advance (10.0 ms), got {}", fx_mixer.position_ms);
        assert!(out.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn listen_from_supports_start_frame_and_looping_in_direct_and_fx_paths() {
        let sr = 48_000u32;
        let clip = Arc::new(AudioClip { samples: vec![0.1, 0.2, 0.3, 0.4], channels: 1, sample_rate: sr });

        // Direct path: start at frame 2, looping across 6 output frames -> [0.3, 0.4, 0.1, 0.2, 0.3, 0.4].
        let mut direct = Mixer::new(sr);
        direct.limiter_enabled = false;
        direct.listen_from(Some(clip.clone()), 2.0, true);
        let mut out = vec![0.0_f32; 6];
        direct.render(&mut out, 1);
        let expected = [0.3, 0.4, 0.1, 0.2, 0.3, 0.4];
        for (i, (&got, &exp)) in out.iter().zip(expected.iter()).enumerate() {
            assert!((got - exp).abs() < 1e-5, "direct frame {i}: got {got}, expected {exp}");
        }
        assert!(direct.listen.is_some(), "looping listen voice should remain active");

        // Non-looping ends cleanly after remaining frames.
        direct.listen_from(Some(clip.clone()), 2.0, false);
        let mut one_shot = vec![0.0_f32; 4];
        direct.render(&mut one_shot, 1);
        assert!((one_shot[0] - 0.3).abs() < 1e-5);
        assert!((one_shot[1] - 0.4).abs() < 1e-5);
        assert!(one_shot[2].abs() < 1e-5);
        assert!(direct.listen.is_none(), "non-looping listen voice should clear at end");

        // FX-graph path: same start-frame + looping behavior.
        let graph = MixerFxGraph::new(
            sr,
            vec![
                FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
                FxStripSpec { id: STRIP_SONG, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
            ],
        )
        .unwrap();
        let mut fx_mixer = Mixer::new(sr);
        fx_mixer.limiter_enabled = false;
        fx_mixer.set_fx_graph(Some(Box::new(graph)));
        fx_mixer.listen_from(Some(clip), 2.0, true);
        let mut fx_out = vec![0.0_f32; 6];
        fx_mixer.render(&mut fx_out, 1);
        for (i, (&got, &exp)) in fx_out.iter().zip(expected.iter()).enumerate() {
            assert!((got - exp).abs() < 1e-5, "fx frame {i}: got {got}, expected {exp}");
        }
        assert!(fx_mixer.listen.is_some(), "fx looping listen voice should remain active");
    }

    #[test]
    fn sync_rate_ratio_preserves_nominal_cue_playback_and_forwards_effective_speed_to_live_sources() {
        use std::sync::atomic::AtomicU64;

        struct SpeedCapture {
            last_speed_bits: Arc<AtomicU64>,
        }
        impl LiveAudioSource for SpeedCapture {
            fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _rate: u32, _playing: bool) {
                left.fill(0.0);
                right.fill(0.0);
            }
            fn process_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], _rate: u32, _playing: bool, _pos_ms: f64, speed: f64) {
                self.last_speed_bits.store(speed.to_bits(), Ordering::Relaxed);
                left.fill(0.0);
                right.fill(0.0);
            }
        }

        let rate = 1000u32; // 1 frame == 1 ms at 1.0x
        let ramp: Vec<f32> = (0..100).map(|i| i as f32 * 0.005).collect();
        let cue_clip = Arc::new(AudioClip { samples: ramp, channels: 1, sample_rate: rate });

        let drum_speed = Arc::new(AtomicU64::new(0));
        let ks_speed = Arc::new(AtomicU64::new(0));
        let mut mixer = Mixer::new(rate);
        mixer.limiter_enabled = false;
        mixer.playing = true;
        mixer.song_gain = 0.0;
        mixer.set_live_source(Some(Box::new(SpeedCapture { last_speed_bits: Arc::clone(&drum_speed) })));
        mixer.set_keysounds_live_source(Some(Box::new(SpeedCapture { last_speed_bits: Arc::clone(&ks_speed) })));
        Schedule::prepare(None, vec![ScheduledSound { at_ms: 0.0, end_ms: None, clip: cue_clip, gain: 1.0, strip_id: 0, shape: Default::default() }], 1.5)
            .swap_into(&mut mixer);

        // Render 10 frames at nominal 1.5x (position advances 15.0 ms -> cue source frame = 15.0 / 1.5 = 10.0).
        let mut first = vec![0.0_f32; 10 * 2];
        mixer.render(&mut first, 2);
        assert!((mixer.position_ms - 15.0).abs() < 1e-6);
        assert!((f64::from_bits(drum_speed.load(Ordering::Relaxed)) - 1.5).abs() < 1e-9);
        assert!((f64::from_bits(ks_speed.load(Ordering::Relaxed)) - 1.5).abs() < 1e-9);

        // Apply +2% sync trim: live sources receive 1.53x, while the ringing cue still reads
        // elapsed / nominal_speed (15.0 / 1.5 = frame 10 -> 0.05) with zero backward/forward jump.
        mixer.set_sync_rate_ratio(1.02);
        let mut next = vec![0.0_f32; 10 * 2];
        mixer.render(&mut next, 2);
        assert!((f64::from_bits(drum_speed.load(Ordering::Relaxed)) - 1.53).abs() < 1e-9);
        assert!((f64::from_bits(ks_speed.load(Ordering::Relaxed)) - 1.53).abs() < 1e-9);
        assert!((next[0] - 0.05).abs() < 1e-5, "ringing cue must not jump when sync_rate_ratio changes, got {}", next[0]);
        assert!((mixer.position_ms - 30.3).abs() < 1e-6, "position must advance by 10 * 1.53 = 15.3 ms, got {}", mixer.position_ms);

        // FX graph path also skips stretcher when song_gain == 0.0.
        let graph = MixerFxGraph::new(
            48_000,
            vec![
                FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
                FxStripSpec { id: STRIP_SONG, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
            ],
        )
        .unwrap();
        let mut fx_muted = Mixer::new(48_000);
        fx_muted.set_fx_graph(Some(Box::new(graph)));
        fx_muted.song = Some(clip(0.5, 4800));
        fx_muted.speed = 1.5;
        fx_muted.keep_pitch = true;
        fx_muted.song_gain = 0.0;
        fx_muted.playing = true;
        fx_muted.set_sync_rate_ratio(1.02);
        let mut fx_out = vec![0.0_f32; 512 * 2];
        fx_muted.render(&mut fx_out, 2);
        assert_eq!(fx_muted.stretcher.prime_count(), 0, "FX graph path must skip stretcher when song_gain == 0.0");
    }
}
