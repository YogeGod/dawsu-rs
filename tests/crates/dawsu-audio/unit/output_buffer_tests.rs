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
