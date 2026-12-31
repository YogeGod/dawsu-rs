use super::*;
use crate::{file_sha256_hex, stem_cache_path};
use dawsu_test_support::Scratch;

#[test]
fn overlap_add_identity_reconstructs_short_exact_and_multi_chunk_stereo() {
    let cancel = AtomicBool::new(false);

    // Empty input
    let (el, er) = separate_stereo_chunks(&[], &[], 1024, 768, &cancel, |l, r, _, _| Ok((l.to_vec(), r.to_vec()))).unwrap();
    assert!(el.is_empty() && er.is_empty());

    // Test short (< chunk), exact (= chunk), and multi-chunk (> 2.5 chunks)
    let chunk_len = 1000usize;
    let hop = 750usize;
    for total_len in [237usize, 1000, 1500, 2631] {
        let left: Vec<f32> = (0..total_len).map(|i| ((i as f32) * 0.031).sin() * 0.8).collect();
        let right: Vec<f32> = (0..total_len).map(|i| ((i as f32) * 0.053).cos() * 0.7).collect();

        let mut seen_chunks = Vec::new();
        let (out_l, out_r) = separate_stereo_chunks(&left, &right, chunk_len, hop, &cancel, |l, r, idx, tot| {
            assert_eq!(l.len(), chunk_len);
            assert_eq!(r.len(), chunk_len);
            seen_chunks.push((idx, tot));
            Ok((l.to_vec(), r.to_vec()))
        })
        .unwrap();

        assert_eq!(out_l.len(), total_len);
        assert_eq!(out_r.len(), total_len);
        assert!(!seen_chunks.is_empty());
        for i in 0..total_len {
            assert!((out_l[i] - left[i]).abs() < 1e-5, "len={total_len} left mismatch at {i}: {} vs {}", out_l[i], left[i]);
            assert!((out_r[i] - right[i]).abs() < 1e-5, "len={total_len} right mismatch at {i}: {} vs {}", out_r[i], right[i]);
        }
    }
}

#[test]
fn resample_48khz_to_44100hz_length_and_bounds() {
    // 1 second of 48 kHz stereo sine wave
    let frames_48k = 48_000usize;
    let mut interleaved = Vec::with_capacity(frames_48k * 2);
    for i in 0..frames_48k {
        let t = i as f32 / 48_000.0;
        interleaved.push((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.5);
        interleaved.push((2.0 * std::f32::consts::PI * 880.0 * t).cos() * 0.25);
    }
    let (l, r) = interleaved_to_stereo_44100(&interleaved, 2, 48_000);
    assert_eq!(l.len(), 44_100);
    assert_eq!(r.len(), 44_100);
    assert!(l.iter().all(|s| s.is_finite() && s.abs() <= 0.501));
    assert!(r.iter().all(|s| s.is_finite() && s.abs() <= 0.251));

    // Fast path: 44.1 kHz stays exact length and values
    let (l44, r44) = interleaved_to_stereo_44100(&[0.25, -0.25, 0.5, -0.5], 2, 44_100);
    assert_eq!(l44, vec![0.25, 0.5]);
    assert_eq!(r44, vec![-0.25, -0.5]);
}

#[test]
fn stem_cache_path_and_atomic_wav_roundtrip_without_touching_mapset() {
    let scratch = Scratch::new("stem-cache-roundtrip");
    let app_data = scratch.path("app_data");
    let mapset_dir = scratch.path("mapset");
    fs::create_dir_all(&mapset_dir).unwrap();
    let fake_song = mapset_dir.join("audio.mp3");
    fs::write(&fake_song, b"deterministic-song-bytes-for-sha256").unwrap();

    let song_hash = file_sha256_hex(&fake_song).unwrap();
    assert_eq!(song_hash.len(), 64);

    let cache_wav = stem_cache_path(&app_data, &song_hash);
    assert!(cache_wav.starts_with(&app_data));

    let left: Vec<f32> = (0..4410).map(|i| (i as f32 / 50.0).sin() * 0.6).collect();
    let right: Vec<f32> = (0..4410).map(|i| (i as f32 / 70.0).cos() * 0.4).collect();
    write_stereo_wav_atomic(&cache_wav, &left, &right, TARGET_SAMPLE_RATE).unwrap();

    // Confirm WAV decodes back via dawsu_audio and mapset folder still only has audio.mp3.
    let decoded = dawsu_audio::decode_with_cancel(&cache_wav, &|| false).unwrap();
    assert_eq!(decoded.channels, 2);
    assert_eq!(decoded.sample_rate, TARGET_SAMPLE_RATE);
    assert_eq!(decoded.samples.len(), 4410 * 2);
    assert!((decoded.samples[20] - left[10]).abs() < 1e-3);
    assert!((decoded.samples[21] - right[10]).abs() < 1e-3);

    let mapset_entries: Vec<_> = fs::read_dir(&mapset_dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(mapset_entries, vec!["audio.mp3"]);
}
