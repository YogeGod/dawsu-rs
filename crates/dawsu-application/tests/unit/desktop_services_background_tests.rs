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
}

#[test]
fn a_background_added_or_changed_in_osu_shows_without_a_restart() {
    let scratch = dawsu_test_support::Scratch::new("background-changed");
    let map = scratch.path("map.osu");
    for name in ["first.jpg", "second.jpg"] {
        std::fs::write(scratch.path(name), b"picture").unwrap();
    }
    let cache = BackgroundPathCache::new();
    std::fs::write(&map, "[Events]\n[TimingPoints]\n").unwrap();
    assert_eq!(cache.resolve(&map), None);
    for name in ["first.jpg", "second.jpg"] {
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(&map, format!("[Events]\n0,0,\"{name}\",0,0\n[TimingPoints]\n")).unwrap();
        assert_eq!(cache.resolve(&map), Some(scratch.path(name)));
    }
}

#[test]
fn an_old_letter_in_the_tags_does_not_hide_the_background() {
    let scratch = dawsu_test_support::Scratch::new("background-old-letter");
    let (map, picture) = (scratch.path("map.osu"), scratch.path("cover.jpg"));
    std::fs::write(&picture, b"picture").unwrap();
    std::fs::write(&map, b"[Metadata]\nTags:caf\xE9\n[Events]\n0,0,\"cover.jpg\",0,0\n").unwrap();
    assert_eq!(resolve_osu_background_path(&map), Some(picture));
}
