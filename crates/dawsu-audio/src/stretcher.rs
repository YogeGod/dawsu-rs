//! Offline and real-time pitch-preserving time stretching via `signalsmith-stretch`.

use crate::AudioClip;
use std::sync::Arc;

pub fn stretch(audio: &AudioClip, speed: f64) -> Result<Arc<AudioClip>, String> {
    if !speed.is_finite() || !(0.25..=1.5).contains(&speed) {
        return Err("Playback speed must be between 25% and 150%".into());
    }
    let frames = audio.samples.len() / audio.channels.max(1);
    let frames = (frames as f64 / speed).round() as usize;
    let count = frames.checked_mul(audio.channels).ok_or("Stretched audio is too large")?;
    if count > 300_000_000 {
        return Err("This song is too large for the current offline speed cache".into());
    }
    let mut output = vec![0.0; count];
    let mut processor = signalsmith_stretch::Stretch::preset_default(audio.channels as u32, audio.sample_rate);
    if !processor.exact(&audio.samples, &mut output) {
        return Err("The time stretcher could not process this audio".into());
    }
    Ok(Arc::new(AudioClip { samples: output, channels: audio.channels, sample_rate: audio.sample_rate }))
}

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
mod streaming_stretch_tests {
    use super::*;
    use crate::Mixer;

    fn stereo_sine(sample_rate: u32, seconds: usize, freq_hz: f32) -> Arc<AudioClip> {
        let frames = sample_rate as usize * seconds;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = (2.0 * std::f32::consts::PI * freq_hz * i as f32 / sample_rate as f32).sin() * 0.5;
            samples.push(v);
            samples.push(v);
        }
        Arc::new(AudioClip { samples, channels: 2, sample_rate })
    }

    #[test]
    fn mixer_streams_pitch_preserving_stretch_at_half_and_one_point_five_speed() {
        let rate = 48_000;
        let song = stereo_sine(rate, 4, 220.0);

        for speed in [0.5_f64, 1.5_f64] {
            let mut mixer = Mixer::new(rate);
            mixer.song = Some(song.clone());
            mixer.speed = speed;
            mixer.playing = true;
            mixer.seek(500.0);

            // Render 0.5 seconds of stereo output across multiple callback-sized blocks.
            let total_frames = (rate / 2) as usize;
            let mut out = vec![0.0_f32; total_frames * 2];
            for chunk in out.chunks_mut(512 * 2) {
                mixer.render(chunk, 2);
            }

            assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "speed {speed}: output must be finite and bounded");
            let peak = out.iter().fold(0.0_f32, |a, &b| a.max(b.abs()));
            assert!(peak > 0.1, "speed {speed}: expected non-silent stretched output, peak={peak}");
            // Position advances by rendered_ms * speed.
            let expected_pos = 500.0 + 500.0 * speed;
            assert!((mixer.position_ms - expected_pos).abs() < 1.0, "speed {speed}: expected pos ~{expected_pos}, got {}", mixer.position_ms);
        }
    }

    #[test]
    fn keep_pitch_toggle_switches_between_stretched_and_direct_playback() {
        let rate = 48_000u32;
        let frames = 48_000usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin() * 0.5;
            samples.push(v);
            samples.push(v);
        }
        let song = Arc::new(AudioClip { samples, channels: 2, sample_rate: rate });

        let mut direct = Mixer::new(rate);
        direct.song = Some(song.clone());
        direct.playing = true;
        direct.speed = 0.5;
        direct.keep_pitch = false;
        let mut buf_direct = vec![0.0_f32; 4096 * 2];
        direct.render(&mut buf_direct, 2);

        let mut pitched = Mixer::new(rate);
        pitched.song = Some(song);
        pitched.playing = true;
        pitched.speed = 0.5;
        pitched.keep_pitch = true;
        let mut buf_pitched = vec![0.0_f32; 4096 * 2];
        pitched.render(&mut buf_pitched, 2);

        // Zero-crossing count on direct 0.5x playback should be roughly half of pitch-preserved 0.5x.
        let crossings = |buf: &[f32]| -> usize {
            buf.as_chunks::<2>().0.iter().skip(512).map(|f| f[0]).collect::<Vec<_>>().windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
        };
        let zc_direct = crossings(&buf_direct);
        let zc_pitched = crossings(&buf_pitched);
        assert!(zc_pitched > zc_direct + 8, "keep_pitch=true ({zc_pitched} cycles) should preserve ~440Hz vs direct 0.5x ({zc_direct} cycles)");
    }

    #[test]
    fn pitch_time_stretch_clip_handles_identity_short_20ms_clips_pitch_shift_and_duration_cap() {
        let rate = 48_000u32;
        // Short 20 ms stereo hitsound (960 frames) — far below signalsmith's internal latency.
        let short_frames = 960usize;
        let mut short_samples = Vec::with_capacity(short_frames * 2);
        for i in 0..short_frames {
            let v = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin() * 0.6;
            short_samples.push(v);
            short_samples.push(v);
        }
        let short = AudioClip { samples: short_samples, channels: 2, sample_rate: rate };

        // 1. Identity bypass returns exact bit-identical samples.
        let id = pitch_time_stretch_clip(&short, 0.0, 1.0, 60.0).unwrap();
        assert_eq!(id.samples, short.samples);

        // 2. Short 20 ms hitsound succeeds across 0.5x, 2.0x, +7 st, -12 st with exact frame counts.
        for (st, ratio, expected_frames) in [(0.0, 0.5, 480), (0.0, 2.0, 1920), (7.0, 1.0, 960), (-12.0, 1.0, 960)] {
            let out = pitch_time_stretch_clip(&short, st, ratio, 60.0).unwrap();
            assert_eq!(out.samples.len(), expected_frames * 2, "st={st} ratio={ratio}");
            assert!(out.samples.iter().all(|s| s.is_finite()), "st={st} ratio={ratio}");
            let peak = out.samples.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
            assert!(peak > 0.05, "expected audible output for st={st} ratio={ratio}, peak={peak}");
        }

        // 3. Pitch +12 st doubles zero-crossing count on a 200 ms 440 Hz tone while preserving length.
        let tone_frames = (rate / 5) as usize;
        let mut tone_samples = Vec::with_capacity(tone_frames * 2);
        for i in 0..tone_frames {
            let v = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin() * 0.5;
            tone_samples.push(v);
            tone_samples.push(v);
        }
        let tone = AudioClip { samples: tone_samples, channels: 2, sample_rate: rate };
        let up_oct = pitch_time_stretch_clip(&tone, 12.0, 1.0, 60.0).unwrap();
        assert_eq!(up_oct.samples.len(), tone.samples.len());
        let zc = |buf: &[f32]| -> usize {
            buf.as_chunks::<2>().0.iter().skip(1024).map(|f| f[0]).collect::<Vec<_>>().windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
        };
        let zc_orig = zc(&tone.samples);
        let zc_up = zc(&up_oct.samples);
        assert!(zc_up > (zc_orig * 17) / 10, "expected ~2x frequency for +12 st: orig={zc_orig}, up={zc_up}");

        // 4. Duration cap rejects output > max_output_secs.
        let long = AudioClip { samples: vec![0.1; (rate as usize) * 20], channels: 1, sample_rate: rate };
        assert!(pitch_time_stretch_clip(&long, 0.0, 4.0, 60.0).is_err());
    }

    #[test]
    fn mixer_skips_stretcher_when_song_muted_and_avoids_reprime_clicks_under_sync_rate_trim() {
        let rate = 48_000u32;
        let song = stereo_sine(rate, 4, 220.0);
        let mut buf = vec![0.0_f32; 512 * 2];

        // 1. song_gain == 0.0 ("Song in osu!stable" routing): stretcher is completely skipped.
        let mut muted = Mixer::new(rate);
        muted.song = Some(song.clone());
        muted.speed = 1.5;
        muted.keep_pitch = true;
        muted.song_gain = 0.0;
        muted.playing = true;
        muted.set_sync_rate_ratio(1.01);
        for _ in 0..8 {
            muted.render(&mut buf, 2);
        }
        assert_eq!(muted.stretcher.prime_count(), 0, "stretcher must not run when song_gain == 0.0");
        assert!(buf.iter().all(|&s| s == 0.0), "muted song must output silence");

        // 2. Nominal speed == 1.0 with sync_rate_ratio == 1.0 bypasses stretcher (bit-exact);
        //    once Live Sync bends sync_rate_ratio off 1.0, stretcher primes ONCE and preserves
        //    pitch cleanly across 0.98..=1.02 and back to 1.0 without re-priming clicks.
        let mut unity = Mixer::new(rate);
        unity.song = Some(song.clone());
        unity.speed = 1.0;
        unity.keep_pitch = true;
        unity.song_gain = 1.0;
        unity.playing = true;
        unity.render(&mut buf, 2);
        assert_eq!(unity.stretcher.prime_count(), 0, "nominal 1.0x with ratio 1.0 must bypass stretcher");
        for ratio in [1.01, 1.02, 0.98, 1.0] {
            unity.set_sync_rate_ratio(ratio);
            for _ in 0..4 {
                unity.render(&mut buf, 2);
                assert!(buf.iter().all(|s| s.is_finite()));
            }
        }
        assert_eq!(unity.stretcher.prime_count(), 1, "Live Sync trim at 1.0x must prime stretcher once for pitch preservation without re-prime clicks");
        assert!(buf.iter().any(|&s| s.abs() > 0.1), "pitch-preserved Live Sync path must emit audible song");

        // 2b. Verify zero audible pitch drift on BOTH song bus (AllInDawsu) and hitsound/keysound
        //     cues under +/-2% Live Sync rate trim (440 Hz tone stays ~440 Hz, not +/-9 Hz shifted).
        let tone_440 = stereo_sine(rate, 2, 440.0);
        let zc_hz = |pcm: &[f32]| -> f64 {
            let left: Vec<f32> = pcm.as_chunks::<2>().0.iter().skip(2048).map(|f| f[0]).collect();
            let crossings = left.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
            crossings as f64 * (rate as f64) / left.len().max(1) as f64
        };
        let render_frames = rate as usize; // 1.0 second
        for ratio in [0.98_f64, 1.02_f64] {
            let mut m_song = Mixer::new(rate);
            m_song.song = Some(tone_440.clone());
            m_song.speed = 1.0;
            m_song.keep_pitch = true;
            m_song.playing = true;
            m_song.set_sync_rate_ratio(ratio);
            let mut out_song = vec![0.0_f32; render_frames * 2];
            for chunk in out_song.chunks_mut(512 * 2) {
                m_song.render(chunk, 2);
            }
            let hz_song = zc_hz(&out_song);
            assert!((hz_song - 440.0).abs() < 3.0, "song pitch drifted at sync_rate_ratio={ratio}: measured {hz_song:.2} Hz (expected ~440 Hz)");

            let mut m_cue = Mixer::new(rate);
            m_cue.cues = vec![crate::ScheduledSound { at_ms: 0.0, end_ms: None, clip: tone_440.clone(), gain: 0.8, strip_id: 0, shape: Default::default() }];
            m_cue.speed = 1.0;
            m_cue.playing = true;
            m_cue.set_sync_rate_ratio(ratio);
            let mut out_cue = vec![0.0_f32; render_frames * 2];
            for chunk in out_cue.chunks_mut(512 * 2) {
                m_cue.render(chunk, 2);
            }
            let hz_cue = zc_hz(&out_cue);
            assert!((hz_cue - 440.0).abs() < 1.5, "hitsound/keysound cue pitch drifted at sync_rate_ratio={ratio}: measured {hz_cue:.2} Hz (expected ~440 Hz)");
        }

        // 3. Nominal speed != 1.0 (both 1.5x and 2.0x) with keep_pitch = true: primes ONCE and
        //    tracks +-2% PLL trim smoothly without re-priming clicks or buffer overflow.
        for nominal in [1.5_f64, 2.0_f64] {
            let mut stretched = Mixer::new(rate);
            stretched.song = Some(song.clone());
            stretched.speed = nominal;
            stretched.keep_pitch = true;
            stretched.song_gain = 1.0;
            stretched.playing = true;
            stretched.seek(200.0);
            for ratio in [1.0, 1.01, 1.02, 0.99, 0.98, 1.01, 1.0] {
                stretched.set_sync_rate_ratio(ratio);
                for _ in 0..4 {
                    stretched.render(&mut buf, 2);
                    assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "nominal={nominal} ratio={ratio}");
                }
            }
            assert_eq!(stretched.stretcher.prime_count(), 1, "nominal={nominal}: PLL micro-rate trim must not trigger stretcher re-prime clicks");
            assert!(buf.iter().any(|&s| s.abs() > 0.05), "nominal={nominal}: expected audible stretched song");
        }
    }
}
