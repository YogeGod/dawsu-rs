//! Lock-free real-time audio telemetry atomics shared between the audio callback thread
//! (`StreamRender`) and caller/UI threads (`AudioEngine` / `AudioTelemetryHandle`).

use crate::ring::CachePadded;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Sentinel stored in [`AudioTelemetry::listen_progress`] when no Listen clip is active.
/// `u64::MAX` decodes to `(NaN, NaN)` and can never collide with finite `(pos_ms, dur_ms)` pairs.
pub(crate) const LISTEN_PROGRESS_IDLE: u64 = u64::MAX;

pub(crate) struct AudioTelemetry {
    pub(crate) position: CachePadded<AtomicU64>,
    pub(crate) playing: CachePadded<AtomicBool>,
    pub(crate) command_seq: CachePadded<AtomicU64>,
    pub(crate) listen_seq: CachePadded<AtomicU64>,
    pub(crate) listen_progress: CachePadded<AtomicU64>,
    pub(crate) peak: CachePadded<AtomicU32>,
    pub(crate) master_peak_lr: CachePadded<AtomicU64>,
    pub(crate) master_rms_lr: CachePadded<AtomicU64>,
    pub(crate) phase_corr: CachePadded<AtomicU32>,
    pub(crate) bus_peaks: CachePadded<AtomicU64>,
    pub(crate) underruns: CachePadded<AtomicU64>,
    pub(crate) observed_buffer_frames: CachePadded<AtomicU32>,
    pub(crate) pdc_latency_samples: CachePadded<AtomicU32>,
}

impl Default for AudioTelemetry {
    fn default() -> Self {
        Self {
            position: CachePadded::default(),
            playing: CachePadded::default(),
            command_seq: CachePadded::default(),
            listen_seq: CachePadded::default(),
            listen_progress: CachePadded::new(AtomicU64::new(LISTEN_PROGRESS_IDLE)),
            peak: CachePadded::default(),
            master_peak_lr: CachePadded::default(),
            master_rms_lr: CachePadded::default(),
            phase_corr: CachePadded::default(),
            bus_peaks: CachePadded::default(),
            underruns: CachePadded::default(),
            observed_buffer_frames: CachePadded::default(),
            pdc_latency_samples: CachePadded::default(),
        }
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
        self.0.playing.load(Ordering::Relaxed)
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
}

#[inline]
pub(crate) fn pack_f32_pair(a: f32, b: f32) -> u64 {
    let a = if a.is_finite() { a } else { 0.0 };
    let b = if b.is_finite() { b } else { 0.0 };
    ((a.to_bits() as u64) << 32) | (b.to_bits() as u64)
}

#[inline]
pub(crate) fn unpack_f32_pair(packed: u64) -> (f32, f32) {
    (
        f32::from_bits((packed >> 32) as u32),
        f32::from_bits(packed as u32),
    )
}

#[inline]
pub(crate) fn pack_listen_progress(pos_ms: f64, dur_ms: f64) -> u64 {
    if !dur_ms.is_finite() || dur_ms <= 0.0 {
        return LISTEN_PROGRESS_IDLE;
    }
    let clamped = if pos_ms.is_finite() {
        pos_ms.clamp(0.0, dur_ms)
    } else {
        0.0
    };
    pack_f32_pair(clamped as f32, dur_ms as f32)
}

#[inline]
pub(crate) fn unpack_listen_progress(packed: u64) -> Option<(f64, f64)> {
    if packed == LISTEN_PROGRESS_IDLE {
        return None;
    }
    let (pos, dur) = unpack_f32_pair(packed);
    if pos.is_finite() && dur.is_finite() && dur > 0.0 {
        Some((f64::from(pos.clamp(0.0, dur)), f64::from(dur)))
    } else {
        None
    }
}
