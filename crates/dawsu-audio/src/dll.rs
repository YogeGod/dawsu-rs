//! Lock-free 2nd-order Fons Adriaensen Delay-Locked Loop (`Instant` <-> sample clock)
//! for sample-accurate MIDI timestamp translation without heap allocation on the audio thread.

use crate::ring::CachePadded;
use std::f64::consts::{PI, SQRT_2};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering, fence};
use std::time::Instant;

static MONOTONIC_EPOCH: OnceLock<Instant> = OnceLock::new();

/// Maps an [`Instant`] into signed nanoseconds relative to a lazy process-local epoch.
/// Performs zero heap allocations once the epoch `OnceLock` is seeded off-thread.
pub fn monotonic_rel_ns(at: Instant) -> i64 {
    let origin = *MONOTONIC_EPOCH.get_or_init(Instant::now);
    if at >= origin {
        i64::try_from(at.duration_since(origin).as_nanos()).unwrap_or(i64::MAX)
    } else {
        -i64::try_from(origin.duration_since(at).as_nanos()).unwrap_or(i64::MAX)
    }
}

/// Returns the current monotonic time in signed nanoseconds relative to the process-local epoch.
/// Performs zero heap allocations once the epoch `OnceLock` is seeded off-thread.
pub fn monotonic_now_ns() -> i64 {
    monotonic_rel_ns(Instant::now())
}

/// Immutable snapshot of the audio callback DLL clock for off-thread MIDI timestamping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockSnapshot {
    pub anchor_instant_ns: i64,
    pub anchor_song_ms: f64,
    pub anchor_sample: u64,
    pub rate: u32,
    pub speed: f64,
    pub filtered_period_s: f64,
    pub period_frames: u32,
    pub playing: bool,
    pub generation: u64,
}

impl ClockSnapshot {
    /// Converts a monotonic nanosecond capture timestamp (`monotonic_rel_ns`) into song time (ms).
    pub fn instant_ns_to_song_ms(&self, event_ns: i64) -> f64 {
        if !self.playing {
            return self.anchor_song_ms.max(0.0);
        }
        let dt_s = (event_ns - self.anchor_instant_ns) as f64 * 1e-9;
        let rate_f = f64::from(self.rate.max(1));
        let eff_rate = if self.filtered_period_s > 0.0 && self.filtered_period_s.is_finite() && self.period_frames > 0 {
            f64::from(self.period_frames) / self.filtered_period_s
        } else {
            rate_f
        };
        let speed = if self.speed.is_finite() && self.speed > 0.0 { self.speed } else { 1.0 };
        let delta_ms = dt_s * eff_rate * 1000.0 * speed / rate_f;
        let song_ms = self.anchor_song_ms + delta_ms;
        if song_ms.is_finite() { song_ms.max(0.0) } else { self.anchor_song_ms.max(0.0) }
    }

    /// Converts an `std::time::Instant` into song time (ms) using this DLL snapshot.
    pub fn instant_to_song_ms(&self, at: Instant) -> f64 {
        self.instant_ns_to_song_ms(monotonic_rel_ns(at))
    }

    /// Converts a monotonic nanosecond timestamp into estimated audible song time (ms),
    /// subtracting output buffer + PDC latency scaled by effective playback speed while
    /// playing (matching [`crate::telemetry::AudioTelemetryHandle::visual_position_ms`]).
    pub fn audible_song_ms(&self, now_ns: i64, output_latency_ms: f64) -> f64 {
        let rendered_ms = self.instant_ns_to_song_ms(now_ns);
        if !self.playing {
            return rendered_ms;
        }
        let latency = if output_latency_ms.is_finite() && output_latency_ms > 0.0 { output_latency_ms } else { 0.0 };
        let speed = if self.speed.is_finite() && self.speed > 0.0 { self.speed } else { 1.0 };
        let audible = rendered_ms - latency * speed;
        if audible.is_finite() { audible.max(0.0) } else { 0.0 }
    }
}

/// Fons Adriaensen 2nd-order critically damped DLL (`bandwidth = 0.1 Hz` default).
pub struct AudioClockDll {
    bw_hz: f64,
    initialized: bool,
    t0: f64,
    t1: f64,
    e2: f64,
    last_period_frames: u32,
    last_rate: u32,
    sample_counter: u64,
    generation: u64,
}

impl Default for AudioClockDll {
    fn default() -> Self {
        Self::new(0.1)
    }
}

impl AudioClockDll {
    pub fn new(bw_hz: f64) -> Self {
        Self {
            bw_hz: if bw_hz.is_finite() && bw_hz > 0.0 { bw_hz } else { 0.1 },
            initialized: false,
            t0: 0.0,
            t1: 0.0,
            e2: 0.0,
            last_period_frames: 0,
            last_rate: 0,
            sample_counter: 0,
            generation: 0,
        }
    }

    /// Resets the DLL cleanly across transport transitions (Play, Seek, Cycle wrap, speed change).
    pub fn reset(&mut self, generation: u64) {
        self.initialized = false;
        self.sample_counter = 0;
        self.generation = generation;
    }

    /// Steps the DLL once per audio callback and returns the smoothed [`ClockSnapshot`].
    pub fn update(&mut self, now_ns: i64, period_frames: u32, sample_rate: u32, song_ms: f64, speed: f64, playing: bool) -> ClockSnapshot {
        let frames = period_frames.max(1);
        let rate = sample_rate.max(1);
        let t_nom = f64::from(frames) / f64::from(rate);
        let t_now = now_ns as f64 * 1e-9;

        let reinit = !self.initialized || self.last_period_frames != frames || self.last_rate != rate || (t_now - self.t1).abs() > (t_nom * 4.0).max(0.25);

        if reinit {
            self.initialized = true;
            self.last_period_frames = frames;
            self.last_rate = rate;
            self.e2 = t_nom;
            self.t0 = t_now;
            self.t1 = t_now + t_nom;
            self.sample_counter = 0;
        } else {
            let omega = (2.0 * PI * self.bw_hz * t_nom).clamp(1e-6, 0.5);
            let b = SQRT_2 * omega;
            let c = omega * omega;
            let err = t_now - self.t1;
            self.t0 = self.t1;
            self.t1 += b * err + self.e2;
            self.e2 = (self.e2 + c * err).clamp(t_nom * 0.5, t_nom * 2.0);
            self.sample_counter = self.sample_counter.saturating_add(u64::from(frames));
        }

        ClockSnapshot {
            anchor_instant_ns: (self.t0 * 1e9).round() as i64,
            anchor_song_ms: if song_ms.is_finite() { song_ms.max(0.0) } else { 0.0 },
            anchor_sample: self.sample_counter,
            rate,
            speed: if speed.is_finite() && speed > 0.0 { speed } else { 1.0 },
            filtered_period_s: self.e2,
            period_frames: frames,
            playing,
            generation: self.generation,
        }
    }
}

/// Safe lock-free single-writer seqlock exposing [`ClockSnapshot`] to editor threads.
pub struct ClockSnapshotSlot {
    seq: CachePadded<AtomicU64>,
    has_value: AtomicBool,
    anchor_instant_ns: AtomicI64,
    anchor_song_ms_bits: AtomicU64,
    anchor_sample: AtomicU64,
    rate: AtomicU32,
    speed_bits: AtomicU64,
    filtered_period_s_bits: AtomicU64,
    period_frames: AtomicU32,
    playing: AtomicBool,
    generation: AtomicU64,
}

impl Default for ClockSnapshotSlot {
    fn default() -> Self {
        Self::new()
    }
}

impl ClockSnapshotSlot {
    pub fn new() -> Self {
        Self {
            seq: CachePadded::new(AtomicU64::new(0)),
            has_value: AtomicBool::new(false),
            anchor_instant_ns: AtomicI64::new(0),
            anchor_song_ms_bits: AtomicU64::new(0),
            anchor_sample: AtomicU64::new(0),
            rate: AtomicU32::new(48_000),
            speed_bits: AtomicU64::new(1.0_f64.to_bits()),
            filtered_period_s_bits: AtomicU64::new(0),
            period_frames: AtomicU32::new(512),
            playing: AtomicBool::new(false),
            generation: AtomicU64::new(0),
        }
    }

    pub fn store(&self, snap: ClockSnapshot) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s.wrapping_add(1), Ordering::Release);
        fence(Ordering::Release);
        self.anchor_instant_ns.store(snap.anchor_instant_ns, Ordering::Relaxed);
        self.anchor_song_ms_bits.store(snap.anchor_song_ms.to_bits(), Ordering::Relaxed);
        self.anchor_sample.store(snap.anchor_sample, Ordering::Relaxed);
        self.rate.store(snap.rate, Ordering::Relaxed);
        self.speed_bits.store(snap.speed.to_bits(), Ordering::Relaxed);
        self.filtered_period_s_bits.store(snap.filtered_period_s.to_bits(), Ordering::Relaxed);
        self.period_frames.store(snap.period_frames, Ordering::Relaxed);
        self.playing.store(snap.playing, Ordering::Relaxed);
        self.generation.store(snap.generation, Ordering::Relaxed);
        self.has_value.store(true, Ordering::Relaxed);
        self.seq.store(s.wrapping_add(2), Ordering::Release);
    }

    pub fn load(&self) -> Option<ClockSnapshot> {
        for _ in 0..16 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let has = self.has_value.load(Ordering::Relaxed);
            let snap = ClockSnapshot {
                anchor_instant_ns: self.anchor_instant_ns.load(Ordering::Relaxed),
                anchor_song_ms: f64::from_bits(self.anchor_song_ms_bits.load(Ordering::Relaxed)),
                anchor_sample: self.anchor_sample.load(Ordering::Relaxed),
                rate: self.rate.load(Ordering::Relaxed),
                speed: f64::from_bits(self.speed_bits.load(Ordering::Relaxed)),
                filtered_period_s: f64::from_bits(self.filtered_period_s_bits.load(Ordering::Relaxed)),
                period_frames: self.period_frames.load(Ordering::Relaxed),
                playing: self.playing.load(Ordering::Relaxed),
                generation: self.generation.load(Ordering::Relaxed),
            };
            fence(Ordering::Acquire);
            let s2 = self.seq.load(Ordering::Acquire);
            if s1 == s2 {
                return has.then_some(snap);
            }
        }
        None
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio/unit/dll.rs"]
mod tests;
