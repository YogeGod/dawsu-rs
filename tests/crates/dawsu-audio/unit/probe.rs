use super::*;
use dawsu_test_support::{Scratch, minimal_flac, wav_header};

fn write_wav(path: &Path, sample_rate: u32, channels: u16, bits: u16, audio_format: u16, frames: u32) {
    let data_size = frames * u32::from(channels * (bits / 8));
    let mut bytes = wav_header(audio_format, sample_rate, channels, bits, data_size);
    bytes.resize(44 + data_size as usize, 0);
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn probes_pcm16_pcm24_float32_and_44_byte_silent_wav_headers() {
    let scratch = Scratch::new("probe-wav");
    let p16 = scratch.path("kick_16.wav");
    write_wav(&p16, 44_100, 1, 16, 1, 4_410);
    let m16 = probe_metadata(&p16).unwrap();
    assert_eq!(m16.sample_rate, 44_100);
    assert_eq!(m16.channels, 1);
    assert_eq!(m16.bit_depth, Some(16));
    assert_eq!(m16.codec, AudioCodec::Wav);
    assert!((m16.duration_ms - 100.0).abs() < 0.01);

    let p24 = scratch.path("snare_24.wav");
    write_wav(&p24, 48_000, 2, 24, 1, 24_000);
    let m24 = probe_metadata(&p24).unwrap();
    assert_eq!(m24.sample_rate, 48_000);
    assert_eq!(m24.channels, 2);
    assert_eq!(m24.bit_depth, Some(24));
    assert!((m24.duration_ms - 500.0).abs() < 0.01);

    let p32 = scratch.path("float_32.wav");
    write_wav(&p32, 96_000, 2, 32, 3, 9_600);
    let m32 = probe_metadata(&p32).unwrap();
    assert_eq!(m32.sample_rate, 96_000);
    assert_eq!(m32.bit_depth, Some(32));
    assert!((m32.duration_ms - 100.0).abs() < 0.01);

    let silent = scratch.path("silent_44.wav");
    write_wav(&silent, 44_100, 1, 16, 1, 0);
    assert_eq!(std::fs::metadata(&silent).unwrap().len(), 44);
    let ms = probe_metadata(&silent).unwrap();
    assert_eq!(ms.duration_ms, 0.0);
    assert_eq!(ms.sample_rate, 44_100);
    assert_eq!(ms.bit_depth, Some(16));
}

#[test]
fn probes_minimal_flac_and_rejects_unsupported_extension() {
    let scratch = Scratch::new("probe-flac");
    let flac_path = scratch.path("clap_24.flac");
    // 48 kHz, stereo, 24-bit, 1.0 s.
    std::fs::write(&flac_path, minimal_flac(48_000, 2, 24, 48_000)).unwrap();
    let meta = probe_metadata(&flac_path).unwrap();
    assert_eq!(meta.codec, AudioCodec::Flac);
    assert_eq!(meta.sample_rate, 48_000);
    assert_eq!(meta.channels, 2);
    assert_eq!(meta.bit_depth, Some(24));
    assert!((meta.duration_ms - 1000.0).abs() < 0.01);

    let txt = scratch.path("notes.txt");
    std::fs::write(&txt, b"hello").unwrap();
    assert!(probe_metadata(&txt).is_err());
}

#[test]
fn probes_headerless_cbr_mp3_frames_with_lossy_none_bit_depth() {
    // Minimal valid MPEG-1 Layer III 128 kbps 44.1 kHz stereo frame (417 bytes, 1152 samples).
    let frame_len = 417usize;
    let mut frame = vec![0u8; frame_len];
    frame[0] = 0xFF;
    frame[1] = 0xFB; // MPEG1, Layer III, no CRC
    frame[2] = 0x90; // 128 kbps, 44.1 kHz, no padding
    frame[3] = 0x00; // Stereo

    let mut mp3 = Vec::with_capacity(frame_len * 10);
    for _ in 0..10 {
        mp3.extend_from_slice(&frame);
    }
    let scratch = Scratch::new("probe-mp3");
    let mp3_path = scratch.path("snare.mp3");
    std::fs::write(&mp3_path, &mp3).unwrap();
    let meta = probe_metadata(&mp3_path).unwrap();
    assert_eq!(meta.codec, AudioCodec::Mp3);
    assert_eq!(meta.sample_rate, 44_100);
    assert_eq!(meta.channels, 2);
    assert_eq!(meta.bit_depth, None);
    // 10 frames * 1152 / 44100 * 1000 ~= 261.22 ms
    assert!((meta.duration_ms - 261.22).abs() < 5.0, "got {}", meta.duration_ms);
}
