#[test]
fn invalidated_and_incompatible_streams_report_loss_once() {
    use cpal::ErrorKind;
    for kind in [ErrorKind::StreamInvalidated, ErrorKind::UnsupportedConfig] {
        let state = StreamHealth::default();
        state.error(ErrorKind::DeviceChanged);
        assert!(state.alive());
        assert!(!state.take_loss());
        state.error(kind);
        assert!(!state.alive(), "{kind:?}");
        assert!(state.take_loss());
        state.error(ErrorKind::StreamInvalidated);
        assert!(!state.take_loss());
    }
}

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
