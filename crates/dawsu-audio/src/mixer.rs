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
    /// Exclusive source frame of an authored one-shot release, before resampling.
    pub choke_frames: Option<usize>,
}

impl Default for Shape {
    fn default() -> Self {
        Self { sides: [1.0, 1.0], cut_ms: None, choke_frames: None }
    }
}

#[derive(Clone, Copy)]
struct ActiveCue {
    index: usize,
    source_frame: f64,
}

fn active_cue_at(cues: &[ScheduledSound], index: usize, position_ms: f64, cue_scale: f64) -> ActiveCue {
    let cue = &cues[index];
    let elapsed = (position_ms - cue.at_ms).max(0.0);
    let mut source_frame = (elapsed / cue_scale) * cue.clip.sample_rate as f64 / 1000.0;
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

/// What the song does in one output frame.
struct SongFrame {
    render_song: bool,
    /// The song at its original pitch. `None` reads the clip directly.
    stretched_song_frame: Option<[f32; 2]>,
    /// Ramps from 0 to 1 after a jump.
    song_fade: f32,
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
    match_sample_speed: bool,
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
    pub(crate) observer: crate::limiter_history::Observer,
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
    pub(crate) fn arm_limiter(&mut self, id: u64) {
        let valid = self.playing
            && self.limiter_enabled
            && self.voices.is_empty()
            && self.listen.is_none()
            && self.cycle.is_some_and(|(l, r)| l < r && l.is_finite() && r.is_finite());
        self.observer.arm(id, self.cycle_wraps, valid);
        if valid && let Some((l, r)) = self.cycle {
            self.observer.set_range(l, r);
        }
        if self.cycle.is_some_and(|(l, _)| (l - self.position_ms).abs() >= 0.0001) {
            self.observer.wait_for_left();
        }
    }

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
            match_sample_speed: false,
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
            observer: crate::limiter_history::Observer::new(sample_rate),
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

    /// Plays `clip` in place of the current Listen clip, starting at `start_frame` with optional
    /// looping, or stops Listen with `None`. Lane auditions keep playing either way.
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
            let cue_scale = cue_time_scale(clamp_speed(self.speed), self.match_sample_speed);
            let effective_speed = self.effective_speed();
            let sample_speed = if self.match_sample_speed { effective_speed } else { 1.0 };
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
                    let SongFrame { render_song, stretched_song_frame, song_fade } = self.begin_frame(cue_scale, effective_speed);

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
                                graph.add_strip_frame(cue.strip_id, frame_idx, cue.sample(source, 0) * left, cue.sample(source, 1) * right);
                            }
                        }
                        for voice in self.voices.iter().chain(&self.listen) {
                            graph.add_dry_frame(frame_idx, voice.clip.sample(voice.frame, 0) * voice.gain, voice.clip.sample(voice.frame, 1) * voice.gain);
                        }
                        if has_live {
                            graph.add_dry_frame(frame_idx, sanitize_live_sample(self.live_left[frame_idx]), sanitize_live_sample(self.live_right[frame_idx]));
                        }
                    }

                    self.end_frame(ms_per_frame, sample_speed);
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
                            self.observer.observe(block_pos_ms + frame_idx as f64 * ms_per_frame, self.limiter.gain);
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
                let song_frame = self.begin_frame(cue_scale, effective_speed);
                for (channel, value) in frame.iter_mut().enumerate() {
                    if channel >= 2 {
                        *value = 0.0;
                        continue;
                    }
                    let [song_mix, hs_mix] = if out_channels == 1 {
                        let left = self.mix_side(0, frame_idx, has_live, &song_frame);
                        let right = self.mix_side(1, frame_idx, has_live, &song_frame);
                        [(left[0] + right[0]) * 0.5, (left[1] + right[1]) * 0.5]
                    } else {
                        self.mix_side(channel, frame_idx, has_live, &song_frame)
                    };
                    self.song_peak = self.song_peak.max(song_mix.abs());
                    self.hitsound_peak = self.hitsound_peak.max(hs_mix.abs());
                    let mix = song_mix + hs_mix;
                    *value = mix * self.master_gain;
                }
                if self.limiter_enabled {
                    self.limiter.process_frame(frame);
                    self.observer.observe(self.position_ms, self.limiter.gain);
                } else {
                    for value in frame.iter_mut() {
                        *value = if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 };
                    }
                }
                self.end_frame(ms_per_frame, sample_speed);
            }
            offset_frames += sub_frames;
        }
    }

    /// The song and the hits of one side (0 is left, 1 is right) in this frame.
    #[inline]
    fn mix_side(&self, side: usize, frame_idx: usize, has_live: bool, song_frame: &SongFrame) -> [f32; 2] {
        let mut song_mix = 0.0;
        let mut hs_mix = 0.0;
        if self.playing {
            if song_frame.render_song {
                if let Some(stretched) = song_frame.stretched_song_frame {
                    song_mix += stretched[side] * self.song_gain * song_frame.song_fade;
                } else if let Some(song) = &self.song {
                    let at = (self.position_ms - self.song_offset) * song.sample_rate as f64 / 1000.0;
                    song_mix += song.sample(at, side) * self.song_gain * song_frame.song_fade;
                }
            }
            for active in &self.active_cues {
                let cue = &self.cues[active.index];
                if cue.end_ms.is_some_and(|end| self.position_ms >= end) {
                    continue;
                }
                hs_mix += cue.sample(active.source_frame, side) * cue.gain * cue.shape.sides[side] * self.hitsound_gain;
            }
        }
        for voice in self.voices.iter().chain(&self.listen) {
            hs_mix += voice.clip.sample(voice.frame, side) * voice.gain * self.hitsound_gain;
        }
        if has_live {
            let live = if side == 0 { self.live_left[frame_idx] } else { self.live_right[frame_idx] };
            hs_mix += sanitize_live_sample(live) * self.hitsound_gain;
        }
        [song_mix, hs_mix]
    }

    /// Brings the running sounds up to the position of this frame and picks what the song plays in it.
    #[inline]
    fn begin_frame(&mut self, cue_scale: f64, effective_speed: f64) -> SongFrame {
        if self.playing {
            if !self.indexed {
                self.active_cues.clear();
                self.next_cue = self.cues.partition_point(|cue| cue.at_ms <= self.position_ms);
                if self.cue_index.leaves == 0 {
                    // Direct mixer users may supply their own cue vector.
                    self.active_cues.extend(
                        (0..self.next_cue)
                            .filter(|&i| self.position_ms < cue_end(&self.cues[i], cue_scale))
                            .map(|i| active_cue_at(&self.cues, i, self.position_ms, cue_scale)),
                    );
                } else {
                    self.cue_index.overlaps(&self.cues, self.next_cue, self.position_ms, cue_scale, &mut self.active_cues);
                }
                self.indexed = true;
            }
            while self.next_cue < self.cues.len() && self.cues[self.next_cue].at_ms <= self.position_ms {
                self.active_cues.push(active_cue_at(&self.cues, self.next_cue, self.position_ms, cue_scale));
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
        SongFrame { render_song, stretched_song_frame, song_fade }
    }

    /// Moves every running sound and the position on by one output frame.
    #[inline]
    fn end_frame(&mut self, ms_per_frame: f64, sample_speed: f64) {
        let out_rate = self.sample_rate.max(1) as f64;
        if self.playing {
            for active in &mut self.active_cues {
                let cue = &self.cues[active.index];
                active.source_frame += cue.clip.sample_rate as f64 / out_rate * sample_speed;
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
}

pub(crate) struct Schedule {
    song: Option<Arc<AudioClip>>,
    cues: Vec<ScheduledSound>,
    active: Vec<ActiveCue>,
    index: CueIndex,
    speed: f64,
    match_sample_speed: bool,
}

// Song milliseconds per millisecond of source audio. Matched samples share the
// song clock including Live Sync, so its transient trim never changes the index.
fn cue_time_scale(speed: f64, match_sample_speed: bool) -> f64 {
    if match_sample_speed { 1.0 } else { speed }
}

impl Schedule {
    #[cfg(test)]
    pub(crate) fn prepare(song: Option<Arc<AudioClip>>, cues: Vec<ScheduledSound>, speed: f64) -> Self {
        Self::prepare_with_sample_speed(song, cues, speed, false)
    }

    pub(crate) fn prepare_with_sample_speed(song: Option<Arc<AudioClip>>, mut cues: Vec<ScheduledSound>, speed: f64, match_sample_speed: bool) -> Self {
        let speed = clamp_speed(speed);
        cues.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
        let active = Vec::with_capacity(cues.len());
        let index = CueIndex::build(&cues, cue_time_scale(speed, match_sample_speed));
        Self { song, cues, active, index, speed, match_sample_speed }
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
        std::mem::swap(&mut self.match_sample_speed, &mut mixer.match_sample_speed);
        mixer.indexed = false;
        if song_changed || speed_changed {
            mixer.stretcher.reset();
        }
        self
    }
}

pub(crate) fn cue_end(cue: &ScheduledSound, speed: f64) -> f64 {
    let whole = cue.at_ms + cue.source_frames() as f64 * 1000. / cue.clip.sample_rate.max(1) as f64 * speed;
    cue.end_ms.unwrap_or(cue.shape.cut_ms.map_or(whole, |cut| cut.min(whole)))
}

fn still_plays(cue: &ScheduledSound, active: &ActiveCue, position: f64) -> bool {
    match cue.end_ms {
        Some(end) => position < end,
        None => active.source_frame < cue.source_frames() as f64 && cue.shape.cut_ms.is_none_or(|cut| position < cut),
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio/unit/mixer.rs"]
pub(crate) mod tests;
