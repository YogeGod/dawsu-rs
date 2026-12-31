use super::*;
use dawsu_foundation::digest::sha256_hex as sha256_of;
use dawsu_test_support::Scratch;
use std::fs;

#[test]
fn file_matches_sha256_only_for_the_exact_bytes() {
    let scratch = Scratch::new("stem-sha256-match");
    let file = scratch.path("model.onnx");
    fs::write(&file, b"pinned bytes").unwrap();
    assert!(file_matches_sha256(&file, &sha256_of(b"pinned bytes")));
    assert!(!file_matches_sha256(&file, &sha256_of(b"other bytes")));
    assert!(!file_matches_sha256(&scratch.path("missing.onnx"), &sha256_of(b"pinned bytes")));
}

#[test]
fn pinned_download_constants_are_well_formed() {
    for hash in [DEFAULT_MODEL_SHA256, ORT_PACKAGE_SHA256] {
        assert_eq!(hash.len(), 64);
        assert!(hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    }
    assert!(DEFAULT_MODEL_URL.starts_with("https://") && !DEFAULT_MODEL_URL.contains("/resolve/main/"));
    assert!(ORT_PACKAGE_URL.starts_with("https://api.nuget.org/") && ORT_PACKAGE_URL.contains(ORT_RELEASE_VERSION));
}
