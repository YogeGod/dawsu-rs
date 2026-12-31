use super::*;
use crate::media_pool::AudioCodec;

#[test]
fn attack_match_rejects_truncated_file_even_with_a_short_hit() {
    let scratch = dawsu_test_support::Scratch::new("attack-cap");
    let path = scratch.path("long.wav");
    let mut pcm = vec![0; MAX_FRAMES + 100];
    pcm[..4320].fill(4000);
    std::fs::write(&path, dawsu_test_support::wav16(48000, 1, &pcm)).unwrap();
    let meta = std::fs::metadata(&path).unwrap();
    let entry = MediaSampleEntry {
        rel_path: "long.wav".into(),
        file_name: "long.wav".into(),
        size_bytes: meta.len(),
        mtime_ms: meta.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i128,
        sample_rate: 48000,
        channels: 1,
        bit_depth: Some(16),
        title: None,
        codec: AudioCodec::Wav,
        // Even when the header has no useful duration, a capped prefix cannot prove a short tail.
        duration_ms: 0.,
    };
    let request = AttackQuery { root: path.parent().unwrap().to_owned(), anchor: entry.rel_path.clone(), window_ms: 25, limit_ms: 100 };
    let (_guard, work) = AttackCache::default().prepare(request, 1, HashMap::new());
    assert!(work.analyze(&entry).is_none());
}

#[test]
fn attack_match_limit_revision_cancel_and_incomplete_evidence() {
    let cache = AttackCache::default();
    let query = AttackQuery { root: "kit".into(), anchor: "source".into(), window_ms: 25, limit_ms: 100 };
    let files = ["source", "short", "ring", "silent", "truncated"].map(|name| MediaSampleEntry {
        rel_path: name.into(),
        file_name: name.into(),
        size_bytes: 0,
        mtime_ms: 0,
        sample_rate: 48000,
        channels: 1,
        bit_depth: None,
        title: None,
        codec: AudioCodec::Wav,
        duration_ms: 0.,
    });
    let lanes = || {
        files
            .iter()
            .zip([10320, 4320, 10320, 0, MAX_FRAMES + 1])
            .map(|(e, n)| {
                let mut samples = vec![0.; n.max(14400)];
                samples[..n].fill(0.1);
                (e.rel_path.clone(), Arc::new(AudioClip { samples, channels: 1, sample_rate: 48000 }))
            })
            .collect()
    };
    let rows = || (0..files.len()).map(|entry_index| MediaQueryRow { entry_index, tag: "keep".into(), similarity: None }).collect::<Vec<_>>();
    let (_guard, work) = cache.prepare(query.clone(), 1, lanes());
    let mut found = rows();
    assert_eq!(work.rank(&files, &mut found).unknown, 2);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].entry_index, found[0].tag.as_str()), (1, "keep"));
    let (_guard, work) = cache.prepare(AttackQuery { limit_ms: 220, ..query.clone() }, 1, HashMap::new());
    let mut found = rows();
    work.rank(&files, &mut found);
    assert_eq!(found.len(), 2);
    let mut many = vec![found[0].clone(); MAX_FILES + 7];
    assert_eq!(work.rank(&files, &mut many).skipped, 7);
    assert_eq!(many.len(), MAX_FILES);
    let (guard, work) = cache.prepare(query.clone(), 2, lanes());
    drop(guard);
    let mut found = rows();
    work.rank(&files, &mut found);
    assert!(found.is_empty());
    for (request, revision) in [(query.clone(), 2), (AttackQuery { window_ms: 45, ..query.clone() }, 1), (AttackQuery { root: "new".into(), ..query }, 1)] {
        let (_guard, work) = cache.prepare(request, revision, HashMap::new());
        assert!(work.rank(&files, &mut rows()).anchor_unknown);
    }
}
