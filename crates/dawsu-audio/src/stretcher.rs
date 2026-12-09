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

const MIN_PLAYBACK_SPEED: f64 = 0.25;
const MAX_PLAYBACK_SPEED: f64 = 2.0;

#[inline]
pub(crate) fn clamp_speed(speed: f64) -> f64 {
    if speed.is_finite() && speed > 0.0 { speed.clamp(MIN_PLAYBACK_SPEED, MAX_PLAYBACK_SPEED) } else { 1.0 }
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
        // Pre-allocate worst-case buffers off the audio thread (up to 2.0x speed).
        let max_in_frames = in_lat.max(out_lat.saturating_mul(2)).max(Self::CHUNK_OUT.saturating_mul(2) + 4).max(128);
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
        let speed = clamp_speed(speed);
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
        self.in_frac = 0.0;
        self.out_pos = 0;
        self.out_len = 0;
        self.expected_song_ms = song_time_ms;
    }

    pub(crate) fn next_frame(&mut self, song: &AudioClip, song_time_ms: f64, speed: f64) -> [f32; 2] {
        let speed = clamp_speed(speed);
        let song_ptr = song as *const AudioClip as usize;
        if !self.primed || self.primed_song_ptr != song_ptr || (self.primed_speed - speed).abs() > 1e-6 || (song_time_ms - self.expected_song_ms).abs() > 2.0 {
            self.prime(song, song_time_ms, speed);
        }

        if self.out_pos >= self.out_len {
            let in_exact = self.in_frac + Self::CHUNK_OUT as f64 * speed;
            let req_in = in_exact.floor() as usize;
            self.in_frac = in_exact - req_in as f64;
            let in_frames = self.fill_input(song, self.read_frame, req_in);
            self.read_frame += in_frames as f64;
            self.stretch.process(&self.in_buf[..in_frames * 2], &mut self.out_buf[..Self::CHUNK_OUT * 2]);
            self.out_pos = 0;
            self.out_len = Self::CHUNK_OUT;
        }

        let idx = self.out_pos * 2;
        self.out_pos += 1;
        self.expected_song_ms += speed * 1000.0 / self.sample_rate as f64;
        [self.out_buf[idx], self.out_buf[idx + 1]]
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
}
