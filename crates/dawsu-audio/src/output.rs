//! Audio output backend enumeration, buffer sizing, and platform stream wrappers.

use crate::stream_render::StreamRender;
use cpal::traits::DeviceTrait;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputBackend {
    #[default]
    System,
    Mme,
    DirectSound,
    Asio,
}

impl OutputBackend {
    pub fn available() -> &'static [Self] {
        #[cfg(all(windows, feature = "asio-local"))]
        return &[Self::System, Self::DirectSound, Self::Mme, Self::Asio];
        #[cfg(all(windows, not(feature = "asio-local")))]
        return &[Self::System, Self::DirectSound, Self::Mme];
        #[cfg(not(windows))]
        return &[Self::System];
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System if cfg!(windows) => "WASAPI",
            Self::System => "System",
            Self::Mme => "MME",
            Self::DirectSound => "DirectSound",
            Self::Asio => "ASIO",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
}

#[cfg(all(windows, feature = "asio-local"))]
pub(crate) fn registered_asio_devices() -> Vec<OutputDevice> {
    // Iterating CPAL's ASIO devices loads each driver to query capabilities. Settings only
    // needs registered names. CPAL uses the same driver name as its backend device ID.
    asio_sys::Asio::new()
        .driver_names()
        .into_iter()
        .map(|name| {
            let id = cpal::DeviceId::new(cpal::HostId::Asio, &name).to_string();
            OutputDevice { id, name }
        })
        .collect()
}

#[cfg(windows)]
pub(crate) const NATIVE_SAMPLE_RATE: u32 = 48_000;
/// Shown when the output device's sample format has no player here; cpal's names for formats
/// (such as `I24`) mean nothing to a mapper, so the message leaves the format out.
pub(crate) const UNSUPPORTED_SAMPLE_FORMAT: &str = "This audio device uses a sample format dawsu! cannot play. Choose another device.";

#[cfg(windows)]
pub(crate) struct NativeStream {
    pub(crate) name: String,
    pub(crate) buffer_ms: u32,
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
impl Drop for NativeStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Owned by one stream. Reopening creates fresh telemetry, so late errors
/// from the previous callback cannot affect its replacement.
#[derive(Default)]
pub(crate) struct StreamHealth {
    lost: AtomicBool,
    reported: AtomicBool,
}

impl StreamHealth {
    fn error(&self, kind: cpal::ErrorKind) {
        if kind == cpal::ErrorKind::DeviceNotAvailable {
            self.lost.store(true, Ordering::Release);
        }
    }

    #[cfg(any(windows, test))]
    pub(crate) fn native_exit(&self, stopping: bool) {
        if !stopping {
            self.lost.store(true, Ordering::Release);
        }
    }

    pub(crate) fn alive(&self) -> bool {
        !self.lost.load(Ordering::Acquire)
    }

    pub(crate) fn take_loss(&self) -> bool {
        !self.alive() && !self.reported.swap(true, Ordering::Relaxed)
    }
}

pub(crate) enum OutputStream {
    System {
        _stream: cpal::Stream,
    },
    #[cfg(windows)]
    Native {
        _stream: NativeStream,
    },
}

/// Inclusive `[min, max]` requested buffer bounds (in milliseconds) per backend.
pub fn buffer_ms_range(backend: OutputBackend) -> (u32, u32) {
    match backend {
        OutputBackend::System | OutputBackend::Asio => (2, 500),
        OutputBackend::Mme | OutputBackend::DirectSound => (10, 500),
    }
}

pub fn validate_buffer_ms(backend: OutputBackend, ms: u32) -> Result<(), String> {
    let (min, max) = buffer_ms_range(backend);
    if (min..=max).contains(&ms) { Ok(()) } else { Err(format!("Enter an audio buffer between {min} and {max} ms.")) }
}

pub(crate) fn buffer_request(
    backend: OutputBackend,
    ms: u32,
    rate: cpal::SampleRate,
    supported: &cpal::SupportedBufferSize,
) -> Result<cpal::BufferSize, String> {
    validate_buffer_ms(backend, ms)?;
    let frames = ((u64::from(ms) * u64::from(rate) + 500) / 1000) as u32;
    if let cpal::SupportedBufferSize::Range { min, max } = *supported
        && !(min..=max).contains(&frames)
    {
        return Err(format!("This device supports {min}–{max} buffer frames at {rate} Hz. The {ms} ms request needs {frames} frames."));
    }
    Ok(cpal::BufferSize::Fixed(frames))
}

pub(crate) fn stream<T: cpal::SizedSample + cpal::FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut render: StreamRender,
    telemetry: Arc<crate::telemetry::AudioTelemetry>,
    errors: Arc<AtomicU64>,
) -> Result<cpal::Stream, String> {
    let health = telemetry.clone();
    let sample_rate = config.sample_rate;
    device
        .build_output_stream::<T, _, _>(
            config,
            move |out, info| {
                let ts = info.timestamp();
                telemetry.set_cpal_latency(ts.playback.duration_since(ts.callback), sample_rate);
                render.fill(out);
            },
            move |error| {
                health.stream.error(error.kind());
                errors.fetch_add(1, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod asio_tests {
    #[test]
    fn stream_loss_is_terminal_and_reported_once() {
        let state = StreamHealth::default();
        state.error(cpal::ErrorKind::Xrun);
        state.native_exit(true);
        assert!(state.alive());
        state.error(cpal::ErrorKind::DeviceNotAvailable);
        assert!(!state.alive());
        assert!(state.take_loss());
        state.error(cpal::ErrorKind::DeviceNotAvailable);
        assert!(!state.take_loss());
        let reopened = StreamHealth::default();
        assert!(reopened.alive());
        reopened.native_exit(false);
        assert!(reopened.take_loss());
        assert!(!reopened.take_loss());
    }

    use super::*;
    use crate::AudioEngine;
    use serde::Deserialize;

    #[test]
    fn saved_asio_backend_is_readable_even_without_local_sdk_support() {
        let saved = serde::de::value::StrDeserializer::<serde::de::value::Error>::new("asio");
        assert_eq!(OutputBackend::deserialize(saved).unwrap(), OutputBackend::Asio);
        assert_eq!(OutputBackend::available().contains(&OutputBackend::Asio), cfg!(all(windows, feature = "asio-local")),);
        assert!(AudioEngine::open_output(OutputBackend::Asio, None, None).is_err());
    }

    #[test]
    fn an_unplayable_sample_format_is_not_named_by_its_code_name() {
        use cpal::SampleFormat::*;
        for format in [I8, I24, I64, U8, U24, U32, U64, F64] {
            for name in [format!("{format:?}"), format.to_string()] {
                assert!(!UNSUPPORTED_SAMPLE_FORMAT.contains(&name), "{UNSUPPORTED_SAMPLE_FORMAT} names {name}");
            }
        }
    }

    #[cfg(all(windows, feature = "asio-local"))]
    #[test]
    fn asio_registration_listing_uses_cpal_ids_without_opening_drivers() {
        let devices = AudioEngine::output_devices(OutputBackend::Asio).unwrap();
        for device in &devices {
            let id = device.id.parse::<cpal::DeviceId>().unwrap();
            assert_eq!(id.host(), cpal::HostId::Asio);
            assert_eq!(id.id(), device.name);
        }
        assert!(AudioEngine::open_output(OutputBackend::Asio, Some("wasapi:invalid"), None).is_err());
        println!("{} ASIO registrations from the SDK name query", devices.len());
    }
}

#[cfg(test)]
mod buffer_tests {
    use super::*;

    #[test]
    fn buffer_requests_use_frames_and_respect_reported_device_limits() {
        use cpal::{BufferSize, SupportedBufferSize};
        let limited = SupportedBufferSize::Range { min: 128, max: 512 };
        assert_eq!(buffer_request(OutputBackend::System, 2, 48_000, &SupportedBufferSize::Unknown), Ok(BufferSize::Fixed(96)));
        assert!(buffer_request(OutputBackend::Mme, 5, 48_000, &SupportedBufferSize::Unknown).unwrap_err().contains("10 and 500"));
        assert_eq!(buffer_request(OutputBackend::System, 10, 48_000, &limited), Ok(BufferSize::Fixed(480)));
        assert_eq!(buffer_request(OutputBackend::System, 11, 44_100, &SupportedBufferSize::Unknown), Ok(BufferSize::Fixed(485)));
        assert!(buffer_request(OutputBackend::System, 30, 48_000, &limited).unwrap_err().contains("1440 frames"));
        assert!(buffer_request(OutputBackend::System, 1, 48_000, &SupportedBufferSize::Unknown).is_err());
        assert!(buffer_request(OutputBackend::System, 501, 48_000, &SupportedBufferSize::Unknown).is_err());
    }
}
