use super::*;

#[test]
fn caches_by_mtime_and_handles_unsupported_mode() {
    let dir = std::env::temp_dir().join(format!("dawsu-preview-diff-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let std_path = dir.join("std.osu");
    let mania_path = dir.join("mania.osu");
    std::fs::write(
        &std_path,
        "osu file format v14\n[General]\nMode: 0\n[Metadata]\nVersion:Hard\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n",
    )
    .unwrap();
    std::fs::write(&mania_path, "osu file format v14\n[General]\nMode: 3\n[Metadata]\nVersion:4K\n[HitObjects]\n64,192,1000,1,0,0:0:0:0:\n").unwrap();

    let mut cache = PreviewDiffCache::default();
    let rows = cache.project_ribbon(&[std_path.clone(), mania_path.clone()], &[1002.0], 4000.0, 5.0, 32);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].status, PreviewDiffStatus::Ready);
    assert_eq!(rows[0].buckets.iter().map(|b| b.matched as u32).sum::<u32>(), 1);
    assert_eq!(rows[0].buckets.iter().map(|b| b.unmatched as u32).sum::<u32>(), 1);
    assert_eq!(rows[1].status, PreviewDiffStatus::UnsupportedMode { mode: 3 });

    // Second call hits cache cleanly.
    let rows2 = cache.project_ribbon(std::slice::from_ref(&std_path), &[1002.0], 4000.0, 5.0, 32);
    assert_eq!(rows2[0].version, "Hard");
    let _ = std::fs::remove_dir_all(&dir);
}
