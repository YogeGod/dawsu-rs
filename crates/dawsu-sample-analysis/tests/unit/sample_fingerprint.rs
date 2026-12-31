use super::*;

/// Same bytes as `dawsu_application::sample_checks::encode_pcm16_wav` for one channel.
fn encode_test_wav(path: &Path, rate: u32, synth: impl FnMut(usize) -> f32, frames: usize) {
    let to_i16 = |value: f32| {
        let clamped = if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 };
        (clamped * 32768.0).round() as i16
    };
    let samples: Vec<i16> = (0..frames).map(synth).map(to_i16).collect();
    std::fs::write(path, dawsu_test_support::wav16(rate, 1, &samples)).unwrap();
}

#[test]
fn cache_reuses_unchanged_and_invalidates_after_windows_mtime_bump() {
    let scratch = dawsu_test_support::Scratch::new("fp-mtime");
    let lib = scratch.path("library");
    let cache_dir = scratch.path("cache");
    std::fs::create_dir_all(&lib).unwrap();
    let kick_path = lib.join("punch.wav");
    encode_test_wav(
        &kick_path,
        44_100,
        |i| {
            let t = i as f32 / 44_100.0;
            (2.0 * std::f32::consts::PI * 65.0 * t).sin() * (-t * 18.0).exp() * 0.9
        },
        4410,
    );
    let idx1 = SampleFingerprintIndex::load_or_update(&lib, &cache_dir, 200);
    assert_eq!(idx1.entries.len(), 1);
    let fp1 = idx1.entry("punch.wav").unwrap().clone();
    assert_eq!(fp1.tag, "Kick");

    // Second scan reuses cached entry cleanly.
    let idx2 = SampleFingerprintIndex::load_or_update(&lib, &cache_dir, 200);
    assert_eq!(idx2.entry("punch.wav").unwrap(), &fp1);

    // Sleep > 30 ms for Windows ~15.6 ms NTFS clock granularity before rewriting with hi-hat audio.
    std::thread::sleep(std::time::Duration::from_millis(40));
    encode_test_wav(
        &kick_path,
        44_100,
        |i| {
            let t = i as f32 / 44_100.0;
            let noise = if i % 2 == 0 { 0.85 } else { -0.85 };
            noise * (-t * 40.0).exp()
        },
        4410,
    );
    let idx3 = SampleFingerprintIndex::load_or_update(&lib, &cache_dir, 200);
    let fp3 = idx3.entry("punch.wav").unwrap();
    assert_ne!(fp3.mtime_ms, fp1.mtime_ms, "expected live mtime change");
    assert_eq!(fp3.tag, "Hat", "updated file audio should re-classify tag");
}

#[test]
fn indexes_flac_files_and_supports_similarity_anchor_lookup() {
    let scratch = dawsu_test_support::Scratch::new("fp-flac");
    let lib = scratch.path("library");
    let cache_dir = scratch.path("cache");
    std::fs::create_dir_all(&lib).unwrap();
    // Filename classification + index inclusion works for .flac even on minimal header-only fixtures.
    std::fs::write(lib.join("tight_snare.flac"), b"fLaC").unwrap();
    let idx = SampleFingerprintIndex::load_or_update(&lib, &cache_dir, 200);
    let entry = idx.entry("tight_snare.flac").expect("flac should be indexed");
    assert_eq!(entry.tag, "Snare");
    assert_eq!(idx.similarity_between("tight_snare.flac", "tight_snare.flac"), Some(1.0));
}

#[test]
fn an_unplugged_library_keeps_its_saved_analysis() {
    let scratch = dawsu_test_support::Scratch::new("fp-unplugged");
    let (lib, away, cache_dir) = (scratch.path("library"), scratch.path("away"), scratch.path("cache"));
    std::fs::create_dir_all(&lib).unwrap();
    for name in ["kick.wav", "snare.wav"] {
        encode_test_wav(&lib.join(name), 44_100, |i| if i % 2 == 0 { 0.5 } else { -0.5 }, 441);
    }
    let entries = || SampleFingerprintIndex::load_or_update(&lib, &cache_dir, 200).entries;
    let saved = || std::fs::read(SampleFingerprintIndex::cache_file_path(&lib, &cache_dir)).unwrap();
    let (analysed, file) = (entries(), saved());
    assert_eq!(analysed.len(), 2);

    std::fs::rename(&lib, &away).unwrap();
    assert_eq!(entries(), analysed, "the saved analysis is still there without the drive");
    assert_eq!(saved(), file, "nothing is written without the drive");
    std::fs::rename(&away, &lib).unwrap();
    assert_eq!(entries(), analysed);
}

#[cfg(windows)]
#[test]
fn a_folder_that_cannot_be_listed_keeps_its_saved_analysis() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let scratch = dawsu_test_support::Scratch::new("fp-unreadable");
    let (drums, cache_dir) = (scratch.path("library/drums"), scratch.path("cache"));
    std::fs::create_dir_all(&drums).unwrap();
    for path in [scratch.path("library/kick.wav"), drums.join("snare.wav"), scratch.path("library/drums2.wav")] {
        encode_test_wav(&path, 44_100, |i| if i % 2 == 0 { 0.5 } else { -0.5 }, 441);
    }
    let entries = || SampleFingerprintIndex::load_or_update(&scratch.path("library"), &cache_dir, 200).entries;
    let analysed = entries();
    assert_eq!(analysed.len(), 3);

    let held = std::fs::File::options().read(true).share_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&drums).unwrap();
    std::fs::remove_file(scratch.path("library/drums2.wav")).unwrap();
    let names = |entries: Vec<SampleFingerprint>| entries.into_iter().map(|e| e.rel_path).collect::<Vec<_>>();
    assert_eq!(names(entries()), ["drums/snare.wav", "kick.wav"], "only the deleted file is gone");
    drop(held);
    std::fs::remove_file(drums.join("snare.wav")).unwrap();
    assert_eq!(names(entries()), ["kick.wav"]);
}
