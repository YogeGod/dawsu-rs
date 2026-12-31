use super::*;

#[test]
fn bounded_kit_decode_refuses_truncation_and_counts_both_channels() {
    let bytes = dawsu_test_support::wav16(44_100, 2, &[1; 512]);
    assert!(decode_bytes_bounded(bytes.clone(), Some("wav"), 511).is_err());
    assert_eq!(decode_bytes_bounded(bytes, Some("wav"), 512).unwrap().samples.len(), 512);
}

fn write_test_pcm16_wav(path: &Path, sample_rate: u32, channels: u16, frames: usize) {
    let mut samples = Vec::new();
    for frame in 0..frames {
        for ch in 0..channels {
            samples.push(if ch == 0 { ((frame % 100) as i16) * 100 } else { -((frame % 100) as i16) * 100 });
        }
    }
    std::fs::write(path, dawsu_test_support::wav16(sample_rate, channels, &samples)).unwrap();
}

#[test]
fn decode_pre_reserve_handles_missing_normal_and_corrupted_frame_counts() {
    assert_eq!(decode_pre_reserve_samples(None, 2), 0);
    assert_eq!(decode_pre_reserve_samples(Some(0), 2), 0);
    assert_eq!(decode_pre_reserve_samples(Some(48_000 * 180), 2), 48_000 * 180 * 2);
    assert_eq!(decode_pre_reserve_samples(Some(u64::MAX), 2), MAX_DECODE_PRE_RESERVE_SAMPLES);
    assert_eq!(decode_pre_reserve_samples(Some(100_000_000), 4), MAX_DECODE_PRE_RESERVE_SAMPLES);
}

#[test]
fn decode_with_cancel_pre_reserves_and_decodes_pcm_wav() {
    let frames = 10_000;
    let channels = 2;
    let path = std::env::temp_dir().join(format!("dawsu_audio_g9_decode_{}.wav", std::process::id()));
    write_test_pcm16_wav(&path, 44_100, channels as u16, frames);
    let clip = decode_with_cancel(&path, &|| false);
    let _ = std::fs::remove_file(&path);
    let clip = clip.unwrap();
    assert_eq!(clip.channels, channels);
    assert_eq!(clip.sample_rate, 44_100);
    assert_eq!(clip.samples.len(), frames * channels);
    assert_eq!(clip.samples.capacity(), frames * channels);
}

#[test]
fn decode_prefix_stops_at_max_frames_on_sixty_second_wav() {
    let rate = 48_000u32;
    let channels = 2u16;
    let frames = rate as usize * 10; // 10 s WAV (~1.9 MB) capped cleanly at 72,000 frames (1.5 s)
    let path = std::env::temp_dir().join(format!("dawsu_audio_prefix_{}.wav", std::process::id()));
    write_test_pcm16_wav(&path, rate, channels, frames);
    let clip = decode_prefix(&path, 72_000).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(clip.sample_rate, rate);
    assert_eq!(clip.channels, usize::from(channels));
    assert_eq!(clip.samples.len() / clip.channels, 72_000);
}
