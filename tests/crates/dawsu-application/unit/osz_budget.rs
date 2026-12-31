use super::*;
use dawsu_test_support::Scratch;

const MB: u64 = 1024 * 1024;

#[test]
fn bancho_osz_limit_matches_the_submission_server() {
    for no_length in [0.0, -5000.0, f64::NAN, f64::INFINITY] {
        assert_eq!(bancho_osz_limit_bytes(no_length), 5 * MB);
    }
    assert_eq!(bancho_osz_limit_bytes(60_000.0), 5 * MB + 10_000_020);
    assert_eq!(bancho_osz_limit_bytes(90_000.0), 5 * MB + 15_000_030);
    // Past the 100 MB that osu!stable's wiki page names.
    assert_eq!(bancho_osz_limit_bytes(720_000.0), 5 * MB + 120_000_240);
    assert_eq!(bancho_osz_limit_bytes(1_200_000.0), 200_000_000);
    assert_eq!(bancho_osz_limit_bytes(f64::MAX), 200_000_000);
}

#[test]
fn mapset_osz_uncompressed_bytes_recurses_and_excludes_internal_staging() {
    let scratch = Scratch::new("osz-budget-scan");
    let root = scratch.path("mapset");
    std::fs::create_dir_all(root.join("SB")).unwrap();
    std::fs::create_dir_all(root.join("dawsu-backup-001")).unwrap();
    std::fs::create_dir_all(root.join(".dawsu-tmp")).unwrap();
    std::fs::create_dir_all(root.join(".importing-abc")).unwrap();

    std::fs::write(root.join("audio.mp3"), vec![1u8; 1000]).unwrap();
    std::fs::write(root.join("SB/bg.png"), vec![2u8; 250]).unwrap();
    // Excluded internal staging/backups:
    std::fs::write(root.join("dawsu-backup-001/old.osu"), vec![9u8; 9999]).unwrap();
    std::fs::write(root.join(".dawsu-tmp/cache.bin"), vec![9u8; 9999]).unwrap();
    std::fs::write(root.join(".importing-abc/x.osu"), vec![9u8; 9999]).unwrap();
    std::fs::write(root.join("sample.wav.dawsu-moving"), vec![9u8; 9999]).unwrap();
    std::fs::write(root.join(".foo.partial-1"), vec![9u8; 9999]).unwrap();
    std::fs::write(root.join(".foo.tmp"), vec![9u8; 9999]).unwrap();

    assert_eq!(mapset_osz_uncompressed_bytes(&root), 1250);
}

#[test]
fn projected_export_and_pack_wav_estimates_are_accurate() {
    assert_eq!(projected_export_bytes(10 * MB, 2 * MB, 512 * 1024), 10 * MB + 2 * MB - 512 * 1024);
    assert_eq!(projected_export_bytes(100, 50, 500), 0);

    // One 1000 ms 48 kHz 16-bit stereo WAV = 44 + 48000 * 4 = 192,044 bytes.
    assert_eq!(pack_wav_upper_bound_bytes(&[1000], 48_000), 192_044);
    // Three 3000 ms files at 44.1 kHz = 3 * (44 + 132300 * 4) = 1,587,732 bytes (~1.51 MB).
    assert_eq!(pack_wav_upper_bound_bytes(&[3000, 3000, 3000], 44_100), 3 * (44 + 132_300 * 4));
}
