//! Audio decoding and playback; no editor or map types.

pub mod choke;
mod cycle;
mod decode;
pub mod denormal;
#[cfg(windows)]
mod directsound;
pub mod dll;
mod engine;
mod fx_graph;
pub mod hit_start;
mod limiter_history;
#[cfg(test)]
#[path = "tests/listen_mix.rs"]
mod listen_mix;
#[cfg(test)]
#[path = "tests/listen_rate.rs"]
mod listen_rate;
pub use limiter_history::{LimiterDip, LimiterPass};
mod mixer;
mod passage;
pub use passage::Passage;
#[cfg(windows)]
mod mme;
mod output;
pub mod pdc;
pub mod probe;
pub mod ring;
mod rt_thread;
mod stream_render;
mod stretcher;
pub mod telemetry;
pub mod true_peak;
#[cfg(windows)]
mod wasapi_low_latency;
mod wav_title;

pub use decode::{decode, decode_bytes, decode_bytes_bounded, decode_prefix, decode_prefix_with_cancel, decode_with_cancel};
pub use dll::{AudioClockDll, ClockSnapshot, ClockSnapshotSlot, monotonic_now_ns, monotonic_rel_ns};
pub use engine::AudioEngine;
pub use fx_graph::{AudioEffectProcessor, FxInsertSpec, FxStripSpec, MixerFxGraph, STRIP_DRY, STRIP_HITSOUNDS, STRIP_LANE_BASE, STRIP_MASTER, STRIP_SONG};
pub use mixer::{LiveAudioSource, MASTER_LIMITER_CEILING, Mixer, ScheduledSound, Shape};
pub use output::{OutputBackend, OutputDevice, buffer_ms_range, validate_buffer_ms};
pub use pdc::{DelayLine, PdcEdgeDelay, PdcNode, PdcPlan, compute_pdc};
pub use probe::{AudioCodec, AudioFileMetadata, probe_metadata};
pub use ring::{CachePadded, SpscConsumer, SpscProducer, spsc_ring};
pub use stream_render::SpectrumTap;
#[doc(hidden)]
pub use stream_render::{PreparedLoad, RtBenchHarness};
pub use stretcher::{SYNC_RATE_MAX, SYNC_RATE_MIN, clamp_sync_rate_ratio, pitch_time_stretch_clip};
pub use telemetry::AudioTelemetryHandle;
pub use true_peak::{bessel_i0, true_peak_4x_full, true_peak_4x_interleaved};
pub use wav_title::{add_wav_title, read_wav_title};

#[derive(Debug, Clone)]
pub struct AudioClip {
    pub samples: Vec<f32>,
    pub channels: usize,
    pub sample_rate: u32,
}

impl AudioClip {
    /// The loudest frame of each of `bars` equal slices, over every channel, scaled so the
    /// loudest bar is 1: the outline the Browser draws under a sample's name.
    pub fn peaks(&self, bars: usize) -> Vec<f32> {
        let channels = self.channels.max(1);
        let frames = self.samples.len() / channels;
        let mut peaks: Vec<f32> = (0..bars)
            .map(|bar| {
                let (from, to) = (bar * frames / bars, (bar + 1) * frames / bars);
                self.samples[from * channels..to * channels].iter().fold(0.0f32, |loudest, sample| loudest.max(sample.abs()))
            })
            .collect();
        let loudest = peaks.iter().copied().fold(0.0, f32::max);
        if loudest > 0.0 {
            peaks.iter_mut().for_each(|peak| *peak /= loudest);
        }
        peaks
    }

    pub fn duration_ms(&self) -> f64 {
        self.samples.len() as f64 * 1000.0 / self.channels.max(1) as f64 / self.sample_rate.max(1) as f64
    }

    pub(crate) fn sample(&self, frame: f64, channel: usize) -> f32 {
        self.sample_with(frame, channel, |_, value| value)
    }

    fn sample_with(&self, frame: f64, channel: usize, transform: impl Fn(usize, f32) -> f32) -> f32 {
        if frame < 0.0 || !frame.is_finite() {
            return 0.0;
        }
        let at = frame.floor() as usize;
        let part = frame.fract() as f32;
        let channels = self.channels.max(1);
        let ch = channel.min(channels - 1);
        let a = self.samples.get(at.saturating_mul(channels).saturating_add(ch)).copied().unwrap_or(0.0);
        let b = self.samples.get(at.saturating_add(1).saturating_mul(channels).saturating_add(ch)).copied().unwrap_or(a);
        let a = transform(at, a);
        let b = transform(at.saturating_add(1), b);
        a + (b - a) * part
    }
}

#[cfg(test)]
mod peak_tests {
    use super::*;

    #[test]
    fn peaks_take_the_loudest_frame_of_each_bar_over_every_channel_scaled_to_the_loudest_bar() {
        let mono = AudioClip { samples: vec![0.0, 0.25, -0.5, 0.125, 0.0, 0.0, 0.0, 0.05], channels: 1, sample_rate: 8 };
        assert_eq!(mono.peaks(4), [0.5, 1.0, 0.0, 0.1]);
        // Stereo: frames interleave left and right; the louder channel counts.
        let stereo = AudioClip { samples: vec![0.1, -0.4, 0.2, 0.0], channels: 2, sample_rate: 8 };
        assert_eq!(stereo.peaks(2), [1.0, 0.5]);
        // More bars than frames: a bar without a frame is silent.
        assert_eq!(stereo.peaks(4), [0.0, 1.0, 0.0, 0.5]);
        let silent = AudioClip { samples: vec![0.0; 6], channels: 2, sample_rate: 8 };
        assert_eq!(silent.peaks(3), [0.0, 0.0, 0.0]);
        assert!(mono.peaks(0).is_empty());
    }
}
