use super::*;
use dawsu_test_support::Scratch;

fn wav_bytes(rate: u32, samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

fn entry_for(root: &Path, rel: &str) -> MediaSampleEntry {
    let meta = std::fs::metadata(root.join(rel)).unwrap();
    MediaSampleEntry {
        rel_path: rel.into(),
        file_name: rel.rsplit('/').next().unwrap().into(),
        size_bytes: meta.len(),
        mtime_ms: meta.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i128,
        duration_ms: 0.0,
        sample_rate: 8_000,
        bit_depth: Some(16),
        channels: 1,
        codec: crate::AudioCodec::Wav,
    }
}

/// 8 kHz mono: 80 frames (10 ms) of silence, then a loud decaying hit.
fn late_hit() -> Vec<i16> {
    let mut s = vec![0_i16; 80];
    s.extend((0..800).map(|i| ((i as f32 * 0.7).sin() * 20_000.0 * (-(i as f32) / 200.0).exp()) as i16));
    s
}

#[test]
fn a_thumbnail_is_made_in_the_background_and_shows_the_late_attack() {
    let scratch = Scratch::new("thumbs-make");
    let root = scratch.path("lib");
    std::fs::create_dir_all(root.join("Kit")).unwrap();
    std::fs::write(root.join("Kit/kick.wav"), wav_bytes(8_000, &late_hit())).unwrap();
    let cache = ThumbCache::new(scratch.path("cache"));
    let entry = entry_for(&root, "Kit/kick.wav");
    assert!(cache.get(&root, &entry).is_none(), "nothing before a request");
    cache.request(&root, &entry);
    cache.wait_idle();
    let thumb = cache.get(&root, &entry).expect("thumbnail made");
    assert_eq!(thumb.wave.len(), THUMB_COLUMNS);
    assert!((thumb.attack.lead_ms - 10.0).abs() < 0.2, "10 ms of silence before the hit: {:?}", thumb.attack);
    // 80 of 880 frames is 9.1 % of 256 columns: the first sound is in column 23.
    assert_eq!(thumb.wave.onset(), Some(23));
}

#[test]
fn the_cache_file_survives_a_restart_and_a_changed_file_is_made_again() {
    let scratch = Scratch::new("thumbs-reload");
    let root = scratch.path("lib");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.wav"), wav_bytes(8_000, &late_hit())).unwrap();
    let entry = entry_for(&root, "a.wav");
    let first = ThumbCache::new(scratch.path("cache"));
    first.request(&root, &entry);
    first.wait_idle();
    let made = first.get(&root, &entry).unwrap();

    // A new cache (app restart) reads the file: the same thumbnail, without the audio file.
    std::fs::remove_file(root.join("a.wav")).unwrap();
    std::fs::write(root.join("a.wav"), wav_bytes(8_000, &late_hit())).unwrap();
    let mut same = entry_for(&root, "a.wav");
    same.mtime_ms = entry.mtime_ms;
    let second = ThumbCache::new(scratch.path("cache"));
    second.request(&root, &same);
    second.wait_idle();
    assert_eq!(*second.get(&root, &same).unwrap(), *made);

    // A file the index no longer lists is dropped from memory (and from the next save).
    second.retain_only(&root, &[]);
    assert!(second.get(&root, &same).is_none());

    // Another size: the old thumbnail no longer counts.
    let changed = MediaSampleEntry { size_bytes: entry.size_bytes + 2, ..entry.clone() };
    assert!(second.get(&root, &changed).is_none());
}

#[test]
fn a_silent_or_broken_file_never_retries_every_frame() {
    let scratch = Scratch::new("thumbs-bad");
    let root = scratch.path("lib");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("blank.wav"), wav_bytes(8_000, &[])).unwrap();
    std::fs::write(root.join("broken.wav"), b"RIFF not a wav").unwrap();
    let cache = ThumbCache::new(scratch.path("cache"));
    let blank = entry_for(&root, "blank.wav");
    let broken = entry_for(&root, "broken.wav");
    cache.request(&root, &blank);
    cache.request(&root, &broken);
    cache.wait_idle();
    let flat = cache.get(&root, &blank).expect("a 0-frame WAV is a flat thumbnail");
    assert!(flat.wave.onset().is_none());
    assert!(cache.get(&root, &broken).is_none());
    cache.request(&root, &broken);
    assert!(!cache.busy(), "a failed file with the same size and time is not queued again");
}

#[test]
fn the_queue_keeps_only_the_newest_requests() {
    let cache = ThumbCache::new(PathBuf::from("unused"));
    let root = PathBuf::from("Z:/no/such/root");
    {
        // Hold the worker off: mark it running so jobs only queue.
        cache.state.lock().unwrap().worker = true;
    }
    for i in 0..(MAX_THUMB_QUEUE + 10) {
        let e = MediaSampleEntry {
            rel_path: format!("{i}.wav"),
            file_name: format!("{i}.wav"),
            size_bytes: 1,
            mtime_ms: 1,
            duration_ms: 0.0,
            sample_rate: 1,
            bit_depth: None,
            channels: 1,
            codec: crate::AudioCodec::Wav,
        };
        cache.request(&root, &e);
    }
    let state = cache.state.lock().unwrap();
    assert_eq!(state.queue.len(), MAX_THUMB_QUEUE);
    assert_eq!(state.queued.len(), MAX_THUMB_QUEUE);
    assert_eq!(state.queue.front().unwrap().rel_path, format!("{}.wav", MAX_THUMB_QUEUE + 9), "newest first");
    assert!(!state.queue.iter().any(|j| j.rel_path == "0.wav"), "the oldest were dropped");
}

#[test]
fn a_cut_cache_file_reads_up_to_the_damage() {
    let mut thumbs = HashMap::new();
    for name in ["a.wav", "b.wav"] {
        let wave = WaveColumns::from_samples(&[0.5, -0.25], 1, 4);
        thumbs
            .insert(name.to_string(), Thumb { size: 3, mtime: -7, wave: Arc::new(SampleThumb { wave, attack: AttackTimes { lead_ms: 1.5, impact_ms: 2.0 } }) });
    }
    let bytes = encode(&thumbs);
    let all = decode(&bytes);
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|(_, t)| t.mtime == -7 && t.wave.attack.impact_ms == 2.0 && t.wave.wave.max == [64, 64, -32, -32]));
    assert_eq!(decode(&bytes[..bytes.len() - 3]).len(), 1, "the cut entry is dropped, the whole one kept");
    assert!(decode(b"NOTTHUMB....").is_empty());
}
