use super::*;

#[test]
fn resolves_quoted_unquoted_video_image_and_sibling_backgrounds() {
    let scratch = dawsu_test_support::Scratch::new("background-formats");
    let dir = scratch.dir();
    let bg_jpg = dir.join("cover.jpg");
    std::fs::write(&bg_jpg, b"\xFF\xD8\xFF\xE0fakejpg").unwrap();

    let diff_a = dir.join("a.osu");
    std::fs::write(&diff_a, "[Events]\n0,0,\"cover.jpg\",0,0\n[TimingPoints]\n").unwrap();
    assert_eq!(resolve_osu_background_path(&diff_a), Some(bg_jpg.clone()));

    let diff_b = dir.join("b.osu");
    std::fs::write(&diff_b, "[Events]\n1,0,\"cover.jpg\"\n[HitObjects]\n").unwrap();
    assert_eq!(resolve_osu_background_path(&diff_b), Some(bg_jpg.clone()));

    let diff_hs = dir.join("hs.osu");
    std::fs::write(&diff_hs, "[Events]\n// no bg\n[TimingPoints]\n").unwrap();
    assert_eq!(resolve_osu_background_path(&diff_hs), None);
    let cache = BackgroundPathCache::new();
    assert_eq!(cache.resolve(&diff_hs), Some(bg_jpg.clone()));

    let diff_bad = dir.join("bad.osu");
    std::fs::write(&diff_bad, "[Events]\n0,0,\"../secret.png\",0,0\n").unwrap();
    assert_eq!(resolve_osu_background_path(&diff_bad), None);

    let diff_old = dir.join("old.osu");
    std::fs::write(&diff_old, b"[Metadata]\nTags:caf\xE9\n[Events]\n0,0,\"cover.jpg\",0,0\n").unwrap();
    assert_eq!(resolve_osu_background_path(&diff_old), Some(bg_jpg), "an old letter in the tags does not hide the background");
}
