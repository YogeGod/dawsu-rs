//! Audio output backend enumeration, buffer sizing, and platform stream wrappers.

use crate::stream_render::StreamRender;
use cpal::traits::{DeviceTrait, HostTrait};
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

#[cfg(all(target_os = "linux", feature = "pipewire"))]
const PIPEWIRE_PREFIX: &str = "PipeWire · ";

pub(crate) fn output_name(_host: cpal::HostId, name: &str) -> String {
    #[cfg(all(target_os = "linux", feature = "pipewire"))]
    if _host == cpal::HostId::PipeWire {
        return format!("{PIPEWIRE_PREFIX}{name}");
    }
    name.to_owned()
}

// Before device IDs were saved, Linux preferences held the plain ALSA name.
#[cfg(all(target_os = "linux", feature = "pipewire"))]
fn selected_host(name: Option<&str>, id: Option<&str>) -> Result<Option<cpal::HostId>, String> {
    if let Some(id) = id {
        return id.parse::<cpal::DeviceId>().map(|id| Some(id.host())).map_err(|error| error.to_string());
    }
    Ok(name.map(|name| if name.starts_with(PIPEWIRE_PREFIX) { cpal::HostId::PipeWire } else { cpal::HostId::Alsa }))
}

pub(crate) fn system_host(_name: Option<&str>, _id: Option<&str>) -> Result<cpal::Host, String> {
    #[cfg(all(target_os = "linux", feature = "pipewire"))]
    if let Some(host) = selected_host(_name, _id)? {
        return cpal::host_from_id(host).map_err(|error| error.to_string());
    }
    // CPAL prefers a running PipeWire server and falls back to ALSA.
    Ok(cpal::default_host())
}

fn host_devices(host: &cpal::Host) -> Result<Vec<OutputDevice>, String> {
    let devices = host.output_devices().map_err(|error| error.to_string())?;
    Ok(devices
        .filter_map(|device| {
            let id = device.id().ok()?.to_string();
            let name = output_name(host.id(), device.description().ok()?.name());
            Some(OutputDevice { id, name })
        })
        .collect())
}

pub(crate) fn system_devices() -> Result<Vec<OutputDevice>, String> {
    let host = cpal::default_host();
    let devices = host_devices(&host)?;
    #[cfg(all(target_os = "linux", feature = "pipewire"))]
    if host.id() == cpal::HostId::PipeWire
        && let Ok(alsa) = cpal::host_from_id(cpal::HostId::Alsa)
        && let Ok(extra) = host_devices(&alsa)
    {
        return Ok(devices.into_iter().chain(extra).collect());
    }
    Ok(devices)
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
        use cpal::ErrorKind;
        // PipeWire deactivates the stream if the negotiated format is incompatible.
        if matches!(kind, ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated | ErrorKind::UnsupportedConfig) {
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
#[path = "../../../tests/crates/dawsu-audio/unit/output_asio_tests.rs"]
mod asio_tests;

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio/unit/output_buffer_tests.rs"]
mod buffer_tests;

#[cfg(all(test, target_os = "linux", feature = "pipewire"))]
#[path = "../../../tests/crates/dawsu-audio/unit/output_linux_tests.rs"]
mod linux_tests;
