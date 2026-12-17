//! Lock-free real-time audio telemetry atomics shared between the audio callback thread
//! (`StreamRender`) and caller/UI threads (`AudioEngine` / `AudioTelemetryHandle`).

use crate::ring::CachePadded;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Sentinel stored in [`AudioTelemetry::listen_progress`] when no Listen clip is active.
/// `u64::MAX` decodes to `(NaN, NaN)` and can never collide with finite `(pos_ms, dur_ms)` pairs.
pub(crate) const LISTEN_PROGRESS_IDLE: u64 = u64::MAX;

pub(crate) struct AudioTelemetry {
    pub(crate) stream: crate::output::StreamHealth,
    pub(crate) position: CachePadded<AtomicU64>,
    pub(crate) playing: CachePadded<AtomicBool>,
    pub(crate) command_seq: CachePadded<AtomicU64>,
    pub(crate) applied_seq: CachePadded<AtomicU64>,
    pub(crate) listen_seq: CachePadded<AtomicU64>,
    pub(crate) listen_progress: CachePadded<AtomicU64>,
    pub(crate) peak: CachePadded<AtomicU32>,
    pub(crate) master_peak_lr: CachePadded<AtomicU64>,
    pub(crate) master_rms_lr: CachePadded<AtomicU64>,
    pub(crate) phase_corr: CachePadded<AtomicU32>,
    pub(crate) bus_peaks: CachePadded<AtomicU64>,
    pub(crate) underruns: CachePadded<AtomicU64>,
    pub(crate) observed_buffer_frames: CachePadded<AtomicU32>,
    pub(crate) cpal_latency_frames: CachePadded<AtomicU32>,
    pub(crate) pdc_latency_samples: CachePadded<AtomicU32>,
    /// Monotonic count of audio frames rendered by the output callback.
    pub(crate) callback_samples: CachePadded<AtomicU64>,
    /// Active output stream sample rate (Hz) for lock-free visual latency compensation.
    pub(crate) sample_rate: CachePadded<AtomicU32>,
    /// Active playback speed (`f64::to_bits`) for visual latency compensation.
    pub(crate) speed_bits: CachePadded<AtomicU64>,
}

impl Default for AudioTelemetry {
    fn default() -> Self {
        Self {
            stream: Default::default(),
            position: CachePadded::default(),
            playing: CachePadded::default(),
            command_seq: CachePadded::default(),
            applied_seq: CachePadded::default(),
            listen_seq: CachePadded::default(),
            listen_progress: CachePadded::new(AtomicU64::new(LISTEN_PROGRESS_IDLE)),
            peak: CachePadded::default(),
            master_peak_lr: CachePadded::default(),
            master_rms_lr: CachePadded::default(),
            phase_corr: CachePadded::default(),
            bus_peaks: CachePadded::default(),
            underruns: CachePadded::default(),
            observed_buffer_frames: CachePadded::default(),
            cpal_latency_frames: CachePadded::default(),
            pdc_latency_samples: CachePadded::default(),
            callback_samples: CachePadded::default(),
            sample_rate: CachePadded::new(AtomicU32::new(48_000)),
            speed_bits: CachePadded::new(AtomicU64::new(1.0_f64.to_bits())),
        }
    }
}

impl AudioTelemetry {
    pub(crate) fn position_ms(&self) -> f64 {
        f64::from_bits(self.position.load(Ordering::Relaxed))
    }

    pub(crate) fn output_latency_samples(&self) -> u32 {
        let measured = self.cpal_latency_frames.load(Ordering::Relaxed);
        let base = if measured > 0 { measured } else { self.observed_buffer_frames.load(Ordering::Relaxed) };
        base.saturating_add(self.pdc_latency_samples.load(Ordering::Relaxed))
    }

    pub(crate) fn set_cpal_latency(&self, latency: std::time::Duration, sample_rate: u32) {
        let capped = latency.min(std::time::Duration::from_millis(250));
        let frames = (capped.as_secs_f64() * f64::from(sample_rate.max(1))).round() as u32;
        self.cpal_latency_frames.store(frames, Ordering::Relaxed);
    }

    pub(crate) fn output_latency_ms(&self) -> f64 {
        let rate = self.sample_rate.load(Ordering::Relaxed).max(1);
        f64::from(self.output_latency_samples()) * 1000.0 / f64::from(rate)
    }

    #[cfg(any(windows, test))]
    pub(crate) fn set_observed_buffer_ms(&self, buffer_ms: u32, sample_rate: u32) {
        let frames = ((u64::from(buffer_ms) * u64::from(sample_rate.max(1)) + 500) / 1000).max(1) as u32;
        self.observed_buffer_frames.store(frames, Ordering::Release);
    }

    pub(crate) fn visual_position_ms(&self, playing: bool) -> f64 {
        let cmd_seq = self.command_seq.load(Ordering::Acquire);
        let app_seq = self.applied_seq.load(Ordering::Acquire);
        let pos = self.position_ms();
        if !playing || app_seq < cmd_seq {
            return pos;
        }
        let speed = f64::from_bits(self.speed_bits.load(Ordering::Relaxed));
        let speed = if speed.is_finite() && speed > 0.0 { speed } else { 1.0 };
        (pos - self.output_latency_ms() * speed).max(0.0)
    }
}

/// Cloneable lock-free handle to an [`AudioEngine`](crate::AudioEngine)'s real-time telemetry atomics.
#[derive(Clone)]
pub struct AudioTelemetryHandle(pub(crate) Arc<AudioTelemetry>);

impl AudioTelemetryHandle {
    pub fn position_ms(&self) -> f64 {
        f64::from_bits(self.0.position.load(Ordering::Relaxed))
    }

    pub fn is_playing(&self) -> bool {
        self.0.stream.alive() && self.0.playing.load(Ordering::Relaxed)
    }

    pub fn listen_progress(&self) -> Option<(f64, f64)> {
        unpack_listen_progress(self.0.listen_progress.load(Ordering::Acquire))
    }

    pub fn peaks(&self) -> (f32, f32, f32) {
        let master = f32::from_bits(self.0.peak.load(Ordering::Relaxed));
        let packed = self.0.bus_peaks.load(Ordering::Relaxed);
        let song = f32::from_bits((packed >> 32) as u32);
        let hitsounds = f32::from_bits(packed as u32);
        (master, song, hitsounds)
    }

    pub fn stereo_peaks(&self) -> (f32, f32) {
        unpack_f32_pair(self.0.master_peak_lr.load(Ordering::Relaxed))
    }

    pub fn stereo_rms(&self) -> (f32, f32) {
        unpack_f32_pair(self.0.master_rms_lr.load(Ordering::Relaxed))
    }

    pub fn phase_correlation(&self) -> f32 {
        f32::from_bits(self.0.phase_corr.load(Ordering::Relaxed))
    }

    pub fn underruns(&self) -> u64 {
        self.0.underruns.load(Ordering::Relaxed)
    }

    pub fn pdc_latency_samples(&self) -> u32 {
        self.0.pdc_latency_samples.load(Ordering::Relaxed)
    }

    pub fn callback_samples(&self) -> u64 {
        self.0.callback_samples.load(Ordering::Relaxed)
    }

    pub fn output_latency_samples(&self) -> u32 {
        self.0.output_latency_samples()
    }

    pub fn output_latency_ms(&self) -> f64 {
        self.0.output_latency_ms()
    }

    /// Visual-only playhead position (ms): subtracts hardware buffer + PDC latency while
    /// playing so the drawn playhead aligns with audible output without shifting the audio mix.
    pub fn visual_position_ms(&self) -> f64 {
        self.0.visual_position_ms(self.is_playing())
    }
}

#[inline]
pub(crate) fn pack_f32_pair(a: f32, b: f32) -> u64 {
    let a = if a.is_finite() { a } else { 0.0 };
    let b = if b.is_finite() { b } else { 0.0 };
    ((a.to_bits() as u64) << 32) | (b.to_bits() as u64)
}

#[inline]
pub(crate) fn unpack_f32_pair(packed: u64) -> (f32, f32) {
    (f32::from_bits((packed >> 32) as u32), f32::from_bits(packed as u32))
}

#[inline]
pub(crate) fn pack_listen_progress(pos_ms: f64, dur_ms: f64) -> u64 {
    if !dur_ms.is_finite() || dur_ms <= 0.0 {
        return LISTEN_PROGRESS_IDLE;
    }
    let clamped = if pos_ms.is_finite() { pos_ms.clamp(0.0, dur_ms) } else { 0.0 };
    pack_f32_pair(clamped as f32, dur_ms as f32)
}

#[inline]
pub(crate) fn unpack_listen_progress(packed: u64) -> Option<(f64, f64)> {
    if packed == LISTEN_PROGRESS_IDLE {
        return None;
    }
    let (pos, dur) = unpack_f32_pair(packed);
    if pos.is_finite() && dur.is_finite() && dur > 0.0 { Some((f64::from(pos.clamp(0.0, dur)), f64::from(dur))) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_position_compensates_hardware_and_pdc_latency_only_while_playing() {
        let t = Arc::new(AudioTelemetry::default());
        t.sample_rate.store(48_000, Ordering::Relaxed);
        t.observed_buffer_frames.store(480, Ordering::Relaxed); // 10 ms
        t.pdc_latency_samples.store(240, Ordering::Relaxed); // 5 ms
        t.position.store(100.0_f64.to_bits(), Ordering::Relaxed);
        t.speed_bits.store(1.0_f64.to_bits(), Ordering::Relaxed);
        let handle = AudioTelemetryHandle(Arc::clone(&t));

        assert!((handle.output_latency_ms() - 15.0).abs() < 1e-6);
        // Paused: exact position, zero offset.
        assert!((handle.visual_position_ms() - 100.0).abs() < 1e-6);
        // Playing at 1.0x: 100 - 15 = 85 ms.
        t.playing.store(true, Ordering::Relaxed);
        assert!((handle.visual_position_ms() - 85.0).abs() < 1e-6);
        // Playing at 1.5x (DT): 100 - 15 * 1.5 = 77.5 ms.
        t.speed_bits.store(1.5_f64.to_bits(), Ordering::Relaxed);
        assert!((handle.visual_position_ms() - 77.5).abs() < 1e-6);
        // Clamped at 0.0 near song start.
        t.position.store(5.0_f64.to_bits(), Ordering::Relaxed);
        assert_eq!(handle.visual_position_ms(), 0.0);
    }

    #[test]
    fn visual_position_skips_latency_subtraction_while_play_or_seek_is_pending_and_guards_edge_values() {
        let t = Arc::new(AudioTelemetry::default());
        t.sample_rate.store(48_000, Ordering::Relaxed);
        t.observed_buffer_frames.store(960, Ordering::Relaxed); // 20 ms
        t.position.store(500.0_f64.to_bits(), Ordering::Relaxed);
        t.playing.store(true, Ordering::Relaxed);
        // Simulate Play/Seek queued on UI thread before callback has rendered a buffer.
        t.command_seq.store(2, Ordering::Release);
        t.applied_seq.store(1, Ordering::Release);
        let handle = AudioTelemetryHandle(Arc::clone(&t));
        assert!((handle.visual_position_ms() - 500.0).abs() < 1e-6);

        // Once callback applies seq 2, latency compensation resumes.
        t.applied_seq.store(2, Ordering::Release);
        assert!((handle.visual_position_ms() - 480.0).abs() < 1e-6);

        // NaN / zero / negative speed falls back to 1.0x.
        for bad_speed in [f64::NAN, 0.0, -1.5, f64::INFINITY] {
            t.speed_bits.store(bad_speed.to_bits(), Ordering::Relaxed);
            assert!((handle.visual_position_ms() - 480.0).abs() < 1e-6);
        }

        // set_observed_buffer_ms stores rounded frame count for native Windows backends.
        t.sample_rate.store(48_000, Ordering::Relaxed);
        t.pdc_latency_samples.store(0, Ordering::Relaxed);
        t.set_observed_buffer_ms(60, 48_000);
        assert_eq!(handle.output_latency_samples(), 2880);
        assert!((handle.output_latency_ms() - 60.0).abs() < 1e-6);

        // Zero sample rate and saturating sample addition do not divide by zero or wrap.
        t.sample_rate.store(0, Ordering::Relaxed);
        t.observed_buffer_frames.store(u32::MAX, Ordering::Relaxed);
        t.pdc_latency_samples.store(100, Ordering::Relaxed);
        assert_eq!(handle.output_latency_samples(), u32::MAX);
        assert!(handle.output_latency_ms().is_finite());
    }

    #[test]
    fn cpal_output_timestamp_latency_caps_at_250ms_and_overrides_buffer_estimate() {
        let t = Arc::new(AudioTelemetry::default());
        t.sample_rate.store(48_000, Ordering::Relaxed);
        t.observed_buffer_frames.store(480, Ordering::Relaxed); // 10 ms fallback
        t.pdc_latency_samples.store(240, Ordering::Relaxed); // 5 ms PDC
        t.position.store(300.0_f64.to_bits(), Ordering::Relaxed);
        t.playing.store(true, Ordering::Relaxed);
        let handle = AudioTelemetryHandle(Arc::clone(&t));

        // Before cpal timestamp arrives, uses observed_buffer_frames + PDC = 15 ms.
        assert!((handle.output_latency_ms() - 15.0).abs() < 1e-6);

        // Measured cpal latency (35 ms) overrides 10 ms fallback -> 35 + 5 = 40 ms.
        t.set_cpal_latency(std::time::Duration::from_millis(35), 48_000);
        assert!((handle.output_latency_ms() - 40.0).abs() < 1e-6);
        assert!((handle.visual_position_ms() - 260.0).abs() < 1e-6);

        // Outlier cpal timestamps (> 250 ms) clamp to 250 ms (+ 5 ms PDC = 255 ms).
        t.set_cpal_latency(std::time::Duration::from_secs(2), 48_000);
        assert!((handle.output_latency_ms() - 255.0).abs() < 1e-6);
        assert!((handle.visual_position_ms() - 45.0).abs() < 1e-6);
    }
}
