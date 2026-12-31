//! Offline and real-time pitch-preserving time stretching via `signalsmith-stretch`.

use crate::AudioClip;

/// Offline pitch-shift and time-stretch for short or long samples via `signalsmith-stretch`.
///
/// `semitones` is clamped to `-24.0..=24.0` and `stretch_ratio` is a duration multiplier in
/// `0.25..=4.0` (`2.0` = twice as long, `0.5` = half as long). Uses identity bypass when
/// unchanged and proportional tail zero-padding so short hitsounds (`< 120 ms`) render cleanly.
pub fn pitch_time_stretch_clip(audio: &AudioClip, semitones: f32, stretch_ratio: f32, max_output_secs: f64) -> Result<AudioClip, String> {
    let semitones = if semitones.is_finite() { semitones.clamp(-24.0, 24.0) } else { 0.0 };
    let stretch_ratio = if stretch_ratio.is_finite() { stretch_ratio.clamp(0.25, 4.0) } else { 1.0 };
    if semitones.abs() < 1e-4 && (stretch_ratio - 1.0).abs() < 1e-4 {
        return Ok(audio.clone());
    }
    let ch = audio.channels.max(1);
    let sr = audio.sample_rate.max(1);
    let in_frames = audio.samples.len() / ch;
    if in_frames == 0 {
        return Ok(audio.clone());
    }
    let target_frames = ((in_frames as f64) * f64::from(stretch_ratio)).round().max(1.0) as usize;
    let out_secs = target_frames as f64 / sr as f64;
    if out_secs > max_output_secs + 1e-6 {
        return Err(format!("Stretched sample is {out_secs:.1}s long (maximum supported length is {max_output_secs:.0}s)."));
    }

    let mut st = signalsmith_stretch::Stretch::preset_default(ch as u32, sr);
    st.set_transpose_factor_semitones(semitones, None);
    let in_lat = st.input_latency();
    let out_lat = st.output_latency();
    let min_in_for_in = in_lat.saturating_add(64);
    let min_in_for_out = (((out_lat.saturating_mul(2).saturating_add(64)) as f64) / f64::from(stretch_ratio)).ceil() as usize;
    let padded_in = in_frames.max(min_in_for_in).max(min_in_for_out);
    let padded_out = ((padded_in as f64) * f64::from(stretch_ratio)).round().max(1.0) as usize;
    let in_len = padded_in.checked_mul(ch).ok_or("Pitch/time input buffer overflow")?;
    let out_len = padded_out.checked_mul(ch).ok_or("Pitch/time output buffer overflow")?;

    let mut input = vec![0.0_f32; in_len];
    input[..in_frames * ch].copy_from_slice(&audio.samples[..in_frames * ch]);
    let mut output = vec![0.0_f32; out_len];
    if !st.exact(&input, &mut output) {
        return Err("Pitch/time processor could not render this clip.".into());
    }
    output.truncate(target_frames * ch);
    for s in &mut output {
        if !s.is_finite() {
            *s = 0.0;
        }
    }
    Ok(AudioClip { samples: output, channels: ch, sample_rate: sr })
}

const MIN_PLAYBACK_SPEED: f64 = 0.25;
const MAX_PLAYBACK_SPEED: f64 = 2.0;

/// Minimum Live Sync micro-rate trim multiplier (`-2%`).
pub const SYNC_RATE_MIN: f64 = 0.98;
/// Maximum Live Sync micro-rate trim multiplier (`+2%`).
pub const SYNC_RATE_MAX: f64 = 1.02;

const MIN_EFFECTIVE_SPEED: f64 = MIN_PLAYBACK_SPEED * SYNC_RATE_MIN;
const MAX_EFFECTIVE_SPEED: f64 = MAX_PLAYBACK_SPEED * SYNC_RATE_MAX;
const STRETCHER_MICRO_TRIM_TOLERANCE: f64 = 0.05;
const STRETCHER_DRIFT_REPRIME_MS: f64 = 4.0;
const STRETCHER_CHUNK_PHASE_CORR_MAX_FRAMES: f64 = 4.0;

#[inline]
pub(crate) fn clamp_speed(speed: f64) -> f64 {
    if speed.is_finite() && speed > 0.0 { speed.clamp(MIN_PLAYBACK_SPEED, MAX_PLAYBACK_SPEED) } else { 1.0 }
}

/// Sanitizes non-finite values to `1.0` and clamps Live Sync micro-rate trim to
/// [`SYNC_RATE_MIN`]..=[`SYNC_RATE_MAX`].
#[inline]
pub fn clamp_sync_rate_ratio(ratio: f64) -> f64 {
    if ratio.is_finite() { ratio.clamp(SYNC_RATE_MIN, SYNC_RATE_MAX) } else { 1.0 }
}

#[inline]
pub(crate) fn clamp_effective_speed(speed: f64) -> f64 {
    if speed.is_finite() && speed > 0.0 { speed.clamp(MIN_EFFECTIVE_SPEED, MAX_EFFECTIVE_SPEED) } else { 1.0 }
}

pub(crate) struct SongStretcher {
    sample_rate: u32,
    stretch: signalsmith_stretch::Stretch,
    in_buf: Vec<f32>,
    out_buf: Vec<f32>,
    discard_buf: Vec<f32>,
    out_pos: usize,
    out_len: usize,
    primed: bool,
    primed_song_ptr: usize,
    primed_speed: f64,
    chunk_speed: f64,
    #[cfg(test)]
    prime_count: u64,
    read_frame: f64,
    in_frac: f64,
    expected_song_ms: f64,
}

impl SongStretcher {
    const CHUNK_OUT: usize = 256;

    pub(crate) fn new(sample_rate: u32) -> Self {
        let rate = sample_rate.max(1);
        let mut stretch = signalsmith_stretch::Stretch::preset_default(2, rate);
        let in_lat = stretch.input_latency();
        let out_lat = stretch.output_latency();
        // Pre-allocate worst-case buffers off the audio thread (up to 2.0x speed * 1.02x sync trim).
        let max_discard_in = (out_lat as f64 * MAX_EFFECTIVE_SPEED).ceil() as usize + 4;
        let max_chunk_in = (Self::CHUNK_OUT as f64 * MAX_EFFECTIVE_SPEED).ceil() as usize + 8;
        let max_in_frames = in_lat.max(max_discard_in).max(max_chunk_in).max(128);
        let in_buf = vec![0.0; max_in_frames * 2];
        let mut out_buf = vec![0.0; Self::CHUNK_OUT * 2];
        let discard_buf = vec![0.0; out_lat.max(1) * 2];
        // Pre-warm Signalsmith internal processing off-thread so the first callback allocates nothing.
        let warm_frames = Self::CHUNK_OUT.min(128);
        stretch.process(&in_buf[..warm_frames * 2], &mut out_buf[..warm_frames * 2]);
        stretch.reset();
        out_buf.fill(0.0);
        Self {
            sample_rate: rate,
            stretch,
            in_buf,
            out_buf,
            discard_buf,
            out_pos: 0,
            out_len: 0,
            primed: false,
            primed_song_ptr: 0,
            primed_speed: 1.0,
            chunk_speed: 1.0,
            #[cfg(test)]
            prime_count: 0,
            read_frame: 0.0,
            in_frac: 0.0,
            expected_song_ms: 0.0,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.primed = false;
        self.out_pos = 0;
        self.out_len = 0;
        self.in_frac = 0.0;
    }

    pub(crate) fn is_primed(&self) -> bool {
        self.primed
    }

    #[cfg(test)]
    pub(crate) fn prime_count(&self) -> u64 {
        self.prime_count
    }

    fn fill_input(&mut self, song: &AudioClip, start_frame: f64, count: usize) -> usize {
        let cap_frames = self.in_buf.len() / 2;
        debug_assert!(count <= cap_frames, "SongStretcher::in_buf capacity exceeded ({count} > {cap_frames})");
        let frames = count.min(cap_frames);
        let ratio = song.sample_rate as f64 / self.sample_rate as f64;
        for i in 0..frames {
            let src_frame = (start_frame + i as f64) * ratio;
            self.in_buf[i * 2] = song.sample(src_frame, 0);
            self.in_buf[i * 2 + 1] = song.sample(src_frame, 1);
        }
        frames
    }

    fn prime(&mut self, song: &AudioClip, song_time_ms: f64, speed: f64) {
        let speed = clamp_effective_speed(speed);
        let sample_rate = self.sample_rate;
        self.stretch.reset();
        let in_lat = self.stretch.input_latency();
        let out_lat = self.stretch.output_latency();

        let base_frame = song_time_ms * sample_rate as f64 / 1000.0;
        // Discarding `out_lat` output frames below aligns output frame 0 directly to `base_frame`
        // (matching Signalsmith Stretch's `exact()`), so `start_in` must NOT subtract `out_lat * speed`.
        let start_in = base_frame;

        if in_lat > 0 {
            let in_frames = self.fill_input(song, start_in, in_lat);
            self.stretch.seek(&self.in_buf[..in_frames * 2], speed);
            self.read_frame = start_in + in_frames as f64;
        } else {
            self.read_frame = start_in;
        }

        if out_lat > 0 {
            let discard_frames = out_lat.min(self.discard_buf.len() / 2);
            debug_assert!(out_lat <= self.discard_buf.len() / 2, "SongStretcher::discard_buf capacity exceeded");
            let req_discard_in = (discard_frames as f64 * speed).round() as usize;
            let discard_in = self.fill_input(song, self.read_frame, req_discard_in);
            self.stretch.process(&self.in_buf[..discard_in * 2], &mut self.discard_buf[..discard_frames * 2]);
            self.read_frame += discard_in as f64;
        }

        self.primed = true;
        self.primed_song_ptr = song as *const AudioClip as usize;
        self.primed_speed = speed;
        self.chunk_speed = speed;
        #[cfg(test)]
        {
            self.prime_count = self.prime_count.saturating_add(1);
        }
        self.in_frac = 0.0;
        self.out_pos = 0;
        self.out_len = 0;
        self.expected_song_ms = song_time_ms;
    }

    pub(crate) fn next_frame(&mut self, song: &AudioClip, song_time_ms: f64, speed: f64) -> [f32; 2] {
        let speed = clamp_effective_speed(speed);
        let song_ptr = song as *const AudioClip as usize;
        // Smoothly track PLL micro-rate trims without resetting/re-priming (which would click).
        let speed_drift = if self.primed_speed > 0.0 { (speed - self.primed_speed).abs() / self.primed_speed } else { 1.0 };
        if !self.primed
            || self.primed_song_ptr != song_ptr
            || speed_drift > STRETCHER_MICRO_TRIM_TOLERANCE
            || (song_time_ms - self.expected_song_ms).abs() > STRETCHER_DRIFT_REPRIME_MS
        {
            self.prime(song, song_time_ms, speed);
        }

        if self.out_pos >= self.out_len {
            let drift_frames = (song_time_ms - self.expected_song_ms) * self.sample_rate as f64 / 1000.0;
            let phase_corr =
                if drift_frames.is_finite() { drift_frames.clamp(-STRETCHER_CHUNK_PHASE_CORR_MAX_FRAMES, STRETCHER_CHUNK_PHASE_CORR_MAX_FRAMES) } else { 0.0 };
            let chunk_in_frames = (Self::CHUNK_OUT as f64 * speed + phase_corr).max(1.0);
            let in_exact = self.in_frac + chunk_in_frames;
            let req_in = in_exact.floor() as usize;
            self.in_frac = in_exact - req_in as f64;
            let in_frames = self.fill_input(song, self.read_frame, req_in);
            self.read_frame += in_frames as f64;
            self.stretch.process(&self.in_buf[..in_frames * 2], &mut self.out_buf[..Self::CHUNK_OUT * 2]);
            self.chunk_speed = chunk_in_frames / Self::CHUNK_OUT as f64;
            self.out_pos = 0;
            self.out_len = Self::CHUNK_OUT;
        }

        let idx = self.out_pos * 2;
        self.out_pos += 1;
        self.expected_song_ms += self.chunk_speed * 1000.0 / self.sample_rate as f64;
        let l = self.out_buf[idx];
        let r = self.out_buf[idx + 1];
        [if l.is_finite() { l } else { 0.0 }, if r.is_finite() { r } else { 0.0 }]
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio/unit/stretcher_streaming_stretch_tests.rs"]
mod streaming_stretch_tests;
